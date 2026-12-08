# The open-pdd workflow, and how it maps to DO-278A

Status: draft, December 2026. This describes the workflow the walking skeleton (`examples/flight-plan-validator`) follows in miniature. Statements about DO-278A, DO-330 and DO-333 are our reading of secondary sources, not of the standards themselves; items marked **[verify]** must be checked against the documents by someone competent in software assurance before they inform a plan or a certification argument.

## 1. The workflow in one picture

```
 intent.md ──► spec (requires/ensures + English) ──► code + proof ──► Verus ──► receipt.md
    ▲   signed off            ▲ reviewed                                │ fails? exact clause
    │                         │                                         ▼
    └── derived requirements ─┴── mutation check ◄── trusted.md (TCB) + tests for what is not proved
```

## 2. Steps

The five steps Taylor set out, refined so each produces a record DO-278A can use.

### Step 1. Intent to requirements
You describe what you want. The agent turns it into `intent.md`:
- the request **in your own words**, kept verbatim;
- numbered requirements (for example `FPV-01`), each one testable;
- **derived requirements** (things the agent had to decide that you did not say, such as "level zero is rejected") marked as derived, so they can go back to the safety assessment (DO-278A expects derived requirements to be fed back **[verify clause]**);
- a **spec landscape**: which requirements will be proved, which tested, which trusted, and why;
- open questions as decision cards, answered before formalising.

*DO-278A record:* high-level requirements, with traceability to the request.

### Step 2. Requirements to specification
Each requirement becomes Verus `requires`/`ensures` clauses (and spec functions), and **every clause has a plain English comment citing its requirement ID**. Example from the skeleton:

```rust
pub fn parse_ssr_code(s: &[u8]) -> (r: Option<u16>)
    ensures
        // [FPV-01] Accept exactly the four-octal-digit codes, and return the
        // octal value of the digits. Reject everything else.
        r == spec_parse_ssr(s@),
```

Refinements over the original outline:
- **Prefer "result equals the spec function" contracts** (`r == spec_parse_ssr(s@)`). They say everything about the result, so the spec cannot be silently weak in one direction (accepting too much or rejecting too much).
- **Prove properties of the spec itself** where useful (for example `lemma_accepted_levels_in_range`), to show the spec means what the requirement says.

*DO-278A record:* low-level requirements, traceable up to the high-level requirements by ID.

### Step 3. Agent writes code and proof
The coding agent writes the implementation and the proof annotations (loop invariants, assertions, lemmas). Rules the agent must follow, enforced by `scripts/check_evidence.py`:
- no `assume`, `admit`, `external_body`, `external_fn_specification`, `unsafe` or similar escape hatches in verified files, **unless** tagged `TRUSTED: TCB-nn` and registered in `trusted.md`;
- any source file outside `verus!` must be registered in `trusted.md`;
- the agent may not edit `intent.md` requirements or spec clauses without the change going back through review (in a real project, protect these paths with CODEOWNERS).

*DO-278A record:* source code, traceable to low-level requirements by the citations.

### Step 4. Verifier checks every step
CI (`.github/workflows/verify.yml`) runs on every push:
1. installs the **pinned** Verus release and Rust toolchain (`toolchain/verus.env`, `scripts/setup-verus.sh`), with checksum check;
2. runs `cargo verus verify`; if any input could break a clause, Verus names the clause;
3. runs the evidence check (traceability and TCB register);
4. builds the erased code with standard stable rustc and runs all tests;
5. runs the **mutation check** (`scripts/mutants.py`): planted bugs in the implementation must each be rejected by Verus, which shows the spec is strong enough to notice them;
   for specs that are themselves large (such as a state machine's protocol), **spec mutants** plant errors in the specification and name the safety lemma that must reject each one (`expect_fail_in` in `mutants.json`), which shows the safety properties, not only the "code equals spec" contract, would notice a wrong spec;
6. keeps the Verus output as a CI artefact (the verification record).

*DO-278A record:* verification results, tool configuration, and evidence that the analysis is sound for this code (DO-333 asks for this **[verify]**).

### Step 5. Fallback to tests and trusted boundaries
Anything that cannot be proved goes in `trusted.md`, the **TCB register**: what is trusted, why it cannot be proved, which requirement it serves, which tests cover it, the risk if it is wrong, and who signed it off. In the skeleton this is the text-handling shell (`src/shell.rs`, Unicode and whitespace), the verifier itself and the compiler.

Refinement: **proved requirements still get a small set of requirement-based tests on the compiled code** (`tests/compiled.rs`). Proofs are about source; tests on the binary give evidence that the property survives erasure and compilation (DO-333 property preservation **[verify]**). On real target hardware these tests would run there.

### Step 6. Spec review instead of line-by-line code review
The reviewer reads, in order:
1. `intent.md`: is this what was wanted? Sign off.
2. The spec clauses and their English comments: do they say what the requirements say? Sign off (independently where the assurance level needs it **[verify]**).
3. `trusted.md`: is each trusted item acceptable, and its covering evidence enough? Sign off.
4. `receipt.md`: each requirement labelled **proved** or **tested**, with where the evidence is.

What this does **not** remove: DO-278A source code review objectives also cover conformance to coding standards and traceability, which a proof does not show **[verify]**. Traceability is checked by script; coding standards should be checked by tools (clippy, rustfmt, a project coding standard) plus a light review. Under DO-333, formal analysis can stand in for some review and test objectives, not all **[verify]**. So the claim is "review the spec, not every line", not "no review".

## 3. DO-278A mapping (draft)

| DO-278A concern | open-pdd artefact | Status in skeleton |
|---|---|---|
| High-level requirements, traceable to the request | `intent.md` | Done (example) |
| Derived requirements fed back to safety assessment | `intent.md` "Derived requirement" entries | Marked; feedback process not built |
| Low-level requirements | spec clauses in `verus!` with ID citations | Done |
| Source code traceable to LLR | ID citations, `check_evidence.py` | Done |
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
- Agent integration (OpenCode and Claude Code commands for each step).
- Generating `receipt.md` automatically from CI results.
- Coding standard and its checker.
- Structural coverage strategy under DO-333.
- Building erased Verus code with a qualified compiler (for example Ferrocene).
