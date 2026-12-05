//! Compiles the `minimal` example as a module so its own regression tests run with the crate's.
//!
//! Not `[[example]] test = true`: the Docker build deletes `examples/` before `cargo chef
//! prepare`, which then fails on any manifest that declares a target there.

#[expect(dead_code, reason = "`main` only runs as the example binary")]
#[path = "../examples/minimal.rs"]
mod minimal;
