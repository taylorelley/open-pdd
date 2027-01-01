# Trusted register: __NAME__

Everything listed here is **assumed, not proved**. A person signs each entry off.

### TCB-01
- **What:** the Frama-C and Alt-Ergo releases pinned in `c-tools.env`.
- **Why trusted:** they are what says the proofs hold.
- **Evidence:** pinned versions, the mutation check (`mutants.json`), and the tests.
- **Risk if wrong:** a false proof passes.
- **Sign-off:** _pending_

### TCB-02
- **What:** the C compiler and its flags.
- **Why trusted:** the proofs are about the source; the compiler makes what runs.
- **Evidence:** the tests run the compiled code.
- **Risk if wrong:** the program differs from the proved source.
- **Sign-off:** _pending_
