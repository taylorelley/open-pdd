# Verifier choice: Verus or Aeneas + Lean for open-pdd

Status: draft, 8 December 2026 (NZDT). Answers Taylor's question: if Lean is not a requirement, would Verus be a better option, now that the scope is safety-critical software starting with DO-278A? Figures are the sources' own claims and have not been reproduced by us. Items marked **[verify]** need checking before we rely on them. All statements about DO-278A, DO-330 and DO-333 are our reading of secondary sources, not of the standards themselves, and must be checked against the documents by someone competent in software assurance before they inform a certification plan.

**Update, December 2026.** Since this was written, open-pdd has added Kani (Rust) and Frama-C/WP and CBMC (C) as alternative back ends behind the same gates (cli.md section 3), and the scope has widened beyond DO-278A: each project chooses a standards profile, `generic` by default. Verus remains the primary back end. Aeneas + Lean is not built yet, and Kani is a back end of its own rather than the standard extra check on Verus code that recommendation 4 proposes.

## 1. Short answer

**Yes. If Lean is not required, Verus is the better primary verifier for open-pdd today**, on Rust coverage, agent proof success, maturity of code-level tooling and fit with PDD Kit's workflow. It is not better on every axis. Aeneas + Lean wins on the size and independence of the proof checker and on leaving the shipped Rust untouched. Those two points matter more in DO-278A than in a web app, but neither is a blocker for Verus, and both have practical mitigations (section 6).

Recommended direction: make Verus the primary back end, keep open-pdd's workflow prover-neutral, and keep Aeneas + Lean as a second back end for small, high-assurance cores where a kernel-checked proof is worth the extra effort. **Decision (Taylor, 8 December 2026): adopted.** Verus is the primary verifier; Aeneas + Lean is an optional back end for small high-assurance cores. This supersedes the "proofs in Lean" decision in research.md section 6.1.

## 2. The options

| Tool | How it works | Proof engine | Licence |
|---|---|---|---|
| **Verus** | Rust plus specs and ghost code in a `verus!` macro; Verus generates verification conditions and sends them to an SMT solver. | Z3 (SMT) | MIT **[verify]** |
| **Aeneas + Lean** | Charon reads rustc's MIR; Aeneas translates safe Rust to pure Lean functions; specs and proofs are written in Lean. | Lean kernel | Apache-2.0 |
| **Creusot** | Rust with Pearlite contracts, translated to Why3. | Why3 with SMT solvers | LGPL **[verify]** |
| **Kani** (AWS) | Bit-precise model checker over MIR via CBMC; contracts and loop invariants for unbounded proofs. | SAT/SMT (MiniSat by default) | Apache-2.0/MIT |
| **hax** (Cryspen) | Extracts Rust to F\*, Rocq or Lean. | Back-end prover | Apache-2.0 |
| **Corten** | Foundational Rust verification in Rocq/Iris; no SMT in the TCB. | Rocq kernel | Research prototype |

## 3. Comparison: Verus vs Aeneas + Lean

### 3.1 Rust subset coverage

