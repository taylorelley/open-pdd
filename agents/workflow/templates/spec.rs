//! Formal specification for <crate> (review R2 approves this file, then it is locked).
//!
//! Every spec function and clause has a plain-English comment and the
//! requirement ID from `intent.md` it formalises. The `[[contract]]` entries in
//! `open-pdd.toml` bind each public function in `verified.rs` to predicates
//! defined here; the `contract` gate checks the code states exactly those.
//!
//! No implementation lives here.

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

// ---------------------------------------------------------------------------
// Spec examples (written from the requirements, not from any code)
// ---------------------------------------------------------------------------

/// [XXX-01] Example: the upper limit is accepted.
proof fn example_xxx01_upper_limit()
    ensures
        spec_f(100) == Some(100u16),
{
}

/// [XXX-01] Example: just above the limit is rejected.
proof fn example_xxx01_above_limit()
    ensures
        spec_f(101) == None::<u16>,
{
}

// ---------------------------------------------------------------------------
// Satisfiability: every admitted input has at least one allowed result
// ---------------------------------------------------------------------------
//
// `f` has no precondition. For a function `g` with `requires g_pre(...)`, also
// prove that some input meets it, or `sat_g` holds vacuously:
//
//     /// [XXX-02] Some input meets the precondition of `g`.
//     proof fn sat_g_pre() ensures exists|a: u16| g_pre(a), { assert(g_pre(0)); }

/// [XXX-01] `f` can always return something its postcondition allows.
proof fn sat_f(a: u16)
    ensures
        exists|r: Option<u16>| f_post(a, r),
{
    assert(f_post(a, spec_f(a)));
}

} // verus!
