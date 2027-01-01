---
name: pdd-change-request
description: "open-pdd: raise a change request when a locked artefact (requirements, spec, trusted register) needs to change, or when a proof will not go through. Use this instead of editing a locked file or weakening a spec."
argument-hint: "<crate-dir> <what needs to change, or the clause that will not prove>"
model-invocable: true
---

# Change request

Arguments: `$ARGUMENTS`. The first word is the crate directory; the rest says what is wrong.

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

Use this whenever a locked file would have to change, a hook blocked an edit, or a proof will not go through. Changing an approved artefact is a controlled change: it goes back through the review that approved it, and every spec clause that traces to a changed requirement is re-approved at R2.

## Steps

1. Pick the next free number in `<crate>/change-requests/` (`CR-001.md`, `CR-002.md`, ...).
2. Write it following `{{WORKFLOW}}/templates/change-request.md`:
   - **What is affected:** file, requirement IDs, clause or `[[contract]]` entry, TCB entry.
   - **Why:** the evidence. For a clause you believe is false, give a concrete input and the result the spec demands versus the result that makes sense. For a proof that will not go through, show the Verus error as printed and what you tried.
   - **Proposed change:** the exact new wording or formal text, as a diff where possible.
   - **Impact:** which reviews must be repeated (R1 for `intent.md`, R2 for `spec.rs` and `open-pdd.toml` and every clause tracing to a changed requirement, R3 for `trusted.md`, then a new `open-pdd lock`), and which code, tests and mutants follow.
   - **Status:** `open`. Leave the decision fields empty.
3. **Stage the change as a proposal**, so a person can apply it in one step. Ask the person who directed you for their name and email if you do not have them (never guess). Write the complete new content of each locked file into a draft file outside the crate's locked files (for example `pdd/drafts/<crate>/CR-nnn/spec.rs`, or a temporary directory), then run:
   `python3 {{TOOLS}}/pdd_change.py propose <crate> CR-nnn <file>=<draft> [<file>=<draft> ...] --author "<Name> <email>"`
   It writes `change-requests/CR-nnn.proposal.json` and `CR-nnn.diff`. It refuses a proposal that fills in or changes a sign-off (resetting one to `_pending_` is allowed, and expected when the entry it signs changes). A changed or new entry left at `_pending_` is signed off by the person as they accept, with `signoff=TCB-nn`; tell them so. If you revise the proposal before the decision, run `propose` again. If the change cannot be drafted yet (for example it depends on the person's answer), ask for what you need and propose it once you have it. Tell the person not to decide the change request before its proposal exists: accepting one without a proposal records the decision only and closes the request.
4. Do not make the change. Do not edit any locked file, and do not start work that depends on the change being accepted.

## Finish

Tell the person in two or three sentences what you found and what you propose, and that a person decides, by typing `/pdd-approve <crate> CR-nnn accept` or `reject` in the TUI (someone other than the author, under a standards profile or where `pdd-agent.json` sets `require_independent_approvals`). It shows the proposal's diff and a confirmation code; typed again with `code=<code>`, accepting applies the proposal, records the decision and a new approval for the review that owns each changed file, sets the status and re-locks. Nobody edits the locked file by hand. Reviews the change makes stale (for example R2 for clauses tracing to a changed requirement) are then repeated as usual. Never type or run that command yourself.

Where CI runs a change-control step for the crate (`spec-lock --baseline` against the base branch; in the open-pdd repository every example has one), it fails on any locked-file difference, so a change cannot merge by accident. Once the change is accepted and the reviews are repeated, a maintainer (someone with write access to the repository) adds the `pdd-change-approved` label to the pull request. The label counts only for the commit that was head when it was added: after any later push the maintainer reviews the new commit, then removes and re-adds the label. The step then reports the differences as a warning instead of failing. The rest of that job (the static gates, including `spec-lock` against the new `pdd.lock`, and the receipt check) still runs, and so do the jobs that depend on it and run the crate's prover, tests and mutants (in the open-pdd repository: the `verify` job for the Verus examples, and the `kani` and `c-gates` jobs). That job calls the CLI directly, which has no approvals gate, so passing CI there does not check the R1, R2 and R3 records: the person who approves the change must run `pdd_approve.py verify` themselves. Agents must never add that label or change the workflow to get a change through. For a crate without that step, the approvals and `spec-lock` gates still check the new hashes, but nothing in CI flags that a change happened, so the pull request description must say so.
