# Contributing to open-pdd

Thanks for your interest. open-pdd is early and in draft, so issues that point out an unclear step, a wrong claim or a gate that accepts something it should not are as valuable as code.

## Ways to help

- **Report a soundness problem**, meaning a gate that passes when it should fail: an escape hatch it misses, a locked file it lets change, a receipt that overclaims. Use the *Soundness problem* issue form. If the problem could let someone pass off unreviewed work as approved in a real project, report it privately instead (see [SECURITY.md](SECURITY.md)).
- **Try the workflow** on a small example of your own and tell us where it got in the way.
- **Check our reading of the standards.** Statements about DO-278A, DO-178C, DO-330, DO-333, ED-109A and ED-153 are marked **[verify]** where they matter. If you have the standard, corrections with a clause reference are very welcome.
- **Code:** new backends, gates, profiles, agent adapters, or fixes.

## Development setup

You need Rust (stable) and Python 3.11 or later. The provers are optional for most work.

```sh
cargo build -p open-pdd
cargo test -p open-pdd                              # the CLI's own tests
python3 -m unittest discover -s agents/tests        # guard, approvals, spec helper, panel
python3 scripts/pdd_agents.py check .               # generated adapters are current
cargo run -q -p open-pdd -- --config examples/flight-plan-validator check   # static gates
```

To run the provers locally:

- **Verus:** `bash scripts/setup-verus.sh`. open-pdd finds it in `.verus/`.
- **Kani:** `bash scripts/setup-kani.sh`, then set `RUSTUP_TOOLCHAIN` to `KANI_NIGHTLY` from `toolchain/kani.env`.
- **Frama-C and CBMC:** `bash scripts/setup-c-tools.sh`, then put the directory it prints on `PATH`.

The agent tools, workflow and installer are compiled into the `open-pdd` command (`crates/open-pdd/build.rs`), so rebuild it after changing them.

## CI and pinned tools

`.github/workflows/verify.yml` runs on every push and pull request: the static gates and receipt check for every example, then the prover, tests and mutation check for each, and the agent-integration tests. On pull requests it also runs change control (`spec-lock --baseline` against the base branch) for every example. Prover versions are pinned in `toolchain/`: `verus.env` and `kani.env` also pin checksums of what CI downloads, and `c-tools.env` pins the Frama-C, Alt-Ergo and OCaml versions (installed through opam) and the CBMC package with its checksum. `test-tools.env` pins cargo-llvm-cov and cargo-mutants for the coverage and tested-code mutation gates.

On a pull request, any change to a locked file fails the change-control step. When the change has been reviewed and approved, a maintainer adds the `pdd-change-approved` label; only the run that labelling starts, on the head commit at the time, accepts it. See [docs/agents.md](docs/agents.md) and `agents/workflow/steps/08-change-request.md`.

## Ground rules

- **Synthetic data only.** No operational data, recordings, credentials, customer data or personal information in specs, tests or examples.
- **Edit the sources, not the generated files.** The agent commands are written once in `agents/workflow/` and rendered into `.claude/`, `.opencode/` and the managed block of `AGENTS.md`. After changing a source, run `python3 scripts/pdd_agents.py install .` and commit the result. CI fails if they differ.
- **Locked files in the examples follow the workflow.** Files listed in an example's `approvals.json` or `pdd.lock` change only through a change request (`change-requests/CR-nnn.md`) that a person accepts with `/pdd-approve`. A pull request that changes a locked file fails the `spec-lock --baseline` step until a maintainer has reviewed it and added the `pdd-change-approved` label. Example approvals that are only demonstrations are recorded as **simulated** and never count as evidence.
- **Do not weaken a spec to get a green build.** If a proof will not go through, open a change request that explains why.
- **Keep claims honest.** Say what was checked and what was not. Mark uncertain statements about the standards with **[verify]**.

## Using a coding agent

Agent-assisted contributions are welcome. Your agent works under the rules in [AGENTS.md](AGENTS.md), with the guard hook installed by `scripts/pdd_agents.py`. You are the author of what your agent drafts. Review it yourself before you open a pull request, and say in the description that an agent helped.

## Pull requests

- Keep each pull request to one change, and include tests for behaviour changes.
- Make sure the commands under *Development setup* pass.
- Add a line to the *Unreleased* section of [CHANGELOG.md](CHANGELOG.md) for anything a user would notice.

## Licence

open-pdd is licensed under Apache-2.0. By contributing, you agree that your contribution is licensed under the same terms (section 5 of the licence).

## Conduct

This project follows the [Code of Conduct](CODE_OF_CONDUCT.md).
