//! Duplicate resolved expressions, never source names. Shadowing inside a
//! loop must not redirect an obligation to another binding.
use crate::ir::{Expression, ExpressionKind as E, Native, Statement, StatementKind as S};

pub fn instrument(body: &mut Vec<Statement>) {
    block(body, &[])
}

fn checks(values: &[Expression]) -> impl Iterator<Item = Statement> + '_ {
    values.iter().map(|value| Statement {
        position: value.position,
        kind: S::Discard(value.clone()),
    })
}

fn block(body: &mut Vec<Statement>, enclosing: &[Expression]) {
    let mut pending = Vec::new();
    for mut statement in std::mem::take(body) {
        match &mut statement.kind {
            S::Discard(value) => {
                if let E::Native(Native::ContractInvariant, _, _) = &value.kind {
                    pending.push(value.clone());
                }
            }
            S::While { body: inner, .. } | S::For { body: inner, .. } => {
                block(inner, &pending);
                if !pending.is_empty() {
                    // Evaluate even on zero trips and after effectful loop conditions.
                    inner.splice(..0, checks(&pending));
                    inner.extend(checks(&pending));
                    body.push(statement);
                    body.extend(checks(&pending));
                    pending.clear();
                    continue;
                }
            }
            S::If { arms, alternative } => {
                for (_, arm) in arms {
                    block(arm, enclosing);
                }
                block(alternative, enclosing);
            }
            S::Match(_, arms) => {
                for arm in arms {
                    block(&mut arm.body, enclosing);
                }
            }
            S::Try(inner, catches) => {
                block(inner, enclosing);
                for catch in catches {
                    block(&mut catch.body, enclosing);
                }
            }
            S::Continue => body.extend(checks(enclosing)),
            // A break reaches the check immediately following its own loop.
            _ => {}
        }
        body.push(statement);
    }
}
