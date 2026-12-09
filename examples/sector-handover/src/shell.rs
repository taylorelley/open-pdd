//! Trusted shell (TCB-01 in `trusted.md`).
//!
//! NOT VERIFIED. This file is plain Rust outside `verus!`. It reads handover
//! messages written as text, which the verified core does not model, and
//! hands typed events to the verified core. Its behaviour is covered by the
//! tests in `tests/shell.rs` and must be reviewed and signed off as part of
//! the trusted computing base.
//!
//! The message format is invented for this example (ILLUSTRATIVE ONLY):
//!
//! ```text
//! OFFER <by> <to>    ACCEPT <by>    REJECT <by>    CANCEL <by>    TICK
//! ```
//!
//! Sector numbers are decimal. Keep this file small: anything that can be
//! proved belongs in `spec/verified.rs`.

use crate::verified::{Event, FlightTable, Outcome};

/// Why a text message could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageError {
    /// [HO-11] The text contains a character outside ASCII.
    NotAscii,
    /// [HO-11] The first word is not a known message type.
    UnknownKind,
    /// [HO-11] Wrong number of words for the message type.
    WrongArity,
    /// [HO-11] A sector is not a decimal number from 0 to 255.
    BadNumber,
}

fn sector(word: &str) -> Result<u8, MessageError> {
    // `u8::from_str` accepts a leading '+', which is not part of the format.
    if word.is_empty() || !word.bytes().all(|b| b.is_ascii_digit()) {
        return Err(MessageError::BadNumber);
    }
    word.parse::<u8>().map_err(|_| MessageError::BadNumber)
}

/// [HO-11] Read one message. Leading, trailing and repeated whitespace is
/// ignored and the message type is case-insensitive; anything else that does
/// not fit the format is rejected. Sector numbers 8 to 255 are passed through:
/// the verified core refuses them (HO-02, HO-03, HO-05).
pub fn parse_message(text: &str) -> Result<Event, MessageError> {
    // Check the whole input first: `split_whitespace` also splits on Unicode
    // whitespace, which would otherwise slip through.
    if !text.is_ascii() {
        return Err(MessageError::NotAscii);
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let Some((kind, args)) = words.split_first() else {
        return Err(MessageError::UnknownKind);
    };
    match (kind.to_ascii_uppercase().as_str(), args) {
        ("OFFER", [by, to]) => Ok(Event::Offer { by: sector(by)?, to: sector(to)? }),
        ("ACCEPT", [by]) => Ok(Event::Accept { by: sector(by)? }),
        ("REJECT", [by]) => Ok(Event::Reject { by: sector(by)? }),
        ("CANCEL", [by]) => Ok(Event::Cancel { by: sector(by)? }),
        ("TICK", []) => Ok(Event::Tick),
        ("OFFER" | "ACCEPT" | "REJECT" | "CANCEL" | "TICK", _) => Err(MessageError::WrongArity),
        _ => Err(MessageError::UnknownKind),
    }
}

/// [HO-11] Read one message and apply it to flight `idx` at time `now`.
/// The time stamp comes from the caller's clock, which is trusted (TCB-04).
pub fn apply_message(
    table: &mut FlightTable,
    idx: usize,
    text: &str,
    now: u64,
) -> Result<Outcome, MessageError> {
    let event = parse_message(text)?;
    Ok(table.step_flight(idx, event, now))
}
