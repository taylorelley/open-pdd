# Trusted computing base register

Everything listed here is **assumed, not proved** by open-pdd's gates. Sign-off lines are filled in by people only (review R3).

## Code

### TCB-01
- **What:** `src/shell.rs` (bytes to grants and back, and the last grant sent) and `src/lib.rs` (module declarations only).
- **Why trusted:** it is the boundary with unproved code, and it calls the codec, which Verus does not check.
- **Covers requirement:** CG-08.
- **Evidence:** `tests/shell.rs`, and `tests/replay.rs`, which replays 10 random executions of the design through it.
- **Risk if wrong:** a grant is misread, or a repeated one is sent with other content. The core still refuses old epochs.
- **Sign-off:** _pending_

### TCB-06
- **What:** the crate `control-grant-codec` (`../codec`), which writes and reads the message bytes.
- **Why trusted:** it is proved with Kani, in its own open-pdd project, not with Verus here.
- **Covers requirement:** CG-08.
- **Evidence:** the gates of `../codec`.
- **Risk if wrong:** a grant reaches the wrong sector or carries the wrong epoch.
- **Sign-off:** _pending_

## The system around the code

### TCB-04
- **What:** the caller (a) stores the whole `Node` after every change, before it sends the bytes, and restores it after a restart; (b) starts exactly one sector as `first` and runs each sector number once; (c) connects sectors over a network on which nobody can forge a grant. The check byte finds accidents, not attacks.
- **Why trusted:** it is outside this code.
- **Covers requirement:** CG-01, CG-04.
- **Evidence:** none here. Each part needs its own check in a real system.
- **Risk if wrong:** two sectors have control. A sector that forgets its last epoch accepts an old grant.
- **Sign-off:** _pending_

### TCB-05
- **What:** the sender keeps sending its last grant (`Node::resend`) and the network delivers it in the end. Also the step from the design to the code for CG-05: `../link` covers only CG-01 and CG-04.
- **Why trusted:** it is about the caller and the network.
- **Covers requirement:** CG-05.
- **Evidence:** the `design` gate (`controlReturns`): with this assumption, control always comes back, for 3 sectors and up to 4 handovers; without it, the model checker shows nobody getting control again.
- **Risk if wrong:** nobody has control, for as long as the grant is not delivered.
- **Sign-off:** _pending_

### TCB-07
- **What:** the argument that CG-01 and CG-04 hold for all sectors together: `../design` and `../link`. That trusts Lean's kernel; Charon and Aeneas, which translate `src/verified.rs` to Lean; and that `System` and `RustStep` in `../link/Refinement.lean` describe the real system.
- **Why trusted:** the `design` gate proves `../design`, but that is about the design. open-pdd's gates do not run `../link`, which carries it to the code: they check only that the record of its run is unchanged.
- **Covers requirement:** CG-01, CG-04.
- **Evidence:** `PROOF-0001`, written by `../verify.sh` after Lean accepts the proofs on its three standard axioms. Its final theorems are about the translated Rust code, so they do not rely on Verus.
- **Risk if wrong:** two sectors have control, or none, in a case the argument missed.
- **Sign-off:** _pending_

## Tools and environment

### TCB-02
- **What:** the Verus release pinned in `toolchain/verus.env`, with its bundled Z3 and its pinned Rust toolchain.
- **Why trusted:** the verifier produces the proof evidence.
- **Evidence:** pinned version and checksum, the mutation check (`mutants.json`), and `tests/compiled.rs`. For the same code, `../link` proves what each function returns in Lean, without Verus.
- **Sign-off:** _pending_

### TCB-08
- **What:** Quint as pinned in `toolchain/quint.env`, with its simulator, TLC, and Veil with its Lean.
- **Why trusted:** they give the verdicts of the `design` gate. Quint downloads the last three itself, and open-pdd does not check those downloads.
- **Evidence:** pinned version and package checksums; the two checks in `open-pdd.toml` that must find a violation; and the same two properties checked by both TLC and Veil.
- **Sign-off:** _pending_

### TCB-03
- **What:** ghost-code erasure and compilation. Verus erases specs and proofs, then rustc compiles what remains.
- **Why trusted:** proofs are about the source; the shipped binary comes from the compiler.
- **Evidence:** `tests/compiled.rs` runs against the compiled code.
- **Sign-off:** _pending_
