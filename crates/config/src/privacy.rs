//! Data-subject-request export settings: the privacy worker's, and the API's for creating jobs.

use serde::{Deserialize, Serialize};
use terrace_config::schema::Describe;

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
    /// Directory that holds part files. Owned by this service alone: it holds subject data.
    #[serde(default = "PrivacyWorkerConfig::default_blob_root")]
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
    fn default_blob_root() -> String {
        "/var/lib/tankovault/privacy".to_owned()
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
}

impl Default for PrivacyWorkerConfig {
    fn default() -> Self {
        Self {
            classes: Self::default_classes(),
            concurrency: Self::default_concurrency(),
            max_task_cost: Self::default_max_task_cost(),
            lease_secs: Self::default_lease_secs(),
            blob_root: Self::default_blob_root(),
            part_rows: Self::default_part_rows(),
            part_bytes: Self::default_part_bytes(),
            heavy_cost: Self::default_heavy_cost(),
            max_in_flight_per_job: Self::default_max_in_flight_per_job(),
        }
    }
}

/// Export jobs the API creates.
#[derive(Debug, Clone, Deserialize, Serialize, Describe)]
pub struct PrivacyJobsConfig {
    /// Attempts each task of a job gets before the job fails.
    #[serde(default = "PrivacyJobsConfig::default_max_attempts")]
    pub max_attempts: u32,
}

impl PrivacyJobsConfig {
    fn default_max_attempts() -> u32 {
        5
    }
}

impl Default for PrivacyJobsConfig {
    fn default() -> Self {
        Self {
            max_attempts: Self::default_max_attempts(),
        }
    }
}
