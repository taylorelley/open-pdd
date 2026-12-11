---
name: pdd-change-request
description: "open-pdd: raise a change request when a locked artefact (requirements, spec, trusted register) needs to change, or when a proof will not go through. Use this instead of editing a locked file or weakening a spec."
argument-hint: "<crate-dir> <what needs to change, or the clause that will not prove>"
model-invocable: true
---

# Change request

Arguments: `$ARGUMENTS`. The first word is the crate directory; the rest says what is wrong.

Use this whenever a locked file would have to change, a hook blocked an edit, or a proof will not go through. Changing an approved artefact is a controlled change: it goes back through the review that approved it, and every spec clause that traces to a changed requirement is re-approved at R2.

## Steps

1. Pick the next free number in `<crate>/change-requests/` (`CR-001.md`, `CR-002.md`, ...).
2. Write it following `{{WORKFLOW}}/templates/change-request.md`:
   - **What is affected:** file, requirement IDs, clause or `[[contract]]` entry, TCB entry.
   - **Why:** the evidence. For a clause you believe is false, give a concrete input and the result the spec demands versus the result that makes sense. For a proof that will not go through, show the Verus error as printed and what you tried.
   - **Proposed change:** the exact new wording or formal text, as a diff where possible.
   - **Impact:** which reviews must be repeated (R1 for `intent.md`, R2 for `spec.rs` and `open-pdd.toml` and every clause tracing to a changed requirement, R3 for `trusted.md`, then a new `open-pdd lock`), and which code, tests and mutants follow.
   - **Status:** `open`. Leave the decision fields empty.
3. Do not make the change. Do not edit any locked file, and do not start work that depends on the change being accepted.

## Finish

Tell the person in two or three sentences what you found and what you propose, and that a person decides. If accepted, a person edits the locked file, repeats the affected reviews (each `pdd_approve.py approve` records the new hashes), runs `open-pdd lock` again and sets the change request's status to accepted.

Where CI runs a change-control step for the crate (`spec-lock --baseline` against the base branch; in the open-pdd repository every example has one), it fails on any locked-file difference, so a change cannot merge by accident. Once the change is accepted and the reviews are repeated, a maintainer (someone with write access to the repository) adds the `pdd-change-approved` label to the pull request. The label counts only for the commit that was head when it was added: after any later push the maintainer reviews the new commit, then removes and re-adds the label. The step then reports the differences as a warning instead of failing. The rest of that job (the static gates, including `spec-lock` against the new `pdd.lock`, and the receipt check) still runs, and so do the jobs that depend on it and run the crate's prover, tests and mutants (in the open-pdd repository: the `verify` job for the Verus examples, and the `kani` and `c-gates` jobs). That job calls the CLI directly, which has no approvals gate, so passing CI there does not check the R1, R2 and R3 records: the person who approves the change must run `pdd_approve.py verify` themselves. Agents must never add that label or change the workflow to get a change through. For a crate without that step, the approvals and `spec-lock` gates still check the new hashes, but nothing in CI flags that a change happened, so the pull request description must say so.
