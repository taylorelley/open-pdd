//! Worked examples and properties of the spec. Verus checks every one; they
//! guard against a spec that says something nobody meant.

use crate::spec::*;
use vstd::prelude::*;

verus! {

/// [REQ-02] No step is longer than `max_step`, and none goes past the
/// requested value.
proof fn lemma_never_too_far(current: u32, requested: u32, max_step: u32)
    ensures
        distance(current as int, spec_next(current as int, requested as int, max_step as int)) <= max_step,
        distance(spec_next(current as int, requested as int, max_step as int), requested as int)
            <= distance(current as int, requested as int),
{
}

/// [REQ-01] Example: 10 away with a limit of 10 is reached in one step.
proof fn example_req01_at_the_limit()
    ensures
        spec_next(100, 110, 10) == 110,
{
}

/// [REQ-02] Example: 11 away with a limit of 10 takes only 10.
proof fn example_req02_just_over_the_limit()
    ensures
        spec_next(100, 111, 10) == 110,
        spec_next(100, 89, 10) == 90,
{
}

/// [REQ-01] Every input has a result that meets the promise.
proof fn sat_next_value(current: u32, requested: u32, max_step: u32)
    ensures
        exists|r: u32| next_value_post(current, requested, max_step, r),
{
    let r = spec_next(current as int, requested as int, max_step as int) as u32;
    assert(next_value_post(current, requested, max_step, r));
}

} // verus!
