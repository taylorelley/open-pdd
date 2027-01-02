# Agent integrations: Claude Code, OpenCode and others

Status: draft, December 2026. Statements about DO-278A, DO-330 and DO-333 are our reading of secondary sources; items marked **[verify]** must be checked against the standards by someone competent in software assurance.

open-pdd drives a coding agent through the proof-driven workflow in [workflow.md](workflow.md) and [architecture.md](architecture.md). The agent drafts; deterministic gates ([cli.md](cli.md)) and named people decide. The integration has three layers:

| Layer | Where | What it is |
|---|---|---|
| Workflow content (agent-neutral) | `agents/workflow/` | The rules every agent follows (`rules.md`), one file per step (`steps/`), templates, and the back-translator subagent. Written once. |
| Tools and guard (agent-neutral) | `agents/tools/`, `agents/hooks/` | `pdd_gates.py` runs the gates, `pdd_spec.py` builds the R2 review views, `pdd_approve.py` records reviews, `pdd_panel.py` reads a crate's whole state for the TUI panels (section 3.4), `pdd_guard.py` refuses agent edits to locked files and sign-offs. Plain Python 3.11+, no dependencies. |
| Adapters (per agent, generated) | `.claude/`, `.opencode/`, `AGENTS.md`, `CLAUDE.md`, `opencode.json` | Thin wrappers rendered by `scripts/pdd_agents.py` from the two layers above. Never edited by hand; CI fails if they drift. |

Adding another agent means adding one render function to `scripts/pdd_agents.py`. Any agent that reads `AGENTS.md` (many do) already gets the rules.

## 1. Install into a project

```sh
open-pdd agents install /path/to/project
```

(From a clone: `python3 scripts/pdd_agents.py install /path/to/project`, which does the same.)

This copies the workflow, tools and guard into `<project>/pdd/agent/`, writes the adapters, adds an open-pdd block to `AGENTS.md`, and creates `pdd-agent.json` (guard configuration, strict defaults) if it does not exist. Re-run it after updating open-pdd: it also removes adapters it generated earlier that are no longer generated (only files carrying its marker). `check` instead of `install` reports drift. The open-pdd repository itself uses the content in place (`agents/`) with a lighter guard configuration, because here the scripts and CI are what is being developed.

