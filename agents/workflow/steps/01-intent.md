---
name: pdd-intent
description: "open-pdd stage 1: turn what you want, in your own words, into intent.md with numbered, testable requirements, derived requirements and a spec landscape, ready for review R1."
argument-hint: "<crate-dir> <what you want, in your own words>"
model-invocable: false
---

# Stage 1: capture intent, draft high-level requirements

Arguments: `$ARGUMENTS`. The first word is the crate directory (for example `examples/transition-level`). The rest is the request, in the person's own words. If either is missing, ask for it.

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

**Prover.** This step is written for Verus. If `[backend] prover` in `open-pdd.toml` is another (`kani`, `frama-c`, `cbmc`), also follow `{{WORKFLOW}}/provers.md`.

## What to produce

`<crate>/intent.md`, following `{{WORKFLOW}}/templates/intent.md`. If the crate does not exist yet, create the directory, a `Cargo.toml` following `{{WORKFLOW}}/templates/Cargo.toml`, a `src/lib.rs` holding only a one-line inner doc comment (`//! ...`) (so the workspace still builds) and an empty `tests/`, and add the crate to the workspace `members` in the root `Cargo.toml`. Do not change any other line of the root `Cargo.toml`. Then run `cargo update --workspace` so `Cargo.lock` gains the new package (CI builds with `--locked`, which fails if the lock file is missing a member), and commit `Cargo.lock` with the crate.

That template takes its edition, licence, `vstd` dependency and lints from the workspace. If the root `Cargo.toml` has no `[workspace]` table, or lacks `[workspace.package]` `edition` and `license`, `[workspace.dependencies]` `vstd` or `[workspace.lints]`, use `{{WORKFLOW}}/templates/standalone-Cargo.toml` instead, which needs nothing from the root, and leave the root file alone.

If the crate holds the starter project's example content (its `intent.md` says so), replace all of it: none of those requirements are the person's.

If `intent.md` is listed in `approvals.json`, it is locked: stop and use `/pdd-change-request` instead.

## Standards profile

Every project names the standards profile it follows (docs/cli.md section 3), chosen once, here, at project start. The profile decides which configuration rules the gates apply (for example `do-278a` requires an assurance level, sign-offs at AL1 to AL3 and a structural coverage criterion at AL1 to AL3). Profiles are data files (docs/profiles.md); `open-pdd profiles` lists them with their levels. It is never picked by default or by you: the person chooses it.

- **New crate (no `open-pdd.toml` yet):** ask for the profile in the step 2 batch of questions (below). List the profiles with their one-line summaries, as `open-pdd profiles` prints them, and recommend `generic` unless the request names a domain standard that a listed profile implements. If the person picks a profile that needs an assurance level (`open-pdd profiles` marks its levels `required`, for example `do-278a`), also ask for the level, offering the level names it lists: it comes from the applicant's safety assessment, so give no recommended answer and do not guess one. Record the answer verbatim as an intent item. Once answered, create the configuration with the open-pdd CLI:
  `open-pdd --config <crate> init --name "<human-readable name>" --package <cargo package name> --profile <profile>` (add `--assurance-level <level>` if one was given; inside the open-pdd repository use `cargo run -q -p open-pdd -- ...` if `open-pdd` is not on PATH).
  `init` writes `open-pdd.toml` with the profile in it, and stub `intent.md` and `trusted.md` if they do not exist; replace the stub `intent.md` with the full one below. Stage 2 completes the rest of `open-pdd.toml`. If `init` refuses (for example the profile does not exist, or a profile that needs a level is given none or an unknown one), show the person its message and ask again. Do not write `open-pdd.toml` by hand to get round it.
- **Existing `open-pdd.toml` with `profile` set:** use it. Do not ask again.
- **Existing `open-pdd.toml` without `profile`** (the gates then use `generic` and the `trace` gate warns): ask the same questions (profile, and the assurance level if the profile needs one). The profile's rules then apply to the whole file, not only the new line: for example under `do-278a`, `assurance_level` must be exactly one of `AL1` to `AL6`, and at `AL1` to `AL3` `[register] require_signoff` must be `true` (`open-pdd profiles` and docs/profiles.md give each profile's rules). If `open-pdd.toml` is not in `approvals.json` or `pdd.lock`, add `profile = "<profile>"` to its `[project]` table and set those fields as the profile requires, then confirm the file loads with `open-pdd --config <crate> check --gate trace` (an invalid configuration stops before any gate runs, with a message naming the rule). If it is locked, do not edit it: raise a change request (`/pdd-change-request`) proposing every line that must change, and carry on with stage 1.

