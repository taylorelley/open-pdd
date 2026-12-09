//! Requirement-based tests of the compiled verified core.
//!
//! These requirements are formally proved, so the tests are not the main
//! evidence. They check that the compiled code (after Verus erases ghost code
//! and a standard rustc builds it) behaves as proved, which gives some
//! evidence for property preservation from source to object code.
//! All sectors, times and flights are synthetic.

use sector_handover::verified::*;

fn start(controller: u8) -> Handover {
    new_handover(controller, 0).expect("known sector")
}

fn offered(controller: u8, to: u8, at: u64) -> Handover {
    let (h, out) = step(start(controller), Event::Offer { by: controller, to }, at);
    assert_eq!(out, Outcome::Offered);
    h
}

#[test]
fn ho01_starts_under_one_known_sector() {
    let h = start(3);
    assert_eq!(h.controller, 3);
    assert_eq!(h.phase, Phase::Steady);
    assert_eq!(new_handover(NUM_SECTORS, 0), None);
    assert_eq!(new_handover(255, 0), None);
    // A state built by hand outside the verified constructors, with an
    // unknown controller or a self-offer, is refused and left unchanged.
    for bad in [
        Handover { controller: 200, phase: Phase::Steady, clock: 0 },
        Handover { controller: 1, phase: Phase::Offered { to: 1, at: 0 }, clock: 0 },
        Handover { controller: 1, phase: Phase::Offered { to: 2, at: 9 }, clock: 0 },
    ] {
        assert_eq!(step(bad, Event::Tick, 5), (bad, Outcome::Refused(Refusal::InvalidState)));
    }
}

#[test]
fn ho02_offer_rules() {
    let h = start(1);
    // Only the controlling sector may offer.
    assert_eq!(step(h, Event::Offer { by: 2, to: 3 }, 5).1, Outcome::Refused(Refusal::NotController));
    // Not to itself, and not to an unknown sector.
    assert_eq!(step(h, Event::Offer { by: 1, to: 1 }, 5).1, Outcome::Refused(Refusal::OfferToSelf));
    assert_eq!(step(h, Event::Offer { by: 1, to: 8 }, 5).1, Outcome::Refused(Refusal::UnknownSector));
    // One offer at a time.
    let o = offered(1, 2, 5);
    assert_eq!(step(o, Event::Offer { by: 1, to: 3 }, 6).1, Outcome::Refused(Refusal::OfferAlreadyOpen));
    // Offering does not move control.
    assert_eq!(o.controller, 1);
    assert_eq!(o.phase, Phase::Offered { to: 2, at: 5 });
}

#[test]
fn ho03_transfer_only_on_acceptance_by_offered_sector() {
    let o = offered(1, 2, 10);
    // A sector that was not offered the flight cannot take it.
    let (h, out) = step(o, Event::Accept { by: 3 }, 11);
    assert_eq!(out, Outcome::Refused(Refusal::NotOfferedSector));
    assert_eq!(h.controller, 1);
    // The offered sector accepts: control passes, offer closes.
    let (h, out) = step(o, Event::Accept { by: 2 }, 11);
    assert_eq!(out, Outcome::Transferred);
    assert_eq!(h.controller, 2);
    assert_eq!(h.phase, Phase::Steady);
    // No acceptance without an offer.
    assert_eq!(step(start(1), Event::Accept { by: 2 }, 1).1, Outcome::Refused(Refusal::NoOpenOffer));
}

#[test]
fn ho04_timeout_reverts() {
    let o = offered(1, 2, 10);
    // One unit before the timeout the offer is still open.
    let (h, out) = step(o, Event::Tick, 10 + OFFER_TIMEOUT - 1);
    assert_eq!(out, Outcome::NoChange);
    assert_eq!(h.phase, Phase::Offered { to: 2, at: 10 });
    // At the timeout it lapses and control stays with the offering sector.
    let (h, out) = step(o, Event::Tick, 10 + OFFER_TIMEOUT);
    assert_eq!(out, Outcome::Lapsed);
    assert_eq!((h.controller, h.phase), (1, Phase::Steady));
    // A late acceptance is refused, even with no Tick in between.
    let (h, out) = step(o, Event::Accept { by: 2 }, 10 + OFFER_TIMEOUT);
    assert_eq!(out, Outcome::Refused(Refusal::OfferLapsed));
    assert_eq!(h.controller, 1);
    // The offering sector can offer again straight away.
    assert_eq!(step(o, Event::Offer { by: 1, to: 3 }, 500).1, Outcome::Offered);
}

#[test]
fn ho05_reject_and_cancel() {
    let o = offered(4, 5, 0);
    let (h, out) = step(o, Event::Reject { by: 5 }, 1);
    assert_eq!((out, h.controller, h.phase), (Outcome::Rejected, 4, Phase::Steady));
    let (h, out) = step(o, Event::Cancel { by: 4 }, 1);
    assert_eq!((out, h.controller, h.phase), (Outcome::Cancelled, 4, Phase::Steady));
    // Only the offered sector may reject; only the controller may cancel.
    assert_eq!(step(o, Event::Reject { by: 6 }, 1).1, Outcome::Refused(Refusal::NotOfferedSector));
    assert_eq!(step(o, Event::Cancel { by: 5 }, 1).1, Outcome::Refused(Refusal::NotController));
}

