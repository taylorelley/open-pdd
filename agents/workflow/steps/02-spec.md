---
name: pdd-spec
description: "open-pdd stage 2: formalise the approved requirements as a Verus spec (src/spec.rs) with plain-English comments, contracts, spec examples and satisfiability lemmas, before any implementation exists."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 2: formalise the requirements

Arguments: `$ARGUMENTS` (the crate directory).

## Preconditions

- `intent.md` exists and is listed in `approvals.json` under review R1 (check with `python3 {{TOOLS}}/pdd_approve.py status <crate>`). If not, stop: the requirements have not been approved, so formalising them now would build on sand.
- Every open question in `intent.md` is answered.
- `src/spec.rs` is **not** in `approvals.json`. If it is, the spec is locked: use `/pdd-change-request`.

## What to produce

`<crate>/src/spec.rs`, following `{{WORKFLOW}}/templates/spec.rs`, plus `src/lib.rs` declaring `pub mod spec;` (and later `verified`, `shell`). No implementation yet: `src/verified.rs` must not exist, or must contain only the stubs described in step 6.

## Steps

1. **One section per requirement**, headed with its ID. For each requirement write `pub open spec fn` definitions that say what the right answer is. Each spec function and each clause gets:
   - a plain-English comment a reviewer can check against the requirement without reading Verus;
   - the requirement ID in square brackets, for example `/// [TLC-02] ...`.
2. **Prefer "the result equals the spec" contracts.** Write a spec function `spec_f(inputs) -> Output` that defines the whole answer, and make the postcondition `r == spec_f(inputs)`. This says everything about the result, so the spec cannot be weak in one direction (accepting too much or rejecting too much). Use relational `ensures` only where the answer is not unique, and then say in the comment why.
3. **Define the contract of every public function as named predicates**: `pub open spec fn pre_f(...) -> bool` (omit if there is no precondition) and `pub open spec fn post_f(..., r) -> bool`. Then add one `CONTRACT` line per public function, exactly in this form (it is checked by a tool):
   ```
   // CONTRACT: fn f(a: u16, b: u32) -> (r: Option<u16>) requires pre_f(a, b) ensures post_f(a, b, r)
   ```
   Leave out `requires ...` when there is no precondition. The implementation at stage 4 must use exactly these predicates.
4. **Preconditions are requirements too.** If `pre_f` can be false, the intent must say what the caller does in that case. If it does not, raise it as an open question rather than inventing a precondition. Prefer total functions (no precondition, `Option` or `Result` for bad input) at the boundary of the core.
5. **Spec examples.** From the requirements (not from any implementation), write concrete cases the spec must accept and reject, as proof functions Verus checks:
   ```rust
   /// [TLC-02] Example: QNH 1013, TA 3000 ft gives FL50.
   proof fn example_tlc02_standard()
       ensures spec_transition_level(1013, 3000) == Some(50u16),
   {
   }
   ```
   Include boundaries (lowest and highest valid input, just outside each limit), every abnormal case in the requirements, and at least one case per derived requirement. Use `by (compute)` or `by (compute_only)` for arithmetic that needs it.
6. **Satisfiability lemmas.** For every contract with a precondition or a relational postcondition, prove that the precondition can be met and that every input meeting it has at least one result meeting the postcondition:
   ```rust
   proof fn sat_f(a: u16, b: u32) requires pre_f(a, b) ensures exists|r: Option<u16>| post_f(a, b, r) { ... }
   ```
   For a postcondition of the form `r == spec_f(...)` this is immediate; still write it, it costs one line. A contract with no result for some admitted input makes every proof that uses it vacuous.
7. **Properties of the spec itself.** Where a requirement states a property (for example "never below the transition altitude plus the buffer"), prove it as a lemma about the spec functions. This turns part of "does the spec mean what the requirement says" into a proved result.
8. **No escape hatches** in `spec.rs`: no `assume`, `admit`, `external_body`, `uninterp` without a body, or `#[verifier::...]` switches.
9. **Check what you can.** Run `python3 {{TOOLS}}/pdd_spec.py check <crate>` (contract line syntax, IDs, comments on every clause). Run the gate runner for the `verify` gate if Verus is available (`python3 {{TOOLS}}/pdd_gates.py <crate> verify`): examples, satisfiability and spec lemmas must all verify before review.

## Finish

Tell the person the spec is drafted, list the contracts, and say the next step is `/pdd-spec-check <crate>` to build the review pack for review R2. Do not describe the spec as correct: whether it says what was meant is exactly what R2 decides.
