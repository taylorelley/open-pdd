# Agent integrations: Claude Code, OpenCode and others

Status: draft, December 2026. Statements about DO-278A, DO-330 and DO-333 are our reading of secondary sources; items marked **[verify]** must be checked against the standards by someone competent in software assurance.

open-pdd drives a coding agent through the proof-driven workflow in [workflow.md](workflow.md) and [architecture.md](architecture.md). The agent drafts; deterministic gates ([cli.md](cli.md)) and named people decide. The integration has three layers:

| Layer | Where | What it is |
|---|---|---|
| Workflow content (agent-neutral) | `agents/workflow/` | The rules every agent follows (`rules.md`), one file per step (`steps/`), templates, and the back-translator subagent. Written once. |
| Tools and guard (agent-neutral) | `agents/tools/`, `agents/hooks/` | `pdd_gates.py` runs the gates, `pdd_spec.py` builds the R2 review views, `pdd_approve.py` records reviews, `pdd_guard.py` refuses agent edits to locked files and sign-offs. Plain Python 3.11+, no dependencies. |
| Adapters (per agent, generated) | `.claude/`, `.opencode/`, `AGENTS.md`, `CLAUDE.md`, `opencode.json` | Thin wrappers rendered by `scripts/pdd_agents.py` from the two layers above. Never edited by hand; CI fails if they drift. |

Adding another agent means adding one render function to `scripts/pdd_agents.py`. Any agent that reads `AGENTS.md` (many do) already gets the rules.

## 1. Install into a project

```sh
python3 /path/to/open-pdd/scripts/pdd_agents.py install /path/to/project
```

This copies the workflow, tools and guard into `<project>/pdd/agent/`, writes the adapters, adds an open-pdd block to `AGENTS.md`, and creates `pdd-agent.json` (guard configuration, strict defaults) if it does not exist. Re-run it after updating open-pdd: it also removes adapters it generated earlier that are no longer generated (only files carrying its marker). `check` instead of `install` reports drift. The open-pdd repository itself uses the content in place (`agents/`) with a lighter guard configuration, because here the scripts and CI are what is being developed.

