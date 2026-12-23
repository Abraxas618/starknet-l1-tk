import pow_finality.protocol

-- # Determinism
--
-- What a node does at a time depends only on what it has seen by then.
-- This file states it for each step of the protocol: take two executions, on two block trees,
-- in which node `i` receives the same blocks at the same times up to time `t`,
-- and in which the two trees agree on those blocks
-- (the same genesis, and the same parent, work and hash for each block `i` knows by `t`)
-- (`AgreeUntil`).
-- Then `i` takes the same window start, candidate, pin and status
-- for every block whose step happens by `t`.
-- The other nodes, the delay, the blocks `i` does not know by `t`
-- and everything `i` receives after `t` play no part.
-- In particular the blocks mined after `t` may differ between the two executions.
--
-- * `AgreeUntil.candidate_eq`: the candidate of `B` depends only on what `i` receives
--   by its snapshot of `B`.
-- * `AgreeUntil.pinned_iff`: whether a block `X` that `i` knows by `t` is marked
--   depends only on what `i` receives by `t`,
--   if `t` is no earlier than its pin time of `X`'s parent.
-- * `AgreeUntil.pin_eq`: the pin of `B` depends only on what `i` receives by its pin time of `B`.
-- * `AgreeUntil.isFinal_iff`: whether a block `X` that `i` knows by `t` is final
--   depends only on what `i` receives by `t`,
--   if `t` is no earlier than its end time of `X`'s parent.
-- * `AgreeUntil.finalChild_iff`, `AgreeUntil.lockedChild_iff`:
--   the status of the pin of `B` depends only on what `i` receives by its end time of `B`.
--
-- Each theorem about `B` assumes that `B` has a child in the first tree.
-- A block with no child has no window, so there is no time by which its slot is decided:
-- the other tree may give it a child that reaches `i` later.
-- Likewise the theorems about a block `X` assume that `i` knows `X` by `t`:
-- otherwise `X` may have another parent in the other tree.
-- Of the theorems listed above, all but the candidate assume `0 ≤ D` and `0 ≤ L`,
-- so that the three times of a window come in order and after the first child.

namespace BlockTree

