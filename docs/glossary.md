# Glossary

The words open-pdd uses, and the codes you will see in its output and files.

## The reviews

| Name | Code | The question it answers | What it covers |
|---|---|---|---|
| Requirements review | R1 | Is this what we want? | `intent.md` |
| Spec review | R2 | Does the formal text say the same, no more and no less? | the spec files and `open-pdd.toml` |
| Trust review | R3 | Do we accept what is trusted without proof? | `trusted.md` |
| Code review | R7 | Has a person read the code that no prover checks? | source and test files outside the proof |

The numbers between are not used. People record reviews with `open-pdd review`, or with `/pdd-approve` inside a coding agent. `ALL` means R1, R2 and R3 in one act, for the first approval of a small project.

## Files

| File | What it is |
|---|---|
| `intent.md` | The request in your words, and the numbered requirements |
| `src/spec.rs` | The **spec**: what the code must do, in a form the prover reads. Each part has its English beside it |
| `src/spec_proofs.rs` | Examples and properties of the spec, which the prover checks |
| `src/verified.rs` | The **core**: the code that is proved |
| `src/shell.rs` | The **shell**: ordinary code around the core, such as input and output. Tested, not proved |
| `trusted.md` | The **trusted register**: everything taken on trust, with a reason |
| `mutants.json` | The planted bugs (see *mutant*) |
| `open-pdd.toml` | Which files are which, what each function promises, and how the gates run |
| `approvals.json` | Who approved what, and when. Written only by the review tools |
| `pdd.lock` | The fingerprint (SHA-256) of each file the project locks: the ones listed under `[lock]` in `open-pdd.toml`. Code read in the code review (R7) is not locked; its fingerprints are in that record |
| `receipt.md` | What each requirement rests on. Generated, never edited |

## Words

- **Requirement** (`REQ-01`). One thing the code must do. The letters are yours to choose.
- **Evidence label.** What a requirement rests on. **Proved**: the prover checks it for every allowed input. **Tested**: tests cover it. **Assumed**: a register entry covers it.
- **Derived requirement.** One the agent had to add because the request did not say. Look at these first.
- **Contract.** What one function promises: what it needs (`requires`) and what it then guarantees (`ensures`).
- **Gate.** One automatic check, such as `verify` or `trace`. `open-pdd explain` lists them. A gate passes, fails, **waits** (only an approval is missing) or is skipped (not set up). Only a pass is a pass.
- **Locked.** Approved, so nobody changes it without a change request.
- **Change request** (`CR-001`). The agent asks to change a locked file, and says why. You accept or reject it.
- **Trusted register entry** (`TCB-01`). One thing taken on trust. TCB stands for *trusted computing base*.
- **Sign-off.** A person's name against a register entry.
- **Mutant.** A bug planted on purpose. If the prover does not notice it, the spec is too weak.
- **Escape hatch.** A way to tell the prover to believe something without proof, such as `assume`. Not allowed unless it is in the register.
- **Profile.** The set of rules a project follows: `generic`, or a standard such as `do-278a`.
- **Mode.** Who decides the reviews: `human` (the default) or `autonomous` (the agent, and the records say so).
- **Author and approver.** The author directed the agent. The approver read the result and said yes. Under `generic` they can be the same person, and the record then says *self-approved*.
- **Prover.** The program that checks the proofs: Verus, Kani, Frama-C/WP or CBMC.
- **Stage.** A step of the workflow (1 to 8). `open-pdd status` shows where you are.
