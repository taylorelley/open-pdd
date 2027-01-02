# The `open-pdd` command line tool

Status: draft interface, December 2026. This is the contract that agent adapters (Claude Code and OpenCode commands) and CI target. Commands, flags, exit codes, file formats and JSON fields listed here are kept stable; anything marked *planned* is not built yet.

`open-pdd` runs the open-pdd verification gates on one crate, records hashes of the approved (locked) files, and writes the receipt. It replaces the earlier `scripts/check_evidence.py` and `scripts/mutants.py`. Where [architecture.md](architecture.md) says `pdd`, it means this tool.

It is deterministic and has no network access or AI in it, so its results can be used as evidence (see architecture.md section 6: the gates are intended to be qualified as verification tools, proposed TQL-5 **[verify]**). Agents call it; they do not replace it.

## 1. Install

```sh
# From a clone of this repository
cargo install --path crates/open-pdd --locked

# Or straight from GitHub
cargo install --git https://github.com/taylorelley/open-pdd open-pdd --locked

# Or, on x86_64 Linux without Rust, unpack the binary from the releases page
# (each published release has one, with its SHA-256)

# Or run it in place
cargo run -q -p open-pdd -- --config examples/flight-plan-validator check
```

The tool itself builds with stable Rust. The `verify` and `mutate` gates call the project's prover at its pinned version. `open-pdd setup` installs it: Verus on x86_64 Linux and macOS, Kani on x86_64 Linux, or Frama-C/WP and CBMC on Ubuntu 24.04. `open-pdd doctor` says what is missing. All other gates are plain text checks and run anywhere.

`crates/open-pdd` is also a Rust library (`open_pdd`, `src/lib.rs`): `open_pdd::check` runs the same gates and returns typed results, for tools that embed open-pdd. The command line interface below is the stable contract.

## 2. Usage

```
open-pdd <command> [<dir>] [options]
```

`<dir>` is the project: the directory that holds its `open-pdd.toml`. Without it, open-pdd uses the project in the current directory or the nearest one above it, up to the root of the git repository, or else the only project below. If it did not use the current directory, it says on stderr which project it used. If there are several, it lists them and stops; it never picks one.

`--config <path>` (or `-c`) does the same as `<dir>`, and may also name the `open-pdd.toml` itself. Scripts and CI should always name the project. Every path in the config is relative to the directory the config file is in.

### `open-pdd status`

```
open-pdd status [<dir>] [--all | --json]
```

Shows how far each project is, what needs fixing, and the exact command to type next:

```
my-crate (my-crate)
  requirements ●   spec ●   trusted register ●   proof ✓   tests ✓   receipt ·
  Next: Read the 4 requirements (intent.md), the spec (src/spec.rs) and the trusted register (trusted.md). If they say what you want, approve them:
        open-pdd lock my-crate
```

Without `<dir>` it shows the project you are in, or every project in the repository. It changes nothing and runs no gate: proof and test results are those of the last `open-pdd check`, and count only if nothing has changed since. It is information for people, not evidence, and always exits 0. It needs Python 3.11 or later.

### `open-pdd setup`

```
open-pdd setup [<dir>] [--prover <prover>] [--design]
```

Runs the project's own setup script for its prover (`scripts/setup-verus.sh`, `setup-kani.sh` or `setup-c-tools.sh`), or writes that script first if the project has none, then runs `doctor`. Downloads are checked against pinned checksums. It is the one command that uses the network. Verus goes into `.verus/` beside the script; every command finds it there, after anything already on `PATH`.

With `[design]` in the configuration, or with `--design` (which installs only this), it also installs Quint, TLC and Veil with `scripts/setup-quint.sh`. That needs node 18 and java 17, and about 5 GB. Quint goes into `.quint/`. npm checks the package checksums, but Quint downloads its simulator, TLC and Veil itself, into `~/.quint`, and open-pdd does not check those.

### `open-pdd check`

Runs gates and reports the result.

```
open-pdd check [<dir> | --workspace] [--gate <name>]... [--all] [--baseline <git-ref>] [--json]
```

