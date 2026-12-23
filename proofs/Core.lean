import Lean

/- A small-step boundary for the signed integer fragment. Failure is observable:
   evaluating an overflowing subexpression must fail before its parent. -/
namespace Cdelta.Core

def checked (n : Int) : Option Int :=
  if -9223372036854775808 ≤ n ∧ n ≤ 9223372036854775807 then some n else none

inductive Expr where
  | lit : Int → Expr
  | input : Nat → Expr
  | add : Expr → Expr → Expr
  | mul : Expr → Expr → Expr
  | branch : Expr → Expr → Expr → Expr

def eval (env : Nat → Int) : Expr → Option Int
  | .lit n => checked n
  | .input k => checked (env k)
  | .add l r => do
    let x ← eval env l
    let y ← eval env r
    checked (x + y)
  | .mul l r => do
    let x ← eval env l
    let y ← eval env r
    checked (x * y)
  | .branch test yes no => do
    let x ← eval env test
    if x = 0 then eval env no else eval env yes

def foldAdd (a b : Int) : Expr :=
  match checked a, checked b with
  | some x, some y => .lit (x + y)
  | _, _ => .add (.lit a) (.lit b)

theorem foldAdd_preserves (env : Nat → Int) (a b : Int) :
    eval env (foldAdd a b) = eval env (.add (.lit a) (.lit b)) := by
  cases h : checked a <;> cases k : checked b <;> simp [foldAdd, eval, h, k]

theorem zero_branch (env : Nat → Int) (yes no : Expr) :
    eval env (.branch (.lit 0) yes no) = eval env no := by
  have h : checked 0 = some 0 := by decide
  simp [eval, h]

theorem successful_check (x y : Int) (h : checked x = some y) :
    -9223372036854775808 ≤ y ∧ y ≤ 9223372036854775807 := by
  unfold checked at h
  split at h
  · cases h
    assumption
  · contradiction

end Cdelta.Core

namespace Cdelta.Core
-- In the isolated worker subset each join points from an ancestor to a
-- descendant. The transitive closure of these edges has no self edge.
inductive WaitPath : Nat → Nat → Prop where
  | join {a b : Nat} : a < b → WaitPath a b
  | step {a b c : Nat} : WaitPath a b → WaitPath b c → WaitPath a c

theorem wait_increases {a b : Nat} (h : WaitPath a b) : a < b := by
  induction h with
  | join lt => exact lt
  | step _ _ ih jk => exact Nat.lt_trans ih jk

theorem no_join_cycle (a : Nat) : ¬ WaitPath a a :=
  fun h => (Nat.lt_irrefl a) (wait_increases h)
end Cdelta.Core
