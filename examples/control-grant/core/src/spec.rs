//! What one sector must do. Read this file at review R2.
//!
//! ILLUSTRATIVE ONLY: a synthetic protocol, not based on any real procedure.
//!
//! Each definition is one sector's side of an action in the design,
//! `../../design/grant.qnt`, which the comments name.

use vstd::prelude::*;

verus! {

/// Number of sectors in the synthetic airspace, numbered 0 to 7.
pub const NUM_SECTORS: u8 = 8;

/// What one sector knows.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub struct Sector {
    /// This sector's number.
    pub id: u8,
    /// Whether this sector has control (`control` in the design).
    pub control: bool,
    /// The highest epoch this sector has acted on (`seen` in the design).
    pub seen: u64,
}

/// A message that passes control to sector `to`.
#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub struct Grant {
    pub to: u8,
    /// The number that tells this grant from every earlier one.
    pub epoch: u64,
}

/// [CG-06] The state a sector starts in: it has acted on nothing, and has
/// control only if it is the first controller. A number that is not a known
/// sector is refused. (`init` in the design.)
pub open spec fn spec_start(id: u8, first: bool) -> Option<Sector> {
    if id < NUM_SECTORS {
        Some(Sector { id, control: first, seen: 0 })
    } else {
        None
    }
}

/// [CG-02] [CG-07] Giving control to sector `to`: refused unless this sector has
/// control, `to` is another known sector, and there is a next epoch.
/// Otherwise this sector stops having control, and the grant names `to` and
/// carries the next epoch. (`give` in the design.)
pub open spec fn spec_give(s: Sector, to: u8) -> Option<(Sector, Grant)> {
    if s.control && to < NUM_SECTORS && to != s.id && s.seen < u64::MAX {
        Some((
            Sector { id: s.id, control: false, seen: s.seen },
            Grant { to, epoch: (s.seen + 1) as u64 },
        ))
    } else {
        None
    }
}

/// [CG-03] Acting on a grant: refused unless it names this sector and its
/// epoch is higher than every epoch this sector has acted on. Otherwise this
/// sector has control and remembers the epoch. (`take` in the design.)
pub open spec fn spec_take(s: Sector, g: Grant) -> Option<Sector> {
    if g.to == s.id && g.epoch > s.seen {
        Some(Sector { id: s.id, control: true, seen: g.epoch })
    } else {
        None
    }
}

/// [CG-06] What `start` promises: exactly the answer above.
pub open spec fn start_post(id: u8, first: bool, r: Option<Sector>) -> bool {
    r == spec_start(id, first)
}

/// [CG-02] [CG-07] What `give` promises: exactly the answer above.
pub open spec fn give_post(s: Sector, to: u8, r: Option<(Sector, Grant)>) -> bool {
    r == spec_give(s, to)
}

/// [CG-03] What `take` promises: exactly the answer above.
pub open spec fn take_post(s: Sector, g: Grant, r: Option<Sector>) -> bool {
    r == spec_take(s, g)
}

} // verus!
