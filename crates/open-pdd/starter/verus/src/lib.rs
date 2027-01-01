//! Module declarations only.
//!
//! * `spec`: what the code must do. A person approves it, then it is locked.
//! * `spec_proofs`: worked examples and properties of the spec, also locked.
//! * `verified`: the code and its proof.
//! * `shell`: plain Rust that no proof covers. Tests and a person check it.

pub mod shell;
pub mod spec;
mod spec_proofs;
pub mod verified;
