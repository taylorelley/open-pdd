//! open-pdd example: validators for synthetic flight plan fields.
//!
//! * `verified` is the proved core (Verus). See `intent.md` for the
//!   requirements and `receipt.md` for the evidence behind each one.
//! * `shell` is the trusted boundary: plain Rust that turns typed text into
//!   bytes for the core. It is not proved; it is covered by tests and listed
//!   in `trusted.md` for review and sign-off.

pub mod shell;
pub mod verified;

pub use shell::{check_field, FieldError, FieldKind, FieldValue};
pub use verified::CruisingLevel;
