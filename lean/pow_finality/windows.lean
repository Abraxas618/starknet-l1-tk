import pow_finality.execution

-- # Windows
--
-- Each node decides on the children of a block `B` in a window of time.
-- Let `f_i(B)` be the time the node first learns of a child of `B`.
-- A window of length `2 * L` starts `D` after the first child arrives,
-- at `s_i(B) = f_i(B) + D`, with a snapshot;
-- the node pins a child `L` after that at `m_i(B) = s_i(B) + L` and decides at
-- `e_i(B) = m_i(B) + L`.
-- The parameters `D` and `L` are the same for all nodes. A block with no child has no window.
--
-- This file defines the arrival of the first child and the three times of the window,
-- and proves the timing facts the agreement proof needs:
-- the windows of two nodes start at most `d` apart, so when `2 * d < L`,
-- what one node knows at its snapshot another knows at its pin time,
-- and what one node knows at its pin time another knows at its decision time.
-- The overview in `pow_finality.lean` works this through with numbers.

namespace Execution

variable {Block Node: Type} {T: BlockTree Block} {d: ℝ} (E: Execution T Node d)

-- `X` is a child of `B` that node `i` knows no later than any other child of `B`.
def IsFirstChild (i: Node) (B X: Block) : Prop :=
  T.IsChild B X ∧ ∀ Y, T.IsChild B Y → E.arrival i X ≤ E.arrival i Y

-- The time `f_i(B)` when node `i` first knows a child of `B`,
-- which is the arrival of a first child (`IsFirstChild.firstChildArrival_eq`).
-- If `B` has no child, it has no window, the value is 0, and nothing depends on it.
noncomputable def firstChildArrival (i: Node) (B: Block) : ℝ :=
  sInf (E.arrival i '' {X | T.IsChild B X})

-- The start `s_i(B)` of node `i`'s window for `B`, `D` after `i` first knows a child of `B`. At
-- this time `i` takes the snapshot: it records the candidate child of `B`.
noncomputable def windowStart (D: ℝ) (i: Node) (B: Block) : ℝ := E.firstChildArrival i B + D

-- The pin time `m_i(B)`, when node `i` chooses its pending child of `B`.
noncomputable def pinTime (D L: ℝ) (i: Node) (B: Block) : ℝ := E.windowStart D i B + L

-- The end time `e_i(B)`, when node `i` marks its pending child of `B` final or locked.
noncomputable def endTime (D L: ℝ) (i: Node) (B: Block) : ℝ := E.pinTime D L i B + L

variable {E}

-- Node `i` first knows a child of `B` when any first child arrives.
theorem IsFirstChild.firstChildArrival_eq {i: Node} {B X: Block} (h: E.IsFirstChild i B X) :
    E.firstChildArrival i B = E.arrival i X :=
  IsLeast.csInf_eq ⟨⟨X, h.1, rfl⟩, by rintro _ ⟨Y, h_child, rfl⟩; exact h.2 Y h_child⟩

-- If `B` has a child, some child of `B` reaches node `i` first. Here the finiteness of views is
-- used: the children of `B` that `i` knows by the arrival of one of them are finitely many.
theorem exists_isFirstChild {B: Block} (h: T.HasChild B) (i: Node) :
    ∃ X, E.IsFirstChild i B X := by
  obtain ⟨X₀, h_child₀⟩ := h
  have h_finite : {Y | T.IsChild B Y ∧ Y ∈ E.view i (E.arrival i X₀)}.Finite :=
    (E.h_finite i (E.arrival i X₀)).subset fun _ h_Y => h_Y.2
  obtain ⟨X, ⟨h_child, h_le⟩, h_min⟩ :=
    Set.exists_min_image _ (E.arrival i) h_finite ⟨X₀, h_child₀, le_refl (E.arrival i X₀)⟩
  refine ⟨X, h_child, fun Y h_child_Y => ?_⟩
  rcases le_total (E.arrival i Y) (E.arrival i X₀) with h_Y | h_Y
  · exact h_min Y ⟨h_child_Y, h_Y⟩
  · exact h_le.trans h_Y

