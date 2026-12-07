# Spec review pack (R2): <crate>

Prepared by an agent for review R2. Advisory: nothing here is a review. The reviewer approves each **formal clause** against its requirement; the English is an aid.

Spec file: `src/spec.rs`, SHA-256 `<from pdd_approve.py status>`.

## 1. Mechanical checks

<Output of `pdd_spec.py check`, as printed.>

## 2. Verus on the spec alone

<Output of the verify gate, as printed: examples, satisfiability and spec lemmas. Or "not run here" and why, with the CI run that covers it.>

## 3. Clause table

<Output of `pdd_spec.py table`: requirement, spec item, formal text, author's English.>

## 4. Back-translation compared

Back-translation by a separate agent that saw only the formal text (comments removed).

| Requirement | Requirement text (summary) | Author's English | Back-translation | Agree? |
|---|---|---|---|---|
| XXX-01 | | | | yes / **differs: <how>** |

## 5. Coverage

| Requirement | Spec items | Contracts | Examples | Gaps |
|---|---|---|---|---|

## 6. Flags for the reviewer

1. <Every difference in meaning, unformalised requirement, unexplained clause, missing abnormal case or example.>

## 7. Questions the reviewer should answer

- Does each formal clause say what its requirement says, no more and no less?
- Is every precondition itself justified by a requirement, and is the caller's behaviour when it fails specified?
- Are the derived requirements visible and acceptable?
- Do the examples cover the boundaries and abnormal cases?
