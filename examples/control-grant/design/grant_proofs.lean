module

public import Quint

/-! Proofs about `grant.qnt`, for any number of sectors, any first sector and any highest epoch.

* `neverTwo` [CG-01]: at most one sector believes it has control.
* `neverLost` [CG-04]: some sector has control, or a grant its receiver will accept has been sent.

`../verify.sh design` checks them with `quint verify --backend veil --proofs`, which counts a proof only
if it rests on Lean's standard axioms. No SMT solver is used. -/

public section

quint_module "grant.qnt" (main := grant) (invariants := [neverTwo, neverLost])

#gen_steps

/-- The two properties and the facts that make them inductive, in one state. A grant is *live* if its
receiver has not yet acted on it or on a later one. -/
structure Inv (SECTORS : Std.ExtTreeSet Int compare) {FIRST MAX_EPOCH : Int}
    (s : State (FieldAbstractType SECTORS FIRST MAX_EPOCH)) : Prop where
  /-- Only known sectors have control, or are sent grants. -/
  controlKnown : ∀ a ∈ s.control, a ∈ SECTORS
  grantKnown : ∀ g ∈ s.grants, g.to ∈ SECTORS
  /-- At most one sector has control. -/
  one : ∀ a ∈ s.control, ∀ b ∈ s.control, a = b
  /-- The controller has seen the highest epoch of all. -/
  controllerSeenAll : ∀ a ∈ s.control, ∀ b ∈ SECTORS,
    Quint.Map.get s.seen b ≤ Quint.Map.get s.seen a
  /-- While a sector has control, no grant is live. -/
  controlNoLive : ∀ a ∈ s.control, ∀ g ∈ s.grants, g.epoch ≤ Quint.Map.get s.seen g.to
  /-- A live grant is the newest thing that has happened: nobody has seen more, ... -/
  liveNewest : ∀ g ∈ s.grants, g.epoch > Quint.Map.get s.seen g.to →
    ∀ b ∈ SECTORS, Quint.Map.get s.seen b ≤ g.epoch
  /-- ... no grant has a higher epoch, ... -/
  liveHighest : ∀ g ∈ s.grants, g.epoch > Quint.Map.get s.seen g.to →
    ∀ h ∈ s.grants, h.epoch ≤ g.epoch
  /-- ... and it is the only live one. -/
  liveOnly : ∀ g ∈ s.grants, g.epoch > Quint.Map.get s.seen g.to →
    ∀ h ∈ s.grants, h.epoch > Quint.Map.get s.seen h.to → h = g
  /-- Somebody has control, or a grant is live. -/
  held : (∃ a, a ∈ s.control) ∨ ∃ g ∈ s.grants, g.epoch > Quint.Map.get s.seen g.to
  /-- The controller has seen every epoch ever sent. -/
  controllerHighest : ∀ a ∈ s.control, ∀ g ∈ s.grants, g.epoch ≤ Quint.Map.get s.seen a

theorem inv_init {SECTORS : Std.ExtTreeSet Int compare} {FIRST MAX_EPOCH : Int}
    {th : Theory SECTORS FIRST MAX_EPOCH} {s} (known : FIRST ∈ SECTORS) (h : Initial th s) :
    Inv SECTORS s := by
  cases h
  constructor
  case held => exact .inl ⟨FIRST, by grind⟩
  all_goals grind

theorem inv_step {SECTORS : Std.ExtTreeSet Int compare} {FIRST MAX_EPOCH : Int}
    {th : Theory SECTORS FIRST MAX_EPOCH} {s s'} (h : Inv SECTORS s) (hs : Step th s s') :
    Inv SECTORS s' := by
  rcases h with ⟨h0, h1, h2, h3, h4, h5, h6, h7, h8, h9⟩
  cases hs with
  | give a _ b _ hc =>
    constructor
    case held => exact .inr ⟨{ to := b, epoch := Quint.Map.get s.seen a + 1 }, by grind⟩
    all_goals grind
  | take g hg =>
    constructor
    case held => exact .inl ⟨g.to, by grind⟩
    all_goals grind

theorem reachable_inv {SECTORS : Std.ExtTreeSet Int compare} {FIRST MAX_EPOCH : Int}
    (th : Theory SECTORS FIRST MAX_EPOCH) (s)
    (hr : (relationalTransitionSystem SECTORS FIRST MAX_EPOCH).reachable th s) : Inv SECTORS s :=
  reachable_induction (P := fun _ s => Inv SECTORS s)
    (fun _ _ ha hi => inv_init ha hi)
    (fun _ _ _ _ hP hst => inv_step hP hst) th s hr

theorem neverTwo_holds : holds% neverTwo := by
  intro SECTORS FIRST MAX_EPOCH th st hr a _ b _ both
  exact (reachable_inv th st hr).one a both.1 b both.2

theorem neverLost_holds : holds% neverLost := by
  intro SECTORS FIRST MAX_EPOCH th st hr
  have h := reachable_inv th st hr
  rcases h.held with ⟨a, ha⟩ | ⟨g, hg, live⟩
  · exact .inl ⟨a, h.controlKnown a ha, ha⟩
  · exact .inr ⟨g, hg, h.grantKnown g hg, live⟩

end grant
