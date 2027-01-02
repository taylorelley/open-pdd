---
name: pdd-boundary
description: "open-pdd stage 3: design the boundary between the verified core and the trusted shell, and draft the trusted-boundary register (trusted.md) for review R3."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 3: design the boundary, draft the trusted register

Arguments: `$ARGUMENTS` (the crate directory).

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

**Prover.** This step is written for Verus. If `[backend] prover` in `open-pdd.toml` is another (`kani`, `frama-c`, `cbmc`), also follow `{{WORKFLOW}}/provers.md`.

## Preconditions

`src/spec.rs` is approved at R2 (`python3 {{TOOLS}}/pdd_approve.py status <crate>`). If not, stop.

## Steps

1. **Draw the line.** Decide which code is the verified core (inside `verus! { ... }`, in `src/verified.rs`) and which is the trusted shell (plain Rust, in `src/shell.rs`). The core is synchronous and side-effect free. Text parsing with Unicode, floating point, I/O, time, network, database and crypto go in the shell. Keep the shell as small as possible: every line of it needs line-by-line review (R7, recorded after the tests) and tests.
2. **Write `trusted.md`** following `{{WORKFLOW}}/templates/trusted.md`. One `### TCB-nn` entry for each of:
   - each shell file, and `src/lib.rs` if it holds more than module declarations;
   - each assumed contract the core relies on (`external_body`, `assume_specification`), stated in Verus syntax and in English;
   - each crates.io dependency the shell uses (COTS under DO-278A);
   - the toolchain: Verus with its Z3, ghost-code erasure and rustc (copy TCB-02 and TCB-03 from the template).
   - with a protocol design (`[design]`): the step from the design to the code, covering each requirement that only the design shows; what the design assumes of the world (its `assume` lines, its fairness, what messages and storage can do, how the components start); and Quint with TLC and Veil, whose own downloads open-pdd does not check.
   Each entry says what is trusted, why it cannot be proved, which requirement it serves, how it is checked instead (test, run-time check, analysis), the risk if it is wrong, and leaves **Sign-off: _pending_**.
3. **Requirements labelled tested** in the spec landscape must each be served by a TCB entry and must have a test plan line in that entry.
4. **Do not write shell or core code yet**, and do not put an assumed contract into code. State each assumed contract in its `trusted.md` entry only, in Verus syntax and in English. It may enter `src/verified.rs` (as `external_body` or `assume_specification`, tagged `// TRUSTED: TCB-nn`) only at stage 4, after review R3 has approved the register and the entry's sign-off is filled in.

## Finish

Tell the person the register is drafted and list each entry with its risk. The next step is **review R3**: a person other than the author confirms each assumption is reasonable and its covering check is adequate (sign-off is not itself verification). They sign off each entry with `/pdd-approve <crate> TCB-nn` typed in the TUI (or fill in the sign-off lines by hand), then record R3 in the TUI by typing `/pdd-approve <crate> R3 author="<Name> <email>"` (it first shows what would be recorded and a confirmation code; typing it again with `code=<code>` records it, locks `trusted.md` and runs `open-pdd lock`), or from their own shell with `python3 {{TOOLS}}/pdd_approve.py approve <crate> --review R3 --approver "<Name> <email>" --author "<Name> <email>" --lock`, so the `spec-lock` gate protects the approved set. Then run `/pdd-prove <crate>`.

You must not fill in sign-offs, run the approve command or run `open-pdd lock` yourself.
