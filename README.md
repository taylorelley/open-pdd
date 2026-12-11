# open-pdd

An open source toolkit for proof-driven development: coding agents write Rust, and the important logic is formally verified with [Verus](https://github.com/verus-lang/verus) (Aeneas + Lean as an optional back end). Each project chooses a standards profile at start (`open-pdd init --profile`): `generic` by default, or `do-278a` for CNS/ATM ground software. See [docs/cli.md](docs/cli.md).

Status: early. See [docs/research.md](docs/research.md), [docs/verifier-choice.md](docs/verifier-choice.md), [docs/architecture.md](docs/architecture.md) and [docs/workflow.md](docs/workflow.md).

## The `open-pdd` tool

`crates/open-pdd` is a command line tool that runs the verification gates on any crate that has an `open-pdd.toml`: spec lock, traceability, trusted-code register, contract binding, Verus, tests and the mutation check. It also writes the receipt. See [docs/cli.md](docs/cli.md) for commands, the configuration file and JSON output.

```sh
cargo install --path crates/open-pdd --locked
open-pdd --config examples/flight-plan-validator check          # static gates, no Verus needed
open-pdd --config examples/flight-plan-validator check --all    # plus Verus, tests and mutants
open-pdd --config examples/flight-plan-validator receipt
```

## Agent commands (Claude Code, OpenCode)

The workflow is packaged as nine `/pdd-*` commands that take a coding agent from your request to a receipt: intent, spec, spec check, trusted boundary, code and proof, tests, receipt, plus change requests and status. The content is written once in `agents/` and rendered into thin adapters for each agent; a guard hook and the CI gates stop agents changing approved specs or signing anything off. See [docs/agents.md](docs/agents.md), including a report of the commands building `examples/transition-level` end to end.

```sh
python3 scripts/pdd_agents.py install /path/to/your/project
```

## Walking skeleton

`examples/flight-plan-validator` runs the whole workflow in miniature on synthetic data: intent with evidence labels, a locked spec (`src/spec.rs`) with plain English beside each clause, code and proof bound to that spec, a trusted-code register with tests, a generated receipt, and a mutation check. Findings: [docs/verus-findings.md](docs/verus-findings.md).

`examples/sector-handover` is a second, stateful example: an illustrative, synthetic transfer-of-control state machine (not based on any real procedure). It proves that each flight has exactly one controlling sector, that nothing transfers without acceptance by the offered sector, that unanswered offers lapse safely, and that these hold over any history of events. Its mutation set also plants errors in the protocol itself and checks that the named safety lemma rejects each one.

```sh
bash scripts/setup-verus.sh                      # pinned Verus + Rust toolchain into .verus/
export PATH="$PWD/.verus/verus-x86-linux:$PATH"
cargo verus verify -p flight-plan-validator      # proofs (and -p sector-handover)
cargo run -q -p open-pdd -- --config examples/flight-plan-validator check --all
cargo run -q -p open-pdd -- --config examples/sector-handover check --all
```

CI runs all of this on every push (`.github/workflows/verify.yml`).

open-pdd is an independent project. It is not affiliated with, endorsed by or derived from Microsoft, GitHub or PDD Kit.

Licence: Apache-2.0.
