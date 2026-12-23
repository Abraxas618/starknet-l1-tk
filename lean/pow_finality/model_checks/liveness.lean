import pow_finality.protocol

-- # A liveness note
--
-- The agreement theorem does not need any of this.
-- It records that the protocol does not get stuck for a trivial reason:
-- when `0 ≤ D` and `0 ≤ L`, a block that a node has marked and that has a child always gets a pin.
-- Whether the marked chain keeps growing, and how often slots end locked,
-- depends on mining and is out of scope.

namespace BlockTree

variable {Block: Type} [DecidableEq Block] {T: BlockTree Block}

-- A finite view with a child of `B` has a strongest child of `B`.
theorem exists_strongestChild {V: Set Block} {B: Block} (h_finite: V.Finite)
    (h: ∃ X, T.IsChild B X ∧ X ∈ V) : ∃ X, T.IsStrongestChild V B X := by
  obtain ⟨X, ⟨h_child, h_X⟩, h_max⟩ := Set.exists_max_image {Y | T.IsChild B Y ∧ Y ∈ V}
    (T.strength V) (h_finite.subset fun _ h_Y => h_Y.2) h
  exact ⟨X, h_child, h_X, fun Y h_child_Y h_Y h_ne =>
    lt_of_le_of_ne (h_max Y ⟨h_child_Y, h_Y⟩) (strength_ne h_ne)⟩

end BlockTree

namespace Execution

variable {Block Node: Type} [DecidableEq Block] {T: BlockTree Block} {d: ℝ} {E: Execution T Node d}
    {D L: ℝ}

-- When `0 ≤ D` and `0 ≤ L`, a marked block with a child gets a pin: its first child is known by
-- the pin time, and a finite view with a child has a strongest child.
theorem pin_exists (hD: 0 ≤ D) (hL: 0 ≤ L) {i: Node} {B: Block} (h_B: E.Pinned D L i B)
    (h: T.HasChild B) : ∃ C, E.pin D L i B = some C := by
  obtain ⟨X, h_first⟩ := exists_isFirstChild h i
  have h_X : X ∈ E.view i (E.pinTime D L i B) := by
    change E.arrival i X ≤ _
    rw [pinTime, windowStart, h_first.firstChildArrival_eq]
    linarith
  obtain ⟨C, h_C⟩ := BlockTree.exists_strongestChild (E.h_finite i _) ⟨X, h_first.1, h_X⟩
  exact ⟨C, pin_eq_some_iff.2 ⟨h_B, h_C⟩⟩

end Execution
