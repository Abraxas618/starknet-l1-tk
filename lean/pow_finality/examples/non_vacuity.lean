import pow_finality.agreement

-- # Non-vacuity
--
-- The agreement theorem assumes that some node marks a child final.
-- This file shows that the assumption can hold where the theorem says something:
-- with two nodes and a positive delay, one node marks a child final,
-- while it knows a weaker rival child, and the other node only locks it.
-- No theorem depends on this file.
--
-- The example has four blocks: genesis `0` and its children `1`, `2` and `3`,
-- with work 1, 2, 3 and 1, and hash equal to the block's number.
-- So of the children that a node knows, the one with the most work is the strongest.
-- There are two nodes, `false` and `true`, with `d = 1`, `D = 0` and `L = 3`.
-- Both know `0`, `1` and `3` from time 0,
-- so both take the snapshot for genesis at time 0, pin at 3 and decide at 6.
-- Block `2` reaches node `true` at time 6 and node `false` at time 7.
-- Neither node knows `2` at its pin time, so both pin `1`, the stronger of `1` and `3`.
-- Node `true` knows `2` when it decides, so it locks `1`.
-- Node `false` does not: the only rival it knows then is the weaker `3`, so it marks `1` final.

namespace NonVacuity

-- Genesis `0` with three children, `1`, `2` and `3`.
def tree : BlockTree (Fin 4) where
  genesis := 0
  parent := fun _ => 0
  height := fun X => if X = 0 then 0 else 1
  work := ![1, 2, 3, 1]
  hash := Fin.val
  h_parent_genesis := rfl
  h_height_genesis := rfl
  h_height_parent := by decide
  h_hash_injective := Fin.val_injective

-- The time at which node `i` first knows `X`: time 0 for `0`, `1` and `3`, and for `2` time 6 at
-- node `true` and time 7 at node `false`.
noncomputable def arrival (i: Bool) (X: Fin 4) : ℝ :=
  if X = 2 then (if i then 6 else 7) else 0

-- Every block arrives at time 0 or later.
theorem arrival_nonneg (i: Bool) (X: Fin 4) : 0 ≤ arrival i X := by
  unfold arrival
  split_ifs <;> norm_num

-- Two nodes with delay 1.
noncomputable def execution : Execution tree Bool 1 where
  arrival := arrival
  h_closed := fun i X => arrival_nonneg i X
  h_network := by
    intro i j X
    unfold arrival
    split_ifs <;> norm_num
  h_finite := fun _ _ => Set.toFinite _

-- A child of genesis other than `1` is `2` or `3`.
theorem eq_two_or_three_of_isChild {Y: Fin 4} (h_child: tree.IsChild 0 Y) (h_ne: Y ≠ 1) :
    Y = 2 ∨ Y = 3 := by
  have h_genesis : Y ≠ 0 := h_child.1
  omega

-- The chain of a child of genesis has the work of the child and of genesis, which is 1.
theorem chainWork_of_ne_genesis {X: Fin 4} (h: X ≠ tree.genesis) :
    tree.chainWork X = tree.work X + 1 := by
  rw [BlockTree.chainWork, dif_neg h, BlockTree.chainWork,
    dif_pos (show tree.parent X = tree.genesis from rfl)]
  rfl

