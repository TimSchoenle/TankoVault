//! Owns turning [`PrivacyWorkerConfig`] into the engine's settings and the running worker.

use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, bail};
use dsr_archive::{AesKeyRing, ArchiveConfig, Terms};
use dsr_blob::FsBlobStore;
use dsr_core::{ArtifactStore, BlobStore, Clock, JobStore, TaskClass, WorkerProfile};
use dsr_runtime::{RuntimeConfig, Sweeper, SweeperConfig, SystemClock, Worker};
use dsr_store_pg::{PgJobStore, PgStoreConfig, ResumeReport};
use tankovault_config::PrivacyWorkerConfig;
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::sections::{
    self, ARCHIVE_PENDING, ARCHIVE_PREFIX, EraseSettings, HEAVY_CLASS, LIGHT_CLASS, PARTS_EXPIRED,
    SectionSettings,
};
use tankovault_service::CancellationToken;
use tankovault_service::audit::AuditSink;
use time::OffsetDateTime;

use crate::delivery::{Delivery, LiveBus};
use crate::erasure::{EraseFinalizer, JobBlobsEraser, LinkedAccountsEraser, RedisEraser};
use crate::finisher::ArchiveFinisher;
use crate::ledger::{BlobLedger, Reconciler};
use crate::purge_audit::AuditedPurge;

/// Longest lifetime an artifact may have.
const MAX_ARTIFACT_TTL_SECS: u64 = 365 * 24 * 60 * 60;
/// Shortest orphan grace: a blob is written before the row that refers to it.
const MIN_ORPHAN_GRACE_SECS: u64 = 60 * 60;

/// The task classes, concurrency, cost ceiling and lease this worker claims under.
///
/// # Errors
/// An invalid or repeated class name, or a zero concurrency, cost ceiling or lease.
pub fn profile(cfg: &PrivacyWorkerConfig) -> anyhow::Result<WorkerProfile> {
    let mut classes = Vec::with_capacity(cfg.classes.len());
    for name in &cfg.classes {
        let class = TaskClass::new(name.as_str())
            .with_context(|| format!("privacy.classes: {name:?} is not a task class"))?;
        if classes.contains(&class) {
            bail!("privacy.classes lists {name:?} more than once");
        }
        classes.push(class);
    }
    if classes.is_empty() {
        bail!("privacy.classes is empty, so this worker could never claim a task");
    }
    if cfg.max_task_cost == 0 {
        bail!("privacy.max_task_cost must be at least 1");
    }
    if cfg.lease_secs == 0 {
        bail!("privacy.lease_secs must be at least 1");
    }
    Ok(WorkerProfile {
        classes,
        concurrency: NonZeroU32::new(cfg.concurrency)
            .context("privacy.concurrency must be at least 1")?,
        max_task_cost: cfg.max_task_cost,
        lease: Duration::from_secs(cfg.lease_secs),
    })
}

/// The light/heavy split the planner applies to each partition, and the blob sweep delay.
///
/// # Errors
/// A class constant that is not a valid class name, which is a bug in `tankovault-db`.
pub fn runtime(cfg: &PrivacyWorkerConfig) -> anyhow::Result<RuntimeConfig> {
    let mut runtime = RuntimeConfig::new(
        TaskClass::new(LIGHT_CLASS)?,
        TaskClass::new(HEAVY_CLASS)?,
        cfg.heavy_cost,
    );
    // The sweep must outwait a writer that lost its lease, so a long configured lease stretches it.
    let floor = Duration::from_secs(cfg.lease_secs)
        .saturating_mul(2)
        .saturating_add(runtime.settle_timeout);
    runtime.blob_sweep_delay = runtime.blob_sweep_delay.max(floor);
    Ok(runtime)
}

/// The job store's per-job in-flight cap; retry timings stay at their defaults.
///
/// # Errors
/// A zero `max_in_flight_per_job`.
pub fn store(cfg: &PrivacyWorkerConfig) -> anyhow::Result<PgStoreConfig> {
    Ok(PgStoreConfig {
        max_in_flight_per_job: NonZeroU32::new(cfg.max_in_flight_per_job)
            .context("privacy.max_in_flight_per_job must be at least 1")?,
        ..PgStoreConfig::default()
    })
}

