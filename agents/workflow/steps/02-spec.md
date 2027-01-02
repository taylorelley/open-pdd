---
name: pdd-spec
description: "open-pdd stage 2: formalise the approved requirements as a Verus spec (src/spec.rs) with plain-English comments, contracts, spec examples and satisfiability lemmas, before any implementation exists."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 2: formalise the requirements

Arguments: `$ARGUMENTS` (the crate directory).

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

**Prover.** This step is written for Verus. If `[backend] prover` in `open-pdd.toml` is another (`kani`, `frama-c`, `cbmc`), also follow `{{WORKFLOW}}/provers.md`.

## Preconditions

- `intent.md` has an R1 approval and is **unchanged** since it: `python3 {{TOOLS}}/pdd_approve.py status <crate>` shows `R1  intent.md ... unchanged`. If it is not approved, or shows `CHANGED since approval` or `MISSING`, stop: the requirements you would formalise are not the approved ones. A changed intent goes back to review R1 first.
- Every open question in `intent.md` is answered.
- If `intent.md` says `Protocol design: needed`, `[design]` is in `open-pdd.toml` and the `design` gate passes (`python3 {{TOOLS}}/pdd_gates.py <crate> design`). If not, run `/pdd-design` first.
- `src/spec.rs` is **not** in `approvals.json`. If it is, the spec is locked: use `/pdd-change-request`.

## What to produce

- `<crate>/src/spec.rs`, following `{{WORKFLOW}}/templates/spec.rs`: **only the definitions**, the part a person has to read and agree with. Keep it short.
- `<crate>/src/spec_proofs.rs`, following `{{WORKFLOW}}/templates/spec_proofs.rs`: the examples, satisfiability lemmas and properties (steps 5 to 7). Verus checks these, so the reviewer reads what they state and not how they are proved. It is a spec file too: list it in `[sources] spec` and `[lock] files`.
- `src/lib.rs` declaring `pub mod spec;` and `mod spec_proofs;` (the code modules come at stage 4).
- `<crate>/open-pdd.toml`, the gate configuration, following `{{WORKFLOW}}/templates/open-pdd.toml` (format: docs/cli.md section 3), with one `[[contract]]` entry per public function. Stage 1 created it with `open-pdd init`: complete that file rather than starting again, and keep the `profile`, `assurance_level` and `[register] require_signoff` values `init` wrote, since they record the person's choice and what its profile requires (fix `workspace`, which `init` sets to `"."`, if the crate is not at the workspace root). If there is no `open-pdd.toml`, or it has no `profile`, ask the person for the standards profile as `/pdd-intent` does and run `open-pdd init` (or add the line) before drafting the spec.

No implementation yet: `src/verified.rs` must not exist.

## Steps

0. **With a protocol design, take the contracts from it.** Each action of the design becomes one function: what the action requires is when the function succeeds, what it sets is the result, and in every other case the function refuses and changes nothing. Name the action in the comment (`The design's `take`.`). The design's numbers have no limit and the code's do: say what happens at the limit, and raise it as a requirement if the intent does not. Do not copy the properties of the whole design into a contract: one component cannot promise them.
1. **One section per requirement**, headed with its ID. For each requirement write `pub open spec fn` definitions that say what the right answer is. Each spec function and each clause gets:
   - a plain-English comment a reviewer can check against the requirement without reading Verus;
   - the requirement ID in square brackets, for example `/// [TLC-02] ...`.
2. **Prefer "the result equals the spec" contracts.** Write a spec function `spec_f(inputs) -> Output` that defines the whole answer, and make the postcondition `r == spec_f(inputs)`. This says everything about the result, so the spec cannot be weak in one direction (accepting too much or rejecting too much). Use relational `ensures` only where the answer is not unique, and then say in the comment why.
3. **Define the contract of every public function as named predicates**: `pub open spec fn f_pre(...) -> bool` (omit if there is no precondition) and `pub open spec fn f_post(..., r) -> bool`. Then bind them in `open-pdd.toml`, one entry per public function:
   ```toml
   [[contract]]
   fn = "f"
   req = "XXX-01"
   requires = ["f_pre(a, b)"]
   ensures = ["f_post(a, b, r)"]
   ```
   Leave out `requires` when there is no precondition. Write the arguments exactly as the implementation will name them (`s@` for a slice `s`). The implementation at stage 4 must state exactly these clauses; the `contract` gate checks it, and the file is locked at R2.
4. **Preconditions are requirements too.** If `pre_f` can be false, the intent must say what the caller does in that case. If it does not, raise it as an open question rather than inventing a precondition. Prefer total functions (no precondition, `Option` or `Result` for bad input) at the boundary of the core.
5. **Spec examples**, in `src/spec_proofs.rs`. From the requirements (not from any implementation), write concrete cases the spec must accept and reject, as proof functions Verus checks:
   ```rust
   /// [TLC-05] Example: QNH "1013", TA 3000 ft gives FL40.
   proof fn example_tlc05_standard()
       ensures
           spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 3000i32) == Ok::<u16, TlError>(40u16),
   {
       assert(spec_transition_level(seq![49u8, 48u8, 49u8, 51u8], 3000i32) == Ok::<u16, TlError>(40u16))
           by (compute);
   }
   ```
   Include boundaries (lowest and highest valid input, just outside each limit), every abnormal case in the requirements, and at least one case per derived requirement. Use `by (compute)` or `by (compute_only)` for arithmetic that needs it.
6. **Satisfiability lemmas.** For every contract, prove that every input meeting the precondition has at least one result meeting the postcondition. Where the contract has a precondition, also prove separately that some input meets it: on its own, `sat_f` holds vacuously when `f_pre` is never true.
   ```rust
   /// [XXX-01] Every admitted input has a result meeting the postcondition of `f`.
   proof fn sat_f(a: u16, b: u32) requires f_pre(a, b) ensures exists|r: Option<u16>| f_post(a, b, r) { ... }

   /// [XXX-01] Some input meets the precondition of `f` (QNH 1013, TA 3000 ft).
   proof fn sat_f_pre() ensures exists|a: u16, b: u32| f_pre(a, b) { assert(f_pre(1013, 3000)); }
   ```
   For a postcondition of the form `r == spec_f(...)` the first is immediate; still write it, it costs one line. A contract with no result for some admitted input, or a precondition no input meets, makes every proof that uses it vacuous. `pdd_spec.py check` requires `sat_f` for every contract and `sat_f_pre` for every contract with `requires`.
7. **Properties of the spec itself.** Where a requirement states a property (for example "never below the transition altitude plus the buffer"), prove it as a lemma about the spec functions. This turns part of "does the spec mean what the requirement says" into a proved result.
8. **No escape hatches** in either spec file: no `assume`, `admit`, `external_body`, `uninterp` without a body, or `#[verifier::...]` switches.
9. **Check what you can.** Run `python3 {{TOOLS}}/pdd_spec.py check <crate>` (contract clauses call spec fns, IDs and English on every item, an example per formalised requirement, a satisfiability lemma per contract and a precondition witness where there is a precondition). Run the gate runner for the `verify` gate if Verus is available (`python3 {{TOOLS}}/pdd_gates.py <crate> verify`): examples, satisfiability and spec lemmas must all verify before review.

## Finish

Tell the person the spec is drafted, list the contracts, and say the next step is `/pdd-spec-check <crate>` to build the review pack for review R2. Do not describe the spec as correct: whether it says what was meant is exactly what R2 decides.
