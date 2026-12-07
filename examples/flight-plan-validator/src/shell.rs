//! Trusted shell (TCB-01 in `trusted.md`).
//!
//! NOT VERIFIED. This file is plain Rust outside `verus!`. It handles text
//! (trimming, case folding, non-ASCII input), which the verified core does not
//! model, then hands plain bytes to the verified core. Its behaviour is
//! covered by the tests in `tests/shell.rs` and must be reviewed and signed
//! off as part of the trusted computing base.
//!
//! Keep this file small. Logic that can be proved belongs in `verified.rs`.

use crate::verified::{self, CruisingLevel};

/// Which flight plan field is being checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    SsrCode,
    CruisingLevel,
    AircraftId,
}

/// The checked value of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldValue {
    SsrCode { code: u16, emergency: bool },
    CruisingLevel(CruisingLevel),
    AircraftId,
}

/// Why a field was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldError {
    /// [FPV-06] The text contains a character outside printable ASCII.
    NotAscii,
    /// The text is not a valid value for the field (see FPV-01, 03, 04).
    Invalid,
}

/// [FPV-06] Normalise typed text: ignore leading and trailing whitespace,
/// treat lower case letters as upper case, reject anything that is not ASCII.
pub fn normalise(text: &str) -> Result<Vec<u8>, FieldError> {
    // Check the whole input before trimming: `str::trim` also removes Unicode
    // whitespace such as U+00A0, which would otherwise slip through.
    if !text.is_ascii() {
        return Err(FieldError::NotAscii);
    }
    Ok(text.trim().to_ascii_uppercase().into_bytes())
}

/// Check one field of a flight plan, typed as text.
pub fn check_field(kind: FieldKind, text: &str) -> Result<FieldValue, FieldError> {
    let bytes = normalise(text)?;
    match kind {
        FieldKind::SsrCode => {
            let code = verified::parse_ssr_code(&bytes).ok_or(FieldError::Invalid)?;
            Ok(FieldValue::SsrCode { code, emergency: verified::is_emergency_code(code) })
        }
        FieldKind::CruisingLevel => verified::parse_cruising_level(&bytes)
            .map(FieldValue::CruisingLevel)
            .ok_or(FieldError::Invalid),
        FieldKind::AircraftId => {
            if verified::is_valid_aircraft_id(&bytes) {
                Ok(FieldValue::AircraftId)
            } else {
                Err(FieldError::Invalid)
            }
        }
    }
}
