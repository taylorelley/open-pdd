//! Formal specification for transition-level (review R2 approves this file,
//! then it is locked).
//!
//! Every spec function and clause has a plain-English comment and the
//! requirement ID from `intent.md` it formalises. The `[[contract]]` entries in
//! `open-pdd.toml` bind each public function in `verified.rs` to predicates
//! defined here; the `contract` gate checks the code states exactly those.
//!
//! The rule, limits and formats are synthetic (see `intent.md`). They are not
//! an operational procedure.
//!
//! No implementation lives here.

use vstd::prelude::*;

verus! {

// ---------------------------------------------------------------------------
// Shared vocabulary: characters, limits and the result type
// ---------------------------------------------------------------------------

/// ASCII horizontal tab (U+0009).
pub const ASCII_TAB: u8 = 9;
/// ASCII space (U+0020).
pub const ASCII_SPACE: u8 = 32;
/// ASCII '0' (U+0030).
pub const ASCII_0: u8 = 48;
/// ASCII '9' (U+0039).
pub const ASCII_9: u8 = 57;

/// [TLC-03] Lowest QNH accepted, in hectopascals (synthetic limit).
pub const QNH_MIN_HPA: u16 = 950;
/// [TLC-03] Highest QNH accepted, in hectopascals (synthetic limit).
pub const QNH_MAX_HPA: u16 = 1050;
/// [TLC-04] Lowest transition altitude accepted, in feet (synthetic limit).
pub const TA_MIN_FT: i32 = 1000;
/// [TLC-04] Highest transition altitude accepted, in feet (synthetic limit).
pub const TA_MAX_FT: i32 = 20000;

// [TLC-05] The rule's own numbers (1013 hPa reference, 30 ft per hPa, 1000 ft
// clearance, steps of 5 flight levels, 100 ft per flight level) are written as
// literals in the TLC-05 section below, so the solver sees plain linear
// arithmetic. Each use is commented.

/// [TLC-06] The three ways the calculation can reject its inputs.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum TlError {
    /// [TLC-02] The QNH text is not a well-formed whole number.
    QnhNotNumber,
    /// [TLC-03] The QNH is a number but outside 950 to 1050 hPa.
    QnhOutOfRange,
    /// [TLC-04] The transition altitude is outside 1000 to 20000 ft.
    TaOutOfRange,
}

// ---------------------------------------------------------------------------
// TLC-01 and TLC-02: reading the QNH text
// ---------------------------------------------------------------------------

/// [TLC-01] Padding is the ASCII space or the ASCII tab, and nothing else.
/// Newline, carriage return, non-breaking space and every other byte are not
/// padding.
pub open spec fn is_padding(b: u8) -> bool {
    b == ASCII_SPACE || b == ASCII_TAB
}

/// [TLC-01] A digit is one of the ASCII characters '0' to '9', and nothing
/// else. Every byte of a non-ASCII character is 128 or more, so it is never a
/// digit.
pub open spec fn is_decimal_digit(b: u8) -> bool {
    ASCII_0 <= b && b <= ASCII_9
}

/// [TLC-01] The value 0 to 9 of a digit character.
pub open spec fn digit_value(b: u8) -> int {
    b - ASCII_0
}

/// [TLC-01] The text with every padding character at its start removed.
pub open spec fn trim_start(s: Seq<u8>) -> Seq<u8>
    decreases s.len(),
{
    if s.len() > 0 && is_padding(s[0]) {
        trim_start(s.subrange(1, s.len() as int))
    } else {
        s
    }
}

/// [TLC-01] The text with every padding character at its end removed.
pub open spec fn trim_end(s: Seq<u8>) -> Seq<u8>
    decreases s.len(),
{
    if s.len() > 0 && is_padding(s.last()) {
        trim_end(s.drop_last())
    } else {
        s
    }
}

/// [TLC-01] What is left of the QNH text once all padding at its start and
/// its end is removed. Padding between other characters is kept.
pub open spec fn qnh_core(s: Seq<u8>) -> Seq<u8> {
    trim_end(trim_start(s))
}

/// [TLC-01] Every character of the sequence is a digit (an empty sequence
/// counts as all digits; `qnh_well_formed` separately requires at least one).
/// Written as a recursion over the last character so that `by (compute)` can
/// evaluate it; `lemma_all_digits_means_each_is_digit` proves it is the same as
/// "for every position i, the character at i is a digit".
pub open spec fn all_digits(digits: Seq<u8>) -> bool
    decreases digits.len(),
{
    if digits.len() == 0 {
        true
    } else {
        is_decimal_digit(digits.last()) && all_digits(digits.drop_last())
    }
}

