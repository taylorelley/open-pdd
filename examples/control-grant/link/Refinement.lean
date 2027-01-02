module

public import grant_proofs
public import ControlGrant

/-! The Rust code follows the design, so the design's guarantees hold for the Rust code.

`ControlGrant.lean` is the Rust source of `../core/src/verified.rs`, translated by Aeneas.
`grant_proofs.lean` is the design, `../design/grant.qnt`, with its proofs.

A `System` is a set of sectors that each run the Rust code, and every grant they have sent. Grants stay
in it for ever, so they can arrive late, in any order, again and again, or never.

* `step_follows_design`: whatever the Rust code does, the design allows.
* `rust_never_two` [CG-01]: two sectors running the Rust code never both have control.
* `rust_never_lost` [CG-04]: some sector has control, or some grant sent would be accepted. -/

public section

open Aeneas Aeneas.Std control_grant

-- Quint declares these beside the design's `Grant`. Importing them does not activate them.
attribute [local instance] grant.instTransOrdGrant grant.instLawfulEqOrdGrant

namespace Link

/-! ## What each Rust function returns -/

theorem start_eq (id : U8) (first : Bool) :
    verified.start id first =
      .ok (if id.val < 8 then some { id, control := first, seen := 0#u64 } else none) := by
  unfold verified.start spec.NUM_SECTORS
  by_cases h : id.val < 8 <;> simp [h, UScalar.lt_equiv]

theorem take_eq (s : spec.Sector) (g : spec.Grant) :
    verified.take s g = .ok (if g.to = s.id ∧ s.seen.val < g.epoch.val
      then some { s with control := true, seen := g.epoch } else none) := by
  unfold verified.take
  by_cases h1 : g.to = s.id <;> by_cases h2 : s.seen.val < g.epoch.val <;>
    simp [h1, h2, UScalar.lt_equiv]

/-- Adding 1 to a `u64` below the largest one gives the next number. -/
theorem add_one {x : U64} (h : x.val < 2 ^ 64 - 1) :
    ∃ i : U64, x + 1#u64 = Result.ok i ∧ i.val = x.val + 1 := by
  have h' := U64.add_spec (x := x) (y := 1#u64) (by simp [U64.max, U64.numBits]; omega)
  cases hi : x + 1#u64 with
  | ret i => rw [hi, WP.spec_ok] at h'; exact ⟨i, rfl, by simpa using h'⟩
  | vis e k => rw [hi, WP.spec_vis] at h'; exact h'.elim
  | div => rw [hi, WP.spec_div] at h'; exact h'.elim

/-- [CG-07] `give` always returns, so the addition in it cannot overflow, and what it returns. -/
theorem give_eq (s : spec.Sector) (b : U8) :
    ∃ r, verified.give s b = .ok r ∧
      ∀ after g, r = some (after, g) →
        s.control = true ∧ b.val < 8 ∧ b ≠ s.id ∧ s.seen.val < 2 ^ 64 - 1 ∧
          after = { s with control := false } ∧ g.to = b ∧ g.epoch.val = s.seen.val + 1 := by
  unfold verified.give spec.NUM_SECTORS
  by_cases h1 : s.control = true
  case neg => exact ⟨none, by simp [h1], by simp⟩
  by_cases h2 : b.val < 8
  case neg => exact ⟨none, by simp [h1, h2, UScalar.lt_equiv], by simp⟩
  by_cases h3 : b = s.id
  case pos => exact ⟨none, by simp [h1, h3], by simp⟩
  by_cases h4 : s.seen.val < 2 ^ 64 - 1
  case neg =>
    refine ⟨none, ?_, by simp⟩
    have h5 : ¬ s.seen < core.num.U64.MAX := by
      simp only [UScalar.lt_equiv, core.num.U64.MAX]; simp [U64.rMax]; omega
    simp [h5]
  have h5 : s.seen < core.num.U64.MAX := by
    simp only [UScalar.lt_equiv, core.num.U64.MAX]; simp [U64.rMax]; omega
  have h2' : b < 8#u8 := by simp [UScalar.lt_equiv, h2]
  obtain ⟨i, hi, hv⟩ := add_one h4
  refine ⟨some ({ s with control := false }, { «to» := b, epoch := i }), ?_, ?_⟩
  · simp [h1, h2', h3, h5, hi]
  · intro after g h
    cases h
    exact ⟨h1, h2, h3, h4, rfl, rfl, hv⟩

/-! ## A system of sectors running the Rust code -/

structure System where
  /-- The Rust value each sector holds. Only sectors 0 to 7 exist. -/
  sector : U8 → spec.Sector
  /-- Every grant sent so far. -/
  sent : List spec.Grant

/-- The system starts: each sector runs `start`, and only `first` is told it is the first controller. -/
def Started (first : U8) (y : System) : Prop :=
  first.val < 8 ∧ y.sent = [] ∧
    ∀ i : U8, i.val < 8 → verified.start i (decide (i = first)) = .ok (some (y.sector i))

/-- One sector runs the Rust code once. -/
inductive RustStep : System → System → Prop where
  /-- Sector `i` gives control to `b`, and its grant is sent. -/
  | give (y : System) (i b : U8) (after : spec.Sector) (g : spec.Grant) :
      i.val < 8 → verified.give (y.sector i) b = .ok (some (after, g)) →
      RustStep y { sector := Function.update y.sector i after, sent := g :: y.sent }
  /-- Any grant ever sent arrives at any sector `i`, which accepts it. -/
  | take (y : System) (i : U8) (g : spec.Grant) (after : spec.Sector) :
      i.val < 8 → g ∈ y.sent → verified.take (y.sector i) g = .ok (some after) →
      RustStep y { y with sector := Function.update y.sector i after }

/-- The states a system can get into. A refused call changes nothing, so it needs no step. -/
inductive Reached (first : U8) : System → Prop where
  | start (y : System) : Started first y → Reached first y
  | step (y y' : System) : Reached first y → RustStep y y' → Reached first y'

/-! ## The design's view of a system -/

/-- Sectors 0 to 7, as the design's constant `SECTORS`. -/
def sectors : Std.ExtTreeSet Int compare := Quint.Set.ofList [0, 1, 2, 3, 4, 5, 6, 7]

theorem mem_sectors (i : Int) : i ∈ sectors ↔ 0 ≤ i ∧ i < 8 := by
  unfold sectors
  rw [Quint.Set.mem_ofList]
  simp only [List.mem_cons, List.not_mem_nil, or_false]
  omega

/-- The design's `MAX_EPOCH` is the largest `u64`. -/
abbrev maxEpoch : Int := 2 ^ 64 - 1

abbrev DesignState (first : U8) := grant.State (grant.FieldAbstractType sectors first.val maxEpoch)

/-- `d` is how the design sees `y`. -/
structure Sees {first : U8} (y : System) (d : DesignState first) : Prop where
  id : ∀ i : U8, i.val < 8 → (y.sector i).id = i
  control : ∀ i : U8, i.val < 8 → ((i.val : Int) ∈ d.control ↔ (y.sector i).control = true)
  seen : ∀ i : U8, i.val < 8 → Quint.Map.get d.seen (i.val : Int) = ((y.sector i).seen.val : Int)
  grants : ∀ q : grant.Grant, q ∈ d.grants ↔
    ∃ g ∈ y.sent, q.to = (g.to.val : Int) ∧ q.epoch = (g.epoch.val : Int)

/-- The Rust code starts where the design starts. -/
theorem start_follows_design {first : U8} {y : System} (h : Started first y) :
    ∃ d : DesignState first, grant.Initial ⟨⟩ d ∧ Sees y d := by
  obtain ⟨hf, hs, hi⟩ := h
  have hy : ∀ i : U8, i.val < 8 →
      y.sector i = { id := i, control := decide (i = first), seen := 0#u64 } := by
    intro i h
    have := hi i h
    rw [start_eq, ite_eq_left h] at this
    simpa using this.symm
  refine ⟨_, .init, ?_, ?_, ?_, ?_⟩
  · intro i h; rw [hy i h]
  · intro i h
    rw [hy i h, Quint.Set.mem_ofList]
    simp only [List.mem_singleton, decide_eq_true_eq]
    constructor
    · intro e; scalar_tac
    · rintro rfl; rfl
  · intro i h
    have := (mem_sectors i.val).2 (by omega)
    rw [hy i h]
    grind
  · intro q; rw [hs, Quint.Set.mem_ofList]; simp

/-- Whatever the Rust code does, the design allows. -/
theorem step_follows_design {first : U8} {y y' : System} {d : DesignState first}
    (h : Sees y d) (hs : RustStep y y') :
    ∃ d' : DesignState first, grant.Step ⟨⟩ d d' ∧ Sees y' d' := by
  cases hs with
  | give i b after g hi hg =>
    obtain ⟨r, hr, hsome⟩ := give_eq (y.sector i) b
    rw [hr] at hg
    obtain ⟨hc, hb, hne, hlt, rfl, hto, hep⟩ := hsome after g (by simpa using hg)
    rw [h.id i hi] at hne
    have hv : (i.val : Int) ≠ b.val := by intro e; apply hne; scalar_tac
    refine ⟨_, .give i.val ((mem_sectors _).2 (by omega)) b.val ((mem_sectors _).2 (by omega))
      ((h.control i hi).2 hc) hv (by rw [h.seen i hi]; simp only [maxEpoch]; omega), ?_, ?_, ?_, ?_⟩
    · intro j hj
      by_cases e : j = i
      · subst e; simp [Function.update, h.id, hi]
      · simp [Function.update, e, h.id, hj]
    · intro j hj
      have := h.control j hj
      by_cases e : j = i
      · subst e; simp only [Function.update_self]; grind
      · have : (j.val : Int) ≠ i.val := by intro e'; apply e; scalar_tac
        simp [Function.update, e]; grind
    · intro j hj
      have := h.seen j hj
      by_cases e : j = i
      · subst e; simpa [Function.update] using this
      · simpa [Function.update, e] using this
    · intro q
      have := h.grants q
      have := h.seen i hi
      rw [Quint.Set.mem_union, h.grants q, Quint.Set.mem_ofList]
      simp only [List.mem_cons, List.not_mem_nil, or_false]
      constructor
      · rintro (⟨k, hk, e⟩ | rfl)
        · exact ⟨k, .inr hk, e⟩
        · exact ⟨g, .inl rfl, by simp [hto], by simp only [hep]; omega⟩
      · rintro ⟨k, rfl | hk, e1, e2⟩
        · right
          cases q; simp_all
        · exact .inl ⟨k, hk, e1, e2⟩
  | take i g after hi hg ht =>
    rw [take_eq] at ht
    split at ht
    case isFalse => simp at ht
    rename_i hc
    obtain ⟨hto, hlt⟩ := hc
    obtain rfl : _ = after := by simpa using ht
    rw [h.id i hi] at hto
    have hq := (h.grants { «to» := g.to.val, epoch := g.epoch.val }).2 ⟨g, hg, rfl, rfl⟩
    have hs := h.seen i hi
    refine ⟨_, .take _ hq (by simp only [hto]; rw [hs]; omega), ?_, ?_, ?_, ?_⟩
    · intro j hj
      by_cases e : j = i
      · subst e; simp [Function.update, h.id, hi]
      · simp [Function.update, e, h.id, hj]
    · intro j hj
      have := h.control j hj
      simp only [hto]
      by_cases e : j = i
      · subst e; simp only [Function.update_self]; grind
      · have : (j.val : Int) ≠ i.val := by intro e'; apply e; scalar_tac
        simp [Function.update, e]; grind
    · intro j hj
      have := h.seen j hj
      simp only [hto]
      by_cases e : j = i
      · subst e; simp only [Function.update_self]; grind
      · have : (j.val : Int) ≠ i.val := by intro e'; apply e; scalar_tac
        simp [Function.update, e]; grind
    · exact h.grants

/-- Every state the Rust code reaches is one where the design's invariant holds. -/
theorem reached_inv {first : U8} {y : System} (h : Reached first y) :
    ∃ d : DesignState first, grant.Inv sectors d ∧ Sees y d := by
  induction h with
  | start y h =>
    obtain ⟨d, hd, hy⟩ := start_follows_design h
    exact ⟨d, grant.inv_init ((mem_sectors _).2 (by have := h.1; omega)) hd, hy⟩
  | step y y' _ hs ih =>
    obtain ⟨d, hd, hy⟩ := ih
    obtain ⟨d', hd', hy'⟩ := step_follows_design hy hs
    exact ⟨d', grant.inv_step hd hd', hy'⟩

/-! ## The guarantees, about the Rust code -/

/-- [CG-01] Two sectors running the Rust code never both have control. -/
theorem rust_never_two {first : U8} {y : System} (h : Reached first y) (i j : U8)
    (hi : i.val < 8) (hj : j.val < 8)
    (ci : (y.sector i).control = true) (cj : (y.sector j).control = true) : i = j := by
  obtain ⟨d, hd, hy⟩ := reached_inv h
  have := hd.one _ ((hy.control i hi).2 ci) _ ((hy.control j hj).2 cj)
  scalar_tac

/-- [CG-04] Control is never lost: some sector has it, or some grant already sent would be accepted by
the sector it names. -/
theorem rust_never_lost {first : U8} {y : System} (h : Reached first y) :
    (∃ i : U8, i.val < 8 ∧ (y.sector i).control = true) ∨
      ∃ g ∈ y.sent, g.to.val < 8 ∧ ∃ after, verified.take (y.sector g.to) g = .ok (some after) := by
  obtain ⟨d, hd, hy⟩ := reached_inv h
  rcases hd.held with ⟨a, ha⟩ | ⟨q, hq, live⟩
  · left
    have hk := (mem_sectors a).1 (hd.controlKnown a ha)
    obtain ⟨i, hi⟩ : ∃ i : U8, (i.val : Int) = a := ⟨UScalar.ofNat a.toNat (by scalar_tac), by simp; omega⟩
    have hi8 : i.val < 8 := by omega
    exact ⟨i, hi8, (hy.control i hi8).1 (hi ▸ ha)⟩
  · right
    have hk := (mem_sectors q.to).1 (hd.grantKnown q hq)
    obtain ⟨g, hg, e1, e2⟩ := (hy.grants q).1 hq
    have h8 : g.to.val < 8 := by omega
    rw [e1, hy.seen g.to h8] at live
    exact ⟨g, hg, h8, { y.sector g.to with control := true, seen := g.epoch }, by
      rw [take_eq, ite_eq_left ⟨(hy.id g.to h8).symm, by omega⟩]⟩

-- The build fails if a proof comes to rest on anything but Lean's standard axioms.
/-- info: 'Link.rust_never_two' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms rust_never_two
/-- info: 'Link.rust_never_lost' depends on axioms: [propext, Classical.choice, Quot.sound] -/
#guard_msgs in #print axioms rust_never_lost

end Link
