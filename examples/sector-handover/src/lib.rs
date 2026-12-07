//! open-pdd example: a verified state machine for a synthetic sector
//! handover (transfer of control of a flight from one sector to another).
//!
//! ILLUSTRATIVE ONLY. The protocol, sector numbers, timeout and messages are
//! invented for this example. They are not based on any real air traffic
//! procedure, system or unit, and must not be used as one. No operational
//! data is used anywhere in this crate.
//!
//! * `verified` is the proved core (Verus). See `intent.md` for the
//!   requirements and `receipt.md` for the evidence behind each one.
//! * `shell` is the trusted boundary: plain Rust that reads text messages and
//!   hands typed events to the core. It is not proved; it is covered by tests
//!   and listed in `trusted.md` for review and sign-off.

pub mod shell;
pub mod verified;

pub use shell::{apply_message, parse_message, MessageError};
pub use verified::{step, Event, FlightTable, Handover, Outcome, Phase, Refusal};