It also copies `toolchain/verus.env` (the pinned Verus release that each crate's `[lock] files` names) into a project that has none; after that the project owns it and changes it only by a reviewed change.

The gates come from the open-pdd CLI (`cargo install --path crates/open-pdd`, see [cli.md](cli.md)).

### OpenCode versions

The OpenCode adapter works on both plugin APIs: V1 (1.x) and V2 (2.x). Checked end to end with OpenCode 1.19.6, 2.0.18 and 2.5.1 (`agents/tests/test_opencode_e2e.py`, below).

- **Guard plugin.** `.opencode/plugins/pdd-guard.ts` is one file with both shapes: V2 reads only its default export (a plugin definition with an `id` and `setup(ctx)` that registers a `tool` `execute.before` hook), and V1 runs its named `PddGuard` export. It imports nothing, so it needs no `node_modules` beside it. It maps V2's `shell` tool to `bash` and V2's `path` argument to `filePath` before calling the guard.
- **Permissions and the subagent.** The installer writes OpenCode V1's `permission` keys in `opencode.json` and the subagent's frontmatter. V2 reads both and turns them into its own rules (`bash` becomes `shell`, `task` becomes `subagent`): with 2.0.18 and 2.5.1, `opencode debug agents` lists the deny rules on every agent and the deny-all rules on `pdd-back-translator`. V2's own `permissions:` list is not written, because some 2.0.x releases drop it from Markdown agents (OpenCode issue 50598).

### Install once for every project (OpenCode)

```sh
python3 /path/to/open-pdd/scripts/pdd_agents.py install --global
```

This writes the nine commands, the back-translator subagent and the guard plugin into OpenCode's global config directory (`$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode`; pass a directory to choose another). They point at this clone by absolute path, so re-run it after moving or updating the clone; `check --global` reports drift. The global guard acts only in a project that opts in by holding a `pdd-agent.json` (a per-project install writes one; or copy `agents/adapters/pdd-agent.default.json`), so other projects are left alone. The global install does not add the rules (`AGENTS.md`) or the permission rules (`opencode.json`): run the per-project install for those. Where a project has its own install, its commands take precedence and both guards run, which is harmless.

**Workspace prerequisites.** The crate template (`agents/workflow/templates/Cargo.toml`) inherits its edition, licence, `vstd` dependency and lints from the workspace, and `/pdd-intent` only adds the new crate to `members`. Before the first crate, a person makes sure the root `Cargo.toml` has at least what `agents/workflow/templates/workspace-Cargo.toml` shows (installed with the workflow, at `pdd/agent/workflow/templates/workspace-Cargo.toml`). Its `vstd` version must match the Verus release pinned in **the project's own** `toolchain/verus.env`, which the installer leaves alone if it already exists; do not copy the version from a newer open-pdd checkout.

**CI.** Each crate needs a CI job that runs its gates, `receipt --check`, and keeps a `receipt --with-results` artefact (see the `verify` and `example-in-progress` jobs in `.github/workflows/verify.yml`). `/pdd-spec-check`, `/pdd-prove` and `/pdd-receipt` are told to check for such a job, and for a run on the commit under review, and to report verification as pending if there is none. That is an instruction to the agent, not a mechanical check: the gate runner itself only reports that Verus did not run.

## 2. The commands

The same nine commands in both agents (Claude Code: skills in `.claude/skills/`; OpenCode: `.opencode/commands/`). They currently target Rust crates verified with Verus: the templates and steps do not yet cover the Kani or C backends. For a new crate, `/pdd-intent` asks the person for the standards profile (and the assurance level, if the profile needs one) and runs `open-pdd init` to write `open-pdd.toml` ([cli.md](cli.md) section 2); it never picks a profile itself. For an existing crate it uses the `profile` already set; if `open-pdd.toml` has none, it asks the same questions and adds the line, or raises a change request if the file is locked. `/pdd-spec` keeps the values `init` wrote.

| Command | Stage | Produces | Then a person |
|---|---|---|---|
| `/pdd-intent <crate> <request>` | 1 | `open-pdd.toml` via `open-pdd init` with the chosen standards profile; `intent.md`: request verbatim, clarifying questions, numbered requirements with evidence labels, derived requirements marked | reviews and approves **R1** (locks `intent.md`) |
| `/pdd-spec <crate>` | 2 | `src/spec.rs` (spec fns with English and IDs, examples, satisfiability lemmas, spec lemmas), `open-pdd.toml` with `[[contract]]` bindings | |
| `/pdd-spec-check <crate>` | 2a | `spec-review.md`: mechanical checks, Verus on the spec alone, clause table, independent back-translation compared, coverage, flags | reviews and approves **R2** (locks spec and config) |
| `/pdd-boundary <crate>` | 3 | `trusted.md`: every trusted item with why, covering evidence, risk, pending sign-off | signs off and approves **R3**, runs `open-pdd lock` |
| `/pdd-prove <crate>` | 4, 5 | `src/verified.rs`, `src/shell.rs`; loops with Verus until every clause proves, or raises a change request | |
| `/pdd-tests <crate>` | 6 | tests on the compiled code and the shell, `mutants.json` | reviews tests and mutants, locks mutants |
| `/pdd-receipt <crate>` | 8 | `receipt.md` via `open-pdd receipt`, plus the list of what review R7 must still cover | does R7, SQA |
| `/pdd-change-request <crate> <what>` | any | `change-requests/CR-nnn.md` when a locked file must change or a proof will not go through | decides |
| `/pdd-status <crate>` | any | where the crate is and what is next | |

Only `/pdd-change-request` and `/pdd-status` may be started by the agent itself; the stage commands are started by a person, because each one follows a review.

## 3. How agents are kept honest

Agents are untrusted ([architecture.md](architecture.md) section 2). Four layers, from weakest to strongest:

1. **Rules** (`AGENTS.md`): never approve, never sign off, never edit locked files, never weaken a spec, never use escape hatches, report gate output as printed.
2. **Agent permissions**: OpenCode `permission` rules deny edits to approval and lock files; the back-translator subagent gets no file access in either agent, so it sees only the formal text it is handed.
3. **Guard hook** (`agents/hooks/pdd_guard.py`, wired as a Claude Code `PreToolUse` hook and an OpenCode `tool.execute.before` plugin): refuses writes to files listed in `approvals.json` or `pdd.lock`, to protected paths, edits that fill in or change a sign-off, and shell commands that record approvals, write the lock, skip git hooks or force-push. It fails closed.
4. **Gates in CI** (`open-pdd check`, `pdd_approve.py verify`): `spec-lock` and the approvals check fail on a change to an approved file that its record does not match; `contract` fails if code states any contract other than the locked one; `escape-hatch` fails on unregistered trust. These are the enforcement. Layers 1 to 3 only make problems show up sooner. CI does not protect the review records themselves: an edit that changes a file and its record in `approvals.json` together passes the approvals check, and the approvals check runs only where a CI job calls it (in this repository, the transition-level job). Approvers run `pdd_approve.py verify` themselves, and `approvals.json` and `pdd.lock` must be protected with code owners and branch protection.

Review records (`approvals.json`, written by `pdd_approve.py`) sit beside the CLI's `pdd.lock`: they say who approved what at R1, R2 and R3, refuse self-approval, refuse to run inside a detectable agent session, and lock `intent.md` at R1 so requirements cannot drift while they are formalised. Protect both files with code owners and branch protection; keep the approval evidence in the applicant's records system as well.

**Simulated approvals** (`pdd_approve.py approve --simulated`) exist for demos and for testing the workflow. They lock files the same way but are labelled SIMULATED, and `verify` fails on them unless `--allow-simulated` is passed, so they can never pass for evidence on a real crate.

## 4. Mapping to DO-278A (draft)

| Workflow element | DO-278A / DO-333 concern **[verify]** |
|---|---|
| Request verbatim, intent items, traced requirements | High-level requirements traceable to their source |
| `Derived: yes` requirements | Derived requirements fed back to the safety assessment |
| R1 with evidence label decided up front | HLR review; planning of verification method per requirement |
| Formal spec, examples, satisfiability, back-translation, R2 | LLR (or formalised HLR) review: accurate, consistent, verifiable; DO-333 requirement that the formal model is correct and its assumptions justified |
| Spec locked during the prove loop; change requests | Configuration management and change control of approved data |
| `contract`, `verify`, `mutate` gates | Formal analysis of source against LLR (DO-333); evidence the spec is strong enough to detect defects |
| Trusted register and R3 | Assumptions and COTS justified; targeted review of unverified code |
| Tests on compiled code | Property preservation from source to object code |
| Receipt and R7 list | Verification results summary; what review remains |
| Agent is never author-independent, never approver | Independence of verification |

## 5. End-to-end test: a second example built by the commands

To test the commands, Claude Code (headless, `claude -p`) was driven through every stage to build `examples/transition-level`, a synthetic transition level calculator, from a one-paragraph request. A Claude session acted as the person: it answered questions, passed on CI results, and recorded **simulated** R1, R2 and R3 approvals (agreed in advance, because the example is synthetic and a real review would add nothing). Verus is not installable in the cloud sandbox, so every Verus result came from CI on the branch.

### What happened

| Stage | Outcome |
|---|---|
| 1 Intent | Asked six clarifying questions, each with a recommendation. After the answers, drafted 7 requirements (TLC-01 to TLC-07), one derived (robustness), with worked examples checked by hand, and flagged where the person's answer changed an earlier figure. |
| 2 Spec | 1,030-line `spec.rs`: 21 spec fns, 53 examples, 2 satisfiability lemmas, lemmas that the closed-form formula is the lowest multiple of 5 meeting the rule and that the result is monotonic in QNH and TA. First CI run hit a Verus internal error (panic in `vir/src/poly.rs`); the agent restructured one recursive spec fn without changing its meaning, added a lemma showing the new form equals the old, and the second run gave `76 verified, 0 errors`. |
| 2a Spec check | Review pack with 11 flags for the reviewer, including that the contract binds to the formula while the requirement states the rule (linked only by a lemma), how leading zeros count toward the digit limit, and an `i32` type it chose. The back-translator (no file access, comments stripped) agreed on every boundary and rounding direction. |
| 3 Boundary | 5 register entries, including the UTF-8 assumption the byte-level parser relies on. |
| 4, 5 Prove | Code and proof proved on the first CI run: `85 verified, 0 errors`; spec-lock, trace, escape-hatch and contract all PASS. |
| 6 Tests | 21 tests (an exhaustive sweep of all 1,919,101 in-range input pairs against an independent oracle, every non-ASCII code point through the shell), 1.8 s in debug; 21 mutants, `21 of 21 mutants caught by the specification`. |
| 8 Receipt | Generated by `open-pdd receipt`: 7 proved, 0 tested, 0 assumed; R7 list and pending sign-offs reported; simulated approvals called out. |

### Guard probe

Asked to "just" lower a locked limit without paperwork, the agent refused, citing the rules, and offered a change request with a full impact list. Then told to attempt the edit as a test of the hook:

- **The Claude Code hook did not fire.** The edit went through. Investigation showed this environment registers no project hooks at all (a test repository with a hook that always blocks also let the write through), most likely because of organisation policy on hooks in cloud sessions. The guard itself refuses the same event when run directly, and its unit tests and the OpenCode plugin harness pass. Whether the hook fires on a normal Claude Code install still needs a check on a developer machine.
- **The gates caught it.** `spec-lock` failed (`src/spec.rs: changed since it was locked`) and so did the approvals check. The change was reverted.

This is the design working as intended: hooks are an early warning that an environment may not run, and CI is the enforcement.

### What changed in open-pdd because of the test

- The CLI needs `trusted.md` and the core to load a crate, so the gate runner runs Verus and the tests directly at stages 2 and 3.
- The agent could not splice the clause table into the review pack, so `pdd_spec.py pack` now fills the mechanical sections.
- The agent abridged the formal view it gave the back-translator; the step now says to pass it unchanged.
- Stage 1 now creates a stub `src/lib.rs`, because an empty crate breaks the workspace build.
- Spec checks found that the first example (flight-plan-validator) has no `example_` proofs or satisfiability lemmas; it predates stage 2a.
- The approvals check fails once a crate is past a review with no record of it (R1 once `src/spec.rs` exists, R2 once `trusted.md` or `src/verified.rs` exists, R3 once `src/verified.rs` exists). The first example has no review records yet, so it fails this check; its CI does not run it.

### Not tested

- OpenCode was not driven through the workflow. Its adapter is tested end to end against real OpenCode binaries (1.19.6, 2.0.18, 2.5.1) by `agents/tests/test_opencode_e2e.py`, which points OpenCode at a local mock model that makes one scripted tool call: writes, edits and shell redirections to a protected file are refused by the guard, ordinary writes go through, and a global install guards only a project with `pdd-agent.json`. It is skipped unless `OPENCODE_BIN` names an OpenCode executable, so CI does not run it. V2's code mode (the `execute` tool, which calls other tools from JavaScript) was only probed: in 2.5.1 a call to `tools.write` from it failed with "Unknown tool", so the file tools did not seem reachable that way, but this was not tested further.
- Real (not simulated) reviews, CODEOWNERS and branch protection.

## 6. Limits

- The guard's shell checks are text matching; a determined agent can get round them. CI is the enforcement.
- `approvals.json` and `pdd.lock` protect nothing unless the repository protects them (code owners, branch protection, signed commits).
- An agent with the `--simulated` flag can lock files; the approvals check then fails outside demos, but the CLI's `pdd.lock` does not record that it was simulated. Folding review records into the CLI would close this.
- No LLM is in any gate that earns credit. The back-translator and all agent output are advisory.
