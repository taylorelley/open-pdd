# Verus walking skeleton: what worked and what did not

Status: 8 December 2026 (NZDT). Based on one small example (`examples/flight-plan-validator`, synthetic data) verified in CI on GitHub-hosted Ubuntu 24.04. One example is not a general evaluation; treat these as first impressions.

## Set-up

| Item | Value |
|---|---|
| Verus release | `0.2026.11.02.8bf68ee` (binary release, x86-linux), SHA-256 pinned |
| Rust toolchain Verus needs | `1.99.1` (installed by `scripts/setup-verus.sh`) |
| `vstd` from crates.io | `=0.0.0-2026-11-01-0251`, the build matching that release |
| Result | `22 verified, 0 errors` for the example; `vstd` itself `2159 verified, 0 errors` |
| Time | about 50 s for `cargo verus verify` from cold, including `vstd`; under 6 s for the example crate |
| Mutation check | 10 of 10 planted bugs rejected by Verus (about 80 s for the job) |

## What Verus handled well

- **No manual proof hints needed.** All four validators verified with no `assert`, no lemma calls and no trigger tuning. Only one loop invariant was needed (aircraft identification).
- **Byte slices.** `&[u8]` inputs with `s@` (a `Seq<u8>`) in specs, and `s[i]` in code with bounds proved automatically.
- **"Result equals spec" contracts** such as `r == spec_parse_ssr(s@)`, including `Option` and a user enum (`CruisingLevel`). These pin down the whole behaviour and were the reason the mutation check caught every bug.
- **`matches` in `ensures`**, for example `r matches Some(v) ==> v <= 4095`, which reads well in spec review.
- **Constants** used in both spec and code (`ASCII_0`, `MAX_FLIGHT_LEVEL`), so the spec and the code share one definition of each limit.
- **Robustness for free (FPV-05).** Verus proved no overflow, underflow, out-of-bounds access or non-termination without any extra annotation. Mutant M10, which removed a digit check before a subtraction, was caught as a possible underflow.
- **Cargo integration.** `cargo verus verify` worked in a normal workspace with `[package.metadata.verus] verify = true`, and the erased code built and passed tests with ordinary stable rustc (1.97 locally, current stable in CI). That is a small, positive data point for the "build the erased code with another compiler" question in `verifier-choice.md`.

## What it did not handle, or where we chose not to try

- **String handling.** `str::trim`, `is_ascii`, `to_ascii_uppercase` and Unicode in general are not modelled, so text normalisation lives in a trusted shell (`src/shell.rs`, TCB-01) with tests. Expect this pattern for any parsing of free text; the fix is to convert to bytes early and verify the byte-level logic.
- **`format!`, `String`, iterators over text.** Not attempted inside `verus!`.
- **Async and I/O.** Not supported by Verus (known from research); not exercised here.
- **Platforms.** Prebuilt binaries are x86_64 Ubuntu 24.04, macOS and Windows only. Other Linux systems need a source build.
- **Toolchain coupling.** Verus pins its own rustc (1.99.1 for this release), and the crates.io `vstd` version must match the binary release. Upgrading Verus means changing three pinned values together (`toolchain/verus.env` and `vstd` in `Cargo.toml`).
- **No proof certificate.** Verus reports "verified"; there is no proof object to re-check independently. This stays the main DO-333 soundness gap (see `verifier-choice.md` section 3.2).

## Things to watch

- The sandbox this was built in could not download Verus, so all verification ran in GitHub Actions. That is fine for CI but means local agent loops need Verus installed on the developer's machine or a dev container.
- `cargo-verus-mutants` (crates.io, MIT/Apache-2.0) exists and could replace or feed the `mutate` gate of `open-pdd` once evaluated.
- Spec readability: the English comment and the formal clause can drift apart. Spec review must check both, and a reviewer agent that compares them is worth adding.

## Second example: a stateful protocol (sector handover)

Status: 8 December 2026 (NZDT). Based on `examples/sector-handover`, an **illustrative, synthetic** transfer-of-control state machine (not based on any real procedure, no operational data). Same pinned toolchain as above.

| Item | Value |
|---|---|
| Size | about 100 lines of protocol spec, 120 lines of implementation, 8 safety lemmas, a 3-method flight table over `Vec` |
| Result | `29 verified, 0 errors`, about 2 s; the first version verified on its first CI run with no proof changes |
| Mutation check | 13 of 13 code mutants and 7 of 7 protocol (spec) mutants rejected |

