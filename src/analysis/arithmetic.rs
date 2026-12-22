use super::*;
use crate::semantics::constants;
impl Analysis<'_> {
    pub(super) fn binary(
        &mut self,
        expr: &Expr,
        left: &Expr,
        op: Op,
        right: &Expr,
        s: &mut State,
    ) -> V {
        use Op::*;
        let a = self.expr(left, s);
        let short = match op {
            And => Some(false),
            Or | Nor => Some(true),
            _ => None,
        };
        if let Some(stop) = short
            && a.boolean() == Some(stop)
        {
            return V::Bool(op == Or);
        }
        let b = if short.is_some() && a.boolean().is_none() {
            let mut branch = s.clone();
            values::refine(left, op == And, &mut branch);
            let prior = self.conditional;
            self.conditional = true;
            let v = self.expr(right, &mut branch);
            self.conditional = prior;
            values::merge(s, &branch);
            if v.boolean() == short {
                if self.in_loop == 0 && self.calls.is_empty() {
                    self.report.warn(
                        expr.position,
                        "redundant-comparison",
                        format!("this expression always evaluates to {}", op == Or),
                    );
                }
                return V::Bool(op == Or);
            }
            return V::Unknown;
        } else {
            self.expr(right, s)
        };
        let ty = left.ty.number();
        let at = expr.position;
        if let Some(n) = ty {
            if op == Power
                && (matches!(b,V::Int(_,hi) if hi<0)
                    || matches!(b,V::Float(f) if f<0.0||f.is_nan()))
            {
                self.fault(
                    right.position,
                    "invalid power exponent: expected a nonnegative value",
                );
                return V::Unknown;
            }
            if !n.floating() {
                if matches!(op, Divide | Remainder) && b.number() == Some(0) {
                    self.fault(right.position, "integer divisor is zero");
                    return V::Unknown;
                }
                if op.is_shift() && matches!(b,V::Int(lo,hi) if lo>=n.bits() as i128||hi<0) {
                    self.fault(
                        right.position,
                        "shift distance is outside the integer width",
                    );
                    return V::Unknown;
                }
            } else if matches!(op, Equal | NotEqual) && at != left.position {
                self.report.warn(
                    at,
                    "float-equal",
                    "exact floating-point comparison may be sensitive to rounding",
                );
            }
        }
        if let (Some(x), Some(y)) = (a.literal(), b.literal()) {
            let result = constants::evaluate_binary(ty, op, x, y);
            if let Some(n) = ty.filter(|n| !n.floating())
                && matches!(op, Add | Subtract | Multiply | Divide | Power)
                && !matches!(result,Some(Literal::Integer(v)) if n.holds(v))
            {
                self.fault(at, format!("integer overflow: result does not fit in {n}"));
                return V::Unknown;
            }
            return result.map(V::from).unwrap_or_default();
        }
        if let (V::Int(a, b), V::Int(c, d)) = (a, b) {
            let hull = values::interval(op, a, b, c, d);
            if let V::Int(l, h) = hull
                && let Some(n) = ty
            {
                let (min, end) = n.bounds();
                if h < min || l >= end {
                    self.fault(at, format!("integer overflow: result does not fit in {n}"));
                    return V::Unknown;
                }
                if l < min || h >= end {
                    self.report.warn(
                        at,
                        "possible-overflow",
                        format!("result may not fit in {n}; consider checked arithmetic"),
                    );
                }
                return V::Int(l.max(min), h.min(end - 1));
            }
            return hull;
        }
        V::Unknown
    }
}
