# Spec review pack (R2): <crate>

Prepared by an agent for review R2. Advisory: nothing here is a review. The reviewer decides one thing per requirement: does the **formal text** say what the requirement says? The English is an aid. Section 3 is the part to read; the rest is support.

Spec files and their SHA-256: `<output of sha256sum for each file in [sources] spec; recompute after every spec change>`.

## 1. Mechanical checks

<!-- pdd:check -->
<!-- /pdd:check -->

## 2. Verus on the spec alone

<Output of the verify gate, as printed: examples, satisfiability and spec lemmas. Or "not run here" and why, with the CI run that covers it.>

## 3. Decisions, one per requirement

<!-- pdd:decisions -->
<!-- /pdd:decisions -->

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
