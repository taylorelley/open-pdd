# The open-pdd workflow, and how it maps to DO-278A

Status: draft, December 2026. This describes the workflow the walking skeleton (`examples/flight-plan-validator`) follows in miniature. It is written for Rust with Verus, the primary back end; the Kani, Frama-C/WP and CBMC backends follow the same steps with the differences in [cli.md](cli.md) section 3. The DO-278A mapping applies to projects that choose the `do-278a` standards profile; the default `generic` profile uses the same workflow without it. Statements about DO-278A, DO-330 and DO-333 are our reading of secondary sources, not of the standards themselves; items marked **[verify]** must be checked against the documents by someone competent in software assurance before they inform a plan or a certification argument.

## 1. The workflow in one picture

```
 intent.md ──► spec (requires/ensures + English) ──► code + proof ──► Verus ──► receipt.md
    ▲   signed off            ▲ reviewed                                │ fails? exact clause
    │                         │                                         ▼
    └── derived requirements ─┴── mutation check ◄── trusted.md (TCB) + tests for what is not proved
```

## 2. Steps

The steps, each with the record it leaves for DO-278A.

### Step 1. Intent to requirements
You describe what you want. The agent turns it into `intent.md`:
- the request **in your own words**, kept verbatim;
- numbered requirements (for example `FPV-01`), each one testable;
- **derived requirements** (things the agent had to decide that you did not say, such as "level zero is rejected") marked as derived, so they can go back to the safety assessment (DO-278A expects derived requirements to be fed back **[verify clause]**);
- a **spec landscape**: which requirements will be proved, which tested, which trusted, and why;
- whether the **protocol between components** needs a design, and why;
- open questions as decision cards, answered before formalising.

*DO-278A record:* high-level requirements, with traceability to the request.

### Step 1d. Protocol design, only when needed
Some requirements are about several components together, such as "never two controllers", when messages can be lost or repeated. No contract of one function can say that. For those, `/pdd-design` models the protocol in Quint. The `design` gate then proves its properties for every size with Veil, checks small instances with TLC, and keeps random runs for the tests to replay. Each component's contract is then taken from the design. `examples/control-grant` shows the whole flow. Most projects skip this step.

A checked design is not proved code, so these requirements stay *assumed*, with a register entry for the step from design to code. For the most critical code that step can itself be proved in Lean with Aeneas; open-pdd does not run that proof, but can cite it.

*DO-278A record:* the design, its properties and their check results, reviewed with the specification.

### Step 2. Requirements to specification
Each requirement becomes Verus spec functions in a separate, locked spec file (`src/spec.rs`), and **every one has a plain English comment citing its requirement ID**. Examples and lemmas go in a second locked file (`src/spec_proofs.rs`), so what a person has to read stays short. (The Verus examples in this repository predate that split and keep both in one file.) The contract of each public function is a named predicate there. Example from the skeleton:

```rust
// src/spec.rs (locked)
/// [FPV-01] Contract of `parse_ssr_code`: accept exactly the four-octal-digit
/// codes, and return the octal value of the digits. Reject everything else.
pub open spec fn parse_ssr_post(s: Seq<u8>, r: Option<u16>) -> bool {
    r == spec_parse_ssr(s)
}

// src/verified.rs (agent writes)
pub fn parse_ssr_code(s: &[u8]) -> (r: Option<u16>)
    ensures
        parse_ssr_post(s@, r),
        ssr_result_in_range(r),
```

`open-pdd.toml` binds `parse_ssr_code` to exactly those two clauses, and the `contract` gate checks the code states them and nothing else. So the reviewer reads `src/spec.rs`; the agent cannot weaken the contract in `src/verified.rs` without a gate failing.

Refinements over the original outline:
- **Prefer "result equals the spec function" contracts** (`r == spec_parse_ssr(s)`). They say everything about the result, so the spec cannot be silently weak in one direction (accepting too much or rejecting too much).
- **Prove properties of the spec itself** where useful (for example `lemma_accepted_levels_in_range`), to show the spec means what the requirement says.

*DO-278A record:* low-level requirements, traceable up to the high-level requirements by ID.

### Step 3. Agent writes code and proof
The coding agent writes the implementation and the proof annotations (loop invariants, assertions, lemmas). Rules the agent must follow, enforced by the `open-pdd check` gates ([cli.md](cli.md)):
- no `assume`, `admit`, `external_body`, `external_fn_specification`, `unsafe` or similar escape hatches in verified files, **unless** tagged `TRUSTED: TCB-nn` and registered in `trusted.md`;
- any source file outside `verus!` must be registered in `trusted.md`, and the files the gates read must be the ones that are compiled;
- each public function in the verified core states its contract only by calling the locked predicates in `src/spec.rs` bound to it in `open-pdd.toml`, with no extra or missing clauses (`contract` gate);
- the agent may not edit `intent.md`, `src/spec.rs`, `trusted.md`, `open-pdd.toml` or the toolchain pins: their hashes are in `pdd.lock`, written by the approver with `open-pdd lock`, and the `spec-lock` gate fails on any change. On pull requests CI also fails if the lock itself changed since the base branch, which flags the change for re-review (protect these paths with CODEOWNERS too).

