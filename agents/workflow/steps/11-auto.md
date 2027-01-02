---
name: pdd-auto
description: "open-pdd, autonomous mode only: take a request all the way to a receipt without stopping for people, making and recording each decision as the agent's own."
argument-hint: "<crate-dir> [<what you want, in your own words>]"
model-invocable: true
---

# Run the whole workflow autonomously

Arguments: `$ARGUMENTS`. The first word is the crate directory. The rest is the request; leave it out to carry on with a crate already started.

1. **Check the mode.** Read `{{WORKFLOW}}/modes.md`; it overrides every instruction in the steps to stop for a person. Where that file or a step file shows `TOOLS` in double braces, it means `{{TOOLS}}`. If the crate exists, run `python3 {{TOOLS}}/pdd_approve.py status <crate>`; otherwise read `mode` and `autonomous_crates` in `pdd-agent.json`. If the crate is in human mode, stop: say so, and that a person can change `pdd-agent.json` or use the separate `/pdd-*` commands. Do not change it yourself.
2. **Find the stage** with the table in `{{WORKFLOW}}/steps/09-status.md`, and start there.
3. **Work through the steps in order.** Read each file in `{{WORKFLOW}}/steps/` and do what it says, recording the decisions with `pdd_auto.py`:

   | Step | Then record |
   |---|---|
   | `01-intent.md` | `R1` |
   | `01d-design.md`, only if `intent.md` says a protocol design is needed | |
   | `02-spec.md`, `03-spec-check.md` | `R2` |
   | `04-boundary.md` | each `TCB-nn`, then `R3` |
   | `05-prove.md` | |
   | `06-tests.md` | `R7`, if `status` lists files for it |
   | `07-receipt.md` | |

   Use `08-change-request.md` whenever a locked file must change.
4. **Finish on the gates, not on your own judgement.** Run `python3 {{TOOLS}}/pdd_gates.py <crate> --all`. Fix any failure and run it again. If the same gate still fails after several different attempts, stop and report what you tried. Regenerate the receipt last.
5. **Report** as `modes.md` says under "When to stop".
