use super::{Checked, Env, Proof, unsupported};
use crate::{
    diagnostics::Position,
    ir::{ExpressionKind as E, Native, Statement, StatementKind as S},
};

impl Proof<'_> {
    pub(super) fn block(
        &mut self,
        body: &[Statement],
        mut env: Env,
        guard: &str,
        at: Position,
    ) -> Checked<String> {
        for (i, stmt) in body.iter().enumerate() {
            let at = stmt.position;
            match &stmt.kind {
                S::Bind { symbol, value, .. } | S::Assign { symbol, value } => {
                    let value = self.expr(value, &env, guard)?;
                    env.insert(symbol.clone(), value);
                }
                S::Declare { .. } => {}
                S::Discard(value) => {
                    let E::Native(
                        op @ (Native::ContractRequires | Native::ContractEnsures),
                        args,
                        _,
                    ) = &value.kind
                    else {
                        return Err(unsupported(at));
                    };
                    let root = self.active.len() == 1;
                    let mut scope = env.clone();
                    if root && *op == Native::ContractEnsures {
                        self.ensures = true;
                        let Some(returned) =
                            body[i + 1..].iter().find_map(|next| match &next.kind {
                                S::Return(Some(x)) => Some(x),
                                _ => None,
                            })
                        else {
                            return Err(unsupported(at));
                        };
                        let E::Load(name) = &returned.kind else {
                            return Err(unsupported(at));
                        };
                        scope.insert(name.clone(), self.call.clone());
                    }
                    let predicate = self.expr(&args[0], &scope, guard)?;
                    if root && *op == Native::ContractRequires {
                        self.assumptions.push(format!("{predicate} = true"));
                    } else {
                        self.goal(guard, format!("{predicate} = true"));
                    }
                }
                S::Return(Some(value)) => return self.expr(value, &env, guard),
                S::If { arms, alternative } => {
                    let mut branches = vec![];
                    let mut path = guard.to_owned();
                    for (condition, arm) in arms {
                        let test = self.expr(condition, &env, &path)?;
                        let yes =
                            self.block(arm, env.clone(), &format!("{path}({test} = true) → "), at)?;
                        path.push_str(&format!("({test} = false) → "));
                        branches.push((test, yes));
                    }
                    let fallback = if alternative.is_empty() {
                        &body[i + 1..]
                    } else {
                        alternative.as_slice()
                    };
                    let mut out = self.block(fallback, env, &path, at)?;
                    for (test, yes) in branches.into_iter().rev() {
                        out = format!("(if {test} then {yes} else {out})");
                    }
                    return Ok(out);
                }
                _ => return Err(unsupported(at)),
            }
        }
        Err(unsupported(at))
    }
}
