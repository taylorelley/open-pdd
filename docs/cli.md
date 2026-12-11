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

# Or run it in place
cargo run -q -p open-pdd -- --config examples/flight-plan-validator check
```

The tool itself builds with stable Rust. The `verify` and `mutate` gates call Verus, so they need the pinned Verus release on `PATH` (`scripts/setup-verus.sh`). All other gates are plain text checks and run anywhere.

## 2. Usage

```
open-pdd [--config <path>] <command> [options]
```

`--config` (or `-c`) names the crate's `open-pdd.toml`, or a directory that contains one. Default: `./open-pdd.toml`. Every path in the config is relative to the directory the config file is in.

### `open-pdd check`

Runs gates and reports the result.

```
open-pdd check [--gate <name>]... [--all] [--baseline <git-ref>] [--json]
```

| Option | Meaning |
|---|---|
| (none) | Run the static gates: `spec-lock`, `trace`, `escape-hatch`, `contract`. These need no Verus and take well under a second. |
| `--gate <name>` | Run only the named gate. Repeat to run several. |
| `--all` | Run every gate: the static gates, then `verify`, `test` and `mutate`. |
| `--baseline <git-ref>` | Also fail `spec-lock` if the lock file differs from the one at `<git-ref>` (for example the pull request's base branch), or was moved from the path the baseline's own configuration names. Use in CI to flag any change to approved files. |
| `--json` | Print one JSON report on stdout instead of text (format in section 5). |

Gates:

| Gate | What it checks | Needs Verus |
|---|---|---|
| `spec-lock` | Every locked file (spec, intent, register, gate configuration, mutants, toolchain pins) has the SHA-256 recorded in the lock file. With `--baseline`, the lock file itself is unchanged since that ref. | No |
| `trace` | Every requirement in the intent file has an evidence label (`proved`, `tested` or `assumed`) and that evidence exists: *proved* is cited in a verified file, *tested* is cited by a test, *assumed* is covered by a register entry. No code, test or register entry cites an unknown requirement. Every contract binding names a real requirement. | No |
| `escape-hatch` | Every Verus escape hatch (`assume`, `admit`, `external_body`, `external_fn_specification`, `assume_specification`, `#[verifier::external]`, `#[verifier::truncate]`, `unsafe`, and others) in a file containing `verus!` carries a `TRUSTED: <ID>` tag naming a register entry. Every source file outside `verus!` is named in the register. Optionally, every register entry is signed off. | No |
| `contract` | Every `pub fn` (exec) in the core files has a contract binding in the config, and its `requires` and `ensures` clauses are exactly the bound clauses, no more and no fewer. Each bound clause must call a `spec fn` defined in a locked spec file. | No |
| `verify` | Runs the configured Verus command. Passes if it exits 0 and reports `0 errors`. Keeps Verus's output in the results directory. | Yes |
| `test` | Runs the configured test command (default `cargo test -p <package>`). Passes if it exits 0. Records the pass count. | No (stable Rust) |
| `mutate` | Applies each planted bug from the mutants file to a copy of the workspace and runs Verus. Every mutant must be rejected by a verification error. A mutant that verifies means the spec is too weak to notice it. The unmutated baseline must verify first. Also warns about proved requirements with no mutant. | Yes |

Planned gates (from architecture.md, not built yet): `dataflow`, `kani`, `lint`, spec examples and satisfiability checks.

### `open-pdd lock`

```
open-pdd lock
```

Writes the lock file: the SHA-256 of every file listed under `[lock] files`. This is the approver's action after R2 spec review and R3 register sign-off, not the coding agent's. Protect the lock file and the locked files with branch protection and code owners; the `spec-lock` gate with `--baseline` makes any change to them visible in CI.

### `open-pdd receipt`

```
open-pdd receipt [--check] [--with-results] [--out <path>] [--json <path>]
```

| Option | Meaning |
|---|---|
| (none) | Write the receipt to the file named in `[receipt] file`. |
| `--check` | Do not write. Regenerate in memory and fail if the committed receipt differs (it is stale or was edited by hand). |
| `--with-results` | Add a "Verification run" section built from the gate results in the results directory, with tool versions and locked file hashes. Use this in CI for the receipt kept as a build artefact. Without it, the receipt contains only what is reviewed and committed. |
| `--out <path>` | Write to this path instead of the configured one. |
| `--json <path>` | Also write the receipt as JSON. |

The receipt lists every requirement with its evidence label and where the evidence is (bound functions, verified files, tests, register entries), then every register entry with its covering evidence and sign-off status. It contains no timestamps, so the same inputs always give the same receipt.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | All requested gates passed (warnings allowed). For `receipt --check`, the receipt is up to date. |
| 1 | At least one gate failed, or the receipt is stale. |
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

Two optional sections control which prover backend and which domain profile
a crate uses. Both have defaults that keep every configuration written
before them working unchanged (`rust` + `verus`, generic profile):