-- A child `X` of genesis is weaker in any view than a child `Y` with more work in a view with
-- `Y`: the only chain through a child of genesis is its own.
theorem strength_lt_strength (V: Set (Fin 4)) {V' : Set (Fin 4)} {X Y: Fin 4} (h_X: X ≠ 0)
    (h_Y: Y ≠ 0) (h_mem: Y ∈ V') (h_work: tree.work X < tree.work Y) :
    tree.strength V X < tree.strength V' Y := by
  have h_le : tree.bestWork V X ≤ tree.chainWork X := by
    refine iSup₂_le fun tip _ => iSup_le fun ⟨n, h_anc⟩ => ?_
    cases n
    case zero =>
      obtain rfl : tip = X := h_anc
      exact le_rfl
    case succ n => exact absurd (h_anc.symm.trans (Function.iterate_fixed rfl n)) h_X
  refine Prod.Lex.lt_iff.2 (Or.inl (h_le.trans_lt
    (lt_of_lt_of_le ?_ (BlockTree.le_bestWork h_mem (.refl Y)))))
  rw [chainWork_of_ne_genesis h_X, chainWork_of_ne_genesis h_Y]
  exact_mod_cast Nat.add_lt_add_right h_work 1

-- Both nodes know every block other than `2` from time 0 on.
theorem mem_view_of_ne_two {i: Bool} {X: Fin 4} {time: ℝ} (h: X ≠ 2) (h_time: 0 ≤ time) :
    X ∈ execution.view i time := by
  change arrival i X ≤ time
  rwa [arrival, if_neg h]

-- Node `true` knows `2` from time 6 on, and node `false` from time 7 on.
theorem two_mem_view_iff {i: Bool} {time: ℝ} :
    2 ∈ execution.view i time ↔ (if i then 6 else 7) ≤ time := by
  change arrival i 2 ≤ time ↔ _
  rw [arrival, if_pos rfl]

-- Both nodes first know a child of genesis at time 0, when they know `1`.
theorem firstChildArrival_zero (i: Bool) : execution.firstChildArrival i 0 = 0 := by
  have h_first : execution.IsFirstChild i 0 1 :=
    ⟨⟨by decide, rfl⟩, fun Y _ => arrival_nonneg i Y⟩
  rw [h_first.firstChildArrival_eq]
  change arrival i 1 = 0
  rw [arrival, if_neg (by decide)]

-- The windows of both nodes for genesis start at time 0, with the snapshot.
theorem windowStart_zero (i: Bool) : execution.windowStart 0 i 0 = 0 := by
  rw [Execution.windowStart, firstChildArrival_zero, add_zero]

-- Both nodes pin a child of genesis at time 3.
theorem pinTime_zero (i: Bool) : execution.pinTime 0 3 i 0 = 3 := by
  rw [Execution.pinTime, windowStart_zero, zero_add]

-- Both nodes decide on their pin for genesis at time 6.
theorem endTime_zero (i: Bool) : execution.endTime 0 3 i 0 = 6 := by
  rw [Execution.endTime, pinTime_zero]
  norm_num

-- From time 0 until time 6, `1` is the strongest child of genesis at both nodes: the only other
-- child they know is `3`, which has less work.
theorem isStrongestChild_one {i: Bool} {time: ℝ} (h_time: 0 ≤ time) (h_lt: time < 6) :
    tree.IsStrongestChild (execution.view i time) 0 1 := by
  have h_one : 1 ∈ execution.view i time := mem_view_of_ne_two (by decide) h_time
  refine ⟨⟨by decide, rfl⟩, h_one, fun Y h_child h_Y h_ne => ?_⟩
  obtain rfl | rfl := eq_two_or_three_of_isChild h_child h_ne
  · rw [two_mem_view_iff] at h_Y
    split_ifs at h_Y <;> linarith
  · exact strength_lt_strength _ (by decide) (by decide) h_one (by decide)

-- Both nodes pin `1`.
theorem pin_eq_one (i: Bool) : execution.pin 0 3 i 0 = some 1 := by
  rw [Execution.pin_eq_some_iff, pinTime_zero]
  exact ⟨.genesis, isStrongestChild_one (by norm_num) (by norm_num)⟩

-- **Non-vacuity.** There is a block tree and an execution with two nodes and `2 * d < L`
-- in which one node marks a child `C` of a block `B` final
-- while it knows another child `C'` of `B` at its end time,
-- and the other node pins `C` and marks it locked.
theorem finalChild_possible :
    ∃ (T: BlockTree (Fin 4)) (E: Execution T Bool 1) (B C C' : Fin 4),
      2 * (1: ℝ) < 3 ∧ E.FinalChild 0 3 false B C ∧ E.LockedChild 0 3 true B C ∧
        T.IsChild B C' ∧ C' ≠ C ∧ C' ∈ E.view false (E.endTime 0 3 false B) := by
  have h_candidate : execution.candidate 0 false 0 = some 1 := by
    rw [Execution.candidate, windowStart_zero, BlockTree.strongestChild_eq_some_iff]
    exact isStrongestChild_one le_rfl (by norm_num)
  have h_one : 1 ∈ execution.view false (execution.windowStart 0 false 0) :=
    mem_view_of_ne_two (by decide) (windowStart_zero false).ge
  have h_rival : execution.NoStrongerRival 0 3 false 0 1 := by
    intro Y h_child h_Y h_ne
    obtain rfl | rfl := eq_two_or_three_of_isChild h_child h_ne
    · rw [endTime_zero, two_mem_view_iff] at h_Y
      norm_num at h_Y
    · exact (strength_lt_strength _ (by decide) (by decide) h_one (by decide)).le
  have h_two : 2 ∈ execution.view true (execution.endTime 0 3 true 0) := by
    rw [endTime_zero, two_mem_view_iff]
    norm_num
  have h_three : 3 ∈ execution.view false (execution.endTime 0 3 false 0) := by
    rw [endTime_zero]
    exact mem_view_of_ne_two (by decide) (by norm_num)
  exact ⟨tree, execution, 0, 1, 3, by norm_num, ⟨.genesis, pin_eq_one false, h_candidate, h_rival⟩,
    ⟨pin_eq_one true, fun h_final => (h_final.2.2.2 2 ⟨by decide, rfl⟩ h_two (by decide)).not_gt
      (strength_lt_strength _ (by decide) (by decide) h_two (by decide))⟩,
    ⟨by decide, rfl⟩, by decide, h_three⟩

end NonVacuity
