---
name: pdd-prove
description: "open-pdd stage 4 and 5: write the implementation and its proof against the locked spec, and loop with Verus and the gates until every clause proves. Raises a change request instead of weakening anything."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 4 and 5: code and proof, checked by the gates

Arguments: `$ARGUMENTS` (the crate directory).

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

**Prover.** This step is written for Verus. If `[backend] prover` in `open-pdd.toml` is another (`kani`, `frama-c`, `cbmc`), also follow `{{WORKFLOW}}/provers.md`.

## Preconditions

`python3 {{TOOLS}}/pdd_approve.py status <crate>` shows `intent.md` (R1), `src/spec.rs` and `open-pdd.toml` (R2) and `trusted.md` (R3) approved and unchanged since approval, and `pdd.lock` exists. If any is missing or changed, stop and tell the person which.

An R3 approval locks `trusted.md` as it stands, even if some entries still say **Sign-off: _pending_**. So also read `trusted.md` and check the **Sign-off:** line of every entry: before you write code that relies on an entry (a shell file, an assumed contract, an escape hatch tagged `// TRUSTED: TCB-nn`), its sign-off must be filled in by a person. If an entry you need is still pending, stop and tell the person which entry and what relies on it. Do not rely on it in the meantime.

## Rules for this step

- You may write only `src/verified.rs`, `src/shell.rs` (as registered in `trusted.md`), `src/lib.rs` (module declarations and re-exports) and proof code. Everything else the step needs is locked.
- Each public function in `src/verified.rs` states exactly the clauses of its `[[contract]]` entry in `open-pdd.toml`, word for word (bring the spec fns into scope with `use crate::spec::*;`). Put the requirement ID comment above the function. The `contract` gate checks this.
- Private helpers may have their own `ensures`, and these are yours to choose, but they only help the proof; they are not requirements.
- No escape hatches (rules 9 and 10 in `AGENTS.md`).

## The loop

1. Write the implementation in plain, reviewable Rust inside `verus! { ... }`. Avoid cleverness the reviewer of the trusted shell would have to learn.
2. Run `python3 {{TOOLS}}/pdd_gates.py <crate>`. It runs every gate that can run here (approvals, spec-lock, trace, escape-hatch, contract, Verus, tests) and says which it skipped.
3. When Verus reports a failure it names the clause. Fix the **implementation or the proof** (loop invariants, `decreases`, `assert`, lemmas, `by (nonlinear_arith)`, `by (bit_vector)`). Re-run.
4. Stop and raise a change request with `/pdd-change-request <crate> <clause>` when:
   - you believe the clause is false for some input (give the input);
   - the proof needs an assumption the spec does not give you;
   - after a real effort (about five focused attempts on the same clause) the proof will not go through. Say what you tried.
   Never edit the spec, add a precondition, add `assume`, or narrow a type to make the proof pass.
5. If Verus is not installed here, say so, run the gates that can run (everything except `verify` and `mutate`), and tell the person that the Verus result must come from a CI run that covers this crate and this commit (check `.github/workflows/` has a job for the crate; if not, the result is pending until a person adds one or runs Verus on a machine that has it). Do not describe the code as proved until a Verus run says `0 errors`.

## Finish

Report the gate output as printed: Verus's `N verified, 0 errors` line and each gate's PASS or FAIL line. Then suggest `/pdd-tests <crate>`.
