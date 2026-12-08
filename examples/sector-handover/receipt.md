# Receipt: sector handover state machine

ILLUSTRATIVE ONLY: a synthetic protocol, not based on any real procedure.

The reviewer reads this instead of the code. Each requirement is either **proved** (Verus checked the spec clause for every input) or **tested** (covered by tests, with the trusted code listed in `trusted.md`).

| Requirement | Summary | Evidence | Where |
|---|---|---|---|
| HO-01 | Exactly one known sector controls each flight | proved | `lemma_exactly_one_controller`, `lemma_step_keeps_well_formed`, `new_handover`, `FlightTable` invariant |
| HO-02 | Only the controller offers, to one other known sector, one offer at a time; no early control | proved | `lemma_offer_rules`; `lemma_exactly_one_controller`; `step` ensures (`spec_step`) |
| HO-03 | No transfer without acceptance by the offered sector | proved | `lemma_no_transfer_without_acceptance` |
| HO-04 | Unanswered offers lapse at the timeout; control stays; late accept refused | proved | `lemma_timeout_reverts`; `lemma_handover_can_happen` (boundary) |
| HO-05 | Reject by receiver, cancel by controller; control unchanged | proved | `lemma_reject_cancel_rules`; `lemma_no_transfer_without_acceptance` |
| HO-06 | Refused events never change control or open an offer; the clock may advance (derived) | proved | `lemma_refused_changes_nothing` |
| HO-07 | Time going backwards is refused and changes nothing (derived) | proved | `lemma_refused_changes_nothing` |
| HO-08 | Properties hold over any history of events | proved | `lemma_history` (induction), `run_events` ensures |
| HO-09 | Many flights; one flight's events never touch another | proved | `FlightTable::step_flight` and `add_flight` ensures |
| HO-10 | No panic, overflow, out-of-bounds or non-termination | proved | Verus default checks on all of `src/verified.rs` |
| HO-11 | Text messages read correctly; malformed and non-ASCII rejected | tested | `tests/shell.rs`; trusted code TCB-01 |

## Trusted items

| TCB | What | Covering evidence | Sign-off |
|---|---|---|---|
| TCB-01 | `src/shell.rs` (text messages) | `tests/shell.rs` | _pending_ |
| TCB-02 | Verus + Z3 (pinned) | mutation check, compiled tests | _pending_ |
| TCB-03 | Ghost erasure and rustc | `tests/compiled.rs` (incl. 200,000 random events) | _pending_ |
| TCB-04 | Time stamps from the caller's clock | none in example | _pending_ |
| TCB-05 | Sender field `by` (message authentication) | none in example | _pending_ |

## Verification run

From the `verify` workflow (8 December 2026 NZDT). The Verus output for each run is kept as the `verification-record` CI artefact.

| Check | Result |
|---|---|
| Verus | `0.2026.11.02.8bf68ee`, Rust `1.99.1`, release checksum verified |
| `cargo verus verify -p sector-handover` | `29 verified, 0 errors` (about 2 s) |
| Evidence check | 11 requirements, 5 TCB entries, all traced |
| Tests (erased code, stable rustc) | 18 passed (6 shell, 12 compiled-core, including 200,000 random events) |
| Mutation check, code | 13 of 13 planted bugs in the implementation rejected |
| Mutation check, protocol | 7 of 7 planted errors in the specification rejected, each by the named safety lemma |

A future `pdd receipt` command should generate this section from CI.
