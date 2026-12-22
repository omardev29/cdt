use super::*;
use crate::{
    ir::{RangeMember as M, RangeSearch},
    semantics::constants,
};

impl Analysis<'_> {
    pub(super) fn expr(&mut self, x: &Expr, s: &mut State) -> V {
        let at = x.position;
        match &x.kind {
            E::Literal(l) => V::from(l.clone()),
            E::Load(name) => s.get(name).cloned().unwrap_or_else(|| V::typed(x.ty)),
            E::Binary(l, op, r) => self.binary(x, l, *op, r, s),
            E::Unary(op, y) => {
                let v = self.expr(y, s);
                match (op, v) {
                    (Op::Not, V::Bool(b)) => V::Bool(!b),
                    (Op::Add, v) => v,
                    (Op::Subtract, V::Float(f)) => V::Float(-f),
                    (Op::Subtract, V::Int(a, b)) => {
                        let n = x.ty.number().unwrap();
                        if !n.holds(-b) {
                            self.fault(at, format!("integer overflow: result does not fit in {n}"));
                            return V::Unknown;
                        }
                        V::Int(-b, (-a).min(n.bounds().1 - 1))
                    }
                    (_, v) => v
                        .literal()
                        .and_then(|lit| {
                            constants::evaluate(&Expr::new(
                                at,
                                x.ty,
                                E::Unary(*op, Box::new(Expr::literal(at, y.ty, lit))),
                            ))
                        })
                        .map(V::from)
                        .unwrap_or_default(),
                }
            }
            E::Select { condition, yes, no } => {
                let test = self.expr(condition, s).boolean();
                if let Some(b) = test {
                    return self.expr(if b { yes } else { no }, s);
                }
                let prior = self.conditional;
                self.conditional = true;
                let mut other = s.clone();
                values::refine(condition, true, s);
                values::refine(condition, false, &mut other);
                let a = self.expr(yes, s);
                let b = self.expr(no, &mut other);
                values::merge(s, &other);
                self.conditional = prior;
                a.join(&b)
            }
            E::Scoped {
                temporary,
                argument,
                body,
            } => {
                let v = self.expr(argument, s);
                s.insert(temporary.clone(), v);
                let out = self.expr(body, s);
                s.remove(temporary);
                out
            }
            E::Convert {
                value,
                target,
                checked,
            } => {
                let literal = self.expr(value, s).literal();
                let cast = literal.clone().and_then(|v| constants::cast(v, *target));
                if *checked {
                    if literal.is_some() && cast.is_none() {
                        self.report.warn(
                            at,
                            "invalid-conversion",
                            format!("conversion to {target} always returns an error"),
                        );
                    }
                    V::Unknown
                } else {
                    cast.map(V::from).unwrap_or_default()
                }
            }
            E::Propagate(inner) => {
                self.expr(inner, s);
                self.conditional = true;
                V::Unknown
            }
            E::Native(op, args, _) => {
                let vals = args.iter().map(|arg| self.expr(arg, s)).collect::<Vec<_>>();
                if op.modifies_first()
                    && let Some(E::Load(n)) = args.first().map(|v| &v.kind)
                {
                    s.remove(n);
                }
                match (op, vals.as_slice()) {
                    (Native::Abs, [V::Int(a, b)]) if a == b => {
                        let n = x.ty.number().unwrap();
                        if !n.holds(a.abs()) {
                            self.fault(at, format!("integer overflow: result does not fit in {n}"));
                            return V::Unknown;
                        }
                        V::int(a.abs())
                    }
                    (Native::Clamp, [_, l, h]) => {
                        if matches!((l,h),(V::Int(a,_),V::Int(_,b)) if a>b)
                            || matches!((l,h),(V::Float(a),V::Float(b)) if a>b||a.is_nan()||b.is_nan())
                        {
                            self.fault(at, "invalid clamp bounds")
                        }
                        V::Unknown
                    }
                    (Native::NonEmpty, [v]) => {
                        v.length().map(|n| V::Bool(n != 0)).unwrap_or_default()
                    }
                    _ => V::Unknown,
                }
            }
            E::Range(args) => self.range(at, args, s),
            E::RangeMember(base, member) => {
                let val = self.expr(base, s);
                match (member, &val) {
                    (M::Length, _) => match val.length() {
                        Some(n) if n > i64::MAX as i128 => {
                            self.fault(at, "range length does not fit in int");
                            V::Unknown
                        }
                        Some(n) => V::int(n),
                        None => V::Unknown,
                    },
                    (M::Start, V::Range(a, _, _))
                    | (M::Stop, V::Range(_, a, _))
                    | (M::Step, V::Range(_, _, a)) => V::int(*a),
                    _ => V::Unknown,
                }
            }
            E::RangeIndex(base, i) | E::ProvenIndex(base, i) => {
                let a = self.expr(base, s);
                let key = self.expr(i, s);
                self.index(i.position, base.ty, &a, &key)
            }
            E::RangeSlice(base, limits) => {
                self.expr(base, s);
                for (i, arg) in limits.iter().enumerate() {
                    if let Some(v) = arg {
                        let n = self.expr(v, s);
                        if i == 2 && n.number() == Some(0) {
                            self.fault(v.position, "range slice step cannot be zero");
                        }
                    }
                }
                V::Unknown
            }
            E::RangeSearch(base, op, arg) => {
                let range = self.expr(base, s);
                let key = self.expr(arg, s);
                if let (V::Range(first, _, step), Some(len), Some(n)) =
                    (&range, range.length(), key.number())
                {
                    let i = (n - first) / step;
                    let present = (n - first) % step == 0 && i >= 0 && i < len;
                    if matches!(op, RangeSearch::Count) {
                        return V::int(i128::from(present));
                    }
                    if !present {
                        self.fault(at, "value is not in the range");
                    } else if i > i64::MAX as i128 {
                        self.fault(at, "range index does not fit in int");
                    } else {
                        return V::int(i);
                    }
                }
                V::Unknown
            }
            E::ArrayView(base) | E::TextView(base) | E::OwnText(base) | E::ShareText(base) => {
                self.expr(base, s)
            }
            E::Array(xs) | E::Fixed(xs) => {
                for el in xs {
                    self.expr(el, s);
                }
                V::Array(xs.len() as i128)
            }
            E::Dictionary(pairs) => {
                let mut keys = std::collections::BTreeSet::new();
                let mut exact = true;
                for (k, v) in pairs {
                    if let Some(key) = self.expr(k, s).key() {
                        if !keys.insert(key) {
                            self.report.warn(
                                k.position,
                                "duplicate-key",
                                "this dictionary key overwrites an earlier entry",
                            );
                        }
                    } else {
                        exact = false;
                    }
                    self.expr(v, s);
                }
                if exact { V::Dict(keys) } else { V::Unknown }
            }
            E::Collection(owner, op, args) => {
                self.collection(owner, *op, args, s);
                V::Unknown
            }
            E::Call {
                mode,
                symbol,
                evaluated,
                fixed,
                variadic,
            } => {
                let f = self.functions.get(symbol.as_str()).copied();
                let mut saved = State::new();
                for (temp, arg) in evaluated {
                    let v = self.expr(arg, s);
                    saved.insert(temp.clone(), v);
                }
                let Some(f) = f else {
                    s.clear();
                    return V::Unknown;
                };
                let mut params = State::new();
                for (i, ((name, _), arg)) in f.parameters.iter().zip(fixed).enumerate() {
                    let v = self.expr(arg, &mut saved);
                    params.insert(name.clone(), v);
                    if f.modes.get(i) == Some(&UseMode::Modify) {
                        if let E::Load(temp) = &arg.kind
                            && let Some((_, src)) = evaluated.iter().find(|(t, _)| t == temp)
                            && let E::Load(n) = &src.kind
                        {
                            s.remove(n);
                        } else {
                            s.clear();
                        }
                    }
                }
                if *mode != ir::CallMode::Sync
                    || variadic.is_some()
                    || f.captures > 0
                    || f.modes.contains(&UseMode::Modify)
                    || self.stack.len() >= 12
                    || self.stack.contains(&symbol.as_str())
                    || self.fuel == 0
                {
                    if f.captures > 0 {
                        s.clear();
                    }
                    self.conditional = true;
                    return V::Unknown;
                }
                self.stack.push(&f.symbol);
                self.calls.push(at);
                let result = self.block(&f.body, &mut params);
                self.stack.pop();
                self.calls.pop();
                if let flow::Exit::Return(v) = result {
                    v
                } else {
                    V::Unknown
                }
            }
            E::TextAppend(base, suffix) => {
                self.expr(base, s);
                self.expr(suffix, s);
                if let E::Load(n) = &base.kind {
                    s.remove(n);
                }
                V::Unknown
            }
            E::Foreign { args, .. } => {
                for v in args {
                    self.expr(v, s);
                }
                s.clear();
                V::Unknown
            }
            E::Interpolate(args) | E::EnumValue(_, _, args) => {
                for v in args {
                    self.expr(v, s);
                }
                V::Unknown
            }
            E::Assemble(_, fields) => {
                for (_, v) in fields {
                    self.expr(v, s);
                }
                V::Unknown
            }
            E::Split(l, r, _) | E::SameRef(l, r) => {
                self.expr(l, s);
                self.expr(r, s);
                V::Unknown
            }
            E::Field(base, _)
            | E::BorrowClass(base)
            | E::RefPresent(base)
            | E::RefValue(base)
            | E::DynIs(base, _)
            | E::DynReceiver(base, _)
            | E::PackVariant(base)
            | E::Construct(_, Some(base)) => {
                self.expr(base, s);
                V::Unknown
            }
            E::Global(_) | E::Null | E::Construct(_, None) => V::typed(x.ty),
        }
    }
}