```toml
[backend]
language = "rust"   # "rust" | "c"
prover = "verus"    # Rust: "verus" | "kani"

[project]
profile = "generic" # "generic" (default) | "do-278a"
```

`profile = "do-278a"` requires `assurance_level` to be set. The DO-278A
support is an optional profile; the default profile is generic.

The C backends (`language = "c"`, `prover = "frama-c"` or `"cbmc"`) verify
C source with ACSL annotations:

- `[sources]` files are `.c`/`.h`; spec files hold the ACSL
  `predicate`/`logic` definitions, core files hold the contracts above
  each definition.
- The `contract` gate compares the ACSL `requires`/`ensures` text of each
  public definition with the `[[contract]]` bindings (whitespace
  normalised). C clauses are ACSL expressions, not calls to spec
  functions, so they are compared as text.
- Escape hatches are inline assembly (`asm`, `__asm__`), tagged
  `TRUSTED: <ID>` like the Rust ones. Frama-C has no ACSL `admit`.
- `prover = "frama-c"` parses the WP statistics block; Frama-C exits 0
  even when goals are unproved, so the gate fails on any unproved goal
  (and the mutate gate's baseline must prove every goal). A mutant is
  caught when WP cannot prove all goals of the mutated code.
- `prover = "cbmc"` parses `VERIFICATION SUCCESSFUL` / `VERIFICATION
  FAILED`. An example combining both checkers through one `[verify]`
  command is `examples/c-ring-buffer` (its `verify.sh`).

Rules:

- `[verify] command`, `[test] command` and `[mutate] command` run with the workspace root as working directory. `[test] command` defaults to `cargo test -p <package>`; `[verify] command` defaults to `cargo verus verify -p <package>`.
- In a `[[contract]]` entry, `requires` and `ensures` list the exact clause text (whitespace is ignored when comparing). Fixing the arguments, not only the predicate name, stops a clause being bound to the right predicate with the wrong inputs. Every clause must call a `spec fn` defined in a `spec` file.
- `require_signoff = true` is what the AL3 profile needs before a verified baseline. The example is AL4 and illustrative, so it leaves sign-offs pending and gets a warning.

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
  "version": "0.1.0",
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

- `status` is `pass` or `fail`, for the whole run and for each gate. Warnings do not fail a gate.
- A gate may add a `data` object with counts (for example `verify` gives `results`, `verus_version`; `test` gives `passed`, `failed`; `mutate` gives `mutants`). Treat its fields as informative; they may grow.
- `severity` is `error` or `warning`. `location` is a path relative to the config directory, optionally with `:line`, or empty.
- Each gate also writes its own object, in the same shape, to `<results dir>/<gate>.json`. `verify` also writes `verify-output.txt`, `test` writes `test-output.txt` and `mutate` lists one entry per mutant (`id`, `req`, `what`, `status`: `caught`, `survived`, `invalid` or, for spec mutants, `missed`) under `data.mutants` in `mutate.json`, and as a plain array in `mutate-mutants.json`. For an implementation mutant that Verus rejected, the entry also has `failed_in` (the functions of the core file its errors fall in), `errors` (each Verus error message with its function) and `contract_failure`: true only if Verus reported `postcondition not satisfied` inside a function bound by a `[[contract]]`. When it is false the mutant still counts as caught, but the gate warns: a private loop invariant, assertion or helper contract rejected it, which does not show that the public specification notices the bug, so a person must review the saved output (`mutate-<id>-output.txt`, kept for every rejected mutant). `mutate-mutants.json` is reset to `[]` at the start of every run, so if the gate stops early (for example on an invalid mutants file, when `mutate.json` has no `data` field) it holds no entries from an earlier run. If the reset itself cannot be written, the gate fails without running any mutant.

Agent adapters should run `open-pdd check --json`, show failing findings to the developer with their locations, and never edit a locked file to make a gate pass. If `contract` or `spec-lock` fails, the right response is a change request, not a code change.

## 6. Limits of this version

- `contract`, `trace` and `escape-hatch` read source text, not Verus's internal view of each function, as architecture.md asks for. They are conservative (they fail on anything they do not recognise), but a determined author could hide a clause with macros. Reading Verus's own output is planned.
- `contract` rejects `spec fn` definitions outside the spec files and any `use` item (including `use{...}` and `use ... as`) that names a locked spec function, so a locked name cannot be redirected through an import the gate can read. Text inside string literals and attributes is ignored. In core files the only glob imports allowed are the spec modules (for example `crate::spec::*`) and `vstd::prelude::*`. Names that come from macros or from dependencies other than `vstd` are not resolved.
- `contract` checks the clauses, not the function signature. A change to parameter types would show up as a compile or proof failure in the shell, not as a contract finding.
- The lock protects files only if the lock file is itself protected (code owners, branch protection) and `--baseline` runs on pull requests.
- No gate runs proofs with several solver seeds yet, and there is no `dataflow`, `kani` or `lint` gate.
