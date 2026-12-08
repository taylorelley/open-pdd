//! Requirement-based tests of the compiled verified core (TCB-02, TCB-03).
//!
//! These requirements are formally proved, so the tests are not the main
//! evidence. They check that the compiled code (after Verus erases ghost code
//! and a standard rustc builds it) behaves as proved, which gives some
//! evidence for property preservation from source to object code.
//!
//! Expected values come from the requirements in `intent.md`, not from the
//! code. The exhaustive sweep compares against `oracle_level`, an independent
//! plain-Rust reading of TLC-05 that searches upward for the lowest level.
//! All data is synthetic.

use transition_level::spec::TlError;
use transition_level::verified::{parse_qnh, transition_level};

// ---------------------------------------------------------------------------
// Independent oracles, written from intent.md (not from src/)
// ---------------------------------------------------------------------------

/// [TLC-05] Lowest flight level n, a multiple of 5, with
/// n x 100 - (1013 - QNH) x 30 >= TA + 1000. Searches upward from 0.
fn oracle_level(qnh: i64, ta: i64) -> u16 {
    let mut n: i64 = 0;
    loop {
        if n * 100 - (1013 - qnh) * 30 >= ta + 1000 {
            return n as u16;
        }
        n += 5;
    }
}

/// [TLC-01] [TLC-02] Remove spaces and tabs at both ends; accept 1 to 4 ASCII
/// digits and nothing else.
fn oracle_parse(s: &[u8]) -> Option<u16> {
    let is_pad = |b: &u8| *b == b' ' || *b == b'\t';
    let start = s.iter().position(|b| !is_pad(b)).unwrap_or(s.len());
    let end = s.iter().rposition(|b| !is_pad(b)).map_or(start, |e| e + 1);
    let core = &s[start..end.max(start)];
    if core.is_empty() || core.len() > 4 || !core.iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(core.iter().fold(0u16, |v, b| v * 10 + u16::from(b - b'0')))
}

// ---------------------------------------------------------------------------
// TLC-01: well-formed QNH text
// ---------------------------------------------------------------------------

/// [TLC-01] Plain, padded and leading-zero text reads as its value.
#[test]
fn tlc01_reads_well_formed_text() {
    assert_eq!(parse_qnh(b"1013"), Some(1013));
    assert_eq!(parse_qnh(b"  1013\t"), Some(1013));
    assert_eq!(parse_qnh(b"\t 1013"), Some(1013));
    assert_eq!(parse_qnh(b" \t \t1013 \t "), Some(1013));
    assert_eq!(parse_qnh(b"0998"), Some(998));
    assert_eq!(parse_qnh(b"7"), Some(7));
    assert_eq!(parse_qnh(b"0"), Some(0));
    assert_eq!(parse_qnh(b"9999"), Some(9999));
}

/// [TLC-01] Every digit string of 1 to 4 digits (11 110 of them, leading
/// zeros included) reads as its base-10 value.
#[test]
fn tlc01_exhaustive_one_to_four_digits() {
    for width in 1..=4usize {
        for v in 0..10u32.pow(width as u32) {
            let text = format!("{:0width$}", v, width = width);
            assert_eq!(parse_qnh(text.as_bytes()), Some(v as u16), "text {text:?}");
        }
    }
}

/// [TLC-01] [TLC-02] Every byte string of length 0 to 2 (65 793 strings, all
/// 256 byte values) is read exactly as the oracle reads it.
#[test]
fn tlc01_tlc02_all_short_byte_strings_match_oracle() {
    assert_eq!(parse_qnh(b""), oracle_parse(b""));
    for a in 0..=255u8 {
        assert_eq!(parse_qnh(&[a]), oracle_parse(&[a]), "bytes {:?}", [a]);
        for b in 0..=255u8 {
            let s = [a, b];
            assert_eq!(parse_qnh(&s), oracle_parse(&s), "bytes {s:?}");
        }
    }
}

