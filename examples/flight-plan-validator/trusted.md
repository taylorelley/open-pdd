# Trusted computing base register

Everything listed here is **assumed, not proved**. Each entry names what is trusted, why it cannot be proved now, the evidence that covers it, and who signed it off. `scripts/check_evidence.py` fails the build if a source file outside `verus!`, or a Verus escape hatch (`assume`, `admit`, `external_body` and similar), is not registered here.

## Code

### TCB-01
- **What:** `src/shell.rs`, the text normalisation shell (`normalise`, `check_field`), and `src/lib.rs`, which only declares modules and re-exports.
- **Why trusted:** it uses `str::trim`, `str::is_ascii` and `to_ascii_uppercase`, which Verus does not model.
- **Covers requirement:** FPV-06. Also routes text to the verified functions for FPV-01 to FPV-04.
- **Evidence:** `tests/shell.rs` (whitespace, case folding, non-ASCII look-alikes, empty input, internal spaces).
- **Risk if wrong:** a malformed field passes or a valid one is rejected. The verified core still only ever accepts well-formed ASCII bytes, so the worst case is limited to what reaches it.
- **Sign-off:** _pending_

## Tools and environment

### TCB-02
- **What:** the Verus release pinned in `toolchain/verus.env`, with its bundled Z3 and its pinned Rust toolchain.
- **Why trusted:** the verifier is the tool that produces the proof evidence. Under DO-330 it would be a verification tool needing qualification (TQL-5 is our current reading **[verify]**).
- **Evidence:** pinned version and checksum, the mutation check (`scripts/mutants.sh`), and requirement-based tests of the compiled code (`tests/compiled.rs`).
- **Sign-off:** _pending_

### TCB-03
- **What:** ghost-code erasure and compilation. Verus erases specs and proofs, then rustc compiles what remains. The tests also build the crate with standard stable rustc via Cargo.
- **Why trusted:** proofs are about the source; the shipped binary comes from the compiler (DO-333 property preservation **[verify]**).
- **Evidence:** `tests/compiled.rs` runs against the compiled code, including all 4096 valid SSR codes.
- **Sign-off:** _pending_
