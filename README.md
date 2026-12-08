# open-pdd

An open source toolkit for proof-driven development: coding agents write Rust, and the important logic is formally verified with [Verus](https://github.com/verus-lang/verus) (Aeneas + Lean as an optional back end). The first target domain is DO-278A ground software.

Status: early. See [docs/research.md](docs/research.md), [docs/verifier-choice.md](docs/verifier-choice.md) and [docs/workflow.md](docs/workflow.md).

## Walking skeleton

`examples/flight-plan-validator` runs the whole workflow in miniature on synthetic data: intent, spec with plain English beside each clause, code and proof, a trusted-code register with tests, a receipt, and a mutation check. Findings: [docs/verus-findings.md](docs/verus-findings.md).

`examples/sector-handover` is a second, stateful example: an illustrative, synthetic transfer-of-control state machine (not based on any real procedure). It proves that each flight has exactly one controlling sector, that nothing transfers without acceptance by the offered sector, that unanswered offers lapse safely, and that these hold over any history of events. Its mutation set also plants errors in the protocol itself and checks that the named safety lemma rejects each one.

```sh
bash scripts/setup-verus.sh                      # pinned Verus + Rust toolchain into .verus/
export PATH="$PWD/.verus/verus-x86-linux:$PATH"
cargo verus verify -p flight-plan-validator      # proofs (and -p sector-handover)
python3 scripts/check_evidence.py examples/flight-plan-validator
cargo test --workspace                           # tests of the erased code
python3 scripts/mutants.py examples/flight-plan-validator
```

CI runs all of this on every push (`.github/workflows/verify.yml`).

open-pdd is an independent project. It is not affiliated with, endorsed by or derived from Microsoft, GitHub or PDD Kit.

Licence: Apache-2.0.
