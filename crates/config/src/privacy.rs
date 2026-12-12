//! The privacy engine's settings (tabula's own types) and the host's around them, one block read
//! by `api` and `privacy` alike.

use std::num::NonZeroU32;
use std::time::Duration;

use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tabula_archive::{ArchiveSettings, ChannelKind, DeliverySettings, KeyRingSettings, Terms};
use tabula_blob::BlobStoreSettings;
use tabula_core::{DeliveryFormat, TaskClass, WorkerProfile};
use tabula_runtime::{RuntimeConfig, SweeperConfig};
use tabula_store_pg::PgStoreConfig;
use terrace_config::schema::Describe;

use crate::ConfigError;

/// The task class erasure and export jobs are planned and finished in.
pub(crate) const CONTROL_CLASS: &str = "privacy.control";
/// The task class small partitions run in.
pub(crate) const LIGHT_CLASS: &str = "privacy.light";
/// The task class partitions above `privacy.worker.heavy_cost` run in.
pub(crate) const HEAVY_CLASS: &str = "privacy.heavy";
/// Seconds in a day, for the day-counted settings; saturating in seconds, as `from_hours` panics
/// once the seconds overflow.
const SECS_PER_DAY: u64 = 24 * 60 * 60;
/// Start of every export volume's file name.
pub(crate) const ARCHIVE_PREFIX: &str = "tankovault";

/// The privacy engine and the host's settings around it. The same block on `api`, which creates
/// jobs and serves downloads, and `privacy`, which runs them.
#[derive(Debug, Clone, Deserialize, Serialize, Describe)]
pub struct PrivacyConfig {
    /// The job store's tuning.
    #[serde(default)]
    #[config(nested)]
    pub store: tabula_store_pg::PgStoreConfig,
    /// What the `privacy` service claims: task classes, concurrency, cost ceiling and lease.
    #[serde(
        default = "defaults::profile",
        deserialize_with = "over_default::profile"
    )]
    #[config(nested)]
    pub profile: tabula_core::WorkerProfile,
    /// The `privacy` service's timings, and which partitions count as heavy.
    #[serde(
        default = "defaults::worker",
        deserialize_with = "over_default::worker"
    )]
    #[config(nested)]
    pub worker: tabula_runtime::RuntimeConfig,
    /// Where parts, volumes and the erasure ledger are stored. Holds subject data: only `privacy`
    /// writes it, only `api` also reads it.
    #[serde(default = "defaults::blob", deserialize_with = "over_default::blob")]
    #[config(nested)]
    pub blob: tabula_blob::BlobStoreSettings,
    /// The key-encryption keys, the same ring on `api` and `privacy`. With `dir`, a rotated
    /// mounted Secret is picked up without a restart.
    #[serde(default)]
    #[config(nested)]
    pub keys: tabula_archive::KeyRingSettings,
    /// How volumes are named, split and packaged. Only the `sealed` format, until `api` serves
    /// AES ZIPs.
    #[serde(
        default = "defaults::archive",
        deserialize_with = "over_default::archive"
    )]
    #[config(nested)]
    pub archive: tabula_archive::ArchiveSettings,
    /// How `api` hands volumes over. Only `host_stream`, until `api` serves presigned redirects;
    /// `redirect_ttl` is not read yet.
    #[serde(default)]
    #[config(nested)]
    pub delivery: tabula_archive::DeliverySettings,
    /// How long and how often a volume can be downloaded.
    #[serde(default = "defaults::terms", deserialize_with = "over_default::terms")]
    #[config(nested)]
    pub terms: tabula_archive::Terms,
    /// The sweeper's timings, and how long finished jobs are kept: 90 days here, also when
    /// `job_retention` is omitted, unlike tabula's own default of keeping every job.
    #[serde(
        default = "defaults::sweeper",
        deserialize_with = "over_default::sweeper"
    )]
    #[config(nested)]
    pub sweeper: tabula_runtime::SweeperConfig,
    /// Base64 (standard alphabet) key, at least 32 bytes, the erasure ledger digests subjects
    /// under. Required on `privacy`. Never reuse the password pepper; losing it stops
    /// `reapply-erasures` from recognising erased accounts.
    #[config(secret)]
    #[serde(default, skip_serializing)]
    pub ledger_key: SecretString,
    /// Base64 (standard alphabet) key, at least 32 bytes, download tickets are digested under
    /// (HMAC-SHA-256). Required on `api`.
    #[config(secret)]
    #[serde(default, skip_serializing)]
    pub ticket_key: SecretString,
    /// The host's own settings: sections, erasure batches, tickets, restrictions, retention.
    #[serde(default)]
    #[config(nested)]
    pub host: PrivacyHostConfig,
}

