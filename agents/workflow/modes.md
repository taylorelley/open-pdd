# Modes: who decides

`pdd-agent.json` sets who makes the decisions in the workflow. Only a person changes it. `python3 {{TOOLS}}/pdd_approve.py status <crate>` prints the mode in force on its first line.

| | `human` (default) | `autonomous` |
|---|---|---|
| Who decides R1, R2, R3, R7, sign-offs and change requests | A named person, with `/pdd-approve` | You, with `pdd_auto.py` |
| Where you stop | At every review | Only when you are done or blocked (below) |
| What the record says | The person's name and email | The agent, marked `autonomous` |
| Deterministic gates | All | All, unchanged |
| Standards profiles | Any | `generic` only |

`"mode": "autonomous"` covers every crate that allows it. To make only some crates autonomous, keep `"mode": "human"` and list their paths or globs in `"autonomous_crates"`.

A crate with a standards profile, or a project that requires signed or independent approvals, is always in human mode, whatever `pdd-agent.json` says.

## Working in autonomous mode

Where a step tells you to stop for a person, ask them, or wait for an approval, do this instead and carry on:

- **Questions (stage 1).** Do not ask. Choose the most reasonable answer, record it in section 4 as `Answered: agent assumption: ...`, and give any requirement that rests on it `Derived: yes`. Use the `generic` profile.
- **R1, R2, R3.** Re-read the files as a reviewer would, against the request and what the step says the reviewer checks. Fix what you find, then record the decision:
  `python3 {{TOOLS}}/pdd_auto.py <crate> R1 --reason "what you checked, and what you are unsure of"`
  R2 needs `spec-review.md` and a passing `pdd_spec.py check`. Resolve every difference the back-translation found, or record why it stands.
- **R7.** Read every file `pdd_approve.py status <crate>` lists for R7, fix what you find, then `pdd_auto.py <crate> R7 --reason "..."`. It needs R3. Record it again if one of them changes.
- **Register entries.** `pdd_auto.py <crate> TCB-nn --reason "..."` for each entry, then R3. R3 also writes `pdd.lock`.
- **Change requests.** Write the change request and stage it with `pdd_change.py propose` (no `--author`), then `pdd_auto.py <crate> CR-nnn accept|reject --reason "..."`. Accepting applies it and records the new approvals. If the proposal adds or changes an entry in `trusted.md`, add `--signoff TCB-nn,...` to sign those entries off as you accept. A change to `pdd-agent.json` is always a person's decision. If requirements changed, redo R2 (add the word `again` if its files did not change).
- **Proofs.** If a clause will not prove, first change the code or the proof. Weaken a clause only when the clause is wrong against the request, never just to get a green build, and say in the reason what it no longer guarantees.

Locked files are still locked. You change them through a change request, never directly, so the history shows each decision and its reason. You still never run `/pdd-approve` or `open-pdd lock`, edit `approvals.json` or `pdd.lock`, change the mode, or record anything under a person's name.

## When to stop

Stop and tell the person only when:

- the request needs a standards profile;
- something outside the workflow is missing, such as the workspace setup, a tool or access;
- you cannot make a clause prove without giving up something the request asked for;
- you are done.

When you are done, say plainly that **no person has reviewed the work**. List the assumptions you made, every clause you weakened, what is proved, tested and assumed, and any gate that did not run. The receipt says so too.

## Going back to human mode

To go back, a person sets `"mode": "human"` **and** removes any entry in `autonomous_crates` that matches the crate; `pdd_approve.py status <crate>` shows the mode in force. From then on, `pdd_approve.py verify` fails until a person has approved everything in force that only an agent approved. Nothing is redone: they review the files as they stand with `/pdd-approve`.
