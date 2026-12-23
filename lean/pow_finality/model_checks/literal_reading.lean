import pow_finality.agreement

-- # The literal reading of the pin step
--
-- The protocol says that at the pin time `m_i(B)` a node chooses the strongest child of `B`
-- among chains through all its pinned blocks.
-- The model (`pin`) takes the strongest child in the node's full view instead.
-- The two would differ if the node had pinned a block off `B`'s chain:
-- then no chain through a child of `B` would count.
-- This file shows that this never happens when `B` is marked:
-- every block that a node chose as a pin before its pin step at `B`, pending or already marked,
-- is on `B`'s chain, so every chain through `B` passes through all of them.
--
-- It also shows that a node's marked blocks always form one chain from genesis,
-- and that in the situation of the agreement theorem
-- every honest node's pin step at `B` is the literal one.

namespace Execution

variable {Block Node: Type} [DecidableEq Block] {T: BlockTree Block} {d: ℝ} (E: Execution T Node d)

-- The blocks that node `i` chose as pins before its pin step at `B`, pending or already marked.
-- A block `P` other than genesis is chosen at the pin time of its parent.
-- That step comes before the step at `B` when it is no later
-- and the parent of `P` is neither `B` nor a descendant of `B`:
-- at the same instant, the slot of a block comes before the slots of its descendants.
-- Genesis is left out, since every chain contains it.
def PinsInEffect (D L: ℝ) (i: Node) (B: Block) : Set Block :=
  {P | E.Pinned D L i P ∧ P ≠ T.genesis ∧ E.pinTime D L i (T.parent P) ≤ E.pinTime D L i B ∧
    ¬ T.Anc B (T.parent P)}

-- The chain of tip `tip` contains every block that node `i` chose as a pin before its pin step at
-- `B`: the literal rule allows it at that step.
def LiteralAllowed (D L: ℝ) (i: Node) (B tip: Block) : Prop :=
  ∀ P ∈ E.PinsInEffect D L i B, T.Anc P tip

-- The blocks other than genesis that node `i` has marked by time `t`. A block is marked at the
-- end time of its parent.
def DecidedBy (D L: ℝ) (i: Node) (t: ℝ) : Set Block :=
  {P | E.Pinned D L i P ∧ P ≠ T.genesis ∧ E.endTime D L i (T.parent P) ≤ t}

variable {E} {D L: ℝ}

-- The marked blocks of a node lie on one chain.
theorem pinned_chain {i: Node} {X Y: Block} (h_X: E.Pinned D L i X) (h_Y: E.Pinned D L i Y) :
    T.Anc X Y ∨ T.Anc Y X := by
  induction h_Y
  case genesis => exact Or.inr (T.genesis_anc X)
  case child B C h_B h_strongest ih =>
    by_cases h_anc : T.Anc X B
    case pos => exact Or.inl (h_anc.trans h_strongest.1.anc)
    case neg =>
      obtain ⟨Z, h_anc_Z, h_Z, rfl⟩ := BlockTree.StrictAnc.exists_isChild
        ⟨ih.resolve_left h_anc, fun h_eq => h_anc (h_eq ▸ .refl B)⟩
      obtain rfl := (pin_eq_some_iff.1 (h_X.pin_parent_of_anc h_anc_Z h_Z)).2.unique h_strongest
      exact Or.inr h_anc_Z

-- If `B` is marked, every block chosen as a pin before the pin step at `B` is on `B`'s chain.
theorem anc_of_mem_pinsInEffect {i: Node} {B P: Block} (h_B: E.Pinned D L i B)
    (h_P: P ∈ E.PinsInEffect D L i B) : T.Anc P B := by
  obtain ⟨h_pinned, _, _, h_not_anc⟩ := h_P
  by_contra h_not
  exact h_not_anc (BlockTree.StrictAnc.anc_parent
    ⟨(pinned_chain h_pinned h_B).resolve_left h_not, fun h_eq => h_not (h_eq ▸ .refl B)⟩)

-- If `B` is marked, the literal rule allows every chain through `B` at the pin step of `B`, so
-- the literal pending choice is the strongest child of `B` in the full view, which is `pin`.
theorem literalAllowed_of_pinned {i: Node} {B tip: Block} (h_B: E.Pinned D L i B)
    (h_tip: T.Anc B tip) : E.LiteralAllowed D L i B tip :=
  fun _ h_P => (anc_of_mem_pinsInEffect h_B h_P).trans h_tip

-- When `0 < L`, the blocks already marked at the pin time of `B`
-- are among those chosen before the pin step at `B`.
-- So `literalAllowed_of_pinned` covers both readings of the protocol:
-- the one in which only marked blocks restrict the pending choice,
-- and the one in which pending choices do too.
theorem decidedBy_subset_pinsInEffect (hL: 0 < L) (i: Node) (B: Block) :
    E.DecidedBy D L i (E.pinTime D L i B) ⊆ E.PinsInEffect D L i B := by
  rintro P ⟨h_pinned, h_ne, h_end⟩
  obtain ⟨-, h_child, -⟩ := pin_eq_some_iff.1 (h_pinned.pin_parent h_ne)
  refine ⟨h_pinned, h_ne, ?_, fun h_anc => ?_⟩
  · unfold endTime at h_end
    linarith
  · have := (firstChildArrival_anc_le (E := E) h_anc ⟨P, h_child⟩ i).2
    unfold endTime pinTime windowStart at h_end
    linarith

-- In the agreement theorem's situation, every honest node's pin step at `B` follows the literal
-- rule: every chain through `B` passes through all the blocks the node chose as pins before.
theorem agreement_literal (hL: 2 * d < L) {i j: Node} {B C: Block}
    (h_final: E.FinalChild D L i B C) (tip: Block) (h_tip: T.Anc B tip) :
    E.LiteralAllowed D L j B tip :=
  literalAllowed_of_pinned (agreement_pinned hL h_final.1) h_tip

end Execution
