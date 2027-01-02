# Qualification environment (draft)

The environment a known-answer run and a verification run depend on. A
qualification claim holds only for this environment; a change to any line
below needs the known-answer suite run again.

| Item | Where it is pinned | Checked how |
|---|---|---|
| open-pdd source | git commit of this repository | `open-pdd qualify` prints the executable's SHA-256 and the suite's SHA-256 |
| open-pdd dependencies | `Cargo.lock` (`regex`, `serde`, `serde_json`, `sha2`, `toml` and their dependencies) | `cargo build --locked` |
| Rust toolchain that builds open-pdd | CI installs `stable` (`.github/workflows/verify.yml`) | Not pinned yet: pin a version before relying on a qualification run **[verify]** |
| Verus, its Z3 and Rust toolchain | `toolchain/verus.env` (release, SHA-256) | `scripts/setup-verus.sh` checks the SHA-256 |
| Kani and its nightly | `toolchain/kani.env` (release, bundle SHA-256, commit) | CI checks both |
| Frama-C, Alt-Ergo, CBMC | `toolchain/c-tools.env` (versions, CBMC package SHA-256) | CI checks versions and the SHA-256 |
| Quint | `toolchain/quint.env` (version), `toolchain/quint/package-lock.json` (checksum of every package) | `npm ci` checks the checksums. Quint's own downloads (simulator, Apalache with TLC, Veil and its Lean) are fixed by its version but not checked by open-pdd **[verify]** |
| Coverage tools | `toolchain/test-tools.env`: cargo-llvm-cov version (Rust, with rustup's llvm-tools); LLVM major version for clang, llvm-profdata and llvm-cov (C) | `cargo install --locked --version` checks the crate checksum; the C tools come from the runner's packages, so only the major version is pinned **[verify]**. The receipt records the export version and, for Rust, the cargo-llvm-cov version |
| Mutation tool | `toolchain/test-tools.env`: cargo-mutants version | `cargo install --locked --version` |
| Operating system | `ubuntu-24.04` GitHub runner | Runner image version is in each CI log |

Known gaps before a qualification run could be relied on:

- Pin the Rust toolchain that builds open-pdd, and the exact C coverage
  tool packages, in `toolchain/` with checksums, as the provers are.
- Record the runner image version in the verification record.

These follow the FVA issue on a pinned toolchain (taylorelley/FVA#4).