It also copies `toolchain/verus.env` (the pinned Verus release that each crate's `[lock] files` names) and `scripts/setup-verus.sh`, which installs it, into a project that has none; after that the project owns them and changes them only by a reviewed change. For Kani or C, `open-pdd init --starter` or `init --ci` writes that prover's pin and script.

The gates come from the open-pdd CLI (`cargo install --path crates/open-pdd`, see [cli.md](cli.md)).

### OpenCode versions

The OpenCode adapter works on both plugin APIs: V1 (1.x) and V2 (2.x). Checked end to end with OpenCode 1.19.6, 2.0.18 and 2.5.1 (`agents/tests/test_opencode_e2e.py`, below).

- **Guard plugin.** `.opencode/plugins/pdd-guard.ts` is one file with both shapes: V2 reads only its default export (a plugin definition with an `id` and `setup(ctx)` that registers a `tool` `execute.before` hook), and V1 runs its named `PddGuard` export. It imports nothing, so it needs no `node_modules` beside it. It maps V2's `shell` tool to `bash` and V2's `path` argument to `filePath` before calling the guard.
- **Permissions and the subagent.** The installer writes OpenCode V1's `permission` keys in `opencode.json` and the subagent's frontmatter. V2 reads both and turns them into its own rules (`bash` becomes `shell`, `task` becomes `subagent`): with 2.0.18 and 2.5.1, `opencode debug agents` lists the deny rules on every agent and the deny-all rules on `pdd-back-translator`. V2's own `permissions:` list is not written, because some 2.0.x releases drop it from Markdown agents (OpenCode issue 50598).

### Install once for every project (OpenCode)

```sh
python3 /path/to/open-pdd/scripts/pdd_agents.py install --global
```

This writes the commands, the back-translator subagent and the guard plugin into OpenCode's global config directory (`$XDG_CONFIG_HOME/opencode`, else `~/.config/opencode`; pass a directory to choose another). They point at this clone by absolute path, so re-run it after moving or updating the clone; `check --global` reports drift. The global guard acts only in a project that opts in by holding a `pdd-agent.json` (a per-project install writes one; or copy `agents/adapters/pdd-agent.default.json`), so other projects are left alone. The global install does not add the rules (`AGENTS.md`) or the permission rules (`opencode.json`): run the per-project install for those. Where a project has its own install, its commands take precedence and both guards run, which is harmless.

**Workspace.** None is needed: in a project without one, `/pdd-intent` uses a self-contained manifest (`standalone-Cargo.toml`). In a project with a workspace, the crate template (`agents/workflow/templates/Cargo.toml`) takes its edition, licence, `vstd` dependency and lints from it, and `/pdd-intent` only adds the new crate to `members`. To share those settings, a person gives the root `Cargo.toml` what `agents/workflow/templates/workspace-Cargo.toml` shows (installed with the workflow, at `pdd/agent/workflow/templates/workspace-Cargo.toml`). Its `vstd` version must match the Verus release pinned in **the project's own** `toolchain/verus.env`, which the installer leaves alone if it already exists; do not copy the version from a newer open-pdd checkout.

**CI.** Each crate needs a CI job that runs its gates, `receipt --check`, and keeps a `receipt --with-results` artefact. `open-pdd init --ci` writes a workflow that does this for every crate. `/pdd-spec-check`, `/pdd-prove` and `/pdd-receipt` are told to check for such a job, and for a run on the commit under review, and to report verification as pending if there is none. That is an instruction to the agent, not a mechanical check: the gate runner itself only reports that Verus did not run.

### Modes: human or autonomous

`pdd-agent.json` says who decides: `"mode": "human"` (the default) or `"autonomous"`. With `"autonomous"`, every crate that allows it is autonomous. To make only some crates autonomous, keep `"mode": "human"` and list them in `"autonomous_crates"` (crate paths or globs). Set the mode by hand, or with `install <project> --mode human|autonomous`. The guard refuses an agent's attempt to change it. [`agents/workflow/modes.md`](../agents/workflow/modes.md) is what the agent follows.

- In autonomous mode the agent records R1, R2, R3, R7, register sign-offs and change-request decisions with `pdd_auto.py`. It uses the same checks as `/pdd-approve`, needs a reason for each, and enforces the order of the stages. R3 writes `pdd.lock`. An agent's change to a file that only `pdd.lock` lists is recorded under R3. Only a person can accept a change to `pdd-agent.json`.
- Each record is marked `"autonomous": true` and names the agent, without an email. `verify`, `status`, the panels and the receipt report that no person has reviewed those items.
- The gates, locked files and guard are the same in both modes.
- A crate with a standards profile, or a project that requires signed or independent approvals, is always in human mode.
- To go back, set `"mode": "human"` and remove any matching entry from `autonomous_crates`; `status` shows the mode in force. From then on `verify` fails until a person has approved, with `/pdd-approve`, everything in force that only an agent approved.

The mode is configuration in the repository, and the guard is only a text check, so protect `pdd-agent.json` with code owners if it matters who can change it.

## 2. The commands

The same commands in both agents (Claude Code: skills in `.claude/skills/`; OpenCode: `.opencode/commands/`), plus `/pdd-approve`, which only people use (section 3.1). The steps are written for Rust with Verus; `agents/workflow/provers.md` says what changes for Kani, Frama-C and CBMC, and `open-pdd init --starter` gives a working project for each to start from. Only the Verus path has been run end to end by an agent. For a new crate, `/pdd-intent` asks the person for the standards profile (and the assurance level, if the profile needs one) and runs `open-pdd init` to write `open-pdd.toml` ([cli.md](cli.md) section 2); it never picks a profile itself. For an existing crate it uses the `profile` already set; if `open-pdd.toml` has none, it asks the same questions and adds the line, or raises a change request if the file is locked. `/pdd-spec` keeps the values `init` wrote.

| Command | Stage | Produces | Then a person |
|---|---|---|---|
| `/pdd-intent <crate> <request>` | 1 | `open-pdd.toml` via `open-pdd init` with the chosen standards profile; `intent.md`: request verbatim, clarifying questions, numbered requirements with evidence labels, derived requirements marked | reviews and approves **R1** (locks `intent.md`) |
| `/pdd-quick <crate> <request>` | 1 to 8 | `generic` profile only: stages 1 to 3 drafted together, then code, tests and receipt | approves **R1, R2 and R3 in one act** (`ALL`), once |
| `/pdd-spec <crate>` | 2 | `src/spec.rs` (definitions, with English and IDs), `src/spec_proofs.rs` (examples, satisfiability lemmas, spec lemmas), `open-pdd.toml` with `[[contract]]` bindings | |
| `/pdd-spec-check <crate>` | 2a | `spec-review.md`: mechanical checks, Verus on the spec alone, one decision per requirement, independent back-translation compared, coverage, flags | reviews and approves **R2** (locks spec and config) |
| `/pdd-boundary <crate>` | 3 | `trusted.md`: every trusted item with why, covering evidence, risk, pending sign-off | signs off and approves **R3**, runs `open-pdd lock` |
| `/pdd-prove <crate>` | 4, 5 | `src/verified.rs`, `src/shell.rs`; loops with Verus until every clause proves, or raises a change request | |
| `/pdd-tests <crate>` | 6 | tests on the compiled code and the shell, `mutants.json` | reviews tests and mutants, locks mutants |
| `/pdd-receipt <crate>` | 8 | `receipt.md` via `open-pdd receipt`, plus the list of what review R7 covers | reads that code and records **R7**, SQA |
| `/pdd-change-request <crate> <what>` | any | `change-requests/CR-nnn.md` when a locked file must change or a proof will not go through | decides |
| `/pdd-status <crate>` | any | where the crate is and what is next | |
| `/pdd-auto <crate> [<request>]` | all | autonomous mode only: every stage from request to receipt, with the decisions recorded as the agent's | reads the receipt and the assumptions |
| `/pdd-approve <crate> <target> ...` | any | **typed by a person, never the agent**: records R1, R2, R3 or R7 (or `ALL`, the first three at once), signs off a register entry (`TCB-nn`), or accepts or rejects a change request (`CR-nnn`), applying its proposal | |

Only `/pdd-change-request`, `/pdd-status` and, where the mode allows it, `/pdd-auto` may be started by the agent itself; the stage commands are started by a person, because each one follows a review, and `/pdd-approve` is the person's own act (section 3.1).

## 3. How agents are kept honest

Agents are untrusted ([architecture.md](architecture.md) section 2). Four layers, from weakest to strongest:

1. **Rules** (`AGENTS.md`): never approve, never sign off, never edit locked files, never weaken a spec, never use escape hatches, report gate output as printed.
2. **Agent permissions**: OpenCode `permission` rules deny edits to approval and lock files; the back-translator subagent gets no file access in either agent, so it sees only the formal text it is handed.
3. **Guard hook** (`agents/hooks/pdd_guard.py`, wired as a Claude Code `PreToolUse` hook and an OpenCode `tool.execute.before` plugin): refuses writes to files listed in `approvals.json` or `pdd.lock`, to protected paths, edits that fill in or change a sign-off, and shell commands that record approvals, write the lock, skip git hooks or force-push. It fails closed.
4. **Gates in CI** (`open-pdd check`, `pdd_approve.py verify`): `spec-lock` and the approvals check fail on a change to an approved file that its record does not match; `contract` fails if code states any contract other than the locked one; `escape-hatch` fails on unregistered trust. These are the enforcement. Layers 1 to 3 only make problems show up sooner. CI does not protect the review records themselves: an edit that changes a file and its record in `approvals.json` together passes the approvals check, and the approvals check runs only where a CI job calls it (in this repository, the transition-level job). Approvers run `pdd_approve.py verify` themselves, and `approvals.json` and `pdd.lock` must be protected with code owners and branch protection.

Review records (`approvals.json`, written by `pdd_approve.py`) sit beside the CLI's `pdd.lock`: they say who approved what at R1, R2 and R3, and lock `intent.md` at R1 so requirements cannot drift while they are formalised. People are identified by email: an approval names the approver and the author (the person who directed the agent) as `Name <email>`, and, under a standards profile (or with `"require_independent_approvals": true` in `pdd-agent.json`), is refused, and fails `verify`, when the two look like the same person (the same email, or one name's words all within the other's, so "Taylor" against "Taylor Elley" or `taylor.elley@...` is refused). Under the generic profile a person may approve their own work: the record is marked `self_approved`, and `verify` and `status` report it, so a solo developer can use the workflow without inventing a second reviewer. R1 is refused while `intent.md`'s Open questions section has an item with no `Answered:` line. `pdd_approve.py approve` refuses to run inside a detectable agent session; inside the agent's TUI a person uses `/pdd-approve` instead (section 3.1). Protect both files with code owners and branch protection; keep the approval evidence in the applicant's records system as well.

**Simulated approvals** (`pdd_approve.py approve --simulated`) exist for demos and for testing the workflow. They lock files the same way but are labelled SIMULATED, and `verify` fails on them unless `--allow-simulated` is passed, so they can never pass for evidence on a real crate.


People approve in one of two ways, which make the same records: `open-pdd review` in a terminal, which asks one question at a time ([cli.md](cli.md)), or `/pdd-approve` inside the agent, below.

### 3.1 Approving from inside the agent's TUI

People record their decisions without leaving Claude Code or OpenCode by typing:

```text
/pdd-approve <crate> R1|R2|R3 author="Name <email>"          a review
/pdd-approve <crate> ALL author="Name <email>"                R1, R2 and R3 at once (generic profile, first approval only)
/pdd-approve <crate> R7 author="Name <email>"                 code review of the files no prover checks
/pdd-approve <crate> R2 again author="Name <email>"           a repeat review of unchanged files
/pdd-approve <crate> TCB-nn                                   sign off a trusted-register entry
/pdd-approve <crate> CR-nnn accept|reject [note="..."]        decide a change request
```

Each works in two steps. Typed as above, it records nothing: it prints exactly what would be recorded (files and their SHA-256, the register entry's text, or the change request's diff) and a confirmation code, a hash of that content and of the names. Typed again with `code=<code>`, it records. If anything changed in between, for example the agent edited a file or the proposal, the code no longer matches and nothing is recorded. The approver comes from `git config user.name` and `user.email` unless `approver="Name <email>"` is given. The author you gave last time is remembered in this clone's git configuration (`pdd.author`), shown again, and used when you leave `author=` out. Quote any value with a space or `<`, because the TUI passes the arguments to a shell. Read the output itself (expand the command's output in the TUI, or open the files and `CR-nnn.diff`), not the agent's summary of it.

