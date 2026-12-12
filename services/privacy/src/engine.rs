//! Owns turning [`PrivacyConfig`] into the engine's settings and the running worker.

use std::num::NonZeroU64;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use tabula_archive::{ArchiveConfig, ReloadingKeyRing};
use tabula_blob::Access;
use tabula_core::LedgerKey;
use tabula_core::{ArtifactStore, BlobStore, Clock, JobStore, KeyProvider};
use tabula_runtime::{BlobLedger, LedgerKeeper, Sweeper, SystemClock, Worker};
use tabula_store_pg::PgJobStore;
use tankovault_config::PrivacyConfig;
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::sections::{self, EraseSettings, SectionSettings};
use tankovault_service::CancellationToken;
use tankovault_service::audit::AuditSink;

use crate::delivery::{Delivery, LiveBus};
use crate::erasure::{EraseFinalizer, JobBlobsEraser, LinkedAccountsEraser, RedisEraser};
use crate::finisher::ArchiveFinisher;
use crate::purge_audit::AuditedPurge;
use crate::upkeep::Upkeep;

/// How often a mounted key ring is checked for a rotation.
const KEY_WATCH: Duration = Duration::from_secs(30);

/// Checks every engine setting against the others, as tabula leaves to its host.
///
/// # Errors
/// The first setting that does not pass, named by its key.
pub fn validate(cfg: &PrivacyConfig) -> anyhow::Result<()> {
    cfg.validate_worker()?;
    let profile = &cfg.profile;
    profile
        .validate(profile.lease / 3)
        .context("privacy.profile")?;
    cfg.worker.validate(profile).context("privacy.worker")?;
    cfg.store.validate().context("privacy.store")?;
    cfg.sweeper.validate().context("privacy.sweeper")?;
    cfg.terms.validate().context("privacy.terms")?;
    cfg.blob.validate().context("privacy.blob")?;
    Ok(())
}

/// Where each section cuts its partitions into part files.
///
/// # Errors
/// A zero `part_rows` or `part_bytes`.
pub fn section_settings(cfg: &PrivacyConfig) -> anyhow::Result<SectionSettings> {
    Ok(SectionSettings {
        part_rows: NonZeroU64::new(cfg.host.part_rows)
            .context("privacy.host.part_rows must be at least 1")?,
        part_bytes: NonZeroU64::new(cfg.host.part_bytes)
            .context("privacy.host.part_bytes must be at least 1")?,
    })
}

/// The archive settings every export is assembled with.
///
/// # Errors
/// A malformed prefix, a volume cap below four times `part_bytes`, or compression settings tabula
/// refuses.
pub fn archive(cfg: &PrivacyConfig) -> anyhow::Result<ArchiveConfig> {
    cfg.archive
        .clone()
        .into_config(cfg.host.part_bytes)
        .context("privacy.archive")
}

/// The keys volumes and parts are sealed under; a ring from a directory is watched for rotations
/// until `stop`.
///
/// # Errors
/// Neither or both of `dir` and `keys`, or a ring that does not load.
pub fn keys(cfg: &PrivacyConfig, stop: &CancellationToken) -> anyhow::Result<Arc<dyn KeyProvider>> {
    Ok(match cfg.keys.dir().context("privacy.keys")? {
        Some(dir) => {
            let ring = Arc::new(ReloadingKeyRing::open(dir).context("privacy.keys.dir")?);
            let stop = stop.clone();
            tokio::spawn(Arc::clone(&ring).watch(KEY_WATCH, async move { stop.cancelled().await }));
            ring
        }
        None => Arc::new(cfg.keys.load().context(
            "privacy.keys: mount the key ring at privacy.keys.dir; generate a key with \
             `openssl rand -base64 32`",
        )?),
    })
}

/// How erase batches run.
///
/// # Errors
/// A zero batch size.
pub fn erase_settings(cfg: &PrivacyConfig) -> anyhow::Result<EraseSettings> {
    Ok(EraseSettings {
        batch_rows: NonZeroU64::new(cfg.host.erase_batch_rows)
            .context("privacy.host.erase_batch_rows must be at least 1")?,
        lock_timeout: Duration::from_millis(cfg.host.erase_lock_timeout_ms),
    })
}

/// The key tabula's erasure ledger digests subjects under.
///
/// # Errors
/// A key that is missing, malformed, shorter than 32 bytes or a placeholder.
pub fn ledger_key(cfg: &PrivacyConfig) -> anyhow::Result<LedgerKey> {
    let key = tankovault_auth::ledger::decode_ledger_key(&cfg.ledger_key).context(
        "privacy.ledger_key: set TANKOVAULT_PRIVACY__LEDGER_KEY to a key of its own (never the \
         password pepper); generate one with `openssl rand -base64 32`",
    )?;
    Ok(LedgerKey::new(key)?)
}

/// The blob store, opened for writing.
///
/// # Errors
/// Settings that do not name a usable store.
pub fn blobs(cfg: &PrivacyConfig) -> anyhow::Result<Arc<dyn BlobStore>> {
    cfg.blob.open(Access::ReadWrite).context("privacy.blob")
}

/// The worker, the sweeper, the erasure ledger's keeper and the upkeep, over one store and blob
/// root.
pub struct Engine {
    worker: Worker,
    sweeper: Sweeper,
    keeper: LedgerKeeper,
    upkeep: Upkeep,
}

