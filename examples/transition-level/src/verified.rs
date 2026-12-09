//! Verified core: transition level from QNH text and transition altitude.
//!
//! Everything in this file is inside `verus!` and is checked by Verus. This
//! is the implementation and its proof; the specification is in `spec.rs`,
//! which is locked. Each public function's contract calls only the locked
//! `*_post` predicates bound to it in `open-pdd.toml` (the `contract` gate
//! checks this), so a reviewer reads `spec.rs`, not this file.
//!
//! [TLC-07] Verus also checks, for every function here and every input, that
//! no arithmetic overflows or underflows, no slice is indexed out of bounds,
//! and every loop terminates. No `assume`, `admit` or `external_body` is used
//! in this file; the `escape-hatch` gate enforces that.
//!
//! The rule, limits and formats are synthetic (see `intent.md`).

use vstd::prelude::*;

use crate::spec::*;

verus! {

// ---------------------------------------------------------------------------
// Byte classes
// ---------------------------------------------------------------------------

/// [TLC-01] Is the byte padding (ASCII space or tab)?
fn is_padding_byte(b: u8) -> (r: bool)
    ensures
        r == is_padding(b),
{
    b == ASCII_SPACE || b == ASCII_TAB
}

/// [TLC-01] Is the byte an ASCII digit '0' to '9'?
fn is_digit_byte(b: u8) -> (r: bool)
    ensures
        r == is_decimal_digit(b),
{
    ASCII_0 <= b && b <= ASCII_9
}

/// [TLC-01] Proof helper: 10 to the power n is at most 10000 for n up to 4.
proof fn lemma_pow10_at_most_10000(n: nat)
    requires
        n <= 4,
    ensures
        pow10(n) <= 10000,
{
    reveal_with_fuel(pow10, 5);
    if n == 0 {
    } else if n == 1 {
    } else if n == 2 {
    } else if n == 3 {
    } else {
        assert(n == 4);
    }
}

// ---------------------------------------------------------------------------
// TLC-01, TLC-02: reading the QNH text
// ---------------------------------------------------------------------------

/// [TLC-01] [TLC-02] Read the QNH text: ignore spaces and tabs at both ends,
/// then accept 1 to 4 ASCII digits and nothing else.
pub fn parse_qnh(s: &[u8]) -> (r: Option<u16>)
    ensures
        parse_qnh_post(s@, r),
{
    let n = s.len();

    // Skip padding at the start. After the loop, s[i..n] is the text with its
    // leading padding removed.
    let mut i: usize = 0;
    let mut at_core = false;
    proof {
        assert(s@.subrange(0, n as int) =~= s@);
    }
    while !at_core && i < n
        invariant
            n == s@.len(),
            i <= n,
            trim_start(s@) == trim_start(s@.subrange(i as int, n as int)),
            at_core ==> (i < n && !is_padding(s@[i as int])),
        decreases n - i + (if at_core { 0int } else { 1int }),
    {
        if is_padding_byte(s[i]) {
            proof {
                let rest = s@.subrange(i as int, n as int);
                assert(rest[0] == s@[i as int]);
                assert(rest.subrange(1, rest.len() as int) =~= s@.subrange(i as int + 1, n as int));
            }
            i = i + 1;
        } else {
            at_core = true;
        }
    }
    proof {
        let rest = s@.subrange(i as int, n as int);
        if i < n {
            assert(rest[0] == s@[i as int]);
        }
        assert(trim_start(rest) == rest);
    }

    // Skip padding at the end. After the loop, s[i..j] is the core: the text
    // with padding removed from both ends.
    let mut j: usize = n;
    let mut at_end = false;
    while !at_end && j > i
        invariant
            n == s@.len(),
            i <= j <= n,
            trim_start(s@) == s@.subrange(i as int, n as int),
            trim_end(s@.subrange(i as int, n as int)) == trim_end(s@.subrange(i as int, j as int)),
            at_end ==> (j > i && !is_padding(s@[j - 1])),
        decreases j - i + (if at_end { 0int } else { 1int }),
    {
        if is_padding_byte(s[j - 1]) {
            proof {
                let part = s@.subrange(i as int, j as int);
                assert(part.last() == s@[j - 1]);
                assert(part.drop_last() =~= s@.subrange(i as int, j - 1));
            }
            j = j - 1;
        } else {
            at_end = true;
        }
    }
    proof {
        let part = s@.subrange(i as int, j as int);
        if j > i {
            assert(part.last() == s@[j - 1]);
        }
        assert(trim_end(part) == part);
        assert(qnh_core(s@) == part);
    }

    // [TLC-01] [TLC-02] The core must be 1 to 4 characters long.
    if j - i == 0 || j - i > 4 {
        return None;
    }

    // [TLC-01] [TLC-02] Every character of the core must be a digit; read
    // them as a base-10 number.
    let mut k: usize = i;
    let mut v: u32 = 0;
    proof {
        assert(s@.subrange(i as int, i as int) =~= Seq::<u8>::empty());
    }
    while k < j
        invariant
            n == s@.len(),
            i <= k <= j <= n,
            1 <= j - i <= 4,
            qnh_core(s@) == s@.subrange(i as int, j as int),
            all_digits(s@.subrange(i as int, k as int)),
            v as int == digits_value(s@.subrange(i as int, k as int)),
            v <= 9999,
        decreases j - k,
    {
        if !is_digit_byte(s[k]) {
            proof {
                let core = s@.subrange(i as int, j as int);
                lemma_all_digits_means_each_is_digit(core);
                assert(core[k - i] == s@[k as int]);
                assert(!is_decimal_digit(core[k - i]));
            }
            return None;
        }
        proof {
            let next = s@.subrange(i as int, k + 1);
            assert(next.drop_last() =~= s@.subrange(i as int, k as int));
            assert(next.last() == s@[k as int]);
        }
        v = v * 10 + (s[k] - ASCII_0) as u32;
        k = k + 1;
        proof {
            let done = s@.subrange(i as int, k as int);
            lemma_digits_value_bound(done);
            lemma_pow10_at_most_10000(done.len());
        }
    }
    Some(v as u16)
}

// ---------------------------------------------------------------------------
// TLC-05: the transition level for in-range inputs
// ---------------------------------------------------------------------------

/// [TLC-05] The transition level for a QNH and transition altitude that are
/// both in range. Private helper; its `ensures` only serves the proof.
fn level(qnh: u16, ta: i32) -> (r: u16)
    requires
        qnh_in_range(qnh as int),
        ta_in_range(ta as int),
    ensures
        r as int == spec_level(qnh as int, ta as int),
{
    proof {
        lemma_level_is_lowest(qnh as int, ta as int);
    }
    let ta_ft = ta as u32;
    // Required pressure altitude in feet: TA + 1000 + (1013 - QNH) x 30,
    // split by sign so every step stays non-negative.
    let required: u32 = if qnh <= 1013 {
        ta_ft + 1000 + ((1013 - qnh) as u32) * 30
    } else {
        ta_ft + 1000 - ((qnh - 1013) as u32) * 30
    };
    assert(required as int == required_ft(qnh as int, ta as int));
    // Round up to the next 500 ft (one step of 5 flight levels).
    let steps: u32 = (required + 499) / 500;
    assert(steps as int * 5 == spec_level(qnh as int, ta as int));
    let fl: u32 = steps * 5;
    fl as u16
}

// ---------------------------------------------------------------------------
// TLC-06: the whole calculation
// ---------------------------------------------------------------------------

/// [TLC-06] Work out the transition level from the QNH text and the
/// transition altitude, checking in this order: QNH is a number [TLC-02],
/// QNH in range [TLC-03], transition altitude in range [TLC-04], then the
/// level [TLC-05].
pub fn transition_level(qnh_text: &[u8], ta: i32) -> (r: Result<u16, TlError>)
    ensures
        transition_level_post(qnh_text@, ta, r),
{
    match parse_qnh(qnh_text) {
        None => Err(TlError::QnhNotNumber),
        Some(qnh) => {
            proof {
                lemma_qnh_value_fits(qnh_text@);
            }
            if qnh < QNH_MIN_HPA || qnh > QNH_MAX_HPA {
                Err(TlError::QnhOutOfRange)
            } else if ta < TA_MIN_FT || ta > TA_MAX_FT {
                Err(TlError::TaOutOfRange)
            } else {
                Ok(level(qnh, ta))
            }
        }
    }
}

} // verus!