/// [TLC-01] Property of the spec: `all_digits` holds exactly when every
/// character of the sequence, at every position, is a digit.
pub proof fn lemma_all_digits_means_each_is_digit(digits: Seq<u8>)
    ensures
        all_digits(digits) <==> (forall|i: int|
            0 <= i < digits.len() ==> is_decimal_digit(#[trigger] digits[i])),
    decreases digits.len(),
{
    if digits.len() > 0 {
        let front = digits.drop_last();
        lemma_all_digits_means_each_is_digit(front);
        if all_digits(digits) {
            assert forall|i: int| 0 <= i < digits.len() implies is_decimal_digit(
                #[trigger] digits[i],
            ) by {
                if i < digits.len() - 1 {
                    assert(digits[i] == front[i]);
                }
            }
        }
        let each_is_digit = forall|i: int|
            0 <= i < digits.len() ==> is_decimal_digit(#[trigger] digits[i]);
        if each_is_digit {
            assert forall|i: int| 0 <= i < front.len() implies is_decimal_digit(
                #[trigger] front[i],
            ) by {
                assert(front[i] == digits[i]);
            }
            assert(is_decimal_digit(digits[digits.len() - 1]));
        }
    }
}

/// [TLC-01] [TLC-02] The QNH text is well formed: after removing padding at
/// both ends, it is 1 to 4 digits and nothing else. Any other text (empty,
/// only padding, padding inside the number, signs, decimal points, letters,
/// 5 or more digits, any non-ASCII character) is malformed.
pub open spec fn qnh_well_formed(s: Seq<u8>) -> bool {
    // 1 to 4 characters left after trimming, and all of them digits
    1 <= qnh_core(s).len() <= 4 && all_digits(qnh_core(s))
}

/// [TLC-01] The base-10 number spelt by a sequence of digits, read left to
/// right. Leading zeros add nothing ("0998" is 998).
pub open spec fn digits_value(digits: Seq<u8>) -> int
    decreases digits.len(),
{
    if digits.len() == 0 {
        0
    } else {
        digits_value(digits.drop_last()) * 10 + digit_value(digits.last())
    }
}

/// [TLC-01] The QNH value in hectopascals that a well-formed text spells.
pub open spec fn qnh_value(s: Seq<u8>) -> int {
    digits_value(qnh_core(s))
}

/// [TLC-01] [TLC-02] What reading the QNH text should give: its value in
/// hectopascals if the text is well formed, otherwise nothing ("QNH not a
/// number"). No range check here; that is TLC-03.
pub open spec fn spec_parse_qnh(s: Seq<u8>) -> Option<u16> {
    if qnh_well_formed(s) {
        Some(qnh_value(s) as u16)
    } else {
        None
    }
}

/// [TLC-01] [TLC-02] Contract of `parse_qnh`: the result is exactly what the
/// spec says, for every possible text.
/// Bound in open-pdd.toml: `ensures = ["parse_qnh_post(s@, r)"]`.
pub open spec fn parse_qnh_post(s: Seq<u8>, r: Option<u16>) -> bool {
    r == spec_parse_qnh(s)
}

/// [TLC-01] 10 to the power n, used only to bound the value of a run of digits.
pub open spec fn pow10(n: nat) -> int
    decreases n,
{
    if n == 0 {
        1
    } else {
        10 * pow10((n - 1) as nat)
    }
}

/// [TLC-01] Property of the spec: a sequence of n digits spells a number from
/// 0 to 10^n - 1.
pub proof fn lemma_digits_value_bound(digits: Seq<u8>)
    requires
        all_digits(digits),
    ensures
        0 <= digits_value(digits) < pow10(digits.len()),
    decreases digits.len(),
{
    if digits.len() > 0 {
        let front = digits.drop_last();
        assert(all_digits(front));
        assert(is_decimal_digit(digits.last()));
        lemma_digits_value_bound(front);
        assert(pow10(digits.len()) == 10 * pow10(front.len()));
    }
}

/// [TLC-01] Property of the spec: a well-formed QNH text spells a number from
/// 0 to 9999, so the conversion to `u16` in `spec_parse_qnh` loses nothing.
pub proof fn lemma_qnh_value_fits(s: Seq<u8>)
    requires
        qnh_well_formed(s),
    ensures
        0 <= qnh_value(s) <= 9999,
{
    let core = qnh_core(s);
    lemma_digits_value_bound(core);
    reveal_with_fuel(pow10, 5);
    if core.len() == 1 {
    } else if core.len() == 2 {
    } else if core.len() == 3 {
    } else {
        assert(core.len() == 4);
    }
}

// ---------------------------------------------------------------------------
// TLC-03: QNH range
// ---------------------------------------------------------------------------

/// [TLC-03] A QNH is in range when it is from 950 to 1050 hPa inclusive.
pub open spec fn qnh_in_range(qnh: int) -> bool {
    QNH_MIN_HPA as int <= qnh && qnh <= QNH_MAX_HPA as int
}

// ---------------------------------------------------------------------------
// TLC-04: transition altitude range
// ---------------------------------------------------------------------------

/// [TLC-04] A transition altitude is in range when it is from 1000 to 20000 ft
/// inclusive. Zero, negative values and every other value are out of range.
pub open spec fn ta_in_range(ta: int) -> bool {
    TA_MIN_FT as int <= ta && ta <= TA_MAX_FT as int
}

// ---------------------------------------------------------------------------
// TLC-05: the transition level rule
// ---------------------------------------------------------------------------

/// [TLC-05] Flight level n satisfies the rule: n is a multiple of 5, and the
/// altitude of FLn on this QNH, n x 100 - (1013 - QNH) x 30 ft, is at least
/// the transition altitude plus 1000 ft. Equality counts as enough.
/// This is the rule as written in the requirement.
pub open spec fn meets_rule(qnh: int, ta: int, n: int) -> bool {
    // multiple of 5
    n % 5 == 0
    // FLn is n x 100 ft of pressure altitude; on this QNH its altitude is that
    // minus (1013 - QNH) x 30 ft; it must be at least TA + 1000 ft.
        && n * 100 - (1013 - qnh) * 30 >= ta + 1000
}

/// [TLC-05] n is the transition level: it satisfies the rule, and no flight
/// level that satisfies the rule is lower.
pub open spec fn is_transition_level(qnh: int, ta: int, n: int) -> bool {
    meets_rule(qnh, ta, n) && forall|m: int| #[trigger] meets_rule(qnh, ta, m) ==> n <= m
}

/// [TLC-05] The pressure altitude, in feet, that the transition level must
/// reach: transition altitude + 1000 ft + (1013 - QNH) x 30 ft. A low QNH
/// raises it; a high QNH lowers it.
pub open spec fn required_ft(qnh: int, ta: int) -> int {
    ta + 1000 + (1013 - qnh) * 30
}

/// [TLC-05] The transition level as a closed formula: the required pressure
/// altitude divided by 500 ft (one step of 5 flight levels is 500 ft), rounded
/// up (adding 499 before dividing rounds up for a positive whole number), then
/// times 5. `lemma_level_is_lowest` proves this is exactly the level the rule
/// in `is_transition_level` picks, for every accepted input.
pub open spec fn spec_level(qnh: int, ta: int) -> int {
    ((required_ft(qnh, ta) + 499) / 500) * 5
}

/// [TLC-05] Property of the spec: for every QNH and transition altitude in
/// range, the formula gives the lowest multiple of 5 that meets the rule, and
/// that level is from FL10 to FL230.
pub proof fn lemma_level_is_lowest(qnh: int, ta: int)
    requires
        qnh_in_range(qnh),
        ta_in_range(ta),
    ensures
        is_transition_level(qnh, ta, spec_level(qnh, ta)),
        10 <= spec_level(qnh, ta) <= 230,
{
    let r = required_ft(qnh, ta);
    let x = r + 499;
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod(x, 500);
    vstd::arithmetic::div_mod::lemma_mod_pos_bound(x, 500);
    let q = x / 500;
    assert(500 * q <= x < 500 * q + 500);
    assert(spec_level(qnh, ta) == q * 5);
    vstd::arithmetic::div_mod::lemma_mod_multiples_basic(q, 5);
    assert(meets_rule(qnh, ta, q * 5));
    assert forall|m: int| #[trigger] meets_rule(qnh, ta, m) implies q * 5 <= m by {
        vstd::arithmetic::div_mod::lemma_fundamental_div_mod(m, 5);
        let k = m / 5;
        assert(m == 5 * k);
        assert(500 * k >= r);
        if k < q {
            assert(500 * k <= 500 * q - 500);
        }
    }
}

/// [TLC-05] Property of the spec: with the transition altitude fixed, a lower
/// QNH never gives a lower transition level (INT-04: "a low QNH gives a higher
/// transition level").
pub proof fn lemma_lower_qnh_not_lower_level(qnh_low: int, qnh_high: int, ta: int)
    requires
        qnh_in_range(qnh_low),
        qnh_in_range(qnh_high),
        qnh_low <= qnh_high,
        ta_in_range(ta),
    ensures
        spec_level(qnh_high, ta) <= spec_level(qnh_low, ta),
{
    vstd::arithmetic::div_mod::lemma_div_is_ordered(
        required_ft(qnh_high, ta) + 499,
        required_ft(qnh_low, ta) + 499,
        500,
    );
}

/// [TLC-05] Property of the spec: with the QNH fixed, a higher transition
/// altitude never gives a lower transition level.
pub proof fn lemma_higher_ta_not_lower_level(qnh: int, ta_low: int, ta_high: int)
    requires
        qnh_in_range(qnh),
        ta_in_range(ta_low),
        ta_in_range(ta_high),
        ta_low <= ta_high,
    ensures
        spec_level(qnh, ta_low) <= spec_level(qnh, ta_high),
{
    vstd::arithmetic::div_mod::lemma_div_is_ordered(
        required_ft(qnh, ta_low) + 499,
        required_ft(qnh, ta_high) + 499,
        500,
    );
}

// ---------------------------------------------------------------------------
// TLC-06: the whole calculation and the order of its checks
// ---------------------------------------------------------------------------

/// [TLC-06] What the calculation should give, checking in this order:
/// 1. QNH text malformed: "QNH not a number" [TLC-02];
/// 2. otherwise QNH outside 950 to 1050 hPa: "QNH out of range" [TLC-03];
/// 3. otherwise transition altitude outside 1000 to 20000 ft: "transition
///    altitude out of range" [TLC-04];
/// 4. otherwise the transition level [TLC-05].
/// Defined for every text and every `i32` transition altitude [TLC-07].
pub open spec fn spec_transition_level(qnh_text: Seq<u8>, ta: i32) -> Result<u16, TlError> {
    if !qnh_well_formed(qnh_text) {
        Err(TlError::QnhNotNumber)
    } else if !qnh_in_range(qnh_value(qnh_text)) {
        Err(TlError::QnhOutOfRange)
    } else if !ta_in_range(ta as int) {
        Err(TlError::TaOutOfRange)
    } else {
        Ok(spec_level(qnh_value(qnh_text), ta as int) as u16)
    }
}

/// [TLC-06] Contract of `transition_level`: the result is exactly what the
/// spec says, for every possible QNH text and transition altitude.
/// Bound in open-pdd.toml: `ensures = ["transition_level_post(qnh_text@, ta, r)"]`.
pub open spec fn transition_level_post(
    qnh_text: Seq<u8>,
    ta: i32,
    r: Result<u16, TlError>,
) -> bool {
    r == spec_transition_level(qnh_text, ta)
}

/// [TLC-05] [TLC-06] [TLC-07] Property of the spec: whenever the calculation
/// gives a level, it is the lowest level meeting the rule for the QNH the text
/// spells, it lies from FL10 to FL230, and the conversion to `u16` loses
/// nothing.
pub proof fn lemma_ok_result_is_transition_level(qnh_text: Seq<u8>, ta: i32)
    ensures
        spec_transition_level(qnh_text, ta) matches Ok(n) ==> (
            10 <= n <= 230
            && is_transition_level(qnh_value(qnh_text), ta as int, n as int)),
{
    if qnh_well_formed(qnh_text) && qnh_in_range(qnh_value(qnh_text)) && ta_in_range(ta as int) {
        lemma_level_is_lowest(qnh_value(qnh_text), ta as int);
    }
}

// ---------------------------------------------------------------------------
// Spec examples (written from the requirements, not from any code)
//
// Text is written as ASCII codes: tab 9, newline 10, CR 13, space 32,
// '+' 43, ',' 44, '-' 45, '.' 46, '0'..'9' 48..57, 'P' 80, 'Q' 81,
// 'a' 97, 'b' 98, 'c' 99, 'h' 104.
// ---------------------------------------------------------------------------

/// [TLC-01] Example: "1013" reads as 1013 hPa.
proof fn example_tlc01_plain()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8]) == Some(1013u16),
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8]) == Some(1013u16)) by (compute);
}

