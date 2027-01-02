---
name: pdd-design
description: "open-pdd stage 1d, only when review R1 decided that a protocol design is needed: model how several components work together in Quint, find its mistakes, model check it, prove it for every size with Veil, and keep runs of it for the tests."
argument-hint: "<crate-dir>"
model-invocable: false
---

# Stage 1d: design the protocol between components

Arguments: `$ARGUMENTS` (the crate directory).

**Mode.** This step is written for human mode. In autonomous mode (`pdd_approve.py status <crate>` prints the mode), follow `{{WORKFLOW}}/modes.md` (`TOOLS` in double braces there means `{{TOOLS}}`) wherever it says to ask, wait for or hand over to a person.

## When this step applies

Only when `intent.md` says `Protocol design: needed`. If it says `not needed`, go to `/pdd-spec`. If it says nothing, decide with the test in `{{WORKFLOW}}/steps/01-intent.md` and tell the person; a line in an approved `intent.md` needs a change request.

A contract is about one function. It cannot say "no two sectors ever both have control". The design says that, about all components and the network together. The contracts at stage 2 are then each component's part of it.

## Preconditions

- `intent.md` is approved at R1 and unchanged (`python3 {{TOOLS}}/pdd_approve.py status <crate>`).
- No design file is in `approvals.json` or `pdd.lock`. If one is, use `/pdd-change-request`.
- Quint is installed: `open-pdd --config <crate> doctor --design`. If not, `open-pdd --config <crate> setup --design` installs Quint, TLC and Veil (about 5 GB, so ask first).

## What to produce

- `<crate>/design/<name>.qnt`, following `{{WORKFLOW}}/templates/design.qnt`. If several crates share the protocol, put `design/` beside them, and give each crate that relies on it its own `[design]`.
- `<crate>/design/<name>_proofs.lean`, following `{{WORKFLOW}}/templates/design_proofs.lean`.
- `[design]` in `open-pdd.toml`, with the design files in `[lock] files` (docs/cli.md section 3).
- `tests/traces/`, written by `open-pdd --config <crate> traces`.

## Steps

1. **Model the environment as it is, not as you would like it.** Let messages be lost, delayed, reordered and repeated, and components stop and restart, unless the intent rules it out. The simplest model of a bad network is a set of every message ever sent, from which nothing is removed. Each thing you leave out is an assumption: write it down for stage 3.
2. **One action per step of one component**, small enough to become one function. Give each the `[ID]` it designs.
3. **State each property once**, with a plain-English `///` comment and its `[ID]`: a `val` for "never", a `temporal` for "eventually". A property states a requirement. Never weaken it to make a check pass.
4. **Try to break it first.** Run `quint run` with each invariant before anything slower. If an obvious simpler design fails, keep it as its own file with `expect = "violated"`: it shows the reviewer why the design is not simpler, and that the check can fail.
5. **Show that it can do something.** A design that does nothing satisfies every invariant. Add a `val` for each situation that matters (a hand-over completes, nobody has control for a while) and check it under `observations`.
6. **Model check a small instance** with `method = "tlc"`: small numbers, but at least three of anything there can be many of. "Eventually" usually needs a fairness assumption; also check, with `expect = "violated"`, that the property fails without it, and record the assumption for stage 3.
7. **Prove the invariants for every size** with `method = "veil"`. It needs a stronger, inductive invariant; write the proof in Lean. open-pdd never accepts a proof that trusts an SMT solver or contains `sorry`. If it will not go through after a real effort (about five attempts), say so, keep the TLC check, and say plainly what is then shown: that instance and no larger one. TLC alone is acceptable where the real system is no larger than the instance.
8. **Keep runs for the tests.** Add `[design.traces]` for an instance the size of the real system and run `open-pdd --config <crate> traces`. Stage 6 replays them on the code.
9. **Run the gate:** `python3 {{TOOLS}}/pdd_gates.py <crate> design`. It works before any spec or code exists.

## What it does not show

A checked design says nothing about the code. So a requirement that only the design shows keeps the label *assumed*: a register entry at stage 3 covers the step from design to code, and names what narrows it (the traces, the contracts taken from the design, or a proof, see below). A requirement about one component's part is *proved* by its contract as usual.

For the most critical code only, the step itself can be proved: Aeneas translates the Rust to Lean, where it is proved to follow the design. open-pdd does not run that, so cite its record as `proof-import` evidence (docs/evidence.md). `examples/control-grant/link` in the open-pdd repository does this. It ties Quint, Veil, Aeneas and Mathlib to one Lean version, so suggest it, and do it only if the person agrees.

## Finish

Report the gate's output as printed. Say what is proved for every size, what is checked only for a small instance, each assumption, and anything the model found that changed the design. If a requirement turned out to be impossible or ambiguous, raise a change request. The design files are reviewed at R2 with the spec: `pdd_spec.py decisions` shows each property beside its requirement. Then suggest `/pdd-spec <crate>`.
