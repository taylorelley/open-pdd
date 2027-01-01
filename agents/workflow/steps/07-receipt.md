---
name: pdd-receipt
description: "open-pdd stage 8: run every gate and generate receipt.md with the open-pdd CLI, the page a reviewer reads instead of the code: each requirement with its evidence label, the trusted items, the gate results, and the targeted reviews still owed."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 8: receipt for reviewers

Arguments: `$ARGUMENTS` (the crate directory).

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

**Prover.** This step is written for Verus. If `[backend] prover` in `open-pdd.toml` is another (`kani`, `frama-c`, `cbmc`), also follow `{{WORKFLOW}}/provers.md`.

## Steps

1. Run `python3 {{TOOLS}}/pdd_gates.py <crate> --all` and keep its output.
2. Generate the receipt with the open-pdd CLI: `open-pdd --config <crate> receipt` (docs/cli.md). Do not write or edit `receipt.md` by hand: it is generated from the intent, the register, the contract bindings and the code, and CI fails (`receipt --check`) if it is stale or edited.
3. Check every label against the gate output. A requirement is only **proved** if Verus verified the contract that cites it with `0 errors` in a run you can point to, and the mutation gate caught every mutant for it. If either did not run here, say so. A CI run is the record only if, in one workflow run, CI runs `receipt --check` for this crate and keeps a `receipt --with-results` artefact for it (one job may do both, or two jobs of the same run may, as the `gates` and `verify` jobs of the example workflow do), every one of those jobs passed, **and** that run is for the very commit being reviewed (matching hashes are not enough: unlocked inputs such as `mutants.json`, `src/lib.rs` or the tests may differ). Name the run and its commit. If there is no such run, say the evidence is pending and what is missing: if CI has no job for the crate, or no job of the run has the `receipt --check` step or the `receipt --with-results` artefact, a person must add or extend it (workflow files are protected by the default guard configuration, and CI coverage is a decision for a person either way); if a complete job exists, it just needs to run on the commit being reviewed (push the commit, or ask a person to re-run it).
4. Show the review records: `python3 {{TOOLS}}/pdd_approve.py status <crate>`. Say plainly if any are SIMULATED.
5. **Ask for the code review (R7).** The receipt replaces line-by-line review of proved code only. `pdd_approve.py status <crate>` lists the files R7 covers, and whether a review is recorded for them as they are now. If not, a person reads those files and records it with `/pdd-approve <crate> R7 author="<Name> <email>"`. It locks nothing; if one of the files changes, the review is out of date and the receipt says so. Generate the receipt again after it. To help them, list, with file and line counts: the trusted shell, every registered escape hatch, all code labelled *tested* or *assumed*, mutation survivors, mutants caught only by a private check (`contract_failure: false`), warnings from the gates, and anything a gate could not run.

## Finish

Give the person a short summary: how many requirements are proved, tested and assumed; how many trusted items there are; which gates ran and passed; what review R7 must cover; and which sign-offs are still pending. Do not call the crate approved, certified or verified as a whole: those are decisions for people under the applicant's processes.