/// The host's settings around the engine.
#[derive(Debug, Clone, Deserialize, Serialize, Describe)]
pub struct PrivacyHostConfig {
    /// Most rows in one part file.
    #[serde(default = "defaults::part_rows")]
    #[config(range(min = 1))]
    pub part_rows: u64,
    /// Approximate most bytes in one part file, counted as stored row size.
    #[serde(default = "defaults::part_bytes")]
    #[config(range(min = 1))]
    pub part_bytes: u64,
    /// Most rows one erase batch deletes; each batch is its own short transaction.
    #[serde(default = "defaults::erase_batch_rows")]
    #[config(range(min = 1))]
    pub erase_batch_rows: u64,
    /// Milliseconds an erase batch waits for a lock before it gives up and its task retries.
    #[serde(default = "defaults::erase_lock_timeout_ms")]
    #[config(range(min = 1))]
    pub erase_lock_timeout_ms: u64,
    /// Attempts each task of a job `api` creates gets before the job fails.
    #[serde(default = "defaults::max_attempts")]
    #[config(range(min = 1))]
    pub max_attempts: u32,
    /// Seconds a download ticket can be redeemed for.
    #[serde(default = "defaults::ticket_ttl_secs")]
    #[config(range(min = 1, max = 3600))]
    pub ticket_ttl_secs: u64,
    /// Days between telling a subject that a restriction of processing will be lifted and the
    /// lift taking effect (GDPR Art. 18(3)).
    #[serde(default = "defaults::restriction_lift_notice_days")]
    #[config(range(min = 1, max = 90))]
    pub restriction_lift_notice_days: u64,
    /// Days an erasure ledger entry is kept. At least `backup_retention_days`, so no backup that
    /// could bring an erased account back outlives the entry that erases it again.
    #[serde(default = "defaults::ledger_retention_days")]
    #[config(range(min = 1))]
    pub ledger_retention_days: u64,
    /// Days the operator keeps database backups. Required on `privacy`, with no default: only the
    /// operator knows it, and the ledger's retention is checked against it.
    #[serde(default)]
    pub backup_retention_days: Option<u64>,
    /// Seconds between passes that copy the erasure ledger into the blob store, lift due
    /// restrictions and audit failed erasures.
    #[serde(default = "defaults::upkeep_interval_secs")]
    #[config(range(min = 1))]
    pub upkeep_interval_secs: u64,
}

mod defaults {
    use super::{
        ARCHIVE_PREFIX, ArchiveSettings, BlobStoreSettings, CONTROL_CLASS, Duration, HEAVY_CLASS,
        LIGHT_CLASS, NonZeroU32, RuntimeConfig, SweeperConfig, TaskClass, Terms, WorkerProfile,
    };