/// [TLC-01] Example: "  1013\t" (spaces before, tab after) reads as 1013 hPa.
proof fn example_tlc01_padding_both_ends()
    ensures
        spec_parse_qnh(seq![32u8, 32u8, 49u8, 48u8, 49u8, 51u8, 9u8]) == Some(1013u16),
{
    assert(spec_parse_qnh(seq![32u8, 32u8, 49u8, 48u8, 49u8, 51u8, 9u8]) == Some(1013u16))
        by (compute);
}

/// [TLC-01] Example: "\t 1013" (tab then space at the start) reads as 1013 hPa.
proof fn example_tlc01_tab_at_start()
    ensures
        spec_parse_qnh(seq![9u8, 32u8, 49u8, 48u8, 49u8, 51u8]) == Some(1013u16),
{
    assert(spec_parse_qnh(seq![9u8, 32u8, 49u8, 48u8, 49u8, 51u8]) == Some(1013u16))
        by (compute);
}

/// [TLC-01] Example: "0998" with TA 3000 ft goes through the whole
/// calculation: required 3000 + 1000 + 15 x 30 = 4450 ft, so FL45.
proof fn example_tlc01_leading_zero_end_to_end()
    ensures
        spec_transition_level(seq![48u8, 57u8, 57u8, 56u8], 3000i32) == Ok::<u16, TlError>(
            45u16,
        ),
{
    assert(spec_transition_level(seq![48u8, 57u8, 57u8, 56u8], 3000i32) == Ok::<u16, TlError>(
        45u16,
    )) by (compute);
}

