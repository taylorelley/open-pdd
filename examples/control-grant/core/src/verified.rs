//! One sector's logic, proved by Verus against `spec.rs`.
//!
//! [CG-07] Verus also checks, for every input, that nothing here overflows,
//! panics or fails to end. No function has a precondition, so unverified
//! callers cannot break one.
//!
//! `../../link` translates this same source to Lean with Aeneas.

use crate::spec::*;
use vstd::prelude::*;

verus! {

/// [CG-06] The state sector `id` starts in.
pub fn start(id: u8, first: bool) -> (r: Option<Sector>)
    ensures
        start_post(id, first, r),
{
    if id < NUM_SECTORS {
        Some(Sector { id, control: first, seen: 0 })
    } else {
        None
    }
}

/// [CG-02] [CG-07] Give control to sector `to`: the new state, and the grant to
/// send. The caller stores the new state before it sends the grant.
pub fn give(s: Sector, to: u8) -> (r: Option<(Sector, Grant)>)
    ensures
        give_post(s, to, r),
{
    if s.control && to < NUM_SECTORS && to != s.id && s.seen < u64::MAX {
        let after = Sector { id: s.id, control: false, seen: s.seen };
        Some((after, Grant { to, epoch: s.seen + 1 }))
    } else {
        None
    }
}

/// [CG-03] Act on a grant that arrived: the new state, or `None` if the grant
/// is for another sector, old, or repeated.
pub fn take(s: Sector, g: Grant) -> (r: Option<Sector>)
    ensures
        take_post(s, g, r),
{
    if g.to == s.id && g.epoch > s.seen {
        Some(Sector { id: s.id, control: true, seen: g.epoch })
    } else {
        None
    }
}

} // verus!