    pub(super) fn profile() -> WorkerProfile {
        WorkerProfile::new(
            [CONTROL_CLASS, LIGHT_CLASS, HEAVY_CLASS]
                .into_iter()
                .map(|c| TaskClass::new(c).expect("a valid class constant"))
                .collect(),
            NonZeroU32::new(4).expect("nonzero"),
            1_000_000,
            Duration::from_mins(1),
        )
    }
    pub(super) fn worker() -> RuntimeConfig {
        RuntimeConfig::new(
            TaskClass::new(LIGHT_CLASS).expect("a valid class constant"),
            TaskClass::new(HEAVY_CLASS).expect("a valid class constant"),
            50_000,
        )
    }
    pub(super) fn blob() -> BlobStoreSettings {
        BlobStoreSettings::filesystem("/var/lib/tankovault/privacy").with_fanout(true)
    }
    pub(super) fn archive() -> ArchiveSettings {
        ArchiveSettings::new(ARCHIVE_PREFIX, 1024 * 1024 * 1024)
    }
    pub(super) fn terms() -> Terms {
        Terms::new(Duration::from_hours(7 * 24), 5)
    }
    pub(super) fn sweeper() -> SweeperConfig {
        SweeperConfig::new(Duration::from_mins(5), Duration::from_hours(24))
            .with_job_retention(Duration::from_hours(90 * 24))
    }
    pub(super) const fn part_rows() -> u64 {
        10_000
    }
    pub(super) const fn part_bytes() -> u64 {
        16 * 1024 * 1024
    }
    pub(super) const fn erase_batch_rows() -> u64 {
        1_000
    }
    pub(super) const fn erase_lock_timeout_ms() -> u64 {
        2_000
    }
    pub(super) const fn max_attempts() -> u32 {
        5
    }
    pub(super) const fn ticket_ttl_secs() -> u64 {
        60
    }
    pub(super) const fn restriction_lift_notice_days() -> u64 {
        14
    }
    pub(super) const fn ledger_retention_days() -> u64 {
        400
    }
    pub(super) const fn upkeep_interval_secs() -> u64 {
        300
    }
}

/// Reads a section over the host's default for it, so a lone `PROFILE__LEASE=2m` keeps
/// the profile's classes and an omitted `blob.fanout` stays on (D4) instead of tabula's `false`.
mod over_default {
    use serde::de::{DeserializeOwned, Error as _};
    use serde::{Deserialize, Deserializer, Serialize};
    use serde_json::Value;

    use super::{ArchiveSettings, BlobStoreSettings, RuntimeConfig, SweeperConfig, Terms};
    use super::{WorkerProfile, defaults};

    fn merged<'de, D, T>(deserializer: D, default: fn() -> T) -> Result<T, D::Error>
    where
        D: Deserializer<'de>,
        T: Serialize + DeserializeOwned,
    {
        let given = Value::deserialize(deserializer)?;
        let mut section = serde_json::to_value(default()).map_err(D::Error::custom)?;
        overlay(&mut section, given);
        serde_json::from_value(section).map_err(D::Error::custom)
    }

    /// Writes `given` over `base`, key by key in tables and whole elsewhere.
    fn overlay(base: &mut Value, given: Value) {
        match (base, given) {
            (Value::Object(base), Value::Object(given)) => {
                for (key, value) in given {
                    overlay(base.entry(key).or_insert(Value::Null), value);
                }
            }
            (base, given) => *base = given,
        }
    }

    pub(super) fn profile<'de, D: Deserializer<'de>>(d: D) -> Result<WorkerProfile, D::Error> {
        merged(d, defaults::profile)
    }
    pub(super) fn worker<'de, D: Deserializer<'de>>(d: D) -> Result<RuntimeConfig, D::Error> {
        merged(d, defaults::worker)
    }
    pub(super) fn blob<'de, D: Deserializer<'de>>(d: D) -> Result<BlobStoreSettings, D::Error> {
        merged(d, defaults::blob)
    }
    pub(super) fn archive<'de, D: Deserializer<'de>>(d: D) -> Result<ArchiveSettings, D::Error> {
        merged(d, defaults::archive)
    }
    pub(super) fn terms<'de, D: Deserializer<'de>>(d: D) -> Result<Terms, D::Error> {
        merged(d, defaults::terms)
    }
    pub(super) fn sweeper<'de, D: Deserializer<'de>>(d: D) -> Result<SweeperConfig, D::Error> {
        merged(d, defaults::sweeper)
    }
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            store: PgStoreConfig::default(),
            profile: defaults::profile(),
            worker: defaults::worker(),
            blob: defaults::blob(),
            keys: KeyRingSettings::default(),
            archive: defaults::archive(),
            delivery: DeliverySettings::default(),
            terms: defaults::terms(),
            sweeper: defaults::sweeper(),
            ledger_key: SecretString::default(),
            ticket_key: SecretString::default(),
            host: PrivacyHostConfig::default(),
        }
    }
}

