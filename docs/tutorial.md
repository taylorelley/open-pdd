# Tutorial: from the starter to your own rule

You will change what a small program must do, watch the proof of the old code fail, fix the code, and approve the result. Everything here was run with the starter as `open-pdd init --starter` writes it. Allow half an hour, most of it the prover building its library the first time.

You need Rust, Python 3.11 or later, and Linux (x86_64) or macOS. The [glossary](glossary.md) explains any word that is new.

## 1. Start

In a git repository:

```sh
open-pdd init my-crate --starter
open-pdd setup my-crate
open-pdd check my-crate --all
```

The last lines say what you have:

```
  PASS  verify        5 verified, 0 errors (my-crate)
  PASS  test          4 passed, 0 failed
  PASS  mutate        4 of 4 mutants rejected: 3 by a bound contract, 1 by the built-in check its requirement rests on

Result: WAITING for a person's approval (spec-lock). Nothing else failed, but this is not a pass.
```

The starter moves a setting towards a requested value, by no more than a fixed step at a time. `verify` proved that for every input. `mutate` planted four bugs, and the prover noticed each one, so the spec is not too weak to matter.

## 2. Decide on a new rule

Suppose lowering the setting is always safe. Then only rises need a limit.

Say so in `my-crate/intent.md`, in the request and in the first two requirements:

```markdown
**INT-01.** The request:
> "Raise a setting gradually, never by more than a fixed step at a time. Lowering it is always safe, so do that at once."

### REQ-01
When the requested value is below the current value, or above it by no more than the step limit, the next value is the requested value.

### REQ-02
When the requested value is above the current value by more than the step limit, the next value is the current value plus the step limit.
```

Keep each requirement's `Traces to:` and `Evidence:` lines.

## 3. Say it formally

In `my-crate/src/spec.rs`, delete `distance`, and replace `spec_next`:

```rust
/// [REQ-01] [REQ-02] The right answer: the requested value, unless that is a
/// rise of more than `max_step`; then the current value plus `max_step`.
pub open spec fn spec_next(current: int, requested: int, max_step: int) -> int {
    if requested <= current + max_step {
        requested
    } else {
        current + max_step
    }
}
```

This is the whole rule. `int` is a mathematical whole number, so nothing overflows here. `[REQ-01]` ties the definition to the requirement, and the gates check those links.

`my-crate/src/spec_proofs.rs` holds examples and properties that the prover checks against the spec. Two of them describe the old rule. Change the lemma and the second example:

```rust
/// [REQ-02] No rise is longer than `max_step`, and none goes past the
/// requested value.
proof fn lemma_never_too_far(current: u32, requested: u32, max_step: u32)
    ensures
        spec_next(current as int, requested as int, max_step as int) <= current + max_step,
        spec_next(current as int, requested as int, max_step as int) <= requested,
{
}

/// [REQ-02] Example: a rise of 11 with a limit of 10 takes only 10; a fall is not limited.
proof fn example_req02_just_over_the_limit()
    ensures
        spec_next(100, 111, 10) == 110,
        spec_next(100, 89, 10) == 89,
{
}
```

## 4. Watch the old code fail

```sh
open-pdd check my-crate --gate verify --gate test
```

```
  FAIL  verify        4 verified, 1 errors (my-crate)
        error: src/verified.rs:15: postcondition not satisfied

  PASS  test          4 passed, 0 failed
```

Look at the second line. The tests still pass, because they test the old behaviour. The prover compared the code with what you now want, and it does not match.

## 5. Fix the code

In `my-crate/src/verified.rs`, replace the body of `next_value`:

```rust
    if requested <= current || requested - current <= max_step {
        requested
    } else {
        current + max_step
    }
```

The order matters: the subtraction is safe only because the first half has ruled out `requested < current`. Without it the prover reports a possible underflow.

Two tests in `my-crate/tests/compiled.rs` expect the old behaviour. Lowering is now immediate:

```rust
    assert_eq!(next_value(100, 0, 10), 0);          // in req02_...
    assert_eq!(next_value(u32::MAX, 0, 1), 0);      // in req03_...
```

And `my-crate/mutants.json` plants bugs by replacing text in the code, which has changed:

```json
{
  "file": "src/verified.rs",
  "mutants": [
    {"id": "M01", "req": "REQ-01", "what": "a small rise is refused",
     "from": "current <= max_step", "to": "current < max_step / 2"},
    {"id": "M02", "req": "REQ-02", "what": "jumps straight to a far request",
     "from": "current + max_step", "to": "requested"},
    {"id": "M03", "req": "REQ-03", "what": "subtracts without checking, which can overflow",
     "from": "requested <= current || ", "to": ""}
  ]
}
```

Run everything again:

```sh
open-pdd check my-crate --all
```

```
  PASS  verify        5 verified, 0 errors (my-crate)
  PASS  test          4 passed, 0 failed
  PASS  mutate        3 of 3 mutants rejected: 2 by a bound contract, 1 by the built-in check its requirement rests on

Result: WAITING for a person's approval (spec-lock). Nothing else failed, but this is not a pass.
```

## 6. Approve it

Only a person can do this step.

```sh
open-pdd review my-crate
```

It shows each requirement beside its formal text and asks whether both are right, then asks about each thing that is trusted without proof. At the end it records your approval and locks the files. If you answer no, it records nothing and prints your reasons, ready to give to an agent.

Then write the receipt, and commit:

```sh
open-pdd receipt my-crate
git add my-crate && git commit -m "Limit rises only"
```

## 7. What the lock is for

Change a number in `my-crate/src/spec.rs` and run `open-pdd check my-crate`:

```
  FAIL  spec-lock     8 of 9 locked files match pdd.lock
        error: src/spec.rs: changed since it was locked: this needs a change request and re-review, not a code change
```

That is what happens when anyone, including a coding agent, changes what you approved. Undo your edit. To change the rule for real, raise a change request and accept it in `open-pdd review`.

## Next

- **Let an agent do steps 2 to 5.** `open-pdd agents install`, then `/pdd-quick my-crate <what you want>` in Claude Code or OpenCode. You still do step 6.
- **Run it in CI.** `open-pdd init --ci` writes a GitHub Actions workflow.
- **Something failed?** `open-pdd explain <gate>`. Lost? `open-pdd status`.
- [The workflow in full](workflow.md), and [more examples](examples.md).
