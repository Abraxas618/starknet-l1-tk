import pow_finality.protocol

-- # Agreement
--
-- The main theorem, `agreement`: if an honest node marks a child `C` of `B` final,
-- then every honest node pins `C` for `B`, whether its own pin ends up final or locked.
-- It holds whenever `2 * d < L`, for every block tree and every execution,
-- so with no honest-majority assumption.
-- The file also proves its corollaries.
--
-- The overview in `pow_finality.lean` explains the proof.
-- It has two parts here: `strongest_at_pin` is the argument at one block,
-- and `agreement_pinned` applies it to every block from genesis to `B` by induction.

namespace Execution

variable {Block Node: Type} [DecidableEq Block] {T: BlockTree Block} {d: ℝ} {E: Execution T Node d}
    {D L: ℝ}

-- The step of the proof at one block.
-- When `2 * d < L`,
-- if node `i` has `C` as its candidate for `B` and no stronger rival at its end time,
-- then `C` is the strongest child of `B` in node `j`'s view at `j`'s pin time.
-- This holds whether or not `j` has marked `B`.
theorem strongest_at_pin (hL: 2 * d < L) {i j: Node} {B C: Block}
    (h_candidate: E.candidate D i B = some C) (h_rival: E.NoStrongerRival D L i B C) :
    T.IsStrongestChild (E.view j (E.pinTime D L j B)) B C := by
  obtain ⟨h_child, h_C, _⟩ := T.strongestChild_eq_some_iff.1 h_candidate
  have h_window : T.HasChild B := ⟨C, h_child⟩
  have h_start_pin : E.view i (E.windowStart D i B) ⊆ E.view j (E.pinTime D L j B) :=
    view_windowStart_subset_view_pinTime hL h_window i j
  have h_pin_end : E.view j (E.pinTime D L j B) ⊆ E.view i (E.endTime D L i B) :=
    view_pinTime_subset_view_endTime hL h_window i j
  refine ⟨h_child, h_start_pin h_C, fun Y h_child_Y h_Y h_ne => lt_of_le_of_ne ?_
    (BlockTree.strength_ne h_ne)⟩
  calc T.strength _ Y
    _ ≤ T.strength _ Y := strength_mono (T.bestWork_mono h_pin_end)
    _ ≤ T.strength _ C := h_rival Y h_child_Y (h_pin_end h_Y) h_ne
    _ ≤ T.strength _ C := strength_mono (T.bestWork_mono h_start_pin)

-- When `2 * d < L`, a block final at node `i` is marked at node `j`.
theorem agreement_pinned (hL: 2 * d < L) {i j: Node} {B: Block} (h: E.IsFinal D L i B) :
    E.Pinned D L j B := by
  induction h
  case genesis => exact .genesis
  case child B C _ _ h_candidate h_rival ih =>
    exact .child ih (strongest_at_pin hL h_candidate h_rival)

-- **Agreement.** If an honest node `i` marks `C` final as the child of `B`, then every honest node
-- `j` pins `C` for `B`.
theorem agreement (hL: 2 * d < L) {i j: Node} {B C: Block} (h_final: E.FinalChild D L i B C) :
    E.pin D L j B = some C := by
  obtain ⟨h_final_B, _, h_candidate, h_rival⟩ := h_final
  exact pin_eq_some_iff.2 ⟨agreement_pinned hL h_final_B, strongest_at_pin hL h_candidate h_rival⟩

-- If an honest node marks `C` final as the child of `B`, every honest node marks `C` for `B`,
-- either final or locked.
theorem agreement_final_or_locked (hL: 2 * d < L) {i j: Node} {B C: Block}
    (h_final: E.FinalChild D L i B C) : E.FinalChild D L j B C ∨ E.LockedChild D L j B C :=
  or_iff_not_imp_left.2 fun h => ⟨agreement hL h_final, h⟩

-- Two honest nodes never mark different children of the same block final.
theorem final_unique (hL: 2 * d < L) {i j: Node} {B C C' : Block}
    (h_final: E.FinalChild D L i B C) (h_final' : E.FinalChild D L j B C') : C = C' :=
  Option.some_inj.1 ((agreement hL h_final).symm.trans h_final'.2.1)

-- No honest node locks a child of `B` other than the one another honest node marks final.
theorem no_conflicting_lock (hL: 2 * d < L) {i j: Node} {B C C' : Block}
    (h_final: E.FinalChild D L i B C) (h_locked: E.LockedChild D L j B C') : C' = C :=
  Option.some_inj.1 (h_locked.1.symm.trans (agreement hL h_final))

-- If an honest node marks a child of `B` final, every honest node pins, for every strict ancestor
-- `A` of `B`, the child of `A` on `B`'s chain.
theorem agreement_ancestors (hL: 2 * d < L) {i j: Node} {A B C: Block}
    (h_final: E.FinalChild D L i B C) (h_strict: T.StrictAnc A B) :
    ∃ Z, E.pin D L j A = some Z ∧ T.Anc Z B := by
  obtain ⟨Z, h_anc, h_Z, rfl⟩ := h_strict.exists_isChild
  exact ⟨Z, (agreement_pinned hL h_final.1).pin_parent_of_anc h_anc h_Z, h_anc⟩

end Execution
