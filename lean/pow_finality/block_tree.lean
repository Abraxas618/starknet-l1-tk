import Mathlib.Logic.Function.Iterate
import Mathlib.Tactic

-- # The block tree
--
-- The blocks that the honest nodes eventually learn,
-- mined by anyone (an honest node or the attacker), form a tree rooted at genesis.
-- Blocks the attacker withholds forever are left out, since they never affect an honest node.
-- Each block has a parent, a height, an amount of work and a hash, and no two blocks share a hash.
--
-- This file defines the tree, children (`IsChild`), ancestry (`Anc`, `StrictAnc`),
-- the total work of the chain that ends at a block (`chainWork`),
-- and the facts about them that the proofs use.
--
-- A chain is named by its tip: the chain of tip `tip` is the set of blocks `A` with `Anc A tip`.

-- A tree of blocks rooted at `genesis`. Genesis is its own parent, and every other block is one
-- higher than its parent, so following parents always reaches genesis (`genesis_anc`).
structure BlockTree (Block: Type) where
  -- The root of the tree.
  genesis: Block
  -- The parent of each block. Genesis is its own parent.
  parent: Block → Block
  -- The number of steps from a block down to genesis.
  height: Block → ℕ
  -- The work of a single block.
  work: Block → ℕ
  -- The hash of a block, which breaks ties between blocks of equal work.
  hash: Block → ℕ
  -- Genesis is its own parent.
  h_parent_genesis: parent genesis = genesis
  -- Genesis has height 0.
  h_height_genesis: height genesis = 0
  -- Every block other than genesis is one higher than its parent.
  h_height_parent: ∀ X, X ≠ genesis → height X = height (parent X) + 1
  -- No two blocks have the same hash.
  h_hash_injective: Function.Injective hash

namespace BlockTree

variable {Block: Type} (T: BlockTree Block)

-- `X` is a child of `B`: its parent is `B`, and it is not genesis (which is its own parent but
-- nobody's child).
def IsChild (B X: Block) : Prop := X ≠ T.genesis ∧ T.parent X = B

-- `B` has a child.
def HasChild (B: Block) : Prop := ∃ X, T.IsChild B X

-- `A` is an ancestor of `X` or `X` itself: following parents from `X` reaches `A`. Equivalently,
-- the chain of tip `X` contains `A`.
def Anc (A X: Block) : Prop := ∃ n, T.parent^[n] X = A

-- `A` is an ancestor of `X` other than `X` itself.
def StrictAnc (A X: Block) : Prop := T.Anc A X ∧ A ≠ X

-- The total work of the chain from genesis to `X`, both included.
def chainWork [DecidableEq Block] (X: Block) : ℕ :=
  T.work X + (if h : X = T.genesis then 0 else chainWork (T.parent X))
termination_by T.height X
decreasing_by
  have := T.h_height_parent X h
  omega

variable {T}

-- Every block is in the chain it ends.
theorem Anc.refl (X: Block) : T.Anc X X := ⟨0, rfl⟩

-- An ancestor of `X`'s parent is an ancestor of `X`.
theorem Anc.of_parent {A X: Block} (h: T.Anc A (T.parent X)) : T.Anc A X := by
  obtain ⟨n, h⟩ := h
  exact ⟨n + 1, h⟩

-- The parent of a child is its ancestor.
theorem IsChild.anc {B X: Block} (h: T.IsChild B X) : T.Anc B X := ⟨1, h.2⟩

-- Ancestry is transitive.
theorem Anc.trans {A B X: Block} (h_A: T.Anc A B) (h_B: T.Anc B X) : T.Anc A X := by
  obtain ⟨m, rfl⟩ := h_A
  obtain ⟨n, rfl⟩ := h_B
  exact ⟨m + n, Function.iterate_add_apply _ _ _ _⟩

-- Following parents from any block reaches genesis.
theorem genesis_anc (X: Block) : T.Anc T.genesis X := by
  by_cases h : X = T.genesis
  case pos => exact h ▸ .refl X
  case neg => exact (genesis_anc (T.parent X)).of_parent
termination_by T.height X
decreasing_by
  have := T.h_height_parent X h
  omega

-- Induction up a chain. A property that holds for `A` holds for every block `X` with `A` in its
-- chain, if it passes from the parent of each block other than genesis to the block.
@[elab_as_elim]
theorem Anc.induction {A: Block} {motive: ∀ X, T.Anc A X → Prop} (refl: motive A (.refl A))
    (step: ∀ X (h: T.Anc A (T.parent X)), X ≠ T.genesis → motive (T.parent X) h →
      motive X h.of_parent)
    (X: Block) (h: T.Anc A X) : motive X h := by
  obtain ⟨n, h_n⟩ := h
  induction n generalizing X
  case zero =>
    subst h_n
    exact refl
  case succ n ih =>
    by_cases h_genesis : X = T.genesis
    case pos =>
      rw [Function.iterate_succ_apply, h_genesis, T.h_parent_genesis, ←h_genesis] at h_n
      exact ih X h_n
    case neg => exact step X ⟨n, h_n⟩ h_genesis (ih _ h_n)

-- A strict ancestor of `Y` is an ancestor of `Y`'s parent.
theorem StrictAnc.anc_parent {X Y: Block} (h: T.StrictAnc X Y) : T.Anc X (T.parent Y) := by
  obtain ⟨⟨_ | n, h⟩, h_ne⟩ := h
  · exact absurd h.symm h_ne
  · exact ⟨n, h⟩

-- A strict ancestor `A` of `B` is the parent of a block `Z` of `B`'s chain: the chain of tip `B`
-- leaves `A` through its child `Z`.
theorem StrictAnc.exists_isChild {A B: Block} (h: T.StrictAnc A B) :
    ∃ Z, T.Anc Z B ∧ T.IsChild A Z := by
  obtain ⟨h, h_ne⟩ := h
  induction B, h using Anc.induction
  case refl => exact absurd rfl h_ne
  case step B _ h_genesis ih =>
    by_cases h_parent : A = T.parent B
    case pos => exact ⟨B, .refl B, h_genesis, h_parent.symm⟩
    case neg =>
      obtain ⟨Z, h_anc, h_child⟩ := ih h_parent
      exact ⟨Z, h_anc.of_parent, h_child⟩

end BlockTree
