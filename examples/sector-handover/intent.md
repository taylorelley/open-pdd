# Intent: sector handover state machine (example)

Status: example for open-pdd. **ILLUSTRATIVE ONLY.** The handover protocol, sector numbers, timeout, message format and limits here are **invented** for this example. They are not based on any real air traffic procedure, system, unit or operator, and must not be used as one. No operational data of any kind is used.

Assurance level (illustrative): AL3. This is an example only; no safety assessment has been done.

## 1. What the user asked for (in their words)

> "Model handing a flight from one sector to the next. Only the sector with the flight can offer it, and only to one sector at a time. Control must never be split or lost: a flight is controlled by exactly one sector at a time. Nothing transfers until the receiving sector accepts. If the receiving sector doesn't answer in time, the offer lapses and the flight stays where it was. Messages arrive as text."

## 2. Requirements

Each requirement has an ID and an evidence label (`proved`, `tested` or `assumed`), which is part of the reviewed intent. The spec clauses in `src/spec.rs`, the verified code in `src/spec/verified.rs`, the tests and the generated `receipt.md` cite these IDs, and the `trace` gate of `open-pdd check` checks the links.

### HO-01
Single control. Every tracked flight is controlled by exactly one sector at all times, and that sector is one of the known sectors (synthetic: 0 to 7). A flight can only start being tracked under a known sector, and an invalid state handed in from outside the verified code is refused and left unchanged.

Evidence: proved

### HO-02
Offer rules. Only the controlling sector may offer a flight, only to a different known sector, and only when no offer for that flight is open. Making an offer does not change control, and while an offer is open the receiving sector does not have control.

Evidence: proved

### HO-03
No transfer without acceptance. Control of a flight changes only when the sector named in an open offer accepts it before the offer lapses. Control then passes to exactly that sector and the offer closes. No other event, from any sector, changes control.

Evidence: proved

### HO-04
Timeout. An offer that has not been accepted within `OFFER_TIMEOUT` time units (synthetic: 120) lapses at the first event stamped at or after that time. Control stays with the offering sector, the offer closes, and a late acceptance is refused.

Evidence: proved

### HO-05
Reject and cancel. The sector named in an open offer may reject it, and the controlling sector may cancel it. Either closes the offer and leaves control where it was. No other sector may reject or cancel.

Evidence: proved

### HO-06
Derived requirement: a refused event never changes control and never opens or changes an offer. Apart from moving the flight's clock to the event's time stamp (HO-07), the only change it can cause is closing an offer that has lapsed by that time (HO-04). Not stated by the user; added when formalising so that a stream of bad messages cannot move a flight.

Evidence: proved

### HO-07
Derived requirement: an event stamped earlier than the latest event already processed for that flight is refused and changes nothing. Every other event, including a refused one, moves the flight's clock to its time stamp, so that offers lapse on time (HO-04). Not stated by the user; added because the timeout (HO-04) is only meaningful if time does not go backwards. Consequence for review: a refused message stamped far in the future moves the clock forward, which lapses open offers early and makes later correctly stamped messages refused as `ClockWentBack`. Time stamps are trusted (TCB-04). Derived requirements go back to the safety assessment for review (DO-278A expects this **[verify clause]**).

Evidence: proved

### HO-08
Whole histories. HO-01 to HO-07 hold over any sequence of events, not only one step at a time: from a valid start, every state reached is valid, and at the end either no transfer has happened and control never moved, or control is with the sector whose acceptance was the most recent transfer.

Evidence: proved

### HO-09
Many flights. The system tracks up to `MAX_FLIGHTS` flights (synthetic: 256). An event for one flight never changes any other flight. An event for a flight number that is not tracked is refused and changes nothing.

Evidence: proved

### HO-10
Robustness. For every possible input, the core never panics, never overflows, never indexes outside a vector and always terminates.

Evidence: proved

### HO-11
Text messages. Messages arrive as text in the form `OFFER <by> <to>`, `ACCEPT <by>`, `REJECT <by>`, `CANCEL <by>` or `TICK`, with decimal sector numbers. Extra whitespace and the case of the message type are forgiven; anything else that does not fit, including non-ASCII text, is rejected without reaching the core.

Evidence: tested

## 3. Spec landscape

| Requirement | Plan | Why |
|---|---|---|
| HO-01 to HO-10 | Prove with Verus | Pure state-machine logic over small integers and a vector; fits Verus. |
| HO-08 | Prove with Verus (induction) | Needs a hand-written inductive proof over sequences; a good test of how much help Verus needs. |
| HO-11 | Trusted shell + tests | Uses Rust string handling (`split_whitespace`, `parse`, Unicode) that Verus does not model. |
| Time source | Trusted (TCB-04) | The core checks time never goes back (HO-07) but cannot know the time is right. |

## 4. Open decisions

None for the example. In a real project the protocol itself, the timeout value and what happens on a lapse (for example whether a lapse should raise an alert) would be decision cards answered by the requirement owner before formalising.

## 5. Sign-off

| Item | Role | Name | Date |
|---|---|---|---|
| Intent and requirements | Requirement owner | _pending_ | |
| Spec review (clauses match intent) | Independent reviewer | _pending_ | |
| TCB register (`trusted.md`) | Independent reviewer | _pending_ | |