/// [TLC-01] Example: "0950" (4 digits with a leading zero, lowest QNH in
/// range) with TA 3000 ft gives FL60.
proof fn example_tlc01_leading_zero_lowest_qnh()
    ensures
        spec_transition_level(seq![48u8, 57u8, 53u8, 48u8], 3000i32) == Ok::<u16, TlError>(
            60u16,
        ),
{
    assert(spec_transition_level(seq![48u8, 57u8, 53u8, 48u8], 3000i32) == Ok::<u16, TlError>(
        60u16,
    )) by (compute);
}

/// [TLC-01] Example: "0998" reads as 998 hPa (leading zero allowed).
proof fn example_tlc01_leading_zero()
    ensures
        spec_parse_qnh(seq![48u8, 57u8, 57u8, 56u8]) == Some(998u16),
{
    assert(spec_parse_qnh(seq![48u8, 57u8, 57u8, 56u8]) == Some(998u16)) by (compute);
}

/// [TLC-01] Example: a single digit "7" is well formed and reads as 7 (TLC-03
/// then rejects it as out of range).
proof fn example_tlc01_one_digit()
    ensures
        spec_parse_qnh(seq![55u8]) == Some(7u16),
{
    assert(spec_parse_qnh(seq![55u8]) == Some(7u16)) by (compute);
}

