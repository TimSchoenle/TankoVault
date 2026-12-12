//! Owns the library surface for the `privacy` service: its configuration root, the engine
//! settings derived from it, the finisher the worker runs assemble and deliver tasks with, the
//! purge audit, and the supervision that ties the worker to its ops listener.
//!
//! In a library so `config-contract` can reach [`config::Config`] and the tests can run an engine
//! without the binary.

pub mod blobs;
pub mod config;
pub mod delivery;
pub mod engine;
pub mod erasure;
pub mod finisher;
pub mod purge_audit;
pub mod reapply;
pub mod supervise;
pub mod upkeep;
