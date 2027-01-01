# Trusted register: __NAME__

Everything listed here is **assumed, not proved**. A person signs each entry off.

### TCB-01
- **What:** the Kani release pinned in `kani.env`, with its solver and Rust toolchain.
- **Why trusted:** it is what says the proofs hold.
- **Evidence:** pinned version and checksum, the mutation check (`mutants.json`), and the tests.
- **Risk if wrong:** a false proof passes.
- **Sign-off:** _pending_