/// [TLC-02] Example: empty text is not a number.
proof fn example_tlc02_empty()
    ensures
        spec_parse_qnh(Seq::<u8>::empty()) == None::<u16>,
{
    assert(spec_parse_qnh(Seq::<u8>::empty()) == None::<u16>) by (compute);
}

/// [TLC-02] Example: text made only of padding ("  \t") is not a number.
proof fn example_tlc02_only_padding()
    ensures
        spec_parse_qnh(seq![32u8, 32u8, 9u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![32u8, 32u8, 9u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "10 13" (space inside the number) is not a number.
proof fn example_tlc02_inner_space()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 32u8, 49u8, 51u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 32u8, 49u8, 51u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "10\t13" (tab inside the number) is not a number.
proof fn example_tlc02_inner_tab()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 9u8, 49u8, 51u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 9u8, 49u8, 51u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "+1013" (sign) is not a number.
proof fn example_tlc02_plus_sign()
    ensures
        spec_parse_qnh(seq![43u8, 49u8, 48u8, 49u8, 51u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![43u8, 49u8, 48u8, 49u8, 51u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "-5" (sign) is not a number.
proof fn example_tlc02_minus_sign()
    ensures
        spec_parse_qnh(seq![45u8, 53u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![45u8, 53u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "1013.0" (decimal point) is not a number.
proof fn example_tlc02_decimal_point()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 46u8, 48u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 46u8, 48u8]) == None::<u16>)
        by (compute);
}

/// [TLC-02] Example: "1013,0" (decimal comma) is not a number.
proof fn example_tlc02_decimal_comma()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 44u8, 48u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 44u8, 48u8]) == None::<u16>)
        by (compute);
}

/// [TLC-02] Example: "1013hPa" (units) is not a number.
proof fn example_tlc02_units()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 104u8, 80u8, 97u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 104u8, 80u8, 97u8]) == None::<u16>)
        by (compute);
}