If the person is not available, put the profile question in section 4 "Open questions" with the others and do not run `init`.

## Steps

1. **Record the request verbatim** as intent item `INT-01` (and `INT-02` onwards for later answers). Do not tidy the wording. This is what the requirements trace back to.
2. **Ask clarifying questions before drafting**, in one batch: the standards profile if it is not set yet (see "Standards profile" above), and otherwise only questions where the answer changes a requirement: limits, units, rounding, what to do with bad input, what counts as valid. For each question, give your recommended answer so the person can reply "yes" or correct it. Record each answer verbatim as a new `INT-nn` item. When the person is here, ask every question now and fold the answers into the requirements before showing anything for R1; do not leave questions in section 4 for after R1. Only if the person is not available, write the questions into section 4 "Open questions" and stop. R1 cannot be recorded while section 4 holds a question without an `Answered:` line (`pdd_approve.py` refuses it).
3. **Draft high-level requirements** with a short crate prefix (for example `TLC-01`), one `### ID` heading each, in structured English: trigger or input, condition, response, and abnormal cases. Each one must be:
   - testable, with numbers and units stated;
   - traced to the intent items it comes from (`Traces to: INT-01, INT-03`);
   - about behaviour, not implementation.
4. **Mark derived requirements.** Anything you had to decide that the person did not say (a limit, a rounding rule, rejecting zero) gets its own ID with `Derived: yes` and a sentence on why. Safety standards such as DO-278A (the `do-278a` profile) expect derived requirements to go back to the safety assessment **[verify clause]**, so they must be easy to find.
5. **Cover abnormal input.** For every input, say what happens when it is out of range or malformed. A requirement that only covers the happy path fails review R1.
6. **Give every requirement its evidence label** on its own line, `Evidence: proved`, `Evidence: tested` or `Evidence: assumed` (the `trace` gate reads it), and summarise the plan in the spec landscape (section 3 of the template):
   - **proved**: pure, synchronous logic over integers, bytes, sequences or small state. This should be most of the core.
   - **tested**: text handling, floating point, I/O, time, anything Verus does not model well. This code goes in the trusted shell.
   - **assumed**: only where neither is possible (a property of a library, the platform or a clock). It becomes a trusted-register entry at stage 3 with its own check. Use it sparingly and say why.
   List any other assumption the core relies on; each becomes a register entry at stage 3.
7. **Decide whether the protocol between components needs a design**, and record it under the assurance level as `Protocol design: needed, because ...` or `Protocol design: not needed, because ...`. Most work does not need one. It is needed when a requirement is about several components, processes, threads or machines **together**, and the answer depends on the order of messages or events, or on one of them failing. Signs in the request:
   - "never two at once", "exactly one", "all of them agree", across components that each keep their own state;
   - messages that can be lost, late, repeated or out of order, retries, hand-overs, locks, elections, failover;
   - "eventually", "always comes back", "never stuck".
   It is **not** needed for a pure function, a parser, or one state machine that handles one event at a time: contracts and lemmas say everything there. Such a requirement about all components is labelled *assumed*, with the design as its evidence and a register entry for the step from design to code; each component's own part gets its own requirement, labelled *proved*. `needed` makes the `trace` gate fail until `[design]` exists, and adds stage 1d, `/pdd-design`.
8. **Leave the sign-off table pending.** Never fill in names or dates.

## Finish

Tell the person:
- the standards profile recorded in `open-pdd.toml` (and the assurance level, if any), or that the profile question is still open;
- the requirement IDs, with derived ones called out;
- whether a protocol design is needed, and why;
- any open questions still unanswered;
- that the next step is **review R1**: a person checks the requirements against the request (accurate, consistent, verifiable, traceable, abnormal cases covered). When they are happy they record it in the TUI by typing `/pdd-approve <crate> R1 author="<Name> <email>"` (it first shows what would be recorded and a confirmation code; typing it again with `code=<code>` records it), or from their own shell with `python3 {{TOOLS}}/pdd_approve.py approve <crate> --review R1 --approver "<Name> <email>" --author "<Name> <email>"`,
  which locks `intent.md`. Both the approver and the author (the person who directed you) are identified by email. Under a standards profile, or where `pdd-agent.json` sets `require_independent_approvals`, the approver must be someone else; otherwise they may be the same person, and the record says so. The tool refuses R1 while section 4 has an unanswered question. After that, run `/pdd-design <crate>` if a protocol design is needed, otherwise `/pdd-spec <crate>`.

You must not run the approve command or `/pdd-approve` yourself, and you never suggest the approver or author names or emails: the person supplies them.