- **Async:** neither supports it. Verus lists async functions, blocks and `await` as "Not supported" ([Verus guide, updated 13 May 2026](https://verus-lang.github.io/verus/guide/features.html)). Aeneas does not mention async and has no concurrency support ([Aeneas README](https://github.com/AeneasVerif/aeneas)). Kani also excludes threads and async ([Kani, ASE 2026](https://arxiv.org/pdf/2607.01504)). So the "sync verified core, thin async trusted shell" rule from research.md stays whichever tool we pick. For DO-278A ground software this is a reasonable architecture anyway.
- **Everything else: Verus covers much more.** Verus supports unsafe blocks, interior mutability, closures (no mutable captures), type parameters, spawn and join, verified locks, and partially supports raw pointers, trait objects, iterators and `for` loops. Aeneas supports a subset of *safe* Rust only, with no unsafe code, no concurrency, no `&mut` as a generic instantiation, and limits on `return`/`break`/`continue` in nested loops.
- **Effect on open-pdd:** with Aeneas, idiomatic code must be restructured before it can be extracted, and the extraction step itself can fail. With Verus, more of the code can be verified where it stands, and the "trusted" bucket in the receipt is smaller.

### 3.2 Trusted computing base

| | Verus | Aeneas + Lean |
|---|---|---|
| Front end | rustc front end plus Verus's own encoding to SMT | rustc front end (MIR), Charon, Aeneas translation |
| Back end | Z3: large, fast, has had soundness bugs | Lean kernel: small, plus four independent re-implementations (nanoda, lean4lean, con-leche, con-ron) that re-check exported proofs ([Lean reference: external kernels](https://lean-lang.org/doc/reference/latest/External-Kernels/)) |
| Proof object | None by default; Z3 says "unsat" | Full proof term, exportable as JSON and re-checkable |

Two points stop this being a simple win for Lean:

1. **The translation is trusted in both.** Aeneas's translation has published formal foundations (ICFP 2022 and 2024 per its README **[verify]**), but the tool itself is not verified. A wrong translation gives a valid Lean proof about the wrong program. The Lean kernel only protects the step from "theorem" to "proved".
2. **Verus's SMT answers can be certified.** A November 2026 paper extended Z3 to emit certificates, built checkers verified in Isabelle/HOL, and certified all 3,726 SMT queries from 20 Verus crates. It also found soundness defects in Z3 and several proof checkers ([Philipp, arXiv 2611.28704](https://arxiv.org/pdf/2611.28704)). This is one author's research result, not a supported Verus feature **[verify status before relying on it]**, but it shows a credible route to removing Z3 from the TCB.

### 3.3 Qualification under DO-330 and DO-333 credit (needs expert verification)

Our understanding, from secondary sources, to be checked against the standards:

- A tool whose output replaces a verification activity but cannot insert errors into the software is a verification tool (criteria 3). Under DO-178C and, we understand, DO-278A, criteria 3 tools are qualified at **TQL-5**, the lightest level, at every assurance level **[verify the DO-278A table]**. TQL-5 is largely about defining the tool's operational requirements and showing the tool meets them; it does not require the tool to be developed to a high assurance standard **[verify]**.
- DO-333 asks the applicant to justify the **soundness** of each formal analysis method, and, if credit is taken at source level, to show that properties hold for the executable object code (property preservation through the compiler) **[verify clause references]**.
- NASA-funded work (Rockwell Collins and University of Iowa, NASA/CR-2017-219371) studied **qualifying a small proof-certificate checker instead of the prover itself** ([report record](https://iro.uiowa.edu/esploro/outputs/report/Formal-Methods-Tool-Qualification/9984410859402771), [Kind 2 case study](https://shemesh.larc.nasa.gov/fm/FMinCert/DO-330-case-studies-RC.html)). The pages describe this as a feasibility study; we have not read the outcome **[verify]**.

What this means for the choice:

- **SMT-based verifiers are not excluded.** SMT-backed tools such as SPARK's GNATprove have, we understand, been used for DO-178C credit with TQL-5 qualification material **[verify with AdaCore documentation]**. So Verus is not disqualified by using Z3.
- **Lean makes the soundness argument easier**, because the back end produces proof objects that several independent kernels can re-check, which fits the certificate-checker route directly. The weak link (Charon/Aeneas translation) still needs its own argument and testing.
- **Verus makes the soundness argument harder** today: the qualified item would be Verus plus Z3 as a black box, and both have had soundness bugs. Certified SMT answers (section 3.2) would close much of that gap if they mature.
- **Property preservation to object code** is the same problem for both, since both reason about Rust source or MIR, not machine code. A qualified compiler helps: Ferrocene is qualified for ISO 26262 ASIL D, IEC 61508 SIL 3 and IEC 62304 Class C, and says it supports customer certification towards DO-178C DAL C; it does not claim DO-278A ([Ferrocene 26.05.0](https://ferrous-systems.com/blog/ferrocene-26-05-0/)).
- **Shipped code differs.** Aeneas verifies plain Rust: the code you ship is exactly the code you proved, and it can be built with Ferrocene. Verus code lives in `verus!` macros with ghost code that is erased before compilation, and Verus pins its own Rust toolchain. Building the erased code with a qualified compiler, and arguing the erasure is correct, are open questions **[verify]**. This is Verus's biggest practical weakness for DO-278A.

### 3.4 Maturity and maintenance

- **Verus:** led by Microsoft Research and CMU, active since 2021, best-paper-class systems results (SOSP 2024), used for verified OS components, storage, allocators, page tables and Kubernetes controllers (the projects behind VeruSAGE-Bench), and the verifier inside PDD Kit. Still "in active development", and its feature list changes between releases.
- **Aeneas:** Inria and Microsoft, used for SymCrypt's Rust cryptography. A research tool; Lean and HOL4 are its most mature back ends. Toolchain drift between Charon, Aeneas and Lean is a reported pain point ([arXiv 2605.30106](https://arxiv.org/abs/2605.30106)).
- Neither has a vendor offering a DO-330 qualification kit, so open-pdd would have to build one either way.

### 3.5 AI agent proof success

- **Verus:** on VeruSAGE-Bench (849 proof tasks from real Verus systems projects, spec and code given), a generic coding agent with Claude Opus 4.5 proved 94%, and 87% on the harder no-lemma variant; the best result on the 95-task hard set was 25% ([arXiv 2512.18436](https://arxiv.org/pdf/2512.18436)). AutoVerus showed earlier gains on smaller tasks ([arXiv 2409.13082](https://arxiv.org/abs/2409.13082v3)).
- **Lean:** the best 2026 code-proof results are 54 to 74% on Verina and Clever with large budgets (research.md section 4.1). There is no Aeneas-specific benchmark we know of; extracted code mirrors Rust's structure, which tends to make proofs longer.
- **Vericoding benchmark (2025):** 44% Verus vs 27% Lean for end-to-end tasks ([arXiv 2509.22908](https://arxiv.org/abs/2509.22908v1)).
- **Caveat:** these benchmarks measure different things with different budgets. The direction is still consistent: agents close Verus proofs more often than Lean code proofs, largely because SMT automation does more of the work.

### 3.6 Fit with PDD Kit's workflow

PDD Kit is built on Verus: `requires`/`ensures` clauses, `external_body` for the trusted boundary, and Verus rejecting each planted mutant. With Verus, open-pdd can follow that workflow almost directly and agents can reuse Verus examples from PDD Kit's documentation and the wider Verus corpus. With Aeneas + Lean we add an extraction step, a second language for specs, and our own mutation loop that has to re-extract after each mutant.

## 4. Other options in brief

- **Creusot:** a good deductive verifier (Why3, several SMT solvers, so solver diversity), active releases in 2026 ([devlog](https://creusot-rs.github.io/devlog/2026-02-24)). Smaller community and agent corpus than Verus, and the same SMT trust question. A credible alternative, not a better one for us.
- **Kani:** bounded model checking, very mature at AWS (Firecracker, s2n-quic, the Rust standard library campaign). Excellent for absence of panics, overflow and undefined behaviour in unsafe code, and it needs no annotations for that. Functional correctness needs contracts and loop invariants and is less ergonomic than Verus. Best used **alongside** whichever verifier we choose, as a cheap robustness check and as a second, independent tool.
- **hax:** Rust to F\*, Rocq or Lean; strongest in cryptography. Its Lean back end is an alternative to Aeneas for the Lean route **[verify current Lean back-end maturity]**.
- **Corten (Rocq/Iris):** foundational, no SMT in the TCB, but a research prototype verifying a 300-line allocator ([arXiv 2609.04372](https://arxiv.org/pdf/2609.04372)). Not ready.
- **Qualified-tool route:** no Rust verifier has a DO-330 qualification kit today that we found. If the goal were certification credit soon, SPARK (Ada) with GNATprove is the established route, but that conflicts with the Rust-only decision.

- **Quint with TLC and Veil:** not a code verifier, so not an alternative to the above. It checks the design of a protocol between components, and open-pdd offers it for that as the optional `design` gate ([cli.md](cli.md) section 3).

## 5. Scorecard

| Criterion | Verus | Aeneas + Lean |
|---|---|---|
| Rust coverage (excluding async) | **Better** | Narrow (safe subset) |
| Async | Not supported | Not supported |
| Size of trusted back end | Larger (Z3) | **Smaller** (kernel, independently re-checkable) |
| Translation / front end trusted | Yes | Yes |
| Shipped code is the proved code, buildable with Ferrocene | Open question | **Yes** |
| DO-333 soundness argument | Harder today | **Easier** |
| Agent proof success | **Higher** | Lower |
| Code-level tooling maturity | **More mature** | Research tool, toolchain drift |
| Fit with PDD Kit workflow | **Direct** | Needs adaptation |

## 6. Recommendation

1. **Make Verus the primary verifier** for open-pdd. It covers more Rust, agents succeed more often, and it matches PDD Kit's workflow. For a tool whose main promise is "agents write verified code", proof success rate and coverage decide whether people use it at all.
2. **Keep the workflow prover-neutral** (intent artifact, TCB register, mutation checks, receipt), with the prover behind an adapter, so Lean can be added without redesign.
3. **Keep Aeneas + Lean as an optional high-assurance back end** for small, safe-Rust cores where the DO-333 soundness argument matters most. Lean's re-checkable proofs are its real advantage.
4. **Add Kani as a standard check** for panics, overflow and unsafe code, as independent evidence.
5. **For DO-278A, treat these as open work items, whichever verifier is chosen:**
   - Confirm whether erased Verus code can be built with Ferrocene, and how to argue the erasure is correct.
   - Track certified SMT answers for Verus (arXiv 2611.28704); if usable, the qualified item could become a small certificate checker rather than Verus plus Z3.
   - Draft a DO-330 TQL-5 tool operational requirements outline for the chosen verifier.
   - Have the reading of DO-278A, DO-330 and DO-333 in section 3.3 checked against the standards.

If Taylor prefers to keep Lean, the earlier plan remains workable, but expect a narrower Rust subset, more restructuring of code, and lower agent success, in exchange for a stronger assurance story.

## 7. Uncertainties

- Benchmarks were run by the tools' authors, with different tasks and budgets; they are indicative only.
- The certified-SMT result for Verus is a single recent paper and has not been reproduced.
- Feature lists for Verus and Aeneas change often; check current versions before fixing the example app's design.
- We have not read DO-278A, DO-330 or DO-333 directly. Any use of this comparison in a safety or certification argument needs review by a competent person under the organisation's safety and assurance processes.