/// [TLC-02] Example: "Q1013" (letter prefix) is not a number.
proof fn example_tlc02_letter_prefix()
    ensures
        spec_parse_qnh(seq![81u8, 49u8, 48u8, 49u8, 51u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![81u8, 49u8, 48u8, 49u8, 51u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "01013" (5 digits, even with a leading zero) is not a
/// number.
proof fn example_tlc02_five_digits_leading_zero()
    ensures
        spec_parse_qnh(seq![48u8, 49u8, 48u8, 49u8, 51u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![48u8, 49u8, 48u8, 49u8, 51u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "10130" (5 digits) is not a number.
proof fn example_tlc02_five_digits()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 48u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 48u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "1013\n" (trailing newline is not padding) is not a
/// number.
proof fn example_tlc02_trailing_newline()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 10u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 10u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: "1013\r" (trailing carriage return) is not a number.
proof fn example_tlc02_trailing_cr()
    ensures
        spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 13u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![49u8, 48u8, 49u8, 51u8, 13u8]) == None::<u16>) by (compute);
}

/// [TLC-02] Example: a leading non-breaking space (UTF-8 bytes C2 A0) before
/// "1013" is not a number.
proof fn example_tlc02_nbsp()
    ensures
        spec_parse_qnh(seq![0xC2u8, 0xA0u8, 49u8, 48u8, 49u8, 51u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![0xC2u8, 0xA0u8, 49u8, 48u8, 49u8, 51u8]) == None::<u16>)
        by (compute);
}

/// [TLC-02] Example: full-width digits "１０１３" (UTF-8 EF BC 91, EF BC 90,
/// EF BC 91, EF BC 93) are not a number.
proof fn example_tlc02_fullwidth_digits()
    ensures
        spec_parse_qnh(
            seq![
                0xEFu8, 0xBCu8, 0x91u8, 0xEFu8, 0xBCu8, 0x90u8,
                0xEFu8, 0xBCu8, 0x91u8, 0xEFu8, 0xBCu8, 0x93u8,
            ],
        ) == None::<u16>,
{
    assert(spec_parse_qnh(
        seq![
            0xEFu8, 0xBCu8, 0x91u8, 0xEFu8, 0xBCu8, 0x90u8,
            0xEFu8, 0xBCu8, 0x91u8, 0xEFu8, 0xBCu8, 0x93u8,
        ],
    ) == None::<u16>) by (compute);
}

/// [TLC-03] Example: QNH "950" (lowest in range), TA 3000 ft is accepted.
/// Required 3000 + 1000 + 63 x 30 = 5890 ft, so FL60.
proof fn example_tlc03_lowest_in_range()
    ensures
        spec_transition_level(seq![57u8, 53u8, 48u8], 3000i32) == Ok::<u16, TlError>(60u16),
{
    assert(spec_transition_level(seq![57u8, 53u8, 48u8], 3000i32) == Ok::<u16, TlError>(60u16))
        by (compute);
}

/// [TLC-03] Example: QNH "949" (just below range) is out of range.
proof fn example_tlc03_just_below()
    ensures
        spec_transition_level(seq![57u8, 52u8, 57u8], 3000i32) == Err::<u16, TlError>(
            TlError::QnhOutOfRange,
        ),
{
    assert(spec_transition_level(seq![57u8, 52u8, 57u8], 3000i32) == Err::<u16, TlError>(
        TlError::QnhOutOfRange,
    )) by (compute);
}

/// [TLC-03] Example: QNH "1050" (highest in range), TA 3000 ft is accepted.
/// Required 3000 + 1000 - 37 x 30 = 2890 ft, so FL30.
proof fn example_tlc03_highest_in_range()
    ensures
        spec_transition_level(seq![49u8, 48u8, 53u8, 48u8], 3000i32) == Ok::<u16, TlError>(
            30u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 53u8, 48u8], 3000i32) == Ok::<u16, TlError>(
        30u16,
    )) by (compute);
}

/// [TLC-03] Example: QNH "1051" (just above range) is out of range.
proof fn example_tlc03_just_above()
    ensures
        spec_transition_level(seq![49u8, 48u8, 53u8, 49u8], 3000i32) == Err::<u16, TlError>(
            TlError::QnhOutOfRange,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 53u8, 49u8], 3000i32) == Err::<u16, TlError>(
        TlError::QnhOutOfRange,
    )) by (compute);
}

/// [TLC-03] Example: QNH "0" is a number but out of range.
proof fn example_tlc03_zero()
    ensures
        spec_transition_level(seq![48u8], 3000i32) == Err::<u16, TlError>(
            TlError::QnhOutOfRange,
        ),
{
    assert(spec_transition_level(seq![48u8], 3000i32) == Err::<u16, TlError>(
        TlError::QnhOutOfRange,
    )) by (compute);
}

/// [TLC-04] Example: TA 999 ft (just below range) is out of range.
proof fn example_tlc04_just_below()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 999i32) == Err::<u16, TlError>(
            TlError::TaOutOfRange,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 999i32) == Err::<u16, TlError>(
        TlError::TaOutOfRange,
    )) by (compute);
}

/// [TLC-04] Example: TA 1000 ft (lowest in range) with QNH 1013 gives FL20.
proof fn example_tlc04_lowest_in_range()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 1000i32) == Ok::<u16, TlError>(
            20u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 1000i32) == Ok::<u16, TlError>(
        20u16,
    )) by (compute);
}

/// [TLC-04] Example: TA 4500 ft (not a multiple of 1000) with QNH 1013 is
/// accepted and gives FL55.
proof fn example_tlc04_not_multiple_of_1000()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 4500i32) == Ok::<u16, TlError>(
            55u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 4500i32) == Ok::<u16, TlError>(
        55u16,
    )) by (compute);
}

/// [TLC-04] Example: TA 20000 ft (highest in range) with QNH 1013 gives FL210.
proof fn example_tlc04_highest_in_range()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 20000i32) == Ok::<u16, TlError>(
            210u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 20000i32) == Ok::<u16, TlError>(
        210u16,
    )) by (compute);
}

/// [TLC-04] Example: TA 20001 ft (just above range) is out of range.
proof fn example_tlc04_just_above()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 20001i32) == Err::<u16, TlError>(
            TlError::TaOutOfRange,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 20001i32) == Err::<u16, TlError>(
        TlError::TaOutOfRange,
    )) by (compute);
}

/// [TLC-04] Example: at the lowest QNH (950), TA 999 ft is out of range.
proof fn example_tlc04_just_below_at_qnh_950()
    ensures
        spec_transition_level(seq![57u8, 53u8, 48u8], 999i32) == Err::<u16, TlError>(
            TlError::TaOutOfRange,
        ),
{
    assert(spec_transition_level(seq![57u8, 53u8, 48u8], 999i32) == Err::<u16, TlError>(
        TlError::TaOutOfRange,
    )) by (compute);
}

