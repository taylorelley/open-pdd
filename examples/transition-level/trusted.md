# Trusted computing base register

Everything listed here is **assumed, not proved**. Each entry says what is trusted, why it cannot be proved, how it is checked instead, and who signed it off. The `escape-hatch` gate fails if a source file outside `verus!`, or a Verus escape hatch, is not registered here. Sign-off lines are filled in by people only (review R3).

The rule, limits and formats in this crate are synthetic (see `intent.md`). Every requirement (TLC-01 to TLC-07) is labelled **proved** in `intent.md`. No requirement relies on an entry below as its only evidence. The entries record what the proofs themselves rest on.

## Boundary

- **Verified core**, `src/verified.rs`, inside `verus!`. It has two public functions, each bound to its R2 contract in `open-pdd.toml`:
  - `parse_qnh(s: &[u8]) -> Option<u16>`
  - `transition_level(qnh_text: &[u8], ta: i32) -> Result<u16, TlError>`

  The core is synchronous and has no side effects. It works on bytes and integers only.
- **Trusted shell**, `src/shell.rs`, plain Rust. It has one function, which takes the QNH as typed text (`&str`) and the transition altitude, and returns the core's result for the text's bytes. It does no trimming, parsing, range checking or arithmetic of its own; all of that is in the core.
- **No assumed contracts.** The core uses no `external_body`, `assume_specification`, `assume` or `admit`. It needs no `// TRUSTED:` tags.
- **No crates.io dependencies in the shell.** The only dependency of the crate is `vstd`, which comes with the Verus toolchain (TCB-02).

## Code

### TCB-01
- **What:** `src/shell.rs`, which has one entry point. It takes the QNH form text as `&str` and a transition altitude as `i32`, and returns `verified::transition_level(text.as_bytes(), ta)` unchanged. Also `src/lib.rs`, which only declares modules and re-exports.
- **Why trusted:** it is plain Rust outside `verus!`. It converts `&str` to bytes, which is the step that TCB-05 assumes about.
- **Covers requirement:** TLC-02, TLC-06
- **Also:** carries typed text to the verified core for TLC-01 to TLC-07; it adds no behaviour of its own.
- **Evidence:** line-by-line review (R7) of a file kept to a few lines. Planned `tests/shell.rs`, named by requirement, checks that the shell's result equals the core's result for the same bytes:
  - `tlc01_`: plain, padded (spaces, tabs, mixed), leading zeros;
  - `tlc02_`: empty, padding only, inner space and tab, signs, decimal point and comma, units, five or more digits, newline, carriage return, non-breaking space (U+00A0), full-width digits (U+FF10 to U+FF19), Arabic-Indic digits (U+0660 to U+0669), a combining mark after a digit, and a 1 MB string;
  - `tlc06_`: error order when both inputs are bad;
  - `tlc07_`: `i32::MIN` and `i32::MAX` for the transition altitude.
- **Risk if wrong:** a shell defect could pass the wrong bytes or the wrong altitude to the core, or change its result, giving a wrong transition level or a wrong error. The shell is limited by its size and by the tests comparing it with the core. The core itself only ever returns what its proved contract allows for the bytes it receives.
- **Sign-off:** _pending_

## Tools and environment

### TCB-02
- **What:** the Verus release pinned in `toolchain/verus.env`, with its bundled Z3 and its pinned Rust toolchain, and the `vstd` version pinned in the workspace `Cargo.toml`. `vstd` supplies the arithmetic lemmas the spec uses (`lemma_fundamental_div_mod`, `lemma_mod_pos_bound`, `lemma_mod_multiples_basic`, `lemma_div_is_ordered`). It also supplies the specifications Verus assumes for slice length and indexing, which the core will use.
- **Why trusted:** the verifier produces the proof evidence. Under DO-330 it would be a verification tool needing qualification (TQL-5 is our current reading **[verify]**). `vstd`'s specifications for standard library operations are assumed by Verus, not proved.
- **Evidence:** the pinned version and checksum, the mutation check (`mutants.json`), and requirement-based tests of the compiled code (`tests/compiled.rs`). CI run 2 on the spec reported `vstd` at 2159 verified, 0 errors, as printed in `spec-review.md` section 2.
- **Sign-off:** _pending_

### TCB-03
- **What:** ghost-code erasure and compilation. Verus erases specs and proofs, then rustc compiles what remains. The tests also build the crate with standard stable rustc via Cargo.
- **Why trusted:** proofs are about the source; the shipped binary comes from the compiler (DO-333 property preservation **[verify]**).
- **Evidence:** `tests/compiled.rs` runs against the compiled code. Planned cases:
  - every row of the `intent.md` TLC-05 table;
  - each range limit and the value just outside it;
  - an exhaustive sweep of every QNH from 950 to 1050 hPa against every transition altitude from 1000 to 20000 ft in steps of 1 ft. That is about 1.9 million pairs, checked against an independent plain-Rust test oracle that searches upward in steps of 5 for the lowest level meeting the rule.
- **Sign-off:** _pending_

### TCB-04
- **What:** the `open-pdd` gates (`crates/open-pdd`): spec-lock, trace, escape-hatch, contract and mutate, and the review helpers in `agents/tools/` (`pdd_spec.py`, `pdd_gates.py`, `pdd_approve.py`).
- **Why trusted:** their pass results stand in for manual checks (traceability, unregistered trust, contract binding, approval records). Under DO-330 they would be verification tools needing qualification (TQL-5 is our current reading **[verify]**).
- **Evidence:** the tool's own tests (`cargo test -p open-pdd`), including tests that plant each kind of defect and check the gate fails.
- **Sign-off:** _pending_

## Assumptions

### TCB-05
- **What:** Rust's `&str` holds valid UTF-8, and `str::as_bytes` returns that UTF-8 encoding unchanged. In valid UTF-8, every byte of a non-ASCII character is 0x80 or more, so no part of a non-ASCII character can be an ASCII digit (0x30 to 0x39), space (0x20) or tab (0x09).
- **Why trusted:** it is a guarantee of the Rust language and standard library, not something Verus checks here. The verified core reasons about bytes. The step from "a non-ASCII character" to "bytes the core rejects" relies on this property.
- **Covers requirement:** TLC-02
- **Evidence:** the Rust reference and standard library documentation for `str` and `as_bytes` **[verify]**. The non-ASCII cases in `tests/shell.rs` (TCB-01): NBSP, full-width digits, Arabic-Indic digits and a combining mark, each giving `QnhNotNumber`. The crate contains no `unsafe`, so it cannot create an invalid `&str` itself (the `escape-hatch` gate checks for `unsafe`).
- **Risk if wrong:** a non-ASCII look-alike of a digit or space could be accepted as part of a QNH. This is limited because a caller would have to break the guarantee with its own `unsafe` code (for example `from_utf8_unchecked` on bad data). Even then, the core judges each byte, so only bytes 0x30 to 0x39 can become digits.
- **Sign-off:** _pending_
