# Trusted computing base register

Everything listed here is **assumed, not proved**. Each entry says what is trusted, why it cannot be proved, how it is checked instead, and who signed it off. The `escape-hatch` gate fails if a source file outside `verus!`, or a Verus escape hatch, is not registered here. Sign-off lines are filled in by people only (review R3).

## Code

### TCB-01
- **What:** `src/shell.rs` (<what it does>) and `src/lib.rs` (module declarations and re-exports only).
- **Why trusted:** <for example: uses Rust string handling that Verus does not model>.
- **Covers requirement:** <IDs>.
- **Evidence:** `tests/shell.rs` (<cases>).
- **Risk if wrong:** <what goes wrong, and what limits it>.
- **Sign-off:** _pending_

## Tools and environment

### TCB-02
- **What:** the Verus release pinned in `toolchain/verus.env`, with its bundled Z3 and its pinned Rust toolchain.
- **Why trusted:** the verifier produces the proof evidence. Under DO-330 it would be a verification tool needing qualification (TQL-5 is our current reading **[verify]**).
- **Evidence:** pinned version and checksum, the mutation check (`mutants.json`), and requirement-based tests of the compiled code (`tests/compiled.rs`).
- **Sign-off:** _pending_

### TCB-03
- **What:** ghost-code erasure and compilation. Verus erases specs and proofs, then rustc compiles what remains.
- **Why trusted:** proofs are about the source; the shipped binary comes from the compiler (DO-333 property preservation **[verify]**).
- **Evidence:** `tests/compiled.rs` runs against the compiled code.
- **Sign-off:** _pending_
