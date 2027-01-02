module

public import Quint

/-! Proofs about the design, for every size. `design.qnt` and this file are one worked example: replace
both with your own.

`quint_module` turns the Quint module into Lean definitions, and `#gen_steps` gives one case per action.
The work is in `Inv`: the property alone is rarely enough to prove itself of the next state, so add the
facts that make it so. When a case fails, it is either a missing fact or a mistake in the design.

The `design` gate accepts a proof only if it rests on Lean's standard axioms: no `sorry`, no SMT solver.
Mark the theorem for each property `holds% <property>`. -/

public section

quint_module "design.qnt" (main := protocol) (invariants := [neverTwo])

#gen_steps

/-- The property and the facts that make it inductive, in one state. A message is *live* if its
receiver has not yet acted on it or on a later one. -/
structure Inv (NODES : Std.ExtTreeSet Int compare) {FIRST LAST : Int}
    (s : State (FieldAbstractType NODES FIRST LAST)) : Prop where
  /-- Only known nodes hold the right, or are sent it. -/
  holderKnown : ∀ a ∈ s.holders, a ∈ NODES
  msgKnown : ∀ g ∈ s.sent, g.to ∈ NODES
  /-- At most one node holds the right. -/
  one : ∀ a ∈ s.holders, ∀ b ∈ s.holders, a = b
  /-- The holder has seen the highest number of all. -/
  holderSeenAll : ∀ a ∈ s.holders, ∀ b ∈ NODES,
    Quint.Map.get s.seen b ≤ Quint.Map.get s.seen a
  /-- While a node holds the right, no message is live. -/
  holderNoLive : ∀ a ∈ s.holders, ∀ g ∈ s.sent, g.number ≤ Quint.Map.get s.seen g.to
  /-- A live message is the newest thing that has happened: nobody has seen more, ... -/
  liveNewest : ∀ g ∈ s.sent, g.number > Quint.Map.get s.seen g.to →
    ∀ b ∈ NODES, Quint.Map.get s.seen b ≤ g.number
  /-- ... no message has a higher number, ... -/
  liveHighest : ∀ g ∈ s.sent, g.number > Quint.Map.get s.seen g.to →
    ∀ h ∈ s.sent, h.number ≤ g.number
  /-- ... and it is the only live one. -/
  liveOnly : ∀ g ∈ s.sent, g.number > Quint.Map.get s.seen g.to →
    ∀ h ∈ s.sent, h.number > Quint.Map.get s.seen h.to → h = g
  /-- Somebody holds the right, or a message is live. -/
  held : (∃ a, a ∈ s.holders) ∨ ∃ g ∈ s.sent, g.number > Quint.Map.get s.seen g.to
  /-- The holder has seen every number ever sent. -/
  holderHighest : ∀ a ∈ s.holders, ∀ g ∈ s.sent, g.number ≤ Quint.Map.get s.seen a

theorem inv_init {NODES : Std.ExtTreeSet Int compare} {FIRST LAST : Int}
    {th : Theory NODES FIRST LAST} {s} (known : FIRST ∈ NODES) (h : Initial th s) :
    Inv NODES s := by
  cases h
  constructor
  case held => exact .inl ⟨FIRST, by grind⟩
  all_goals grind

theorem inv_step {NODES : Std.ExtTreeSet Int compare} {FIRST LAST : Int}
    {th : Theory NODES FIRST LAST} {s s'} (h : Inv NODES s) (hs : Step th s s') :
    Inv NODES s' := by
  rcases h with ⟨h0, h1, h2, h3, h4, h5, h6, h7, h8, h9⟩
  cases hs with
  | pass a _ b _ hc =>
    constructor
    case held => exact .inr ⟨{ to := b, number := Quint.Map.get s.seen a + 1 }, by grind⟩
    all_goals grind
  | receive g hg =>
    constructor
    case held => exact .inl ⟨g.to, by grind⟩
    all_goals grind

theorem reachable_inv {NODES : Std.ExtTreeSet Int compare} {FIRST LAST : Int}
    (th : Theory NODES FIRST LAST) (s)
    (hr : (relationalTransitionSystem NODES FIRST LAST).reachable th s) : Inv NODES s :=
  reachable_induction (P := fun _ s => Inv NODES s)
    (fun _ _ ha hi => inv_init ha hi)
    (fun _ _ _ _ hP hst => inv_step hP hst) th s hr

theorem neverTwo_holds : holds% neverTwo := by
  intro NODES FIRST LAST th st hr a _ b _ both
  exact (reachable_inv th st hr).one a both.1 b both.2

end protocol
