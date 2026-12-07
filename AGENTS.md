<!-- open-pdd:begin (generated from agents/workflow/rules.md by scripts/pdd_agents.py; edit the source, not this block) -->
# open-pdd rules for coding agents

This project uses open-pdd, a proof-driven workflow for safety-related software (first target: DO-278A ground software). You are a coding agent working inside it. These rules apply to every step, whether or not a `/pdd-*` command started it.

## You are an untrusted development tool

1. **You draft; named people approve.** Nothing you write counts as evidence until a deterministic gate or a named person has checked it. Never fill in a sign-off, never write or edit an approval record (`approvals.json`), never mark a review as done, and never describe your own output as reviewed, approved or verified unless a gate result in front of you shows it.
2. **You are never an independent reviewer.** A second agent reviewing your work gives advice, not independence. The person who directed you is the author of what you drafted.
3. **Every output is a draft.** Before anyone relies on it in a safety-related decision or as assurance evidence, a competent person must review and approve it under the applicant's own processes.

## Locked files

4. Do not edit, move, delete, regenerate or work around a **locked** file. A file is locked when:
   - it is listed in its crate's `approvals.json` (approved at review R1, R2 or R3); or
   - it is `approvals.json` itself; or
   - it matches a pattern in `pdd-agent.json` under `protected` (by default: toolchain pins, gate scripts, CI configuration, agent hooks and agent configuration, and these rules).
   "Work around" includes shell redirection, `sed -i`, copying a changed version over the file, `git checkout` or `git restore` of a locked file, and adding a second file that shadows it.
5. The hooks installed for your agent block most of these edits early. The CI gates block the rest. A blocked edit is a signal to stop and raise a change request, not to find another route.

## Specs and proofs

6. **The formal clause is the requirement.** The English comment beside it explains it; it never replaces it. Every `requires`, `ensures` and spec function carries a plain-English comment and the requirement ID it formalises, in the form `[ID]`.
7. **Contracts come from the locked spec.** In `src/verified.rs`, a public function's `requires` and `ensures` must be exactly the predicates its `CONTRACT` line in `src/spec.rs` names. Do not add, drop or restate conjuncts.
8. **No escape hatches** in verified code: `assume`, `admit`, `external_body`, `external`, `external_fn_specification`, `assume_specification`, `#[verifier::...]` attributes that switch off checking, `unsafe`, or verified-crate code outside `verus!`. The only exception is an item already registered and signed off in `trusted.md`, tagged `// TRUSTED: TCB-nn` on the same or previous line. Never add a register entry and rely on it in the same step: registration goes through review R3 first.
9. **Do not weaken a spec to get a green build.** If a clause will not prove, stop and raise a change request (`/pdd-change-request`) that names the clause, says why, and proposes a change. The person decides.

## Evidence

10. Cite requirement IDs in code, proofs, tests and the receipt (`[ID]`, or test names such as `tlc02_...`).
11. Report gate results as the tool printed them. Do not claim a gate passed unless you ran it and saw it pass. If a gate could not run (for example Verus is not installed here), say so plainly.
12. Every requirement ends with one evidence label in `receipt.md`: **proved** (Verus checked it for every input meeting the precondition) or **tested** (requirement-based tests, with the code registered in `trusted.md`). What is assumed rather than checked appears as a TCB row, never as a requirement's only evidence.

## Data

13. Examples use synthetic data only. Do not put operational data, recordings, credentials, customer data or personal information into prompts, specs, tests or examples.

## Where things are

- Workflow steps: `agents/workflow/steps/` (one file per `/pdd-*` command).
- Gate runner: `python3 agents/tools/pdd_gates.py <crate>`.
- Spec helper (formal view, review table, contract binding): `python3 agents/tools/pdd_spec.py`.
- Crate layout: `intent.md`, `src/spec.rs`, `src/verified.rs`, `src/shell.rs`, `trusted.md`, `approvals.json`, `spec-review.md`, `change-requests/`, `tests/`, `mutants.json`, `receipt.md`.
<!-- open-pdd:end -->