/// Where each section cuts its partitions into part files.
///
/// # Errors
/// A zero `part_rows` or `part_bytes`.
pub fn section_settings(cfg: &PrivacyWorkerConfig) -> anyhow::Result<SectionSettings> {
    Ok(SectionSettings {
        part_rows: NonZeroU64::new(cfg.part_rows)
            .context("privacy.part_rows must be at least 1")?,
        part_bytes: NonZeroU64::new(cfg.part_bytes)
            .context("privacy.part_bytes must be at least 1")?,
    })
}

/// The archive settings every export is assembled with.
///
/// # Errors
/// A volume cap below four times `part_bytes`.
pub fn archive(cfg: &PrivacyWorkerConfig) -> anyhow::Result<ArchiveConfig> {
    ArchiveConfig::new(ARCHIVE_PREFIX, cfg.archive.volume_max_bytes, cfg.part_bytes)
        .context("privacy.archive.volume_max_bytes")
}

/// How long and how often a volume can be downloaded.
///
/// # Errors
/// A zero `artifact_ttl_secs` or `max_downloads`, or a lifetime too long to represent.
pub fn terms(cfg: &PrivacyWorkerConfig) -> anyhow::Result<Terms> {
    if cfg.artifact_ttl_secs == 0 {
        bail!("privacy.artifact_ttl_secs must be at least 1");
    }
    if cfg.artifact_ttl_secs > MAX_ARTIFACT_TTL_SECS {
        bail!("privacy.artifact_ttl_secs must be at most {MAX_ARTIFACT_TTL_SECS}, a year");
    }
    if cfg.max_downloads == 0 || i32::try_from(cfg.max_downloads).is_err() {
        bail!("privacy.max_downloads must be between 1 and {}", i32::MAX);
    }
    Ok(Terms {
        ttl: Duration::from_secs(cfg.artifact_ttl_secs),
        max_downloads: cfg.max_downloads,
    })
}

/// How often the sweeper runs, and how old a blob nothing refers to must be.
///
/// # Errors
/// A zero interval, or a grace below an hour.
pub fn sweeper(cfg: &PrivacyWorkerConfig) -> anyhow::Result<SweeperConfig> {
    if cfg.sweeper_interval_secs == 0 {
        bail!("privacy.sweeper_interval_secs must be at least 1");
    }
    if cfg.orphan_grace_secs < MIN_ORPHAN_GRACE_SECS {
        bail!("privacy.orphan_grace_secs must be at least {MIN_ORPHAN_GRACE_SECS}");
    }
    Ok(SweeperConfig::new(
        Duration::from_secs(cfg.sweeper_interval_secs),
        Duration::from_secs(cfg.orphan_grace_secs),
    ))
}

/// The keys volumes are sealed under.
///
/// # Errors
/// A current key that is missing, malformed or a placeholder, or any other key that is malformed.
pub fn keys(cfg: &PrivacyWorkerConfig) -> anyhow::Result<AesKeyRing> {
    let keys = cfg.kek.keys.iter().map(|(id, key)| (id.as_str(), key));
    AesKeyRing::from_base64(&cfg.kek.current, keys).context(
        "privacy.kek: set TANKOVAULT_PRIVACY__KEK__CURRENT to a key id and \
         TANKOVAULT_PRIVACY__KEK__KEYS__<ID> to its key; generate one with \
         `openssl rand -base64 32`",
    )
}

/// How erase batches run.
///
/// # Errors
/// A zero batch size or lock timeout.
pub fn erase_settings(cfg: &PrivacyWorkerConfig) -> anyhow::Result<EraseSettings> {
    Ok(EraseSettings {
        batch_rows: NonZeroU64::new(cfg.erase_batch_rows)
            .context("privacy.erase_batch_rows must be at least 1")?,
        lock_timeout: Duration::from_millis(cfg.erase_lock_timeout_ms),
    })
}

