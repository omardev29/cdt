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
            E::Literal(Literal::Float(n)) if self.ultra => Term::float(*n, x.ty),
            E::Literal(Literal::Boolean(b)) => Term::bool(b.to_string(), Some(*b)),
            E::Literal(Literal::Text(_)) => return Ok(Val::Text),
            E::Load(name) => {
                return p
                    .env
                    .get(name)
                    .cloned()
                    .ok_or_else(|| unsupported(at, "unknown storage"));
            }
            E::Assemble(id, fields) if self.ultra => {
                let mut out = HashMap::new();
                for (field, v) in fields {
                    out.insert(field.clone(), self.eval(p, v)?);
                }
                return Ok(Val::Object(*id, out));
            }
            E::Field(base, field) if self.ultra => {
                let Val::Object(_, mut fields) = self.eval(p, base)? else {
                    return Err(unsupported(at, "unknown receiver"));
                };
                return fields
                    .remove(field)
                    .ok_or_else(|| unsupported(at, "unknown field"));
            }
            E::EnumValue(id, case, values) if self.ultra => {
                let fields = values
                    .iter()
                    .map(|x| self.eval(p, x))
                    .collect::<Checked<_>>()?;
                return Ok(Val::Variant(*id, *case, fields));
            }
            E::Null => return Ok(Val::Null),
            E::RefPresent(v) => {
                let b = !matches!(self.eval(p, v)?, Val::Null);
                Term::bool(b.to_string(), Some(b))
            }
            E::BorrowClass(v) | E::RefValue(v) if self.ultra => return self.eval(p, v),
            E::DynIs(v, k) if self.ultra => {
                let b = matches!(self.eval(p,v)?,Val::Object(id,_) if id==*k);
                Term::bool(b.to_string(), Some(b))
            }
            E::DynReceiver(v, k) if self.ultra => {
                let obj = self.eval(p, v)?;
                if !matches!(obj,Val::Object(id,_) if id==*k) {
                    return Err(unsupported(at, "unresolved dynamic receiver"));
                }
                return Ok(obj);
            }
            E::Unary(op, y) => {
                let a = self.scalar(p, y)?;
                match op {
                    Op::Not => Term::bool(format!("(not {})", a.code), a.truth().map(|b| !b)),
                    Op::Add => a,
                    Op::Subtract if a.width != 0 => {
                        Term::fp(format!("(fp.neg {})", a.code), a.width)
                    }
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
            } if self.ultra && target.floating() => return self.convert(p, value, *target, None),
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
            E::Array(xs)
                if self.ultra
                    && xs.len() <= 256
                    && matches!(x.ty, Type::Array(ir::Atom::Class(_))) =>
            {
                return Ok(Val::Nodes(
                    xs.iter().map(|x| self.eval(p, x)).collect::<Checked<_>>()?,
                ));
            }
            E::Array(xs)
                if self.ultra
                    && xs.len() <= 256
                    && matches!(x.ty,Type::Array(item) if matches!(item.ty(),Type::Array(_))) =>
            {
                let mut rows = Vec::new();
                for e in xs {
                    let Val::Array(row) = self.eval(p, e)? else {
                        return Err(unsupported(at, "unknown matrix row"));
                    };
                    rows.push(row);
                }
                return Ok(Val::Matrix(rows));
            }
            E::Array(xs) | E::Fixed(xs) if xs.len() <= 256 => {
                return Ok(Val::Array(
                    xs.iter()
                        .map(|e| self.scalar(p, e))
                        .collect::<Checked<_>>()?,
                ));
            }
            E::ArrayView(base) => return self.eval(p, base),
            E::Dictionary(entries)
                if self.ultra
                    && entries.len() <= 64
                    && matches!(
                        x.ty,
                        Type::Dictionary(ir::Atom::Number(_) | ir::Atom::Bool, _)
                    ) =>
            {
                let mut rows = vec![];
                for (k, v) in entries {
                    rows.push((self.scalar(p, k)?, self.scalar(p, v)?));
                }
                return Ok(Val::Table(rows));
            }
            E::Dictionary(entries) if entries.len() <= 256 => {
                let mut table = std::collections::BTreeMap::new();
                for (k, v) in entries {
                    table.insert(self.key(p, k)?, self.scalar(p, v)?);
                }
                return Ok(Val::Dict(table));
            }
            E::RangeMember(base, RangeMember::Length) => match self.eval(p, base)? {
                Val::Array(xs) => Term::int(xs.len() as i128),
                Val::Nodes(nodes) => Term::int(nodes.len() as i128),
                Val::Matrix(rows) => Term::int(rows.len() as i128),
                Val::Table(rows) => self.distinct_count(&rows),
                Val::Dict(xs) => Term::int(xs.len() as i128),
                Val::Buffer(_, n, _) => n,
                _ => return Err(unsupported(at, "dynamic length")),
            },
            E::RangeIndex(base, k) | E::ProvenIndex(base, k) => {
                match self.eval(p, base)? {
                    Val::Nodes(nodes) => {
                        let i = self.scalar(p, k)?;
                        let idx = i
                            .known()
                            .ok_or_else(|| unsupported(at, "symbolic tree path"))?;
                        self.require(
                            p,
                            at,
                            inside(&i.code, 0, nodes.len() as i128 - 1),
                            false,
                            "tree child index out of bounds",
                        )?;
                        return Ok(nodes.get(idx as usize).cloned().unwrap_or(Val::Unit));
                    }
                    Val::Matrix(rows) => {
                        let row = self.scalar(p, k)?;
                        self.require(
                            p,
                            at,
                            inside(&row.code, 0, rows.len() as i128 - 1),
                            false,
                            "matrix row out of bounds",
                        )?;
                        if let Some(i) = row.known() {
                            return Ok(Val::Array(
                                rows.get(i as usize).cloned().unwrap_or_default(),
                            ));
                        }
                        let mut result = rows.first().cloned().unwrap_or_default();
                        for (i, cells) in rows.iter().enumerate().skip(1) {
                            if cells.len() != result.len() {
                                return Err(unsupported(at, "symbolic index into ragged matrix"));
                            }
                            for (v, c) in result.iter_mut().zip(cells) {
                                *v = memory::select(&format!("(= {} {i})", row.code), c, v);
                            }
                        }
                        return Ok(Val::Array(result));
                    }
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
                    Val::Table(rows) => {
                        let key = self.scalar(p, k)?;
                        self.lookup(p, at, &rows, &key)?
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
                Native::TaskYield if self.ultra => return Ok(Val::Unit),
                Native::ThreadJoin if self.ultra => {
                    let Val::Worker(value) = self.eval(p, &args[0])? else {
                        return Err(unsupported(at, "unresolved thread handle"));
                    };
                    return Ok(*value);
                }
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
                Native::Min | Native::Max | Native::Clamp
                    if x.ty.number().is_some_and(|n| !n.floating()) =>
                {
                    let value = self.scalar(p, &args[0])?;
                    let lo = self.scalar(p, &args[1])?;
                    let less = format!("(< {} {})", value.code, lo.code);
                    match op {
                        Native::Min => memory::select(&less, &value, &lo),
                        Native::Max => memory::select(&less, &lo, &value),
                        _ => {
                            let hi = self.scalar(p, &args[2])?;
                            self.require(
                                p,
                                at,
                                format!("(<= {} {})", lo.code, hi.code),
                                lo.lo > hi.hi,
                                "invalid clamp bounds",
                            )?;
                            let upper = memory::select(
                                &format!("(> {} {})", value.code, hi.code),
                                &hi,
                                &value,
                            );
                            memory::select(&less, &lo, &upper)
                        }
                    }
                }
                Native::Abs | Native::Trunc | Native::Round | Native::Sqrt
                    if self.ultra && x.ty.number().is_some_and(|n| n.floating()) =>
                {
                    let t = self.scalar(p, &args[0])?;
                    self.fp_native(p, at, t, *op)?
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
                mode,
                symbol,
                evaluated,
                fixed,
                variadic: None,
            } => {
                if !self.ultra && *mode != ir::CallMode::Sync {
                    return Err(unsupported(at, "concurrency"));
                }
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
                if *mode == ir::CallMode::Spawn
                    && self
                        .functions
                        .get(symbol.as_str())
                        .is_some_and(|f| !f.errors.is_empty())
                {
                    return Err(unsupported(at, "throwing worker"));
                }
                if saved.thrown.is_some() || p.thrown.is_some() {
                    return Err(unsupported(at, "throwing argument"));
                }
                let result = self.call(p, symbol, args, at)?;
                if *mode == ir::CallMode::Spawn {
                    return Ok(Val::Worker(Box::new(result)));
                }
                return Ok(result);
            }
            E::Call { .. } => return Err(unsupported(at, "concurrency or asynchronous calls")),
            E::Foreign { .. } => return Err(unsupported(at, "foreign calls")),
            _ => return Err(unsupported(at, "this expression or data type")),
        };
        self.validate(p, &mut term, at)?;
        Ok(Val::Scalar(term))
    }
}
