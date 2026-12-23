import Lake
open Lake DSL

package «pow_finality» {
}

require mathlib from git
  "https://github.com/leanprover-community/mathlib4.git" @
    "0763a3babceeb9dcde4552ede5db93ac6de6299e"

@[default_target]
lean_lib pow_finality {
}