impl Default for PrivacyHostConfig {
    fn default() -> Self {
        Self {
            part_rows: defaults::part_rows(),
            part_bytes: defaults::part_bytes(),
            erase_batch_rows: defaults::erase_batch_rows(),
            erase_lock_timeout_ms: defaults::erase_lock_timeout_ms(),
            max_attempts: defaults::max_attempts(),
            ticket_ttl_secs: defaults::ticket_ttl_secs(),
            restriction_lift_notice_days: defaults::restriction_lift_notice_days(),
            ledger_retention_days: defaults::ledger_retention_days(),
            backup_retention_days: None,
            upkeep_interval_secs: defaults::upkeep_interval_secs(),
        }
    }
}

impl PrivacyHostConfig {
    /// Returns [`Self::restriction_lift_notice_days`] as a [`Duration`].
    #[must_use]
    pub fn restriction_lift_notice(&self) -> Duration {
        Duration::from_secs(
            self.restriction_lift_notice_days
                .saturating_mul(SECS_PER_DAY),
        )
    }

    /// Returns [`Self::ticket_ttl_secs`] as a [`Duration`].
    #[must_use]
    pub fn ticket_ttl(&self) -> Duration {
        Duration::from_secs(self.ticket_ttl_secs)
    }

    /// Returns [`Self::ledger_retention_days`] as a [`Duration`].
    #[must_use]
    pub fn ledger_retention(&self) -> Duration {
        Duration::from_secs(self.ledger_retention_days.saturating_mul(SECS_PER_DAY))
    }
}

impl PrivacyConfig {
    /// Refuses what `api` cannot run with: a ticket lifetime outside `1..=3600` seconds, a
    /// lift notice outside `1..=90` days, no ticket key, or a format or channel it cannot serve.
    ///
    /// # Errors
    /// [`ConfigError::Invalid`] naming the key.
    //
    // The bounds are also published by `#[config(range(…))]`; change the two together.
    pub fn validate_api(&self) -> Result<(), ConfigError> {
        use secrecy::ExposeSecret as _;

        if !(1..=90).contains(&self.host.restriction_lift_notice_days) {
            return Err(invalid(
                "privacy.host.restriction_lift_notice_days must be between 1 and 90",
            ));
        }
        if !(1..=3600).contains(&self.host.ticket_ttl_secs) {
            return Err(invalid(
                "privacy.host.ticket_ttl_secs must be between 1 and 3600",
            ));
        }
        if self.host.max_attempts == 0 {
            return Err(invalid("privacy.host.max_attempts must be at least 1"));
        }
        if self.ticket_key.expose_secret().trim().is_empty() {
            return Err(invalid(
                "privacy.ticket_key is required: generate one with `openssl rand -base64 32`",
            ));
        }
        self.validate_served()
    }

    /// Refuses a volume format or delivery channel `api` does not serve yet: the export would
    /// finish and then never open.
    fn validate_served(&self) -> Result<(), ConfigError> {
        if self.archive.format != DeliveryFormat::Sealed {
            return Err(invalid(
                "privacy.archive.format must be `sealed`: the API does not serve AES ZIPs yet",
            ));
        }
        if self.delivery.channel != ChannelKind::HostStream {
            return Err(invalid(
                "privacy.delivery.channel must be `host_stream`: the API does not redirect yet",
            ));
        }
        Ok(())
    }