R7 is different from the others: it locks nothing. It records that a person read the source and test files no prover checks, with the hash of each. If one changes, or one is added, the review is out of date, and `status`, the panels and the receipt say so. `pdd_approve.py verify --require-code-review` fails without a current one.

Recorded in the TUI, R3 (and any review once `pdd.lock` exists) also runs `open-pdd lock`, so the approver's lock step happens in the same act. It refuses to re-lock when a locked file outside the decision no longer matches `pdd.lock`, because re-locking would approve that file silently. A review of files that are already approved is refused unless the word `again` is given (for example R2 after an accepted change to `intent.md` that left the spec unchanged); a file approved only by a simulated record counts as unapproved. Signing off an entry of a register that is already locked records a new R3 approval of `trusted.md` in the same act (only the sign-off line changes) and re-locks. Every record carries `via` (`tui:claude-code`, `tui:opencode`, `guided-review` or `shell`) and the confirmation code, which also covers the note, the signing key and whether the crate has a `pdd.lock`. Records are appended under a lock on the crate directory, which also re-checks that nothing confirmed has changed since the preview. Every file a decision changes is written together with `approvals.json`, in place of the old one (never through a link), and if any of those writes fails, all of them are put back.

Paths in `/pdd-approve` are relative to the project root, where both TUIs run command shell blocks as far as their documentation says. If the TUI's shell has moved to another directory, the block may not find the tool and nothing is recorded.

