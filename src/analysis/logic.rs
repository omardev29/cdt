use super::*;
fn name(symbol: &str) -> &str {
    symbol.rsplit_once('_').map_or(symbol, |(n, _)| n)
}
pub(super) fn check(p: &ir::Program, info: &[SourceFunction], out: &mut Report) {
    let modes = p
        .functions
        .iter()
        .map(|f| (f.symbol.clone(), f.modes.clone()))
        .collect();
    let mut used = p.folded_reads.clone();
    let mut called = HashSet::new();
    if let Some(app) = &p.cli_app {
        for cmd in &app.commands {
            called.insert(cmd.symbol.clone());
        }
    }
    for body in [&p.globals, &p.body]
        .into_iter()
        .chain(p.functions.iter().map(|f| &f.body))
    {
        crate::semantics::visit(body, &modes, |v| match &v.kind {
            E::Call { symbol, .. } => {
                called.insert(symbol.clone());
            }
            E::Load(n) | E::Global(n) => {
                used.insert(n.clone());
            }
            E::Binary(l, op, r)
                if op.is_comparison()
                    && (l.ty == Type::Bool || l.ty.number().is_some_and(|n| !n.floating())) =>
            {
                if matches!((&l.kind,&r.kind),(E::Load(a),E::Load(b)) if a==b) {
                    out.warn(
                        v.position,
                        "redundant-comparison",
                        "both sides refer to the same value",
                    );
                }
            }
            _ => {}
        });
    }
    block(&p.body, &used, HashSet::new(), out);
    for f in &p.functions {
        let Some(src) = f
            .symbol
            .strip_prefix("fn_")
            .and_then(|id| id.parse::<usize>().ok())
            .and_then(|i| info.get(i))
        else {
            continue;
        };
        if src.private && !src.name.starts_with(['_', '#']) && !called.contains(&f.symbol) {
            out.warn(
                f.position,
                "unused-function",
                format!("private function '{}' is never called", src.name),
            );
        }
        let mut scope = HashSet::new();
        for ((symbol, _), pos) in f.parameters.iter().zip(&src.params) {
            let n = name(symbol);
            scope.insert(n.to_string());
            if !used.contains(symbol) && !n.starts_with('_') {
                out.warn(
                    *pos,
                    "unused-parameter",
                    format!("parameter '{n}' is never read"),
                );
            }
        }
        for stmt in &f.body {
            let value = match &stmt.kind {
                S::Return(Some(x))
                | S::Discard(x)
                | S::Bind { value: x, .. }
                | S::Assign { value: x, .. } => x,
                _ => break,
            };
            if matches!(&value.kind,E::Call{symbol,mode:ir::CallMode::Sync,..} if symbol==&f.symbol)
            {
                out.warn(
                    value.position,
                    "infinite-recursion",
                    format!("'{}' calls itself before any possible base case", src.name),
                );
                break;
            }
            if matches!(stmt.kind, S::Return(_)) {
                break;
            }
        }
        block(&f.body, &used, scope, out);
    }
}
fn block(
    stmts: &[Statement],
    used: &HashSet<String>,
    mut scope: HashSet<String>,
    out: &mut Report,
) -> bool {
    let mut ended = false;
    for stmt in stmts {
        let at = stmt.position;
        if ended {
            out.warn(
                at,
                "unreachable-code",
                "this statement cannot execute after the preceding exit",
            );
            break;
        }
        match &stmt.kind {
            S::Bind { symbol, .. } | S::Declare { symbol, .. } => {
                let n = name(symbol);
                if n.starts_with('_') || n.contains('#') {
                    continue;
                }
                if !scope.insert(n.into()) {
                    out.warn(at, "shadow", format!("'{n}' hides an outer binding"));
                }
                if !used.contains(symbol) {
                    out.warn(at, "unused-variable", format!("'{n}' is never read"));
                }
            }
            S::Assign { symbol, value } if matches!(&value.kind,E::Load(n) if n==symbol) => {
                out.warn(
                    at,
                    "self-assignment",
                    format!("'{}' is assigned to itself", name(symbol)),
                );
            }
            S::Discard(x)
                if matches!(
                    x.ty,
                    Type::Result(..) | Type::Conversion(_) | Type::SplitResult(..)
                ) && !matches!(x.kind, E::Native(Native::Print | Native::Println, ..)) =>
            {
                out.warn(
                    at,
                    "unused-result",
                    "result is ignored; handle the error or propagate it with '?'",
                );
            }
            S::Return(_) | S::Throw(_) | S::Break | S::Continue => ended = true,
            S::If { arms, alternative } => {
                let mut all = block(alternative, used, scope.clone(), out);
                for (_, arm) in arms {
                    all &= block(arm, used, scope.clone(), out);
                }
                ended = all;
            }
            S::While { body, .. } | S::For { body, .. } => {
                block(body, used, scope.clone(), out);
            }
            S::Match(_, arms) => {
                let mut all = !arms.is_empty();
                for arm in arms {
                    all &= block(&arm.body, used, scope.clone(), out);
                }
                ended = all;
            }
            S::Try(body, catches) => {
                ended = block(body, used, scope.clone(), out);
                for c in catches {
                    ended &= block(&c.body, used, scope.clone(), out);
                }
            }
            _ => {}
        }
    }
    ended
}
