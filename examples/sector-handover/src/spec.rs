//! Locked specification for the sector handover state machine.
//!
//! ILLUSTRATIVE ONLY. The protocol below is invented for this example and is
//! not based on any real air traffic procedure. Sectors are numbered 0 to 7,
//! time is an abstract counter, and the timeout is an arbitrary number.
//!
//! The protocol, per flight:
//!
//! ```text
//!            Offer (by controller, to another sector)
//!   Steady ─────────────────────────────────────────► Offered { to, at }
//!     ▲                                                 │
//!     │  Accept by `to` before the timeout: control     │
//!     │  passes to `to`.                                │
//!     │  Reject by `to`, Cancel by controller, or the   │
//!     └─ timeout: control stays where it was. ◄─────────┘
//! ```
//!
//! This file is the formal specification (low-level requirements). It is
//! approved at spec review (R2) and locked: its SHA-256 is recorded in
//! `pdd.lock`, and `open-pdd check` fails if it changes without a new lock.
//! The coding agent may not edit it.
//!
//! It holds three things, each spec clause with a plain English comment and
//! the requirement ID from `intent.md` it formalises:
//!
//! 1. the protocol itself (`spec_step`);
//! 2. the safety properties, as lemmas proved for every state, event and time
//!    (and, for HO-08, every history). A reviewer reads these instead of
//!    re-deriving safety from `spec_step`; the `spec_mutants` in
//!    `mutants.json` show each lemma would reject a wrong protocol;
//! 3. the `*_post` predicates that each public function in `verified` (the
//!    file `spec/verified.rs`) states as its contract, exactly as bound in
//!    `open-pdd.toml`.
//!
//! The implementation lives in the child module `verified`, so that it can see
//! the private vector inside `FlightTable` while the trusted shell and every
//! other caller cannot.

use vstd::prelude::*;

pub mod verified;

verus! {

// ---------------------------------------------------------------------------
// Vocabulary
// ---------------------------------------------------------------------------

/// Number of sectors in the synthetic airspace. Sectors are numbered 0 to 7.
pub const NUM_SECTORS: u8 = 8;

/// Time units an offer stays open before it lapses (synthetic value).
pub const OFFER_TIMEOUT: u64 = 120;

/// Most flights the table will hold (synthetic limit).
pub const MAX_FLIGHTS: usize = 256;

/// [HO-01] A known sector: one of 0 to 7.
pub open spec fn is_sector(s: u8) -> bool {
    s < NUM_SECTORS
}

/// Where a flight is in the handover protocol.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Phase {
    /// No handover in progress.
    Steady,
    /// The controlling sector has offered the flight to sector `to` at time
    /// `at`. Control has NOT moved yet.
    Offered { to: u8, at: u64 },
}

/// The handover state of one flight.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub struct Handover {
    /// The one sector that has control of the flight.
    pub controller: u8,
    /// Whether a handover offer is open.
    pub phase: Phase,
    /// Time stamp of the latest event processed for this flight, whether
    /// it was carried out or refused (an event stamped in the past does not
    /// move it).
    pub clock: u64,
}

/// A message about one flight. `by` is the sector sending it.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Event {
    /// Offer the flight to sector `to`.
    Offer { by: u8, to: u8 },
    /// Accept an open offer.
    Accept { by: u8 },
    /// Decline an open offer.
    Reject { by: u8 },
    /// Withdraw an open offer.
    Cancel { by: u8 },
    /// Time has passed; nothing else happened.
    Tick,
}

/// Why an event was refused.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Refusal {
    InvalidState,
    ClockWentBack,
    UnknownSector,
    UnknownFlight,
    TableFull,
    NotController,
    OfferToSelf,
    OfferAlreadyOpen,
    NoOpenOffer,
    OfferLapsed,
    NotOfferedSector,
}

/// What an event did.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Outcome {
    Offered,
    Transferred,
    Rejected,
    Cancelled,
    Lapsed,
    NoChange,
    Refused(Refusal),
}

// ---------------------------------------------------------------------------
// Specification: one step of the state machine
// ---------------------------------------------------------------------------

