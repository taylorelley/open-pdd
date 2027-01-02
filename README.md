# open-pdd

[![verify](https://github.com/taylorelley/open-pdd/actions/workflows/verify.yml/badge.svg?branch=main)](https://github.com/taylorelley/open-pdd/actions/workflows/verify.yml)

Coding agents write code faster than anyone can review it. open-pdd moves your review to where it counts: you approve **what** the code must do, one requirement at a time, and a prover checks that the agent's code does it, for every input and not just the ones a test tried.

- **You approve the requirements and their formal meaning.** Each is one yes-or-no question.
- **The approved files are locked.** If the agent cannot prove its code, it has to ask you for a change. It cannot quietly weaken the spec.
- **Gates decide what passes.** They are deterministic and have no AI in them. They run on your machine and in CI.

It is worth it for logic that must be right, not for everything: the spec can be as long as the code it describes. Status: early, draft.

## Quickstart

You need [Rust](https://rustup.rs), Python 3.11 or later, and Linux (x86_64) or macOS.

```sh
cargo install --git https://github.com/taylorelley/open-pdd open-pdd --locked
cd your-repo                     # a git repository

open-pdd init my-crate --starter # a small working project: a rate limiter
open-pdd setup my-crate          # installs the pinned prover, Verus
open-pdd check my-crate --all    # proves it, tests it, and plants bugs to see them caught
open-pdd status my-crate         # where you are, and what to do next
```

The first proof takes a few minutes, because Verus builds its library. `check` ends with `WAITING for a person's approval`: that is you. Read the spec and answer the questions with:

```sh
open-pdd review my-crate
```

**Next: [the tutorial](docs/tutorial.md)** changes the starter into something of your own. `open-pdd status` always tells you the next command, and `open-pdd explain <gate>` says what to do about a failure.

## With a coding agent

```sh
open-pdd agents install          # Claude Code and OpenCode
```

Then, in your agent:

| Type | For |
|---|---|
| `/pdd-quick my-crate <what you want>` | something small: one review, at the start |
| `/pdd-intent my-crate <what you want>` | the full workflow, with a review at each stage |
| `/pdd-auto my-crate <what you want>` | no reviews: the agent decides, and every record says that no person has looked. Needs `open-pdd agents install --mode autonomous` |

A guard stops the agent from changing approved files or approving anything as you. It is a text check that an agent could get around. CI (`open-pdd init --ci` writes the workflow) fails when a locked file no longer matches the lock or its approval record, but it cannot tell who wrote those: protect `approvals.json` and `pdd.lock` with code owners and branch protection. See [docs/agents.md](docs/agents.md).

## How it works

```
 your request ─► requirements ─► formal spec ─► code and proof ─► tests ─► receipt
                 you review (R1)  you review (R2)  the prover
                                                   checks it
                 what is trusted without proof: you review (R3)
```

Each requirement ends up **proved** (for every input), **tested**, or **assumed** (listed, with a reason and your sign-off). The receipt says which, and what it rests on. [docs/workflow.md](docs/workflow.md) has the steps, and the [glossary](docs/glossary.md) has the words.

- **Languages and provers:** Rust with [Verus](https://github.com/verus-lang/verus) (the main one) or [Kani](https://github.com/model-checking/kani); C with [Frama-C/WP](https://frama-c.com/) or [CBMC](https://www.cprover.org/cbmc/). Only Verus runs on macOS through `open-pdd setup`, and only the Verus path has been run end to end by an agent.
- **Regulated work:** the `do-278a`, `ed-109a`, `ed-153` and `do-178c` profiles add independent, signed reviews, coverage floors and a matrix of objectives. See [docs/profiles.md](docs/profiles.md).

## What it does not do

A proof shows that the code meets the spec. Only you can say that the spec is what you wanted. Every output, including a passing receipt, is a draft until a competent person has reviewed and approved it under their own organisation's processes. Statements about DO-278A, DO-330 and DO-333 are our reading of secondary sources and are marked **[verify]** where they matter.

open-pdd is an independent project. It is not affiliated with, endorsed by or derived from Microsoft, GitHub or PDD Kit.

## Documents

| Document | What it covers |
|---|---|
| [docs/tutorial.md](docs/tutorial.md) | Start here: make a change, watch the proof fail, fix it |
| [docs/glossary.md](docs/glossary.md) | The words and codes: R1, TCB-01, spec, lock, gate |
| [docs/examples.md](docs/examples.md) | Five worked examples |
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
