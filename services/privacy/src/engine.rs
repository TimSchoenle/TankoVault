//! Owns turning [`PrivacyWorkerConfig`] into the engine's settings and the running worker.

use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, bail};
use dsr_blob::FsBlobStore;
use dsr_core::{TaskClass, WorkerProfile};
use dsr_runtime::{RuntimeConfig, SystemClock, Worker};
use dsr_store_pg::{PgJobStore, PgStoreConfig};
use tankovault_config::PrivacyWorkerConfig;
use tankovault_db::PgPool;
use tankovault_db::repo::privacy::sections::{self, HEAVY_CLASS, LIGHT_CLASS, SectionSettings};

use crate::finisher::PendingArchive;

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

/// Builds the worker over `pool`. Does not migrate: `bootstrap migrate` owns the `dsr` schema.
///
/// # Errors
/// Any invalid setting above, a section registry that will not build, or a blob root that cannot
/// be created.
pub fn worker(cfg: &PrivacyWorkerConfig, pool: PgPool) -> anyhow::Result<Worker> {
    let profile = profile(cfg)?;
    let runtime = runtime(cfg)?;
    let registry = sections::registry(pool.clone(), section_settings(cfg)?)
        .context("building the export section registry")?;
    let store = PgJobStore::new(pool, store(cfg)?);
    let blobs = FsBlobStore::new(&cfg.blob_root)
        .with_context(|| format!("opening the blob root {:?}", cfg.blob_root))?;
    Ok(Worker::new(
        Arc::new(store),
        Arc::new(blobs),
        registry,
        profile,
        Arc::new(SystemClock),
        runtime,
    )
    .with_finisher(Arc::new(PendingArchive)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_config_builds_a_valid_profile() {
        let cfg = PrivacyWorkerConfig::default();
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
        let cfg = PrivacyWorkerConfig::default();
        let runtime = runtime(&cfg).expect("defaults are valid");
        assert_eq!(runtime.heavy_cost, cfg.heavy_cost);
        assert_eq!(runtime.light_class.as_str(), LIGHT_CLASS);
        assert_eq!(runtime.heavy_class.as_str(), HEAVY_CLASS);
    }

    #[test]
    fn a_long_lease_stretches_the_blob_sweep_delay() {
        let cfg = PrivacyWorkerConfig {
            lease_secs: 3_600,
            ..PrivacyWorkerConfig::default()
        };
        let runtime = runtime(&cfg).expect("valid");
        assert!(runtime.blob_sweep_delay > Duration::from_secs(3_600) + runtime.settle_timeout);
    }

    #[test]
    fn zero_and_duplicate_settings_are_refused() {
        let base = PrivacyWorkerConfig::default;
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
