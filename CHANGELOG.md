# Changelog

All notable changes to open-pdd are listed here. The project has not yet had a stable release; everything is a draft (see the README).

## Unreleased

### Changed

- **Two modes: human and autonomous.** Human stays the default. In autonomous mode the agent runs the whole workflow (`/pdd-auto`) and records the review decisions as its own with `pdd_auto.py`; the gates are unchanged, and the records, panels and receipt say that no person has reviewed the work. A person sets the mode in `pdd-agent.json` or when installing. Standards profiles always need people.
- **Independence of approvals follows the profile.** Under the standards profiles (`do-278a`, `ed-109a`, `ed-153`, `do-178c`), or with `"require_independent_approvals": true` in `pdd-agent.json`, the approver must still be someone other than the author. Under the default `generic` profile a person may approve their own work: the record is marked `self_approved`, and `pdd_approve.py verify` and `status` report it. `verify` fails on an unmarked same-person record, and on any self-approval once independence is required.
- **The guard hook judges each part of a shell command on its own.**
  - Reading a locked file (`cat`, `git log`, `grep`, `sed -n`, or copying it somewhere else) is no longer refused because another part of the line redirects output.
  - The guard now also catches writes after a `cd`, writes inside `sh -c '...'` and `find -delete`.
  - Here-documents fed to a shell are checked line by line; those fed to other programs are treated as data.
  - A relative working directory no longer disables the guard.
- The signature tests are skipped, rather than failing, where `ssh-keygen` is not installed.

### Added

- CONTRIBUTING, SECURITY, CODE_OF_CONDUCT, this changelog, and issue and pull request templates.
- A quickstart in the README that needs no prover.

## 0.1.0 (initial development)

The first public state of the project:

- **The `open-pdd` CLI.** Its gates are `spec-lock`, `trace`, `escape-hatch`, `contract`, `evidence`, `verify`, `test`, `mutate`, `coverage` and `mutate-tested`. It also writes the receipt, runs a known-answer qualification suite, and supports standards profiles as data.
- **Backends:** Verus and Kani for Rust; Frama-C/WP and CBMC for C.
- **Agent integration.** Nine `/pdd-*` commands for Claude Code and OpenCode, the human-only `/pdd-approve`, a control panel, and the guard hook.
- **Examples:** `flight-plan-validator`, `sector-handover`, `transition-level` (built by an agent), `ring-buffer-kani` and `c-ring-buffer`.