/// [HO-01] [HO-02] A well-formed state: the controlling sector is a known
/// sector, and an open offer names a different known sector and was made no
/// later than the last event.
pub open spec fn well_formed(h: Handover) -> bool {
    is_sector(h.controller) && match h.phase {
        Phase::Steady => true,
        Phase::Offered { to, at } => is_sector(to) && to != h.controller && at <= h.clock,
    }
}

/// [HO-04] An open offer has lapsed by time `now`: at least OFFER_TIMEOUT time
/// units have passed since it was made.
pub open spec fn offer_lapsed(h: Handover, now: u64) -> bool {
    match h.phase {
        Phase::Steady => false,
        Phase::Offered { at, .. } => now - at >= OFFER_TIMEOUT,
    }
}

/// [HO-04] Move the clock to `now`, closing an offer that has lapsed.
/// Control does not change.
pub open spec fn advance(h: Handover, now: u64) -> Handover {
    Handover {
        controller: h.controller,
        phase: if offer_lapsed(h, now) {
            Phase::Steady
        } else {
            h.phase
        },
        clock: now,
    }
}

/// [HO-05] [HO-06] The refusal given when an event needs an open offer and
/// there is none: say so more precisely if the offer has just lapsed.
pub open spec fn no_offer_refusal(h: Handover, now: u64) -> Refusal {
    if offer_lapsed(h, now) {
        Refusal::OfferLapsed
    } else {
        Refusal::NoOpenOffer
    }
}

