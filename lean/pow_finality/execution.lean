import Mathlib.Data.Real.Basic
import Mathlib.Data.Set.Finite.Basic
import pow_finality.block_tree

-- # Executions
--
-- An execution says when each honest node first knows each block. Time is a real number.
-- Besides two regularity conditions (a node knows a block only together with its chain,
-- and knows finitely many blocks by any time), the one constraint is the network assumption:
-- a block that one honest node knows at time `t` is known to every honest node by `t + d`.
-- The overview in `pow_finality.lean` explains how this leaves the attacker unrestricted.
--
-- This file defines executions, the view of a node at a time (the blocks it knows then),
-- and the facts about views that the proofs use.

-- An execution of the network on the block tree `T`, with honest nodes `Node` and network delay
-- `d`. A node knows a block from its arrival time on, and only with the block's whole chain.
structure Execution {Block: Type} (T: BlockTree Block) (Node: Type) (d: ℝ) where
  -- The time at which a node first knows a block.
  arrival: Node → Block → ℝ
  -- A node knows a block only together with its parent, and so with its whole chain: the parent
  -- of a block reaches each node no later than the block.
  h_closed: ∀ i X, arrival i (T.parent X) ≤ arrival i X
  -- The network assumption: a block reaches node `j` at most `d` after it reaches node `i`. In
  -- terms of views: what `i` knows at time `t`, `j` knows by `t + d` (`view_network`).
  h_network: ∀ i j X, arrival j X ≤ arrival i X + d
  -- By any time a node knows only finitely many blocks.
  -- This rules out only a node that receives infinitely many blocks in finite time.
  -- The proofs use it to show that some child of a block with a child reaches each node first
  -- (`exists_isFirstChild`),
  -- and that a view with a child of a block has a strongest one (`exists_strongestChild`).
  h_finite: ∀ i t, {X | arrival i X ≤ t}.Finite

namespace Execution

variable {Block Node: Type} {T: BlockTree Block} {d: ℝ} (E: Execution T Node d)

-- The view of node `i` at time `t`: the blocks it knows then.
def view (i: Node) (t: ℝ) : Set Block := {X | E.arrival i X ≤ t}

variable {E}

-- Nodes never forget a block.
theorem view_mono {i: Node} {t t' : ℝ} (h: t ≤ t') : E.view i t ⊆ E.view i t' :=
  fun _ h_X => h_X.trans h

-- The network assumption on views: what `i` knows at `t`, `j` knows at `t + d`.
theorem view_network (i j: Node) (t: ℝ) : E.view i t ⊆ E.view j (t + d) :=
  fun X h_X => (E.h_network i j X).trans (add_le_add_left h_X d)

end Execution
