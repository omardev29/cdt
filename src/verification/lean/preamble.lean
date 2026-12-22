import Lean
namespace Cdelta
set_option maxHeartbeats 1000000
def InI64 (n : Int) : Prop := -9223372036854775808 ≤ n ∧ n ≤ 9223372036854775807
theorem mulBound (x y : Int) {n m : Nat} (hx : x.natAbs ≤ n) (hy : y.natAbs ≤ m) :
    (x * y).natAbs ≤ n * m := by
  rw [Int.natAbs_mul]
  exact Nat.mul_le_mul hx hy

theorem squarePos (x : Int) : 0 ≤ x*x := by
  by_cases h : 0 ≤ x
  · exact Int.mul_nonneg h h
  · simpa [Int.neg_mul, Int.mul_neg] using Int.mul_nonneg (show 0 ≤ -x by omega) (show 0 ≤ -x by omega)
