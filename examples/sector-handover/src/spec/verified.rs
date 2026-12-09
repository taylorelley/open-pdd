//! Verified core: the sector handover state machine.
//!
//! ILLUSTRATIVE ONLY. The protocol is invented for this example and is not
//! based on any real air traffic procedure.
//!
//! Everything in this file is inside `verus!` and is checked by Verus. This
//! is the implementation and its proof; the specification (the protocol, the
//! safety properties and the contract predicates) is in `spec.rs`, which is
//! locked. Each public function's contract calls only the locked `*_post`
//! predicate bound to it in `open-pdd.toml` (the `contract` gate checks
//! this), so a reviewer reads `spec.rs`, not this file.
//!
//! [HO-10] Verus also checks, for every function here and every input, that no
//! arithmetic overflows or underflows, no vector is indexed out of bounds, and
//! every loop and recursion terminates. No `assume`, `admit` or
//! `external_body` is used in this file; the `escape-hatch` gate enforces
//! that.
//!
//! Public executable functions have no `requires` clauses on their inputs, so
//! unverified callers (the shell, tests, other crates) cannot break them by
//! passing bad values. Bad values are refused, and the refusal is specified.
//!
//! This module is a child of `spec` so that it can see the private vector
//! inside `FlightTable`.

use vstd::prelude::*;

pub use crate::spec::*;

