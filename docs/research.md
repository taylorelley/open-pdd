# Research: an open source proof-driven development kit in Lean 4

> **Historical record.** This is the background research that started open-pdd, kept as written on 8 December 2026 because other documents cite its sections. Its recommended direction is **not** what was built:
>
> - **Verifier:** it recommends Lean 4 via Aeneas. open-pdd uses Verus as the primary back end, with Kani, Frama-C/WP and CBMC as alternatives and Aeneas + Lean as a possible later back end ([verifier-choice.md](verifier-choice.md)).
> - **Target:** it aims at Rust web apps. The first target became DO-278A ground software, with standards as opt-in profiles ([profiles.md](profiles.md)).
> - **Current design:** see [architecture.md](architecture.md) and [workflow.md](workflow.md).
>
> The survey of PDD Kit, Lean tooling and agent proof benchmarks (sections 2 to 4) is still useful background.

Status: draft, 8 December 2026 (NZDT). Updated with Taylor's decisions (section 6.1). Every figure below is the source's own claim and has not been reproduced by us. Items marked **[verify]** need checking before we rely on them.

## 1. Summary

- **PDD Kit** (GitHub Next and Microsoft Research, November 2026) is a workflow, not a new prover: capture intent, turn it into a formal spec, have an agent write code and proofs, check the proofs with a verifier, plant mutants to catch vacuous specs, and hand the reviewer a PR "receipt" instead of the code. It uses **Verus** (Rust + Z3) only. No public repository, licence or paper is linked from either announcement **[verify]**.
- **Lean 4** is a credible base for an open equivalent. Its kernel gives a small trusted core, it now ships a verification condition generator for imperative `do` code (`vcgen`, still experimental), it has research verifiers for Dafny-style imperative code (Loom/Velvet), it can verify Rust via **Aeneas**, and AWS has used it in production for **Cedar** with a "Lean model plus differential testing" approach.
- **Agents are getting good at Lean code proofs, but not yet reliably.** Benchmarks in 2025 showed very low end-to-end success; 2026 systems (WybeCoder, Goedel-Code-Prover) report 54 to 74% on the same benchmarks with large search budgets. Spec quality, not proof search, is the main risk: a weak spec can be proved and still mean nothing.
- **Recommended direction (section 6):** build `open-pdd` as an agent-agnostic toolkit (Spec Kit style commands plus a CLI) that verifies **Rust** web apps with proofs in **Lean 4**. The primary path extracts the app's synchronous Rust core into Lean with **Aeneas** and proves specs about the extracted code. Async handlers, I/O and anything Aeneas cannot translate stay in a trusted shell, covered by tests and, where useful, by the Cedar pattern (executable Lean model plus differential testing). Around that sit PDD Kit's intent artifact, trusted-boundary register, mutation checks and PR receipt. First agents: OpenCode and Claude Code.

## 2. PDD Kit: what it is and how it works

