# Examples

All examples use synthetic data and are illustrative only. None is based on a real procedure, and none has had a safety assessment.

| Example | Language and prover | Profile | What it shows |
|---|---|---|---|
| [`flight-plan-validator`](../examples/flight-plan-validator) | Rust, Verus | not set (generic) | The walking skeleton: the whole workflow in miniature. Findings: [docs/verus-findings.md](verus-findings.md). |
| [`sector-handover`](../examples/sector-handover) | Rust, Verus | not set (generic) | A stateful transfer-of-control state machine. Proves one controlling sector per flight, no transfer without acceptance and safe lapse of unanswered offers, over any history of events. Spec mutants check that the safety lemmas reject a wrong protocol. |
| [`transition-level`](../examples/transition-level) | Rust, Verus | not set (generic) | Built end to end by Claude Code running the `/pdd-*` commands. Its approvals are **simulated** stand-ins, not reviews. |
| [`ring-buffer-kani`](../examples/ring-buffer-kani) | Rust, Kani | `generic` | The Kani backend, and what an honest label looks like: all three requirements are **tested**, not proved, because the harnesses start from a fresh buffer and run fixed sequences. [CR-001](../examples/ring-buffer-kani/change-requests/CR-001.md) explains why. For harnesses that do cover every input, see `init --starter --prover kani`. |
| [`c-ring-buffer`](../examples/c-ring-buffer) | C, Frama-C/WP and CBMC | `generic` | The C backends, run together by `verify.sh`. RB-001 proved by Frama-C/WP (the buffer invariant is required and ensured by every function, so it holds for any buffer that meets it); RB-002 and RB-003 tested. |

To run one, from a clone of this repository:

```sh
cargo install --path crates/open-pdd --locked
open-pdd setup examples/sector-handover        # once: installs the pinned Verus
open-pdd check examples/sector-handover --all
```

`open-pdd check --workspace` runs the gates that need no prover on all of them.
