//! What the code must do. Read this file at review R2; proofs are elsewhere.

use vstd::prelude::*;

verus! {

/// How far apart two values are.
pub open spec fn distance(a: int, b: int) -> int {
    if a > b {
        a - b
    } else {
        b - a
    }
}

/// [REQ-01] [REQ-02] The right answer: the requested value when it is no more
/// than `max_step` away, and otherwise `max_step` from the current value,
/// towards the requested one.
pub open spec fn spec_next(current: int, requested: int, max_step: int) -> int {
    if distance(current, requested) <= max_step {
        requested
    } else if requested > current {
        current + max_step
    } else {
        current - max_step
    }
}

/// [REQ-01] [REQ-02] What `next_value` promises: exactly the right answer.
pub open spec fn next_value_post(current: u32, requested: u32, max_step: u32, r: u32) -> bool {
    r == spec_next(current as int, requested as int, max_step as int)
}

} // verus!