    /// Refuses what `privacy` cannot run with: no stated backup retention, a ledger retention
    /// shorter than it, a zero batch, lock timeout or interval, a lease too short for a
    /// heartbeat, or a format the API cannot serve.
    ///
    /// # Errors
    /// [`ConfigError::Invalid`] naming the key.
    pub fn validate_worker(&self) -> Result<(), ConfigError> {
        let host = &self.host;
        let Some(backups) = host.backup_retention_days else {
            return Err(invalid(
                "privacy.host.backup_retention_days is required: set it to the number of days \
                 your database backups are kept",
            ));
        };
        if host.ledger_retention_days < backups {
            return Err(ConfigError::Invalid(format!(
                "privacy.host.ledger_retention_days ({}) must be at least \
                 privacy.host.backup_retention_days ({backups}): a restored backup older than \
                 the ledger would bring erased accounts back with nothing to erase them again",
                host.ledger_retention_days
            )));
        }
        for (key, value) in [
            ("privacy.host.part_rows", host.part_rows),
            ("privacy.host.part_bytes", host.part_bytes),
            ("privacy.host.erase_batch_rows", host.erase_batch_rows),
            (
                "privacy.host.erase_lock_timeout_ms",
                host.erase_lock_timeout_ms,
            ),
            (
                "privacy.host.upkeep_interval_secs",
                host.upkeep_interval_secs,
            ),
        ] {
            if value == 0 {
                return Err(ConfigError::Invalid(format!("{key} must be at least 1")));
            }
        }
        // The worker heartbeats every third of the lease; a zero heartbeat passes tabula's
        // profile check and only fails once the worker runs.
        if (self.profile.lease / 3).is_zero() {
            return Err(invalid(
                "privacy.profile.lease is too short: the heartbeat is a third of it",
            ));
        }
        self.validate_served()
    }
}

