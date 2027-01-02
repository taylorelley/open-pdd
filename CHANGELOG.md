# Changelog

All notable changes to open-pdd are listed here. The project has not yet had a stable release; everything is a draft (see the README).

## Unreleased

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
