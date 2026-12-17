use std::collections::HashMap;

use crate::ir::{Expression, ExpressionKind as E, Statement, StatementKind as S, Type, UseMode};

pub(super) type Modes = HashMap<String, Vec<UseMode>>;

pub(super) fn arguments<'a>(
    symbol: &str,
    call_mode: crate::ir::CallMode,
    evaluated: &'a [(String, Expression)],
    fixed: &[Expression],
    modes: &Modes,
) -> impl Iterator<Item = (UseMode, &'a Expression)> {
    let params = &modes[symbol];
    evaluated.iter().map(move |(name, argument)| {
        let parameter = fixed
            .iter()
            .position(|saved| matches!(&saved.kind, E::Load(temporary) if temporary == name));
        let mode = parameter.map_or(UseMode::Read, |index| params[index]);
        let mode = if call_mode == crate::ir::CallMode::Spawn {
            UseMode::Consume
        } else {
            mode
        };
        (mode, argument)
    })
}

pub(super) fn direct<'a>(
    value: &'a Expression,
    mode: UseMode,
    modes: &Modes,
    mut walk: impl FnMut(&'a Expression, UseMode),
) {
    use UseMode::*;
    match &value.kind {
        E::Call {
            mode: call_mode,
            symbol,
            evaluated,
            fixed,
            ..
        } => {
            for (mode, argument) in arguments(symbol, *call_mode, evaluated, fixed, modes) {
                walk(argument, mode);
            }
        }
        E::Foreign { args, modes, .. } => {
            for (value, &(_, mode)) in args.iter().zip(modes) {
                walk(value, mode);
            }
        }
        E::Collection(owner, operation, args) => {
            for (index, value) in args.iter().enumerate() {
                walk(
                    value,
                    if operation.consumes_argument(index) {
                        Consume
                    } else {
                        Read
                    },
                );
            }
            walk(owner, if operation.mutates() { Modify } else { Read });
        }
        E::Native(op, values, _) => {
            for (index, value) in values.iter().enumerate() {
                walk(
                    value,
                    if index == 0 && *op == crate::ir::Native::ThreadJoin {
                        Consume
                    } else if index == 0 && op.modifies_first() {
                        Modify
                    } else {
                        Read
                    },
                );
            }
        }
        E::Assemble(_, fields) => {
            for (_, value) in fields {
                walk(value, Consume);
            }
        }
        E::Field(owner, _) => walk(
            owner,
            if mode == Consume && !value.ty.linear() {
                Read
            } else {
                mode
            },
        ),
        E::DynIs(value, _)
        | E::DynReceiver(value, _)
        | E::BorrowClass(value)
        | E::RefPresent(value)
        | E::RefValue(value) => walk(value, Read),
        E::Interpolate(values) => {
            for value in values {
                walk(value, Read);
            }
        }
        E::PackVariant(value) => walk(value, Consume),
        E::Array(values) | E::EnumValue(_, _, values) => {
            for value in values {
                walk(value, Consume);
            }
        }
        E::Dictionary(pairs) => {
            for (key, value) in pairs {
                walk(key, Consume);
                walk(value, Consume);
            }
        }
        E::TextAppend(owner, suffix) => {
            walk(owner, Modify);
            walk(suffix, Read);
        }
        E::Split(owner, cut, writable) => {
            walk(cut, Read);
            walk(owner, if *writable { Modify } else { Read });
        }
        E::Scoped { argument, body, .. } => {
            walk(argument, Consume);
            walk(body, mode);
        }
        E::Select { condition, yes, no } => {
            walk(condition, Read);
            walk(yes, mode);
            walk(no, mode);
        }
        E::Unary(_, value)
        | E::Convert { value, .. }
        | E::Propagate(value)
        | E::OwnText(value)
        | E::ShareText(value)
        | E::TextView(value)
        | E::ArrayView(value)
        | E::RangeMember(value, _) => walk(value, Read),
        E::Construct(_, Some(value)) => walk(value, Consume),
        E::SameRef(left, right)
        | E::Binary(left, _, right)
        | E::RangeIndex(left, right)
        | E::ProvenIndex(left, right)
        | E::RangeSearch(left, _, right) => {
            walk(left, Read);
            walk(right, Read);
        }
        E::Range(expressions) | E::Fixed(expressions) => {
            for expression in expressions {
                walk(expression, Read);
            }
        }
        E::RangeSlice(value, limits) => {
            walk(value, Read);
            for limit in limits.iter().flatten() {
                walk(limit, Read);
            }
        }
        E::Null | E::Load(_) | E::Global(_) | E::Literal(_) | E::Construct(_, None) => {}
    }
}

pub(super) fn expression(
    value: &Expression,
    mode: UseMode,
    modes: &Modes,
    visit: &mut impl FnMut(&Expression, UseMode),
) {
    visit(value, mode);
    direct(value, mode, modes, |child, mode| {
        expression(child, mode, modes, visit)
    });
}

pub(super) fn block(
    statements: &[Statement],
    modes: &Modes,
    visit: &mut impl FnMut(&Expression, UseMode),
) {
    use UseMode::*;
    for statement in statements {
        match &statement.kind {
            S::Return(Some(value))
            | S::Bind { value, .. }
            | S::Assign { value, .. }
            | S::Throw(value) => {
                expression(value, Consume, modes, visit);
            }
            S::Discard(value) => expression(value, Read, modes, visit),
            S::Declare { .. } => {}
            S::PutField(place, value) => {
                expression(value, Consume, modes, visit);
                expression(place, Modify, modes, visit);
            }
            S::AssignIndex {
                owner,
                index,
                value,
                previous,
            } => {
                expression(
                    index,
                    if previous.is_none() && matches!(owner.ty, Type::Dictionary(..)) {
                        Consume
                    } else {
                        Read
                    },
                    modes,
                    visit,
                );
                expression(value, Consume, modes, visit);
                expression(owner, Modify, modes, visit);
            }
            S::If { arms, alternative } => {
                for (condition, inner) in arms {
                    expression(condition, Read, modes, visit);
                    block(inner, modes, visit);
                }
                block(alternative, modes, visit);
            }
            S::For {
                iterable,
                end,
                body,
                ..
            } => {
                expression(iterable, Read, modes, visit);
                if let Some(end) = end {
                    expression(end, Read, modes, visit);
                }
                block(body, modes, visit);
            }
            S::While { condition, body } => {
                expression(condition, Read, modes, visit);
                block(body, modes, visit);
            }
            S::Try(body, catches) => {
                block(body, modes, visit);
                for catch in catches {
                    block(&catch.body, modes, visit);
                }
            }
            S::Match(value, arms) => {
                expression(
                    value,
                    if crate::ir::match_moves(value.ty, arms) {
                        Consume
                    } else {
                        Read
                    },
                    modes,
                    visit,
                );
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        expression(guard, Read, modes, visit);
                    }
                    block(&arm.body, modes, visit);
                }
            }
            S::Return(None) | S::Break | S::Continue => {}
        }
    }
}
