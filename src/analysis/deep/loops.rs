use super::*;
use std::collections::BTreeMap;

fn variable(x: &Expr) -> Option<&str> {
    if let E::Load(n) = &x.kind {
        Some(n)
    } else {
        None
    }
}
fn rank_operand(x: &Expr) -> bool {
    variable(x).is_some()
        || literal(x).is_some()
        || matches!(&x.kind,E::RangeMember(base,ir::RangeMember::Length) if variable(base).is_some())
}
fn ranking_term(x: &Expr) -> bool {
    rank_operand(x)
        || matches!(&x.kind,E::Binary(a,Op::Add|Op::Subtract|Op::Multiply,b) if ranking_term(a)&&ranking_term(b))
}
fn literal(x: &Expr) -> Option<i128> {
    crate::semantics::constants::integer(x)
}
fn invariant(stmt: &Statement) -> Option<&Expr> {
    if let S::Discard(x) = &stmt.kind
        && let E::Native(Native::ContractInvariant, args, _) = &x.kind
    {
        args.first()
    } else {
        None
    }
}
fn writes(stmts: &[Statement], out: &mut BTreeMap<String, Type>) -> Checked<()> {
    for stmt in stmts {
        match &stmt.kind {
            S::Assign { symbol, value } => {
                out.insert(symbol.clone(), value.ty);
            }
            S::If { arms, alternative } => {
                for (_, a) in arms {
                    writes(a, out)?;
                }
                writes(alternative, out)?;
            }
            S::Bind { .. } => {}
            S::Discard(x)
                if matches!(
                    x.kind,
                    E::Native(
                        Native::ContractInvariant | Native::Print | Native::Println,
                        ..
                    )
                ) => {}
            _ => return Err(unsupported(stmt.position, "a non-scalar loop effect")),
        }
    }
    Ok(())
}