impl Engine {
    /// Builds the engine over `pool`. Does not migrate: `bootstrap migrate` owns the `tabula` schema.
    ///
    /// # Errors
    /// Any invalid setting above, a section registry that will not build, or a blob store that
    /// cannot be opened.
    pub fn new(
        cfg: &PrivacyConfig,
        pool: &PgPool,
        bus: Option<LiveBus>,
        redis: Option<&fred::clients::Client>,
        audit: Arc<dyn AuditSink>,
        stop: &CancellationToken,
    ) -> anyhow::Result<Self> {
        validate(cfg)?;
        let erase = erase_settings(cfg)?;
        let ledger_key = Arc::new(ledger_key(cfg)?);
        let retention = cfg.host.ledger_retention();
        let interval = Duration::from_secs(cfg.host.upkeep_interval_secs);
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let store = Arc::new(PgJobStore::new(pool.clone(), cfg.store.clone()));
        let blobs = blobs(cfg)?;
        let registry = || -> anyhow::Result<tabula_core::SectionRegistry> {
            let external: Vec<Arc<dyn tabula_core::SectionEraser>> = vec![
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
        let finalizer = EraseFinalizer {
            audit: Arc::clone(&audit),
            clock: Arc::clone(&clock),
            fail_after: None,
        };
        let keeper = LedgerKeeper::new(
            Arc::clone(&store) as Arc<dyn JobStore>,
            BlobLedger::new(Arc::clone(&blobs)),
            Arc::clone(&clock),
            retention,
            interval,
        );
        let upkeep = Upkeep {
            pool: pool.clone(),
            store: Arc::clone(&store),
            audit: Arc::clone(&audit),
            lookback: retention,
            interval,
        };
        let keys = keys(cfg, stop)?;
        let finisher = ArchiveFinisher {
            archive: archive(cfg)?,
            terms: cfg.terms,
            registry: registry()?,
            keys: Arc::clone(&keys),
            clock: Arc::clone(&clock),
            delivery: Delivery::new(pool.clone(), Arc::clone(&store), bus),
        };
        let sweeper = Sweeper::new(
            Arc::clone(&store) as Arc<dyn ArtifactStore>,
            Arc::clone(&blobs),
            Arc::new(AuditedPurge(audit)),
            Arc::clone(&clock),
            cfg.sweeper,
        );
        let worker_registry = registry()?;
        let worker = Worker::new(
            Arc::clone(&store) as Arc<dyn JobStore>,
            blobs,
            worker_registry,
            cfg.profile.clone(),
            clock,
            cfg.worker.clone(),
        )
        .with_finisher(Arc::new(finisher))
        .with_finalizer(Arc::new(finalizer))
        .with_part_keys(keys)
        .with_erasure_ledger(ledger_key);
        Ok(Self {
            worker,
            sweeper,
            keeper,
            upkeep,
        })
    }

    /// Runs the worker, the sweeper, the ledger keeper and the upkeep until `stop`. A worker that
    /// fails stops the others.
    ///
    /// # Errors
    /// The worker's error.
    pub async fn run(self, stop: CancellationToken) -> anyhow::Result<()> {
        tracing::info!(worker = %self.worker.id(), "privacy worker starting");
        let stop = stop.child_token();
        let Self {
            worker,
            sweeper,
            keeper,
            upkeep,
        } = self;
        let work = async {
            let result = worker.run(stop.clone()).await;
            stop.cancel();
            result
        };
        let (result, (), (), ()) = tokio::join!(
            work,
            sweeper.run(stop.clone()),
            keeper.run(stop.clone()),
            upkeep.run(stop.clone())
        );
        result.map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use secrecy::SecretString;

    use super::*;

    /// Base64 of the bytes 1 to 32.
    const LEDGER_KEY: &str = "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA=";

    fn base() -> PrivacyConfig {
        let mut cfg = PrivacyConfig {
            ledger_key: SecretString::from(LEDGER_KEY.to_owned()),
            ..PrivacyConfig::default()
        };
        cfg.host.backup_retention_days = Some(30);
        cfg
    }

    /// Pins a worker that would record erasures under a key anyone knows.
    #[test]
    fn a_missing_or_placeholder_ledger_key_is_refused() {
        ledger_key(&base()).expect("a random key is accepted");
        for key in [
            "",
            "not base64",
            "AAAA",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        ] {
            let cfg = PrivacyConfig {
                ledger_key: SecretString::from(key.to_owned()),
                ..base()
            };
            assert!(ledger_key(&cfg).is_err(), "{key:?} was accepted");
        }
    }

    #[test]
    fn the_defaults_validate() {
        validate(&base()).expect("defaults are valid");
        section_settings(&base()).expect("defaults are valid");
        erase_settings(&base()).expect("defaults are valid");
        archive(&base()).expect("defaults are valid");
    }

    #[test]
    fn a_volume_cap_below_four_parts_is_refused() {
        let capped = |volume_max_bytes| {
            let mut cfg = base();
            cfg.archive.volume_max_bytes = volume_max_bytes;
            cfg
        };
        let part_bytes = base().host.part_bytes;
        assert!(archive(&capped(part_bytes * 4 - 1)).is_err());
        archive(&capped(part_bytes * 4)).expect("exactly four parts");
    }

    /// Pins a long lease that a blob sweep could outrun: a writer that lost its lease would find
    /// its part deleted under it.
    #[test]
    fn a_lease_longer_than_the_sweep_delay_allows_is_refused() {
        let mut cfg = base();
        cfg.profile.lease = Duration::from_hours(1);
        assert!(validate(&cfg).is_err());
    }

    #[test]
    fn zero_settings_are_refused() {
        let mut cfg = base();
        cfg.host.part_rows = 0;
        assert!(section_settings(&cfg).is_err());
        let mut cfg = base();
        cfg.host.erase_batch_rows = 0;
        assert!(erase_settings(&cfg).is_err());
        let mut cfg = base();
        cfg.profile.classes.clear();
        assert!(validate(&cfg).is_err());
    }
}
