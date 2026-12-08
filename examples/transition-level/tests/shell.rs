//! Tests of the trusted shell (TCB-01) and the UTF-8 assumption (TCB-05).
//!
//! The shell is not proved. These tests check that it returns exactly what
//! the verified core returns for the text's bytes, and that typed text with
//! non-ASCII characters is rejected as the requirements say. Expected values
//! come from `intent.md`. All data is synthetic.

use transition_level::shell::transition_level_from_form;
use transition_level::spec::TlError;
use transition_level::verified::transition_level;

/// Texts covering TLC-01, TLC-02 and TLC-06, used to compare shell and core.
const TEXTS: [&str; 24] = [
    "1013", "  1013\t", "\t 1013", "0998", "0950", "950", "1050", "949", "1051", "0",
    "", "   ", "10 13", "10\t13", "+1013", "-5", "1013.0", "1013,0", "1013hPa", "Q1013",
    "01013", "1013\n", "\u{a0}1013", "１０１３",
];

/// [TLC-01] [TLC-02] [TLC-06] TCB-01: the shell's result equals the core's
/// result for the same bytes, for every test text and several TAs.
#[test]
fn tlc06_shell_matches_core() {
    for text in TEXTS {
        for ta in [i32::MIN, -1, 0, 999, 1000, 3000, 20000, 20001, i32::MAX] {
            assert_eq!(
                transition_level_from_form(text, ta),
                transition_level(text.as_bytes(), ta),
                "text {text:?} TA {ta}"
            );
        }
    }
}

/// [TLC-01] Typed text with padding and leading zeros.
#[test]
fn tlc01_shell_accepts_typed_text() {
    assert_eq!(transition_level_from_form("1013", 3000), Ok(40));
    assert_eq!(transition_level_from_form("  1013\t", 3000), Ok(40));
    assert_eq!(transition_level_from_form("\t 0998 ", 3000), Ok(45));
}

/// [TLC-02] Typed text in each listed malformed form is "not a number".
#[test]
fn tlc02_shell_rejects_malformed_text() {
    for text in [
        "", "   ", "10 13", "10\t13", "+1013", "-5", "1013.0", "1013,0", "1013hPa", "Q1013",
        "01013", "10130", "1013\n", "1013\r\n",
    ] {
        assert_eq!(transition_level_from_form(text, 3000), Err(TlError::QnhNotNumber), "{text:?}");
    }
}

/// [TLC-02] Non-ASCII look-alikes are rejected: non-breaking space, other
/// Unicode spaces, full-width and Arabic-Indic digits, superscript digits,
/// and a combining mark after a digit.
#[test]
fn tlc02_shell_rejects_non_ascii_look_alikes() {
    for text in [
        "\u{a0}1013",       // non-breaking space before
        "1013\u{a0}",       // non-breaking space after
        "\u{2003}1013",     // em space
        "\u{3000}1013",     // ideographic space
        "\u{feff}1013",     // byte order mark
        "１０１３",         // full-width digits
        "١٠١٣",             // Arabic-Indic digits
        "۱۰۱۳",             // extended Arabic-Indic digits
        "१०१३",             // Devanagari digits
        "¹⁰¹³",             // superscript digits
        "1013\u{301}",      // combining acute accent after the last digit
        "10\u{200b}13",     // zero-width space inside
    ] {
        assert_eq!(transition_level_from_form(text, 3000), Err(TlError::QnhNotNumber), "{text:?}");
    }
}

/// [TLC-02] TCB-05 boundary test: every non-ASCII Unicode scalar value
/// (1 111 936 of them) encodes to UTF-8 bytes that are all 0x80 or more, so
/// none of its bytes is an ASCII digit, space or tab.
#[test]
fn tlc02_tcb05_non_ascii_chars_encode_to_high_bytes() {
    let mut buf = [0u8; 4];
    let mut count = 0u32;
    for c in (0u32..=0x10FFFF).filter_map(char::from_u32).filter(|c| !c.is_ascii()) {
        let bytes = c.encode_utf8(&mut buf).as_bytes();
        assert!(bytes.iter().all(|b| *b >= 0x80), "U+{:04X} gives {bytes:?}", c as u32);
        count += 1;
    }
    assert_eq!(count, 0x110000 - 0x800 - 0x80); // all scalars, minus surrogates and ASCII
}

/// [TLC-02] TCB-05 boundary test through the shell: every non-ASCII Unicode
/// scalar value, placed before, inside or after "1013", gives "QNH not a
/// number".
#[test]
fn tlc02_tcb05_every_non_ascii_char_rejected_through_shell() {
    let mut text = String::with_capacity(16);
    for c in (0u32..=0x10FFFF).filter_map(char::from_u32).filter(|c| !c.is_ascii()) {
        for at in [0usize, 2, 4] {
            text.clear();
            text.push_str("1013");
            text.insert(at, c);
            assert_eq!(
                transition_level_from_form(&text, 3000),
                Err(TlError::QnhNotNumber),
                "U+{:04X} at {at}",
                c as u32
            );
        }
    }
}

/// [TLC-07] A 1 MB typed string returns a result through the shell.
#[test]
fn tlc07_shell_long_text() {
    let text = "9".repeat(1 << 20);
    assert_eq!(transition_level_from_form(&text, 3000), Err(TlError::QnhNotNumber));
    let padded = format!("{}1013{}", " ".repeat(1 << 20), "\t".repeat(1 << 20));
    assert_eq!(transition_level_from_form(&padded, 3000), Ok(40));
}
