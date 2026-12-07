//! Requirement-based tests of the compiled verified core.
//!
//! These requirements are formally proved, so the tests are not the main
//! evidence. They check the compiled code (after Verus erases ghost code and
//! a standard rustc builds it) behaves as proved on sample inputs, which gives
//! some evidence for property preservation from source to object code.
//! All data is synthetic.

use flight_plan_validator::verified::*;

#[test]
fn fpv01_ssr_codes() {
    assert_eq!(parse_ssr_code(b"0000"), Some(0));
    assert_eq!(parse_ssr_code(b"7777"), Some(0o7777));
    assert_eq!(parse_ssr_code(b"2471"), Some(0o2471));
    assert_eq!(parse_ssr_code(b"2481"), None); // 8 is not octal
    assert_eq!(parse_ssr_code(b"247"), None);
    assert_eq!(parse_ssr_code(b"24710"), None);
    assert_eq!(parse_ssr_code(b""), None);
}

#[test]
fn fpv01_exhaustive_four_octal_digits() {
    // Every one of the 4096 valid codes round-trips.
    for v in 0u16..=0o7777 {
        let text = format!("{:04o}", v);
        assert_eq!(parse_ssr_code(text.as_bytes()), Some(v));
    }
}

#[test]
fn fpv02_emergency_codes() {
    assert!(is_emergency_code(0o7500));
    assert!(is_emergency_code(0o7600));
    assert!(is_emergency_code(0o7700));
    assert!(!is_emergency_code(0o7400));
    assert!(!is_emergency_code(0o7777));
    assert_eq!(SSR_7500, 0o7500);
    assert_eq!(SSR_7600, 0o7600);
    assert_eq!(SSR_7700, 0o7700);
}

#[test]
fn fpv03_cruising_levels() {
    assert_eq!(parse_cruising_level(b"F350"), Some(CruisingLevel::FlightLevel(350)));
    assert_eq!(parse_cruising_level(b"F600"), Some(CruisingLevel::FlightLevel(600)));
    assert_eq!(parse_cruising_level(b"F601"), None);
    assert_eq!(parse_cruising_level(b"A045"), Some(CruisingLevel::Altitude(45)));
    assert_eq!(parse_cruising_level(b"A150"), Some(CruisingLevel::Altitude(150)));
    assert_eq!(parse_cruising_level(b"A151"), None);
    assert_eq!(parse_cruising_level(b"F000"), None); // FPV-03a
    assert_eq!(parse_cruising_level(b"S1130"), None);
    assert_eq!(parse_cruising_level(b"VFR"), None);
    assert_eq!(parse_cruising_level(b"F35"), None);
}

#[test]
fn fpv04_aircraft_ids() {
    assert!(is_valid_aircraft_id(b"ZK"));
    assert!(is_valid_aircraft_id(b"ZK123"));
    assert!(is_valid_aircraft_id(b"ABC4567"));
    assert!(!is_valid_aircraft_id(b"Z")); // too short
    assert!(!is_valid_aircraft_id(b"ABCD5678")); // too long
    assert!(!is_valid_aircraft_id(b"1ABC")); // starts with a digit
    assert!(!is_valid_aircraft_id(b"ZK-123")); // hyphen
    assert!(!is_valid_aircraft_id(b"zk123")); // core expects upper case
}

#[test]
fn fpv05_no_panic_on_arbitrary_bytes() {
    // Proof covers every input; this just exercises odd ones in the binary.
    let samples: [&[u8]; 6] = [b"", b"\xff\xff\xff\xff", b"\x00\x00\x00\x00", b"FFFF", b"9999", &[0u8; 64]];
    for s in samples {
        let _ = parse_ssr_code(s);
        let _ = parse_cruising_level(s);
        let _ = is_valid_aircraft_id(s);
    }
}