Sources: [GitHub Next project page](https://githubnext.com/projects/pdd-kit/), [Microsoft Research blog, 5 Nov 2026](https://www.microsoft.com/en-us/research/blog/formally-verifying-agent-written-full-stack-web-apps-with-pdd-kit/).

**Problem it targets.** Agents write code faster than people can review it. Plans are not binding, agent-written tests tend to test what was built rather than what was asked, and a model writing its own spec tends to produce weak specs that verify but rule out little ("vibe verification").

**Workflow (three commands in the blog: `pdd-plan`, `pdd-prove`, `pdd-ship`).**

1. **Plan / intent capture.** An agent reads the code and raises questions as decision cards. Answers go into an *intent artifact* that maps each requirement back to the user's own words, plus a "spec landscape" of what will be proved and what will be trusted.
2. **Intent review.** People sign off the intent and, separately, the trusted computing base (TCB). Sign-off confirms intent; it is not a proof.
3. **Formalise.** Requirements become Verus `requires`/`ensures` clauses, each with a plain English comment. Two reviewer agents check the spec against the intent and for over-promising.
4. **Prove loop.** A coding agent writes code and proofs; Verus checks them; an LLM "gap review" finds requirements with neither a proof nor a passing test. If something cannot be expressed, the loop stops and asks rather than weakening the contract.
5. **Mutation check.** One bug is planted per `ensures` clause; Verus must reject each mutant. A surviving mutant means the clause constrains nothing.
6. **PR as receipt.** Each requirement is labelled *formally verified* or *empirically checked*, and every trusted piece is listed with its covering test.
7. **CI.** The proof check runs in CI next to tests, so later changes must keep proving against the same spec.

**Trusted boundary.** External effects (database, bcrypt, clock, JWT signing) are wrapped in small functions with assumed contracts (`external_body`, uninterpreted functions). Each needs human sign-off and a test.

**Demo scale.** A roughly 5,000 line Rust "Pet Store" (Axum, SQLite, Leptos). Only the login flow was verified: 5 proved functions, 8 `ensures` clauses, 6 trusted pieces. The blog says proofs "uncovered existing bugs" but does not list them, and gives no benchmarks or timings beyond "seconds to minutes".

**Stated limits.** Rust only; proofs still take effort; guarantees are only as strong as the trusted boundary; a proof shows the code meets the spec, not that the spec is what you meant; liveness, timing and rate limits are out of scope.

**What we take from it.** The valuable parts are prover-independent: intent artifact, separate TCB sign-off, mutation-tested specs, the two evidence labels, and the receipt. These are what `open-pdd` should reproduce, on Lean.

## 3. Formal verification of software in Lean 4

### 3.1 Options for connecting Lean proofs to real code

| Approach | How it works | Fit for web apps | Maturity |
|---|---|---|---|
| **Lean model + differential testing** (Cedar) | Write an executable Lean model of the logic, prove properties of the model, then check production code against the model on millions of random inputs. | Good: production stays in TypeScript, Rust, Python, etc. The link from model to code is tested, not proved. | Used in production by AWS since 2023/24. |
| **Rust extracted to Lean** (Aeneas) | Translate safe Rust into pure Lean functions, then prove specs about them. | Good for Rust back ends. No async, unsafe or concurrency yet. | Active research tool; used for SymCrypt. |
| **Native Lean code** (`vcgen`, Loom/Velvet) | Write the logic in Lean itself, prove Hoare triples about `do` code; compile and run it. | Possible (Lean has a low-level HTTP/1.1 server in `Std.Http`), but few teams will write web apps in Lean. | `vcgen` experimental; Loom/Velvet research prototypes. |

### 3.2 Key tools and evidence

- **Cedar (AWS).** "Verification-guided development": executable Lean models (1,673 lines) about an order of magnitude smaller than the Rust production code, with 5,714 lines of proof. Proofs found 4 bugs (including a non-termination bug testing missed); differential and property-based testing found 21. The hardest proof (validator soundness) took 18 person-days. A release ships only when model, proofs and differential tests are current. [FSE 2024 paper](https://arxiv.org/html/2407.01688v1), [AWS blog](https://aws.amazon.com/blogs/opensource/lean-into-verified-software-development).
- **`vcgen` / `Std.Do` (Lean core).** A verification condition generator for Hoare triples `⦃P⦄ prog ⦃Q⦄` over monadic `do` programs, with `@[spec]` lemmas, loop invariants and `grind` automation. It supersedes the earlier `mvcgen` and is marked experimental. [Lean reference: vcgen](https://lean-lang.org/doc/reference/latest/The--vcgen--tactic/Overview/), [mvcgen](https://lean-lang.org/doc/reference/latest/The--mvcgen--tactic/).
- **Loom and Velvet (VERSE lab).** Loom is a Lean framework for building foundational verifiers via monadic shallow embedding; Velvet is a Dafny-style verifier for imperative programs built on it, discharging goals with SMT (z3, cvc5) via Lean's `auto`, with interactive proof as fallback. Apache-2.0, experimental. [Loom on Reservoir](https://reservoir.lean-lang.org/@verse-lab/Loom), [Velvet repo](https://github.com/verse-lab/velvet), [Velvet CAV 2026 paper](https://ilyasergey.net/assets/pdf/papers/velvet-cav26.pdf).
- **Aeneas (Rust to Lean).** Translates a subset of safe Rust into pure functional Lean, removing memory reasoning from proofs. Apache-2.0. Unsupported today: unsafe code, concurrency, some loop control flow, generics instantiated with `&mut`. Lean and HOL4 back ends are the most mature. [Repo](https://github.com/AeneasVerif/aeneas), [Lean use case](https://lean-lang.org/use-cases/aeneas), [SymCrypt blog](https://www.microsoft.com/en-us/research/blog/verifying-rust-cryptography-in-symcrypt-from-standards-to-code/). Async Axum handlers would need the PDD Kit pattern: keep the async shell trusted and verify the synchronous core **[verify against current Aeneas docs]**.
- **Rust-to-Lean with AI provers (2026 experience report).** Charon/Aeneas or Hax extraction into Lean, with AI provers (Aristotle, Aleph) closing obligations for zkEVM components. Lessons: Lean toolchain drift across tools, extraction limits, missing lemmas. Every AI proof is still checked by the Lean kernel. [arXiv 2605.30106](https://arxiv.org/abs/2605.30106).

### 3.3 Why Lean rather than Verus or Dafny for this project

- **Pros:** small, independent proof checker (the kernel) so AI-written proofs cannot cheat if we block `sorry` and extra axioms; one language for specs, models, proofs and executable reference implementations; strong ecosystem momentum in AI proving; Apache-2.0.
- **Cons:** less push-button automation than Dafny or Verus. In the vericoding benchmark, off-the-shelf models succeeded on 82% of Dafny tasks, 44% of Verus and 27% of Lean ([arXiv 2509.22908](https://arxiv.org/abs/2509.22908v1)). Code-level tooling (`vcgen`, Velvet) is young and APIs may change.

## 4. Verifying software written by AI agents

### 4.1 Benchmarks and state of the art (Lean)

| Benchmark / system | What it measures | Reported result |
|---|---|---|
| [Verina](https://arxiv.org/html/2505.23135v2) (2025) | 189 Lean tasks: code, spec and proof generation | o4-mini: 61.4% code, 51.0% sound and complete specs, 3.6% proofs; 20.1% proofs with 64 refinement steps. Proofs are the bottleneck. |
| [Clever](https://arxiv.org/html/2505.13938v4) (2025) | 161 HumanEval problems, end-to-end in Lean with hidden ground-truth specs | Best end-to-end about 1 of 161. |
| [Vericoding benchmark](https://arxiv.org/abs/2509.22908v1) (2025) | 12,504 specs across Dafny, Verus, Lean | 82% / 44% / 27% success. |
| [WybeCoder](https://arxiv.org/pdf/2603.29088) (2026) | Agent writes imperative code, invariants and proofs in Velvet | 74% Verina, 62% Clever-Loom (large budget, Claude 4.5 Opus). |
| [Goedel-Code-Prover](https://arxiv.org/pdf/2603.19329) (2026) | 8B open model, hierarchical lemma decomposition | 62.0% across Verina, Clever and AlgoVeri. Licence of weights **[verify]**. |

Trend: proof success on small, well-specified functions has risen sharply in a year. Large, stateful, effectful code (a web app) is still largely unbenchmarked.

### 4.2 Spec quality is the real risk

- A proof only shows the code meets the spec. Agent-written specs tend to be weak. PDD Kit's mutation check and Clever's hidden ground-truth specs both respond to this.
- **Lahiri (Microsoft Research)** proposes scoring specs symbolically: *soundness* (the spec accepts known-good input/output pairs) and *completeness* (the share of mutated outputs the spec rejects). This is cheap and fits our pipeline directly. [arXiv 2406.09757](https://arxiv.org/html/2406.09757v2), [earlier work, arXiv 2310.01831](https://arxiv.org/abs/2310.01831).
- **Leakage:** if a spec just restates the implementation, the proof is trivial and meaningless. WybeCoder used an LLM judge to catch this; Clever writes specs as non-computable propositions.

### 4.3 Related open work

- **Lean Squad** (GitHub Next agentic workflow): progressively applies Lean verification to an existing repo, posting PRs, issues and a status dashboard. Worth studying for the CI and repo-memory design. [Docs](https://raw.githubusercontent.com/githubnext/agentics/main/docs/lean-squad.md). Licence **[verify]**.
- **Spec Kit** (GitHub): the command and template structure PDD Kit is modelled on. [Repo](https://github.com/github/spec-kit).

## 5. Gaps an open source kit could fill

1. An open, prover-backed PDD workflow at all (PDD Kit has no public code that we found).
2. Prover choice: PDD Kit uses Verus. An open kit on Lean 4 gives a small independent kernel and a different automation trade-off for the same Rust code. (Other languages are out of scope for now; see section 6.1.)
3. Measured spec quality: automatic soundness and completeness scores, not only mutation survival.
4. Agent independence: work with any coding agent through plain commands, files and a CLI, starting with OpenCode and Claude Code.

## 6. Recommended direction for `open-pdd`

**Principle:** review intent, not code. The app is written in Rust; Lean 4 holds the specs and proofs; every requirement is labelled *proved*, *tested* or *trusted*.

### 6.1 Decisions (Taylor, December 2026)

- **Example app:** Rust (for example Axum with SQLite), comparable in shape to PDD Kit's Pet Store demo.
- **Languages verified:** Rust only. TypeScript, Python and other back ends are out of scope for now.
- **Proof language:** Lean 4. Because the target is Rust, the Rust-to-Lean route (Aeneas) is the primary verification path, not a later phase.
- **Agents:** the goal is to support all coding agents. Start with **OpenCode** and **Claude Code**, through plain files, a CLI and per-agent command templates.
- **Name:** `open-pdd`. The README must state that the project is independent and not affiliated with or endorsed by Microsoft, GitHub or PDD Kit **[verify with Legal before publishing]**.

### 6.2 Pipeline (mirrors PDD Kit, on Lean via Aeneas)

1. `pdd plan`: agent drafts an intent artifact (Markdown + YAML) with requirement IDs, open decisions, and a TCB register.
2. `pdd extract`: run Charon and Aeneas over the selected Rust crate or module to produce pure Lean definitions. Report anything that could not be extracted (async, unsafe, unsupported control flow) so it is moved behind the trusted boundary or refactored.
3. `pdd spec`: requirements become Lean theorems about the extracted functions. Each theorem carries the requirement ID and a plain English comment.
4. `pdd prove`: agent writes Lean proofs. Gate: `lake build` passes, no `sorry`, and `#print axioms` shows only Lean's standard axioms.
5. `pdd check-spec`: mutation and completeness scoring. Mutate the Rust function per requirement (or the extracted Lean), re-extract, and confirm the targeted theorem breaks; score each spec against good and mutated input/output pairs.
6. `pdd conform` (fallback): for logic that cannot be extracted, write an executable Lean model and differential-test it against the Rust code (the Cedar pattern), labelled *tested*, not *proved*.
7. `pdd receipt`: generate the PR receipt: requirement, evidence type (proved / differential-tested / trusted + test), TCB items with sign-off.
8. CI template running extraction, proof check, spec checks and tests on every PR. Pin the Rust toolchain, Charon, Aeneas and Lean versions together.

**Design rule for the Rust app:** keep a synchronous, side-effect-free core (validation, authorisation, state transitions) that Aeneas can extract, and a thin async shell (Axum handlers, database, crypto, clock) that is trusted and tested. This is the same split PDD Kit makes with `external_body`.

### 6.3 Phasing

- **Phase 1 (MVP):** steps 1 to 8 for one worked example: login and role logic in a small Rust web app, verified through Aeneas, with OpenCode and Claude Code command templates.
- **Phase 2:** widen coverage (more features of the example app, better Aeneas support for loops and traits as it matures), add more agents (for example GitHub Copilot, Codex, Gemini CLI).
- **Phase 3:** optional AI-prover back end, and native Lean or `vcgen`/Velvet components where they help.

### 6.4 Risks specific to this direction

- Aeneas supports a subset of safe Rust; idiomatic web code (async, trait objects, `&mut` generics) will need restructuring. Check current support before fixing the example app's design **[verify]**.
- Toolchain drift between Charon, Aeneas and Lean is a known pain point (arXiv 2605.30106). Pin versions.
- Proof effort on extracted code can be higher than on a hand-written Lean model, because the extracted code mirrors Rust's structure.

## 7. Uncertainties

- PDD Kit's code may be published later; check before duplicating effort.
- `vcgen`, Loom/Velvet and `Std.Http` APIs are experimental or young and may change between Lean releases. Pin the Lean toolchain.
- Benchmark figures are from the authors and use different budgets; they are not directly comparable.
