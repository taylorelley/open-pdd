// -*- mode: Bluespec; -*-
/// The obvious design, which is WRONG. Kept to show what the model finds.
///
/// A sector gives up control and sends a grant; whoever the grant names takes
/// control when it arrives. The network may deliver a grant twice, and nothing
/// here tells an old grant from a new one.
///
/// ILLUSTRATIVE ONLY: a synthetic protocol, not based on any real procedure.
module naive {
  pure val SECTORS = Set(0, 1, 2)

  /// Sectors that believe they have control.
  var control: Set[int]
  /// The receivers of all grants ever sent. Nothing is removed, so a grant can
  /// arrive late, again, or never.
  var grants: Set[int]

  action init = all {
    control' = Set(0),
    grants' = Set(),
  }

  action give(s: int, t: int): bool = all {
    control.contains(s),
    s != t,
    control' = control.exclude(Set(s)),
    grants' = grants.union(Set(t)),
  }

  action take(t: int): bool = all {
    grants.contains(t),
    control' = control.union(Set(t)),
    grants' = grants,
  }

  action step = any {
    nondet s = SECTORS.oneOf()
    nondet t = SECTORS.oneOf()
    give(s, t),
    nondet t = SECTORS.oneOf()
    take(t),
  }

  /// At most one sector believes it has control. This design breaks it.
  val neverTwo: bool = SECTORS.forall(a => SECTORS.forall(b =>
    (control.contains(a) and control.contains(b)) implies a == b))
}
