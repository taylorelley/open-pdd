//! Formal specification for <crate> (review R2 approves this file, then it is locked).
//!
//! Every spec function and clause has a plain-English comment and the
//! requirement ID from `intent.md` it formalises. The `CONTRACT` lines are
//! the contracts the implementation in `verified.rs` must use, word for word;
//! `pdd_spec.py binding` checks this.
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
pub open spec fn post_f(a: u16, r: Option<u16>) -> bool {
    r == spec_f(a)
}

// CONTRACT: fn f(a: u16) -> (r: Option<u16>) ensures post_f(a, r)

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

/// [XXX-01] `f` can always return something its postcondition allows.
proof fn sat_f(a: u16)
    ensures
        exists|r: Option<u16>| post_f(a, r),
{
    assert(post_f(a, spec_f(a)));
}

} // verus!
