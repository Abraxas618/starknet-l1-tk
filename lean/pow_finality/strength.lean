import Mathlib.Data.ENat.Lattice
import pow_finality.block_tree

-- # Strength
--
-- A node compares blocks by their strength in its view `V` (the set of blocks it knows):
-- the greatest total work of a chain in `V` through the block,
-- then the block's hash, smaller first.
-- The overview in `pow_finality.lean` has an example.
--
-- This file defines strength and its order,
-- the strongest child of a block in a view (`IsStrongestChild`, `strongestChild`),
-- and their basic facts.

-- A strength: the work of the best known chain through a block, and the block's hash,
-- ordered lexicographically.
-- The hash is in `ℕᵒᵈ`, the order dual of `ℕ`:
-- the same numbers with the order reversed (`toDual` and `ofDual` convert),
-- so a smaller hash is a greater strength.
-- So `s' < s` when `s` has more work, or the same work and a smaller hash:
-- `toLex (4, toDual 1) < toLex (5, toDual 9) < toLex (5, toDual 7)`.
abbrev Strength := Lex (ℕ∞ × ℕᵒᵈ)

-- Raising the work raises the strength.
theorem strength_mono {w₀ w₁: ℕ∞} {hash: ℕᵒᵈ} (h_le: w₀ ≤ w₁) :
    (toLex (w₀, hash) : Strength) ≤ toLex (w₁, hash) :=
  Prod.Lex.toLex_mono ⟨h_le, le_rfl⟩

namespace BlockTree

variable {Block: Type} [DecidableEq Block] (T: BlockTree Block)

-- The greatest total work of a chain in the view `V` that contains `X`, or 0 if there is none.
-- It is a supremum in `ℕ∞`, so the definition needs no proof that `V` is finite.
-- On the finite views of an execution it is the work of one chain (`exists_bestWork_eq_chainWork`).
noncomputable def bestWork (V: Set Block) (X: Block) : ℕ∞ :=
  ⨆ tip ∈ V, ⨆ (_: T.Anc X tip), (T.chainWork tip : ℕ∞)

-- The strength of `X` in the view `V`.
noncomputable def strength (V: Set Block) (X: Block) : Strength :=
  toLex (T.bestWork V X, OrderDual.toDual (T.hash X))

-- `X` is the strongest child of `B` in the view `V`: a child of `B` in `V` that is stronger than
-- every other child of `B` in `V`.
def IsStrongestChild (V: Set Block) (B X: Block) : Prop :=
  T.IsChild B X ∧ X ∈ V ∧
    ∀ Y, T.IsChild B Y → Y ∈ V → Y ≠ X → T.strength V Y < T.strength V X

-- The strongest child of `B` in the view `V`, or `none` if there is none. A finite view has one
-- exactly when it contains a child of `B` (`exists_strongestChild`).
open Classical in
noncomputable def strongestChild (V: Set Block) (B: Block) : Option Block :=
  if h : ∃ X, T.IsStrongestChild V B X then some h.choose else none

variable {T}

-- Every chain in the view that contains `X` has at most `X`'s best work.
theorem le_bestWork {V: Set Block} {X tip: Block} (h_tip: tip ∈ V) (h_anc: T.Anc X tip) :
    (T.chainWork tip : ℕ∞) ≤ T.bestWork V X :=
  le_iSup₂_of_le tip h_tip (le_iSup_of_le h_anc le_rfl)

-- Best work grows with the view.
theorem bestWork_mono {V V' : Set Block} {X: Block} (h: V ⊆ V') :
    T.bestWork V X ≤ T.bestWork V' X :=
  iSup₂_le fun _ h_tip => iSup_le fun h_anc => le_bestWork (h h_tip) h_anc

-- In a finite view with a chain through `X`, the best work of `X` is the work of one such chain.
theorem exists_bestWork_eq_chainWork {V: Set Block} {X tip₀: Block} (h_finite: V.Finite)
    (h_tip₀: tip₀ ∈ V) (h_anc₀: T.Anc X tip₀) :
    ∃ tip ∈ V, T.Anc X tip ∧ T.bestWork V X = T.chainWork tip := by
  obtain ⟨tip, ⟨h_tip, h_anc⟩, h_max⟩ := Set.exists_max_image {tip | tip ∈ V ∧ T.Anc X tip}
    T.chainWork (h_finite.subset fun _ h => h.1) ⟨tip₀, h_tip₀, h_anc₀⟩
  refine ⟨tip, h_tip, h_anc, le_antisymm ?_ (le_bestWork h_tip h_anc)⟩
  exact iSup₂_le fun tip' h_tip' => iSup_le fun h_anc' => by
    exact_mod_cast h_max tip' ⟨h_tip', h_anc'⟩

-- Different blocks have different strengths, in any views.
theorem strength_ne {V V' : Set Block} {X Y: Block} (h: X ≠ Y) : T.strength V X ≠ T.strength V' Y :=
  fun h_eq => h (T.h_hash_injective (congrArg (fun s => (ofLex s).2) h_eq))

-- A view has at most one strongest child of `B`.
theorem IsStrongestChild.unique {V: Set Block} {B X X' : Block} (h: T.IsStrongestChild V B X)
    (h' : T.IsStrongestChild V B X') : X = X' := by
  by_contra h_ne
  exact (h.2.2 X' h'.1 h'.2.1 (Ne.symm h_ne)).asymm (h'.2.2 X h.1 h.2.1 h_ne)

-- `strongestChild` is the strongest child.
theorem strongestChild_eq_some_iff {V: Set Block} {B C: Block} :
    T.strongestChild V B = some C ↔ T.IsStrongestChild V B C := by
  unfold strongestChild
  split_ifs with h
  case pos => exact Option.some_inj.trans ⟨fun h_eq => h_eq ▸ h.choose_spec, h.choose_spec.unique⟩
  case neg => exact iff_of_false (by simp) fun h_C => h ⟨C, h_C⟩

end BlockTree
