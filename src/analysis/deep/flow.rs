use super::*;
impl Engine<'_> {
    pub(super) fn block(&mut self, body: &[Statement], mut paths: Vec<Path>) -> Checked<Vec<Path>> {
        for stmt in body {
            let at = stmt.position;
            let mut out = vec![];
            for mut p in paths {
                if p.failed.is_some() || p.returned.is_some() || p.thrown.is_some() {
                    out.push(p);
                    continue;
                }
                self.tick(at)?;
                match &stmt.kind {
                    S::Bind { symbol, value, .. } | S::Assign { symbol, value } => {
                        let v = if self.ultra {
                            self.propagated(&mut p, value, &mut out)?
                        } else {
                            self.eval(&mut p, value)?
                        };
                        p.env.insert(symbol.clone(), v);
                    }
                    S::PutField(place, value) if self.ultra => {
                        let value = self.eval(&mut p, value)?;
                        *objects::place(&mut p.env, place)
                            .ok_or_else(|| unsupported(at, "unknown field mutation"))? = value;
                    }
                    S::Match(subject, arms) if self.ultra => {
                        let v = self.eval(&mut p, subject)?;
                        let mut taken = false;
                        for arm in arms {
                            if arm.guard.is_some() {
                                return Err(unsupported(at, "guarded match"));
                            }
                            match (&arm.pattern, &v) {
                                (
                                    ir::Pattern::Enum(id, n, names),
                                    Val::Variant(actual, k, fields),
                                ) => {
                                    if (id, n) != (actual, k) {
                                        continue;
                                    }
                                    for (name, value) in names.iter().zip(fields) {
                                        if let Some(name) = name {
                                            p.env.insert(name.clone(), value.clone());
                                        }
                                    }
                                }
                                (ir::Pattern::Binding(name), _) => {
                                    p.env.insert(name.clone(), v.clone());
                                }
                                (ir::Pattern::Wildcard, _) => {}
                                _ => return Err(unsupported(at, "pattern domain")),
                            }
                            out.extend(self.block(&arm.body, vec![p])?);
                            taken = true;
                            break;
                        }
                        if !taken {
                            return Err(unsupported(at, "no matching arm"));
                        }
                        continue;
                    }
                    S::Throw(x) if self.ultra => {
                        let v = self.eval(&mut p, x)?;
                        if p.thrown.is_none() {
                            p.thrown = Some((x.ty, v));
                        }
                    }
                    S::Try(body, catches) if self.ultra => {
                        for mut path in self.block(body, vec![p])? {
                            if let Some((ty, value)) = path.thrown.take() {
                                if let Some(catch) =
                                    catches.iter().find(|c| c.ty.is_none() || c.ty == Some(ty))
                                {
                                    path.env.insert(catch.symbol.clone(), value);
                                    out.extend(self.block(&catch.body, vec![path])?);
                                    continue;
                                }
                                path.thrown = Some((ty, value));
                            }
                            out.push(path);
                        }
                        continue;
                    }
                    S::Declare { .. } => {}
                    S::AssignIndex {
                        owner,
                        index,
                        value,
                        previous,
                    } => self.store(&mut p, owner, index, value, previous)?,
                    S::Discard(x) => {
                        if let E::Collection(owner, op, args) = &x.kind {
                            self.mutate(&mut p, owner, *op, args)?;
                        } else {
                            self.eval(&mut p, x)?;
                        }
                    }
                    S::Return(x) => {
                        let val = if let Some(x) = x {
                            if self.ultra {
                                self.propagated(&mut p, x, &mut out)?
                            } else {
                                self.eval(&mut p, x)?
                            }
                        } else {
                            Val::Unit
                        };
                        if self.stack.is_empty()
                            && let Val::Scalar(t) = &val
                        {
                            self.require(
                                &mut p,
                                at,
                                inside(&t.code, 0, 255),
                                t.hi < 0 || t.lo > 255,
                                "invalid exit status",
                            )?;
                        }
                        p.returned = Some(val);
                    }
                    S::If { arms, alternative } => {
                        let mut remaining = true;
                        for (test, arm) in arms {
                            let cond = self.scalar(&mut p, test)?;
                            if cond.truth() != Some(false) {
                                let mut yes = p.clone();
                                yes.assume(&cond, true);
                                out.extend(self.block(arm, vec![yes])?);
                            }
                            if cond.truth() == Some(true) {
                                remaining = false;
                                break;
                            }
                            p.assume(&cond, false);
                        }
                        if remaining {
                            out.extend(self.block(alternative, vec![p])?);
                        }
                        continue;
                    }
                    S::For {
                        symbol,
                        iterable,
                        end,
                        body,
                        pair: None,
                    } => {
                        let (lo, hi, step) = if let Some(end) = end {
                            (
                                self.scalar(&mut p, iterable)?,
                                self.scalar(&mut p, end)?,
                                Term::int(1),
                            )
                        } else if let Val::Range(range) = self.eval(&mut p, iterable)? {
                            *range
                        } else {
                            return Err(unsupported(at, "collection iteration"));
                        };
                        if self.ultra
                            && let (Some(a), Some(b), Some(d)) =
                                (lo.known(), hi.known(), step.known())
                            && d != 0
                            && let Some(n) = V::Range(a, b, d).length()
                            && n <= 64
                        {
                            let mut active = vec![p];
                            for i in 0..n {
                                for state in &mut active {
                                    state
                                        .env
                                        .insert(symbol.clone(), Val::Scalar(Term::int(a + i * d)));
                                }
                                active = self.block(body, active)?;
                                if active.len() > 128 {
                                    return Err(unsupported(at, "finite loop paths"));
                                }
                            }
                            out.extend(active);
                            continue;
                        }
                        self.counted(&mut p, symbol, (lo, hi, step), body, at)?;
                    }
                    S::While { condition, body } => self.while_loop(&mut p, condition, body, at)?,
                    _ => return Err(unsupported(at, "this control flow")),
                }
                out.push(p);
            }
            if out.len() > 128 {
                return Err(unsupported(at, "more than 128 paths"));
            }
            paths = out;
        }
        Ok(paths)
    }
}
