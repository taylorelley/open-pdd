---
name: pdd-intent
description: "open-pdd stage 1: turn what you want, in your own words, into intent.md with numbered, testable requirements, derived requirements and a spec landscape, ready for review R1."
argument-hint: "<crate-dir> <what you want, in your own words>"
model-invocable: false
---

# Stage 1: capture intent, draft high-level requirements

Arguments: `$ARGUMENTS`. The first word is the crate directory (for example `examples/transition-level`). The rest is the request, in the person's own words. If either is missing, ask for it.

## What to produce

`<crate>/intent.md`, following `{{WORKFLOW}}/templates/intent.md`. If the crate does not exist yet:

1. **Check the workspace first.** The crate template inherits settings from the root `Cargo.toml`, which must have `[workspace.package]` with `edition` and `license`, `vstd` under `[workspace.dependencies]` (the version that matches the Verus release in `toolchain/verus.env`), and `[workspace.lints.rust]` with the Verus `cfg` names. The open-pdd repository's root `Cargo.toml` shows all three. If any is missing, stop and show the person the lines to add: the root manifest is theirs to change, not yours.
2. Create the directory, a `Cargo.toml` following `{{WORKFLOW}}/templates/Cargo.toml`, a `src/lib.rs` holding only a one-line `//!` doc comment (so the workspace still builds) and an empty `tests/`.
3. Add the crate to the workspace `members` in the root `Cargo.toml`. Do not change any other line of it.
4. Run `cargo update --workspace` so `Cargo.lock` gains the new package (CI builds with `--locked`), and check that the only change to `Cargo.lock` is the new package entry.

If `intent.md` is listed in `approvals.json`, it is locked: stop and use `/pdd-change-request` instead.

## Steps

1. **Record the request verbatim** as intent item `INT-01` (and `INT-02` onwards for later answers). Do not tidy the wording. This is what the requirements trace back to.
2. **Ask clarifying questions before drafting**, in one batch, only where the answer changes a requirement: limits, units, rounding, what to do with bad input, what counts as valid. For each question, give your recommended answer so the person can reply "yes" or correct it. Record each answer verbatim as a new `INT-nn` item. If the person is not available, write the questions into section 5 "Open questions" and stop.
3. **Draft high-level requirements** with a short crate prefix (for example `TLC-01`), one `### ID` heading each, in structured English: trigger or input, condition, response, and abnormal cases. Each one must be:
   - testable, with numbers and units stated;
   - traced to the intent items it comes from (`Traces to: INT-01, INT-03`);
   - about behaviour, not implementation.
4. **Mark derived requirements.** Anything you had to decide that the person did not say (a limit, a rounding rule, rejecting zero) gets its own ID with `Derived: yes` and a sentence on why. DO-278A expects derived requirements to go back to the safety assessment **[verify clause]**, so they must be easy to find.
5. **Cover abnormal input.** For every input, say what happens when it is out of range or malformed. A requirement that only covers the happy path fails review R1.
6. **Give every requirement its evidence label** on its own line, `Evidence: proved`, `Evidence: tested` or `Evidence: assumed` (the `trace` gate reads it), and summarise the plan in the spec landscape (section 3 of the template):
   - **proved**: pure, synchronous logic over integers, bytes, sequences or small state. This should be most of the core.
   - **tested**: text handling, floating point, I/O, time, anything Verus does not model well. This code goes in the trusted shell.
   - **assumed**: only where neither is possible (a property of a library, the platform or a clock). It becomes a trusted-register entry at stage 3 with its own check. Use it sparingly and say why.
   List any other assumption the core relies on; each becomes a register entry at stage 3.
7. **Leave the sign-off table pending.** Never fill in names or dates.

## Finish

Tell the person:
- the requirement IDs, with derived ones called out;
- any open questions still unanswered;
- that the next step is **review R1**: a person checks the requirements against the request (accurate, consistent, verifiable, traceable, abnormal cases covered). When they are happy they record it with
  `python3 {{TOOLS}}/pdd_approve.py approve <crate> --review R1 --approver "<name>" --author "<who directed the agent>"`
  which locks `intent.md`. After that, run `/pdd-spec <crate>`.

You must not run the approve command yourself.