/// [TLC-01] [TLC-02] Every string of length 0 to 6 over an alphabet of
/// padding, digits and near-miss characters (about 3.3 million strings) is
/// read exactly as the oracle reads it.
#[test]
fn tlc01_tlc02_mixed_alphabet_matches_oracle() {
    const ALPHABET: [u8; 12] = [b' ', b'\t', b'0', b'1', b'5', b'9', b'\n', b'+', b'.', b'a', 0x80, 0xC2];
    let mut buf = [0u8; 6];
    for len in 0..=6usize {
        let total = ALPHABET.len().pow(len as u32);
        for mut idx in 0..total {
            for slot in buf.iter_mut().take(len) {
                *slot = ALPHABET[idx % ALPHABET.len()];
                idx /= ALPHABET.len();
            }
            let s = &buf[..len];
            assert_eq!(parse_qnh(s), oracle_parse(s), "bytes {s:?}");
        }
    }
}

// ---------------------------------------------------------------------------
// TLC-02: malformed QNH text
// ---------------------------------------------------------------------------

/// [TLC-02] Each abnormal case listed in the requirement is "not a number".
#[test]
fn tlc02_rejects_each_listed_case() {
    let cases: [&[u8]; 20] = [
        b"",
        b"   ",
        b" \t ",
        b"10 13",
        b"10\t13",
        b"+1013",
        b"-5",
        b"1013.0",
        b"1013,0",
        b"1013hPa",
        b"Q1013",
        b"01013",
        b"10130",
        b"99999999",
        b"1013\n",
        b"\r1013",
        b"\x0b1013",
        b"\xc2\xa01013",
        "１０１３".as_bytes(),
        "١٠١٣".as_bytes(),
    ];
    for s in cases {
        assert_eq!(parse_qnh(s), None, "bytes {s:?}");
        assert_eq!(transition_level(s, 3000), Err(TlError::QnhNotNumber), "bytes {s:?}");
    }
}

// ---------------------------------------------------------------------------
// TLC-03: QNH range
// ---------------------------------------------------------------------------

/// [TLC-03] 950 and 1050 hPa are in range; 949 and 1051 are not.
#[test]
fn tlc03_qnh_limits() {
    assert_eq!(transition_level(b"949", 3000), Err(TlError::QnhOutOfRange));
    assert_eq!(transition_level(b"950", 3000), Ok(60));
    assert_eq!(transition_level(b"1050", 3000), Ok(30));
    assert_eq!(transition_level(b"1051", 3000), Err(TlError::QnhOutOfRange));
    assert_eq!(transition_level(b"0", 3000), Err(TlError::QnhOutOfRange));
    assert_eq!(transition_level(b"9999", 3000), Err(TlError::QnhOutOfRange));
}

/// [TLC-03] Every QNH value 0 to 9999 hPa, written as 4 digits: out of range
/// exactly outside 950 to 1050, otherwise the oracle's level.
#[test]
fn tlc03_exhaustive_qnh_values() {
    for q in 0..=9999i64 {
        let text = format!("{q:04}");
        let expected = if (950..=1050).contains(&q) {
            Ok(oracle_level(q, 3000))
        } else {
            Err(TlError::QnhOutOfRange)
        };
        assert_eq!(transition_level(text.as_bytes(), 3000), expected, "QNH {q}");
    }
}

// ---------------------------------------------------------------------------
// TLC-04: transition altitude range
// ---------------------------------------------------------------------------

/// [TLC-04] 1000 and 20000 ft are in range; 999 and 20001 are not; at the
/// lowest, standard and highest QNH.
#[test]
fn tlc04_ta_limits_at_several_qnh() {
    for qnh in [&b"950"[..], b"1013", b"1050"] {
        assert_eq!(transition_level(qnh, 999), Err(TlError::TaOutOfRange));
        assert!(transition_level(qnh, 1000).is_ok());
        assert!(transition_level(qnh, 20000).is_ok());
        assert_eq!(transition_level(qnh, 20001), Err(TlError::TaOutOfRange));
    }
    assert_eq!(transition_level(b"1013", 4500), Ok(55)); // not a multiple of 1000
}

/// [TLC-04] Zero, negative and extreme values are out of range.
#[test]
fn tlc04_rejects_zero_negative_and_extremes() {
    for ta in [0, -1, -500, -1000, 1_000_000, i32::MIN, i32::MIN + 1, i32::MAX, i32::MAX - 1] {
        assert_eq!(transition_level(b"1013", ta), Err(TlError::TaOutOfRange), "TA {ta}");
    }
}

