//! Module declarations only.
//!
//! * `spec`: what the code must do. A person approves it, then it is locked.
//! * `limiter`: the code.
//! * `harnesses`: the proofs Kani runs.

pub mod harnesses;
pub mod limiter;
pub mod spec;
