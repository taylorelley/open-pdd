//! Tests for the trusted shell (TCB-01). These are the evidence for HO-11,
//! which is not formally proved. All messages are synthetic.

use sector_handover::*;

// [HO-11] Each message type is read into the matching event.
#[test]
fn ho11_reads_each_message_type() {
    assert_eq!(parse_message("OFFER 1 2"), Ok(Event::Offer { by: 1, to: 2 }));
    assert_eq!(parse_message("ACCEPT 2"), Ok(Event::Accept { by: 2 }));
    assert_eq!(parse_message("REJECT 2"), Ok(Event::Reject { by: 2 }));
    assert_eq!(parse_message("CANCEL 1"), Ok(Event::Cancel { by: 1 }));
    assert_eq!(parse_message("TICK"), Ok(Event::Tick));
}

// [HO-11] Whitespace and case of the message type are forgiven.
#[test]
fn ho11_whitespace_and_case() {
    assert_eq!(parse_message("  offer\t1   2 \n"), Ok(Event::Offer { by: 1, to: 2 }));
    assert_eq!(parse_message("Accept 7"), Ok(Event::Accept { by: 7 }));
}

// [HO-11] Malformed messages are rejected, not guessed at.
#[test]
fn ho11_rejects_malformed() {
    assert_eq!(parse_message(""), Err(MessageError::UnknownKind));
    assert_eq!(parse_message("   "), Err(MessageError::UnknownKind));
    assert_eq!(parse_message("TAKE 2"), Err(MessageError::UnknownKind));
    assert_eq!(parse_message("OFFER 1"), Err(MessageError::WrongArity));
    assert_eq!(parse_message("ACCEPT 1 2"), Err(MessageError::WrongArity));
    assert_eq!(parse_message("TICK 5"), Err(MessageError::WrongArity));
    assert_eq!(parse_message("ACCEPT +2"), Err(MessageError::BadNumber));
    assert_eq!(parse_message("ACCEPT -1"), Err(MessageError::BadNumber));
    assert_eq!(parse_message("ACCEPT 256"), Err(MessageError::BadNumber));
    assert_eq!(parse_message("ACCEPT two"), Err(MessageError::BadNumber));
}

// [HO-11] Non-ASCII text is rejected, including look-alike digits and
// Unicode whitespace that `split_whitespace` would otherwise accept.
#[test]
fn ho11_rejects_non_ascii() {
    assert_eq!(parse_message("ACCEPT \u{FF12}"), Err(MessageError::NotAscii));
    assert_eq!(parse_message("ACCEPT\u{00A0}2"), Err(MessageError::NotAscii));
    assert_eq!(parse_message("\u{0410}CCEPT 2"), Err(MessageError::NotAscii));
}

// [HO-11] Unknown sector numbers are passed through and refused by the core.
#[test]
fn ho11_unknown_sector_refused_by_core() {
    let mut table = FlightTable::new();
    let f = table.add_flight(1, 0).unwrap();
    assert_eq!(
        apply_message(&mut table, f, "OFFER 1 9", 1),
        Ok(Outcome::Refused(Refusal::UnknownSector))
    );
}

// [HO-11] A short scripted exchange through the shell.
#[test]
fn ho11_scripted_handover() {
    let mut table = FlightTable::new();
    let f = table.add_flight(1, 0).unwrap();
    assert_eq!(apply_message(&mut table, f, "OFFER 1 2", 10), Ok(Outcome::Offered));
    assert_eq!(apply_message(&mut table, f, "ACCEPT 3", 11), Ok(Outcome::Refused(Refusal::NotOfferedSector)));
    assert_eq!(apply_message(&mut table, f, "ACCEPT 2", 12), Ok(Outcome::Transferred));
    assert_eq!(table.flight(f).unwrap().controller, 2);
    assert_eq!(apply_message(&mut table, f, "bogus", 13), Err(MessageError::UnknownKind));
}