/// [TLC-04] Example: at the lowest QNH (950), TA 1000 ft is accepted.
/// Required 1000 + 1000 + 63 x 30 = 3890 ft, so FL40.
proof fn example_tlc04_lowest_at_qnh_950()
    ensures
        spec_transition_level(seq![57u8, 53u8, 48u8], 1000i32) == Ok::<u16, TlError>(40u16),
{
    assert(spec_transition_level(seq![57u8, 53u8, 48u8], 1000i32) == Ok::<u16, TlError>(40u16))
        by (compute);
}

/// [TLC-04] Example: at the highest QNH (1050), TA 20000 ft is accepted.
/// Required 20000 + 1000 - 37 x 30 = 19890 ft, so FL200.
proof fn example_tlc04_highest_at_qnh_1050()
    ensures
        spec_transition_level(seq![49u8, 48u8, 53u8, 48u8], 20000i32) == Ok::<u16, TlError>(
            200u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 53u8, 48u8], 20000i32) == Ok::<u16, TlError>(
        200u16,
    )) by (compute);
}

/// [TLC-04] Example: at the highest QNH (1050), TA 20001 ft is out of range.
proof fn example_tlc04_just_above_at_qnh_1050()
    ensures
        spec_transition_level(seq![49u8, 48u8, 53u8, 48u8], 20001i32) == Err::<u16, TlError>(
            TlError::TaOutOfRange,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 53u8, 48u8], 20001i32) == Err::<u16, TlError>(
        TlError::TaOutOfRange,
    )) by (compute);
}

/// [TLC-04] Example: TA 0 ft is out of range.
proof fn example_tlc04_zero()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 0i32) == Err::<u16, TlError>(
            TlError::TaOutOfRange,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 0i32) == Err::<u16, TlError>(
        TlError::TaOutOfRange,
    )) by (compute);
}

/// [TLC-04] Example: TA -500 ft (negative) is out of range.
proof fn example_tlc04_negative()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], -500i32) == Err::<u16, TlError>(
            TlError::TaOutOfRange,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], -500i32) == Err::<u16, TlError>(
        TlError::TaOutOfRange,
    )) by (compute);
}

/// [TLC-05] Example (intent table): QNH 1013, TA 3000 ft gives FL40.
proof fn example_tlc05_standard()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 3000i32) == Ok::<u16, TlError>(
            40u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 3000i32) == Ok::<u16, TlError>(
        40u16,
    )) by (compute);
}

/// [TLC-05] Example (intent table): QNH 1013, TA 3500 ft needs exactly
/// 4500 ft, and equality is enough, so FL45 (not FL50).
proof fn example_tlc05_exact_equality()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 3500i32) == Ok::<u16, TlError>(
            45u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 3500i32) == Ok::<u16, TlError>(
        45u16,
    )) by (compute);
}

/// [TLC-05] Example (intent table): QNH 1000, TA 3000 ft needs 4390 ft, so FL45.
proof fn example_tlc05_low_qnh()
    ensures
        spec_transition_level(seq![49u8, 48u8, 48u8, 48u8], 3000i32) == Ok::<u16, TlError>(
            45u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 48u8, 48u8], 3000i32) == Ok::<u16, TlError>(
        45u16,
    )) by (compute);
}

/// [TLC-05] Example (intent table): QNH 1030, TA 5000 ft needs 5490 ft, so FL55.
proof fn example_tlc05_high_qnh()
    ensures
        spec_transition_level(seq![49u8, 48u8, 51u8, 48u8], 5000i32) == Ok::<u16, TlError>(
            55u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 51u8, 48u8], 5000i32) == Ok::<u16, TlError>(
        55u16,
    )) by (compute);
}

/// [TLC-05] Example (intent table): QNH 1050, TA 1000 ft needs 890 ft, so FL10,
/// the lowest possible result.
proof fn example_tlc05_lowest_result()
    ensures
        spec_transition_level(seq![49u8, 48u8, 53u8, 48u8], 1000i32) == Ok::<u16, TlError>(
            10u16,
        ),
{
    assert(spec_transition_level(seq![49u8, 48u8, 53u8, 48u8], 1000i32) == Ok::<u16, TlError>(
        10u16,
    )) by (compute);
}

/// [TLC-05] Example (intent table): QNH 950, TA 20000 ft needs 22890 ft, so
/// FL230, the highest possible result.
proof fn example_tlc05_highest_result()
    ensures
        spec_transition_level(seq![57u8, 53u8, 48u8], 20000i32) == Ok::<u16, TlError>(230u16),
{
    assert(spec_transition_level(seq![57u8, 53u8, 48u8], 20000i32) == Ok::<u16, TlError>(
        230u16,
    )) by (compute);
}

