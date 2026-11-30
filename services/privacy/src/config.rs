//! Owns what the `privacy` binary reads from its configuration.
//!
//! In the library, like every service's root, because `config-contract` describes this image from
//! the very type the binary deserialises.

use serde::{Deserialize, Serialize};
use terrace_config::schema::Describe;

/// Top-level privacy worker config.
#[derive(Debug, Deserialize, Serialize, Describe)]
pub struct Config {
    /// Where the catalogue and the `dsr` job queue live, and how many connections this service
    /// may hold open.
    #[config(nested)]
    pub database: tankovault_config::DatabaseConfig,
    /// Log filter, log format and Sentry reporting.
    #[config(nested)]
    pub telemetry: tankovault_config::TelemetryConfig,
    /// Which export tasks this worker runs, how many at once, and where their parts are written.
    #[serde(default)]
    #[config(nested)]
    pub privacy: tankovault_config::PrivacyWorkerConfig,
    /// Ops listener binding: probes and the metrics scrape, no delivery contract.
    #[serde(default = "default_bind")]
    pub bind_addr: String,
    /// Edge hardening for the ops listener.
    #[serde(default)]
    #[config(nested)]
    pub security: tankovault_config::SecurityConfig,
    /// Prometheus metrics. Togglable; disabling installs no recorder.
    #[serde(default)]
    #[config(nested)]
    pub metrics: tankovault_config::MetricsConfig,
}

fn default_bind() -> String {
    "0.0.0.0:8086".to_owned()
}
