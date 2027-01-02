# Changelog

All notable changes to open-pdd are listed here. The project has not yet had a stable release; everything is a draft (see the README).

## Unreleased

### Changed

- **Waiting is no longer reported as broken.** Before anything is approved, `spec-lock` prints `WAIT`, and `pdd_approve.py status` and the panels say which reviews are waiting instead of listing problems. It is still not a pass: exit codes and the JSON status are unchanged.
- **A missing prover is one clear message**, not raw Cargo errors from two gates. The gates still fail.
- **The gate runner (`pdd_gates.py`) prints one table**, then details only for gates that failed or warned. Name a gate or give `--verbose` for everything.
- **`ALL` can follow a lock.** A person who locked the files first can still record R1, R2 and R3 in one act, as long as no locked file has changed.

### Added

- **Protocol design with Quint and Veil**, for requirements about several components together. Stage 1 now decides whether a project needs one. If so, `/pdd-design` drafts it, `[design]` configures it, the new `design` gate proves and model checks it, and `open-pdd traces` keeps runs of it for the tests. `open-pdd setup --design` installs the pinned tools. Projects that do not need one are not affected. A design supports an *assumed* requirement; it never makes one *proved*.
- **CI runs only the jobs a change needs.** `.github/ci_jobs.py` holds the rules. `control-grant`, which takes half an hour, runs only when its own files or the Quint pin change. Starting the workflow by hand runs everything.
- **`examples/control-grant`**, a draft example of a protocol between components: designed and proved in Quint with Veil, written in Rust and proved with Verus and Kani, and linked to the design in Lean with Aeneas. The `design` gate checks the design; the Lean link is cited as external evidence. Not reviewed.
- **`open-pdd status`** shows how far each project is and the exact command to type next. `/pdd-status` and the panels use the same logic.
- **`open-pdd setup`** installs the project's pinned prover, and every command then finds it without a `PATH` change.
- **macOS**: `scripts/setup-verus.sh` installs the pinned Verus on Apple silicon and Intel, with pinned checksums. Tested with macOS's bash version and the real archives, but not yet on a Mac.
- **No need for `--config`**: commands find the project they are run in, or take its directory (`open-pdd check my-crate`). `check --workspace` checks every project in the repository. `--config` still works.
- Help for each command, suggestions for mistyped commands, options and gates, `open-pdd explain <gate>`, shell completions, colour, and progress for slow gates.
- `open-pdd init` takes the name and package from the directory when they are not given.

### Fixed

- `doctor` no longer says git does not ignore `pdd/results` when it does.
- The agent installer no longer writes the path of your open-pdd clone into `pdd-agent.json`. You can delete `open_pdd_root` from an existing file; nothing reads it.

## 0.2.0

Some projects that passed before will now fail. Each new failure is something the gates did not notice until now.

### Security

- **The gates check that what they read is what is compiled.** Module declarations, `Cargo.toml` targets, macros, conditional compilation and attributes are checked against what is known to be safe, so unproved code can no longer stand in for proved code.
- **`proved` needs a proof.** A requirement labelled proved must be cited by a contract, a lemma, a definition a contract uses, or a proof harness. A comment or a worked example is not enough.

### Changed

- **The receipt says what it is.** The committed one is an evidence plan. With `--with-results` it says, per requirement, whether this run showed it, with the exact statements proved, for which commit, and it credits no result made from other sources.
- **A gate that is not configured is reported as skipped**, not passed, and the panels and gate runner say "incomplete".
- **The review pack asks one question per requirement** and leaves proofs out. New specs keep definitions (`spec.rs`) apart from examples and lemmas (`spec_proofs.rs`).
- **`verify` no longer fails on a second run over unchanged code.** Cargo's cache hid the prover's result.
- **Two modes: human and autonomous.** Human stays the default. In autonomous mode the agent runs the whole workflow (`/pdd-auto`) and records the review decisions as its own with `pdd_auto.py`; the gates are unchanged, and the records, panels and receipt say that no person has reviewed the work. A person sets the mode in `pdd-agent.json` or when installing. Standards profiles always need people.
- **Independence of approvals follows the profile.** Under the standards profiles (`do-278a`, `ed-109a`, `ed-153`, `do-178c`), or with `"require_independent_approvals": true` in `pdd-agent.json`, the approver must still be someone other than the author. Under the default `generic` profile a person may approve their own work: the record is marked `self_approved`, and `pdd_approve.py verify` and `status` report it. `verify` fails on an unmarked same-person record, and on any self-approval once independence is required.
- **The guard hook judges each part of a shell command on its own.**
  - Reading a locked file (`cat`, `git log`, `grep`, `sed -n`, or copying it somewhere else) is no longer refused because another part of the line redirects output.
  - The guard now also catches writes after a `cd`, writes inside `sh -c '...'` and `find -delete`.
  - Here-documents fed to a shell are checked line by line; those fed to other programs are treated as data.
  - A relative working directory no longer disables the guard.
- The signature tests are skipped, rather than failing, where `ssh-keygen` is not installed.

### Added

- **`open-pdd init --starter`**: a small working project for Verus, Kani or Frama-C. **`init --ci`**: a GitHub Actions workflow. **`open-pdd doctor`**: what is missing, and how to get it.
- **Code review R7** is recorded against the hash of each file no prover checks, and goes out of date when one changes.
- **`/pdd-quick`** and the `ALL` approval: one review at the start instead of three, for small work under the `generic` profile.
- **Kani and C in the agent commands** (`agents/workflow/provers.md`), and setup scripts for both.
- A release workflow that builds a Linux binary with its checksum when a version tag is pushed.
- CONTRIBUTING, SECURITY, CODE_OF_CONDUCT, this changelog, and issue and pull request templates.
- A quickstart in the README that needs no prover.

## 0.1.0 (initial development)

The first public state of the project:

- **The `open-pdd` CLI.** Its gates are `spec-lock`, `trace`, `escape-hatch`, `contract`, `evidence`, `verify`, `test`, `mutate`, `coverage` and `mutate-tested`. It also writes the receipt, runs a known-answer qualification suite, and supports standards profiles as data.
- **Backends:** Verus and Kani for Rust; Frama-C/WP and CBMC for C.
- **Agent integration.** Nine `/pdd-*` commands for Claude Code and OpenCode, the human-only `/pdd-approve`, a control panel, and the guard hook.
- **Examples:** `flight-plan-validator`, `sector-handover`, `transition-level` (built by an agent), `ring-buffer-kani` and `c-ring-buffer`.