**How it works.** Both agents let a command contain a shell block that the TUI runs itself, when a person types the command, before the model sees the text: `` !`python3 .../pdd_approve.py tui $ARGUMENTS` ``. The output takes the block's place, and the model is told only to repeat it.

| | Claude Code | OpenCode |
|---|---|---|
| Command | `.claude/skills/pdd-approve/SKILL.md` | `.opencode/commands/pdd-approve.md` |
| Model cannot start it | `disable-model-invocation: true`; the guard also refuses the `Skill` tool call | OpenCode's docs describe no tool that runs a command; `permission.skill` denies `pdd-approve` (OpenCode also loads `.claude/skills`), and the plugin guard refuses it |
| Model's own shell cannot run the tool | guard (`PreToolUse` on `Bash`) refuses `pdd_approve.py tui`, `approve` and importing the module. A permission deny rule cannot be used: Claude Code aborts a skill whose shell block a deny rule matches | `permission.bash` denies `*pdd_approve.py tui*`; command shell blocks run "outside the agent's tool permission flow", so the person's command still works. The plugin guard refuses it too |
| Shell block allowed to run | `allowed-tools: Bash(python3 <tools>/pdd_approve.py tui*)` in the skill. Outside auto mode Claude Code aborts a block that is not allowed; the grant lasts only for that turn | always runs |

