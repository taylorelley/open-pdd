//! The code.
//!
//! [REQ-03] Kani also checks that no arithmetic here overflows, for every
//! input the harness gives it, which is every input.

/// The next value on the way from `current` to `requested`. [REQ-01] [REQ-02]
pub fn next_value(current: u32, requested: u32, max_step: u32) -> u32 {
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
