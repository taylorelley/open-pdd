// -*- mode: Bluespec; -*-
/// Passing control between sectors over a network that may lose, delay,
/// reorder or duplicate messages.
///
/// A sector gives up control and sends a grant carrying the next number (its
/// "epoch"). The sector it names takes control when it arrives, but only if
/// the number is higher than the last one that sector acted on.
///
/// ILLUSTRATIVE ONLY: a synthetic protocol, not based on any real procedure.
module grant {
  /// The sectors taking part.
  const SECTORS: Set[int]
  /// The sector that starts with control.
  const FIRST: int
  /// The highest epoch a grant can carry (2^64 - 1 in the Rust code).
  const MAX_EPOCH: int

  /// The first controller is one of the sectors.
  assume firstIsKnown = SECTORS.contains(FIRST)

  type Grant = { to: int, epoch: int }

  /// Sectors that believe they have control.
  var control: Set[int]
  /// The highest epoch each sector has acted on.
  var seen: int -> int
  /// Every grant ever sent. Nothing is removed, so a grant can arrive late,
  /// out of order, more than once, or never.
  var grants: Set[Grant]

  action init = all {
    control' = Set(FIRST),
    seen' = SECTORS.mapBy(s => 0),
    grants' = Set(),
  }

  /// [CG-02] Sector `s` gives control to sector `t`. It stops having control
  /// before the grant is sent.
  action give(s: int, t: int): bool = all {
    control.contains(s),
    s != t,
    seen.get(s) < MAX_EPOCH,
    control' = control.exclude(Set(s)),
    seen' = seen,
    grants' = grants.union(Set({ to: t, epoch: seen.get(s) + 1 })),
  }

  /// [CG-03] The sector a grant names takes control, unless it has already
  /// acted on this grant or a later one.
  action take(g: Grant): bool = all {
    g.epoch > seen.get(g.to),
    control' = control.union(Set(g.to)),
    seen' = seen.set(g.to, g.epoch),
    grants' = grants,
  }

  action giveAny = {
    nondet s = SECTORS.oneOf()
    nondet t = SECTORS.oneOf()
    give(s, t)
  }

  action takeAny = {
    nondet g = grants.oneOf()
    take(g)
  }

  action step = any { giveAny, takeAny }

  /// [CG-01] At most one sector believes it has control.
  val neverTwo: bool = SECTORS.forall(a => SECTORS.forall(b =>
    (control.contains(a) and control.contains(b)) implies a == b))

  /// [CG-04] Control is never lost: some sector has it, or a grant that its
  /// receiver will still accept has been sent.
  val neverLost: bool = or {
    SECTORS.exists(s => control.contains(s)),
    grants.exists(g => SECTORS.contains(g.to) and g.epoch > seen.get(g.to)),
  }

  /// [CG-05] If grants that can be acted on are eventually acted on, control is
  /// always held again later. The fairness is an assumption about resending
  /// and the network (TCB-05).
  temporal controlReturns: bool =
    takeAny.weakFair((control, seen, grants)) implies
      always(eventually(SECTORS.exists(s => control.contains(s))))

  /// The same claim without the fairness assumption. It is FALSE: if no grant
  /// is ever delivered, nobody has control.
  temporal controlReturnsUnfair: bool =
    always(eventually(SECTORS.exists(s => control.contains(s))))

  /// Reachability checks: a model that can do nothing satisfies every safety
  /// property, so these must be found.
  val sawReturn: bool = control.contains(FIRST) and seen.get(FIRST) >= 2
  val sawNobody: bool = control == Set()
}

/// Three sectors and at most four handovers: small enough to search fully.
module grant_3 {
  import grant(SECTORS = Set(0, 1, 2), FIRST = 0, MAX_EPOCH = 4).*
}

/// The eight sectors of the Rust code, for the traces that its tests replay.
module grant_8 {
  import grant(SECTORS = 0.to(7), FIRST = 0, MAX_EPOCH = 1000).*
}
