//! open-pdd example: one sector's side of passing control with numbered
//! grants.
//!
//! ILLUSTRATIVE ONLY: a synthetic protocol, not based on any real procedure.
//!
//! * `spec`: what the code must do. It restates, for one sector, the actions
//!   of the design in `../design/grant.qnt`.
//! * `spec_proofs`: examples and lemmas about `spec`, checked by Verus.
//! * `verified`: the code, proved against `spec` by Verus. The same source is
//!   translated to Lean by Aeneas and proved to follow the design (`../link`).
//! * `shell`: plain Rust that turns bytes into grants and back. Not proved;
//!   covered by tests and listed in `trusted.md`.

pub mod shell;
pub mod spec;
mod spec_proofs;
pub mod verified;
