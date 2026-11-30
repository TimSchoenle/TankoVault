//! Owns the library surface for the `privacy` service: its configuration root, the engine
//! settings derived from it, the finisher the worker runs assemble and deliver tasks with, and
//! the supervision that ties the worker to its ops listener.
//!
//! In a library so `config-contract` can reach [`config::Config`] and the tests can reach the
//! finisher without a database.

pub mod config;
pub mod engine;
pub mod finisher;
pub mod supervise;
