//! Verified core: validators for synthetic flight plan fields.
//!
//! Everything in this file is inside `verus!` and is checked by Verus.
//! Each `requires`/`ensures` clause carries a plain English comment and the
//! requirement ID from `intent.md` that it formalises, so a reviewer can read
//! the specification without reading the implementation or the proof.
//!
//! [FPV-05] Verus also checks, for every function here and every input, that
//! no arithmetic overflows or underflows, no slice is indexed out of bounds,
//! and every loop terminates. No `assume`, `admit` or `external_body` is used
//! in this file; `scripts/check_evidence.py` enforces that.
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

fn is_octal_byte(b: u8) -> (r: bool)
    ensures
        r == is_octal_digit(b),
{
    ASCII_0 <= b && b <= ASCII_7
}

fn is_decimal_byte(b: u8) -> (r: bool)
    ensures
        r == is_decimal_digit(b),
{
    ASCII_0 <= b && b <= ASCII_9
}

fn is_upper_byte(b: u8) -> (r: bool)
    ensures
        r == is_upper_letter(b),
{
    ASCII_A <= b && b <= ASCII_Z
}

fn is_id_byte(b: u8) -> (r: bool)
    ensures
        r == is_id_char(b),
{
    is_upper_byte(b) || is_decimal_byte(b)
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

/// Parse an SSR (transponder) code such as `2471`.
pub fn parse_ssr_code(s: &[u8]) -> (r: Option<u16>)
    ensures
        // [FPV-01] Accept exactly the four-octal-digit codes, and return the
        // octal value of the digits. Reject everything else.
        r == spec_parse_ssr(s@),
        // [FPV-01] An accepted code is never above octal 7777 (4095).
        r matches Some(v) ==> v <= 4095,
{
    if s.len() != 4 {
        return None;
    }
    if !(is_octal_byte(s[0]) && is_octal_byte(s[1]) && is_octal_byte(s[2]) && is_octal_byte(
        s[3],
    )) {
        return None;
    }
    let d0 = (s[0] - ASCII_0) as u16;
    let d1 = (s[1] - ASCII_0) as u16;
    let d2 = (s[2] - ASCII_0) as u16;
    let d3 = (s[3] - ASCII_0) as u16;
    Some(d0 * 512 + d1 * 64 + d2 * 8 + d3)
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

/// Report whether a parsed SSR code is one of the emergency codes.
pub fn is_emergency_code(code: u16) -> (r: bool)
    ensures
        // [FPV-02] True exactly for octal 7500, 7600 and 7700.
        r == (code == SSR_7500 || code == SSR_7600 || code == SSR_7700),
{
    code == SSR_7500 || code == SSR_7600 || code == SSR_7700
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

/// Parse a requested cruising level such as `F350` or `A045`.
pub fn parse_cruising_level(s: &[u8]) -> (r: Option<CruisingLevel>)
    ensures
        // [FPV-03] Accept 'F' or 'A' followed by three digits, within the
        // limits for that kind of level and not zero. Reject everything else.
        r == spec_parse_level(s@),
{
    if s.len() != 4 {
        return None;
    }
    if !(is_decimal_byte(s[1]) && is_decimal_byte(s[2]) && is_decimal_byte(s[3])) {
        return None;
    }
    let n: u16 = ((s[1] - ASCII_0) as u16) * 100 + ((s[2] - ASCII_0) as u16) * 10 + ((s[3]
        - ASCII_0) as u16);
    if n == 0 {
        None
    } else if s[0] == ASCII_F && n <= MAX_FLIGHT_LEVEL {
        Some(CruisingLevel::FlightLevel(n))
    } else if s[0] == ASCII_A && n <= MAX_ALTITUDE {
        Some(CruisingLevel::Altitude(n))
    } else {
        None
    }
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

/// Check an aircraft identification such as `ZK123` or `ABC4567`.
pub fn is_valid_aircraft_id(s: &[u8]) -> (r: bool)
    ensures
        // [FPV-04] True exactly when the identification is well formed.
        r == valid_aircraft_id(s@),
{
    let n = s.len();
    if n < 2 || n > 7 {
        return false;
    }
    if !is_upper_byte(s[0]) {
        return false;
    }
    let mut i: usize = 0;
    while i < n
        invariant
            n == s@.len(),
            2 <= n <= 7,
            is_upper_letter(s@[0]),
            0 <= i <= n,
            forall|j: int| 0 <= j < i ==> is_id_char(#[trigger] s@[j]),
        decreases n - i,
    {
        if !is_id_byte(s[i]) {
            return false;
        }
        i += 1;
    }
    true
}

} // verus!
