//! Worker runtime for the data-subject-request engine: profiles, claims, heartbeats, retries and shutdown.

mod extract;
pub mod metrics;
mod worker;

pub use worker::{Finisher, NoopFinisher, RuntimeConfig, SystemClock, Worker, WorkerError};