/// The key the erasure ledger digests account ids under.
///
/// # Errors
/// A key that is missing, malformed, shorter than 32 bytes or a placeholder.
pub fn ledger_key(cfg: &PrivacyWorkerConfig) -> anyhow::Result<secrecy::SecretSlice<u8>> {
    tankovault_auth::ledger::decode_ledger_key(&cfg.ledger_key).context(
        "privacy.ledger_key: set TANKOVAULT_PRIVACY__LEDGER_KEY to a key of its own (never the \
         password pepper); generate one with `openssl rand -base64 32`",
    )
}

/// How long erasure ledger entries are kept.
///
/// # Errors
/// No stated backup retention, or a ledger retention shorter than it.
pub fn ledger_retention(cfg: &PrivacyWorkerConfig) -> anyhow::Result<Duration> {
    cfg.validate_erasure()?;
    Ok(Duration::from_secs(
        cfg.ledger_retention_days.saturating_mul(24 * 60 * 60),
    ))
}

/// The worker, the sweeper and the erasure ledger's reconciler, over one store and blob root.
pub struct Engine {
    worker: Worker,
    sweeper: Sweeper,
    store: Arc<PgJobStore>,
    resume_interval: Duration,
    reconciler: Reconciler,
}

impl Engine {
    /// Builds the engine over `pool`. Does not migrate: `bootstrap migrate` owns the `dsr` schema.
    ///
    /// # Errors
    /// Any invalid setting above, a section registry that will not build, or a blob root that
    /// cannot be created.
    pub fn new(
        cfg: &PrivacyWorkerConfig,
        pool: &PgPool,
        bus: Option<LiveBus>,
        redis: Option<&fred::clients::Client>,
        audit: Arc<dyn AuditSink>,
    ) -> anyhow::Result<Self> {
        let profile = profile(cfg)?;
        let runtime = runtime(cfg)?;
        let sweeper_config = sweeper(cfg)?;
        let erase = erase_settings(cfg)?;
        let ledger_key = Arc::new(ledger_key(cfg)?);
        let retention = ledger_retention(cfg)?;
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let store = Arc::new(PgJobStore::new(pool.clone(), store(cfg)?));
        let blobs: Arc<dyn BlobStore> = Arc::new(
            FsBlobStore::new(&cfg.blob_root)
                .with_context(|| format!("opening the blob root {:?}", cfg.blob_root))?,
        );
        let registry = || -> anyhow::Result<dsr_core::SectionRegistry> {
            let external: Vec<Arc<dyn dsr_core::SectionEraser>> = vec![
                Arc::new(LinkedAccountsEraser::new(pool, erase)?),
                Arc::new(RedisEraser::new(redis.cloned())),
                Arc::new(JobBlobsEraser::new(
                    Arc::clone(&store),
                    Arc::clone(&blobs),
                    Arc::clone(&clock),
                )),
            ];
            sections::registry_with_erasers(pool, section_settings(cfg)?, erase, external)
                .context("building the section registry")
        };
        let ledger = BlobLedger::new(Arc::clone(&blobs));
        let finalizer = EraseFinalizer {
            ledger_key,
            ledger: ledger.clone(),
            audit: Arc::clone(&audit),
            clock: Arc::clone(&clock),
            fail_after: None,
        };
        let reconciler = Reconciler {
            pool: pool.clone(),
            store: Arc::clone(&store),
            ledger,
            audit: Arc::clone(&audit),
            retention,
            interval: Duration::from_secs(cfg.reconcile_interval_secs),
        };
        let finisher = ArchiveFinisher {
            archive: archive(cfg)?,
            terms: terms(cfg)?,
            registry: registry()?,
            keys: Arc::new(keys(cfg)?),
            clock: Arc::clone(&clock),
            delivery: Delivery::new(pool.clone(), Arc::clone(&store), bus),
        };
        let sweeper = Sweeper::new(
            Arc::clone(&store) as Arc<dyn ArtifactStore>,
            Arc::clone(&blobs),
            Arc::new(AuditedPurge(audit)),
            Arc::clone(&clock),
            sweeper_config,
        );
        let worker_registry = registry()?;
        let worker = Worker::new(
            Arc::clone(&store) as Arc<dyn JobStore>,
            blobs,
            worker_registry,
            profile,
            clock,
            runtime,
        )
        .with_finisher(Arc::new(finisher))
        .with_finalizer(Arc::new(finalizer));
        Ok(Self {
            worker,
            sweeper,
            store,
            resume_interval: sweeper_config.interval,
            reconciler,
        })
    }

