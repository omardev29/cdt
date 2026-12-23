use super::*;
impl<'a> Engine<'a> {
    pub(super) fn call(
        &mut self,
        p: &mut Path,
        symbol: &str,
        args: Vec<Val>,
        at: Position,
    ) -> Checked<Val> {
        let f = *self
            .functions
            .get(symbol)
            .ok_or_else(|| unsupported(at, "unresolved callee"))?;
        self.accept(f)?;
        if args.len() != f.parameters.len() {
            return Err(unsupported(at, "implicit arguments"));
        }
        let mut frame = Path {
            env: f
                .parameters
                .iter()
                .map(|(n, _)| n.clone())
                .zip(args.iter().cloned())
                .collect(),
            guards: p.guards.clone(),
            facts: p.facts.clone(),
            exact: p.exact,
            ..Default::default()
        };
        if let Some((_, old)) = self
            .stack
            .iter()
            .rev()
            .find(|(caller, _)| *caller == symbol)
        {
            if !self.ultra || !f.errors.is_empty() {
                return Err(unsupported(at, "recursive expansion"));
            }
            // Use one fixed lexicographic order at every recursive site.
            let mut measure = "false".to_owned();
            for (a, b) in old.iter().zip(&args).rev() {
                if let (Val::Scalar(a), Val::Scalar(b)) = (a, b)
                    && !a.boolean
                    && a.width == 0
                {
                    measure = format!(
                        "(or (< {y} {x}) (and (= {y} {x}) {measure}))",
                        x = a.code,
                        y = b.code
                    );
                }
            }
            self.goal(
                p,
                at,
                measure,
                "recursive integer argument must strictly decrease within its finite type",
                false,
            )?;
            // The induction hypothesis applies only inside the original domain.
            // Recheck the generated precondition prefix on the recursive arguments.
            let root = self.root;
            self.root = false;
            for stmt in &f.body {
                if let S::Discard(x) = &stmt.kind
                    && matches!(x.kind, E::Native(Native::ContractRequires, ..))
                {
                    self.eval(&mut frame, x)?;
                } else if let S::Bind { symbol, value, .. } = &stmt.kind
                    && symbol.starts_with("contract_arg_")
                {
                    let v = self.eval(&mut frame, value)?;
                    frame.env.insert(symbol.clone(), v);
                } else {
                    break;
                }
            }
            self.root = root;
            if f.result == Type::Void {
                return Ok(Val::Unit);
            }
            let result = Val::Scalar(self.fresh_term(f.result, at)?);
            // Every return carries the same source postconditions. Instantiate
            // the generated return temporary only after proving descent.
            if let Some((name, checks)) = postconditions(&f.body) {
                frame.env.insert(name.to_owned(), result.clone());
                for stmt in checks {
                    if let S::Discard(x) = &stmt.kind
                        && let E::Native(Native::ContractEnsures, args, _) = &x.kind
                    {
                        let term = self.scalar(&mut frame, &args[0])?;
                        p.assume(&term, true);
                    }
                }
            }
            return Ok(result);
        }
        if self.stack.iter().any(|(s, _)| *s == symbol) || self.stack.len() >= 16 {
            return Err(unsupported(at, "mutual recursion or call depth over 16"));
        }
        // Specialize summaries to exact scalar arguments. Symbolic results,
        // nondeterministic calls and results under assumptions are never cached.
        let key = if !self.ultra
            && p.exact
            && args
                .iter()
                .all(|v| matches!(v,Val::Scalar(t) if t.known().is_some()))
        {
            Some(format!("{symbol}:{args:?}"))
        } else {
            None
        };
        if let Some(v) = key.as_ref().and_then(|k| self.summaries.get(k)) {
            return Ok(v.clone());
        }
        let root = self.root;
        self.root = false;
        self.stack.push((&f.symbol, args));
        let result = self.block(&f.body, vec![frame]);
        self.stack.pop();
        self.root = root;
        let mut paths = result?;
        if paths.len() == 1 {
            let mut end = paths.pop().unwrap();
            p.exact &= end.exact;
            if end.thrown.is_some() {
                p.thrown = end.thrown;
                return Ok(Val::Unit);
            }
            if end.failed.is_some() {
                p.failed = end.failed;
            }
            let result = end.returned.take().unwrap_or(Val::Unit);
            if let Some(k) = key
                && p.exact
                && p.failed.is_none()
                && self.summaries.len() < 512
                && let Val::Scalar(t) = &result
                && t.known().is_some()
            {
                self.summaries.insert(k, result.clone());
            }
            return Ok(result);
        }
        if paths.iter().any(|s| s.thrown.is_some()) {
            return Err(unsupported(at, "a call with multiple exceptional outcomes"));
        }
        if paths.iter().all(|s| s.failed.is_some()) {
            p.failed = paths[0].failed.clone();
            return Ok(Val::Unit);
        }
        p.exact = false;
        if !self.ultra && paths.iter().any(|s| s.failed.is_some()) {
            return Err(unsupported(at, "partially failing call"));
        }
        if f.result == Type::Void {
            return Ok(Val::Unit);
        }
        let mut merged = None;
        for mut path in paths {
            let Some(Val::Scalar(t)) = path.returned.take() else {
                return Err(unsupported(at, "non-scalar return join"));
            };
            merged = Some(match merged {
                None => t,
                Some(previous) => memory::select(&path.guard(), &t, &previous),
            });
        }
        Ok(Val::Scalar(
            merged.ok_or_else(|| unsupported(at, "empty return domain"))?,
        ))
    }

