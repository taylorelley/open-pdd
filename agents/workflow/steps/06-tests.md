---
name: pdd-tests
description: "open-pdd stage 6: draft the tests that remain after proof (tested requirements, trusted-boundary contracts, compiled-code checks of proved requirements) and the mutation list that shows the spec catches planted bugs."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 6: tests and mutants

Arguments: `$ARGUMENTS` (the crate directory).

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

**Prover.** This step is written for Verus. If `[backend] prover` in `open-pdd.toml` is another (`kani`, `frama-c`, `cbmc`), also follow `{{WORKFLOW}}/provers.md`.

Formal proof does not remove testing. Write tests **from the requirements in `intent.md`**, not from the code: a test copied from the implementation only checks that the code does what it does.

## Tests

Name every test after the requirement it covers (`tlc03_rejects_qnh_below_range`) and cite the ID in a comment.

1. **Tested requirements** (evidence label *tested*): normal-range and robustness tests for every requirement served by the trusted shell, in `tests/shell.rs`. Include the abnormal cases the requirement lists, boundaries, empty input and look-alike characters where text is involved.
2. **Boundary tests** for each TCB entry: exercise the assumed contract against the real component, including any precondition the core relies on.
3. **Compiled-code tests of proved requirements** in `tests/compiled.rs`: a small set of requirement-based cases on the erased code built with standard rustc. Proofs are about source; these give evidence the property survives erasure and compilation (DO-333 property preservation **[verify]**). Where the input space is small, test all of it.
4. **Replay of the design**, if `open-pdd.toml` has `[design.traces]`: `tests/replay.rs` reads each trace in that directory and takes the same steps on the real code, the shell and message bytes included, one instance per component. After each step compare every component's state with the trace's. Also check that what the design would refuse at that point, the code refuses. This narrows the step from design to code; it does not prove it.
5. Run `cargo test -p <package>` and report the result as printed.

## Mutants

Write `<crate>/mutants.json` following `{{WORKFLOW}}/templates/mutants.json`: at least one planted bug per `ensures` clause of every public function, each a single textual change to `src/verified.rs` only. Good mutants are the bugs a person would plausibly write: off-by-one at each limit, wrong comparison, swapped branch, dropped case, wrong constant, wrong rounding direction. Each `from` string must occur exactly once in the file.

The template `open-pdd.toml` already names `mutants.json` under `[mutate]`. Mutants are reviewed with the receipt. Locking them changes `open-pdd.toml`, which was approved at R2, so it is a controlled change: raise a change request (`/pdd-change-request`) proposing `mutants.json` be added to `[lock] files`. Stage the edit with the change request (`pdd_change.py propose`), so that accepting it with `/pdd-approve <crate> CR-nnn accept` applies it, re-approves `open-pdd.toml` alone at R2 and re-locks in one step.

Run the mutation gate if Verus is available (`python3 {{TOOLS}}/pdd_gates.py <crate> mutate`). Every mutant must be rejected by Verus. A surviving mutant means the spec is too weak to notice that bug: **do not delete the mutant**. Raise a change request against the clause.

A rejection only shows the specification notices the bug when Verus reports the public contract failing: `postcondition not satisfied` inside the function the `[[contract]]` binds. A mutant rejected only by a private loop invariant, assertion or helper `ensures` may still return a result the public postcondition accepts. The gate still counts it as caught but prints a warning naming the errors, records `contract_failure: false` in `pdd/results/mutate-mutants.json` and keeps the Verus output in `pdd/results/mutate-<id>-output.txt`. Report each such mutant as **not shown to be caught by the spec**, quote where it failed, and list it for the person to review with the receipt. Do not count it as evidence that the spec notices the bug. Where you can, move or add a mutant so the bug reaches the public result, or raise a change request if the public clause cannot notice it.

## Finish

Report test and mutant results as printed, and suggest `/pdd-receipt <crate>`.
