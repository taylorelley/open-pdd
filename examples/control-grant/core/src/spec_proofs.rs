//! Examples and lemmas about `spec.rs`, checked by Verus. A reviewer reads
//! what each one states, not how it is proved.

#[allow(unused_imports)] // used only by proofs, which a plain build erases
use crate::spec::*;
use vstd::prelude::*;

verus! {

// ---------------------------------------------------------------------------
// Examples, written from the requirements
// ---------------------------------------------------------------------------

/// [CG-06] Example: sector 7 is the last known sector; 8 is refused.
proof fn example_cg06_known_sectors()
    ensures
        spec_start(7, true) == Some(Sector { id: 7, control: true, seen: 0 }),
        spec_start(0, false) == Some(Sector { id: 0, control: false, seen: 0 }),
        spec_start(8, true) == None::<Sector>,
{
}

/// [CG-02] Example: sector 0 gives control to sector 1 with the next epoch.
proof fn example_cg02_give()
    ensures
        spec_give(Sector { id: 0, control: true, seen: 4 }, 1) == Some(
            (Sector { id: 0, control: false, seen: 4 }, Grant { to: 1, epoch: 5 }),
        ),
{
}

/// [CG-02] Example: refused without control, to itself, or to sector 8.
proof fn example_cg02_refused()
    ensures
        spec_give(Sector { id: 0, control: false, seen: 4 }, 1) == None::<(Sector, Grant)>,
        spec_give(Sector { id: 0, control: true, seen: 4 }, 0) == None::<(Sector, Grant)>,
        spec_give(Sector { id: 0, control: true, seen: 4 }, 8) == None::<(Sector, Grant)>,
{
}

/// [CG-07] Example: the last epoch can be used, and then no more.
proof fn example_cg07_epochs_run_out()
    ensures
        spec_give(Sector { id: 0, control: true, seen: 0xffff_ffff_ffff_fffe }, 1) == Some(
            (
                Sector { id: 0, control: false, seen: 0xffff_ffff_ffff_fffe },
                Grant { to: 1, epoch: u64::MAX },
            ),
        ),
        spec_give(Sector { id: 0, control: true, seen: u64::MAX }, 1) == None::<(Sector, Grant)>,
{
}

/// [CG-03] Example: epoch 5 is accepted after 4. Epochs 4 and 3 are refused,
/// and so is a grant for another sector.
proof fn example_cg03_take()
    ensures
        spec_take(Sector { id: 1, control: false, seen: 4 }, Grant { to: 1, epoch: 5 }) == Some(
            Sector { id: 1, control: true, seen: 5 },
        ),
        spec_take(Sector { id: 1, control: false, seen: 4 }, Grant { to: 1, epoch: 4 }) == None::<
            Sector,
        >,
        spec_take(Sector { id: 1, control: false, seen: 4 }, Grant { to: 1, epoch: 3 }) == None::<
            Sector,
        >,
        spec_take(Sector { id: 1, control: false, seen: 4 }, Grant { to: 2, epoch: 5 }) == None::<
            Sector,
        >,
{
}

// ---------------------------------------------------------------------------
// Satisfiability: every input has a result the contract allows
// ---------------------------------------------------------------------------

/// [CG-06] `start` can always return something its contract allows.
proof fn sat_start(id: u8, first: bool)
    ensures
        exists|r: Option<Sector>| start_post(id, first, r),
{
    assert(start_post(id, first, spec_start(id, first)));
}

/// [CG-02] `give` can always return something its contract allows.
proof fn sat_give(s: Sector, to: u8)
    ensures
        exists|r: Option<(Sector, Grant)>| give_post(s, to, r),
{
    assert(give_post(s, to, spec_give(s, to)));
}

/// [CG-03] `take` can always return something its contract allows.
proof fn sat_take(s: Sector, g: Grant)
    ensures
        exists|r: Option<Sector>| take_post(s, g, r),
{
    assert(take_post(s, g, spec_take(s, g)));
}

// ---------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------

/// [CG-02] After giving control away, a sector does not have it, and cannot
/// give it away again.
proof fn lemma_give_ends_control(s: Sector, to: u8, next: u8)
    ensures
        match spec_give(s, to) {
            Some((after, _)) => !after.control && spec_give(after, next) is None,
            None => true,
        },
{
}

/// [CG-03] A grant works once: after acting on it, the same grant is refused,
/// whatever this sector does with control in between.
proof fn lemma_repeated_grant_refused(s: Sector, g: Grant, to: u8)
    ensures
        match spec_take(s, g) {
            Some(after) => spec_take(after, g) is None && match spec_give(after, to) {
                Some((gave, _)) => spec_take(gave, g) is None,
                None => true,
            },
            None => true,
        },
{
}

/// [CG-02] [CG-03] A grant reaches its receiver: whoever has acted on nothing
/// newer than the giver accepts it.
proof fn lemma_new_grant_accepted(s: Sector, r: Sector)
    requires
        r.seen <= s.seen,
    ensures
        match spec_give(s, r.id) {
            Some((_, g)) => spec_take(r, g) == Some(
                Sector { id: r.id, control: true, seen: (s.seen + 1) as u64 },
            ),
            None => true,
        },
{
}

} // verus!
