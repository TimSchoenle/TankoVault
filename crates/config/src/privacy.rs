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

/// Which store export parts, sealed volumes and the erasure ledger live in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize, Describe)]
#[serde(rename_all = "lowercase")]
pub enum BlobBackend {
    /// A directory, `privacy.blob_root`, shared by the `privacy` service and the API, so both
    /// must run on one host or share a volume.
    #[default]
    Filesystem,
    /// An S3-compatible bucket, so the two can run on different hosts.
    S3,
}

/// The blob store export output and the erasure ledger are kept in. The same settings on
/// `privacy` and `api`.
#[derive(Debug, Clone, Deserialize, Serialize, Describe)]
pub struct PrivacyBlobConfig {
    /// `filesystem` keeps blobs under `privacy.blob_root`; `s3` keeps them in the bucket below.
    #[config(values)]
    #[serde(default)]
    pub backend: BlobBackend,
    /// Base URL of the S3 service, such as `https://s3.eu-central-1.amazonaws.com` or
    /// `http://rustfs:9000`; such a service root needs `path_style = true`, and without it the
    /// endpoint must be the bucket's own URL. Empty uses AWS's endpoint for the region.
    /// `http://` only on a private network: the bucket holds subject data.
    #[serde(default)]
    pub endpoint: Option<String>,
    /// Signing region.
    #[serde(default = "PrivacyBlobConfig::default_region")]
    pub region: String,
    /// Bucket the blobs go into. It must exist. Required with `backend = "s3"`.
    #[serde(default)]
    pub bucket: String,
    /// Address the bucket in the path instead of the host name. Required when `endpoint` is a
    /// service root rather than the bucket's own URL, as with most self-hosted servers.
    #[serde(default)]
    pub path_style: bool,
    /// Access key id. Required with `backend = "s3"`.
    #[config(secret)]
    #[serde(default, skip_serializing)]
    pub access_key_id: SecretString,
    /// Secret access key. Required with `backend = "s3"`.
    #[config(secret)]
    #[serde(default, skip_serializing)]
    pub secret_access_key: SecretString,
    /// Key prefix every blob is stored under, so one bucket can serve several deployments:
    /// lowercase letters, digits, `.`, `_`, `-` and `/`.
    #[serde(default)]
    pub prefix: Option<String>,
}

impl Default for PrivacyBlobConfig {
    // By hand, not derived: an omitted `blob` table must get the same region as an empty one.
    fn default() -> Self {
        Self {
            backend: BlobBackend::default(),
            endpoint: None,
            region: Self::default_region(),
            bucket: String::new(),
            path_style: false,
            access_key_id: SecretString::default(),
            secret_access_key: SecretString::default(),
            prefix: None,
        }
    }
}

impl PrivacyBlobConfig {
    fn default_region() -> String {
        "us-east-1".to_owned()
    }

