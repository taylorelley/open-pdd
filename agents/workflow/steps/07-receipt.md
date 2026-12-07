---
name: pdd-receipt
description: "open-pdd stage 8: run every gate and write receipt.md, the page a reviewer reads instead of the code: each requirement with its evidence label, the trusted items, the gate results, and the targeted reviews still owed."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 8: receipt for reviewers

Arguments: `$ARGUMENTS` (the crate directory).

## Steps

1. Run `python3 {{TOOLS}}/pdd_gates.py <crate> --all`. If an open-pdd `receipt` command is available (the gate runner says so), use its output as the receipt and stop at step 4.
2. Otherwise write `<crate>/receipt.md` following `{{WORKFLOW}}/templates/receipt.md`:
   - one row per requirement in `intent.md`, in order, with its evidence label (**proved** or **tested**) and where the evidence is (contract, lemma, test file, TCB entry);
   - a label is **proved** only if Verus verified the contract that cites it with `0 errors` in a run you can point to, and the mutation gate caught every mutant for it;
   - one row per TCB entry with its covering evidence and its sign-off copied as it stands (`_pending_` if pending);
   - the gate results table, copied from the gate output, with the tool versions, and where each gate did not run, say "not run here" and why;
   - the approvals, copied from `python3 {{TOOLS}}/pdd_approve.py status <crate>`.
3. Run the evidence gate again (`python3 {{TOOLS}}/pdd_gates.py <crate> evidence`) so the receipt and the code agree.
4. **List what a person still has to review (R7).** The receipt replaces line-by-line review of proved code only. List, with file and line counts: the trusted shell, every registered escape hatch, all code labelled *tested*, mutation survivors, unconstrained outputs and lint waivers, and anything a gate could not run.

## Finish

Give the person a short summary: how many requirements are proved and tested, and how many trusted items there are; which gates ran and passed; what review R7 must cover; and which sign-offs are still pending. Do not call the crate approved, certified or verified as a whole: those are decisions for people under the applicant's processes.