    pub(super) fn replay(&mut self, f: &'a ir::Function, out: &mut Report) {
        if f.parameters.is_empty() || f.parameters.len() > 6 || self.accept(f).is_err() {
            return;
        }
        let mut choices = vec![];
        for (_, t) in &f.parameters {
            if *t == Type::Bool {
                choices.push(vec![
                    Term::bool("false".into(), Some(false)),
                    Term::bool("true".into(), Some(true)),
                ]);
                continue;
            }
            let Ok((a, b)) = bounds(*t, f.position) else {
                return;
            };
            choices.push(
                [0, 1, -1]
                    .into_iter()
                    .chain(self.samples.iter().flat_map(|&x| [x, x - 1, x + 1]))
                    .chain([b, a, 2, 10, 50])
                    .filter(|x| *x >= a && *x <= b)
                    .map(Term::int)
                    .collect::<Vec<_>>(),
            );
        }
        for trial in 0..choices.iter().map(Vec::len).product::<usize>().min(64) {
            let mut i = trial;
            let mut args = vec![];
            let mut witness = vec![];
            for ((name, _), set) in f.parameters.iter().zip(&choices) {
                let index = if choices.len() > 1 && trial % 2 == 1 {
                    trial / 2
                } else if choices.len() > 1 {
                    i / 2
                } else {
                    i
                };
                let t = set[index % set.len()].clone();
                i /= set.len();
                let label = name.rsplit_once('_').map_or(name.as_str(), |(s, _)| s);
                witness.push(format!(
                    "{label}={}",
                    if t.boolean {
                        t.code.clone()
                    } else {
                        t.lo.to_string()
                    }
                ));
                args.push(Val::Scalar(t));
            }
            if let Ok(paths) = self.root_paths(Some(f), &f.body, args)
                && paths.len() == 1
                && paths[0].exact
                && let Some((at, msg)) = &paths[0].failed
            {
                out.warn(
                    *at,
                    "counterexample",
                    format!("{msg} for {}", witness.join(", ")),
                );
                break;
            }
        }
    }
}

fn postconditions(stmts: &[Statement]) -> Option<(&str, &[Statement])> {
    for (i, s) in stmts.iter().enumerate() {
        match &s.kind {
            S::Return(Some(x)) if i > 0 => {
                let E::Load(name) = &x.kind else { continue };
                let mut start = i;
                while start > 0
                    && matches!(&stmts[start-1].kind,S::Discard(v) if matches!(v.kind,E::Native(Native::ContractEnsures,..)))
                {
                    start -= 1
                }
                if start < i {
                    return Some((name, &stmts[start..i]));
                }
            }
            S::If { arms, alternative } => {
                if let Some(result) = arms
                    .iter()
                    .find_map(|(_, a)| postconditions(a))
                    .or_else(|| postconditions(alternative))
                {
                    return Some(result);
                }
            }
            _ => {}
        }
    }
    None
}
