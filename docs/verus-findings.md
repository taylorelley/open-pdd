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
