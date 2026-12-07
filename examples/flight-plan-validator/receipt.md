# Receipt: flight plan field validator

The reviewer reads this instead of the code. Each requirement is either **proved** (Verus checked the spec clause for every input) or **tested** (covered by tests, with the trusted code listed in `trusted.md`).

| Requirement | Summary | Evidence | Where |
|---|---|---|---|
| FPV-01 | SSR code is four octal digits; value is the octal number | proved | `parse_ssr_code` ensures; tests in `tests/compiled.rs` |
| FPV-02 | Emergency codes 7500, 7600, 7700 | proved | `is_emergency_code` ensures |
| FPV-03 | Cruising level `F`/`A` + three digits within limits | proved | `parse_cruising_level` ensures; `lemma_accepted_levels_in_range` |
| FPV-03a | Level zero rejected (derived) | proved | `spec_parse_level` |
| FPV-04 | Aircraft identification shape | proved | `is_valid_aircraft_id` ensures and loop invariant |
| FPV-05 | No panic, overflow or out-of-bounds read | proved | Verus default checks on all of `src/verified.rs` |
| FPV-06 | Whitespace, case and non-ASCII handling of typed text | tested | `tests/shell.rs`; trusted code TCB-01 |

## Trusted items

| TCB | What | Covering evidence | Sign-off |
|---|---|---|---|
| TCB-01 | `src/shell.rs` | `tests/shell.rs` | _pending_ |
| TCB-02 | Verus + Z3 (pinned) | mutation check, compiled tests | _pending_ |
| TCB-03 | Ghost erasure and rustc | `tests/compiled.rs` | _pending_ |

## Verification run

From the `verify` workflow (first green run, 8 December 2026 NZDT). The Verus output for each run is kept as the `verification-record` CI artefact.

| Check | Result |
|---|---|
| Verus | `0.2026.11.02.8bf68ee`, Rust `1.99.1`, release checksum verified |
| `cargo verus verify` | `22 verified, 0 errors` |
| Evidence check | 7 requirements, 3 TCB entries, all traced |
| Tests (erased code, stable rustc) | 12 passed (6 shell, 6 compiled-core) |
| Mutation check | 10 of 10 planted bugs rejected |

A future `pdd receipt` command should generate this section from CI.
