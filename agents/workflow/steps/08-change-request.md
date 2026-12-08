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

Tell the person in two or three sentences what you found and what you propose, and that a person decides.

If it is accepted, the path is, all by people: edit the locked file; repeat each affected review and record it with `pdd_approve.py approve` (which records the new hashes, so the `approvals` gate passes again); run `open-pdd lock` so `pdd.lock` matches; set the change request's status and decision. In CI, a `spec-lock --baseline` check against the base branch fails on that pull request by design: it is how the change to approved files is made visible. The code owner who approved the change accepts that failure when merging, under the project's branch protection. Once merged, the baseline moves and the check passes again.