    /// Runs the worker, the sweeper, the ledger reconciler and the resume of exports an earlier
    /// release left at "parts ready", until `stop`. A worker that fails stops the others.
    ///
    /// # Errors
    /// The worker's error.
    pub async fn run(self, stop: CancellationToken) -> anyhow::Result<()> {
        tracing::info!(worker = %self.worker.id(), "privacy worker starting");
        let stop = stop.child_token();
        let Self {
            worker,
            sweeper,
            store,
            resume_interval,
            reconciler,
        } = self;
        let work = async {
            let result = worker.run(stop.clone()).await;
            stop.cancel();
            result
        };
        let (result, (), (), ()) = tokio::join!(
            work,
            sweeper.run(stop.clone()),
            resume_waiting(&store, resume_interval, &stop),
            reconciler.run(&stop)
        );
        result.map_err(Into::into)
    }
}

/// Repeated, not only at startup: in a rolling deploy a worker of the earlier release can still
/// leave a job waiting after this one has started.
async fn resume_waiting(store: &PgJobStore, interval: Duration, stop: &CancellationToken) {
    while !stop.is_cancelled() {
        let now = OffsetDateTime::now_utc();
        match store
            .resume_failed_assembly(ARCHIVE_PENDING, PARTS_EXPIRED, now)
            .await
        {
            Ok(report) if report != ResumeReport::default() => tracing::info!(
                resumed = report.resumed,
                expired = report.expired,
                "exports that waited for an archive"
            ),
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(%error, "could not resume exports that waited for an archive");
            }
        }
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(interval) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use secrecy::SecretString;
    use tankovault_config::{KekConfig, PrivacyArchiveConfig};

    use super::*;

    /// Base64 of the bytes 0 to 31.
    const KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    fn kek(id: &str, key: &str) -> KekConfig {
        KekConfig {
            current: "k1".to_owned(),
            keys: BTreeMap::from([(id.to_owned(), SecretString::from(key.to_owned()))]),
        }
    }

    fn base() -> PrivacyWorkerConfig {
        PrivacyWorkerConfig {
            ledger_key: SecretString::from(LEDGER_KEY.to_owned()),
            backup_retention_days: Some(30),
            ..PrivacyWorkerConfig::with_kek(kek("k1", KEY))
        }
    }

    /// Base64 of the bytes 1 to 32.
    const LEDGER_KEY: &str = "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA=";

    /// Pins a worker that would record erasures under a key anyone knows, or keep its ledger for
    /// less time than a backup that could bring an erased account back.
    #[test]
    fn a_missing_ledger_key_or_a_short_ledger_retention_is_refused() {
        ledger_key(&base()).expect("a random key is accepted");
        ledger_retention(&base()).expect("defaults outlive 30 days of backups");
        for key in [
            "",
            "not base64",
            "AAAA",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        ] {
            let cfg = PrivacyWorkerConfig {
                ledger_key: SecretString::from(key.to_owned()),
                ..base()
            };
            assert!(ledger_key(&cfg).is_err(), "{key:?} was accepted");
        }
        let cfg = PrivacyWorkerConfig {
            backup_retention_days: None,
            ..base()
        };
        assert!(ledger_retention(&cfg).is_err());
        let cfg = PrivacyWorkerConfig {
            backup_retention_days: Some(base().ledger_retention_days + 1),
            ..base()
        };
        assert!(ledger_retention(&cfg).is_err());
        erase_settings(&base()).expect("defaults are valid");
    }

    /// Pins a worker that starts without a usable current key, or under a published one, and so
    /// fails every export at its last step or seals it under a key anyone knows.
    #[test]
    fn a_missing_malformed_or_placeholder_key_is_refused() {
        keys(&base()).expect("a random key is accepted");
        for (id, key) in [
            ("k2", KEY),
            ("k1", ""),
            ("k1", "not base64"),
            ("k1", "AAECAw=="),
            ("k1", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
        ] {
            let cfg = PrivacyWorkerConfig::with_kek(kek(id, key));
            assert!(keys(&cfg).is_err(), "{id}={key:?} was accepted");
        }
    }

    #[test]
    fn a_volume_cap_below_four_parts_is_refused() {
        let capped = |volume_max_bytes| PrivacyWorkerConfig {
            archive: PrivacyArchiveConfig { volume_max_bytes },
            ..base()
        };
        let part_bytes = base().part_bytes;
        assert!(archive(&capped(part_bytes * 4 - 1)).is_err());
        archive(&capped(part_bytes * 4)).expect("exactly four parts");
        archive(&base()).expect("defaults are valid");
    }

    #[test]
    fn lifetimes_and_intervals_out_of_range_are_refused() {
        terms(&base()).expect("defaults are valid");
        sweeper(&base()).expect("defaults are valid");
        let with = |change: fn(&mut PrivacyWorkerConfig)| {
            let mut cfg = base();
            change(&mut cfg);
            cfg
        };
        assert!(terms(&with(|c| c.artifact_ttl_secs = 0)).is_err());
        assert!(terms(&with(|c| c.artifact_ttl_secs = u64::MAX)).is_err());
        assert!(terms(&with(|c| c.max_downloads = 0)).is_err());
        assert!(terms(&with(|c| c.max_downloads = u32::MAX)).is_err());
        assert!(sweeper(&with(|c| c.sweeper_interval_secs = 0)).is_err());
        assert!(sweeper(&with(|c| c.orphan_grace_secs = 3_599)).is_err());
    }

    #[test]
    fn the_default_config_builds_a_valid_profile() {
        let cfg = base();
        let profile = profile(&cfg).expect("defaults are valid");
        assert_eq!(profile.classes.len(), 3);
        assert_eq!(profile.validate(profile.lease / 3), Ok(()));
        section_settings(&cfg).expect("defaults are valid");
        store(&cfg).expect("defaults are valid");
    }

    /// Partitions above `heavy_cost` must land in the heavy class, or a light-only worker claims
    /// them and a heavy-only one sits idle.
    #[test]
    fn the_runtime_splits_on_the_configured_heavy_cost() {
        let cfg = base();
        let runtime = runtime(&cfg).expect("defaults are valid");
        assert_eq!(runtime.heavy_cost, cfg.heavy_cost);
        assert_eq!(runtime.light_class.as_str(), LIGHT_CLASS);
        assert_eq!(runtime.heavy_class.as_str(), HEAVY_CLASS);
    }

    #[test]
    fn a_long_lease_stretches_the_blob_sweep_delay() {
        let cfg = PrivacyWorkerConfig {
            lease_secs: 3_600,
            ..base()
        };
        let runtime = runtime(&cfg).expect("valid");
        assert!(runtime.blob_sweep_delay > Duration::from_secs(3_600) + runtime.settle_timeout);
    }

    #[test]
    fn zero_and_duplicate_settings_are_refused() {
        assert!(
            profile(&PrivacyWorkerConfig {
                concurrency: 0,
                ..base()
            })
            .is_err()
        );
        assert!(
            profile(&PrivacyWorkerConfig {
                classes: vec![],
                ..base()
            })
            .is_err()
        );
        assert!(
            profile(&PrivacyWorkerConfig {
                classes: vec![LIGHT_CLASS.to_owned(), LIGHT_CLASS.to_owned()],
                ..base()
            })
            .is_err()
        );
        assert!(
            profile(&PrivacyWorkerConfig {
                classes: vec!["Bad Class".to_owned()],
                ..base()
            })
            .is_err()
        );
        assert!(
            store(&PrivacyWorkerConfig {
                max_in_flight_per_job: 0,
                ..base()
            })
            .is_err()
        );
        assert!(
            section_settings(&PrivacyWorkerConfig {
                part_rows: 0,
                ..base()
            })
            .is_err()
        );
    }
}
