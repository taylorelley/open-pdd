//! Examples and lemmas about the spec in `spec.rs` (also locked at R2).
//!
//! Verus checks every one. They guard against a spec that says something
//! nobody meant; a reviewer reads what each states, not how it is proved.

use crate::spec::*;
use vstd::prelude::*;

verus! {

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
