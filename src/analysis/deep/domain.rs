//! Product of intervals, affine forms, congruences and known bit masks.
//! The SMT expression is built separately and never replaced by these facts.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linear {
    pub offset: i128,
    pub terms: BTreeMap<String, i128>,
}
impl Linear {
    fn atom(code: &str) -> Self {
        Self {
            offset: 0,
            terms: BTreeMap::from([(code.into(), 1)]),
        }
    }
    fn scale(&self, k: i128) -> Option<Self> {
        let mut v = self.clone();
        v.offset = v.offset.checked_mul(k)?;
        for x in v.terms.values_mut() {
            *x = x.checked_mul(k)?;
        }
        v.terms.retain(|_, v| *v != 0);
        Some(v)
    }
    pub fn plus(&self, other: &Self, k: i128) -> Option<Self> {
        let mut v = self.clone();
        let other = other.scale(k)?;
        v.offset = v.offset.checked_add(other.offset)?;
        for (x, n) in other.terms {
            let value = v.terms.entry(x).or_default();
            *value = value.checked_add(n)?;
        }
        v.terms.retain(|_, n| *n != 0);
        (v.terms.len() <= 32).then_some(v)
    }
    pub fn resolve(&self, facts: &[Linear]) -> Option<i128> {
        if self.terms.is_empty() {
            return Some(self.offset);
        }
        for f in facts.iter().rev() {
            if self.terms == f.terms {
                return self.offset.checked_sub(f.offset);
            }
            if self.scale(-1)?.terms == f.terms {
                return self.offset.checked_add(f.offset);
            }
        }
        None
    }
    // Every value is offset modulo the gcd of all coefficients.
    fn divisible(&self, n: i128) -> bool {
        n != 0
            && self.offset.checked_rem(n) == Some(0)
            && self.terms.values().all(|v| v.checked_rem(n) == Some(0))
    }
}
#[derive(Clone, Debug)]
pub struct Term {
    pub code: String,
    pub width: u32,
    pub exact_integer: Option<String>,
    pub lo: i128,
    pub hi: i128,
    pub linear: Option<Linear>,
    pub ones: u64,
    pub zeros: u64,
    pub boolean: bool,
    pub equation: Option<(bool, Linear)>,
}
pub fn num(n: i128) -> String {
    if n < 0 {
        format!("(- {})", n.unsigned_abs())
    } else {
        n.to_string()
    }
}
impl Term {
    pub fn raw(code: String, lo: i128, hi: i128) -> Self {
        Self {
            code,
            width: 0,
            exact_integer: None,
            lo,
            hi,
            linear: None,
            ones: 0,
            zeros: 0,
            boolean: false,
            equation: None,
        }
    }
    pub fn input(code: String, lo: i128, hi: i128) -> Self {
        let mut t = Self::raw(code.clone(), lo, hi);
        t.linear = Some(Linear::atom(&code));
        t
    }
    pub fn int(n: i128) -> Self {
        let mut t = Self::raw(num(n), n, n);
        t.set(n);
        t
    }
    fn set(&mut self, n: i128) {
        self.lo = n;
        self.hi = n;
        self.ones = n as u64;
        self.zeros = !self.ones;
        self.linear = Some(Linear {
            offset: n,
            terms: Default::default(),
        });
    }
    pub fn bool(code: String, b: Option<bool>) -> Self {
        let mut t = Self::raw(code, 0, 1);
        t.boolean = true;
        if let Some(b) = b {
            t.lo = i128::from(b);
            t.hi = t.lo;
        }
        t
    }
    pub fn known(&self) -> Option<i128> {
        (self.lo == self.hi).then_some(self.lo)
    }
    pub fn truth(&self) -> Option<bool> {
        self.known().map(|n| n != 0)
    }
    pub fn relation(&self, r: &Self, op: Op, facts: &[Linear]) -> Option<bool> {
        use Op::*;
        let d = self
            .linear
            .as_ref()
            .and_then(|l| l.plus(r.linear.as_ref()?, -1))
            .and_then(|l| l.resolve(facts));
        if let Some(n) = d
            .or_else(|| (self.code == r.code).then_some(0))
            .or_else(|| self.known()?.checked_sub(r.known()?))
        {
            return Some(match op {
                Equal => n == 0,
                NotEqual => n != 0,
                Less => n < 0,
                Greater => n > 0,
                LessEqual => n <= 0,
                GreaterEqual => n >= 0,
                _ => return None,
            });
        }
        values::interval(op, self.lo, self.hi, r.lo, r.hi).boolean()
    }
    pub fn combine(&self, b: &Self, op: Op, code: String, n: ir::Number, facts: &[Linear]) -> Self {
        use Op::*;
        let (lo, end) = n.bounds();
        let mut t = Self::raw(code, lo, end - 1);
        t.linear = match (&self.linear, &b.linear, op) {
            (Some(l), Some(r), Add | Subtract) => l.plus(r, if op == Add { 1 } else { -1 }),
            (Some(l), _, Multiply) if b.known().is_some() => l.scale(b.lo),
            (_, Some(r), Multiply) if self.known().is_some() => r.scale(self.lo),
            _ => None,
        };
        let constant = match (self.known(), b.known()) {
            (Some(x), Some(y)) => match crate::semantics::constants::evaluate_binary(
                Some(n),
                op,
                Literal::Integer(x),
                Literal::Integer(y),
            ) {
                Some(Literal::Integer(v)) => Some(v),
                _ => None,
            },
            _ => None,
        };
        if let Some(v) = constant.or_else(|| t.linear.as_ref()?.resolve(facts)) {
            t.set(v);
            return t;
        }
        if op == Remainder
            && b.known().is_some()
            && self.linear.as_ref().is_some_and(|l| l.divisible(b.lo))
        {
            t.set(0);
            return t;
        }
        if let V::Int(l, h) = values::interval(op, self.lo, self.hi, b.lo, b.hi) {
            t.lo = l;
            t.hi = h;
        }
        (t.ones, t.zeros) = match op {
            BitAnd => (self.ones & b.ones, self.zeros | b.zeros),
            BitOr => (self.ones | b.ones, self.zeros & b.zeros),
            BitXor => (
                self.ones & b.zeros | self.zeros & b.ones,
                self.ones & b.ones | self.zeros & b.zeros,
            ),
            Multiply => {
                let z = (self.zeros.trailing_ones() + b.zeros.trailing_ones()).min(64);
                (0, ((1_u128 << z) - 1) as u64)
            }
            ShiftLeft if b.known().is_some() && (0..64).contains(&b.lo) => (
                self.ones << b.lo,
                (self.zeros << b.lo) | ((1u64 << b.lo) - 1),
            ),
            _ => (0, 0),
        };
        let mask = ((1u128 << n.bits()) - 1) as u64;
        t.ones &= mask;
        t.zeros &= mask;
        if (t.zeros | t.ones) & mask == mask {
            let raw = i128::from(t.ones & mask);
            t.set(if raw >= end { raw - (end - lo) } else { raw });
        } else if matches!(op, BitAnd | BitOr | BitXor)
            && (!n.signed() || t.zeros & (1 << (n.bits() - 1)) != 0)
        {
            t.lo = i128::from(t.ones & mask);
            t.hi = i128::from(!t.zeros & mask);
        }
        t
    }
}
