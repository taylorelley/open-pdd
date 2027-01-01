# Standards profiles

A standards profile names the compliance standard a project is developed
against. It is chosen once, at project start (`open-pdd init --profile`),
and recorded in the locked `open-pdd.toml`. This page describes how
profiles are written as data, what each field does, the profiles that ship
today and the order in which more are planned.

**Licensing.** Standards text is copyrighted. A profile holds objective
identifiers, our own one-line summaries, rules open-pdd applies and links.
It never reproduces clauses or tables. Every statement about what a
standard requires is our reading, marked **[verify]** until someone
competent in software assurance has checked it against the purchased text.

**Safety.** A profile helps organise evidence. It does not make a project
compliant, and its objective matrix is a draft. Before any of it is relied
on in a safety assessment or as assurance evidence, a competent person
reviews and approves it under the applicant's own processes.

## 1. Rules for every profile

- **Profiles are data.** Each is a TOML file in `crates/open-pdd/profiles/`,
  compiled into the open-pdd binary. Adding a standard means adding a file
  and one line to `SOURCES` in `crates/open-pdd/src/profile.rs`; no gate
  code changes. Compiling them in keeps the gates offline and means the
  profile in force is fixed by the open-pdd version, so a tool qualification
  of that version covers its profiles.
- **Stricter only.** A profile can add configuration rules, raise floors
  and name things in the receipt. It cannot switch a gate off or lower a
  project's own thresholds.
- **Strict schema.** An unknown key, an unknown gate, level or work product
  name, or a coverage criterion that is not one of `none`, `statement`,
  `decision`, `mcdc` fails the build's unit tests, so a typo cannot quietly
  weaken a rule.
- **Versioned.** `version` is the profile data's own version. Bump it when a
  rule or objective changes. The receipt prints it with the verification
  status.

## 2. Schema

```toml
[profile]
id = "do-178c"                 # the name used in [project] profile
version = 1                    # profile data version
title = "DO-178C (airborne software) ..."
summary = "One line for `open-pdd profiles`."
standard = "RTCA DO-178C, ..." # source document
edition = "2011"
status = "draft: our reading, not yet checked against the purchased text [verify]"
level_name = "software level"  # what the standard calls its levels
level_required = true          # [project] assurance_level must be one of the levels
signed_approvals = true        # review records must be SSH-signed (pdd_approve.py)
tool_qualification = "do-330"  # scheme, see qualification/classification.md
links = ["https://..."]

[[level]]                      # most stringent first
id = "DAL-A"
summary = "..."
require_signoff = true         # [register] require_signoff must be true
coverage = "mcdc"              # none | statement | decision | mcdc
min_line = 100.0               # optional floors, percent
min_region = 100.0
min_branch = 100.0
min_mcdc = 100.0
min_mutants_caught = 0.9       # optional floor for the mutate-tested gate (0 to 1)
labels = ["proved", "tested"]  # evidence labels allowed; empty means all three
independent_reviews = ["R1", "R2", "R3"]   # informative

[[objective]]
id = "A-7.5"                   # the standard's identifier, or our own grouping
summary = "Our one-line summary"
levels = ["DAL-A"]             # where it applies; empty means every level
gates = ["coverage"]           # gates whose passing result shows it
work_products = ["spec"]       # requirements | register | spec | lock | receipt | approvals
outside = "who covers what open-pdd does not"
```

What each level field does:

| Field | Effect |
|---|---|
| `require_signoff` | Loading the configuration fails unless `[register] require_signoff = true`. `open-pdd init` writes it for that level. |
| `coverage` | The `coverage` gate must measure that metric (`statement`: regions and lines - a line counts as covered when any region on it ran, which alone would overstate statement coverage; `decision`: branches; `mcdc`: MC/DC), and needs 100% of it unless a `min_*` floor is set. A `[coverage]` threshold above the floor wins. If `[coverage]` is missing, the gate fails. LLVM branch coverage counts the true and false outcome of each condition, which is usually stricter than decision coverage but not identical (for example how `switch` cases are counted) **[verify]**. |
| `min_*` | Floors for the `coverage` gate. |
| `min_mutants_caught` | Floor for the `mutate-tested` gate's share caught. |
| `labels` | The `trace` gate fails a requirement whose evidence label is not listed. |
| `independent_reviews` | Printed in the receipt. A profile that lists independent reviews at any level makes `pdd_approve.py` refuse an approver who is the author, at every level of that profile. Under `generic` a person may approve their own work; the record is marked `self_approved` and `verify` reports it. `pdd-agent.json` can require independence for every crate with `"require_independent_approvals": true`. |

