# open-pdd

[![verify](https://github.com/taylorelley/open-pdd/actions/workflows/verify.yml/badge.svg?branch=main)](https://github.com/taylorelley/open-pdd/actions/workflows/verify.yml)

An open source toolkit for proof-driven development. Coding agents write the code; the important logic is formally verified against a locked, reviewed specification; deterministic gates decide what passes. You choose who makes the review decisions: named people, or the agent itself.

## Why

Coding agents write code faster than anyone can review it, and their tests tend to check what was built rather than what was asked for. open-pdd moves review to where people add the most: you agree on **what** the code must do, as plain-English requirements and a formal spec of them, which you read as one yes-or-no question per requirement. A prover then checks that the agent's code meets that spec for every input, not just the ones a test tried. The spec can be as long as the code it describes, so this is worth it for logic that must be right, not for everything. The spec is locked once you approve it. If the agent cannot make a proof go through, it has to raise a change request, because it is not allowed to quietly weaken the spec. Hooks and CI gates make that rule hard to break, and every change leaves a record.

It is useful at two levels:

- **For anyone building with agents:** a lightweight loop of intent, locked spec, proof and receipt for the logic that really matters. You can approve your own work under the default `generic` profile; the record says it was self-approved.
- **For safety-related and regulated work:** the same gates with a standards profile (`do-278a`, `ed-109a`, `ed-153`, `do-178c`). That adds independent and signed reviews, coverage floors and a per-objective matrix in the receipt.

## Two modes

| | Human (default) | Autonomous |
|---|---|---|
| Who decides the reviews, sign-offs and change requests | Named people, with `/pdd-approve` | The agent, with a written reason for each |
| How it runs | Stage by stage; the agent stops at every review | One command, `/pdd-auto`, from request to receipt |
| Gates, locked files, change requests | All | All, the same |
| What the record and receipt say | Who approved what | That no person has reviewed it |
| Standards profiles | Any | `generic` only |

A person picks the mode when installing (`pdd_agents.py install <project> --mode autonomous`) or in `pdd-agent.json`, for the whole project or for some crates (`"autonomous_crates": ["crates/parser"]`). The guard refuses an agent's attempt to change it. You can start autonomous and switch to human later: the approvals check then fails until a person has reviewed what only the agent approved.

In autonomous mode a proof still shows that the code meets the spec. Nothing independent shows that the spec says what you wanted, so read the requirements and the assumptions the agent lists.

## Try it in five minutes (no prover needed)

The static gates need only Rust:

```sh
git clone https://github.com/taylorelley/open-pdd && cd open-pdd
cargo run -q -p open-pdd -- --config examples/flight-plan-validator check
#   PASS  spec-lock     6 of 6 locked files match pdd.lock
#   PASS  trace         7 requirements: 6 proved, 1 tested, 0 assumed
#   ...
#   Result: PASS (5 gates)
```

Now play the agent that "fixes" a proof by editing the approved spec:

```sh
echo "// an unreviewed change" >> examples/flight-plan-validator/src/spec.rs
cargo run -q -p open-pdd -- --config examples/flight-plan-validator check
#   FAIL  spec-lock     5 of 6 locked files match pdd.lock
#         error: src/spec.rs: changed since it was locked: this needs a change request and re-review, not a code change
git restore examples/flight-plan-validator/src/spec.rs
```

An agent working under the guard hook is stopped before it can make that edit at all (the agent tools need Python 3.11 or later):

```sh
printf '{"tool":"edit","args":{"filePath":"examples/flight-plan-validator/src/spec.rs","oldString":"a","newString":"b"},"cwd":"%s"}' "$PWD" \
  | python3 agents/hooks/pdd_guard.py
# open-pdd guard: examples/flight-plan-validator/src/spec.rs is locked: it is listed in pdd.lock, and agents may not change it.
```

### Start your own project

```sh
cargo install --git https://github.com/taylorelley/open-pdd open-pdd --locked
cd /path/to/your/repo
open-pdd init my-crate --starter --ci
open-pdd setup                  # installs the pinned prover
open-pdd check --all            # every gate; spec-lock waits until you approve the spec
open-pdd status                 # where you are, and what to do next
```

`--starter` writes a small working project (a rate limiter: requirements, spec, proved code, tests and planted bugs) for you to change into yours. Add `--prover kani` or `--prover frama-c` for the others. `--ci` writes a GitHub Actions workflow that runs every gate on every crate.

To run the real loop with an agent, install the commands into your project (`python3 scripts/pdd_agents.py install /path/to/project`), then start with `/pdd-quick` for something small (one review at the start), `/pdd-intent` for the full workflow, or `/pdd-auto` in autonomous mode (see [Agent commands](#agent-commands-claude-code-opencode)). `open-pdd setup` installs Verus on x86_64 Linux and macOS, and the other provers on x86_64 Linux.

## What's in it

- **Languages and provers.** Rust with [Verus](https://github.com/verus-lang/verus) (the primary back end) or [Kani](https://github.com/model-checking/kani), and C with [Frama-C/WP](https://frama-c.com/) or [CBMC](https://www.cprover.org/cbmc/). Aeneas + Lean is a possible later back end for small high-assurance cores ([docs/verifier-choice.md](docs/verifier-choice.md)).
- **Standards profiles.** Each project chooses its profile once, at start (`open-pdd init --profile`): `generic` by default, or `do-278a`, `ed-109a`, `ed-153` or `do-178c`. Profiles are data files (levels, coverage criteria, objectives); the gates are the same under every profile, and a profile can only make the rules stricter. The receipt prints a per-objective matrix. See [docs/profiles.md](docs/profiles.md).
- **Agents.** The `/pdd-*` commands for Claude Code and OpenCode take an agent from a request to a receipt, with a guard hook and CI gates that stop it changing approved files or signing anything off as a person. `/pdd-auto` runs them all in autonomous mode. `/pdd-approve` is for people: it records reviews, sign-offs and change-request decisions from inside the agent's TUI, and applies the changes to locked files that an agent has proposed. A control panel in each TUI (`/pdd-panel`: a pane in Claude Code, a sidebar, menu and panel in OpenCode) shows each crate's stage, gates, reviews, register, change requests and receipt, runs the gates, and offers the same human-only approvals.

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

open-pdd doctor                                              # what is missing on this machine or in this project
open-pdd profiles                                            # list the standards profiles
open-pdd --config my-crate init --name "My crate" --package my-crate \
    --profile generic --prover verus                         # start a project

open-pdd --config examples/flight-plan-validator check       # static gates, no prover needed
open-pdd --config examples/flight-plan-validator check --all # plus the prover, tests and mutants
open-pdd --config examples/flight-plan-validator receipt
open-pdd qualify                                             # known-answer suite (draft tool qualification data)
```

The static gates (`spec-lock`, `trace`, `escape-hatch`, `contract`, `evidence`) run anywhere. `verify` and `mutate` need the project's prover installed at the pinned version. `design` checks a protocol between components with the pinned Quint, TLC and Veil, for the few projects that need one (`open-pdd setup --design`). `coverage` measures structural coverage with LLVM (cargo-llvm-cov or clang) against thresholds from the configuration and the profile level, and `mutate-tested` checks that the tests catch mutants of code labelled tested. External evidence (differential runs, analysis runs, imported proofs) is cited per requirement by hash ([docs/evidence.md](docs/evidence.md)).

## Agent commands (Claude Code, OpenCode)

The workflow is packaged as `/pdd-*` commands: intent, protocol design when one is needed, spec, spec check, trusted boundary, code and proof, tests, receipt, plus change requests and status. `/pdd-quick` covers the first four with one review, for small work under the `generic` profile. The content is written once in `agents/` and rendered into thin adapters for each agent. See [docs/agents.md](docs/agents.md), including a report of the commands building `examples/transition-level` end to end.

```sh
python3 scripts/pdd_agents.py install /path/to/your/project
```

For OpenCode (V1 or V2) the commands, subagent and guard can also be installed once for every project with `install --global`; see docs/agents.md section 1. The steps are written for Rust with Verus; `agents/workflow/provers.md` tells the agent what changes for Kani, Frama-C and CBMC. Only the Verus path has been run end to end by an agent.

## Examples

All examples use synthetic data and are illustrative only. None is based on a real procedure, and none has had a safety assessment.

| Example | Language and prover | Profile | What it shows |
|---|---|---|---|
| [`flight-plan-validator`](examples/flight-plan-validator) | Rust, Verus | not set (generic) | The walking skeleton: the whole workflow in miniature. Findings: [docs/verus-findings.md](docs/verus-findings.md). |
| [`sector-handover`](examples/sector-handover) | Rust, Verus | not set (generic) | A stateful transfer-of-control state machine. Proves one controlling sector per flight, no transfer without acceptance and safe lapse of unanswered offers, over any history of events. Spec mutants check that the safety lemmas reject a wrong protocol. |
| [`transition-level`](examples/transition-level) | Rust, Verus | not set (generic) | Built end to end by Claude Code running the `/pdd-*` commands. Its approvals are **simulated** stand-ins, not reviews. |
| [`ring-buffer-kani`](examples/ring-buffer-kani) | Rust, Kani | `generic` | The Kani backend, and what an honest label looks like: all three requirements are **tested**, not proved, because the harnesses start from a fresh buffer and run fixed sequences. [CR-001](examples/ring-buffer-kani/change-requests/CR-001.md) explains why. For harnesses that do cover every input, see `init --starter --prover kani`. |
| [`c-ring-buffer`](examples/c-ring-buffer) | C, Frama-C/WP and CBMC | `generic` | The C backends, run together by `verify.sh`. RB-001 proved by Frama-C/WP (the buffer invariant is required and ensured by every function, so it holds for any buffer that meets it); RB-002 and RB-003 tested. |
| [`control-grant`](examples/control-grant) | Quint and Veil, Rust with Verus and Kani, Aeneas | not chosen yet | **Draft, not reviewed.** A protocol between components: the design is proved for any number of sectors, the code is proved with Verus and Kani, and the code is proved in Lean to follow the design. |

To run the Verus examples locally:

```sh
bash scripts/setup-verus.sh                      # pinned Verus + Rust toolchain into .verus/
cargo run -q -p open-pdd -- --config examples/sector-handover check --all
```

## CI and pinned tools

`.github/workflows/verify.yml` runs on every push and pull request, and runs the jobs the change needs: the static gates and receipt check for an example, then its prover, tests and mutation check, and the agent-integration tests. A change to shared code, such as the CLI, runs them for every example except `control-grant`, which takes half an hour and runs only when its own files or the Quint pin change. The rules are in `.github/ci_jobs.py`; starting the workflow by hand runs every job. On pull requests it also runs change control (`spec-lock --baseline` against the base branch) for each approved example whose files or locked files changed. Prover versions are pinned in `toolchain/`: `verus.env` and `kani.env` also pin checksums of what CI downloads, and `c-tools.env` pins the Frama-C, Alt-Ergo and OCaml versions (installed through opam) and the CBMC package with its checksum. `quint.env` and `quint/package-lock.json` pin Quint; its own downloads follow from its version but are not checked. `test-tools.env` pins cargo-llvm-cov and cargo-mutants for the coverage and tested-code mutation gates.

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
| [docs/research.md](docs/research.md) | Historical: the background research that started the project (its Lean direction was replaced by Verus) |

## Contributing

Issues and pull requests are welcome, especially reports of a gate that accepts something it should not. See [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup and ground rules, [SECURITY.md](SECURITY.md) for private soundness reports, and [CHANGELOG.md](CHANGELOG.md) for what has changed.

Licence: Apache-2.0.
