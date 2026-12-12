//! Owns what the `privacy` binary reads from its configuration.
//!
//! In the library, like every service's root, because `config-contract` describes this image from
//! the very type the binary deserialises.

use serde::{Deserialize, Serialize};
use terrace_config::schema::Describe;

/// Top-level privacy worker config.
#[derive(Debug, Deserialize, Serialize, Describe)]
pub struct Config {
    /// Where the catalogue and the `tabula` job queue live, and how many connections this service
    /// may hold open.
    #[config(nested)]
    pub database: tankovault_config::DatabaseConfig,
    /// Log filter, log format and Sentry reporting.
    #[config(nested)]
    pub telemetry: tankovault_config::TelemetryConfig,
    /// The broker the live half of a notification is pushed through. Absent or unreachable, an
    /// export still completes and its notification waits in the inbox.
    #[serde(default)]
    #[config(nested)]
    pub nats: Option<tankovault_config::NatsConfig>,
    /// Where the API keeps rate-limit buckets and stream tickets, so an erasure can delete the
    /// subject's. Point it at the API's Redis; absent, there is nothing to delete, since every
    /// API replica then keeps them in its own memory, where they expire within minutes.
    #[serde(default)]
    #[config(nested)]
    pub redis: Option<tankovault_config::RedisConfig>,
    /// Internal-tier identity, read only for the broker's certificate material under
    /// `identity = "mtls"`: this service serves no internal route and calls no peer.
    #[serde(default)]
    #[config(nested)]
    pub internal: tankovault_config::InternalAuthConfig,
    /// The audit trail purges are recorded in.
    #[serde(default)]
    #[config(nested)]
    pub audit: tankovault_config::AuditConfig,
    /// The privacy engine: which tasks this worker runs, how many at once, and where and under
    /// which keys their output is written.
    #[serde(default)]
    #[config(nested)]
    pub privacy: tankovault_config::PrivacyConfig,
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
