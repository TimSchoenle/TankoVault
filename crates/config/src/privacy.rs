//! Data-subject-request export settings: the privacy worker's, and the API's for creating jobs.

use std::collections::BTreeMap;
use std::time::Duration;

use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use terrace_config::schema::Describe;

use crate::ConfigError;

/// The key-encryption keys export volumes are sealed under. The same set on `privacy`, which
/// seals, and `api`, which opens; both refuse to start without a usable current key.
#[derive(Debug, Clone, Deserialize, Serialize, Describe)]
pub struct KekConfig {
    /// Id of the key that seals new volumes.
    pub current: String,
    /// Base64 (standard alphabet) 32-byte keys by id. Keep a previous key until every volume it
    /// sealed has expired. An id with an empty value counts as not set.
    #[config(secret)]
    #[serde(default, skip_serializing)]
    pub keys: BTreeMap<String, SecretString>,
}

/// How large an export volume grows.
#[derive(Debug, Clone, Deserialize, Serialize, Describe)]
pub struct PrivacyArchiveConfig {
    /// Most bytes in one volume. At least four times `privacy.part_bytes`.
    #[serde(default = "PrivacyArchiveConfig::default_volume_max_bytes")]
    pub volume_max_bytes: u64,
}

impl PrivacyArchiveConfig {
    fn default_volume_max_bytes() -> u64 {
        1024 * 1024 * 1024
    }
}

impl Default for PrivacyArchiveConfig {
    fn default() -> Self {
        Self {
            volume_max_bytes: Self::default_volume_max_bytes(),
        }
    }
}

fn default_blob_root() -> String {
    "/var/lib/tankovault/privacy".to_owned()
}

/// The `privacy` service's worker: which tasks it runs, how many at once, and where parts go.
#[derive(Debug, Clone, Deserialize, Serialize, Describe)]
pub struct PrivacyWorkerConfig {
    /// Task classes this worker claims: `privacy.control`, `privacy.light`, `privacy.heavy`.
    #[serde(default = "PrivacyWorkerConfig::default_classes")]
    pub classes: Vec<String>,
    /// Tasks run at once.
    #[serde(default = "PrivacyWorkerConfig::default_concurrency")]
    pub concurrency: u32,
    /// Largest partition, in estimated rows, this worker claims.
    #[serde(default = "PrivacyWorkerConfig::default_max_task_cost")]
    pub max_task_cost: u64,
    /// Seconds a claimed task is leased for before another worker may take it over.
    #[serde(default = "PrivacyWorkerConfig::default_lease_secs")]
    pub lease_secs: u64,
    /// Directory that holds part files and sealed volumes. It holds subject data: only this
    /// service may write it, and only the API may also read it.
    #[serde(default = "default_blob_root")]
    pub blob_root: String,
    /// Most rows in one part file.
    #[serde(default = "PrivacyWorkerConfig::default_part_rows")]
    pub part_rows: u64,
    /// Approximate most bytes in one part file, counted as stored row size.
    #[serde(default = "PrivacyWorkerConfig::default_part_bytes")]
    pub part_bytes: u64,
    /// Partitions estimated above this many rows go to the heavy class.
    #[serde(default = "PrivacyWorkerConfig::default_heavy_cost")]
    pub heavy_cost: u64,
    /// Most tasks of one job leased at once, so one job cannot take every worker.
    #[serde(default = "PrivacyWorkerConfig::default_max_in_flight_per_job")]
    pub max_in_flight_per_job: u32,
    /// The keys export volumes are sealed under.
    #[config(nested)]
    pub kek: KekConfig,
    /// How large an export volume grows.
    #[serde(default)]
    #[config(nested)]
    pub archive: PrivacyArchiveConfig,
    /// Seconds a finished export stays downloadable.
    #[serde(default = "PrivacyWorkerConfig::default_artifact_ttl_secs")]
    #[config(range(min = 1))]
    pub artifact_ttl_secs: u64,
    /// Downloads each volume allows.
    #[serde(default = "PrivacyWorkerConfig::default_max_downloads")]
    #[config(range(min = 1))]
    pub max_downloads: u32,
    /// Seconds between sweeps for expired and orphaned blobs.
    #[serde(default = "PrivacyWorkerConfig::default_sweeper_interval_secs")]
    #[config(range(min = 1))]
    pub sweeper_interval_secs: u64,
    /// Seconds before a blob nothing refers to is deleted. At least an hour.
    #[serde(default = "PrivacyWorkerConfig::default_orphan_grace_secs")]
    #[config(range(min = 3600))]
    pub orphan_grace_secs: u64,
}

