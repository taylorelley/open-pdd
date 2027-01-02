# open-pdd tool operational requirements (draft)

What each open-pdd gate must detect, and what open-pdd must never do. Each
requirement is shown by known-answer cases (`open-pdd qualify`, suite in
`crates/open-pdd/qualification/known-answers.toml`) or, where a real
external tool is needed, by integration tests in `crates/open-pdd/tests/`
run in CI with the pinned tools.

Status: **draft**, written by the open-pdd developers. These requirements
have not been reviewed by a qualified person, and their sufficiency for any
tool qualification level is not claimed **[verify]**.

## General requirements (every gate)

| ID | Requirement | Shown by |
|---|---|---|
| TOR-GEN-01 | A gate reports `fail` (exit 1) when any error finding is raised, and `pass` only when none is. Warnings never change the result. | every known-answer case; `tests/gates.rs` |
| TOR-GEN-02 | open-pdd never writes to a file under `[sources]`, the intent, the register or the lock file during `check` or `receipt`. Mutation runs on a temporary copy of the workspace. (`lock` writes only the lock file; `init` writes only new files.) | `tests/gates.rs` mutation tests; code review of `gates/tools.rs`, `gates/mutate_tested.rs` |
| TOR-GEN-03 | open-pdd makes no network access and calls no AI service. The only external processes it starts are the commands named in the configuration (or their documented defaults) and `git` for `--baseline`. | code review; dependency list in `crates/open-pdd/Cargo.toml` |
| TOR-GEN-04 | The same inputs give the same result and the same committed receipt (no timestamps, no randomness). | `receipt --check` in CI for every example |
| TOR-GEN-05 | An unknown gate name is a usage error (exit 2), never an empty pass. | `tests/kani.rs` (`an_unknown_gate_is_a_usage_error_not_a_pass`) |

## Configuration and profiles

| ID | Requirement | Shown by |
|---|---|---|
| TOR-CFG-01 | A configuration that breaks its standards profile's rules (missing or unknown level, sign-offs not required where the level needs them, unknown profile) is refused before any gate runs (exit 2). | KAT-CFG-01, -02, -03, -05, -06, -07 |
| TOR-CFG-02 | An unknown configuration key is refused, so a typo cannot switch a rule off. | KAT-CFG-04 |
| TOR-CFG-03 | A built-in profile with an unknown key, gate, level, work product or coverage criterion fails the build's tests. | `profile.rs` unit tests |

## spec-lock

| ID | Requirement | Shown by |
|---|---|---|
| TOR-LOCK-01 | Any change to a locked file (one byte) fails the gate and names the file. | KAT-LOCK-01, -02; `tests/gates.rs` |
| TOR-LOCK-02 | A missing lock file, a missing locked file, or (with `--baseline`) a lock file changed or moved since the baseline fails the gate. | KAT-LOCK-03; `tests/gates.rs` |

## trace

| ID | Requirement | Shown by |
|---|---|---|
| TOR-TRACE-01 | A requirement whose label's evidence is missing fails: proved without a bound contract, a lemma with an `ensures`, a spec function a bound contract calls, or (only where the requirement asks for no more) the prover's built-in checks (worked examples alone are not enough); tested without a citing test function that is not ignored, empty or behind a cfg; assumed without a covering register entry. | KAT-TRACE-01, -02, -06, -07, -08, -09, -10; `tests/gates.rs` |
| TOR-TRACE-02 | A requirement with no evidence label, an unknown label, a label the profile level does not allow, or a duplicate ID fails. A trusted-register identifier defined more than once fails, since a sign-off or exclusion naming it would be ambiguous. | KAT-TRACE-03, -05; `tests/gates.rs` |
| TOR-TRACE-03 | Code, tests, register entries or contract bindings that cite an undefined requirement fail. | KAT-TRACE-04; `tests/gates.rs` |

## escape-hatch

| ID | Requirement | Shown by |
|---|---|---|
| TOR-ESC-01 | Every escape hatch of the backend (for Verus: `assume`, `admit`, `axiom`, `uninterp`, `external_body`, `#[verifier::external...]`, `unsafe` and the rest listed in docs/cli.md) without a `TRUSTED:` tag naming a register entry fails. In Verus files an attribute, derive, macro or import not on the allowed list, conditional compilation, and code outside `verus!` are escape hatches too. | KAT-ESC-01, -02, -03, -05 to -11, -22; `tests/gates.rs`, `tests/kani.rs`, `tests/c.rs` |
| TOR-ESC-02 | Unverified source not named in the register fails. | KAT-ESC-04; `tests/gates.rs` |
| TOR-ESC-03 | What is compiled is what was checked. A `#[path]` or `include!`, a locked or core file the module tree does not reach, an inline module that hides one, a cfg on its declaration, a replaced or unpinned `vstd`, Verus switched off in the manifest, or a build script, patch or Cargo configuration not named in the register fails. | KAT-ESC-12 to -21; unit tests in `structure.rs` |

## contract

| ID | Requirement | Shown by |
|---|---|---|
| TOR-CON-01 | A core function callable from outside its module (`pub`, `pub(..)` or a trait method) whose requires or ensures clauses differ from its binding (added, dropped, weakened or reordered meaning), or that has no binding, fails. | KAT-CON-01, -02, -03, -04, -05; `tests/gates.rs`, `tests/kani.rs`, `tests/c.rs` |

## evidence

