//! Kani proofs. `kani::any()` stands for every value, so each proof covers
//! every input. Kani also checks for overflow and panics in what it runs.

#[cfg(kani)]
mod verification {
    use crate::limiter::next_value;
    use crate::spec::*;

    /// Harness: next_value
    #[kani::proof]
    fn proof_next_value() {
        let current: u32 = kani::any();
        let requested: u32 = kani::any();
        let max_step: u32 = kani::any();
        let r = next_value(current, requested, max_step);
        assert!(next_value_post(current, requested, max_step, r));
    }
}
