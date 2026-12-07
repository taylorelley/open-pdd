//! Tests for the trusted shell (TCB-01). These are the evidence for FPV-06,
//! which is not formally proved. All data is synthetic.

use flight_plan_validator::shell::normalise;
use flight_plan_validator::*;

// [FPV-06] Leading and trailing whitespace is ignored.
#[test]
fn fpv06_trims_whitespace() {
    assert_eq!(normalise("  F350\t\n").unwrap(), b"F350".to_vec());
    assert_eq!(
        check_field(FieldKind::CruisingLevel, " F350 "),
        Ok(FieldValue::CruisingLevel(CruisingLevel::FlightLevel(350)))
    );
}

// [FPV-06] Lower case letters are treated as upper case.
#[test]
fn fpv06_folds_case() {
    assert_eq!(normalise("zk1ab").unwrap(), b"ZK1AB".to_vec());
    assert_eq!(check_field(FieldKind::AircraftId, "zk1ab"), Ok(FieldValue::AircraftId));
    assert_eq!(
        check_field(FieldKind::CruisingLevel, "a045"),
        Ok(FieldValue::CruisingLevel(CruisingLevel::Altitude(45)))
    );
}

// [FPV-06] Non-ASCII text is rejected, including look-alike characters.
#[test]
fn fpv06_rejects_non_ascii() {
    // Full-width letters and digits look like "ZK1".
    assert_eq!(check_field(FieldKind::AircraftId, "\u{FF3A}\u{FF2B}\u{FF11}"), Err(FieldError::NotAscii));
    // Cyrillic capital A looks like Latin A.
    assert_eq!(check_field(FieldKind::CruisingLevel, "\u{0410}045"), Err(FieldError::NotAscii));
    // Unicode lower case that upper-cases to ASCII (Kelvin sign is not ASCII).
    assert_eq!(check_field(FieldKind::AircraftId, "\u{212A}ZA"), Err(FieldError::NotAscii));
    // Non-ASCII whitespace at either end is rejected, not trimmed away.
    assert_eq!(check_field(FieldKind::CruisingLevel, "\u{00A0}F350\u{00A0}"), Err(FieldError::NotAscii));
    assert_eq!(check_field(FieldKind::SsrCode, "2471\u{2003}"), Err(FieldError::NotAscii));
}

// [FPV-06] Internal whitespace is not removed, so the field is rejected.
#[test]
fn fpv06_keeps_internal_whitespace() {
    assert_eq!(check_field(FieldKind::SsrCode, "24 71"), Err(FieldError::Invalid));
}

// [FPV-06] Empty and whitespace-only text is rejected, not a panic.
#[test]
fn fpv06_empty() {
    for kind in [FieldKind::SsrCode, FieldKind::CruisingLevel, FieldKind::AircraftId] {
        assert_eq!(check_field(kind, ""), Err(FieldError::Invalid));
        assert_eq!(check_field(kind, "   "), Err(FieldError::Invalid));
    }
}

// The shell passes the emergency flag through from the verified core.
#[test]
fn shell_reports_emergency() {
    assert_eq!(
        check_field(FieldKind::SsrCode, "7700"),
        Ok(FieldValue::SsrCode { code: 0o7700, emergency: true })
    );
    assert_eq!(
        check_field(FieldKind::SsrCode, "2471"),
        Ok(FieldValue::SsrCode { code: 0o2471, emergency: false })
    );
}
