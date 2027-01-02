---
name: pdd-spec-check
description: "open-pdd stage 2a: validate the draft spec before any code exists (independent back-translation, examples, satisfiability, contract checks) and write spec-review.md, the pack a person uses for review R2."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 2a: validate the spec and prepare review R2

Arguments: `$ARGUMENTS` (the crate directory).

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

**Prover.** This step is written for Verus. If `[backend] prover` in `open-pdd.toml` is another (`kani`, `frama-c`, `cbmc`), also follow `{{WORKFLOW}}/provers.md`.

A proof only shows that code meets a spec. Nothing in the proof shows the spec is what the person meant. This step gathers the evidence a reviewer needs to decide that, and it is the review that replaces line-by-line review of proved code, so it carries the weight.

## Steps

1. **Mechanical checks.** Run `python3 {{TOOLS}}/pdd_spec.py check <crate>`. Every problem it reports must be fixed before going on, in the file that controls it: `src/spec.rs` for definitions, `src/spec_proofs.rs` for examples and lemmas, `open-pdd.toml` for a missing or wrong `[[contract]]` entry (both are still unlocked before R2).
2. **Verify the spec on its own.** Run `python3 {{TOOLS}}/pdd_gates.py <crate> verify`. Examples, satisfiability lemmas and spec lemmas must verify. If Verus is not available locally, say so. A CI run is the record only if CI actually verifies this crate (check that `.github/workflows/` has a job that runs the gates for `<crate>`; the open-pdd repository lists its crates explicitly) **and** the run is for the very commit this pack is built from (an earlier run may have verified a different spec, or the same spec file with a different module tree or toolchain, so matching file contents is not enough). Name that run and its commit in section 2 of `spec-review.md`. If there is no such run, record verification as **pending** in `spec-review.md` and tell the person what is needed: where a CI job for the crate already exists, it only has to run on this commit (push the commit or re-run the workflow for it); where there is no such job, one must be added (workflow files are protected by the default guard configuration, and CI coverage is a decision for a person either way). Either way, running Verus on a machine that has it also produces the record. Do not describe the spec as verified without a run you can point to.
3. **Independent back-translation (advisory).** Produce the formal view with comments removed:
   `python3 {{TOOLS}}/pdd_spec.py formal <crate>`
   Hand that output, unchanged and in full however long it is, and nothing else, to the `pdd-back-translator` subagent. Do not abridge, summarise or reorder it: the point is that the reader sees exactly what Verus sees. It must not see `intent.md`, the English comments or your summary. It returns, for each requirement ID and contract, a plain-English reading of what the formal text actually says.
4. **Compare.** For each clause, put three things side by side: the requirement text from `intent.md`, the author's English comment, and the back-translation. Flag every difference in meaning, however small (a boundary included or excluded, a unit, a missing abnormal case, a rounding direction). Do not resolve the differences yourself; list them for the reviewer.
   With a protocol design, also put each action of the design beside the contract taken from it, and flag every difference: this comparison is all that links the two, unless the link is proved.
5. **Coverage of the requirements.** For each requirement, list which spec functions and contracts formalise it and which examples exercise it. Flag requirements with no formal clause, clauses with no requirement, and abnormal cases in the requirements with no example.
6. **Write `<crate>/spec-review.md`.** Start it with `python3 {{TOOLS}}/pdd_spec.py pack <crate> {{WORKFLOW}}/templates/spec-review.md`, which fills the mechanical check and the decisions: one section per requirement, with its text, the definitions and contracts that formalise it, what its lemmas and examples state, and **one question to answer yes or no**. Proofs are left out, because Verus checks them. Re-run it after any spec change. Then fill in the other sections: the Verus result exactly as printed, the comparison, the coverage and the flags.

## Finish

Tell the person the pack is ready and list the flags. The next step is **review R2**, done by a person who did not direct the drafting where independence is required **[verify by assurance level]**. The reviewer answers one question per requirement: does the formal text (not the paraphrase) say what the requirement says? If changes are needed, they edit the spec or ask you to, then re-run this step. When satisfied they record it in the TUI by typing `/pdd-approve <crate> R2 author="<Name> <email>"` (it first shows what would be recorded and a confirmation code; typing it again with `code=<code>` records it), or from their own shell with `python3 {{TOOLS}}/pdd_approve.py approve <crate> --review R2 --approver "<Name> <email>" --author "<Name> <email>"`. That locks the spec files and `open-pdd.toml`. The next step is then `/pdd-boundary <crate>`.

You must not run the approve command or `/pdd-approve` yourself, or suggest the approver or author.