**Alternatives considered.** A native permission prompt on a tool call the agent makes (`PreToolUse` returning `ask`, OpenCode `ask`) was rejected as the main route: the agent composes the command and the person only clicks yes, and where hooks do not run (as in some cloud sessions) the call goes straight through. A TTY confirmation is not possible, because neither TUI hands a child process the terminal. Typing the tool command in the TUI's own shell mode (`!` in Claude Code and OpenCode) also works and is the fallback; the slash command is the same act with less typing.

### 3.2 Agents proposing changes to locked files

An agent never edits a locked file. When one must change, it raises a change request (`/pdd-change-request`), drafts the complete new file somewhere it may write, and stages it:

```sh
python3 <tools>/pdd_change.py propose <crate> CR-nnn <file>=<draft> [...] --author "Name <email>"
```

That writes `change-requests/CR-nnn.proposal.json` (each file's current hash, new content and new hash) and `CR-nnn.diff`, and changes nothing else. It refuses a proposal that fills in or changes a sign-off (resetting one to `_pending_` is allowed), touches `approvals.json` or `pdd.lock`, or reaches outside the crate. `pdd_change.py show <crate>` lists proposals and whether each still applies.

The person then types `/pdd-approve <crate> CR-nnn accept`. The preview shows the diff, warns if `CR-nnn.diff` has been altered to differ from the proposal, refuses if any file changed since the proposal was drafted (the agent proposes again), and says which approvals will be recorded. With the code, accepting writes the new content, records the decision and a new approval at the review that owns each changed file (R1 for `intent.md`, R2 for `src/spec.rs` and `open-pdd.toml`, R3 for `trusted.md`), fills the change request's decision row and status, and re-locks. Reviews the change makes stale are not approved implicitly: after a change to `intent.md`, every clause tracing to a changed requirement still needs R2. `reject` records the decision and changes nothing else.

### 3.3 What a TUI approval proves, and its limits

A record made through `/pdd-approve` shows that the approval tool ran in response to input typed in the TUI, as far as the TUI is honest and configured as installed. It is not proof that a person did it:

- The tool runs as the same operating-system user as the agent. An agent that gets round the guard (a text check, which a determined agent can defeat; and in some environments hooks do not run at all) can run `pdd_approve.py tui` itself and write a record that says `via: tui:...`. The rules forbid this, CI still checks every hash, and the record shows in review, but the record alone does not tell the two apart.
- In Claude Code, a person's own message that contains `/pdd-approve` as a separate word lets the model invoke the skill (the guard still refuses it where hooks run). Do not write the command in prose to the agent.
- Names and emails are self-declared unless the record is signed.
- The agent relays the output. It could misreport the preview, which is why the code binds the content and the diff is also in a file the person can open.

**Signed approvals.** For stronger evidence, a record can carry an SSH signature (`ssh-keygen -Y sign`, namespace `open-pdd-approval`) over the whole record: give `sign=<key>` to `/pdd-approve` (or `--sign` to `approve`, or set `PDD_SIGNING_KEY`). `pdd_approve.py verify` checks each signature against the allowed-signers file `pdd/approvers` at the repository root (one `email namespaces="open-pdd-approval" <public key>` line per approver), which the guard protects and which belongs under code owners. A changed or unlisted signature fails the check, and so does a record whose signer is not the approver it names (the signer principal must be the approver's email). A register sign-off also records a hash of its entry: if the entry's text changes while its sign-off stays filled in, `verify` fails until the sign-off is reset to `_pending_` and given again, and a proposal that changes a signed entry without resetting its sign-off is refused. When an accepted proposal leaves a register entry new or changed with its sign-off pending, the decider signs it off in the same act by adding `signoff=TCB-nn` to `/pdd-approve <crate> CR-nnn accept`: the sign-off is recorded first and the new R3 approval covers the signed register, so R3 never precedes the sign-off. Without it the change cannot be accepted.

Signatures are **required** for crates with `profile = "do-278a"`, and for every crate when `pdd-agent.json` sets `"require_signed_approvals": true`: `verify` then fails on any unsigned approval, sign-off or decision (where signing is required and no key is given, git's SSH signing key is used if git is set up for one). Use a key an agent cannot use on its own, ideally a FIDO2 security key (`ed25519-sk`), which needs a physical touch for every signature; a key in an unlocked ssh-agent or a file without a passphrase is usable by any process the person runs, agents included, and adds little. Under DO-278A these records still do not replace the applicant's own records system, independence arrangements or configuration management **[verify against the applicant's plans]**; keep `approvals.json` and `pdd.lock` behind code owners and branch protection, and keep the approval evidence in the applicant's records system as well.

### 3.4 Control panels in the TUI

Both agents also get a control panel: everything a person does with open-pdd, visible and usable without leaving the TUI. The slash commands stay; the panels add to them.

**The core.** `agents/tools/pdd_panel.py` is agent-neutral. `status --json` gives, for every crate in the project: the stage and next step (the `/pdd-status` table in code), R1 to R3 with who approved, when, how (`via`), signed or simulated, locked files that changed, the lock file, requirements and their evidence labels, the trusted register and its sign-offs, change requests and agent proposals (stale or not), the receipt, problems the approvals check found, the last gate run, and the acts a person can take. `run` runs the gates (`pdd_gates.py --json`) and keeps the result in the crate's results directory (`pdd/results/panel-gates.json`, not tracked); `show` gives the text of one item; `receipt` regenerates `receipt.md`; `statusline` prints one line. It records nothing and writes no locked file.

| Control | Claude Code (a mod: `.claude/skills/pdd-panel/`) | OpenCode 2.x | OpenCode 1.x |
|---|---|---|---|
| Open the panel | `/pdd-panel` (the mod's own command, not a skill), or Open on the band | `/pdd-panel` or the command palette: a menu of every item and action; "Open the status panel" in a session | `/pdd-panel` or the command palette: the same menu |
| At a glance | band above the prompt (only while something waits on a person or a gate fails) and a status line entry | sidebar summary per crate | sidebar summary per crate |
| Stage, next step, problems | pane Overview tab | menu, overview dialog, session panel | menu, overview dialog |
| Gates: results and findings; run fast set, mutation, all | pane Gates tab, buttons, toast when done | menu, toast when done | menu, toast when done |
| R1 to R3, lock file | pane Reviews tab; read each review's files | menu and overview | menu and overview |
| Requirements, trusted register | pane Register tab | menu, one dialog per item | menu, one dialog per item |
| Change requests and agent proposals, with the proposal diff | pane Changes tab | menu, one dialog per item | menu, one dialog per item |
| Receipt: state, view, generate | pane Receipt tab | menu | menu |
| Approve R1 to R3, sign off TCB-nn, accept or reject CR-nnn (people only) | Buttons: details form, full preview, then Record | details prompts, full preview, then the person types the code | the same |

The Claude Code panel needs a Claude Code with mods (2.1.3xx); a pane needs a surface that places panes (the terminal, the desktop app, VS Code). `pdd_agents.py install` writes it to `.claude/skills/pdd-panel/`, a folder Claude Code loads plugins from; if your Claude Code does not pick it up, start it with `claude --plugin-dir .claude/skills/pdd-panel` or name that folder in `CLAUDE_CODE_PLUGIN_DIRS`. The OpenCode panel is one file serving both lines: 2.x discovers `.opencode/plugins/pdd-panel/tui.tsx`, 1.x loads it from the `plugin` list the installer adds to `.opencode/tui.json`. It runs the tools with Bun's process API, which OpenCode's TUI plugin docs do not describe; it works in OpenCode 1.19.6 and 2.5.1.

**Approval stays a person's act.** Every approval, sign-off and decision in a panel goes through `pdd_approve.py tui`, exactly as `/pdd-approve` does: first without a code (the preview, shown in full), then with the code that preview printed. So the record is bound to the content the person saw, and nothing new is trusted by CI. Records made from a panel say `via: panel:claude-code` or `panel:opencode`. On top of that:

- The Claude Code mod registers no tool, skill or agent, so the model cannot reach it. The recording run starts only from a press on its Record button, which appears only after a preview printed a code.
- In OpenCode the person must type the preview's code into a prompt. OpenCode's server can start TUI commands over HTTP, which a model with a shell could call; a typed answer is the barrier, and opening the menu alone records nothing. That the HTTP API cannot type into a plugin's dialog is our reading of OpenCode's design, not something we have tested.
- The panel files are locked against agent edits by the default `protected` list (`.claude/skills/pdd-*/**`, `.opencode/plugins/**`, `.opencode/tui.json`): a mod reloads when its files change, so an agent that could edit one could make it record.
- Everything in section 3.3 still applies: the tools run as the same user as the agent, and only signed approvals tie a record to a key the agent cannot use.

**Not covered yet.** A panel does not stream a long gate run; it shows that one is running and the result when it ends. In Claude Code a run from the panel stops after ten minutes, so long mutation runs belong in a shell or CI. Signing with a key that asks for a passphrase does not work from a panel (use ssh-agent or a security key). The Claude Code mod's UI is tested headlessly (`claude plugin test .claude/skills/pdd-panel`); its look in a live terminal, and project-folder loading on a normal install, need a check on a person's machine.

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
- `/pdd-approve` records are as trustworthy as the TUI and the guard that surround them (section 3.3). Signed approvals with a touch-required key are the stronger evidence; DO-278A crates require signatures.
- The end-to-end behaviour of `/pdd-approve` in each TUI (shell block runs for the person's command; model refused) is checked by unit tests of the rendered adapters and the guard, not by driving a live TUI: this repository's cloud sessions do not run project skills' shell blocks. Check it on a developer machine after upgrading either agent.
- An agent with the `--simulated` flag can lock files; the approvals check then fails outside demos, but the CLI's `pdd.lock` does not record that it was simulated. Folding review records into the CLI would close this.
- No LLM is in any gate that earns credit. The back-translator and all agent output are advisory.
