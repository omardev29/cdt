use std::collections::BTreeSet;

use crate::ir::{Expression, ExpressionKind as E, Statement, StatementKind as S};

use super::expressions;

pub(super) fn remove_unused(body: &mut Vec<Statement>, external: &BTreeSet<String>) {
    let mut live = external.clone();
    collect(body, &mut live);
    prune(body, &live);
}

fn read(value: &mut Expression, live: &mut BTreeSet<String>) {
    if let E::Load(name) = &value.kind {
        live.insert(name.clone());
    }
    expressions::children(value, |node| read(node, live));
}

fn collect(body: &mut [Statement], live: &mut BTreeSet<String>) {
    for statement in body {
        if let S::Assign { symbol, value } = &statement.kind
            && !matches!(value.kind, E::Literal(_))
        {
            live.insert(symbol.clone());
        }
        expressions::statement(&mut statement.kind, |value| read(value, live));
        nested(&mut statement.kind, |body| collect(body, live));
    }
}

fn prune(body: &mut Vec<Statement>, live: &BTreeSet<String>) {
    body.retain(|statement| match &statement.kind {
        S::Declare { symbol, ty } => ty.linear() || live.contains(symbol),
        S::Bind {
            symbol,
            value,
            global: false,
            shared: false,
            ..
        }
        | S::Assign { symbol, value } => {
            !matches!(value.kind, E::Literal(_)) || live.contains(symbol)
        }
        S::Discard(value) => !matches!(value.kind, E::Literal(_)),
        _ => true,
    });
    for statement in body {
        nested(&mut statement.kind, |body| prune(body, live));
    }
}

fn nested(statement: &mut S, mut visit: impl FnMut(&mut Vec<Statement>)) {
    match statement {
        S::If { arms, alternative } => {
            for (_, body) in arms {
                visit(body);
            }
            visit(alternative);
        }
        S::For { body, .. } | S::While { body, .. } => visit(body),
        S::Try(body, catches) => {
            visit(body);
            for catch in catches {
                visit(&mut catch.body);
            }
        }
        S::Match(_, arms) => {
            for arm in arms {
                visit(&mut arm.body);
            }
        }
        _ => {}
    }
}
