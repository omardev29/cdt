use super::*;
use ir::CollectionOp as C;
impl Analysis<'_> {
    pub(super) fn index(&mut self, at: Position, ty: Type, base: &V, index: &V) -> V {
        if matches!(ty, Type::Dictionary(..)) {
            if let V::Dict(keys) = base
                && let Some(key) = index.key()
                && !keys.contains(&key)
            {
                self.fault(at, "dictionary key does not exist");
            }
            return V::Unknown;
        }
        let range = ty == Type::Range;
        let len = base.length();
        let msg = if range {
            "range index is out of bounds"
        } else {
            "array or slice index is out of bounds"
        };
        if len == Some(0) {
            self.fault(at, msg);
            return V::Unknown;
        }
        if let V::Int(lo, hi) = *index {
            if !range && hi < 0 {
                self.fault(at, msg);
                return V::Unknown;
            }
            if let Some(n) = len {
                let min = if range { -n } else { 0 };
                if hi < min || lo >= n {
                    self.fault(at, format!("{msg} for length {n}"));
                } else if lo < min || hi >= n {
                    self.report.warn(
                        at,
                        "possible-bounds",
                        format!("index may be outside a collection of length {n}"),
                    );
                } else if lo == hi
                    && let V::Range(first, _, step) = base
                {
                    return V::int(first + step * (if lo < 0 { n + lo } else { lo }));
                }
            }
        }
        V::Unknown
    }
    pub(super) fn collection(&mut self, owner: &Expr, op: C, args: &[Expr], s: &mut State) {
        let args = args.iter().map(|x| self.expr(x, s)).collect::<Vec<_>>();
        let mut v = self.expr(owner, s);
        if !op.mutates() {
            return;
        }
        match (&mut v, op) {
            (_, C::Reserve) => {
                if matches!(args.first(),Some(V::Int(_,hi)) if *hi<0) {
                    self.fault(
                        owner.position,
                        "invalid array capacity: expected a nonnegative value",
                    );
                }
            }
            (V::Array(n), C::Push) => *n += 1,
            (V::Array(n), C::Pop) => *n = (*n - 1).max(0),
            (V::Dict(keys), C::Insert | C::Remove) => {
                if let Some(key) = args.first().and_then(V::key) {
                    if op == C::Insert {
                        keys.insert(key);
                    } else {
                        keys.remove(&key);
                    }
                } else {
                    v = V::Unknown
                }
            }
            _ => v = V::Unknown,
        }
        if let E::Load(name) = &owner.kind {
            s.insert(name.clone(), v);
        }
    }

    pub(super) fn range(&mut self, at: Position, args: &[Expr], s: &mut State) -> V {
        let parts = args
            .iter()
            .map(|x| self.expr(x, s).number())
            .collect::<Vec<_>>();
        match parts.as_slice() {
            [_, _, Some(0)] => {
                self.fault(at, "range() step cannot be zero");
                V::Unknown
            }
            [Some(b)] => V::Range(0, *b, 1),
            [Some(a), Some(b)] => V::Range(*a, *b, 1),
            [Some(a), Some(b), Some(step)] => V::Range(*a, *b, *step),
            _ => V::Unknown,
        }
    }
}
