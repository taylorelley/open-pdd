<!-- open-pdd:begin (generated from agents/workflow/rules.md by scripts/pdd_agents.py; edit the source, not this block) -->
# open-pdd rules for coding agents

This project uses open-pdd, a proof-driven workflow for safety-related software (first target: DO-278A ground software). You are a coding agent working inside it. These rules apply to every step, whether or not a `/pdd-*` command started it.

## Two modes

`pdd-agent.json` sets the mode, and only a person changes it. In **human** mode (the default) the rules below hold as written. In **autonomous** mode you run the whole workflow and make the review decisions yourself, recording them only with `pdd_auto.py`, which marks them as the agent's; where a rule below says a person decides, approves or signs off, follow `agents/workflow/modes.md` instead. Everything else holds in both modes: locked files change only through a change request, the gates are the same, you never act under a person's name, and you never describe the work as reviewed by a person. `python3 agents/tools/pdd_approve.py status <crate>` prints the mode.

## You are an untrusted development tool

1. **You draft; named people approve.** Nothing you write counts as evidence until a deterministic gate or a named person has checked it. Never fill in a sign-off, never write or edit an approval record (`approvals.json`) or the lock file (`pdd.lock`), never run `open-pdd lock`, never mark a review as done, and never describe your own output as reviewed, approved or verified unless a gate result in front of you shows it.
2. **You are never an independent reviewer.** A second agent reviewing your work gives advice, not independence. The person who directed you is the author of what you drafted. Never suggest or fill in approver or author names or emails; the person supplies them. Under a standards profile (do-278a, ed-109a, ed-153, do-178c), or where `pdd-agent.json` sets `require_independent_approvals`, the approver must be someone other than the author; under the generic profile a person may approve their own work, and the record is marked self-approved.
3. **Code no prover checks needs a person to read it (R7).** The record names each file's hash. Only a person records it (in autonomous mode, you do, with `pdd_auto.py`). If you change one of those files afterwards, say that R7 is out of date.
4. **Every output is a draft.** Before anyone relies on it in a safety-related decision or as assurance evidence, a competent person must review and approve it under the applicant's own processes.

## Locked files

5. Do not edit, move, delete, regenerate or work around a **locked** file. A file is locked when:
   - it is listed in its crate's `approvals.json` (approved at review R1, R2 or R3) or `pdd.lock`; or
   - it is `approvals.json` or `pdd.lock` itself; or
   - it matches a pattern in `pdd-agent.json` under `protected` (by default: toolchain pins, gate scripts, CI configuration, agent hooks and agent configuration, and these rules).
   "Work around" includes shell redirection, `sed -i`, copying a changed version over the file, `git checkout` or `git restore` of a locked file, and adding a second file that shadows it.
6. The hooks installed for your agent block most of these edits early, and CI's `spec-lock` gate fails when a locked file no longer matches `pdd.lock`. Neither is complete: a hook is a text check an agent can get around, and CI does not stop an edit to `approvals.json` itself (a changed file with a matching new approval record passes the approvals check). So approvers run `pdd_approve.py verify` themselves, and the repository protects `approvals.json` and `pdd.lock` with code owners and branch protection. A blocked edit is a signal to stop and raise a change request, not to find another route.

## Specs and proofs

7. **The formal clause is the requirement.** The English comment beside it explains it; it never replaces it. Every `requires`, `ensures` and spec function carries a plain-English comment and the requirement ID it formalises, in the form `[ID]`.
8. **Contracts come from the locked spec.** In `src/verified.rs`, a public function's `requires` and `ensures` must be exactly the clauses its `[[contract]]` entry in `open-pdd.toml` lists, each a call to a spec fn in `src/spec.rs`. Do not add, drop or restate clauses. The `contract` gate checks this.
9. **No escape hatches** in verified code: `assume`, `admit`, `external_body`, `external`, `external_fn_specification`, `assume_specification`, `#[verifier::...]` attributes that switch off checking, `unsafe`, or verified-crate code outside `verus!`. The only exception is an item already registered and signed off in `trusted.md`, tagged `// TRUSTED: TCB-nn` on the same or previous line. Never add a register entry and rely on it in the same step: registration goes through review R3 first.
10. **Do not weaken a spec to get a green build.** If a clause will not prove, stop and raise a change request (`/pdd-change-request`) that names the clause, says why, and proposes a change. The person decides. To change a locked file, stage the new content as a proposal (`pdd_change.py propose`); a person applies it by accepting the change request with `/pdd-approve`, which only people type. Never run or invoke `/pdd-approve` or `pdd_approve.py tui` yourself.

## Evidence

11. Cite requirement IDs in code, proofs, tests and the receipt (`[ID]`, or test names such as `tlc02_...`).
12. Report gate results as the tool printed them. Do not claim a gate passed unless you ran it and saw it pass. If a gate could not run (for example Verus is not installed here), say so plainly.
13. Every requirement carries one evidence label in `intent.md`, decided at review R1: **proved** (Verus checks it for every input meeting the precondition), **tested** (requirement-based tests, with the code registered in `trusted.md`) or **assumed** (covered by a trusted-register entry with its own check and sign-off). The `trace` gate checks the evidence exists: for *proved*, that a contract, a lemma or a definition a contract uses cites the requirement. A worked example or a comment elsewhere is not proof. Neither is a checked protocol design (`[design]`): it is about the design, not the code. The receipt is generated by `open-pdd receipt`, not written by hand.

## Data

14. Examples use synthetic data only. Do not put operational data, recordings, credentials, customer data or personal information into prompts, specs, tests or examples.

## Where things are

- What is missing on this machine or in a crate: `open-pdd --config <crate> doctor`.
- Provers other than Verus: `agents/workflow/provers.md`.
- Protocols between components (Quint, TLC, Veil), only where `intent.md` says one is needed: `agents/workflow/steps/01d-design.md`.
- Workflow steps: `agents/workflow/steps/` (one file per `/pdd-*` command).
- Gate runner: `python3 agents/tools/pdd_gates.py <crate>`. It runs the review checks below and the open-pdd CLI gates (`open-pdd check`, docs/cli.md).
- The open-pdd CLI: `open-pdd --config <crate> <command>`. If it is not on PATH, inside the open-pdd repository use `cargo run -q -p open-pdd -- --config <crate> <command>`.
- Spec helper for review R2 (checks, formal view, review table): `python3 agents/tools/pdd_spec.py`.
- Review records: `python3 agents/tools/pdd_approve.py status <crate>`.
- Crate layout: `open-pdd.toml`, `intent.md`, `src/spec.rs` (definitions), `src/spec_proofs.rs` (examples and lemmas), `src/verified.rs`, `src/shell.rs`, `trusted.md`, `approvals.json`, `pdd.lock`, `spec-review.md`, `change-requests/`, `design/` (only with a protocol design), `tests/`, `mutants.json`, `receipt.md`.
<!-- open-pdd:end -->