*DO-278A record:* source code, traceable to low-level requirements by the citations.

### Step 4. Verifier checks every step
CI (`.github/workflows/verify.yml` here; `open-pdd init --ci` writes one for your project) runs on every push:
1. installs the **pinned** Verus release and Rust toolchain (`toolchain/verus.env`, `scripts/setup-verus.sh`), with checksum check;
2. runs `cargo verus verify`; if any input could break a clause, Verus names the clause;
3. runs the static gates: spec lock, traceability, TCB register and contract binding;
4. builds the erased code with standard stable rustc and runs all tests;
5. runs the **mutation check** (`open-pdd check --gate mutate`): planted bugs in the implementation must each be rejected by Verus, which shows the spec is strong enough to notice them;
   for specs that are themselves large (such as a state machine's protocol), **spec mutants** plant errors in the specification and name the safety lemma that must reject each one (`spec_mutants` with `expect_fail_in` in `mutants.json`), which shows the safety properties, not only the "code equals spec" contract, would notice a wrong spec;
6. writes a receipt with this run's gate results, tool versions and locked-file hashes, and keeps it with the Verus output as a CI artefact (the verification record).

*DO-278A record:* verification results, tool configuration, and evidence that the analysis is sound for this code (DO-333 asks for this **[verify]**).

### Step 5. Fallback to tests and trusted boundaries
Anything that cannot be proved goes in `trusted.md`, the **TCB register**: what is trusted, why it cannot be proved, which requirement it serves, which tests cover it, the risk if it is wrong, and who signed it off. In the skeleton this is the text-handling shell (`src/shell.rs`, Unicode and whitespace), the verifier itself and the compiler.

Refinement: **proved requirements still get a small set of requirement-based tests on the compiled code** (`tests/compiled.rs`). Proofs are about source; tests on the binary give evidence that the property survives erasure and compilation (DO-333 property preservation **[verify]**). On real target hardware these tests would run there.

### Step 6. Spec review instead of line-by-line code review
The reviewer reads, in order:
1. `intent.md`: is this what was wanted? Sign off.
2. The spec, as one question per requirement (`pdd_spec.py decisions <crate>`): does the formal text say what the requirement says? Sign off (independently where the assurance level needs it **[verify]**).
3. `trusted.md`: is each trusted item acceptable, and its covering evidence enough? Sign off.
4. `receipt.md`: generated by `open-pdd receipt`; each requirement labelled **proved**, **tested** or **assumed**, with where the evidence is. CI fails if it is stale.
5. The code no prover checks (R7): the trusted shell, tests and anything labelled tested. The record names each file's hash, so a later change shows.

What this does **not** remove: DO-278A source code review objectives also cover conformance to coding standards and traceability, which a proof does not show **[verify]**. Traceability is checked by script; coding standards should be checked by tools (clippy, rustfmt, a project coding standard) plus a light review. Under DO-333, formal analysis can stand in for some review and test objectives, not all **[verify]**. So the claim is "review the spec, not every line", not "no review".

## 3. DO-278A mapping (draft)

| DO-278A concern | open-pdd artefact | Status in skeleton |
|---|---|---|
| High-level requirements, traceable to the request | `intent.md` | Done (example) |
| Derived requirements fed back to safety assessment | `intent.md` "Derived requirement" entries | Marked; feedback process not built |
| Low-level requirements | spec clauses in `verus!` with ID citations | Done |
| Source code traceable to LLR | ID citations, `trace` and `contract` gates | Done |
| Accuracy and consistency of code against LLR | Verus proof | Done |
| Robustness (no overflow, out-of-bounds, non-termination) | Verus default checks | Done |
| Requirement-based testing of non-proved parts | `tests/shell.rs` | Done |
| Property preservation to executable code | `tests/compiled.rs`; compiler as TCB-03 | Partial |
| Tool qualification (DO-330), verifier as verification tool | `trusted.md` TCB-02, pinned toolchain, mutation check | Partial; TQL-5 data not written |
| Soundness of the formal method (DO-333) | Verus soundness argument | Not started |
| Configuration management of tools and environment | `toolchain/verus.env`, checksum, CI | Done (checksum pin pending first review) |
| Review records and independence | sign-off tables | Placeholders |
| Structural coverage | Not addressed; DO-333 alternatives to be assessed | Not started |
| Software assurance level (AL1 to AL6) and plans (PSAA etc.) | Not in skeleton | Not started |

## 4. Not covered yet

Agent integration for Claude Code and OpenCode is in [agents.md](agents.md). The agent steps are written for Verus, with `agents/workflow/provers.md` for the other back ends. For a new crate, `/pdd-intent` asks the person for the standards profile and runs `open-pdd init` at stage 1; for an existing crate it uses the profile already set, or asks and adds it (by change request if the configuration is locked).

- Coding standard and its checker.
- A pilot with real reviewers. Every approval in this repository is simulated, made by an agent, or still pending.
- Structural coverage strategy under DO-333.
- Building erased Verus code with a qualified compiler (for example Ferrocene).
