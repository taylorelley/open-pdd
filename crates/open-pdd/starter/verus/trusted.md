# Trusted register: __NAME__

Everything listed here is **assumed, not proved**. A person signs each entry off.

### TCB-01
- **What:** `src/shell.rs` (reads the requested value from text) and `src/lib.rs` (module declarations only).
- **Why trusted:** text handling is plain Rust outside `verus!`.
- **Covers requirement:** REQ-04.
- **Evidence:** `tests/compiled.rs`, and a line-by-line review (R7).
- **Risk if wrong:** a wrong request reaches the core, which still limits the step.
- **Sign-off:** _pending_

### TCB-02
- **What:** the Verus release pinned in `verus.env`, with its Z3 and Rust toolchain.
- **Why trusted:** it is what says the proofs hold.
- **Evidence:** pinned version and checksum, the mutation check (`mutants.json`), and tests of the compiled code.
- **Risk if wrong:** a false proof passes.
- **Sign-off:** _pending_
