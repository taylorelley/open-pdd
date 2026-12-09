# Trusted computing base register

Everything listed here is **assumed, not proved**. Each entry names what is trusted, why it cannot be proved now, the evidence that covers it, and who signed it off. The `escape-hatch` gate of `open-pdd check` fails the build if a source file outside `verus!`, or a Verus escape hatch (`assume`, `admit`, `external_body` and similar), is not registered here. This file is locked (`pdd.lock`): changes need R3 review.

## Code

### TCB-01
- **What:** `src/shell.rs`, the text message reader (`parse_message`, `apply_message`), and `src/lib.rs`, which only declares modules and re-exports.
- **Why trusted:** it uses `str::is_ascii`, `split_whitespace`, `to_ascii_uppercase` and `u8::from_str`, which Verus does not model.
- **Covers requirement:** HO-11
- **Also:** routes events to the verified flight table for the other requirements.
- **Evidence:** `tests/shell.rs` (each message type, whitespace and case, malformed and non-ASCII text, unknown sectors, a scripted exchange).
- **Risk if wrong:** a message is misread as a different event, for example the wrong sector number. The verified core still refuses anything the protocol does not allow, so a misread message can never split control or transfer a flight without an open offer to the accepting sector; the worst case is a permitted protocol step that the sender did not intend.
- **Sign-off:** _pending_

### TCB-05
- **What:** the sender field `by` of every event.
- **Why trusted:** the core proves who is *allowed* to send each event, given the sender named in it. It does not, and cannot, check that the message really came from that sector. Message authentication belongs to the transport, outside this example.
- **Covers requirement:** HO-02, HO-03, HO-05.
- **Evidence:** none in this example. A real system would need authenticated, integrity-protected messages and its own assurance argument.
- **Sign-off:** _pending_

## Tools and environment

### TCB-02
- **What:** the Verus release pinned in `toolchain/verus.env`, with its bundled Z3 and its pinned Rust toolchain.
- **Why trusted:** the verifier is the tool that produces the proof evidence. Under DO-330 it would be a verification tool needing qualification (TQL-5 is our current reading **[verify]**).
- **Evidence:** pinned version and checksum, the mutation check (`open-pdd check --gate mutate` with `mutants.json`, including spec mutants that named safety lemmas must reject), and requirement-based tests of the compiled code (`tests/compiled.rs`).
- **Sign-off:** _pending_

### TCB-03
- **What:** ghost-code erasure and compilation. Verus erases specs and proofs, then rustc compiles what remains. The tests also build the crate with standard stable rustc via Cargo.
- **Why trusted:** proofs are about the source; the shipped binary comes from the compiler (DO-333 property preservation **[verify]**).
- **Evidence:** `tests/compiled.rs` runs against the compiled code, including 200,000 random events checked against the proved properties at run time.
- **Sign-off:** _pending_

### TCB-04
- **What:** the time stamps passed to the core (`now`), which come from the caller's clock.
- **Why trusted:** the core proves it never lets time go backwards for a flight (HO-07) and that the timeout is measured correctly from the stamps it is given (HO-04). It cannot know whether a stamp is the true time. A clock that runs slow would let an offer stay open longer than intended; one that jumps forward would lapse offers early.
- **Covers requirement:** HO-04, HO-07.
- **Evidence:** none in this example. A real system would need a monotonic, monitored time source and its own assurance argument.
- **Sign-off:** _pending_

### TCB-06
- **What:** the `open-pdd` gates (`crates/open-pdd`): spec-lock, trace, escape-hatch, contract and mutate, including the spec-mutant check that maps Verus errors to the named lemmas.
- **Why trusted:** their pass results stand in for manual checks (traceability, unregistered trust, contract binding, and that each safety lemma notices a wrong protocol). Under DO-330 they would be verification tools needing qualification (TQL-5 is our current reading **[verify]**).
- **Evidence:** the tool's own tests (`cargo test -p open-pdd`), including tests that plant each kind of defect and check the gate fails.
- **Sign-off:** _pending_