/// What one event does to one flight: the new state and the outcome.
pub open spec fn spec_step(h: Handover, e: Event, now: u64) -> (Handover, Outcome) {
    if !well_formed(h) {
        // [HO-01] A state that is not well formed (built outside the verified
        // constructors, since `Handover` has public fields) is refused and
        // left as it is, so no step ever starts from a bad state.
        (h, Outcome::Refused(Refusal::InvalidState))
    } else if now < h.clock {
        // [HO-07] An event stamped before the latest event already processed
        // is refused and changes nothing at all.
        (h, Outcome::Refused(Refusal::ClockWentBack))
    } else {
        // [HO-04] Time moves first, so an offer that has lapsed is closed
        // before the event is looked at.
        let t = advance(h, now);
        match e {
            Event::Tick => (
                t,
                if offer_lapsed(h, now) {
                    Outcome::Lapsed
                } else {
                    Outcome::NoChange
                },
            ),
            Event::Offer { by, to } => {
                // [HO-02] Only the controlling sector may offer, only to a
                // different known sector, and only if no offer is open.
                if !is_sector(by) || !is_sector(to) {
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
                // [HO-03] Only the sector named in the open offer may accept
                // it. Control then passes to that sector and the offer closes.
                if !is_sector(by) {
                    (t, Outcome::Refused(Refusal::UnknownSector))
                } else {
                    match t.phase {
                        Phase::Steady => (t, Outcome::Refused(no_offer_refusal(h, now))),
                        Phase::Offered { to, .. } => if to != by {
                            (t, Outcome::Refused(Refusal::NotOfferedSector))
                        } else {
                            (
                                Handover { controller: by, phase: Phase::Steady, clock: now },
                                Outcome::Transferred,
                            )
                        },
                    }
                }
            },
            Event::Reject { by } => {
                // [HO-05] Only the sector named in the open offer may reject
                // it. The offer closes and control stays where it was.
                if !is_sector(by) {
                    (t, Outcome::Refused(Refusal::UnknownSector))
                } else {
                    match t.phase {
                        Phase::Steady => (t, Outcome::Refused(no_offer_refusal(h, now))),
                        Phase::Offered { to, .. } => if to != by {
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
                        },
                    }
                }
            },
            Event::Cancel { by } => {
                // [HO-05] Only the controlling sector may cancel an open
                // offer. The offer closes and control stays where it was.
                if !is_sector(by) {
                    (t, Outcome::Refused(Refusal::UnknownSector))
                } else if by != t.controller {
                    (t, Outcome::Refused(Refusal::NotController))
                } else {
                    match t.phase {
                        Phase::Steady => (t, Outcome::Refused(no_offer_refusal(h, now))),
                        Phase::Offered { .. } => (
                            Handover { controller: t.controller, phase: Phase::Steady, clock: now },
                            Outcome::Cancelled,
                        ),
                    }
                }
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Safety properties of the specification, proved for every state and event
// ---------------------------------------------------------------------------

/// [HO-01] Sector `s` has control of the flight.
pub open spec fn controls(h: Handover, s: u8) -> bool {
    h.controller == s
}

/// [HO-03] The event is an acceptance sent by sector `s`.
pub open spec fn is_accept_by(e: Event, s: u8) -> bool {
    match e {
        Event::Accept { by } => by == s,
        _ => false,
    }
}

/// [HO-03] An offer to sector `s` is open.
pub open spec fn offered_to(h: Handover, s: u8) -> bool {
    match h.phase {
        Phase::Steady => false,
        Phase::Offered { to, .. } => to == s,
    }
}

/// [HO-06] The outcome is a refusal.
pub open spec fn is_refused(o: Outcome) -> bool {
    match o {
        Outcome::Refused(_) => true,
        _ => false,
    }
}

/// [HO-01] [HO-02] Every step keeps the state well formed, so by induction
/// every reachable state is well formed (see `lemma_history`).
pub proof fn lemma_step_keeps_well_formed(h: Handover, e: Event, now: u64)
    ensures
        well_formed(h) ==> well_formed(spec_step(h, e, now).0),
{
}

/// [HO-01] In a well-formed state exactly one sector has control, and it is a
/// known sector. [HO-02] While an offer is open, the receiving sector does
/// not have control: there is never a moment with two controlling sectors.
pub proof fn lemma_exactly_one_controller(h: Handover)
    requires
        well_formed(h),
    ensures
        exists|s: u8| is_sector(s) && #[trigger] controls(h, s),
        forall|s1: u8, s2: u8| #[trigger] controls(h, s1) && #[trigger] controls(h, s2) ==> s1 == s2,
        forall|s: u8| #[trigger] offered_to(h, s) ==> !controls(h, s),
{
    assert(controls(h, h.controller));
}

/// [HO-03] No transfer without acceptance.
pub proof fn lemma_no_transfer_without_acceptance(h: Handover, e: Event, now: u64)
    requires
        well_formed(h),
    ensures
        // [HO-03] Control changes if and only if the outcome is a transfer.
        (spec_step(h, e, now).0.controller != h.controller) <==> (spec_step(h, e, now).1
            == Outcome::Transferred),
        // [HO-03] A transfer happens only when the event is an acceptance by
        // the sector named in an open offer that has not lapsed. Control then
        // passes to exactly that sector, and the offer is closed.
        spec_step(h, e, now).1 == Outcome::Transferred ==> {
            let n = spec_step(h, e, now).0;
            &&& is_accept_by(e, n.controller)
            &&& offered_to(h, n.controller)
            &&& h.clock <= now
            &&& !offer_lapsed(h, now)
            &&& n.phase == Phase::Steady
        },
{
}

/// [HO-04] Timeouts revert safely.
pub proof fn lemma_timeout_reverts(h: Handover, e: Event, now: u64)
    requires
        well_formed(h),
        h.clock <= now,
        offer_lapsed(h, now),
    ensures
        // [HO-04] Whatever the event, control stays with the offering sector.
        spec_step(h, e, now).0.controller == h.controller,
        // [HO-04] The lapsed offer is closed. The only offer that can be open
        // afterwards is a new one made by this event, at this time.
        match spec_step(h, e, now).0.phase {
            Phase::Steady => true,
            Phase::Offered { at, .. } => at == now && spec_step(h, e, now).1 == Outcome::Offered,
        },
        // [HO-04] A late acceptance from a known sector is refused as lapsed.
        match e {
            Event::Accept { by } => is_sector(by) ==> spec_step(h, e, now).1 == Outcome::Refused(
                Refusal::OfferLapsed,
            ),
            _ => true,
        },
{
}

/// [HO-02] The event is an offer from sector `by` to sector `to`.
pub open spec fn is_offer(e: Event, by: u8, to: u8) -> bool {
    match e {
        Event::Offer { by: b, to: t } => b == by && t == to,
        _ => false,
    }
}

/// [HO-02] Offer rules, stated as properties of every step.
pub proof fn lemma_offer_rules(h: Handover, e: Event, now: u64)
    requires
        well_formed(h),
    ensures
        // [HO-02] An offer is opened only by the controlling sector, to a
        // different sector, when no live offer was open. Control does not move.
        spec_step(h, e, now).1 == Outcome::Offered ==> {
            let n = spec_step(h, e, now).0;
            &&& h.clock <= now
            &&& (h.phase == Phase::Steady || offer_lapsed(h, now))
            &&& n.controller == h.controller
            &&& match n.phase {
                Phase::Steady => false,
                Phase::Offered { to, at } => at == now && to != h.controller && is_offer(
                    e,
                    h.controller,
                    to,
                ),
            }
        },
        // [HO-02] While a live offer is open, every new offer is refused.
        (h.clock <= now && h.phase != Phase::Steady && !offer_lapsed(h, now)) ==> match e {
            Event::Offer { .. } => is_refused(spec_step(h, e, now).1),
            _ => true,
        },
{
}

/// [HO-05] Reject and cancel rules, stated as properties of every step.
pub proof fn lemma_reject_cancel_rules(h: Handover, e: Event, now: u64)
    requires
        well_formed(h),
    ensures
        // [HO-05] A rejection comes from the sector named in a live offer. It
        // closes the offer and leaves control where it was.
        spec_step(h, e, now).1 == Outcome::Rejected ==> {
            let n = spec_step(h, e, now).0;
            &&& h.clock <= now && !offer_lapsed(h, now)
            &&& match e {
                Event::Reject { by } => offered_to(h, by),
                _ => false,
            }
            &&& n.controller == h.controller && n.phase == Phase::Steady
        },
        // [HO-05] A cancellation comes from the controlling sector while a
        // live offer is open. It closes the offer and leaves control alone.
        spec_step(h, e, now).1 == Outcome::Cancelled ==> {
            let n = spec_step(h, e, now).0;
            &&& h.clock <= now && !offer_lapsed(h, now) && h.phase != Phase::Steady
            &&& match e {
                Event::Cancel { by } => by == h.controller,
                _ => false,
            }
            &&& n.controller == h.controller && n.phase == Phase::Steady
        },
{
}

/// [HO-06] [HO-07] Refused events do no harm.
pub proof fn lemma_refused_changes_nothing(h: Handover, e: Event, now: u64)
    ensures
        // [HO-06] A refused event never changes control, and never opens or
        // changes an offer. The only changes it can cause are moving the clock
        // to the event's time stamp (HO-07) and closing an offer that has
        // lapsed by this time.
        is_refused(spec_step(h, e, now).1) ==> {
            let n = spec_step(h, e, now).0;
            &&& n.controller == h.controller
            &&& (n.phase == h.phase || (offer_lapsed(h, now) && n.phase == Phase::Steady))
            // [HO-07] The clock either stays where it was or moves to exactly
            // this event's time stamp, never anywhere else.
            &&& (n.clock == h.clock || n.clock == now)
        },
        // [HO-07] An event stamped before the latest event processed leaves the
        // state exactly as it was.
        well_formed(h) && now < h.clock ==> spec_step(h, e, now) == (h, Outcome::Refused(
            Refusal::ClockWentBack,
        )),
        // [HO-01] A state that is not well formed is refused and left as it is.
        !well_formed(h) ==> spec_step(h, e, now) == (h, Outcome::Refused(Refusal::InvalidState)),
{
}

/// [HO-02] [HO-03] [HO-04] The specification is not vacuous. A state machine
/// that refuses every event would satisfy the safety properties above, so
/// show, on synthetic values, that a handover can complete, and that an offer
/// lapses at exactly OFFER_TIMEOUT time units and not one unit earlier.
pub proof fn lemma_handover_can_happen()
    ensures
        ({
            let h0 = Handover { controller: 1, phase: Phase::Steady, clock: 0 };
            let h1 = spec_step(h0, Event::Offer { by: 1, to: 2 }, 10);
            let h2 = spec_step(h1.0, Event::Accept { by: 2 }, 20);
            &&& h1.1 == Outcome::Offered
            &&& h1.0.controller == 1
            &&& h2.1 == Outcome::Transferred
            &&& h2.0.controller == 2
            &&& spec_step(h1.0, Event::Tick, 129).1 == Outcome::NoChange
            &&& spec_step(h1.0, Event::Tick, 130).1 == Outcome::Lapsed
            &&& spec_step(h1.0, Event::Accept { by: 2 }, 130).0.controller == 1
        }),
{
}

// ---------------------------------------------------------------------------
// Whole histories (HO-08)
// ---------------------------------------------------------------------------

/// [HO-08] The state after a history of events, applied in order, starting
/// from `h`. Each event carries its time stamp.
pub open spec fn run(h: Handover, es: Seq<(Event, u64)>) -> Handover
    decreases es.len(),
{
    if es.len() == 0 {
        h
    } else {
        spec_step(run(h, es.drop_last()), es.last().0, es.last().1).0
    }
}

/// [HO-08] The outcome of event `i` of the history.
pub open spec fn outcome_at(h: Handover, es: Seq<(Event, u64)>, i: int) -> Outcome {
    spec_step(run(h, es.take(i)), es[i].0, es[i].1).1
}

/// [HO-08] Event `i` is the most recent transfer in the history, and it was
/// an acceptance by the sector that has control at the end.
pub open spec fn is_last_transfer(h: Handover, es: Seq<(Event, u64)>, i: int) -> bool {
    &&& 0 <= i < es.len()
    &&& outcome_at(h, es, i) == Outcome::Transferred
    &&& is_accept_by(es[i].0, run(h, es).controller)
    &&& forall|j: int| i < j < es.len() ==> #[trigger] outcome_at(h, es, j) != Outcome::Transferred
}

/// [HO-08] Over any history, from a well-formed start, the state stays well
/// formed (so HO-01 holds at every point), and the controlling sector at the
/// end is explained: either no transfer happened and control never moved, or
/// control is with the sector whose acceptance was the most recent transfer.
pub proof fn lemma_history(h: Handover, es: Seq<(Event, u64)>)
    requires
        well_formed(h),
    ensures
        well_formed(run(h, es)),
        (exists|i: int| is_last_transfer(h, es, i)) || (run(h, es).controller == h.controller
            && forall|j: int| 0 <= j < es.len() ==> #[trigger] outcome_at(h, es, j) != Outcome::Transferred),
    decreases es.len(),
{
    if es.len() > 0 {
        let prev = es.drop_last();
        let n = es.len() - 1;
        lemma_history(h, prev);
        let hp = run(h, prev);
        assert(es.take(n) =~= prev);
        assert(es.last() == es[n]);
        lemma_step_keeps_well_formed(hp, es[n].0, es[n].1);
        lemma_no_transfer_without_acceptance(hp, es[n].0, es[n].1);
        // Outcomes of the earlier events are the same in both histories.
        assert forall|j: int| 0 <= j < n implies #[trigger] outcome_at(h, es, j) == outcome_at(
            h,
            prev,
            j,
        ) by {
            assert(prev.take(j) =~= es.take(j));
            assert(prev[j] == es[j]);
        }
        if outcome_at(h, es, n) == Outcome::Transferred {
            assert(is_last_transfer(h, es, n));
        } else if exists|i: int| is_last_transfer(h, prev, i) {
            let i = choose|i: int| is_last_transfer(h, prev, i);
            assert(prev[i] == es[i]);
            assert(is_last_transfer(h, es, i));
        }
    }
}

// ---------------------------------------------------------------------------
// Flight table (HO-09): many flights, one state machine each
// ---------------------------------------------------------------------------

/// The handover state of every tracked flight, indexed by flight number.
/// The vector is private: only this module and the verified implementation
/// (its child module `verified`) can see it, so only the verified methods can
/// change it.
pub struct FlightTable {
    flights: Vec<Handover>,
}

impl FlightTable {
    /// [HO-09] The abstract contents of the table.
    pub closed spec fn view_flights(&self) -> Seq<Handover> {
        self.flights@
    }
}

/// [HO-01] [HO-09] Table invariant: no more than MAX_FLIGHTS flights, and
/// every flight is in a well-formed state.
pub open spec fn table_inv(t: Seq<Handover>) -> bool {
    &&& t.len() <= MAX_FLIGHTS
    &&& forall|i: int| 0 <= i < t.len() ==> well_formed(#[trigger] t[i])
}

// ---------------------------------------------------------------------------
// Contracts of the public functions in `verified` (bound in open-pdd.toml)
// ---------------------------------------------------------------------------

/// Contract of `step`.
pub open spec fn step_post(h: Handover, e: Event, now: u64, r: (Handover, Outcome)) -> bool {
    // [HO-02] [HO-03] [HO-04] [HO-05] [HO-06] [HO-07] The new state and
    // outcome are exactly what `spec_step` says, for every state, event and
    // time.
    r == spec_step(h, e, now)
}

/// Contract of `new_handover`.
pub open spec fn new_handover_post(controller: u8, now: u64, r: Option<Handover>) -> bool {
    // [HO-01] A flight starts under exactly one known sector, with no offer
    // open. An unknown sector is refused.
    &&& r == if is_sector(controller) {
        Some(Handover { controller, phase: Phase::Steady, clock: now })
    } else {
        None::<Handover>
    }
    &&& (r matches Some(h) ==> well_formed(h))
}

/// Contract of `run_events`.
pub open spec fn run_events_post(h: Handover, es: Seq<(Event, u64)>, r: Handover) -> bool {
    // [HO-08] The result is the specified state after the whole history.
    r == run(h, es)
}

/// Contract of `FlightTable::new`.
pub open spec fn table_new_post(t: Seq<Handover>) -> bool {
    // [HO-09] A new table is empty and meets the table invariant.
    t.len() == 0 && table_inv(t)
}

/// Contract of `FlightTable::len`.
pub open spec fn table_len_post(t: Seq<Handover>, r: usize) -> bool {
    // [HO-09] The number of tracked flights.
    r == t.len()
}

/// Contract of `FlightTable::flight`.
pub open spec fn table_flight_post(t: Seq<Handover>, idx: usize, r: Option<Handover>) -> bool {
    // [HO-09] The state of flight `idx`, or nothing if it is not tracked.
    r == if idx < t.len() {
        Some(t[idx as int])
    } else {
        None::<Handover>
    }
}

/// Contract of `FlightTable::add_flight`.
pub open spec fn add_flight_post(
    before: Seq<Handover>,
    after: Seq<Handover>,
    controller: u8,
    now: u64,
    r: Result<usize, Refusal>,
) -> bool {
    // [HO-09] A flight is added, under a known sector with no offer open,
    // exactly when the sector is known and the table has room. Nothing else
    // in the table changes. Otherwise nothing changes.
    &&& match r {
        Ok(idx) => {
            &&& is_sector(controller)
            &&& before.len() < MAX_FLIGHTS
            &&& idx == before.len()
            &&& after == before.push(Handover { controller, phase: Phase::Steady, clock: now })
        },
        Err(why) => {
            &&& after == before
            &&& why == if !is_sector(controller) {
                Refusal::UnknownSector
            } else {
                Refusal::TableFull
            }
            &&& (!is_sector(controller) || before.len() >= MAX_FLIGHTS)
        },
    }
    // [HO-01] [HO-09] The table invariant is kept.
    &&& (table_inv(before) ==> table_inv(after))
}

/// Contract of `FlightTable::step_flight`.
pub open spec fn step_flight_post(
    before: Seq<Handover>,
    after: Seq<Handover>,
    idx: usize,
    e: Event,
    now: u64,
    r: Outcome,
) -> bool {
    // [HO-09] The named flight moves exactly as `spec_step` says, and the
    // outcome is the one `spec_step` gives.
    &&& (idx < before.len() ==> {
        &&& after == before.update(idx as int, spec_step(before[idx as int], e, now).0)
        &&& r == spec_step(before[idx as int], e, now).1
    })
    // [HO-09] An unknown flight number is refused and nothing changes.
    &&& (idx >= before.len() ==> r == Outcome::Refused(Refusal::UnknownFlight) && after == before)
    // [HO-09] An event for one flight never changes any other flight.
    &&& after.len() == before.len()
    &&& forall|j: int| 0 <= j < before.len() && j != idx ==> #[trigger] after[j] == before[j]
    // [HO-01] [HO-09] The table invariant is kept.
    &&& (table_inv(before) ==> table_inv(after))
}

} // verus!
