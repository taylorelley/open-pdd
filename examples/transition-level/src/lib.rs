//! open-pdd example: transition level from QNH text and transition altitude
//! (synthetic rule, not an operational procedure).
//!
//! * `spec` is the locked specification (Verus spec functions), approved at
//!   R2 and locked in `pdd.lock`.
//! * `verified` is the proved core (Verus): implementation and proof, with
//!   each public function's contract bound to `spec` in `open-pdd.toml`.
//! * `shell` is the trusted boundary (TCB-01): plain Rust that passes typed
//!   text to the core as bytes. Not proved; covered by tests and listed in
//!   `trusted.md`.

pub mod shell;
pub mod spec;
pub mod verified;

pub use shell::transition_level_from_form;
pub use spec::TlError;
pub use verified::{parse_qnh, transition_level};
