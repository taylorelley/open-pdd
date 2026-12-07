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

Filled in from CI: Verus version, result line, mutation check result. See the `verify` workflow run for the pull request.
