//! Formal specification for <crate> (review R2 approves this file, then it is locked).
//!
//! Every spec function and clause has a plain-English comment and the
//! requirement ID from `intent.md` it formalises. The `[[contract]]` entries in
//! `open-pdd.toml` bind each public function in `verified.rs` to predicates
//! defined here; the `contract` gate checks the code states exactly those.
//!
//! No implementation and no proof lives here: examples and lemmas are in
//! `spec_proofs.rs`.

use vstd::prelude::*;

verus! {

// ---------------------------------------------------------------------------
// XXX-01: <requirement title>
// ---------------------------------------------------------------------------

/// [XXX-01] <What the right answer is, in English.>
pub open spec fn spec_f(a: u16) -> Option<u16> {
    if a <= 100 {
        Some(a)
    } else {
        None
    }
}

/// [XXX-01] Postcondition of `f`: the result is exactly what the spec says.
/// Bound in open-pdd.toml: `ensures = ["f_post(a, r)"]`.
pub open spec fn f_post(a: u16, r: Option<u16>) -> bool {
    r == spec_f(a)
}

} // verus!
