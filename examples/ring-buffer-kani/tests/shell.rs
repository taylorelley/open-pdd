//! Plain Rust tests of the ring buffer (the `test` gate runs cargo test).
//!
//! RB-002 and RB-003 are labelled tested: these tests are their evidence
//! for full and empty buffers, for buffers that have wrapped, and for which
//! byte is stored and returned. The Kani harnesses start from a fresh
//! buffer and check FIFO order on concrete values only.

use ring_buffer_kani::ring::{Ring, CAP};

fn full() -> Ring {
    let mut r = Ring::new();
    for i in 0..CAP as u8 {
        assert!(r.write(i));
    }
    r
}

#[test]
fn rb001_new_is_empty() {
    let r = Ring::new();
    assert_eq!(r.count(), 0);
}

#[test]
fn rb001_count_never_exceeds_capacity() {
    let mut r = full();
    for i in 0..10 {
        let _ = r.write(i);
        assert!(r.count() <= CAP);
    }
}

#[test]
fn rb002_write_to_non_full_stores_and_counts() {
    let mut r = Ring::new();
    assert!(r.write(7));
    assert_eq!(r.count(), 1);
    assert_eq!(r.read(), Some(7));
}

#[test]
fn rb002_full_refuses_and_changes_nothing() {
    let mut r = full();
    assert!(!r.write(99));
    assert_eq!(r.count(), CAP);
    for i in 0..CAP as u8 {
        assert_eq!(r.read(), Some(i));
    }
}

#[test]
fn rb003_read_returns_oldest_first() {
    let mut r = Ring::new();
    assert!(r.write(1));
    assert!(r.write(2));
    assert_eq!(r.read(), Some(1));
    assert_eq!(r.count(), 1);
    assert_eq!(r.read(), Some(2));
    assert_eq!(r.read(), None);
}

#[test]
fn rb003_empty_read_is_none_and_changes_nothing() {
    let mut r = Ring::new();
    assert_eq!(r.read(), None);
    assert_eq!(r.count(), 0);
    assert!(r.write(5));
    assert_eq!(r.read(), Some(5));
    assert_eq!(r.read(), None);
    assert_eq!(r.count(), 0);
}

#[test]
fn rb003_fifo_across_wrap_around() {
    let mut r = Ring::new();
    for i in 0..3 {
        assert!(r.write(i));
        assert_eq!(r.read(), Some(i));
    }
    for i in 10..10 + CAP as u8 {
        assert!(r.write(i));
    }
    for i in 10..10 + CAP as u8 {
        assert_eq!(r.read(), Some(i));
    }
}
