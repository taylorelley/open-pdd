//! The code, and its proof against `spec.rs`.
//!
//! [REQ-03] Verus also checks that no arithmetic here overflows, for every
//! input.

use vstd::prelude::*;

pub use crate::spec::*;

verus! {

/// The next value on the way from `current` to `requested`.
pub fn next_value(current: u32, requested: u32, max_step: u32) -> (r: u32)
    ensures
        next_value_post(current, requested, max_step, r),
{
    let gap = if requested > current {
        requested - current
    } else {
        current - requested
    };
    if gap <= max_step {
        requested
    } else if requested > current {
        current + max_step
    } else {
        current - max_step
    }
}

} // verus!