| Option | Meaning |
|---|---|
| (none) | Run the static gates: `spec-lock`, `trace`, `escape-hatch`, `contract`, `evidence`. These need no Verus and take well under a second. |
| `--workspace` | Check every project in the git repository, then list them with their results. Fails if any project fails or cannot be read, or if a directory cannot be searched for projects. With `--json`, each report is an entry of `projects`. |
| `--gate <name>` | Run only the named gate. Repeat to run several. |
| `--all` | Run every gate: the static gates, then `design`, `verify`, `test`, `coverage`, `mutate` and `mutate-tested`. |
| `--baseline <git-ref>` | Also fail `spec-lock` if the lock file differs from the one at `<git-ref>` (for example the pull request's base branch), or was moved from the path the baseline's own configuration names. Use in CI to flag any change to approved files. |
| `--json` | Print one JSON report on stdout instead of text (format in section 5). |

Gates:

| Gate | What it checks | Needs Verus |
|---|---|---|
| `spec-lock` | Every locked file (spec, intent, register, gate configuration, mutants, toolchain pins) has the SHA-256 recorded in the lock file. With `--baseline`, the lock file itself is unchanged since that ref. | No |
| `trace` | Every requirement in the intent file has an evidence label (`proved`, `tested` or `assumed`) and that evidence exists. *Proved* needs something the prover checks that cites it: a `[[contract]]`, a lemma with an `ensures`, a definition that a bound contract uses, a proof harness, or, for a requirement that asks for no overflow or panic, the prover's built-in checks. A worked example (`example_`, `sat_`) or a comment elsewhere does not count. *Tested* is cited by a test, *assumed* is covered by a register entry. No code, test or register entry cites an unknown requirement. Every contract binding names a real requirement. | No |
| `escape-hatch` | The files named in the configuration are the ones that are compiled: module declarations, `Cargo.toml` targets, macros and conditional compilation are checked, because code the gates never read could replace code they did. Only attributes and macros known to be safe are allowed in verified code. Every Verus escape hatch (`assume`, `admit`, `external_body`, `external_fn_specification`, `assume_specification`, `#[verifier::external]`, `#[verifier::truncate]`, `unsafe`, and others) in a file containing `verus!` carries a `TRUSTED: <ID>` tag naming a register entry. Every source file outside `verus!` is named in the register. Optionally, every register entry is signed off. | No |
| `contract` | Every `pub fn` (exec) in the core files has a contract binding in the config, and its `requires` and `ensures` clauses are exactly the bound clauses, no more and no fewer. Each bound clause must call a `spec fn` defined in a locked spec file. | No |
| `evidence` | Every external evidence record cited in `[[evidence]]` exists inside the workspace, still has the cited SHA-256, and is cited for a requirement the intent defines. open-pdd does not read the record. See [evidence.md](evidence.md). | No |
| `design` | Only with `[design]`. Runs each check of the protocol design with Quint and passes only if Quint says what the check expects: proved for every size (Veil), no violation in a finite instance (TLC), or a situation reached by random runs. With `[design.traces]`, also makes the traces again and compares them with the kept ones. It works before any code exists. It is about the design, not the code. | No (Quint) |
| `verify` | Runs the configured Verus command. Passes if it exits 0 and reports `0 errors`. Keeps Verus's output in the results directory. | Yes |
| `test` | Runs the configured test command (default `cargo test -p <package>`). Passes if it exits 0. Records the pass count. | No (stable Rust) |
| `coverage` | Runs the coverage command, reads its LLVM coverage JSON export, and checks line, region, branch and MC/DC figures for the files in scope against the thresholds: `[coverage]` values, raised to the profile level's floor. Every exclusion must name a register entry. A source file in scope that the report never mentions (the measured runs never built it) fails unless excluded. Not configured: passes with a warning, unless the profile level sets a coverage criterion. | No (cargo-llvm-cov or clang) |
| `mutate` | Applies each planted bug from the mutants file to a copy of the workspace and runs Verus. Every mutant must be rejected by a verification error. A mutant that verifies means the spec is too weak to notice it. The unmutated baseline must verify first. Also warns about proved requirements with no mutant. | Yes |
| `mutate-tested` | Mutation testing of code whose requirements are labelled **tested**: cargo-mutants (Rust), or the planted mutants for tested requirements run against the `[test] command` (any language). Fails if the share caught is below `[mutate.tested] min_caught` (or the profile level's floor). Lists surviving mutants. Not configured: passes, warning if any requirement is labelled tested. | No |

The table describes the Verus backend, which is the default. Under Kani and the C backends the same gates run with backend-specific rules (section 3): "Needs Verus" then means the project's prover.

In the text report, `WAIT` marks a gate that fails only because a person has not approved anything yet (today only `spec-lock`, before the first approval). It is not a pass: the exit code is 1, and the JSON status is `fail` with `"awaiting_approval": true`. Once the project has been approved, a missing lock file is an ordinary `FAIL`, as it always is with `--baseline`.

If there is no spec and no code yet, `check` says what to write first and exits 1.

Planned gates (from architecture.md, not built yet): `dataflow` and `lint`. Spec examples and satisfiability are checked by `pdd_spec.py check` ([agents.md](agents.md)), not by a gate.

### `open-pdd init` and `open-pdd profiles`

```
open-pdd init [<dir>] [--name <text>] [--package <name>] [--profile <profile>]
              [--assurance-level <AL>] [--prover <prover>] [--starter] [--ci]
open-pdd init [<dir>] --ci [--prover <prover>]
open-pdd profiles
```

`init` starts a project: it writes `open-pdd.toml` (and `intent.md` and `trusted.md` if they do not exist) in `<dir>`, default `.`. It refuses to overwrite an existing `open-pdd.toml`. A name or package that is not given comes from the other, then from the directory's name. It sets `[project] workspace` to the path from the crate to the nearest directory at or above it whose `Cargo.toml` has a `[workspace]` table (`"../.."` for a crate in `crates/<name>`), or `"."` if there is none. The standards profile is chosen here, at project start, and always written into the file, so a project never follows a standard by accident. Without `--profile` it writes `profile = "generic"` and says so. `--prover` is `verus` (default), `kani`, `frama-c` or `cbmc`; the language follows from it. Agent commands that start a project do the same: for a new crate, `/pdd-intent` asks the person which profile applies and calls `init`.

`--starter` writes a small working project instead of stubs: requirements, a spec, proved code, tests, planted bugs, the trusted register, and the pinned prover version with its setup script unless a directory above has them. It passes every gate except `spec-lock`, which needs a person. It overwrites nothing: if any file is in the way, it writes nothing. There is a starter for `verus`, `kani` and `frama-c`.

`--ci` writes `.github/workflows/open-pdd.yml` at the root of the git repository. The workflow finds every `open-pdd.toml`, installs its prover, runs every gate and keeps the receipt. Set `OPEN_PDD_REV` in it to a commit of open-pdd before relying on its result: the gates are part of what the evidence rests on.

### `open-pdd doctor`

```
open-pdd doctor [<dir>] [--prover <prover>] [--design]
```

Lists what the project needs and whether it is there: the prover at its pinned version, the other tools its gates use, the files its configuration names, and the `vstd` version that goes with the pinned Verus. Each problem comes with what to do. It changes nothing. Exit 1 if there is a problem.

`open-pdd profiles` lists the profiles this version implements, with each one's source standard and edition, the profile data's version and verification status, its levels and the coverage criterion per level. See section 3 and [profiles.md](profiles.md).

### `open-pdd explain`

```
open-pdd explain [<gate>]
```

Says what a gate checks, the usual reasons it fails and what to do. Without a gate, lists them all.

### Help, completions and colour

`open-pdd <command> --help` shows that command's options. A mistyped command, option or gate gets one line with a suggestion. `open-pdd completions bash|zsh|fish` prints a completion script.

On a terminal the results are coloured, and a gate that runs other tools shows how long it has been running. Neither happens when the output goes to a file or a pipe. Set `NO_COLOR` to turn colour off.

### `open-pdd cite`

```
open-pdd cite [<dir>] --req <ID> --kind <diff-run|analysis-run|proof-import>
                    --id <record id> --path <record file> --producer <tool>
```

Prints an `[[evidence]]` entry for a run record, with the record's SHA-256 computed, ready to review and add to `open-pdd.toml`. It never writes the configuration (a locked file). See [evidence.md](evidence.md).

### `open-pdd qualify`

```
open-pdd qualify [--out <report.md>] [--json <report.json>]
```

Runs the known-answer suite compiled into this build (`crates/open-pdd/qualification/known-answers.toml`): each case builds a small synthetic crate in a temporary directory, runs one gate, and compares the result with the known answer. Prints (or writes) a report with the executable's and suite's SHA-256 and one row per case, naming the tool operational requirement it shows. Exit 0 only if every case gives its known answer. Draft tool qualification data: see [qualification/](qualification/README.md).

### `open-pdd lock`

```
open-pdd lock [<dir>]
```

Writes the lock file: the SHA-256 of every file listed under `[lock] files`. This is the approver's action after R2 spec review and R3 register sign-off, not the coding agent's. Protect the lock file and the locked files with branch protection and code owners; the `spec-lock` gate with `--baseline` makes any change to them visible in CI.

### `open-pdd traces`

```
open-pdd traces [<dir>]
```

Runs the design at random and writes the runs to the directory in `[design.traces]`, for the tests to replay on the code. The same design, seed and Quint version give the same traces. Commit them: the `design` gate fails when they are out of date. Needs Quint.

### `open-pdd receipt`

```
open-pdd receipt [<dir>] [--check] [--with-results] [--out <path>] [--json <path>]
```

| Option | Meaning |
|---|---|
| (none) | Write the receipt to the file named in `[receipt] file`. This is the evidence **plan**, and says so at the top: what each requirement rests on, not whether it holds. |
| `--check` | Do not write. Regenerate in memory and fail if the committed receipt differs (it is stale or was edited by hand). |
| `--with-results` | Add a "Verification run" section built from the gate results in the results directory, with tool versions and locked file hashes, and say per requirement whether this run showed it. It names the commit and any uncommitted change, and credits no gate result made from other sources. Use this in CI for the receipt kept as a build artefact. Without it, the receipt contains only what is reviewed and committed. |
| `--out <path>` | Write to this path instead of the configured one. |
| `--json <path>` | Also write the receipt as JSON. |

The receipt lists every requirement with its evidence label, the exact statements that were proved for it, and the other evidence (tests, cited external evidence, register entries), then the files no prover checks and whether code review R7 is recorded for them as they are now, then every register entry with its covering evidence and sign-off status, any cited external evidence and coverage exclusions, and, for a profile with objectives, a per-objective matrix: met by which gate or work product, open (with the reason), or not applicable at the project's level. Without `--with-results` an objective shown by gates reads "by gates"; the CI receipt says whether they passed. With `--with-results` it also lists the coverage tool version and tested-code mutants that survived. It contains no timestamps, so the same inputs always give the same receipt.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | All requested gates passed (warnings allowed). For `receipt --check`, the receipt is up to date. |
| 1 | At least one gate failed, or the receipt is stale. Also when every requested gate was skipped as not configured: nothing was checked, so nothing passed. |
| 2 | Usage or configuration error (bad flag, missing or invalid config, unreadable file). |

## 3. Configuration: `open-pdd.toml`

One per verified crate, next to its `Cargo.toml`. It is gate configuration, so it should itself be locked. A complete example is `examples/flight-plan-validator/open-pdd.toml`.

```toml
[project]
name = "Flight plan field validator"   # used in the receipt title
package = "flight-plan-validator"      # cargo package name
workspace = "../.."                    # cargo workspace root
assurance_level = "AL4"                # informative only, shown in the receipt

[requirements]
file = "intent.md"
id_pattern = "[A-Z]{2,}-[0-9]+[a-z]?"  # regex for requirement IDs (default shown)

[register]
file = "trusted.md"
id_pattern = "TCB-[0-9]+"              # regex for register entry IDs (default shown)
require_signoff = false                # true: every entry needs a sign-off

[sources]
src = "src"                            # all .rs here is either verified or registered
spec = ["src/spec.rs"]                 # locked spec files (spec fns, spec lemmas)
core = ["src/verified.rs"]             # verified implementation: contracts are checked
tests = ["tests"]                      # test files or directories

[lock]
file = "pdd.lock"
files = ["open-pdd.toml", "intent.md", "trusted.md", "src/spec.rs",
         "mutants.json", "../../toolchain/verus.env"]

[results]
dir = "pdd/results"                    # gate results (JSON and raw tool output)

[receipt]
file = "receipt.md"

[verify]
command = ["cargo", "verus", "verify", "-p", "flight-plan-validator"]

[test]
command = ["cargo", "test", "-p", "flight-plan-validator"]

[mutate]
file = "mutants.json"
# command defaults to [verify] command

[[contract]]
fn = "parse_ssr_code"
req = "FPV-01"
requires = []
ensures = ["parse_ssr_post(s@, r)", "ssr_result_in_range(r)"]
```

Two optional settings choose the prover backend and the standards profile.
Both have defaults that keep every configuration written before them
working unchanged (`rust` + `verus`, generic profile):

```toml
[backend]
language = "rust"   # "rust" | "c"
prover = "verus"    # Rust: "verus" | "kani"; C: "frama-c" | "cbmc"

[project]
profile = "generic" # standards profile; see below
```

### Standards profiles

A profile names the compliance standard a project is developed against.
It is chosen once, at project start (`open-pdd init --profile`), and is
part of the locked configuration, so changing it later is a locked-file
change that needs review. The gates are the same under every profile; a
profile adds configuration rules, raises floors, and is named in the
receipt with its objective matrix. It can only make rules stricter: it
cannot switch a gate off.

Profiles are data files compiled into open-pdd
(`crates/open-pdd/profiles/<id>.toml`); [profiles.md](profiles.md) gives
the schema, how to add one, and the prioritised list of standards still to
add. `open-pdd profiles` lists them.

| Profile | Use | Rules |
|---|---|---|
| `generic` (default) | Any project with no domain standard. | None beyond the gates. `assurance_level`, if set, is informative. |
| `do-278a` | CNS/ATM ground software under DO-278A. | `assurance_level` must be `AL1` to `AL6`. At `AL1` to `AL3`, `[register] require_signoff` must be `true`, and the `coverage` gate needs MC/DC (AL1), decision (AL2) or statement (AL3) coverage. Signed approvals. |
| `ed-109a` | The EUROCAE twin of DO-278A. | As `do-278a` **[verify]**. |
| `ed-153` | ANS software safety assurance (SWAL 1 to 4). | `assurance_level` must be `SWAL1` to `SWAL4`. At SWAL1 and SWAL2, `require_signoff = true`. No coverage criterion set: choose one from the safety assessment. Signed approvals. |
| `do-178c` | Airborne software (DAL A to E), DO-332 and DO-333 named. | `assurance_level` must be `DAL-A` to `DAL-E`. At DAL-A to DAL-C, `require_signoff = true` and MC/DC (A), decision (B) or statement (C) coverage. Signed approvals. |

A level's coverage criterion means the `coverage` gate must measure that
metric and, unless the profile sets its own floor, reach 100% of it: each
gap is either covered or excluded with a register entry that says why. A
`[coverage]` threshold above the profile floor wins. The metrics map as
follows: `statement` is checked on regions as well as lines (a line counts
as covered when any region on it ran, which alone overstates statement
coverage); `decision` is checked on LLVM branches, which count the true
and false outcome of each condition - usually stricter than decision
coverage, but not identical (for example how `switch` cases are counted)
**[verify]**; `mcdc` on LLVM MC/DC counts. Every statement about
what a standard requires is our reading, marked **[verify]** in the
profile data, and needs checking against the purchased text by someone
competent in software assurance.

Existing `do-278a` crates (AL1 to AL3, and the equivalent levels of the
other signed profiles) should note the gate-set change: `--all` now fails
the `coverage` gate until a `[coverage]` section is configured, where the
previously coded profile had no coverage gate. See the migration note in
[profiles.md](profiles.md).

If `profile` is not set, the generic profile applies, the `trace` gate
warns that no profile was chosen, and the receipt says the default was
used.

### Protocol design

Only for a project with requirements about several components together (`/pdd-design`). `intent.md` says whether one is needed, in a line starting `Protocol design: needed` or `Protocol design: not needed`. With `needed`, `trace` fails until `[design]` exists.

```toml
[[design.check]]
file = "design/grant.qnt"          # may be outside the crate, to share it
main = "grant"                     # the Quint module to check
method = "veil"                    # a proof for every size, checked by Lean
invariants = ["neverTwo"]
proofs = "design/grant_proofs.lean"

[[design.check]]
file = "design/grant.qnt"
main = "grant_3"
method = "tlc"                     # every state of this finite instance
temporal = ["controlReturns"]      # "eventually"; or invariants = [...]

[[design.check]]
file = "design/grant.qnt"
main = "grant_3"
method = "simulate"                # random runs
observations = ["sawReturn"]       # must be reached at least once
# expect = "violated"              # instead: one named property must fail
# seed = 1

[design.traces]
file = "design/grant.qnt"
main = "grant_8"
dir = "tests/traces"               # holds only traces
seed = 1
count = 10
max_steps = 20
```

- Each property needs a `///` comment that cites its requirement (`[ID]`). `trace` checks that, and the receipt lists it.
- A design never makes a requirement *proved*: that label is about the code. Label it *assumed*, with a register entry for the step from design to code.
- Simulation is not accepted as evidence that a property holds. A check with `expect = "violated"` supports no requirement: it shows that the check can fail.
- Veil proofs must rest on Lean's standard axioms. One that contains `sorry` or trusts an SMT solver fails.
- Lock the design files and `toolchain/quint.env`; `trace` warns about a design file that is not locked.

### Coverage, tested-code mutation and external evidence

```toml
[coverage]
# Writes an LLVM coverage JSON export to the path in OPEN_PDD_COVERAGE_REPORT
# (always <results dir>/coverage-llvm.json). Runs in the workspace root.
# Default (Rust): cargo llvm-cov -p <package> --no-default-ignore-filename-regex
#                 --json --summary-only --output-path <that path> [--branch]
command = ["bash", "tests/coverage.sh"]   # required for C
branch = false        # Rust default command: add --branch (nightly only)
min_line = 90.0       # percentages; each optional
min_region = 90.0
min_branch = 90.0
min_mcdc = 90.0
paths = ["src"]       # measured files or directories; default [sources] src
exclude = [{ path = "src/shell.rs", entry = "TCB-01" }]  # entry: a register id
mcdc_none_entry = "TCB-02"   # optional, see below

[mutate.tested]
tool = "cargo-mutants"   # or "planted"
files = ["src/ring.rs"]  # cargo-mutants: files to mutate; default [sources] core
command = []             # cargo-mutants: override the command
min_caught = 0.9         # share of viable mutants the tests must catch
timeouts_caught = true   # cargo-mutants: count timeouts as caught (default true)

[[evidence]]             # one per cited record; see evidence.md
req = "RB-002"
kind = "diff-run"        # diff-run | analysis-run | proof-import
id = "DIFF-0001"
path = "evidence/DIFF-0001.json"
sha256 = "<64 lowercase hex digits>"
producer = "example-diff-tool"
```

- Spec files are never measured. Files outside the crate directory (dependencies, the standard library) are ignored. Each file in the report must carry line and region counts; a missing or invalid count fails the gate. Tool versions the command prints (lines containing " version ") are kept for the receipt.
- Every implementation file under the scope paths (`.rs` or `.c`) must either appear in the report or be excluded with a register entry: a file the measured runs never built is not 0% coverage the figures can absorb, it is unmeasured code the figures would silently omit. Rust files compiled out of this build are exempt when absent - the `#[cfg(...)]` on their module declaration (matched by resolved path) or on every item in the file (for example a `cfg(kani)` harness file) is false for the measured build. Known target predicates are evaluated; a `feature = "..."` predicate is treated as possibly active and is not exempt (exclude the file instead); custom cfgs such as `kani` are not set by a `cargo test`/`llvm-cov` build. Crate roots `lib.rs`/`main.rs` are exempt only when they hold no implementation code beyond declarations. An ordinary declared module is not exempt.
- LLVM counts MC/DC only for decisions with two or more conditions. A report with none cannot show whether the build was instrumented for it (`clang -fcoverage-mcdc`), so where MC/DC is required the gate fails unless `[coverage] mcdc_none_entry` names a register entry recording that a person checked no such decision exists. Rust: branch coverage needs nightly (`cargo llvm-cov --branch`); rustc's MC/DC instrumentation status should be checked before relying on it **[verify]**.
- cargo-mutants: a timeout counts as caught unless `[mutate.tested] timeouts_caught = false`, in which case it stays viable but uncaught; either way timeouts are reported separately. Unviable mutants (that do not build) are left out of the share. The report must be complete (`end_time` set, every planned mutant reported) and the exit status must match it (0 all caught, 2 some missed, 3 some timed out); otherwise the gate fails.
- `planted` uses the implementation mutants in the mutants file whose requirement is labelled tested, so the same planted bugs that the prover must reject are also checked against the tests. A mutant counts as caught if the test command fails and its output reports a failed test (`test result: ... N failed` with N above 0, as cargo test and the C examples print), or if it fails with no failed-test line and no build diagnostics (the mutant crashed the test run, for example a segfault in a C test binary): crashed mutants count as caught and are reported separately. A failure with build diagnostics is unviable, left out of the share and warned about. The build-versus-crash line is drawn from the output text (compiler and linker `error` diagnostics), since the `[test]` command is one opaque command that builds and runs; a harness that prints `error:` after a crash stays unviable, the safe direction.

### Kani backend

With `prover = "kani"`, functions carry no contract clauses; the bound
clauses are the `assert!` arguments of the function's proof harness. A
harness is a function under `[sources] src` whose doc comment has the line
`Harness: <function name>`. The `contract` gate accepts it only if
`cargo kani` would run it and its asserts would run:

- it is in a file the crate compiles, not under `tests/`: the gate
  follows `mod <name>;` declarations from the crate roots (`[lib] path`
  and `[[bin]]` paths in `Cargo.toml`, or `src/lib.rs` and `src/main.rs`)
  and the harness file must be reached that way. A `#[path]` module or
  one declared by a macro is not followed, so a harness there fails the
  gate rather than passing unchecked;
- the harness `fn` carries `#[kani::proof]`, and no `cfg`, `cfg_attr`,
  `test` or `ignore` attribute on it, on an item that encloses it, or as
  an inner `#![...]` attribute of its file hides it (only the plain
  `#[cfg(kani)]` wrapper is allowed). Attributes on other items in the
  file do not matter;
- the `Harness:` tag is a `///` doc comment line directly above the
  harness, not a plain comment or string;
- it calls the bound function, and has no `return`, `process::exit` or
  `abort(` that could end it before the asserts;
- each bound clause is a top-level `assert!` statement of the harness.
  An assert inside a block (`if`, `match`, a loop or a closure) may never
  run, so it does not count, and the gate warns about it;
- each counted assert checks the function: it calls it, or uses a value
  that came from a call to it (its result, a receiver it was called on,
  or a `&mut` argument), traced statement by statement through `let`
  and assignments. An assert over unrelated values fails the gate;
- the harness file imports no macro named `assert`, `assert_eq` or
  `assert_ne`, and glob-imports only from `crate`, `self`, `super` or
  `kani`, so nothing can shadow the standard `assert!`.
  `std::assert!` and `core::assert!` count as `assert!`.

These rules are static checks of the source text, not a Rust compiler.
They close the known ways to make a harness look checked when it is not,
but they are not a proof that every harness runs. A competent reviewer
should still read each harness.

Kani escape hatches: `assume` in any form (including a bare `assume(...)`
through `use kani::*`), `any_where`, `assert_unchecked`,
`kani::unwind`, `kani::stub`, `should_panic`, any `cfg` that mentions
`kani` (code that differs under Kani; the `#[cfg(kani)]` wrapper on a
harness module is exempt), shadowing `assert!` (a local `macro_rules!`,
an import by name or alias, or `#[macro_use]`), `unreachable_unchecked`
and `unsafe`.

The C backends (`language = "c"`, `prover = "frama-c"` or `"cbmc"`) verify
C source with ACSL annotations:

- `[sources]` files are `.c`/`.h`; spec files hold the ACSL
  `predicate`/`logic` definitions, core files hold the contracts above
  each definition.
- The `contract` gate compares the ACSL `requires`/`ensures` text of each
  public definition with the `[[contract]]` bindings (whitespace
  normalised). C clauses are ACSL expressions, not calls to spec
  functions, so they are compared as text.
- Escape hatches, tagged `TRUSTED: <ID>` like the Rust ones: inline
  assembly (`asm`, `__asm__`), ACSL `axiom` and `admit`, CBMC
  `__CPROVER_*` built-ins (such as `__CPROVER_assume`) and `__FRAMAC__`.
  The patterns are also matched against the logical lines the C
  preprocessor sees (backslash-newline joined first, then each comment
  read as one space, even across lines), so a directive or name split
  by a continuation or a comment is still caught.
  Outside the locked spec files, every preprocessor directive except a
  plain local `#include` is an escape hatch too: clauses are compared as
  text, so a `#define` in core code (for example
  `#define rb_invariant(r) 1`) could change what a bound clause means
  without changing its text.
- `prover = "frama-c"` reads WP's `Proved goals: X / Y` line and fails
  unless every goal was proved (`X == Y`, `Y > 0`); Frama-C exits 0 even
  when goals are unproved. The mutate gate's baseline must prove every
  goal. A mutant is caught when WP cannot prove all goals of the mutated
  code; with WP a false goal usually shows as a timeout or unknown, not
  as failed, so those count as caught.
- `prover = "cbmc"` parses `VERIFICATION SUCCESSFUL` / `VERIFICATION
  FAILED`. CBMC checks assertions and runtime errors, not ACSL
  contracts, so under `cbmc` the `contract` gate fails if any
  `[[contract]]` binds requires/ensures clauses or any core function has
  them. Use `frama-c` for contract-bearing code. An example combining
  both checkers through one `[verify]` command is
  `examples/c-ring-buffer` (its `verify.sh`).

Rules:

- `[verify] command`, `[test] command` and `[mutate] command` run with the workspace root as working directory. `[test] command` defaults to `cargo test -p <package>`; `[verify] command` defaults to `cargo verus verify -p <package>`.
- In a `[[contract]]` entry, `requires` and `ensures` list the exact clause text (whitespace is ignored when comparing). Fixing the arguments, not only the predicate name, stops a clause being bound to the right predicate with the wrong inputs. Every clause must call a `spec fn` defined in a `spec` file.
- `require_signoff = true` is what the `do-278a` profile requires at AL1 to AL3 (other profiles: [profiles.md](profiles.md)). The example sets no profile (so the generic default applies, with a warning) and is illustrative, so it leaves sign-offs pending and gets a warning.

## 4. What the crate's files must contain

**Intent file.** Each requirement is a heading (`##` to `####`) that starts with its ID, followed by its text and one evidence line:

```markdown
### FPV-01
SSR code. Accept text that is exactly four characters, each `0` to `7` ...

Evidence: proved
```

The label is `proved`, `tested` or `assumed`. It is part of the reviewed intent (R1), not something the agent sets later.

**Register file.** Each entry is a heading that starts with its ID. The gates read two lines in the entry:

- `**Covers requirement:**` followed by requirement IDs (used by `trace` and the receipt);
- `**Sign-off:**` followed by a name, or `_pending_`.

Any other text in the entry is for people.

**Citations.** Code, specs and tests cite a requirement as `[FPV-01]`. A test function named `fpv01_...` also counts as citing FPV-01. Escape hatches are tagged on the same or previous line: `// TRUSTED: TCB-02`.

**Mutants file.** JSON, as before:

```json
{"file": "src/verified.rs",
 "mutants": [{"id": "M01", "req": "FPV-01", "what": "wrong weight", "from": "d0 * 512", "to": "d0 * 511"}]}
```

`from` must occur exactly once in `file`. The mutated file must not be a spec file.

**Spec mutants (optional).** For a crate whose spec is itself large, such as a state machine whose spec *is* the protocol, code mutants cannot show that the safety properties would notice a wrong spec. A `spec_mutants` list plants errors in a spec file and names the proof functions (safety lemmas) that must reject each one:

```json
"spec_mutants": [{"id": "S01", "req": "HO-03", "what": "protocol lets any sector accept",
  "file": "src/spec.rs", "from": "...", "to": "...",
  "expect_fail_in": ["lemma_no_transfer_without_acceptance"]}]
```

`file` must be a spec file, `from` must occur exactly once in it, and every name in `expect_fail_in` must be a `proof fn` in it. A spec mutant counts as caught only if Verus reports a verification error located inside every named function (located by the file and line Verus prints, mapped to the nearest function header above it). Rejected elsewhere only, it is reported as `missed` and fails the gate. In `mutate-mutants.json` its entry also has `expect_fail_in` and `failed_in`.

## 5. JSON output

`open-pdd check --json` prints:

```json
{
  "tool": "open-pdd",
  "version": "0.2.0",
  "project": "Flight plan field validator",
  "status": "pass",
  "gates": [
    {
      "gate": "trace",
      "status": "pass",
      "summary": "7 requirements: 6 proved, 1 tested, 0 assumed",
      "findings": [
        {"severity": "warning", "location": "trusted.md", "message": "TCB-01: sign-off pending"}
      ]
    }
  ]
}
```

- `status` is `pass` or `fail` for the whole run, and `pass`, `fail` or `skip` for each gate. A gate that is not configured is `skip`: it does not fail the run, and it is never counted as passed. Warnings do not fail a gate.
- A gate may add a `data` object with counts (for example `verify` gives `results`, `verus_version`; `test` gives `passed`, `failed`; `mutate` gives `mutants`). Treat its fields as informative; they may grow. These are stable for this version:
  - `coverage`: `command`, `tool` (`export_version`, `cargo_llvm_cov`), `criterion` (the profile level's, or null), `totals` (`lines`, `regions`, `branches`, `mcdc`, each `count` and `covered`), `thresholds` (each `metric`, `min`, `source`, `measured` in percent or null when not measured, `covered`, `count`, `ok`), `files` (the measured files with their counts) and `excluded` (`file`, `entry`). `coverage-output.txt` keeps the command's output.
  - `mutate-tested`: `tool`, `command`, `caught`, `missed`, `timeout`, `timeouts_caught`, `crashed`, `unviable`, `min_caught`, `min_source` and `survived` (one line per surviving mutant). The `planted` tool also writes `mutate-tested-mutants.json`, whose entries carry status `caught`, `crashed`, `survived` or `unviable`.
  - `evidence`: `cited`, one entry per citation with `req`, `kind`, `id`, `path`, `producer`, `sha256` and `status` (`ok`, `missing`, `outside`, `unreadable` or `changed`).
- `severity` is `error` or `warning`. `location` is a path relative to the config directory, optionally with `:line`, or empty.
- Each gate result carries `config_sha256`, the SHA-256 of the `open-pdd.toml` it ran under. `receipt --with-results` shows a result from another configuration as `stale` and does not credit it.
- Each gate also writes its own object, in the same shape, to `<results dir>/<gate>.json`. `verify` also writes `verify-output.txt`, `test` writes `test-output.txt` and `mutate` lists one entry per mutant (`id`, `req`, `what`, `status`: `caught`, `survived`, `invalid` or, for spec mutants, `missed`) under `data.mutants` in `mutate.json`, and as a plain array in `mutate-mutants.json`. For an implementation mutant that Verus rejected, the entry also has `failed_in` (the functions of the core file its errors fall in), `errors` (each Verus error message with its function) and `contract_failure`: true only if Verus reported `postcondition not satisfied` inside a function bound by a `[[contract]]`. When it is false the mutant still counts as caught, but the gate warns: a private loop invariant, assertion or helper contract rejected it, which does not show that the public specification notices the bug, so a person must review the saved output (`mutate-<id>-output.txt`, kept for every rejected mutant). `mutate-mutants.json` is reset to `[]` at the start of every run, so if the gate stops early (for example on an invalid mutants file, when `mutate.json` has no `data` field) it holds no entries from an earlier run. If the reset itself cannot be written, the gate fails without running any mutant.

Agent adapters should run `open-pdd check --json`, show failing findings to the developer with their locations, and never edit a locked file to make a gate pass. If `contract` or `spec-lock` fails, the right response is a change request, not a code change.

## 6. Limits of this version

- `contract`, `trace` and `escape-hatch` read source text, not Verus's internal view of each function, as architecture.md asks for. They are conservative (they fail on anything they do not recognise), but a determined author could hide a clause with macros. Reading Verus's own output is planned.
- `contract` rejects `spec fn` definitions outside the spec files and any `use` item (including `use{...}` and `use ... as`) that names a locked spec function, so a locked name cannot be redirected through an import the gate can read. Text inside string literals and attributes is ignored. In core files the only glob imports allowed are the spec modules (for example `crate::spec::*`) and `vstd::prelude::*`. Names that come from macros or from dependencies other than `vstd` are not resolved.
- `contract` checks the clauses, not the function signature. A change to parameter types would show up as a compile or proof failure in the shell, not as a contract finding.
- The lock protects files only if the lock file is itself protected (code owners, branch protection) and `--baseline` runs on pull requests.
- No gate runs proofs with several solver seeds yet, and there is no `dataflow` or `lint` gate.
- The `coverage` gate trusts the coverage tool's counts, and `evidence` checks only that a cited record exists and is unchanged, not what it says. Both are inputs to a person's review, not verdicts.
- The `design` gate trusts Quint, TLC, and Veil with Lean. It says nothing about the code, and a person must judge whether the design describes the real components and network.
- The Kani and C checks read source text. They close the bypasses found so far (each has a test in `crates/open-pdd/tests/kani.rs` or `tests/c.rs`), but they do not prove that a harness explores every state a requirement covers. A harness that starts from one fixed state proves the requirement only for that state: label such requirements `tested` unless the harness is symbolic over the whole state.
