//! Locked specification for the verified core.
//!
//! This file is the formal specification (low-level requirements). It is
//! approved at spec review (R2) and locked: its SHA-256 is recorded in
//! `pdd.lock`, and `open-pdd check` fails if it changes without a new lock.
//! The coding agent may not edit it. If a proof cannot be completed against
//! it, the agent raises a change request instead.
//!
//! Each public function in `verified.rs` states its contract only by calling
//! the `*_post` predicates below, exactly as bound in `open-pdd.toml`. The
//! `contract` gate checks that.
//!
//! The data formats are simplified and synthetic. They are loosely modelled on
//! ICAO flight plan fields but are not an implementation of any standard.

use vstd::prelude::*;

verus! {

// ---------------------------------------------------------------------------
// Character classes (shared vocabulary for the specifications)
// ---------------------------------------------------------------------------

/// ASCII '0'.
pub const ASCII_0: u8 = 48;
/// ASCII '7'.
pub const ASCII_7: u8 = 55;
/// ASCII '9'.
pub const ASCII_9: u8 = 57;
/// ASCII 'A'.
pub const ASCII_A: u8 = 65;
/// ASCII 'F'.
pub const ASCII_F: u8 = 70;
/// ASCII 'Z'.
pub const ASCII_Z: u8 = 90;

/// The byte is one of the characters '0' to '7'.
pub open spec fn is_octal_digit(b: u8) -> bool {
    ASCII_0 <= b && b <= ASCII_7
}

/// The byte is one of the characters '0' to '9'.
pub open spec fn is_decimal_digit(b: u8) -> bool {
    ASCII_0 <= b && b <= ASCII_9
}

/// The byte is one of the characters 'A' to 'Z'.
pub open spec fn is_upper_letter(b: u8) -> bool {
    ASCII_A <= b && b <= ASCII_Z
}

/// The byte may appear in an aircraft identification: 'A' to 'Z' or '0' to '9'.
pub open spec fn is_id_char(b: u8) -> bool {
    is_upper_letter(b) || is_decimal_digit(b)
}

/// The numeric value of a digit character.
pub open spec fn digit_value(b: u8) -> int {
    b - ASCII_0
}

// ---------------------------------------------------------------------------
// FPV-01: SSR code
// ---------------------------------------------------------------------------

/// [FPV-01] An SSR code is exactly four characters, each '0' to '7'.
pub open spec fn well_formed_ssr(s: Seq<u8>) -> bool {
    s.len() == 4
        && is_octal_digit(s[0])
        && is_octal_digit(s[1])
        && is_octal_digit(s[2])
        && is_octal_digit(s[3])
}

/// [FPV-01] The value of an SSR code is the octal number its digits spell.
pub open spec fn ssr_value(s: Seq<u8>) -> int {
    digit_value(s[0]) * 512 + digit_value(s[1]) * 64 + digit_value(s[2]) * 8 + digit_value(s[3])
}

/// [FPV-01] What parsing an SSR code should give: its value if well formed,
/// otherwise nothing.
pub open spec fn spec_parse_ssr(s: Seq<u8>) -> Option<u16> {
    if well_formed_ssr(s) {
        Some(ssr_value(s) as u16)
    } else {
        None
    }
}

/// [FPV-01] Contract of `parse_ssr_code`: accept exactly the four-octal-digit
/// codes, and return the octal value of the digits. Reject everything else.
pub open spec fn parse_ssr_post(s: Seq<u8>, r: Option<u16>) -> bool {
    r == spec_parse_ssr(s)
}

/// [FPV-01] Contract of `parse_ssr_code`: an accepted code is never above
/// octal 7777 (4095).
pub open spec fn ssr_result_in_range(r: Option<u16>) -> bool {
    match r {
        Some(v) => v <= 4095,
        None => true,
    }
}

// ---------------------------------------------------------------------------
// FPV-02: emergency codes
// ---------------------------------------------------------------------------

/// Octal 7500 (unlawful interference).
pub const SSR_7500: u16 = 3904;
/// Octal 7600 (radio failure).
pub const SSR_7600: u16 = 3968;
/// Octal 7700 (general emergency).
pub const SSR_7700: u16 = 4032;

/// [FPV-02] Contract of `is_emergency_code`: true exactly for octal 7500,
/// 7600 and 7700.
pub open spec fn emergency_post(code: u16, r: bool) -> bool {
    r == (code == SSR_7500 || code == SSR_7600 || code == SSR_7700)
}

// ---------------------------------------------------------------------------
// FPV-03: cruising level
// ---------------------------------------------------------------------------

/// Highest flight level accepted (synthetic limit, in hundreds of feet).
pub const MAX_FLIGHT_LEVEL: u16 = 600;
/// Highest altitude accepted (synthetic limit, in hundreds of feet).
pub const MAX_ALTITUDE: u16 = 150;

/// A requested cruising level.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum CruisingLevel {
    /// Flight level, for example `F350` is `FlightLevel(350)`.
    FlightLevel(u16),
    /// Altitude in hundreds of feet, for example `A045` is `Altitude(45)`.
    Altitude(u16),
}

