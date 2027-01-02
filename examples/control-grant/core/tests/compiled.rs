//! Tests of the proved functions as compiled, written from the requirements.

use control_grant::spec::{Grant, Sector};
use control_grant::verified::{give, start, take};

#[test]
fn cg06_only_known_sectors_start() {
    assert_eq!(start(7, true), Some(Sector { id: 7, control: true, seen: 0 }));
    assert_eq!(start(8, true), None);
    assert_eq!(start(255, false), None);
}

#[test]
fn cg02_giving_ends_control_and_names_the_next_epoch() {
    let s = Sector { id: 0, control: true, seen: 4 };
    let (after, grant) = give(s, 1).unwrap();
    assert!(!after.control);
    assert_eq!(grant, Grant { to: 1, epoch: 5 });
    assert_eq!(give(after, 1), None);
    assert_eq!(give(s, 0), None);
    assert_eq!(give(s, 8), None);
}

#[test]
fn cg03_old_repeated_and_misdirected_grants_are_refused() {
    let s = Sector { id: 1, control: false, seen: 4 };
    let after = take(s, Grant { to: 1, epoch: 5 }).unwrap();
    assert!(after.control);
    assert_eq!(take(after, Grant { to: 1, epoch: 5 }), None);
    assert_eq!(take(s, Grant { to: 1, epoch: 4 }), None);
    assert_eq!(take(s, Grant { to: 2, epoch: 5 }), None);
}

#[test]
fn cg07_no_overflow_at_the_last_epoch() {
    let last = Sector { id: 0, control: true, seen: u64::MAX };
    assert_eq!(give(last, 1), None);
}