/// [TLC-04] Every TA from -1000 to 22000 ft at QNH 1013: out of range
/// exactly outside 1000 to 20000, otherwise the oracle's level.
#[test]
fn tlc04_sweep_around_limits() {
    for ta in -1000..=22000i32 {
        let expected = if (1000..=20000).contains(&ta) {
            Ok(oracle_level(1013, i64::from(ta)))
        } else {
            Err(TlError::TaOutOfRange)
        };
        assert_eq!(transition_level(b"1013", ta), expected, "TA {ta}");
    }
}

// ---------------------------------------------------------------------------
// TLC-05: the transition level
// ---------------------------------------------------------------------------

/// [TLC-05] The worked examples in the intent.md table.
#[test]
fn tlc05_intent_table() {
    assert_eq!(transition_level(b"1013", 3000), Ok(40));
    assert_eq!(transition_level(b"1013", 3500), Ok(45)); // exactly 1000 ft is enough
    assert_eq!(transition_level(b"1000", 3000), Ok(45));
    assert_eq!(transition_level(b"1030", 5000), Ok(55));
    assert_eq!(transition_level(b"1050", 1000), Ok(10));
    assert_eq!(transition_level(b"950", 20000), Ok(230));
}

/// [TLC-05] Exhaustive: every QNH from 950 to 1050 hPa with every TA from
/// 1000 to 20000 ft (1 919 101 pairs) gives the oracle's level. Also checks
/// the level directly against the rule: a multiple of 5, meets the rule, and
/// 5 lower does not.
#[test]
fn tlc05_exhaustive_in_range_inputs() {
    for qnh in 950..=1050i64 {
        let text = qnh.to_string();
        for ta in 1000..=20000i64 {
            let got = transition_level(text.as_bytes(), ta as i32);
            let n = got.unwrap_or_else(|e| panic!("QNH {qnh} TA {ta}: {e:?}"));
            assert_eq!(n, oracle_level(qnh, ta), "QNH {qnh} TA {ta}");
            let n = i64::from(n);
            assert_eq!(n % 5, 0);
            assert!(n * 100 - (1013 - qnh) * 30 >= ta + 1000);
            assert!((n - 5) * 100 - (1013 - qnh) * 30 < ta + 1000);
            assert!((10..=230).contains(&n));
        }
    }
}

// ---------------------------------------------------------------------------
// TLC-06: order of checks
// ---------------------------------------------------------------------------

/// [TLC-06] QNH errors win over the TA error; a malformed QNH wins over an
/// out-of-range one.
#[test]
fn tlc06_error_order() {
    assert_eq!(transition_level(b"abc", 0), Err(TlError::QnhNotNumber));
    assert_eq!(transition_level(b"99999", 0), Err(TlError::QnhNotNumber));
    assert_eq!(transition_level(b"900", 0), Err(TlError::QnhOutOfRange));
    assert_eq!(transition_level(b"900", 3000), Err(TlError::QnhOutOfRange));
    assert_eq!(transition_level(b"1013", 0), Err(TlError::TaOutOfRange));
    assert_eq!(transition_level(b" 1013 ", 3000), Ok(40));
}

// ---------------------------------------------------------------------------
// TLC-07: robustness
// ---------------------------------------------------------------------------

/// [TLC-07] Very long inputs return a result without panicking.
#[test]
fn tlc07_very_long_inputs() {
    let digits = vec![b'9'; 1 << 20];
    assert_eq!(parse_qnh(&digits), None);
    assert_eq!(transition_level(&digits, i32::MIN), Err(TlError::QnhNotNumber));

    let mut padded = vec![b' '; 1 << 20];
    padded.extend_from_slice(b"1013");
    padded.extend(std::iter::repeat(b'\t').take(1 << 20));
    assert_eq!(parse_qnh(&padded), Some(1013));
    assert_eq!(transition_level(&padded, 3000), Ok(40));

    let only_padding = vec![b'\t'; 1 << 20];
    assert_eq!(parse_qnh(&only_padding), None);
}
