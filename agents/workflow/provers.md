# Working with a prover other than Verus

The steps are written for Verus. `[backend] prover` in `open-pdd.toml` names the prover of a crate. For `kani`, `frama-c` or `cbmc`, follow the same steps and reviews with the differences below. Everything else holds: the same records, the same locks, the same rules on escape hatches and change requests.

`open-pdd --config <dir> init --starter --name "<name>" --package <name> --prover kani|frama-c` writes a small working project for each. Read it before the first spec: it shows every convention below in use.

| | `verus` | `kani` | `frama-c` | `cbmc` |
|---|---|---|---|---|
| Language | Rust | Rust | C | C |
| Spec file | `src/spec.rs`: `spec fn` | `src/spec.rs`: plain functions returning `bool` | a header: ACSL `predicate` and `logic` | a header, as comments and check functions |
| What is proved | the function's `ensures`, for every input | the harness's assertions, for every `kani::any()` value, up to the loop bounds | the function's ACSL `ensures`, for every input | the harness's assertions, up to the loop bounds |
| Contract entry | clauses in the code | the harness assumes `requires` and asserts `ensures` | clauses in the header and the code | not supported: bind nothing |
| Built-in checks | overflow, bounds, panics, termination | overflow, bounds, panics in what the harness runs | runtime errors, only with `-wp-rte`; unsigned wrap only with `-warn-unsigned-overflow` | as enabled by the flags |
| Examples and satisfiability | `example_` and `sat_` lemmas | tests and harnesses | tests | tests |

## Kani

- **Spec (stage 2).** Write each definition as a plain Rust function with an English comment and its `[ID]`. Use a wider integer type inside it, so the spec itself cannot overflow.
- **Proof (stage 4).** One harness per contract in `src/harnesses.rs`, with `/// Harness: <function>` above it. Take every input from `kani::any()`. Restrict an input only with the contract's own `requires`; any other `kani::assume` narrows what is proved, and the gate reports it.
- **Bounds.** With loops, set `#[kani::unwind(n)]` and say in the register what sizes were covered. A result up to a bound is not a result for every size: state the bound in the requirement or label the requirement *tested*.

## Frama-C (ACSL)

- **Spec (stage 2).** Write predicates and logic functions in the header, over `integer`, each in its own `/*@ ... */` block. Put an ordinary comment with the English and the `[ID]` right before the block. Repeat the contract above the definition in the `.c` file.
- **Proof (stage 4).** Loop invariants, `assigns` and variants go in the `.c` file. Every function needs an `assigns` clause: without one, callers can prove nothing about what stayed the same.
- **Command.** The `verify` command needs `-wp-rte`, or nothing shows the absence of runtime errors.

## CBMC

CBMC checks the assertions in a harness, not ACSL contracts. Use it as a second check, or where Frama-C cannot be used, and label a requirement *proved* only where the harness covers every input. Say the unwinding bound in the register.

## Review

`pdd_spec.py check` and `pdd_spec.py decisions` read all of these. The back-translation (stage 2a) works the same way: give the subagent the formal text without its comments.