/// [FPV-03] Four characters: a letter followed by three decimal digits.
pub open spec fn level_shape_ok(s: Seq<u8>) -> bool {
    s.len() == 4 && is_decimal_digit(s[1]) && is_decimal_digit(s[2]) && is_decimal_digit(s[3])
}

/// [FPV-03] The number spelt by the three digits after the letter.
pub open spec fn level_number(s: Seq<u8>) -> int {
    digit_value(s[1]) * 100 + digit_value(s[2]) * 10 + digit_value(s[3])
}

/// [FPV-03] What parsing a cruising level should give.
pub open spec fn spec_parse_level(s: Seq<u8>) -> Option<CruisingLevel> {
    if !level_shape_ok(s) || level_number(s) == 0 {
        // [FPV-03a] Wrong shape, or a level of zero (derived requirement).
        None
    } else if s[0] == ASCII_F && level_number(s) <= MAX_FLIGHT_LEVEL {
        Some(CruisingLevel::FlightLevel(level_number(s) as u16))
    } else if s[0] == ASCII_A && level_number(s) <= MAX_ALTITUDE {
        Some(CruisingLevel::Altitude(level_number(s) as u16))
    } else {
        None
    }
}

/// [FPV-03] Contract of `parse_cruising_level`: accept 'F' or 'A' followed by
/// three digits, within the limits for that kind of level and not zero.
/// Reject everything else.
pub open spec fn parse_level_post(s: Seq<u8>, r: Option<CruisingLevel>) -> bool {
    r == spec_parse_level(s)
}

/// [FPV-03] Sanity property of the specification itself, proved once for all
/// inputs: every level the specification accepts is inside its limits.
/// This guards against a specification that says more or less than intended.
pub proof fn lemma_accepted_levels_in_range(s: Seq<u8>)
    ensures
        spec_parse_level(s) matches Some(CruisingLevel::FlightLevel(v)) ==> 1 <= v
            <= MAX_FLIGHT_LEVEL,
        spec_parse_level(s) matches Some(CruisingLevel::Altitude(v)) ==> 1 <= v <= MAX_ALTITUDE,
{
}

// ---------------------------------------------------------------------------
// FPV-04: aircraft identification
// ---------------------------------------------------------------------------

/// [FPV-04] Two to seven characters, the first a letter, every character a
/// letter 'A' to 'Z' or a digit.
pub open spec fn valid_aircraft_id(s: Seq<u8>) -> bool {
    2 <= s.len() <= 7 && is_upper_letter(s[0]) && forall|i: int|
        0 <= i < s.len() ==> is_id_char(#[trigger] s[i])
}

/// [FPV-04] Contract of `is_valid_aircraft_id`: true exactly when the
/// identification is well formed.
pub open spec fn aircraft_id_post(s: Seq<u8>, r: bool) -> bool {
    r == valid_aircraft_id(s)
}

} // verus!
