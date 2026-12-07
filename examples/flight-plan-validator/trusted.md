# Trusted computing base register

Everything listed here is **assumed, not proved**. Each entry names what is trusted, why it cannot be proved now, the evidence that covers it, and who signed it off. The `escape-hatch` gate of `open-pdd check` fails the build if a source file outside `verus!`, or a Verus escape hatch (`assume`, `admit`, `external_body` and similar), is not registered here. This file is locked (`pdd.lock`): changes need R3 review.

## Code

### TCB-01
- **What:** `src/shell.rs`, the text normalisation shell (`normalise`, `check_field`), and `src/lib.rs`, which only declares modules and re-exports.
- **Why trusted:** it uses `str::trim`, `str::is_ascii` and `to_ascii_uppercase`, which Verus does not model.
- **Covers requirement:** FPV-06
- **Also:** routes text to the verified functions for the other field requirements.
- **Evidence:** `tests/shell.rs` (whitespace, case folding, non-ASCII look-alikes, empty input, internal spaces).
- **Risk if wrong:** a malformed field passes or a valid one is rejected. The verified core still only ever accepts well-formed ASCII bytes, so the worst case is limited to what reaches it.
- **Sign-off:** _pending_

## Tools and environment

### TCB-02
- **What:** the Verus release pinned in `toolchain/verus.env`, with its bundled Z3 and its pinned Rust toolchain.
- **Why trusted:** the verifier is the tool that produces the proof evidence. Under DO-330 it would be a verification tool needing qualification (TQL-5 is our current reading **[verify]**).
- **Evidence:** pinned version and checksum, the mutation check (`open-pdd check --gate mutate`), and requirement-based tests of the compiled code (`tests/compiled.rs`).
- **Sign-off:** _pending_

### TCB-03
- **What:** ghost-code erasure and compilation. Verus erases specs and proofs, then rustc compiles what remains. The tests also build the crate with standard stable rustc via Cargo.
- **Why trusted:** proofs are about the source; the shipped binary comes from the compiler (DO-333 property preservation **[verify]**).
- **Evidence:** `tests/compiled.rs` runs against the compiled code, including all 4096 valid SSR codes.
- **Sign-off:** _pending_

### TCB-04
- **What:** the `open-pdd` gates (`crates/open-pdd`): spec-lock, trace, escape-hatch, contract and mutate.
- **Why trusted:** their pass results stand in for manual checks (traceability, unregistered trust, contract binding). Under DO-330 they would be verification tools needing qualification (TQL-5 is our current reading **[verify]**).
- **Evidence:** the tool's own tests (`cargo test -p open-pdd`), including tests that plant each kind of defect and check the gate fails.
- **Sign-off:** _pending_