/// [TLC-05] Example: the rule itself. For QNH 1013 and TA 3000 ft, FL40 meets
/// the rule and FL35 does not.
proof fn example_tlc05_rule_boundary()
    ensures
        meets_rule(1013, 3000, 40),
        !meets_rule(1013, 3000, 35),
{
}

/// [TLC-06] Example: both inputs bad ("abc", TA 0 ft) reports the QNH error.
proof fn example_tlc06_both_bad_malformed()
    ensures
        spec_transition_level(seq![97u8, 98u8, 99u8], 0i32) == Err::<u16, TlError>(
            TlError::QnhNotNumber,
        ),
{
    assert(spec_transition_level(seq![97u8, 98u8, 99u8], 0i32) == Err::<u16, TlError>(
        TlError::QnhNotNumber,
    )) by (compute);
}

/// [TLC-06] Example: QNH out of range ("900") and TA out of range (0 ft)
/// reports "QNH out of range".
proof fn example_tlc06_both_bad_range()
    ensures
        spec_transition_level(seq![57u8, 48u8, 48u8], 0i32) == Err::<u16, TlError>(
            TlError::QnhOutOfRange,
        ),
{
    assert(spec_transition_level(seq![57u8, 48u8, 48u8], 0i32) == Err::<u16, TlError>(
        TlError::QnhOutOfRange,
    )) by (compute);
}

/// [TLC-06] Example: padded text " 1013 " goes through the whole calculation:
/// TA 3000 ft gives FL40.
proof fn example_tlc06_padded_end_to_end()
    ensures
        spec_transition_level(seq![32u8, 49u8, 48u8, 49u8, 51u8, 32u8], 3000i32) == Ok::<
            u16,
            TlError,
        >(40u16),
{
    assert(spec_transition_level(seq![32u8, 49u8, 48u8, 49u8, 51u8, 32u8], 3000i32) == Ok::<
        u16,
        TlError,
    >(40u16)) by (compute);
}

/// [TLC-07] Example (derived): the most negative `i32` transition altitude is
/// rejected, not wrapped.
proof fn example_tlc07_ta_i32_min()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], -2147483648i32) == Err::<
            u16,
            TlError,
        >(TlError::TaOutOfRange),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], -2147483648i32) == Err::<
        u16,
        TlError,
    >(TlError::TaOutOfRange)) by (compute);
}

/// [TLC-07] Example (derived): the largest `i32` transition altitude is
/// rejected, not wrapped.
proof fn example_tlc07_ta_i32_max()
    ensures
        spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 2147483647i32) == Err::<
            u16,
            TlError,
        >(TlError::TaOutOfRange),
{
    assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 2147483647i32) == Err::<
        u16,
        TlError,
    >(TlError::TaOutOfRange)) by (compute);
}

/// [TLC-06] [TLC-07] Example: a long run of digits ("99999999") with a bad TA
/// (0 ft) gives "QNH not a number" through the whole calculation, not "QNH
/// out of range" and not the TA error.
proof fn example_tlc06_long_digits_and_bad_ta()
    ensures
        spec_transition_level(seq![57u8, 57u8, 57u8, 57u8, 57u8, 57u8, 57u8, 57u8], 0i32)
            == Err::<u16, TlError>(TlError::QnhNotNumber),
{
    assert(spec_transition_level(seq![57u8, 57u8, 57u8, 57u8, 57u8, 57u8, 57u8, 57u8], 0i32)
        == Err::<u16, TlError>(TlError::QnhNotNumber)) by (compute);
}

/// [TLC-07] Example (derived): a long run of digits ("99999999") is rejected
/// as not a number rather than overflowing.
proof fn example_tlc07_long_digits()
    ensures
        spec_parse_qnh(seq![57u8, 57u8, 57u8, 57u8, 57u8, 57u8, 57u8, 57u8]) == None::<u16>,
{
    assert(spec_parse_qnh(seq![57u8, 57u8, 57u8, 57u8, 57u8, 57u8, 57u8, 57u8]) == None::<u16>)
        by (compute);
}

// ---------------------------------------------------------------------------
// Satisfiability: every input has at least one allowed result
// ---------------------------------------------------------------------------

/// [TLC-01] `parse_qnh` can always return something its postcondition allows.
proof fn sat_parse_qnh(s: Seq<u8>)
    ensures
        exists|r: Option<u16>| parse_qnh_post(s, r),
{
    assert(parse_qnh_post(s, spec_parse_qnh(s)));
}

/// [TLC-06] `transition_level` can always return something its postcondition
/// allows.
proof fn sat_transition_level(qnh_text: Seq<u8>, ta: i32)
    ensures
        exists|r: Result<u16, TlError>| transition_level_post(qnh_text, ta, r),
{
    assert(transition_level_post(qnh_text, ta, spec_transition_level(qnh_text, ta)));
}

} // verus!
