mod diagnose;
mod evaluate;

pub(crate) use diagnose::overflow;
mod expressions;
mod liveness;

use std::collections::{BTreeMap, BTreeSet};

use crate::ir::{Expression, Literal, Program, Statement, StatementKind as S, Type};

use evaluate::{Facts, Known, boolean};

type Ranges = BTreeMap<String, (i128, i128)>;

fn externally_mutable(program: &Program) -> BTreeSet<String> {
    let locals = program.functions.iter().flat_map(|function| {
        function
            .parameters
            .iter()
            .zip(&function.modes)
            .filter_map(|((name, _), mode)| {
                (*mode == crate::ir::UseMode::Modify).then_some(name.clone())
            })
    });
    let statics = program
        .globals
        .iter()
        .filter_map(|statement| match &statement.kind {
            S::Bind {
                global: true,
                mutable: true,
                symbol,
                ..
            } => Some(symbol.clone()),
            _ => None,
        });
    locals.chain(statics).collect()
}

pub fn run(program: &mut Program, level: &str) {
    if level == "0" {
        return;
    }
    let bounded = level != "1";
    let external = externally_mutable(program);
    for body in std::iter::once(&mut program.body).chain(
        program
            .functions
            .iter_mut()
            .map(|function| &mut function.body),
    ) {
        block(body, &mut Facts::new(), &Ranges::new(), bounded, &external);
        liveness::remove_unused(body, &external);
    }
}

fn block(
    body: &mut Vec<Statement>,
    known: &mut Facts,
    ranges: &Ranges,
    bounded: bool,
    external: &BTreeSet<String>,
) {
    let mut result = Vec::with_capacity(body.len());
    for mut statement in std::mem::take(body) {
        let at = statement.position;
        if bounded
            && matches!(statement.kind, S::While { .. } | S::For { .. })
            && let Some(changes) = evaluate::simulate(&statement.kind, known)
        {
            apply(&mut result, changes, known, at, external);
            continue;
        }

        match &mut statement.kind {
            S::Bind {
                symbol,
                value: rhs,
                global,
                ..
            } => {
                expressions::fold(rhs, known, ranges, bounded);
                if !*global && !external.contains(symbol) {
                    evaluate::record(known, symbol, rhs);
                }
            }
            S::Assign { symbol, value: rhs } => {
                expressions::fold(rhs, known, ranges, bounded);
                if !external.contains(symbol) {
                    evaluate::record(known, symbol, rhs);
                }
            }
            S::If { arms, alternative } => {
                for (condition, _) in arms.iter_mut() {
                    expressions::fold(condition, known, ranges, bounded);
                }
                arms.retain(|(condition, _)| boolean(condition, known) != Some(false));
                if let Some(first_true) = arms
                    .iter()
                    .position(|(condition, _)| boolean(condition, known) == Some(true))
                {
                    arms.truncate(first_true + 1);
                    alternative.clear();
                }
                if arms.is_empty() || boolean(&arms[0].0, known) == Some(true) {
                    if arms.is_empty() {
                        if alternative.is_empty() {
                            continue;
                        }
                        arms.push((
                            Expression::literal(at, Type::Bool, Literal::Boolean(true)),
                            std::mem::take(alternative),
                        ));
                    }
                    block(&mut arms[0].1, known, ranges, bounded, external);
                } else {
                    for (_, inner) in arms {
                        block(inner, &mut known.clone(), ranges, bounded, external);
                    }
                    block(alternative, &mut known.clone(), ranges, bounded, external);
                    known.clear();
                }
            }
            S::While { condition, body } => {
                if boolean(condition, known) == Some(false) {
                    continue;
                }
                known.clear();
                expressions::fold(condition, known, ranges, bounded);
                block(body, &mut Facts::new(), ranges, bounded, external);
            }
            S::For {
                pair,
                symbol,
                iterable,
                end,
                body,
            } => {
                expressions::fold(iterable, known, ranges, bounded);
                if let Some(end) = end {
                    expressions::fold(end, known, ranges, bounded);
                }
                let induction = if bounded {
                    evaluate::progression(iterable, end.as_ref(), known)
                } else {
                    None
                };
                let local_ranges = if let Some(p) = induction {
                    let mut local = ranges.clone();
                    if pair.is_none()
                        && let Some(bounds) = p.bounds()
                    {
                        local.insert(symbol.clone(), bounds);
                    }
                    local
                } else {
                    ranges.clone()
                };
                block(body, &mut Facts::new(), &local_ranges, bounded, external);
                known.clear();
            }
            S::Try(inner, catches) => {
                block(inner, &mut known.clone(), ranges, bounded, external);
                for catch in catches {
                    block(
                        &mut catch.body,
                        &mut Facts::new(),
                        ranges,
                        bounded,
                        external,
                    );
                }
                known.clear();
            }
            S::Match(subject, arms) => {
                expressions::fold(subject, known, ranges, bounded);
                for arm in arms {
                    if let Some(guard) = &mut arm.guard {
                        expressions::fold(guard, known, ranges, bounded);
                    }
                    block(&mut arm.body, &mut known.clone(), ranges, bounded, external);
                }
                known.clear();
            }
            S::Declare { symbol, .. } => {
                known.remove(symbol);
            }
            _ => expressions::statement(&mut statement.kind, |expression| {
                expressions::fold(expression, known, ranges, bounded)
            }),
        }
        let exits = matches!(
            statement.kind,
            S::Return(_) | S::Throw(_) | S::Break | S::Continue
        );
        result.push(statement);
        if exits {
            break;
        }
    }
    *body = result;
}

fn apply(
    result: &mut Vec<Statement>,
    changes: Facts,
    known: &mut Facts,
    at: crate::diagnostics::Position,
    external: &BTreeSet<String>,
) {
    for (symbol, fact) in changes {
        let Known { ty, literal } = &fact;
        result.push(Statement {
            position: at,
            kind: S::Assign {
                symbol: symbol.clone(),
                value: Expression::literal(at, *ty, literal.clone()),
            },
        });
        if !external.contains(&symbol) {
            known.insert(symbol, fact);
        }
    }
}
