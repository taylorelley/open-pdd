---
name: pdd-tests
description: "open-pdd stage 6: draft the tests that remain after proof (tested requirements, trusted-boundary contracts, compiled-code checks of proved requirements) and the mutation list that shows the spec catches planted bugs."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 6: tests and mutants

Arguments: `$ARGUMENTS` (the crate directory).

Formal proof does not remove testing. Write tests **from the requirements in `intent.md`**, not from the code: a test copied from the implementation only checks that the code does what it does.

## Tests

Name every test after the requirement it covers (`tlc03_rejects_qnh_below_range`) and cite the ID in a comment.

1. **Tested requirements** (evidence label *tested*): normal-range and robustness tests for every requirement served by the trusted shell, in `tests/shell.rs`. Include the abnormal cases the requirement lists, boundaries, empty input and look-alike characters where text is involved.
2. **Boundary tests** for each TCB entry: exercise the assumed contract against the real component, including any precondition the core relies on.
3. **Compiled-code tests of proved requirements** in `tests/compiled.rs`: a small set of requirement-based cases on the erased code built with standard rustc. Proofs are about source; these give evidence the property survives erasure and compilation (DO-333 property preservation **[verify]**). Where the input space is small, test all of it.
4. Run `cargo test -p <package>` and report the result as printed.

## Mutants

Write `<crate>/mutants.json` following `{{WORKFLOW}}/templates/mutants.json`: at least one planted bug per `ensures` clause of every public function, each a single textual change to `src/verified.rs` only. Good mutants are the bugs a person would plausibly write: off-by-one at each limit, wrong comparison, swapped branch, dropped case, wrong constant, wrong rounding direction. Each `from` string must occur exactly once in the file.

The template `open-pdd.toml` already names `mutants.json` under `[mutate]`. Mutants are reviewed with the receipt. Locking them means adding `mutants.json` to `[lock] files`, which changes `open-pdd.toml`; that file is locked at R2, so this is a controlled change like any other: raise a change request (`/pdd-change-request`), and once it is accepted the approver edits `open-pdd.toml`, records R2 again (`pdd_approve.py approve <crate> --review R2 ...`, which updates `approvals.json` with the new hash) and only then re-runs `open-pdd lock`. Re-locking alone leaves `approvals.json` holding the old hash, and the approvals gate fails.

Run the mutation gate if Verus is available (`python3 {{TOOLS}}/pdd_gates.py <crate> mutate`). Every mutant must be rejected by Verus. A surviving mutant means the spec is too weak to notice that bug: **do not delete the mutant**. Raise a change request against the clause.

## Finish

Report test and mutant results as printed, and suggest `/pdd-receipt <crate>`.