verus! {

// ---------------------------------------------------------------------------
// Implementation: one step
// ---------------------------------------------------------------------------

fn lapsed_exec(h: Handover, now: u64) -> (r: bool)
    ensures
        r == offer_lapsed(h, now),
{
    match h.phase {
        Phase::Steady => false,
        // The `at <= now` test comes first, so the subtraction cannot underflow
        // even on a state that is not well formed.
        Phase::Offered { at, .. } => at <= now && now - at >= OFFER_TIMEOUT,
    }
}

fn well_formed_exec(h: Handover) -> (r: bool)
    ensures
        r == well_formed(h),
{
    h.controller < NUM_SECTORS && match h.phase {
        Phase::Steady => true,
        Phase::Offered { to, at } => to < NUM_SECTORS && to != h.controller && at <= h.clock,
    }
}

/// Apply one event, stamped with time `now`, to one flight.
pub fn step(h: Handover, e: Event, now: u64) -> (r: (Handover, Outcome))
    ensures
        step_post(h, e, now, r),
{
    if !well_formed_exec(h) {
        return (h, Outcome::Refused(Refusal::InvalidState));
    }
    if now < h.clock {
        return (h, Outcome::Refused(Refusal::ClockWentBack));
    }
    let lapsed = lapsed_exec(h, now);
    let t = Handover {
        controller: h.controller,
        phase: if lapsed {
            Phase::Steady
        } else {
            h.phase
        },
        clock: now,
    };
    let no_offer = if lapsed {
        Refusal::OfferLapsed
    } else {
        Refusal::NoOpenOffer
    };
    match e {
        Event::Tick => (
            t,
            if lapsed {
                Outcome::Lapsed
            } else {
                Outcome::NoChange
            },
        ),
        Event::Offer { by, to } => {
            if by >= NUM_SECTORS || to >= NUM_SECTORS {
                (t, Outcome::Refused(Refusal::UnknownSector))
            } else if by != t.controller {
                (t, Outcome::Refused(Refusal::NotController))
            } else if to == by {
                (t, Outcome::Refused(Refusal::OfferToSelf))
            } else {
                match t.phase {
                    Phase::Offered { .. } => (t, Outcome::Refused(Refusal::OfferAlreadyOpen)),
                    Phase::Steady => (
                        Handover {
                            controller: t.controller,
                            phase: Phase::Offered { to, at: now },
                            clock: now,
                        },
                        Outcome::Offered,
                    ),
                }
            }
        },
        Event::Accept { by } => {
            if by >= NUM_SECTORS {
                (t, Outcome::Refused(Refusal::UnknownSector))
            } else {
                match t.phase {
                    Phase::Steady => (t, Outcome::Refused(no_offer)),
                    Phase::Offered { to, .. } => {
                        if to != by {
                            (t, Outcome::Refused(Refusal::NotOfferedSector))
                        } else {
                            (
                                Handover { controller: by, phase: Phase::Steady, clock: now },
                                Outcome::Transferred,
                            )
                        }
                    },
                }
            }
        },
        Event::Reject { by } => {
            if by >= NUM_SECTORS {
                (t, Outcome::Refused(Refusal::UnknownSector))
            } else {
                match t.phase {
                    Phase::Steady => (t, Outcome::Refused(no_offer)),
                    Phase::Offered { to, .. } => {
                        if to != by {
                            (t, Outcome::Refused(Refusal::NotOfferedSector))
                        } else {
                            (
                                Handover {
                                    controller: t.controller,
                                    phase: Phase::Steady,
                                    clock: now,
                                },
                                Outcome::Rejected,
                            )
                        }
                    },
                }
            }
        },
        Event::Cancel { by } => {
            if by >= NUM_SECTORS {
                (t, Outcome::Refused(Refusal::UnknownSector))
            } else if by != t.controller {
                (t, Outcome::Refused(Refusal::NotController))
            } else {
                match t.phase {
                    Phase::Steady => (t, Outcome::Refused(no_offer)),
                    Phase::Offered { .. } => (
                        Handover { controller: t.controller, phase: Phase::Steady, clock: now },
                        Outcome::Cancelled,
                    ),
                }
            }
        },
    }
}

/// Start tracking a flight under sector `controller` at time `now`.
pub fn new_handover(controller: u8, now: u64) -> (r: Option<Handover>)
    ensures
        new_handover_post(controller, now, r),
{
    if controller < NUM_SECTORS {
        Some(Handover { controller, phase: Phase::Steady, clock: now })
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Whole histories (HO-08)
// ---------------------------------------------------------------------------

/// [HO-08] Apply a history of events to one flight, in order.
pub fn run_events(h: Handover, events: &[(Event, u64)]) -> (r: Handover)
    ensures
        run_events_post(h, events@, r),
{
    let mut cur = h;
    let mut i: usize = 0;
    while i < events.len()
        invariant
            0 <= i <= events@.len(),
            cur == run(h, events@.take(i as int)),
        decreases events@.len() - i,
    {
        let (e, t) = events[i];
        proof {
            assert(events@.take(i as int + 1).drop_last() =~= events@.take(i as int));
            assert(events@.take(i as int + 1).last() == events@[i as int]);
        }
        let (next, _) = step(cur, e, t);
        cur = next;
        i += 1;
    }
    proof {
        assert(events@.take(i as int) =~= events@);
    }
    cur
}

// ---------------------------------------------------------------------------
// Flight table (HO-09): many flights, one state machine each
// ---------------------------------------------------------------------------

impl FlightTable {
    /// An empty table.
    pub fn new() -> (r: Self)
        ensures
            new_table_post(r.view_flights()),
    {
        FlightTable { flights: Vec::new() }
    }

    /// Number of flights in the table.
    pub fn len(&self) -> (r: usize)
        ensures
            table_len_post(self.view_flights(), r),
    {
        self.flights.len()
    }

    /// The handover state of flight `idx`, if there is one.
    pub fn flight(&self, idx: usize) -> (r: Option<Handover>)
        ensures
            flight_post(self.view_flights(), idx, r),
    {
        if idx < self.flights.len() {
            Some(self.flights[idx])
        } else {
            None
        }
    }

    /// Start tracking a new flight under sector `controller` at time `now`.
    /// Returns its flight number.
    pub fn add_flight(&mut self, controller: u8, now: u64) -> (r: Result<usize, Refusal>)
        ensures
            add_flight_post(old(self).view_flights(), final(self).view_flights(), controller, now, r),
    {
        if controller >= NUM_SECTORS {
            return Err(Refusal::UnknownSector);
        }
        if self.flights.len() >= MAX_FLIGHTS {
            return Err(Refusal::TableFull);
        }
        let idx = self.flights.len();
        self.flights.push(Handover { controller, phase: Phase::Steady, clock: now });
        Ok(idx)
    }

    /// Apply one event, stamped with time `now`, to flight `idx`.
    pub fn step_flight(&mut self, idx: usize, e: Event, now: u64) -> (r: Outcome)
        ensures
            step_flight_post(old(self).view_flights(), final(self).view_flights(), idx, e, now, r),
    {
        if idx >= self.flights.len() {
            return Outcome::Refused(Refusal::UnknownFlight);
        }
        let h = self.flights[idx];
        let (next, out) = step(h, e, now);
        proof {
            lemma_step_keeps_well_formed(h, e, now);
        }
        self.flights.set(idx, next);
        out
    }
}

} // verus!
