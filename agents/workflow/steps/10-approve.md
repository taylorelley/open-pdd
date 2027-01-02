---
name: pdd-approve
description: "open-pdd, for people only: record a review (R1, R2, R3, R7, or ALL for the first three at once), sign off a trusted-register entry (TCB-nn), or accept or reject a change request (CR-nnn), from inside the agent's TUI. Agents never run it."
argument-hint: "<crate-dir> R1|R2|R3|R7|ALL|TCB-nn|CR-nnn [accept|reject] author=\"Name <email>\" [signoff=TCB-nn] [code=...] [note=\"...\"] [sign=<ssh key>]"
model-invocable: false
human-only: true
shell: "python3 {{TOOLS}}/pdd_approve.py tui $ARGUMENTS"
---

# Record a person's decision

A person typed this command. The TUI ran the approval tool before you saw anything; its output is below, ending in a `RESULT:` line.

{{SHELL}}

## What you do

You did not record anything, and you must not try to. Your only job is to show the person the output above.

1. Repeat the output above to the person **exactly as printed**, in a code block, including any diff, hashes, warnings and the `RESULT:` line. Do not shorten, summarise, reorder or reword it, and do not add your own judgement of whether it should be approved.
2. If the result is `NOTHING RECORDED (preview)`, say only that nothing is recorded yet, and that if they are happy with what is shown they can type the same command again with the `code=` value printed above. Do not type or run it for them.
3. If the result is `Refused`, say what the tool said. Do not try another way to record it.
4. If the result is `RECORDED`, say what was recorded, and the next workflow step if there is one (`/pdd-spec` after R1, `/pdd-boundary` after R2, `/pdd-prove` after R3 or ALL; `/pdd-receipt` after R7; after an accepted change request, any reviews the output says must be repeated).

Never run `open-pdd review`, `pdd_approve.py tui`, `pdd_approve.py approve` or `open-pdd lock` yourself, never invoke this command, never edit `approvals.json`, `pdd.lock` or a decision table, and never suggest the approver or author names or emails: the person supplies them.