#[test]
fn ho06_refused_events_change_nothing() {
    let o = offered(1, 2, 0);
    for e in [
        Event::Offer { by: 2, to: 1 },
        Event::Accept { by: 9 },
        Event::Reject { by: 3 },
        Event::Cancel { by: 2 },
    ] {
        let (h, out) = step(o, e, 1);
        assert!(matches!(out, Outcome::Refused(_)), "{e:?}");
        assert_eq!((h.controller, h.phase), (o.controller, o.phase), "{e:?}");
    }
}

#[test]
fn ho07_clock_going_back_is_refused() {
    let o = offered(1, 2, 50);
    let (h, out) = step(o, Event::Accept { by: 2 }, 49);
    assert_eq!(out, Outcome::Refused(Refusal::ClockWentBack));
    assert_eq!(h, o);
    // A refused event still moves the clock (documented in HO-07), so a
    // later message stamped before it is refused too.
    let (h, out) = step(o, Event::Offer { by: 5, to: 6 }, 60);
    assert_eq!(out, Outcome::Refused(Refusal::NotController));
    assert_eq!(step(h, Event::Accept { by: 2 }, 55).1, Outcome::Refused(Refusal::ClockWentBack));
}

#[test]
fn ho08_run_events_matches_step_by_step() {
    let history = [
        (Event::Offer { by: 0, to: 1 }, 1),
        (Event::Accept { by: 1 }, 2),
        (Event::Offer { by: 1, to: 2 }, 3),
        (Event::Tick, 3 + OFFER_TIMEOUT),
        (Event::Accept { by: 2 }, 4 + OFFER_TIMEOUT),
    ];
    let end = run_events(start(0), &history);
    assert_eq!(end.controller, 1); // the late acceptance did not transfer
    assert_eq!(end.phase, Phase::Steady);
}

/// Small deterministic pseudo-random generator, so the test needs no crates.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

#[test]
fn ho08_random_histories_keep_the_safety_properties() {
    // Proof covers every history; this exercises 200,000 random events on
    // the compiled code and checks the same properties at run time.
    let mut rng = Lcg(2026);
    let mut h = start(0);
    let mut now = 0u64;
    let mut transfers = 0;
    for _ in 0..200_000 {
        let s = |r: &mut Lcg| (r.next() % 10) as u8; // includes unknown 8, 9
        let e = match rng.next() % 5 {
            0 => Event::Offer { by: s(&mut rng), to: s(&mut rng) },
            1 => Event::Accept { by: s(&mut rng) },
            2 => Event::Reject { by: s(&mut rng) },
            3 => Event::Cancel { by: s(&mut rng) },
            _ => Event::Tick,
        };
        // Mostly forward in time, sometimes backwards, sometimes a long gap.
        let t = match rng.next() % 10 {
            0 => now.saturating_sub(5),
            1 => now + OFFER_TIMEOUT,
            _ => now + rng.next() % 20,
        };
        let (n, out) = step(h, e, t);
        assert!(n.controller < NUM_SECTORS);
        if let Phase::Offered { to, at } = n.phase {
            assert!(to < NUM_SECTORS && to != n.controller && at <= n.clock);
        }
        if n.controller != h.controller {
            assert_eq!(out, Outcome::Transferred);
            assert_eq!(e, Event::Accept { by: n.controller });
            // The offer to the new controller was open and still live.
            let Phase::Offered { to, at } = h.phase else { panic!("transfer without an open offer") };
            assert_eq!(to, n.controller);
            assert!(t >= h.clock && t - at < OFFER_TIMEOUT);
            transfers += 1;
        }
        h = n;
        now = h.clock;
    }
    assert!(transfers > 100, "generator should exercise transfers, got {transfers}");
}

#[test]
fn ho09_flight_table_keeps_flights_separate() {
    let mut table = FlightTable::new();
    let a = table.add_flight(1, 0).unwrap();
    let b = table.add_flight(1, 0).unwrap();
    assert_eq!(table.add_flight(8, 0), Err(Refusal::UnknownSector));
    assert_eq!(table.step_flight(a, Event::Offer { by: 1, to: 2 }, 1), Outcome::Offered);
    assert_eq!(table.step_flight(a, Event::Accept { by: 2 }, 2), Outcome::Transferred);
    assert_eq!(table.flight(a).unwrap().controller, 2);
    assert_eq!(table.flight(b).unwrap(), start(1)); // untouched
    assert_eq!(table.step_flight(99, Event::Tick, 3), Outcome::Refused(Refusal::UnknownFlight));
    assert_eq!(table.flight(99), None);
}

#[test]
fn ho09_flight_table_capacity() {
    let mut table = FlightTable::new();
    for _ in 0..MAX_FLIGHTS {
        table.add_flight(0, 0).unwrap();
    }
    assert_eq!(table.add_flight(0, 0), Err(Refusal::TableFull));
    assert_eq!(table.len(), MAX_FLIGHTS);
}

#[test]
fn ho10_no_panic_on_extreme_values() {
    // Proof covers every input; this exercises extremes in the binary.
    let odd = Handover { controller: 200, phase: Phase::Offered { to: 200, at: u64::MAX }, clock: 0 };
    for h in [odd, start(0), offered(0, 1, u64::MAX)] {
        for t in [0, 1, OFFER_TIMEOUT, u64::MAX - 1, u64::MAX] {
            for e in [Event::Tick, Event::Accept { by: 255 }, Event::Offer { by: 255, to: 0 }] {
                let (n, out) = step(h, e, t);
                if h == odd {
                    assert_eq!((n, out), (odd, Outcome::Refused(Refusal::InvalidState)));
                }
            }
        }
    }
}
