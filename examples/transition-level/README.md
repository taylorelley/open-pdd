# Example: transition level calculator (built by the agent commands)

A second synthetic example, built end to end by Claude Code running the `/pdd-*` commands, to test them. See [docs/agents.md](../../docs/agents.md) section 5 for how it went.

**The rule, limits and data are synthetic.** They are not an operational procedure and must not be used as one.

**The R1, R2 and R3 approvals in `approvals.json` are simulated stand-ins**, recorded by the test driver, not reviews by people. `pdd_approve.py verify` fails on them unless given `--allow-simulated`, which only this example's CI job does. All register sign-offs are pending.

What to read, in order: `intent.md`, `spec-review.md`, `src/spec.rs`, `trusted.md`, `receipt.md`.
