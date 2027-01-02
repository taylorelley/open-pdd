// -*- mode: Bluespec; -*-
/// <What the components do together, and what the network may do to them.>
///
/// This shape passes one right between nodes. Replace it with your protocol.
module protocol {
  /// The components taking part.
  const NODES: Set[int]
  /// The one that starts with the right.
  const FIRST: int
  /// The highest number a message can carry. Small in the instance that TLC
  /// searches, so that there are finitely many states.
  const LAST: int

  /// <Each `assume` is listed in the receipt.>
  assume firstIsKnown = NODES.contains(FIRST)

  type Msg = { to: int, number: int }

  var holders: Set[int]
  var seen: int -> int
  /// Every message ever sent. Nothing is removed, so a message can arrive
  /// late, out of order, more than once, or never.
  var sent: Set[Msg]

  action init = all {
    holders' = Set(FIRST),
    seen' = NODES.mapBy(n => 0),
    sent' = Set(),
  }

  /// [XXX-02] <One step of one component: it becomes one function.>
  action pass(n: int, other: int): bool = all {
    holders.contains(n),
    n != other,
    seen.get(n) < LAST,
    holders' = holders.exclude(Set(n)),
    seen' = seen,
    sent' = sent.union(Set({ to: other, number: seen.get(n) + 1 })),
  }

  /// [XXX-03] <...>
  action receive(m: Msg): bool = all {
    m.number > seen.get(m.to),
    holders' = holders.union(Set(m.to)),
    seen' = seen.set(m.to, m.number),
    sent' = sent,
  }

  action step = any {
    { nondet n = NODES.oneOf()
      nondet other = NODES.oneOf()
      pass(n, other) },
    { nondet m = sent.oneOf()
      receive(m) },
  }

  /// [XXX-01] <The requirement about all of them, in English.>
  val neverTwo: bool = NODES.forall(a => NODES.forall(b =>
    (holders.contains(a) and holders.contains(b)) implies a == b))

  /// Something that must be able to happen: the right comes back to FIRST.
  val sawReturn: bool = holders.contains(FIRST) and seen.get(FIRST) >= 2
}

/// A small instance for the simulator and TLC.
module protocol_3 {
  import protocol(NODES = Set(0, 1, 2), FIRST = 0, LAST = 4).*
}