| ID | Requirement | Shown by |
|---|---|---|
| TOR-EVI-01 | A cited record that is missing, not a regular file, outside the workspace (or the workspace cannot be resolved), or whose SHA-256 differs from the citation fails. | KAT-EVI-01, -02, -03, -05; `tests/kani.rs` |
| TOR-EVI-02 | A citation for an undefined requirement fails. | KAT-EVI-04 |

## design

| ID | Requirement | Shown by |
|---|---|---|
| TOR-DES-01 | The gate fails unless Quint says, in its own words, what each check expects: every named invariant proved and every proof checked (Veil), no violation (TLC), the situation reached (simulator), or a violation where one is expected. Silence, an error, a proof that rests on `sorry`, missing Quint, or kept traces that the design no longer gives all fail. It never passes `--trust-smt`, and never uses a checker server it did not start. | `tests/design.rs`; unit tests in `gates/design.rs`; CI `control-grant` job |
| TOR-DES-02 | `trace` fails when the intent says a protocol design is needed and none is configured, or when a design property does not exist, cites no requirement, or cites an undefined one. A design never counts as proof of the code. | KAT-DES-01, -02; `tests/design.rs` |
| TOR-DES-03 | A design check that could mislead is a configuration error: simulation as evidence that an invariant holds, or Veil without a proof file. | KAT-DES-03; unit tests in `config.rs` |

## verify

| ID | Requirement | Shown by |
|---|---|---|
| TOR-VER-01 | The gate fails when the prover reports any error or undecided goal, or reports no result, even if its command exits 0; when Verus checked nothing; or when the compiler read a source file outside the inventory. | KAT-VER-01, -02, -03; `tests/kani.rs`, `tests/c.rs` (recorded prover output); CI `verify`, `kani`, `c-gates` jobs |

## test

| ID | Requirement | Shown by |
|---|---|---|
| TOR-TEST-01 | The gate fails when the test command fails or reports any failed test, even if it exits 0. Where the output names its tests (`cargo test`), a tested requirement with no citing test that ran and passed fails. | KAT-TEST-01, -02, -03 |

## coverage

| ID | Requirement | Shown by |
|---|---|---|
| TOR-COV-01 | Coverage of the files in scope below any threshold in force fails the gate; at or above passes. Spec files and files outside the crate are not counted. A report with missing or invalid line or region counts fails. An implementation file in scope that the report never mentions (the measured runs never built it) fails unless excluded; Rust modules compiled out of this build (the cfg on the declaration, matched by resolved path, or on every item, is false for the measured build; `feature = ...` is never exempt) and code-free crate roots are exempt; an ordinary declared module is not. A non-regular report path fails unread. | KAT-COV-01, -02, -10, -11, -14, -15, -16, -17, -18, -19, -20, -21, -22; CI on both ring-buffer examples |
| TOR-COV-02 | An exclusion without a register entry fails; an exclusion with one leaves the file out of the figures and is listed in the receipt. An exclusion also covers an in-scope file absent from the report. | KAT-COV-03, -04, -12 |
| TOR-COV-03 | A profile level's coverage criterion is enforced: the metric must be measured and meet the floor, which wins over a lower configured threshold; missing `[coverage]` fails. Statement coverage is measured on regions as well as lines. A required MC/DC metric with no conditions in the report fails unless a register entry named in `mcdc_none_entry` records that none exist. | KAT-COV-05, -06, -07, -08, -09, -13 |

## mutate and mutate-tested

| ID | Requirement | Shown by |
|---|---|---|
| TOR-MUT-01 | `mutate-tested` fails when the tests catch a smaller share of mutants of tested code than the threshold in force. A mutant counts as caught when the tests ran and reported a failure, or when the test run failed with no build diagnostics (the mutant crashed it), reported separately as crashed; never when it broke the build, even if the command then dies by signal. A cargo-mutants timeout counts as caught unless `[mutate.tested] timeouts_caught = false`. A partial cargo-mutants report, or an exit status that does not match the report, fails. | KAT-MUT-01, -02, -03, -04, -05; unit tests in `gates/mutate_tested.rs`; CI on both ring-buffer examples |
| TOR-MUT-02 | `mutate` fails when any planted implementation mutant verifies, when a spec mutant is not rejected by its named lemmas, or when the unmutated code does not verify. | `tests/gates.rs`, `tests/kani.rs`, `tests/c.rs`; CI `verify`, `kani`, `c-gates` jobs |

## receipt

| ID | Requirement | Shown by |
|---|---|---|
| TOR-RCP-01 | `receipt --check` fails when the committed receipt differs from the one the inputs generate. | `tests/gates.rs`; CI `gates` job |
| TOR-RCP-03 | An objective is `met` only when every named gate passed under the current configuration (a result from another configuration is `stale`), every work product exists, and nothing is left `outside`. | `tests/kani.rs` receipt tests |
| TOR-RCP-02 | The receipt shows every requirement with its label and evidence, every register entry with its sign-off status, cited external evidence, coverage exclusions, and the profile's objective matrix for the configured level. | `tests/kani.rs` receipt tests |

## What open-pdd does not check

- The truth of a prover's verdict. Verus, Kani, Frama-C/WP, CBMC, and
  Quint with TLC and Veil are separate tools with their own qualification needs (TCB entries in each
  example; [classification.md](classification.md)).
- Whether the code follows a protocol design. A register entry covers that.
- The content of external evidence records, or whether a coverage tool's
  counts are right.
- Whether a requirement or specification is the right one. That is review
  R1 and R2 by named people.
