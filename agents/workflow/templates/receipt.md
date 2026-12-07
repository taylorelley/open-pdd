# Receipt: <crate>

The reviewer reads this instead of the proved code. Each requirement is either **proved** (Verus checked its contract for every input meeting the precondition) or **tested** (requirement-based tests, with the code listed in `trusted.md`).

| Requirement | Summary | Evidence | Where |
|---|---|---|---|
| XXX-01 | <one line> | proved | `f` contract (`post_f`); examples in `spec.rs`; `tests/compiled.rs` |
| XXX-02 | <one line> | tested | `tests/shell.rs`; trusted code TCB-01 |

## Trusted items

| TCB | What | Covering evidence | Sign-off |
|---|---|---|---|
| TCB-01 | `src/shell.rs` | `tests/shell.rs` | _pending_ |
| TCB-02 | Verus + Z3 (pinned) | mutation check, compiled tests | _pending_ |
| TCB-03 | Ghost erasure and rustc | `tests/compiled.rs` | _pending_ |

## Approvals

<Output of `pdd_approve.py status`.>

## Gate results

| Gate | Result |
|---|---|
| Verus | <version>, `<N> verified, 0 errors`, run <link or "local"> |
| Contract binding | |
| Approvals (locked files unchanged) | |
| Evidence (traceability, TCB register) | |
| Tests (erased code, stable rustc) | |
| Mutation check | <n of n caught> |

## Still to review by a person (R7)

- <trusted shell files, line counts>
- <registered escape hatches>
- <anything a gate could not run>
