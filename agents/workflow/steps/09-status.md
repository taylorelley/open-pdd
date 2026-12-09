---
name: pdd-status
description: "open-pdd: show where a crate is in the proof-driven workflow (which reviews are approved, what is locked, which gates pass) and what the next step is."
argument-hint: "<crate-dir>"
model-invocable: true
---

# Workflow status

Arguments: `$ARGUMENTS` (the crate directory; if empty, list crates that have an `intent.md`).

## Steps

1. Run `python3 {{TOOLS}}/pdd_approve.py status <crate>` and `python3 {{TOOLS}}/pdd_gates.py <crate>`.
2. Work out the stage from what exists and what is approved:

| Situation | Stage | Next |
|---|---|---|
| no `intent.md` | 1 | `/pdd-intent` |
| `intent.md` has open questions | 1 | answer them, then `/pdd-intent` again |
| `intent.md` drafted, R1 not approved | waiting on R1 | a person reviews and approves |
| R1 approved, no `src/spec.rs` | 2 | `/pdd-spec` |
| spec drafted, no `spec-review.md` or the spec changed since | 2a | `/pdd-spec-check` |
| pack ready, R2 not approved | waiting on R2 | a person reviews and approves |
| R2 approved, `trusted.md` missing or R3 not approved | 3 | `/pdd-boundary`, then a person approves R3 |
| R3 approved, no `pdd.lock` | waiting on lock | the approver runs `open-pdd --config <crate> lock` |
| R3 approved and `pdd.lock` present, code missing or `verify`, `contract` or `escape-hatch` failing | 4 and 5 | `/pdd-prove` |
| `trace` failing because a *proved* requirement has no citation in `src/verified.rs` or no bound contract | 4 and 5 | `/pdd-prove` |
| code proved, `trace` failing only because a *tested* requirement has no test citing it | 6 | `/pdd-tests` |
| gates pass, no `mutants.json` or tests missing | 6 | `/pdd-tests` |
| all of the above, receipt missing or stale | 8 | `/pdd-receipt` |
| any approved file changed since approval | blocked | change request, re-review |
| open change requests | blocked on decision | a person decides |

3. Report the stage, the next step, any open change requests, and any approved file that has changed since approval. Keep it short.
