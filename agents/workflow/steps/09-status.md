---
name: pdd-status
description: "open-pdd: show where a crate is in the proof-driven workflow (which reviews are approved, what is locked, which gates pass) and what the next step is."
argument-hint: "<crate-dir>"
model-invocable: true
---

# Workflow status

Arguments: `$ARGUMENTS` (the crate directory; if empty, list crates that have an `intent.md`).

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

## Steps

1. Run `python3 {{TOOLS}}/pdd_approve.py status <crate>` and `python3 {{TOOLS}}/pdd_gates.py <crate>`. Without `--all` the gate runner skips the slow `mutate` gate, so its output says nothing about mutants. If the crate has `mutants.json`, also run `python3 {{TOOLS}}/pdd_gates.py <crate> mutate` when the person agrees to the wait (it runs Verus once per mutant); otherwise report mutation as **not run (pending)** and give that command.
2. Work out the stage from what exists and what is approved:

| Situation | Stage | Next |
|---|---|---|
| no `intent.md` | 1 | `/pdd-intent` |
| `intent.md` has open questions | 1 | answer them, then `/pdd-intent` again |
| `intent.md` drafted, R1 not approved | waiting on R1 | a person reviews and approves |
| R1 approved, `intent.md` says `Protocol design: needed`, no `[design]` or the `design` gate failing | 1d | `/pdd-design` |
| R1 approved, design done or not needed, no `src/spec.rs` | 2 | `/pdd-spec` |
| spec drafted, no `spec-review.md` or the spec changed since | 2a | `/pdd-spec-check` |
| pack ready, R2 not approved | waiting on R2 | a person reviews and approves |
| R2 approved, `trusted.md` missing or R3 not approved | 3 | `/pdd-boundary`, then a person approves R3 |
| R3 approved, no `pdd.lock` | waiting on lock | the approver runs `open-pdd --config <crate> lock` |
| R3 approved and `pdd.lock` present, code missing or `verify`, `contract` or `escape-hatch` failing | 4 and 5 | `/pdd-prove` |
| `trace` failing because a *proved* requirement has no citation in `src/verified.rs` or no bound contract | 4 and 5 | `/pdd-prove` |
| code proved, `trace` failing only because a *tested* requirement has no test citing it | 6 | `/pdd-tests` |
| gates pass, no `mutants.json` or tests missing | 6 | `/pdd-tests` |
| `mutate` failing (a mutant survived, was invalid or was missed) | 6 | change request against the clause, or fix the mutant (`/pdd-tests`) |
| `mutate` not run, or a mutant caught only by a private check (`contract_failure: false`) | 6, mutation pending | run `pdd_gates.py <crate> mutate`; a person reviews the flagged mutants |
| all of the above, `mutate` passed, receipt missing or stale | 8 | `/pdd-receipt` |
| receipt current, R7 not recorded or out of date | waiting on R7 | a person reads the files `status` lists and records R7, then `/pdd-receipt` |
| any approved file changed since approval | blocked | change request, re-review |
| open change requests | blocked on decision | a person decides |

3. Report the stage, the next step, any open change requests, and any approved file that has changed since approval. Keep it short. `python3 {{TOOLS}}/pdd_panel.py status <crate>` prints a similar picture (the panels in the TUI use it), which you may use to check your reading of the table. It is not a replacement for the table: it does not notice a `spec-review.md` older than a changed `src/spec.rs` (stage 2a), and its gate results are those of the last run from a panel or of `open-pdd check`, left out once a file they depend on has changed. `open-pdd status` prints the same.
