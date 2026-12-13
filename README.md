# open-pdd

An open source toolkit for proof-driven development. Coding agents write the code; the important logic is formally verified against a locked, human-reviewed specification; deterministic gates and named people, never the agent, decide what counts as evidence.

- **Languages and provers.** Rust with [Verus](https://github.com/verus-lang/verus) (the primary back end) or [Kani](https://github.com/model-checking/kani), and C with [Frama-C/WP](https://frama-c.com/) or [CBMC](https://www.cprover.org/cbmc/). Aeneas + Lean is a possible later back end for small high-assurance cores ([docs/verifier-choice.md](docs/verifier-choice.md)).
- **Standards profiles.** Each project chooses its profile once, at start (`open-pdd init --profile`): `generic` by default, or `do-278a`, `ed-109a`, `ed-153` or `do-178c`. Profiles are data files (levels, coverage criteria, objectives); the gates are the same under every profile, and a profile can only make the rules stricter. The receipt prints a per-objective matrix. See [docs/profiles.md](docs/profiles.md).
- **Agents.** Nine `/pdd-*` commands for Claude Code and OpenCode take an agent from a request to a receipt, with a guard hook and CI gates that stop it changing approved files or signing anything off. A tenth, `/pdd-approve`, is for people: it records reviews, sign-offs and change-request decisions from inside the agent's TUI, and applies the changes to locked files that an agent has proposed. A control panel in each TUI (`/pdd-panel`: a pane in Claude Code, a sidebar, menu and panel in OpenCode) shows each crate's stage, gates, reviews, register, change requests and receipt, runs the gates, and offers the same human-only approvals.

Status: early, draft. Every output, including a passing receipt, is a draft until a competent person reviews and approves it under the applicant's own processes. Statements about DO-278A, DO-330 and DO-333 are our reading of secondary sources and are marked **[verify]** where they matter.

open-pdd is an independent project. It is not affiliated with, endorsed by or derived from Microsoft, GitHub or PDD Kit.

## How it works

```
 request ─► intent.md ─► locked spec ─► code + proof ─► prover ─► receipt.md
             R1 review     R2 review          │            │
                                              │            └─ gates: spec-lock, trace, escape-hatch,
             trusted.md (R3) + tests ◄────────┘               contract, verify, test, mutate
             for what is not proved
```

Each requirement ends with one evidence label: **proved** (the prover checks it for every input that meets the precondition; with Kani and CBMC, for every input the proof harness allows, within its bounds, so the harness must range over every state the requirement covers, or the requirement is labelled tested), **tested** (requirement-based tests, with the code registered in `trusted.md`) or **assumed** (a trusted-register entry with its own check and sign-off). Approved files are hashed into `pdd.lock`, and CI fails a pull request that changes them without review. See [docs/workflow.md](docs/workflow.md) for the steps and [docs/architecture.md](docs/architecture.md) for the full design.

## The `open-pdd` tool

`crates/open-pdd` is a command line tool (and a Rust library, `open_pdd`) that runs the verification gates on any crate or C project that has an `open-pdd.toml`, records the locked-file hashes and writes the receipt. It is deterministic, offline and has no AI in it. See [docs/cli.md](docs/cli.md) for commands, the configuration file, the backends and JSON output.

```sh
cargo install --path crates/open-pdd --locked

open-pdd profiles                                            # list the standards profiles
open-pdd --config my-crate init --name "My crate" --package my-crate \
    --profile generic --prover verus                         # start a project

open-pdd --config examples/flight-plan-validator check       # static gates, no prover needed
open-pdd --config examples/flight-plan-validator check --all # plus the prover, tests and mutants
open-pdd --config examples/flight-plan-validator receipt
open-pdd qualify                                             # known-answer suite (draft tool qualification data)
```

The static gates (`spec-lock`, `trace`, `escape-hatch`, `contract`, `evidence`) run anywhere. `verify` and `mutate` need the project's prover installed at the pinned version. `coverage` measures structural coverage with LLVM (cargo-llvm-cov or clang) against thresholds from the configuration and the profile level, and `mutate-tested` checks that the tests catch mutants of code labelled tested. External evidence (differential runs, analysis runs, imported proofs) is cited per requirement by hash ([docs/evidence.md](docs/evidence.md)).

## Agent commands (Claude Code, OpenCode)

The workflow is packaged as nine `/pdd-*` commands: intent, spec, spec check, trusted boundary, code and proof, tests, receipt, plus change requests and status. The content is written once in `agents/` and rendered into thin adapters for each agent. See [docs/agents.md](docs/agents.md), including a report of the commands building `examples/transition-level` end to end.

```sh
python3 scripts/pdd_agents.py install /path/to/your/project
```

For OpenCode (V1 or V2) the commands, subagent and guard can also be installed once for every project with `install --global`; see docs/agents.md section 1. The commands currently target Rust crates verified with Verus.

## Examples

All examples use synthetic data and are illustrative only. None is based on a real procedure, and none has had a safety assessment.

| Example | Language and prover | Profile | What it shows |
|---|---|---|---|
| [`flight-plan-validator`](examples/flight-plan-validator) | Rust, Verus | not set (generic) | The walking skeleton: the whole workflow in miniature. Findings: [docs/verus-findings.md](docs/verus-findings.md). |
| [`sector-handover`](examples/sector-handover) | Rust, Verus | not set (generic) | A stateful transfer-of-control state machine. Proves one controlling sector per flight, no transfer without acceptance and safe lapse of unanswered offers, over any history of events. Spec mutants check that the safety lemmas reject a wrong protocol. |
| [`transition-level`](examples/transition-level) | Rust, Verus | not set (generic) | Built end to end by Claude Code running the `/pdd-*` commands. Its approvals are **simulated** stand-ins, not reviews. |
| [`ring-buffer-kani`](examples/ring-buffer-kani) | Rust, Kani | `generic` | The Kani backend. RB-002 and RB-003 are tested, because no harness covers them over every buffer state. RB-001 is labelled proved, but its harnesses also start from a fresh buffer and run fixed sequences, so that label overclaims too: [CR-001](examples/ring-buffer-kani/change-requests/CR-001.md) proposes downgrading it. |
| [`c-ring-buffer`](examples/c-ring-buffer) | C, Frama-C/WP and CBMC | `generic` | The C backends, run together by `verify.sh`. RB-001 proved by Frama-C/WP (the buffer invariant is required and ensured by every function, so it holds for any buffer that meets it); RB-002 and RB-003 tested. |

To run the Verus examples locally:

```sh
bash scripts/setup-verus.sh                      # pinned Verus + Rust toolchain into .verus/
export PATH="$PWD/.verus/verus-x86-linux:$PATH"
cargo run -q -p open-pdd -- --config examples/sector-handover check --all
```

## CI and pinned tools

`.github/workflows/verify.yml` runs on every push and pull request: the static gates and receipt check for every example, then the prover, tests and mutation check for each, and the agent-integration tests. On pull requests it also runs change control (`spec-lock --baseline` against the base branch) for every example. Prover versions are pinned in `toolchain/`: `verus.env` and `kani.env` also pin checksums of what CI downloads, and `c-tools.env` pins the Frama-C, Alt-Ergo and OCaml versions (installed through opam) and the CBMC package with its checksum. `test-tools.env` pins cargo-llvm-cov and cargo-mutants for the coverage and tested-code mutation gates.

On a pull request, any change to a locked file fails the change-control step. When the change has been reviewed and approved, a maintainer adds the `pdd-change-approved` label; only the run that labelling starts, on the head commit at the time, accepts it. See [docs/agents.md](docs/agents.md) and `agents/workflow/steps/08-change-request.md`.

## Documents

| Document | What it covers |
|---|---|
| [docs/workflow.md](docs/workflow.md) | The workflow step by step, and its DO-278A mapping |
| [docs/architecture.md](docs/architecture.md) | Full design for the `do-278a` profile: stages, gates, assurance levels, tool qualification, independence |
| [docs/cli.md](docs/cli.md) | The `open-pdd` tool: commands, configuration, profiles, backends, JSON output, limits |
| [docs/profiles.md](docs/profiles.md) | Standards profiles as data: schema, shipped profiles, candidate standards |
| [docs/evidence.md](docs/evidence.md) | Citing external evidence records in the receipt |
| [docs/qualification/](docs/qualification/README.md) | Draft tool qualification data: tool operational requirements, classification per scheme, environment |
| [docs/agents.md](docs/agents.md) | The agent commands, guard hook and review records |
| [docs/verifier-choice.md](docs/verifier-choice.md) | Why Verus is the primary back end |
| [docs/verus-findings.md](docs/verus-findings.md) | What the walking skeleton taught us about Verus |
| [docs/research.md](docs/research.md) | Background research on PDD Kit and proving agent-written code (partly superseded) |

Licence: Apache-2.0.
