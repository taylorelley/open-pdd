//! open-pdd example: validators for synthetic flight plan fields.
//!
//! * `spec` is the locked specification (Verus spec functions). It is
//!   reviewed and approved, then locked in `pdd.lock`.
//! * `verified` is the proved core (Verus): implementation and proof, with
//!   each public function's contract bound to `spec`. See `intent.md` for the
//!   requirements and `receipt.md` for the evidence behind each one.
//! * `shell` is the trusted boundary: plain Rust that turns typed text into
//!   bytes for the core. It is not proved; it is covered by tests and listed
//!   in `trusted.md` for review and sign-off.

pub mod shell;
pub mod spec;
pub mod verified;

pub use shell::{check_field, FieldError, FieldKind, FieldValue};
pub use verified::CruisingLevel;
