# Tool classification per scheme (draft)

open-pdd's gates decide what counts as evidence, so under most safety
standards they are a verification tool that needs classifying and possibly
qualifying. This page maps each gate to its likely class or level under each
scheme.

**Status: DRAFT, our reading.** Every entry is the open-pdd developers'
reading of the standard, not checked against the purchased text and not
reviewed by a qualified person **[verify]**. The applicant decides the
classification, with the certification authority where one is involved,
under their own processes. Standards text is copyrighted: this page gives
identifiers and our own summaries only.

## Basis

All open-pdd gates share these properties, which most schemes use to
classify a tool:

- **Cannot insert an error into the product.** The gates read source,
  configuration and tool output; they never change the delivered code.
  Mutation runs on a temporary copy.
- **Can fail to detect an error.** A gate that wrongly passes could let a
  wrong specification, a missing test, an unregistered escape hatch or
  low coverage through.
- **Output may replace other verification.** If an applicant takes credit
  for a gate instead of a manual review (for example the `contract` gate
  instead of reviewing each function's clauses), the tool's error matters
  more.
- **Small, deterministic, offline core** (tool operational requirements
  TOR-GEN-01 to -05), with a known-answer suite (`open-pdd qualify`).

The provers (Verus with Z3, Kani with CBMC, Frama-C/WP with Alt-Ergo, CBMC)
are separate tools. Their verdicts are inputs to the `verify` and `mutate`
gates and need their own qualification evidence or an independent second
check; DO-333 covers formal methods credit for airborne and ground use
**[verify]**. The coverage tools (cargo-llvm-cov, clang/llvm-cov) and
mutation tools (cargo-mutants) are likewise inputs.

## Per scheme

| Scheme (standard) | Classes or levels | open-pdd gates, our reading | Notes |
|---|---|---|---|
| DO-330 with DO-178C / DO-278A | TQL-1 to TQL-5, from tool criteria 1 to 3 and the software level | Criterion 3 (verification tool that cannot insert an error and could fail to detect one) gives TQL-5 at every level; criterion 2 (its output is used to justify removing or reducing other verification) gives TQL-4 at the highest levels **[verify]**. Likely TQL-5 for all gates if no other verification is reduced; TQL-4 for any gate whose result replaces a review at AL1/AL2 or DAL A/B **[verify]**. | Provers: separate DO-330 data or DO-333 credit **[verify]**. |
| IEC 61508-3 | Offline support tools T1, T2, T3 | T2 (supports verification; errors could fail to reveal defects) for every gate **[verify clause]**. | T2 needs a specification or manual and evidence of fitness. |
| ISO 26262-8 | Tool impact TI1/TI2 and tool error detection TD1 to TD3 give TCL1 to TCL3 | TI2 (a malfunction could fail to detect an error). TD depends on what else would catch a gate error; with the CI cross-checks and reviews, TD2 or TD3, giving TCL2 or TCL3 **[verify]**. | TCL2/3 need qualification methods chosen by ASIL. |
| EN 50716 | Tool classes T1, T2, T3 | T2 for every gate **[verify]**. | T2 asks for stated evidence per class, such as a specification and fitness evidence **[verify]**. |
| ED-153 | Tool assurance by SWAL | Tools whose output is not otherwise verified are assured to the SWAL of the software they support **[verify]**. | Objective `ED153-TOOLS` in the ed-153 profile points here. |

## Per gate

| Gate | Can it insert an error? | Effect if it wrongly passes | Typical credit taken |
|---|---|---|---|
| `spec-lock` | No | A changed specification or configuration goes unnoticed | Configuration management of approved items |
| `trace` | No | A requirement without its evidence goes unnoticed | Requirements-based test and proof coverage |
| `escape-hatch` | No | An unchecked assumption hides inside verified code | Completeness of the proof |
| `contract` | No | Code proved against a different or weaker contract than approved | Code complies with low-level requirements |
| `evidence` | No | A changed or missing external record goes unnoticed | Integrity of cited evidence |
| `design` | No | A wrong protocol reads as checked (depends also on Quint, TLC and Veil) | Analysis of the design, not of the code |
| `verify` | No | A failed or partial proof reads as passed (depends also on the prover) | Formal verification (with DO-333 or equivalent) |
| `test` | No | Failing tests read as passed | Requirements-based testing |
| `coverage` | No | Coverage below the floor reads as met (depends also on the coverage tool) | Structural coverage analysis |
| `mutate`, `mutate-tested` | No | A weak specification or weak tests go unnoticed | Strength of specification and tests (supporting evidence) |

## What a qualification data package would add

This repository gives draft inputs only:

1. Tool operational requirements: [tool-operational-requirements.md](tool-operational-requirements.md).
2. Known-answer results: `open-pdd qualify --out report.md --json report.json`.
3. Environment definition: [environment.md](environment.md).

An applicant would still need, under their own processes: the tool
qualification plan, the classification decision for their project, review
of the TORs and the suite by a qualified person, configuration management
of the qualified version, and the prover and coverage tool evidence.