variable {Block: Type} {T T' : BlockTree Block} {V: Set Block}

-- The trees `T` and `T'` have the same genesis, and every block of `V` has the same parent, work
-- and hash in both.
structure AgreeOn (T T' : BlockTree Block) (V: Set Block) : Prop where
  -- The two trees have the same genesis.
  genesis: T.genesis = T'.genesis
  -- Every block of `V` has the same parent in both trees.
  parent: ∀ X ∈ V, T.parent X = T'.parent X
  -- Every block of `V` has the same work in both trees.
  work: ∀ X ∈ V, T.work X = T'.work X
  -- Every block of `V` has the same hash in both trees.
  hash: ∀ X ∈ V, T.hash X = T'.hash X

namespace AgreeOn

-- Trees that agree on `V` agree on every subset of `V`.
theorem mono {V' : Set Block} (h: T.AgreeOn T' V) (h_sub: V' ⊆ V) : T.AgreeOn T' V' :=
  ⟨h.genesis, fun X h_X => h.parent X (h_sub h_X), fun X h_X => h.work X (h_sub h_X),
    fun X h_X => h.hash X (h_sub h_X)⟩

-- A block of `V` is a child of `B` in one tree exactly when it is in the other.
theorem isChild_iff (h: T.AgreeOn T' V) {B X: Block} (h_X: X ∈ V) :
    T.IsChild B X ↔ T'.IsChild B X := by
  unfold IsChild
  rw [h.genesis, h.parent X h_X]

-- If `V` contains the parent of each of its blocks, following parents from a block of `V` takes
-- the same steps in both trees, and stays in `V`.
theorem iterate_parent (h: T.AgreeOn T' V) (h_closed: ∀ X ∈ V, T.parent X ∈ V) {X: Block}
    (h_X: X ∈ V) (n: ℕ) : T.parent^[n] X = T'.parent^[n] X ∧ T.parent^[n] X ∈ V := by
  induction n
  case zero => exact ⟨rfl, h_X⟩
  case succ n ih =>
    rw [Function.iterate_succ_apply', Function.iterate_succ_apply', ←ih.1]
    exact ⟨h.parent _ ih.2, h_closed _ ih.2⟩

-- If `V` contains the parent of each of its blocks, a block of `V` has the same ancestors in
-- both trees.
theorem anc_iff (h: T.AgreeOn T' V) (h_closed: ∀ X ∈ V, T.parent X ∈ V) {A X: Block}
    (h_X: X ∈ V) : T.Anc A X ↔ T'.Anc A X := by
  unfold Anc
  simp only [(h.iterate_parent h_closed h_X _).1]

variable [DecidableEq Block]

-- If `V` contains the parent of each of its blocks, the chain that ends at a block of `V` has the
-- same work in both trees.
theorem chainWork_eq (h: T.AgreeOn T' V) (h_closed: ∀ X ∈ V, T.parent X ∈ V) {X: Block}
    (h_X: X ∈ V) : T.chainWork X = T'.chainWork X := by
  induction X, T.genesis_anc X using Anc.induction
  case refl =>
    rw [chainWork.eq_1 T, chainWork.eq_1 T', dif_pos rfl, dif_pos h.genesis, h.work _ h_X]
  case step X _ h_ne ih =>
    rw [chainWork.eq_1 T, chainWork.eq_1 T', dif_neg h_ne, dif_neg (h.genesis ▸ h_ne),
      h.work _ h_X, ←h.parent _ h_X, ih (h_closed _ h_X)]

-- If `V` contains the parent of each of its blocks, every block has the same best work in `V` in
-- both trees.
theorem bestWork_eq (h: T.AgreeOn T' V) (h_closed: ∀ X ∈ V, T.parent X ∈ V) (X: Block) :
    T.bestWork V X = T'.bestWork V X := by
  unfold bestWork
  refine iSup_congr fun tip => iSup_congr fun h_tip => ?_
  simp only [h.anc_iff h_closed h_tip, h.chainWork_eq h_closed h_tip]

-- If `V` contains the parent of each of its blocks, a block of `V` has the same strength in `V` in
-- both trees.
theorem strength_eq (h: T.AgreeOn T' V) (h_closed: ∀ X ∈ V, T.parent X ∈ V) {X: Block}
    (h_X: X ∈ V) : T.strength V X = T'.strength V X := by
  unfold strength
  rw [h.bestWork_eq h_closed, h.hash X h_X]

-- If `V` contains the parent of each of its blocks, the strongest child of `B` in `V` is the same
-- in both trees.
theorem isStrongestChild_iff (h: T.AgreeOn T' V) (h_closed: ∀ X ∈ V, T.parent X ∈ V)
    {B X: Block} : T.IsStrongestChild V B X ↔ T'.IsStrongestChild V B X := by
  unfold IsStrongestChild
  by_cases h_X : X ∈ V
  case neg => simp [h_X]
  case pos =>
    refine and_congr (h.isChild_iff h_X) (and_congr_right fun _ => forall_congr' fun Y => ?_)
    by_cases h_Y : Y ∈ V
    case neg => simp [h_Y]
    case pos => rw [h.isChild_iff h_Y, h.strength_eq h_closed h_Y, h.strength_eq h_closed h_X]

-- If `V` contains the parent of each of its blocks, `strongestChild` is the same in both trees.
theorem strongestChild_eq (h: T.AgreeOn T' V) (h_closed: ∀ X ∈ V, T.parent X ∈ V) (B: Block) :
    T.strongestChild V B = T'.strongestChild V B :=
  Option.ext fun C => by
    rw [strongestChild_eq_some_iff, strongestChild_eq_some_iff, h.isStrongestChild_iff h_closed]

end AgreeOn

end BlockTree

namespace Execution

variable {Block Node: Type} {T T' : BlockTree Block} {d d' : ℝ}

-- Node `i` receives the same blocks at the same times in `E` and `E'` up to time `t`, and the two
-- trees agree on these blocks.
structure AgreeUntil (E: Execution T Node d) (E' : Execution T' Node d') (i: Node) (t: ℝ) :
    Prop where
  -- A block that reaches `i` by `t` in either execution reaches it at the same time in both.
  arrival: ∀ X, E.arrival i X ≤ t ∨ E'.arrival i X ≤ t → E.arrival i X = E'.arrival i X
  -- The two trees agree on the blocks that `i` knows by `t`.
  trees: T.AgreeOn T' (E.view i t)

variable {E: Execution T Node d} {E' : Execution T' Node d'} {i: Node}

-- A view contains the parent of each of its blocks.
theorem parent_mem_view {t: ℝ} : ∀ X ∈ E.view i t, T.parent X ∈ E.view i t :=
  fun X h_X => (E.h_closed i X).trans h_X

-- Node `i` first knows a child of `B`'s parent no later than a child of `B`, also when `B` is
-- genesis.
theorem firstChildArrival_parent_le_of_hasChild {B: Block} (h: T.HasChild B) :
    E.firstChildArrival i (T.parent B) ≤ E.firstChildArrival i B := by
  by_cases h_B : B = T.genesis
  case pos => rw [h_B, T.h_parent_genesis]
  case neg => exact firstChildArrival_parent_le h_B h i

-- When `0 ≤ D`, node `i` knows a block with a child at its snapshot of the block.
theorem mem_view_windowStart {D: ℝ} (hD: 0 ≤ D) {B: Block} (h: T.HasChild B) :
    B ∈ E.view i (E.windowStart D i B) := by
  obtain ⟨X, h_first⟩ := exists_isFirstChild (E := E) h i
  have h_X : X ∈ E.view i (E.windowStart D i B) := by
    change E.arrival i X ≤ E.firstChildArrival i B + D
    rw [h_first.firstChildArrival_eq]
    linarith
  have h_B := parent_mem_view X h_X
  rwa [h_first.1.2] at h_B

-- When `D < 0`, node `i` knows no child of `B` at its snapshot of `B`.
theorem not_mem_view_windowStart {D: ℝ} (hD: D < 0) {B X: Block} (h_child: T.IsChild B X) :
    X ∉ E.view i (E.windowStart D i B) := by
  intro h_X
  change E.arrival i X ≤ E.firstChildArrival i B + D at h_X
  have := firstChildArrival_le_arrival (E := E) h_child i
  linarith

-- When `0 ≤ L`, the window start of `B` is no later than its pin time.
theorem windowStart_le_pinTime {D L: ℝ} (hL: 0 ≤ L) {B: Block} :
    E.windowStart D i B ≤ E.pinTime D L i B := by
  unfold pinTime
  linarith

-- When `0 ≤ L`, the pin time of `B` is no later than its end time.
theorem pinTime_le_endTime {D L: ℝ} (hL: 0 ≤ L) {B: Block} :
    E.pinTime D L i B ≤ E.endTime D L i B := by
  unfold endTime
  linarith

-- The pin time of a block's parent is no later than the pin time of the block.
theorem pinTime_parent_le_pinTime {D L: ℝ} {B: Block} (h: T.HasChild B) :
    E.pinTime D L i (T.parent B) ≤ E.pinTime D L i B := by
  have := firstChildArrival_parent_le_of_hasChild (E := E) (i := i) h
  unfold pinTime windowStart
  linarith

-- The end time of a block's parent is no later than the end time of the block.
theorem endTime_parent_le_endTime {D L: ℝ} {B: Block} (h: T.HasChild B) :
    E.endTime D L i (T.parent B) ≤ E.endTime D L i B := by
  have := pinTime_parent_le_pinTime (E := E) (i := i) (D := D) (L := L) h
  unfold endTime
  linarith

namespace AgreeUntil

-- Agreeing up to `t` is agreeing up to every earlier time.
theorem mono {t t' : ℝ} (h: AgreeUntil E E' i t) (h_t: t' ≤ t) : AgreeUntil E E' i t' :=
  ⟨fun X h_X => h.arrival X (h_X.imp (·.trans h_t) (·.trans h_t)), h.trees.mono (view_mono h_t)⟩

-- Executions that agree up to `t` give node `i` the same view at every time up to `t`.
theorem view_eq {t t' : ℝ} (h: AgreeUntil E E' i t) (h_t: t' ≤ t) :
    E.view i t' = E'.view i t' := by
  ext X
  constructor
  · intro h_X
    change E'.arrival i X ≤ t'
    rw [←h.arrival X (.inl (h_X.trans h_t))]
    exact h_X
  · intro h_X
    change E.arrival i X ≤ t'
    rw [h.arrival X (.inr (h_X.trans h_t))]
    exact h_X

-- When `0 ≤ D`, the window start of a block `B` with a child depends only on what node `i`
-- receives by then.
theorem windowStart_eq {D: ℝ} (hD: 0 ≤ D) {B: Block} (h_child: T.HasChild B)
    (h: AgreeUntil E E' i (E.windowStart D i B)) : E.windowStart D i B = E'.windowStart D i B := by
  unfold windowStart
  congr 1
  obtain ⟨X, h_first⟩ := exists_isFirstChild (E := E) h_child i
  have h_X : X ∈ E.view i (E.windowStart D i B) := by
    change E.arrival i X ≤ E.firstChildArrival i B + D
    rw [h_first.firstChildArrival_eq]
    linarith
  have h_arrival_X := h.arrival X (.inl h_X)
  have h_first' : E'.IsFirstChild i B X := by
    refine ⟨(h.trees.isChild_iff h_X).1 h_first.1, fun Y h_child_Y => ?_⟩
    by_contra h_lt
    push_neg at h_lt
    have h_Y' : Y ∈ E'.view i (E.windowStart D i B) := by
      change E'.arrival i Y ≤ _
      rw [←h_arrival_X] at h_lt
      exact h_lt.le.trans h_X
    have h_Y : Y ∈ E.view i (E.windowStart D i B) := (h.view_eq le_rfl).symm ▸ h_Y'
    have := h_first.2 Y ((h.trees.isChild_iff h_Y).2 h_child_Y)
    rw [h.arrival Y (.inl h_Y), h_arrival_X] at this
    linarith
  rw [h_first.firstChildArrival_eq, h_first'.firstChildArrival_eq, h_arrival_X]

-- When `0 ≤ D` and `0 ≤ L`, the pin time of a block `B` with a child depends only on what node
-- `i` receives by then.
theorem pinTime_eq {D L: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) {B: Block} (h_child: T.HasChild B)
    (h: AgreeUntil E E' i (E.pinTime D L i B)) : E.pinTime D L i B = E'.pinTime D L i B := by
  unfold pinTime
  rw [windowStart_eq hD h_child (h.mono (windowStart_le_pinTime hL))]

-- When `0 ≤ D` and `0 ≤ L`, the end time of a block `B` with a child depends only on what node
-- `i` receives by then.
theorem endTime_eq {D L: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) {B: Block} (h_child: T.HasChild B)
    (h: AgreeUntil E E' i (E.endTime D L i B)) : E.endTime D L i B = E'.endTime D L i B := by
  unfold endTime
  rw [pinTime_eq hD hL h_child (h.mono (pinTime_le_endTime hL))]

end AgreeUntil

variable [DecidableEq Block]

-- When `D < 0`, no block has a candidate: its children all arrive after the snapshot.
theorem candidate_eq_none {D: ℝ} (hD: D < 0) (B: Block) : E.candidate D i B = none :=
  Option.eq_none_iff_forall_ne_some.2 fun _ h_C =>
    not_mem_view_windowStart hD (T.strongestChild_eq_some_iff.1 h_C).1
      (T.strongestChild_eq_some_iff.1 h_C).2.1

-- A block other than genesis is marked exactly when its parent is marked and it is the strongest
-- child of its parent at the pin time of the parent.
theorem pinned_iff_parent {D L: ℝ} {X: Block} (h_ne: X ≠ T.genesis) :
    E.Pinned D L i X ↔
      E.Pinned D L i (T.parent X) ∧
        T.IsStrongestChild (E.view i (E.pinTime D L i (T.parent X))) (T.parent X) X :=
  ⟨fun h => pin_eq_some_iff.1 (h.pin_parent h_ne), fun h => .child h.1 h.2⟩

namespace AgreeUntil

-- **The candidate is determined at the snapshot.**
-- The candidate child of a block `B` with a child depends only on what node `i` receives
-- by its snapshot of `B`.
-- This holds for every `D`: when `D < 0`, neither execution has a candidate.
theorem candidate_eq {D: ℝ} {B: Block} (h_child: T.HasChild B)
    (h: AgreeUntil E E' i (E.windowStart D i B)) : E.candidate D i B = E'.candidate D i B := by
  by_cases hD : 0 ≤ D
  case pos =>
    unfold candidate
    rw [←windowStart_eq hD h_child h, ←h.view_eq le_rfl]
    exact h.trees.strongestChild_eq parent_mem_view B
  case neg =>
    push_neg at hD
    rw [candidate_eq_none hD, candidate_eq_none hD]

-- **Marks are determined at the pin time.** When `0 ≤ D` and `0 ≤ L`,
-- whether node `i` marks a block `X` that it knows by `t` depends only on what it receives by `t`,
-- if `t` is no earlier than its pin time of `X`'s parent.
theorem pinned_iff {D L t: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) (h: AgreeUntil E E' i t) {X: Block}
    (h_X: X ∈ E.view i t) (h_t: E.pinTime D L i (T.parent X) ≤ t) :
    E.Pinned D L i X ↔ E'.Pinned D L i X := by
  induction X, T.genesis_anc X using BlockTree.Anc.induction
  case refl => exact iff_of_true .genesis (h.trees.genesis ▸ .genesis)
  case step X _ h_ne ih =>
    have h_child : T.HasChild (T.parent X) := ⟨X, h_ne, rfl⟩
    have h_parent := ih (parent_mem_view X h_X) ((pinTime_parent_le_pinTime h_child).trans h_t)
    have h_ne' : X ≠ T'.genesis := h.trees.genesis ▸ h_ne
    rw [pinned_iff_parent h_ne, pinned_iff_parent h_ne', ←h.trees.parent X h_X, h_parent,
      ←pinTime_eq hD hL h_child (h.mono h_t), ←(h.mono h_t).view_eq le_rfl]
    exact and_congr_right fun _ => (h.mono h_t).trees.isStrongestChild_iff parent_mem_view

-- **The pin is determined at the pin time.** When `0 ≤ D` and `0 ≤ L`, the child of a block `B`
-- with a child that node `i` pins depends only on what it receives by its pin time of `B`.
theorem pin_eq {D L: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) {B: Block} (h_child: T.HasChild B)
    (h: AgreeUntil E E' i (E.pinTime D L i B)) : E.pin D L i B = E'.pin D L i B := by
  have h_B : B ∈ E.view i (E.pinTime D L i B) :=
    view_mono (windowStart_le_pinTime hL) (mem_view_windowStart hD h_child)
  have h_pinned := pinned_iff hD hL h h_B (pinTime_parent_le_pinTime h_child)
  refine Option.ext fun C => ?_
  rw [pin_eq_some_iff, pin_eq_some_iff, h_pinned, ←pinTime_eq hD hL h_child h,
    ←h.view_eq le_rfl, h.trees.isStrongestChild_iff parent_mem_view]

-- When `0 ≤ D` and `0 ≤ L`, condition (c) for a block `B` with a child and a child `C` that node
-- `i` knows at its snapshot of `B` depends only on what `i` receives by its end time of `B`.
theorem noStrongerRival_iff {D L: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) {B C: Block} (h_child: T.HasChild B)
    (h: AgreeUntil E E' i (E.endTime D L i B)) (h_C: C ∈ E.view i (E.windowStart D i B)) :
    E.NoStrongerRival D L i B C ↔ E'.NoStrongerRival D L i B C := by
  have h_start : E.windowStart D i B ≤ E.endTime D L i B :=
    (windowStart_le_pinTime hL).trans (pinTime_le_endTime hL)
  have h_trees_start := (h.mono h_start).trees
  unfold NoStrongerRival
  rw [←endTime_eq hD hL h_child h, ←windowStart_eq hD h_child (h.mono h_start),
    ←h.view_eq le_rfl, ←(h.mono h_start).view_eq le_rfl]
  refine forall_congr' fun Y => ?_
  by_cases h_Y : Y ∈ E.view i (E.endTime D L i B)
  case neg => simp [h_Y]
  case pos =>
    rw [h.trees.isChild_iff h_Y, h.trees.strength_eq parent_mem_view h_Y,
      h_trees_start.strength_eq parent_mem_view h_C]

-- When `0 ≤ D` and `0 ≤ L`,
-- and whether a block `B` with a child is final is the same in both executions,
-- whether node `i` marks `C` final as the child of `B` depends only on what it receives
-- by its end time of `B`.
theorem finalChild_iff_of_isFinal_iff {D L: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) {B C: Block}
    (h_child: T.HasChild B) (h_B: E.IsFinal D L i B ↔ E'.IsFinal D L i B)
    (h: AgreeUntil E E' i (E.endTime D L i B)) :
    E.FinalChild D L i B C ↔ E'.FinalChild D L i B C := by
  have h_start : E.windowStart D i B ≤ E.endTime D L i B :=
    (windowStart_le_pinTime hL).trans (pinTime_le_endTime hL)
  have h_candidate := candidate_eq h_child (h.mono h_start)
  unfold FinalChild
  rw [h_B, pin_eq hD hL h_child (h.mono (pinTime_le_endTime hL)), h_candidate]
  refine and_congr_right fun _ => and_congr_right fun _ => and_congr_right fun h_C => ?_
  have h_C_mem := (T.strongestChild_eq_some_iff.1 (h_candidate.trans h_C)).2.1
  exact noStrongerRival_iff hD hL h_child h h_C_mem

-- **Finality is determined at the parent's end time.** When `0 ≤ D` and `0 ≤ L`,
-- whether node `i` marks final a block `X` that it knows by `t` depends only on what it receives
-- by `t`, if `t` is no earlier than its end time of `X`'s parent.
theorem isFinal_iff {D L t: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) (h: AgreeUntil E E' i t) {X: Block}
    (h_X: X ∈ E.view i t) (h_t: E.endTime D L i (T.parent X) ≤ t) :
    E.IsFinal D L i X ↔ E'.IsFinal D L i X := by
  induction X, T.genesis_anc X using BlockTree.Anc.induction
  case refl => exact iff_of_true .genesis (h.trees.genesis ▸ .genesis)
  case step X _ h_ne ih =>
    have h_child : T.HasChild (T.parent X) := ⟨X, h_ne, rfl⟩
    have h_parent := ih (parent_mem_view X h_X) ((endTime_parent_le_endTime h_child).trans h_t)
    have h_ne' : X ≠ T'.genesis := h.trees.genesis ▸ h_ne
    rw [Execution.isFinal_iff h_ne, Execution.isFinal_iff h_ne', ←h.trees.parent X h_X]
    exact finalChild_iff_of_isFinal_iff hD hL h_child h_parent (h.mono h_t)

-- **The status of a pin is determined at the end time.** When `0 ≤ D` and `0 ≤ L`,
-- whether node `i` marks `C` final as the child of a block `B` with a child
-- depends only on what it receives by its end time of `B`.
theorem finalChild_iff {D L: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) {B C: Block} (h_child: T.HasChild B)
    (h: AgreeUntil E E' i (E.endTime D L i B)) :
    E.FinalChild D L i B C ↔ E'.FinalChild D L i B C := by
  have h_B : B ∈ E.view i (E.endTime D L i B) :=
    view_mono ((windowStart_le_pinTime hL).trans (pinTime_le_endTime hL))
      (mem_view_windowStart hD h_child)
  have h_final := isFinal_iff hD hL h h_B (endTime_parent_le_endTime h_child)
  exact finalChild_iff_of_isFinal_iff hD hL h_child h_final h

-- When `0 ≤ D` and `0 ≤ L`, whether node `i` marks `C` locked as the child of a block `B` with a
-- child depends only on what it receives by its end time of `B`.
theorem lockedChild_iff {D L: ℝ} (hD: 0 ≤ D) (hL: 0 ≤ L) {B C: Block} (h_child: T.HasChild B)
    (h: AgreeUntil E E' i (E.endTime D L i B)) :
    E.LockedChild D L i B C ↔ E'.LockedChild D L i B C := by
  unfold LockedChild
  rw [pin_eq hD hL h_child (h.mono (pinTime_le_endTime hL)), finalChild_iff hD hL h_child h]

end AgreeUntil

end Execution
