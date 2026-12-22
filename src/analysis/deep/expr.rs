use super::*;
use ir::RangeMember;

impl Engine<'_> {
    pub(super) fn eval(&mut self, p: &mut Path, x: &Expr) -> Checked<Val> {
        let at = x.position;
        self.tick(at)?;
        let mut term = match &x.kind {
            E::Literal(Literal::Integer(n)) => {
                if !self.ultra && self.samples.len() < 16 && !self.samples.contains(n) {
                    self.samples.push(*n);
                }
                Term::int(*n)
            }
            E::Literal(Literal::Boolean(b)) => Term::bool(b.to_string(), Some(*b)),
            E::Literal(Literal::Text(_)) => return Ok(Val::Text),
            E::Load(name) => {
                return p
                    .env
                    .get(name)
                    .cloned()
                    .ok_or_else(|| unsupported(at, "unknown storage"));
            }
            E::Unary(op, y) => {
                let a = self.scalar(p, y)?;
                match op {
                    Op::Not => Term::bool(format!("(not {})", a.code), a.truth().map(|b| !b)),
                    Op::Add => a,
                    Op::Subtract => {
                        let n =
                            x.ty.number()
                                .filter(|n| !n.floating())
                                .ok_or_else(|| unsupported(at, "negation"))?;
                        let mut t = Term::int(0).combine(
                            &a,
                            Op::Subtract,
                            format!("(- {})", a.code),
                            n,
                            &p.facts,
                        );
                        self.checked(p, at, &mut t, x.ty)?;
                        t
                    }
                    _ => return Err(unsupported(at, "unary operator")),
                }
            }
            E::Binary(l, op, r) => self.binary(p, x, l, *op, r)?,
            E::Convert {
                value,
                checked: false,
                target,
            } if !target.floating() => self.scalar(p, value)?,
            E::Select { condition, yes, no } => {
                let test = self.scalar(p, condition)?;
                if let Some(b) = test.truth() {
                    return self.eval(p, if b { yes } else { no });
                }
                let mut a = p.clone();
                let mut b = p.clone();
                a.assume(&test, true);
                b.assume(&test, false);
                let u = self.scalar(&mut a, yes)?;
                let v = self.scalar(&mut b, no)?;
                if a.failed.is_some() && b.failed.is_some() {
                    p.failed = a.failed;
                }
                p.exact = false;
                memory::select(&test.code, &u, &v)
            }
            E::Array(xs) | E::Fixed(xs) if xs.len() <= 256 => {
                return Ok(Val::Array(
                    xs.iter()
                        .map(|e| self.scalar(p, e))
                        .collect::<Checked<_>>()?,
                ));
            }
            E::ArrayView(base) => return self.eval(p, base),
            E::Dictionary(entries) if entries.len() <= 256 => {
                let mut table = std::collections::BTreeMap::new();
                for (k, v) in entries {
                    table.insert(self.key(p, k)?, self.scalar(p, v)?);
                }
                return Ok(Val::Dict(table));
            }
            E::RangeMember(base, RangeMember::Length) => match self.eval(p, base)? {
                Val::Array(xs) => Term::int(xs.len() as i128),
                Val::Dict(xs) => Term::int(xs.len() as i128),
                Val::Buffer(_, n, _) => n,
                _ => return Err(unsupported(at, "dynamic length")),
            },
            E::RangeIndex(base, k) | E::ProvenIndex(base, k) => {
                match self.eval(p, base)? {
                    Val::Array(items) => {
                        let index = self.scalar(p, k)?;
                        self.index(p, at, &items, &index)?
                    }
                    Val::Buffer(id, n, ty) => {
                        let index = self.scalar(p, k)?;
                        let i = &index.code;
                        self.require(
                            p,
                            at,
                            format!("(and (>= {i} 0) (< {i} {}))", n.code),
                            index.hi < 0 || index.lo >= n.hi || index.code == n.code,
                            "array index out of bounds",
                        )?;
                        let code = format!("(select {id} {i})");
                        if ty == Type::Bool {
                            Term::bool(code, None)
                        } else {
                            let (a, b) = bounds(ty, at)?;
                            // Totalize out-of-type cells without restricting the domain of valid arrays.
                            Term::input(format!("(ite {} {code} 0)", inside(&code, a, b)), a, b)
                        }
                    }
                    Val::Dict(items) => {
                        let key = self.key(p, k)?;
                        self.require(
                            p,
                            at,
                            items.contains_key(&key).to_string(),
                            !items.contains_key(&key),
                            "missing dictionary key",
                        )?;
                        items.get(&key).cloned().unwrap_or_else(|| Term::int(0))
                    }
                    _ => return Err(unsupported(at, "non-array indexing")),
                }
            }
            E::Range(args) => {
                let values = args
                    .iter()
                    .map(|v| self.scalar(p, v))
                    .collect::<Checked<Vec<_>>>()?;
                let (a, b, step) = match values.as_slice() {
                    [b] => (Term::int(0), b.clone(), Term::int(1)),
                    [a, b] => (a.clone(), b.clone(), Term::int(1)),
                    [a, b, s] => (a.clone(), b.clone(), s.clone()),
                    _ => return Err(unsupported(at, "range arity")),
                };
                self.require(
                    p,
                    at,
                    format!("(distinct {} 0)", step.code),
                    step.known() == Some(0),
                    "zero range step",
                )?;
                return Ok(Val::Range(Box::new((a, b, step))));
            }
            E::Native(op, args, _) => match op {
                Native::Print | Native::Println => {
                    for v in args {
                        self.eval(p, v)?;
                    }
                    return Ok(Val::Unit);
                }
                Native::Random if x.ty == Type::INT => {
                    for v in args {
                        self.scalar(p, v)?;
                    }
                    p.exact = false;
                    let mut v = self.fresh_term(x.ty, at)?;
                    if let (Some(a), Some(b)) = (
                        crate::semantics::constants::integer(&args[0]),
                        crate::semantics::constants::integer(&args[1]),
                    ) {
                        v.lo = a.min(b);
                        v.hi = a.max(b);
                        self.solver
                            .declarations
                            .push_str(&format!("(assert {})\n", inside(&v.code, v.lo, v.hi)));
                    }
                    v
                }
                Native::ContractSnapshot => return self.eval(p, &args[0]),
                Native::NonEmpty => {
                    let Val::Array(xs) = self.eval(p, &args[0])? else {
                        return Err(unsupported(at, "non-array truth testing"));
                    };
                    Term::bool((!xs.is_empty()).to_string(), Some(!xs.is_empty()))
                }
                Native::ContractRequires | Native::ContractEnsures | Native::ContractInvariant => {
                    let b = self.scalar(p, &args[0])?;
                    if *op == Native::ContractRequires && self.root {
                        p.assume(&b, true);
                        if !self.ultra && b.truth() == Some(false) {
                            return Err(unsupported(at, "out-of-domain input"));
                        }
                        self.goal(p, at, String::new(), "nonempty precondition domain", true)?;
                    } else {
                        self.require(
                            p,
                            at,
                            b.code.clone(),
                            b.truth() == Some(false),
                            match op {
                                Native::ContractRequires => "callee precondition",
                                Native::ContractEnsures => "postcondition",
                                _ => "loop invariant",
                            },
                        )?;
                    }
                    return Ok(Val::Unit);
                }
                Native::Abs if x.ty.number().is_some_and(|n| !n.floating()) => {
                    let a = self.scalar(p, &args[0])?;
                    let mut t =
                        Term::raw(format!("(abs {})", a.code), 0, a.lo.abs().max(a.hi.abs()));
                    self.checked(p, at, &mut t, x.ty)?;
                    t
                }
                _ => return Err(unsupported(at, &format!("native operation {op:?}"))),
            },
            E::Interpolate(xs) => {
                for v in xs {
                    self.eval(p, v)?;
                }
                return Ok(Val::Text);
            }
            E::Call {
                mode: ir::CallMode::Sync,
                symbol,
                evaluated,
                fixed,
                variadic: None,
            } => {
                let mut saved = Path {
                    guards: p.guards.clone(),
                    facts: p.facts.clone(),
                    exact: p.exact,
                    ..Default::default()
                };
                for (temp, arg) in evaluated {
                    let v = self.eval(p, arg)?;
                    saved.env.insert(temp.clone(), v);
                }
                saved.guards = p.guards.clone();
                let args = fixed
                    .iter()
                    .map(|v| self.eval(&mut saved, v))
                    .collect::<Checked<Vec<_>>>()?;
                if saved.failed.is_some() {
                    p.failed = saved.failed;
                }
                p.exact &= saved.exact;
                return self.call(p, symbol, args, at);
            }
            E::Call { .. } => return Err(unsupported(at, "concurrency or asynchronous calls")),
            E::Foreign { .. } => return Err(unsupported(at, "foreign calls")),
            _ => return Err(unsupported(at, "this expression or data type")),
        };
        self.validate(p, &mut term, at)?;
        Ok(Val::Scalar(term))
    }
}
