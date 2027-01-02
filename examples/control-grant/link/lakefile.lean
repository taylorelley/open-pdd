import Lake
open Lake DSL

/-! The design (Quint, through Veil) and the code (Rust, through Aeneas) in one Lean project.

Both libraries must use the same Lean version and agree on shared dependencies. Lean 4.35.0 is the
version that Quint 0.35.1's Lean library uses. Change these pins together, and the ones in
`../pins.env` with them. -/

-- Quint 0.35.1, which brings Veil.
require «quint-lean» from git
  "https://github.com/quint-co/quint" @ "c61f2fe6b42eec930d917571e38c8efed1e55250" / "lean"

-- Aeneas nightly-2026.10.22, which brings Mathlib 4.35.0.
require aeneas from git
  "https://github.com/AeneasVerif/aeneas" @ "f383079cc99f0736362a4a1a882ed7d8e9a9e39c" / "backends/lean"

package «control-grant-link» where

/-- The design and its proofs, from `../design`. Elaborating it runs `quint` (`QUINT_BIN`). -/
lean_lib Design where
  srcDir := "../design"
  roots := #[`grant_proofs]

/-- `ControlGrant` is generated from the Rust code by Aeneas (`../verify.sh link`). `Refinement` is the
proof that it follows the design. -/
@[default_target]
lean_lib Link where
  roots := #[`ControlGrant, `Refinement]