`signed_approvals` is enforced by `agents/tools/pdd_approve.py`, which keeps
its own list (`SIGNED_PROFILES`); a test fails if that list and the profile
files differ. Independence is enforced the same way, from `INDEPENDENT_PROFILES`
(the profiles that list `independent_reviews` at any level).

A crate whose existing approvals were recorded unsigned cannot switch to a
signed profile by change request: the approvals check would reject every
unsigned record in force, and re-approving cannot clear them because records
only append. The proposal is refused before anything is applied. The
migration is to keep the old `approvals.json` in git history, start a fresh
one, re-record the signed approvals and register sign-offs in it, and propose
the profile switch again. Crates that start with a signed profile keep the
full enforcement.

**Behaviour change for existing `do-278a` crates.** Before profiles were
data, the coded `do-278a` rules set no coverage gate, so `--all` passed with
no `[coverage]` section. At AL1 to AL3 (and the equivalent levels of the
other signed profiles) `--all` now fails the `coverage` gate until a
`[coverage]` section is configured: Rust needs none beyond the section
itself (the default command is `cargo llvm-cov`), C needs a `command` that
writes the LLVM export. The profile's other coded rules are unchanged; this
is a gate-set change to plan for at upgrade, not a silent pass.

## 3. The objective matrix

For a profile with objectives, the receipt prints one row per objective:

| Status | Meaning |
|---|---|
| `met` | Every named work product exists, the objective has no `outside` part, and, in the CI receipt, every named gate passed under the current configuration. |
| `by gates` | Committed receipt only: the objective is shown entirely by gates whose results are in the CI receipt (`open-pdd receipt --with-results`). |
| `open` | A named gate failed, did not run, was not configured, or ran under another configuration (`stale`); a work product is missing; or part of the objective is outside open-pdd (the reason says who covers it). An objective with an `outside` part is never `met` by the receipt. |
| `n/a` | The objective does not apply at the project's level. |

"Met" means only that the named gates passed or work products exist. A
competent person still reviews the evidence behind each objective.

## 4. Profiles in this version

| Profile | Levels | Status |
|---|---|---|
| `generic` (default) | none | open-pdd's own rules |
| `do-278a` | AL1 to AL6 | draft [verify] |
| `ed-109a` | AL1 to AL6, as `do-278a` | draft [verify] |
| `ed-153` | SWAL1 to SWAL4 | draft [verify]; objective identifiers are open-pdd's own grouping |
| `do-178c` | DAL-A to DAL-E | draft [verify]; DO-332 and DO-333 named, their extra objectives not yet modelled |

Points that most need checking against the standards **[verify]**:

- DO-278A AL4: the profile sets no structural coverage floor.
- ED-153: the profile sets no coverage criterion per SWAL; a project sets
  one from its safety assessment. Sign-offs are required at SWAL1 and SWAL2.
- Objective numbers and their applicability per level in all three
  aviation profiles.
- `signed_approvals` is set for every non-generic profile. The original
  decision covered `do-278a`; extending it to the others is a choice to
  confirm.

## 5. Candidate profiles, in suggested order

From the open-pdd issue on standards profiles. Dates and editions are to be
checked **[verify]**.

| Priority | Profile | Domain | Why |
|---|---|---|---|
| 1 | `ed-109a` (done) | CNS/ATM ground software | EUROCAE twin of DO-278A |
| 1 | `ed-153` (done) | ANS software safety assurance (SWAL 1 to 4) | Used by European ANSPs; EASA guidance under Regulation (EU) 2017/373 relates SWAL allocation to it |
| 2 | `do-178c` (done) | Airborne software (DAL A to E) | Closest sibling of DO-278A; DO-332 and DO-333 supplements |
| 2 | `iec-61508-3` | Generic functional safety (SIL 1 to 4) | Base standard for many sector standards; target edition 2, track edition 3 |
| 3 | `en-50716` | Railway software (BI, SIL 0 to 4) | Replaced EN 50128 and EN 50657; requires tool classification |
| 3 | `iso-26262-6` | Automotive software (ASIL A to D) | Large Rust safety community; target the 2018 edition first |
| 4 | `iec-62304` | Medical device software (class A to C) | Lighter on coverage, heavier on process and risk links |
| 4 | `ecss-e-st-40c` / `ecss-q-st-80c` | Space software (criticality A to D) | Explicit formal methods and coverage expectations |
| 4 | `nasa-npr-7150.2` | NASA software classes | Software class drives the rigour |

To add one: copy the closest existing file, change `id`, the levels and
objectives, keep every statement marked **[verify]**, add it to `SOURCES`,
add a known-answer case to `crates/open-pdd/qualification/known-answers.toml`
for its level rules, and run `cargo test -p open-pdd`.