impl PrivacyWorkerConfig {
    fn default_classes() -> Vec<String> {
        vec![
            "privacy.control".to_owned(),
            "privacy.light".to_owned(),
            "privacy.heavy".to_owned(),
        ]
    }
    fn default_concurrency() -> u32 {
        4
    }
    fn default_max_task_cost() -> u64 {
        1_000_000
    }
    fn default_lease_secs() -> u64 {
        60
    }
    fn default_part_rows() -> u64 {
        10_000
    }
    fn default_part_bytes() -> u64 {
        16 * 1024 * 1024
    }
    fn default_heavy_cost() -> u64 {
        50_000
    }
    fn default_max_in_flight_per_job() -> u32 {
        4
    }
    fn default_artifact_ttl_secs() -> u64 {
        7 * 24 * 60 * 60
    }
    fn default_max_downloads() -> u32 {
        5
    }
    fn default_sweeper_interval_secs() -> u64 {
        300
    }
    fn default_orphan_grace_secs() -> u64 {
        24 * 60 * 60
    }

    /// Every default, around the key set, which has none.
    #[must_use]
    pub fn with_kek(kek: KekConfig) -> Self {
        Self {
            classes: Self::default_classes(),
            concurrency: Self::default_concurrency(),
            max_task_cost: Self::default_max_task_cost(),
            lease_secs: Self::default_lease_secs(),
            blob_root: default_blob_root(),
            part_rows: Self::default_part_rows(),
            part_bytes: Self::default_part_bytes(),
            heavy_cost: Self::default_heavy_cost(),
            max_in_flight_per_job: Self::default_max_in_flight_per_job(),
            kek,
            archive: PrivacyArchiveConfig::default(),
            artifact_ttl_secs: Self::default_artifact_ttl_secs(),
            max_downloads: Self::default_max_downloads(),
            sweeper_interval_secs: Self::default_sweeper_interval_secs(),
            orphan_grace_secs: Self::default_orphan_grace_secs(),
        }
    }
}

/// Export jobs the API creates, and the downloads it serves.
#[derive(Debug, Clone, Deserialize, Serialize, Describe)]
pub struct PrivacyJobsConfig {
    /// Attempts each task of a job gets before the job fails.
    #[serde(default = "PrivacyJobsConfig::default_max_attempts")]
    pub max_attempts: u32,
    /// Seconds a download ticket can be redeemed for.
    #[serde(default = "PrivacyJobsConfig::default_ticket_ttl_secs")]
    #[config(range(min = 1, max = 3600))]
    pub ticket_ttl_secs: u64,
    /// Directory the `privacy` service writes sealed volumes to. Read only.
    #[serde(default = "default_blob_root")]
    pub blob_root: String,
    /// The keys export volumes are sealed under.
    #[config(nested)]
    pub kek: KekConfig,
}

impl PrivacyJobsConfig {
    fn default_max_attempts() -> u32 {
        5
    }
    fn default_ticket_ttl_secs() -> u64 {
        60
    }

    /// Every default, around the key set, which has none.
    #[must_use]
    pub fn with_kek(kek: KekConfig) -> Self {
        Self {
            max_attempts: Self::default_max_attempts(),
            ticket_ttl_secs: Self::default_ticket_ttl_secs(),
            blob_root: default_blob_root(),
            kek,
        }
    }

    /// Returns [`Self::ticket_ttl_secs`] as a [`Duration`].
    #[must_use]
    pub fn ticket_ttl(&self) -> Duration {
        Duration::from_secs(self.ticket_ttl_secs)
    }

    /// Refuses a ticket lifetime outside `1..=3600` seconds: a ticket is a credential in a URL.
    ///
    /// # Errors
    /// [`ConfigError::Invalid`] naming the key.
    //
    // The bounds are also published by `#[config(range(…))]`; change the two together.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if (1..=3600).contains(&self.ticket_ttl_secs) {
            return Ok(());
        }
        Err(ConfigError::Invalid(
            "privacy.ticket_ttl_secs must be between 1 and 3600".to_owned(),
        ))
    }
}