impl Engine<'_> {
    pub(super) fn counted(
        &mut self,
        p: &mut Path,
        index: &str,
        (lo, hi, step): (Term, Term, Term),
        body: &[Statement],
        at: Position,
    ) -> Checked<()> {
        if step.known() == Some(1) && self.reduction(p, index, &lo, &hi, body, at)? {
            return Ok(());
        }
        if let (Some(a), Some(b), Some(d)) = (lo.known(), hi.known(), step.known())
            && d != 0
        {
            let count = V::Range(a, b, d).length().unwrap();
            if count <= 64 {
                for i in 0..count {
                    p.env
                        .insert(index.into(), Val::Scalar(Term::int(a + i * d)));
                    let mut paths = self.block(body, vec![p.clone()])?;
                    if paths.len() != 1 {
                        return Err(unsupported(at, "branching finite loop"));
                    }
                    *p = paths.pop().unwrap();
                    if p.returned.is_some() || p.failed.is_some() {
                        break;
                    }
                }
                return Ok(());
            }
        }
        if !self.ultra || step.known() != Some(1) {
            return Err(unsupported(at, "non-unit or unresolved iteration"));
        }
        let mut arbitrary = self.havoc(p, body, at)?;
        let i = self.fresh_term(Type::INT, at)?;
        arbitrary.guards.push(format!(
            "(and (<= {} {}) (< {} {}))",
            lo.code, i.code, i.code, hi.code
        ));
        self.goal(
            &arbitrary,
            at,
            format!("(> (- {} {}) 0)", hi.code, i.code),
            "finite range ranking",
            false,
        )?;
        arbitrary.env.insert(index.into(), Val::Scalar(i));
        self.induct(p, arbitrary, body, None, at)
    }

    // One monotone accumulator, optionally guarded by a lower cutoff.
    // F(k) is its value after k active iterations. Prove the base, step,
    // termination and every prefix bound independently of the final result.
    fn reduction(
        &mut self,
        p: &mut Path,
        index: &str,
        lo: &Term,
        hi: &Term,
        body: &[Statement],
        at: Position,
    ) -> Checked<bool> {
        let mut first = lo.code.clone();
        let mut start = lo.known();
        let mut body = body;
        if let [stmt] = body
            && let S::If { arms, alternative } = &stmt.kind
            && alternative.is_empty()
            && let [(test, inner)] = arms.as_slice()
            && let E::Binary(l, op, r) = &test.kind
            && variable(l) == Some(index)
            && matches!(op, Op::GreaterEqual | Op::Greater)
            && let Some(k) = literal(r)
        {
            let limit = k + i128::from(*op == Op::Greater);
            first = format!("(ite (< {first} {}) {} {first})", num(limit), num(limit));
            start = start.map(|v| v.max(limit));
            body = inner;
        }
        let [stmt] = body else { return Ok(false) };
        let S::Assign { symbol, value } = &stmt.kind else {
            return Ok(false);
        };
        let E::Binary(lhs, op, rhs) = &value.kind else {
            return Ok(false);
        };
        if variable(lhs) != Some(symbol) || !matches!(op, Op::Add | Op::Subtract) {
            return Ok(false);
        }
        let Some(Val::Scalar(initial)) = p.env.get(symbol).cloned() else {
            return Ok(false);
        };
        let sign = if *op == Op::Add { 1 } else { -1 };
        let delta = literal(rhs);
        if delta.is_none() && variable(rhs) != Some(index) {
            return Ok(false);
        }
        if !self.ultra && (start.is_none() || hi.known().is_none() || initial.known().is_none()) {
            return Ok(false);
        }
        let n = format!("(ite (< {first} {}) (- {} {first}) 0)", hi.code, hi.code);
        let expression = |k: &str| {
            let change = if let Some(d) = delta {
                format!("(* {k} {})", num(sign * d))
            } else {
                format!(
                    "(* {} (div (* {k} (+ (* 2 {first}) (- {k} 1))) 2))",
                    num(sign)
                )
            };
            format!("(+ {} {change})", initial.code)
        };
        let (min, max) = bounds(value.ty, at)?;
        let mut result = Term::raw(expression(&n), min, max);
        if self.ultra {
            self.goal(
                p,
                at,
                format!("(= {} {})", expression("0"), initial.code),
                "loop summary initial value",
                false,
            )?;
            let k = self.fresh_term(Type::Number(ir::Number::U64), at)?.code;
            let mut prefix = p.clone();
            prefix.guards.push(format!("(<= {k} {n})"));
            self.goal(
                &prefix,
                at,
                inside(&expression(&k), min, max),
                "integer overflow in a loop prefix",
                false,
            )?;
            prefix.guards.push(format!("(< {k} {n})"));
            let step = delta.map(num).unwrap_or_else(|| format!("(+ {first} {k})"));
            self.goal(
                &prefix,
                at,
                format!(
                    "(= {} (+ {} (* {} {step})))",
                    expression(&format!("(+ {k} 1)")),
                    expression(&k),
                    num(sign)
                ),
                "inductive loop summary",
                false,
            )?;
            self.goal(
                &prefix,
                at,
                format!("(and (> (- {n} {k}) 0) (< (- {n} (+ {k} 1)) (- {n} {k})))"),
                "loop variant decreases",
                false,
            )?;
        }
        if let (Some(a), Some(b), Some(x)) = (start, hi.known(), initial.known()) {
            let count = (b - a).max(0);
            let sum = |k: i128| -> Option<i128> {
                let total = if let Some(d) = delta {
                    k.checked_mul(d)?
                } else {
                    let other = 2 * a + k - 1;
                    if k % 2 == 0 {
                        (k / 2).checked_mul(other)?
                    } else {
                        k.checked_mul(other / 2)?
                    }
                };
                x.checked_add(total.checked_mul(sign)?)
            };
            // A sequence of consecutive signed indices changes sign at zero.
            for k in [(-a).clamp(0, count), count] {
                if let Some(v) = sum(k) {
                    if v < min || v > max {
                        self.require(
                            p,
                            at,
                            inside(&expression(&num(k)), min, max),
                            true,
                            "integer overflow in a loop prefix",
                        )?;
                    } else if k == count {
                        result.lo = v;
                        result.hi = v;
                    }
                } else if !self.ultra {
                    return Err(unsupported(at, "summary arithmetic capacity"));
                }
            }
        }
        self.validate(p, &mut result, at)?;
        p.env.insert(symbol.clone(), Val::Scalar(result));
        Ok(true)
    }
    fn havoc(&mut self, p: &Path, body: &[Statement], at: Position) -> Checked<Path> {
        let mut vars = BTreeMap::new();
        writes(body, &mut vars)?;
        let mut state = p.clone();
        for (name, t) in vars {
            if let Some(slot) = state.env.get_mut(&name) {
                let fresh = self.fresh_term(t, at)?;
                *slot = Val::Scalar(fresh);
            }
        }
        Ok(state)
    }
    fn ranking(&mut self, p: &mut Path, test: &Expr) -> Checked<String> {
        if let E::Binary(l, op, r) = &test.kind
            && matches!(
                op,
                Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual | Op::NotEqual
            )
            && l.ty.number().is_some_and(|n| !n.floating())
            && ranking_term(l)
            && ranking_term(r)
        {
            let mut a = self.scalar(p, l)?.code;
            let mut b = self.scalar(p, r)?.code;
            if *op == Op::NotEqual {
                return Ok(format!("(abs (- {a} {b}))"));
            }
            if matches!(op, Op::Greater | Op::GreaterEqual) {
                std::mem::swap(&mut a, &mut b);
            }
            return Ok(format!(
                "(+ (- {b} {a}) {})",
                i32::from(matches!(op, Op::LessEqual | Op::GreaterEqual))
            ));
        }
        Err(unsupported(
            test.position,
            "a while loop without a measurable integer guard",
        ))
    }
    pub(super) fn while_loop(
        &mut self,
        p: &mut Path,
        test: &Expr,
        body: &[Statement],
        at: Position,
    ) -> Checked<()> {
        if matches!(test.kind, E::Literal(Literal::Boolean(false))) {
            return Ok(());
        }
        // Recognize a unit-stride while as a counted loop only when the
        // counter cannot also be written by the reduction.
        {
            if let E::Binary(index, Op::Less, end) = &test.kind
                && let Some(name) = variable(index)
                && let Some(hi) = literal(end)
                && let Some(Val::Scalar(t)) = p.env.get(name)
                && let Some(lo) = t.known()
                && let Some((last, work)) = body.split_last()
                && let S::Assign { symbol, value } = &last.kind
                && symbol == name
                && let E::Binary(a, Op::Add, b) = &value.kind
                && variable(a) == Some(name)
                && literal(b) == Some(1)
            {
                let mut modified = BTreeMap::new();
                writes(work, &mut modified)?;
                if work.is_empty()
                    || (!modified.contains_key(name)
                        && self.reduction(p, name, &Term::int(lo), &Term::int(hi), work, at)?)
                {
                    if self.ultra {
                        let k = self.fresh_term(Type::Number(ir::Number::U64), at)?;
                        let mut iteration = p.clone();
                        let count = (hi - lo).max(0);
                        iteration.guards.push(format!("(< {} {count})", k.code));
                        let (min, max) = bounds(index.ty, at)?;
                        let next = format!("(+ {} {} 1)", num(lo), k.code);
                        self.goal(
                            &iteration,
                            at,
                            inside(&next, min, max),
                            "counter overflow",
                            false,
                        )?;
                        self.goal(
                            &iteration,
                            at,
                            format!(
                                "(< (- {} {next}) (- {} (+ {} {})))",
                                num(hi),
                                num(hi),
                                num(lo),
                                k.code
                            ),
                            "unit-stride ranking",
                            false,
                        )?;
                        self.goal(
                            p,
                            at,
                            format!(
                                "(and (= (+ {} {count}) {}) (>= {} {}))",
                                num(lo),
                                num(lo.max(hi)),
                                num(lo.max(hi)),
                                num(hi)
                            ),
                            "loop exit value",
                            false,
                        )?;
                    }
                    p.env
                        .insert(name.into(), Val::Scalar(Term::int(lo.max(hi))));
                    return Ok(());
                }
            }
            if !self.ultra {
                return Err(unsupported(at, "unresolved while loop"));
            }
        }
        let arbitrary = self.havoc(p, body, at)?;
        self.induct(p, arbitrary, body, Some(test), at)
    }

    // Candidate invariants have to pass the same base and induction
    // obligations as explicit annotations, even for syntactic unit steps.
    fn candidate(
        &mut self,
        p: &mut Path,
        test: &Expr,
        body: &[Statement],
    ) -> Checked<Option<(String, String, String, bool)>> {
        if let E::Binary(index, cmp @ (Op::Less | Op::Greater), end) = &test.kind
            && let Some(name) = variable(index)
            && let Some(last) = body.last()
            && let S::Assign { symbol, value } = &last.kind
            && symbol == name
            && let E::Binary(a, op, b) = &value.kind
            && variable(a) == Some(name)
            && literal(b) == Some(1)
            && matches!((cmp, op), (Op::Less, Op::Add) | (Op::Greater, Op::Subtract))
            && rank_operand(end)
        {
            let mut modified = BTreeMap::new();
            writes(&body[..body.len() - 1], &mut modified)?;
            if !modified.contains_key(name)
                && variable(end).is_none_or(|v| v != name && !modified.contains_key(v))
            {
                let start = self.scalar(p, index)?.code;
                let limit = self.scalar(p, end)?.code;
                return Ok(Some((name.into(), start, limit, *cmp == Op::Less)));
            }
        }
        Ok(None)
    }
    fn induct(
        &mut self,
        p: &mut Path,
        mut head: Path,
        body: &[Statement],
        test: Option<&Expr>,
        at: Position,
    ) -> Checked<()> {
        let invariants = body.iter().map_while(invariant).collect::<Vec<_>>();
        let mut exit = if test.is_some() {
            head.clone()
        } else {
            self.havoc(p, body, at)?
        };
        let inferred = match test {
            Some(t) => self.candidate(p, t, body)?,
            None => None,
        };
        let predicate = |state: &Path| -> Checked<String> {
            let (name, start, limit, ascending) = inferred.as_ref().unwrap();
            let Some(Val::Scalar(index)) = state.env.get(name) else {
                return Err(unsupported(at, "missing induction variable"));
            };
            let x = &index.code;
            let order = if *ascending { "<=" } else { ">=" };
            Ok(format!(
                "(and ({order} {start} {x}) (or ({order} {x} {start}) ({order} {x} {limit})))"
            ))
        };
        if inferred.is_some() {
            self.goal(
                p,
                at,
                predicate(p)?,
                "inferred invariant initialization",
                false,
            )?;
            head.guards.push(predicate(&head)?);
            exit.guards.push(predicate(&exit)?);
        }
        for inv in &invariants {
            let b = self.scalar(p, inv)?;
            self.goal(p, at, b.code, "invariant initialization", false)?;
            for frame in [&mut head, &mut exit] {
                let b = self.scalar(frame, inv)?;
                frame.assume(&b, true);
            }
        }
        let mut rank = None;
        if let Some(t) = test {
            let before = self.ranking(&mut head, t)?;
            let cond = self.scalar(&mut head, t)?;
            head.assume(&cond, true);
            exit.assume(&cond, false);
            self.goal(
                &head,
                at,
                format!("(> {before} 0)"),
                "positive loop ranking",
                false,
            )?;
            rank = Some(before);
        }
        for mut next in self.block(body, vec![head])? {
            if next.returned.is_some() {
                continue;
            }
            if inferred.is_some() {
                self.goal(
                    &next,
                    at,
                    predicate(&next)?,
                    "inferred invariant preservation",
                    false,
                )?;
            }
            for inv in &invariants {
                let b = self.scalar(&mut next, inv)?;
                self.goal(&next, at, b.code, "invariant preservation", false)?;
            }
            if let (Some(t), Some(old)) = (test, &rank) {
                let after = self.ranking(&mut next, t)?;
                self.goal(
                    &next,
                    at,
                    format!("(< {after} {old})"),
                    "while loop termination: ranking must decrease",
                    false,
                )?;
            }
        }
        *p = exit;
        Ok(())
    }
}