-- Node `i` first knows a child of `B` no later than the arrival of any child.
theorem firstChildArrival_le_arrival {B X: Block} (h_child: T.IsChild B X) (i: Node) :
    E.firstChildArrival i B ≤ E.arrival i X := by
  obtain ⟨X₀, h_first⟩ := exists_isFirstChild ⟨X, h_child⟩ i
  exact h_first.firstChildArrival_eq.trans_le (h_first.2 X h_child)

-- Two nodes first know a child of the same block at most `d` apart.
theorem firstChildArrival_le_firstChildArrival_add {B: Block} (h: T.HasChild B) (i j: Node) :
    E.firstChildArrival j B ≤ E.firstChildArrival i B + d := by
  obtain ⟨X, h_first⟩ := exists_isFirstChild h i
  calc E.firstChildArrival j B
    _ ≤ E.arrival j X := firstChildArrival_le_arrival h_first.1 j
    _ ≤ E.arrival i X + d := E.h_network i j X
    _ = E.firstChildArrival i B + d := by rw [h_first.firstChildArrival_eq]

-- If `B` has a child, node `i` first knows a child of `B`'s parent no later than one of `B`.
theorem firstChildArrival_parent_le {B: Block} (h_B: B ≠ T.genesis) (h: T.HasChild B) (i: Node) :
    E.firstChildArrival i (T.parent B) ≤ E.firstChildArrival i B := by
  obtain ⟨X, h_first⟩ := exists_isFirstChild h i
  rw [h_first.firstChildArrival_eq]
  exact (firstChildArrival_le_arrival ⟨h_B, rfl⟩ i).trans (h_first.1.2 ▸ E.h_closed i X)

-- If `B` has a child, so does each of its ancestors, and node `i` first knows a child of each
-- ancestor no later than one of `B`.
theorem firstChildArrival_anc_le {A B: Block} (h_anc: T.Anc A B) (h: T.HasChild B) (i: Node) :
    T.HasChild A ∧ E.firstChildArrival i A ≤ E.firstChildArrival i B := by
  induction B, h_anc using BlockTree.Anc.induction
  case refl => exact ⟨h, le_rfl⟩
  case step B _ h_B ih =>
    obtain ⟨h_A, h_le⟩ := ih ⟨B, h_B, rfl⟩
    exact ⟨h_A, h_le.trans (firstChildArrival_parent_le h_B h i)⟩

-- When `2 * d < L`, the start of node `i`'s window for `B` plus `d` is before node `j`'s pin time
-- of `B`.
theorem windowStart_add_lt_pinTime {D L: ℝ} (hL: 2 * d < L) {B: Block} (h: T.HasChild B)
    (i j: Node) : E.windowStart D i B + d < E.pinTime D L j B := by
  have := firstChildArrival_le_firstChildArrival_add (E := E) h j i
  unfold pinTime windowStart
  linarith

-- When `2 * d < L`, node `j`'s pin time of `B` plus `d` is before node `i`'s end time of `B`.
theorem pinTime_add_lt_endTime {D L: ℝ} (hL: 2 * d < L) {B: Block} (h: T.HasChild B)
    (i j: Node) : E.pinTime D L j B + d < E.endTime D L i B := by
  have := firstChildArrival_le_firstChildArrival_add (E := E) h i j
  unfold endTime pinTime windowStart
  linarith

-- When `2 * d < L`, what node `i` knows at its snapshot of `B`, node `j` knows at its pin time of
-- `B`.
theorem view_windowStart_subset_view_pinTime {D L: ℝ} (hL: 2 * d < L) {B: Block}
    (h: T.HasChild B) (i j: Node) :
    E.view i (E.windowStart D i B) ⊆ E.view j (E.pinTime D L j B) :=
  (view_network i j _).trans (view_mono (windowStart_add_lt_pinTime hL h i j).le)

-- When `2 * d < L`, what node `j` knows at its pin time of `B`, node `i` knows at its end time of
-- `B`.
theorem view_pinTime_subset_view_endTime {D L: ℝ} (hL: 2 * d < L) {B: Block}
    (h: T.HasChild B) (i j: Node) :
    E.view j (E.pinTime D L j B) ⊆ E.view i (E.endTime D L i B) :=
  (view_network j i _).trans (view_mono (pinTime_add_lt_endTime hL h i j).le)

end Execution