### What Verus handled well for stateful logic

- **Single-step safety properties were automatic.** "No transfer without acceptance", "timeouts revert safely", "refused events never change control or open an offer", "offers only by the controller, one at a time" and "every step keeps the state well formed" all verified with empty proof bodies. Z3 case-splits the five event kinds and the protocol branches on its own.
- **"Result equals spec" scales to a state machine.** `step` ensures `r == spec_step(h, e, now)`, a single clause that fixes the whole transition relation. All 13 code mutants were caught through it.
- **Mutable state in a `Vec`.** `FlightTable::step_flight` proves the named flight moves as specified and every other flight is untouched (a frame property), plus the table invariant, with one lemma call and no other hints. `Vec::set` and `push` specs from `vstd` did the work.
- **Encapsulation.** The flight table's `Vec` is private behind a `closed spec` view (`view_flights`), so unverified callers cannot break the table invariant. Under the `open-pdd` gates every spec function lives in the locked `spec.rs`, so the verified core is the child module `spec::verified` (file `src/spec/verified.rs`): Rust privacy lets a child module see its parent's private fields, while the trusted shell and other callers cannot.
- **Robustness for free again.** Mutant M10 (a subtraction of time stamps without checking their order) was caught as a possible underflow.

### Where it needed help, or struggled

- **Properties over whole histories need hand-written induction.** `lemma_history` (control at the end is explained by the most recent accepted transfer, or never moved) took about 25 lines: a recursive spec `run`, explicit `=~=` (extensional equality) assertions to relate `take`/`drop_last` prefixes, an `assert forall ... by`, and `choose` to pick the witness. This is the part a coding agent most needs Verus idioms for, and where a human reviewer needs the most Verus knowledge to follow the proof (though not to read the statement). The loop in `run_events` needed the same two `take`/`drop_last` assertions.
- **The spec is now as big as the code.** For the flight plan validators the spec was much smaller than the code. For a protocol, `spec_step` *is* the protocol, so "code equals spec" mostly moves the risk into the spec. Code mutants cannot notice a wrong protocol. We therefore (a) stated the safety properties as separate lemmas that a reviewer reads instead of `spec_step`, and (b) added **protocol mutants** that plant errors in `spec_step` and must each be rejected inside a named lemma (`spec_mutants` with `expect_fail_in`, now supported by the `mutate` gate of `open-pdd`). Two lemmas (`lemma_offer_rules`, `lemma_reject_cancel_rules`) were added because the first version had no lemma that would have caught protocol mutants S03 and S04.
- **Vacuity is easy to miss.** `lemma_timeout_reverts` assumes an offer has lapsed. Protocol mutant S02 (offers never lapse) made that assumption impossible, so the lemma stayed "verified" while saying nothing. Only `lemma_handover_can_happen`, a concrete reachability check, caught it. A machine that refuses every event satisfies every safety property, so stateful specs need non-vacuity lemmas as standard.
- **No liveness or real time.** Verus proved safety ("nothing bad happens"). It did not prove "something good eventually happens", and the timeout is measured only from the time stamps the caller supplies, at the next event; nothing guarantees an event arrives. The clock and sender identity are trusted (TCB-04, TCB-05). Temporal properties were not attempted here.
- **Single process only.** A real handover is a distributed protocol between two systems with message loss and delay. This example models one authoritative state per flight. Verifying the distributed version (both sides' views, lossy channels) is a much larger job and was not attempted.
- **"Exactly one controller" was cheap because of the data type.** The state holds a single `controller` field, so uniqueness is structural and the real proof obligations are that it is always a known sector and that control never moves early. A design with each sector holding its own view would make uniqueness a genuine cross-component invariant.
- **Preconditions do not bind unverified callers.** A `requires` clause is only checked for verified callers. The public functions therefore take any input and refuse bad values in a specified way, rather than relying on `requires`. An automated code review found one gap: `Handover` has public fields, so a caller could hand `step` a state that was never well formed. `step` now refuses such a state (`InvalidState`). Private fields with getters would be the stricter alternative. The same review found that refused events still move the clock; that is now stated in HO-07 for review rather than changed.
- **Syntax drift.** This Verus release writes the post-state of a `&mut` argument as `final(self)`; older guides use plain `self`. Agents trained on older examples will get this wrong, which argues for the agent instructions to pin the Verus version and show current idioms.