    /// Refuses `backend = "s3"` without a bucket or either credential.
    ///
    /// # Errors
    /// [`ConfigError::Invalid`] naming the missing key.
    pub fn validate(&self) -> Result<(), ConfigError> {
        use secrecy::ExposeSecret as _;

        if self.backend != BlobBackend::S3 {
            return Ok(());
        }
        let missing = [
            ("privacy.blob.bucket", self.bucket.trim().is_empty()),
            (
                "privacy.blob.access_key_id",
                self.access_key_id.expose_secret().is_empty(),
            ),
            (
                "privacy.blob.secret_access_key",
                self.secret_access_key.expose_secret().is_empty(),
            ),
        ];
        match missing.iter().find(|(_, empty)| *empty) {
            Some((key, _)) => Err(ConfigError::Invalid(format!(
                "{key} is required with privacy.blob.backend = \"s3\""
            ))),
            None => Ok(()),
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
    /// The blob store: this directory, or an S3-compatible bucket.
    #[serde(default)]
    #[config(nested)]
    pub blob: PrivacyBlobConfig,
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
    /// Base64 (standard alphabet) key, at least 32 bytes, the erasure ledger digests account ids
    /// under. Required: the service refuses to start without a usable one. Never reuse the
    /// password pepper; losing it stops `reapply-erasures` from recognising erased accounts.
    #[config(secret)]
    #[serde(default, skip_serializing)]
    pub ledger_key: SecretString,
    /// Days an erasure ledger entry is kept. At least `backup_retention_days`, so no backup that
    /// could bring an erased account back outlives the entry that erases it again.
    #[serde(default = "PrivacyWorkerConfig::default_ledger_retention_days")]
    #[config(range(min = 1))]
    pub ledger_retention_days: u64,
    /// Days the operator keeps database backups. Required, with no default: only the operator
    /// knows it, and the ledger's retention is checked against it.
    #[serde(default)]
    pub backup_retention_days: Option<u64>,
    /// Most rows one erase batch deletes; each batch is its own short transaction.
    #[serde(default = "PrivacyWorkerConfig::default_erase_batch_rows")]
    #[config(range(min = 1))]
    pub erase_batch_rows: u64,
    /// Milliseconds an erase batch waits for a lock before it gives up and its task retries.
    #[serde(default = "PrivacyWorkerConfig::default_erase_lock_timeout_ms")]
    #[config(range(min = 1))]
    pub erase_lock_timeout_ms: u64,
    /// Seconds between passes that copy erasure ledger rows missing from the blob-store ledger,
    /// sweep expired entries and audit failed erasures.
    #[serde(default = "PrivacyWorkerConfig::default_reconcile_interval_secs")]
    #[config(range(min = 1))]
    pub reconcile_interval_secs: u64,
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
    fn default_ledger_retention_days() -> u64 {
        400
    }
    fn default_erase_batch_rows() -> u64 {
        1_000
    }
    fn default_erase_lock_timeout_ms() -> u64 {
        2_000
    }
    fn default_reconcile_interval_secs() -> u64 {
        300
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
            blob: PrivacyBlobConfig::default(),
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
            ledger_key: SecretString::default(),
            ledger_retention_days: Self::default_ledger_retention_days(),
            backup_retention_days: None,
            erase_batch_rows: Self::default_erase_batch_rows(),
            erase_lock_timeout_ms: Self::default_erase_lock_timeout_ms(),
            reconcile_interval_secs: Self::default_reconcile_interval_secs(),
        }
    }

    /// Refuses a ledger retention shorter than the stated backup retention, or no stated backup
    /// retention at all.
    ///
    /// # Errors
    /// [`ConfigError::Invalid`] naming the key.
    pub fn validate_erasure(&self) -> Result<(), ConfigError> {
        self.blob.validate()?;
        let Some(backups) = self.backup_retention_days else {
            return Err(ConfigError::Invalid(
                "privacy.backup_retention_days is required: set it to the number of days your \
                 database backups are kept"
                    .to_owned(),
            ));
        };
        if self.ledger_retention_days < backups {
            return Err(ConfigError::Invalid(format!(
                "privacy.ledger_retention_days ({}) must be at least \
                 privacy.backup_retention_days ({backups}): a restored backup older than the \
                 ledger would bring erased accounts back with nothing to erase them again",
                self.ledger_retention_days
            )));
        }
        if self.erase_batch_rows == 0 || self.erase_lock_timeout_ms == 0 {
            return Err(ConfigError::Invalid(
                "privacy.erase_batch_rows and privacy.erase_lock_timeout_ms must be at least 1"
                    .to_owned(),
            ));
        }
        if self.reconcile_interval_secs == 0 {
            return Err(ConfigError::Invalid(
                "privacy.reconcile_interval_secs must be at least 1".to_owned(),
            ));
        }
        Ok(())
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
    /// The blob store: the directory above, or the `privacy` service's S3-compatible bucket.
    #[serde(default)]
    #[config(nested)]
    pub blob: PrivacyBlobConfig,
    /// Days between telling a subject that a restriction of processing will be lifted and the
    /// lift taking effect (GDPR Art. 18(3)). 1 to 90.
    #[serde(default = "PrivacyJobsConfig::default_restriction_lift_notice_days")]
    #[config(range(min = 1, max = 90))]
    pub restriction_lift_notice_days: u64,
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
    fn default_restriction_lift_notice_days() -> u64 {
        14
    }

    /// Every default, around the key set, which has none.
    #[must_use]
    pub fn with_kek(kek: KekConfig) -> Self {
        Self {
            max_attempts: Self::default_max_attempts(),
            ticket_ttl_secs: Self::default_ticket_ttl_secs(),
            blob_root: default_blob_root(),
            blob: PrivacyBlobConfig::default(),
            restriction_lift_notice_days: Self::default_restriction_lift_notice_days(),
            kek,
        }
    }

    /// Returns [`Self::restriction_lift_notice_days`] as a [`Duration`].
    #[must_use]
    pub fn restriction_lift_notice(&self) -> Duration {
        Duration::from_secs(
            self.restriction_lift_notice_days
                .saturating_mul(24 * 60 * 60),
        )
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
        self.blob.validate()?;
        if !(1..=90).contains(&self.restriction_lift_notice_days) {
            return Err(ConfigError::Invalid(
                "privacy.restriction_lift_notice_days must be between 1 and 90".to_owned(),
            ));
        }
        if (1..=3600).contains(&self.ticket_ttl_secs) {
            return Ok(());
        }
        Err(ConfigError::Invalid(
            "privacy.ticket_ttl_secs must be between 1 and 3600".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worker() -> PrivacyWorkerConfig {
        PrivacyWorkerConfig::with_kek(KekConfig {
            current: "k1".to_owned(),
            keys: BTreeMap::new(),
        })
    }

    /// Pins a ledger swept before the backups that could resurrect what it records: a restore of
    /// such a backup would bring erased accounts back with no entry left to erase them again.
    #[test]
    fn the_ledger_must_outlive_the_backups() {
        let mut cfg = worker();
        assert!(
            cfg.validate_erasure().is_err(),
            "no stated backup retention"
        );
        cfg.backup_retention_days = Some(cfg.ledger_retention_days + 1);
        assert!(cfg.validate_erasure().is_err());
        cfg.backup_retention_days = Some(cfg.ledger_retention_days);
        assert!(cfg.validate_erasure().is_ok());
        cfg.erase_batch_rows = 0;
        assert!(cfg.validate_erasure().is_err());
    }

    /// Pins an S3 backend started without its bucket or a credential: every request would fail
    /// at run time instead of the service refusing to start.
    #[test]
    fn an_s3_backend_needs_a_bucket_and_both_credentials() {
        let mut blob = PrivacyBlobConfig {
            backend: BlobBackend::S3,
            ..PrivacyBlobConfig::default()
        };
        assert!(blob.validate().is_err());
        blob.bucket = "dsr".to_owned();
        blob.access_key_id = SecretString::from("id");
        assert!(blob.validate().is_err());
        blob.secret_access_key = SecretString::from("secret");
        assert!(blob.validate().is_ok());
        assert!(PrivacyBlobConfig::default().validate().is_ok());
    }

    /// Pins the region an omitted `blob` table gets: a derived `Default` left it empty, while an
    /// empty table got `us-east-1`, so the same deployment signed for two regions.
    #[test]
    fn an_omitted_and_an_empty_blob_table_get_the_same_region() {
        use serde::de::value::{Error, MapDeserializer};
        let table = |entries: Vec<(&'static str, &'static str)>| {
            PrivacyBlobConfig::deserialize(MapDeserializer::<_, Error>::new(entries.into_iter()))
                .expect("a blob table")
        };
        assert_eq!(PrivacyBlobConfig::default().region, "us-east-1");
        assert_eq!(
            table(Vec::new()).region,
            PrivacyBlobConfig::default().region
        );
        assert_eq!(worker().blob.region, "us-east-1");
        assert_eq!(
            table(vec![("region", "eu-central-1")]).region,
            "eu-central-1"
        );
    }
}
