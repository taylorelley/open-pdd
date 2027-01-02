//! Tests of the trusted shell (TCB-01), through the real message bytes.

use control_grant::shell::{Node, Refusal};

fn node(id: u8, first: bool) -> Node {
    Node::start(id, first).unwrap()
}

#[test]
fn cg08_a_grant_travels_as_bytes() {
    let (mut a, mut b) = (node(0, true), node(1, false));
    let bytes = a.give(1).unwrap();
    assert!(!a.sector().control);
    assert_eq!(b.receive(&bytes), Ok(()));
    assert!(b.sector().control);
}

#[test]
fn cg08_bytes_that_are_not_a_grant_change_nothing() {
    let (mut a, mut b) = (node(0, true), node(1, false));
    let bytes = a.give(1).unwrap();
    let before = b;
    assert_eq!(b.receive(&[]), Err(Refusal::NotAGrant));
    assert_eq!(b.receive(&bytes[..11]), Err(Refusal::NotAGrant));
    let mut long = bytes.to_vec();
    long.push(0);
    assert_eq!(b.receive(&long), Err(Refusal::NotAGrant));
    let mut damaged = bytes;
    damaged[10] ^= 1;
    assert_eq!(b.receive(&damaged), Err(Refusal::NotAGrant));
    assert_eq!(b, before);
}

#[test]
fn cg08_a_refused_grant_changes_nothing() {
    let (mut a, mut c) = (node(0, true), node(2, false));
    let bytes = a.give(1).unwrap();
    let before = c;
    assert_eq!(c.receive(&bytes), Err(Refusal::NotForNow));
    assert_eq!(c, before);
}

/// The sequence that breaks `../../design/naive.qnt`: control goes 0 to 1 and
/// back, then the first grant arrives again.
#[test]
fn cg08_the_naive_designs_counterexample_is_harmless() {
    let (mut a, mut b) = (node(0, true), node(1, false));
    let first = a.give(1).unwrap();
    b.receive(&first).unwrap();
    let back = b.give(0).unwrap();
    a.receive(&back).unwrap();
    assert_eq!(b.receive(&first), Err(Refusal::NotForNow));
    assert!(a.sector().control && !b.sector().control);
}

#[test]
fn cg08_a_lost_grant_can_be_sent_again() {
    let (mut a, mut b) = (node(0, true), node(1, false));
    assert_eq!(a.resend(), None);
    let lost = a.give(1).unwrap();
    assert_eq!(a.resend(), Some(lost));
    b.receive(&a.resend().unwrap()).unwrap();
    let back = b.give(0).unwrap();
    a.receive(&back).unwrap();
    assert_eq!(a.resend(), None);
}

#[test]
fn cg08_a_refused_handover_sends_nothing() {
    let mut a = node(0, false);
    let before = a;
    assert_eq!(a.give(1), None);
    assert_eq!(a, before);
    assert!(Node::start(8, true).is_none());
}
