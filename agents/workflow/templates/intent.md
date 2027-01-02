# Intent: <short name>

Status: draft. <Say whether data, limits and formats are synthetic. Example crates must use synthetic data only.>

Standards profile: <as recorded in open-pdd.toml by `open-pdd init`, for example generic or do-278a>.

Assurance level: <from the applicant's safety assessment; open-pdd does not assign it. "Not assigned" under the generic profile if there is none>.

Protocol design: <needed or not needed>, because <the requirements about several components together, or that there are none>.

## 1. Intent items (the person's own words, verbatim)

**INT-01.** The request:
> "<the request exactly as given>"

<!-- Add INT-02 onwards for answers to clarifying questions, verbatim, each with the question that prompted it.
     Intent items are bold paragraphs, not headings: only requirements get `###` headings. -->

## 2. Requirements

Each requirement has an ID and one evidence label. Spec clauses, tests and the receipt cite these IDs, and the `trace` gate checks the links.

### XXX-01
<Structured English: input or trigger, condition, response, abnormal cases. Numbers with units.>
Traces to: INT-01.

Evidence: proved

### XXX-02
<...>
Derived: yes. <Why this was decided, since the person did not say it. Goes back to the safety assessment.>
Traces to: INT-01.

Evidence: tested

## 3. Spec landscape

| Requirement | Plan | Why |
|---|---|---|
| XXX-01 | Prove with Verus | <pure logic over integers> |
| XXX-02 | Trusted shell + tests | <text handling Verus does not model> |

Assumptions the core relies on (each becomes a TCB entry at stage 3): <none, or list>.

## 4. Open questions

None. <Or a numbered list, each with the recommended answer. Once answered, add `Answered:` and the answer to the item and fold it into the requirements. R1 cannot be recorded while an item has no `Answered:` line.>

## 5. Sign-off

Filled in by people only. Approval is recorded with `/pdd-approve <crate> R1` in the agent's TUI or `pdd_approve.py approve` from a shell, which locks this file.

| Item | Role | Name | Date |
|---|---|---|---|
| Intent and requirements (R1) | Requirement owner | _pending_ | |
| Spec review (R2) | Independent reviewer | _pending_ | |
| Trusted register (R3) | Independent reviewer | _pending_ | |
