//! Owns the library surface for the `privacy` service: its configuration root, the engine
//! settings derived from it, and the finisher the worker runs assemble and deliver tasks with.
//!
//! In a library so `config-contract` can reach [`config::Config`] and the tests can reach the
//! finisher without a database.

pub mod config;
pub mod engine;
pub mod finisher;
