import pow_finality.strength
import pow_finality.windows

-- # The protocol
--
-- This file defines what node `i` does in the slot of each block `B`.
-- The overview in `pow_finality.lean` explains the steps; here is where each one lives:
--
-- * `candidate`: the strongest child of `B` in `i`'s view at the snapshot time `s_i(B)`.
--   Its strength then is `W`.
-- * `pin`: the pending child, the strongest child of `B` in `i`'s view at the pin time `m_i(B)`.
--   It exists only if `B` is genesis or itself a pin of `i`, which may still be pending then.
-- * `Pinned`: the blocks that `i` marks, final or locked.
--   These are genesis and the pin of each marked block.
-- * `NoStrongerRival`: condition (c).
--   `IsFinal` and `FinalChild`: the pin that meets conditions (a), (b) and (c) is final.
-- * `LockedChild`: a pin that is not final is locked.
--
-- Everything here is a function of the execution:
-- what a node does is determined by what it knows and when.
-- So no execution can fail to follow the protocol, and the theorems speak about every execution.
-- Pins never change.

namespace Execution

variable {Block Node: Type} [DecidableEq Block] {T: BlockTree Block} {d: ℝ} (E: Execution T Node d)

-- The candidate child of `B` at node `i`: the strongest child in `i`'s view at the snapshot.
noncomputable def candidate (D: ℝ) (i: Node) (B: Block) : Option Block :=
  T.strongestChild (E.view i (E.windowStart D i B)) B

-- `X` is marked (final or locked) at node `i`. Genesis is marked, and when `B` is marked, the
-- strongest child of `B` in `i`'s view at the pin time of `B` is marked.
inductive Pinned (D L: ℝ) (i: Node) : Block → Prop
  -- Genesis is marked.
  | genesis : Pinned D L i T.genesis
  -- The pending child of a marked block is marked.
  | child {B C: Block} :
      Pinned D L i B → T.IsStrongestChild (E.view i (E.pinTime D L i B)) B C → Pinned D L i C

-- The child of `B` that node `i` marks, if any: the strongest child of `B` in `i`'s view at the
-- pin time, provided `B` is marked itself.
open Classical in
noncomputable def pin (D L: ℝ) (i: Node) (B: Block) : Option Block :=
  if E.Pinned D L i B then T.strongestChild (E.view i (E.pinTime D L i B)) B else none

-- Condition (c) of finality for the child `C` of `B` at node `i`:
-- at the end time, no other child of `B` that `i` knows is stronger than `C` was at the snapshot.
-- When `C` is the candidate, its strength at the snapshot is `W`.
def NoStrongerRival (D L: ℝ) (i: Node) (B C: Block) : Prop :=
  ∀ Y, T.IsChild B Y → Y ∈ E.view i (E.endTime D L i B) → Y ≠ C →
    T.strength (E.view i (E.endTime D L i B)) Y ≤ T.strength (E.view i (E.windowStart D i B)) C

-- `X` is final at node `i`.
-- Genesis is final, and the child `C` that `i` marks for `B` is final if
-- (a) `B` is final, (b) `C` is the candidate, and (c) no rival child is stronger.
-- It has no time argument: the status of `B` is settled at the end time of `B`'s parent,
-- which is no later than the end time of `B` (`firstChildArrival_parent_le`),
-- and it never changes.
inductive IsFinal (D L: ℝ) (i: Node) : Block → Prop
  -- Genesis is final.
  | genesis : IsFinal D L i T.genesis
  -- The pinned child `C` of a final block `B` is final when it is the candidate and has no
  -- stronger rival.
  | child {B C: Block} :
      IsFinal D L i B → E.pin D L i B = some C → E.candidate D i B = some C →
        E.NoStrongerRival D L i B C → IsFinal D L i C

-- Node `i` marks `C` final as the child of `B`.
def FinalChild (D L: ℝ) (i: Node) (B C: Block) : Prop :=
  E.IsFinal D L i B ∧ E.pin D L i B = some C ∧ E.candidate D i B = some C ∧
    E.NoStrongerRival D L i B C

-- Node `i` marks `C` locked as the child of `B`: it pins `C` for `B`, and `C` is not final.
def LockedChild (D L: ℝ) (i: Node) (B C: Block) : Prop :=
  E.pin D L i B = some C ∧ ¬ E.FinalChild D L i B C

variable {E} {D L: ℝ}

-- Node `i` pins `C` for `B` exactly when `B` is marked and `C` is the strongest child of `B` at
-- the pin time.
theorem pin_eq_some_iff {i: Node} {B C: Block} :
    E.pin D L i B = some C ↔
      E.Pinned D L i B ∧ T.IsStrongestChild (E.view i (E.pinTime D L i B)) B C := by
  unfold pin
  split_ifs with h <;> simp [h, T.strongestChild_eq_some_iff]

-- A marked block other than genesis is the pin of its parent.
theorem Pinned.pin_parent {i: Node} {X: Block} (h: E.Pinned D L i X) (h_ne: X ≠ T.genesis) :
    E.pin D L i (T.parent X) = some X := by
  cases h
  case genesis => exact absurd rfl h_ne
  case child B h_B h_strongest =>
    rw [h_strongest.1.2]
    exact pin_eq_some_iff.2 ⟨h_B, h_strongest⟩

-- If `B` is marked, every block `Z` of `B`'s chain other than genesis is the pin of its parent.
theorem Pinned.pin_parent_of_anc {i: Node} {B Z: Block} (h_B: E.Pinned D L i B)
    (h_anc: T.Anc Z B) (h_Z: Z ≠ T.genesis) : E.pin D L i (T.parent Z) = some Z := by
  induction B, h_anc using BlockTree.Anc.induction
  case refl => exact h_B.pin_parent h_Z
  case step B _ h_genesis ih => exact ih (pin_eq_some_iff.1 (h_B.pin_parent h_genesis)).1

-- A block without a child has no window, so it has neither a candidate nor a pin.
theorem no_window {i: Node} {B: Block} (h: ¬ T.HasChild B) :
    E.candidate D i B = none ∧ E.pin D L i B = none := by
  have h_none : ∀ V, T.strongestChild V B = none := fun V =>
    Option.eq_none_iff_forall_ne_some.2 fun C h_C => h ⟨C, (T.strongestChild_eq_some_iff.1 h_C).1⟩
  exact ⟨h_none _, by rw [pin, h_none, ite_self]⟩

-- A block other than genesis is final exactly when it is marked final as the child of its parent.
theorem isFinal_iff {i: Node} {X: Block} (h: X ≠ T.genesis) :
    E.IsFinal D L i X ↔ E.FinalChild D L i (T.parent X) X := by
  constructor
  · intro h_final
    cases h_final
    case genesis => exact absurd rfl h
    case child B h_B h_pin h_candidate h_rival =>
      rw [(pin_eq_some_iff.1 h_pin).2.1.2]
      exact ⟨h_B, h_pin, h_candidate, h_rival⟩
  · exact fun ⟨h_B, h_pin, h_candidate, h_rival⟩ => .child h_B h_pin h_candidate h_rival

-- A final block is marked.
theorem IsFinal.pinned {i: Node} {X: Block} (h: E.IsFinal D L i X) : E.Pinned D L i X := by
  cases h
  case genesis => exact .genesis
  case child h_pin _ _ => exact .child (pin_eq_some_iff.1 h_pin).1 (pin_eq_some_iff.1 h_pin).2

end Execution
