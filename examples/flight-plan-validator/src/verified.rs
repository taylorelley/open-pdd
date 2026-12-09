//! Verified core: validators for synthetic flight plan fields.
//!
//! Everything in this file is inside `verus!` and is checked by Verus. This
//! is the implementation and its proof; the specification is in `spec.rs`,
//! which is locked. Each public function's contract calls only the locked
//! `*_post` predicates bound to it in `open-pdd.toml` (the `contract` gate
//! checks this), so a reviewer reads `spec.rs`, not this file.
//!
//! [FPV-05] Verus also checks, for every function here and every input, that
//! no arithmetic overflows or underflows, no slice is indexed out of bounds,
//! and every loop terminates. No `assume`, `admit` or `external_body` is used
//! in this file; the `escape-hatch` gate enforces that.
//!
//! The data formats are simplified and synthetic. They are loosely modelled on
//! ICAO flight plan fields but are not an implementation of any standard.

use vstd::prelude::*;

pub use crate::spec::*;

verus! {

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

/// Parse an SSR (transponder) code such as `2471`.
pub fn parse_ssr_code(s: &[u8]) -> (r: Option<u16>)
    ensures
        parse_ssr_post(s@, r),
        ssr_result_in_range(r),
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

/// Report whether a parsed SSR code is one of the emergency codes.
pub fn is_emergency_code(code: u16) -> (r: bool)
    ensures
        emergency_post(code, r),
{
    code == SSR_7500 || code == SSR_7600 || code == SSR_7700
}

// ---------------------------------------------------------------------------
// FPV-03: cruising level
// ---------------------------------------------------------------------------

/// Parse a requested cruising level such as `F350` or `A045`.
pub fn parse_cruising_level(s: &[u8]) -> (r: Option<CruisingLevel>)
    ensures
        parse_level_post(s@, r),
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

// ---------------------------------------------------------------------------
// FPV-04: aircraft identification
// ---------------------------------------------------------------------------

/// Check an aircraft identification such as `ZK123` or `ABC4567`.
pub fn is_valid_aircraft_id(s: &[u8]) -> (r: bool)
    ensures
        aircraft_id_post(s@, r),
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