fn invalid(message: &str) -> ConfigError {
    ConfigError::Invalid(message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins a ledger swept before the backups that could resurrect what it records: a restore of
    /// such a backup would bring erased accounts back with no entry left to erase them again.
    #[test]
    fn the_ledger_must_outlive_the_backups() {
        let mut cfg = PrivacyConfig::default();
        assert!(cfg.validate_worker().is_err(), "no stated backup retention");
        cfg.host.backup_retention_days = Some(cfg.host.ledger_retention_days + 1);
        assert!(cfg.validate_worker().is_err());
        cfg.host.backup_retention_days = Some(cfg.host.ledger_retention_days);
        assert!(cfg.validate_worker().is_ok());
        cfg.host.erase_batch_rows = 0;
        assert!(cfg.validate_worker().is_err());
    }

    /// Pins an API started without a ticket key: tickets would fall back to an unkeyed digest,
    /// which a leaked table row could be matched against.
    #[test]
    fn the_api_needs_a_ticket_key_and_bounded_lifetimes() {
        let mut cfg = PrivacyConfig::default();
        assert!(cfg.validate_api().is_err(), "no ticket key");
        cfg.ticket_key = SecretString::from("a key");
        assert!(cfg.validate_api().is_ok());
        cfg.host.ticket_ttl_secs = 3601;
        assert!(cfg.validate_api().is_err());
        cfg.host.ticket_ttl_secs = 60;
        cfg.host.restriction_lift_notice_days = 0;
        assert!(cfg.validate_api().is_err());
    }

    /// Pins the defaults the engine is built from: `KeyFanout` on (D4) and a 90-day job retention
    /// (D7), both decided for the cut-over and easy to lose in a refactor.
    #[test]
    fn the_defaults_fan_out_blobs_and_keep_jobs_for_ninety_days() {
        let cfg = PrivacyConfig::default();
        assert!(cfg.blob.fanout);
        assert_eq!(
            cfg.sweeper.job_retention,
            Some(Duration::from_hours(90 * 24))
        );
        cfg.sweeper.validate().expect("default sweeper is valid");
        cfg.store.validate().expect("default store is valid");
        cfg.worker
            .validate(&cfg.profile)
            .expect("default runtime fits the default profile");
    }

    #[derive(Debug, Deserialize)]
    struct Sample {
        #[serde(default)]
        privacy: PrivacyConfig,
    }

    /// Pins partial sections: the Compose file sets only `BLOB__ROOT`, which made a `blob` table
    /// without the `backend` tabula requires, so neither service loaded its configuration. The
    /// same lost an omitted `fanout` to tabula's `false` (against D4), and broke a lone
    /// `PROFILE__LEASE`.
    #[test]
    fn a_partial_section_keeps_its_siblings_defaults() {
        terrace_config::testing::Harness::over(crate::terrace()).run(|jail| {
            jail.env_key("privacy.blob.root", "/srv/privacy");
            jail.env_key("privacy.profile.lease", "2m");
            jail.env_key("privacy.archive.compression_level", 3);
            jail.env_key("privacy.sweeper.drain", "10m");
            let cfg: Sample = crate::load()?;
            let privacy = cfg.privacy;
            assert_eq!(
                privacy.blob.root.as_deref(),
                Some(std::path::Path::new("/srv/privacy"))
            );
            assert_eq!(privacy.blob.backend, tabula_blob::Backend::Filesystem);
            assert!(privacy.blob.fanout, "fanout stays on unless set off");
            assert_eq!(privacy.profile.lease, Duration::from_mins(2));
            assert_eq!(privacy.profile.classes, defaults::profile().classes);
            assert_eq!(privacy.archive.prefix, ARCHIVE_PREFIX);
            assert_eq!(privacy.archive.compression_level, 3);
            assert_eq!(
                privacy.sweeper.job_retention,
                Some(Duration::from_hours(90 * 24))
            );
            Ok(())
        });
    }

    #[test]
    fn an_explicit_fanout_off_is_kept() {
        terrace_config::testing::Harness::over(crate::terrace()).run(|jail| {
            jail.env_key("privacy.blob.fanout", false);
            let cfg: Sample = crate::load()?;
            assert!(!cfg.privacy.blob.fanout);
            Ok(())
        });
    }

    /// Pins a format or channel the API cannot serve: the export finished and its download then
    /// failed on every ticket.
    #[test]
    fn only_what_the_api_serves_is_accepted() {
        let mut cfg = PrivacyConfig {
            ticket_key: SecretString::from("a key"),
            ..PrivacyConfig::default()
        };
        cfg.host.backup_retention_days = Some(30);
        cfg.archive.format = DeliveryFormat::AesZip;
        assert!(cfg.validate_api().is_err());
        assert!(cfg.validate_worker().is_err());
        cfg.archive.format = DeliveryFormat::Sealed;
        cfg.delivery.channel = ChannelKind::PresignedRedirect;
        assert!(cfg.validate_api().is_err());
    }

    /// Pins the day-counted conversions: a huge ledger retention passed validation and then
    /// panicked in `Duration::from_hours` once the seconds overflowed.
    #[test]
    fn a_huge_retention_saturates_instead_of_panicking() {
        let mut host = PrivacyHostConfig {
            ledger_retention_days: 213_503_982_334_602,
            ..PrivacyHostConfig::default()
        };
        assert_eq!(host.ledger_retention(), Duration::from_secs(u64::MAX));
        host.restriction_lift_notice_days = u64::MAX;
        assert_eq!(
            host.restriction_lift_notice(),
            Duration::from_secs(u64::MAX)
        );
    }

    /// Pins a lease too short for a heartbeat: validation passed and the worker then refused to
    /// claim anything.
    #[test]
    fn a_lease_too_short_for_a_heartbeat_is_refused() {
        let mut cfg = PrivacyConfig::default();
        cfg.host.backup_retention_days = Some(30);
        cfg.validate_worker().expect("defaults pass");
        cfg.profile.lease = Duration::from_nanos(2);
        assert!(cfg.validate_worker().is_err());
    }
}
