use super::*;
impl Engine<'_> {
    pub(super) fn block(&mut self, body: &[Statement], mut paths: Vec<Path>) -> Checked<Vec<Path>> {
        for stmt in body {
            let at = stmt.position;
            let mut out = vec![];
            for mut p in paths {
                if p.failed.is_some() || p.returned.is_some() {
                    out.push(p);
                    continue;
                }
                self.tick(at)?;
                match &stmt.kind {
                    S::Bind { symbol, value, .. } | S::Assign { symbol, value } => {
                        let v = self.eval(&mut p, value)?;
                        p.env.insert(symbol.clone(), v);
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
                            self.eval(&mut p, x)?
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
