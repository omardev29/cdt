use std::collections::{HashMap, HashSet};

use crate::ir::{Expression, ExpressionKind as E, Function, Statement, StatementKind as S, Type};

type Errors = HashSet<Type>;

pub(super) fn infer(functions: &mut [Function]) {
    let mut effects = HashMap::<_, Errors>::new();
    loop {
        let mut changed = false;
        for function in functions.iter() {
            let inferred = block(&function.body, &effects);
            let current = effects.entry(function.symbol.clone()).or_default();
            changed |= *current != inferred;
            *current = inferred;
        }
        if !changed {
            break;
        }
    }
    for function in functions {
        let mut errors: Vec<_> = effects
            .remove(&function.symbol)
            .unwrap()
            .into_iter()
            .collect();
        errors.sort_by_key(ToString::to_string);
        function.errors = errors;
    }
}

fn block(body: &[Statement], effects: &HashMap<String, Errors>) -> Errors {
    let mut errors = Errors::new();
    for statement in body {
        match &statement.kind {
            S::Try(body, catches) => {
                let mut uncaught = block(body, effects);
                for catch in catches {
                    if let Some(ty) = catch.ty {
                        uncaught.remove(&ty);
                    } else {
                        uncaught.clear();
                    }
                    errors.extend(block(&catch.body, effects));
                }
                errors.extend(uncaught);
            }
            S::Throw(value) => {
                visit(value, effects, &mut errors);
                errors.insert(value.ty);
            }
            S::Return(Some(value))
            | S::Bind { value, .. }
            | S::Assign { value, .. }
            | S::Discard(value) => visit(value, effects, &mut errors),
            S::Declare { .. } => {}
            S::PutField(place, value) => {
                visit(place, effects, &mut errors);
                visit(value, effects, &mut errors);
            }
            S::AssignIndex {
                owner,
                index,
                value,
                ..
            } => {
                for expression in [owner, index, value] {
                    visit(expression, effects, &mut errors);
                }
            }
            S::If { arms, alternative } => {
                for (condition, body) in arms {
                    visit(condition, effects, &mut errors);
                    errors.extend(block(body, effects));
                }
                errors.extend(block(alternative, effects));
            }
            S::While { condition, body } => {
                visit(condition, effects, &mut errors);
                errors.extend(block(body, effects));
            }
            S::For {
                iterable,
                end,
                body,
                ..
            } => {
                visit(iterable, effects, &mut errors);
                if let Some(end) = end {
                    visit(end, effects, &mut errors);
                }
                errors.extend(block(body, effects));
            }
            S::Match(value, arms) => {
                visit(value, effects, &mut errors);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        visit(guard, effects, &mut errors);
                    }
                    errors.extend(block(&arm.body, effects));
                }
            }
            S::Return(None) | S::Break | S::Continue => {}
        }
    }
    errors
}

fn visit(value: &Expression, effects: &HashMap<String, Errors>, errors: &mut Errors) {
    match &value.kind {
        E::Call {
            symbol,
            evaluated,
            mode,
            ..
        } => {
            if *mode != crate::ir::CallMode::Spawn {
                errors.extend(effects.get(symbol).into_iter().flatten().copied());
            }
            for (_, argument) in evaluated {
                visit(argument, effects, errors);
            }
        }
        E::Propagate(value) => {
            let ty = match value.ty {
                Type::Conversion(_) => Type::ConversionError,
                Type::Result(_, err) => err.ty(),
                Type::SplitResult(..) => Type::BoundsError,
                _ => unreachable!("checked Result propagation"),
            };
            errors.insert(ty);
            visit(value, effects, errors);
        }
        E::Assemble(_, fields) => {
            for (_, value) in fields {
                visit(value, effects, errors);
            }
        }
        E::Null => {}
        E::DynIs(value, _)
        | E::DynReceiver(value, _)
        | E::Field(value, _)
        | E::BorrowClass(value)
        | E::RefPresent(value)
        | E::RefValue(value)
        | E::Unary(_, value)
        | E::OwnText(value)
        | E::ShareText(value)
        | E::TextView(value)
        | E::ArrayView(value)
        | E::Convert { value, .. }
        | E::RangeMember(value, _)
        | E::Construct(_, Some(value)) => visit(value, effects, errors),
        E::SameRef(left, right)
        | E::Binary(left, _, right)
        | E::TextAppend(left, right)
        | E::Split(left, right, _)
        | E::RangeIndex(left, right)
        | E::ProvenIndex(left, right)
        | E::RangeSearch(left, _, right)
        | E::Scoped {
            argument: left,
            body: right,
            ..
        } => {
            visit(left, effects, errors);
            visit(right, effects, errors);
        }
        E::Native(crate::ir::Native::ThreadJoin, args, _) => {
            if let Type::Thread(_, id) = args[0].ty {
                errors.extend(
                    effects
                        .get(&format!("fn_{id}"))
                        .into_iter()
                        .flatten()
                        .copied(),
                );
            }
            visit(&args[0], effects, errors);
        }
        E::Foreign { args, .. } | E::Native(_, args, _) | E::Interpolate(args) => {
            for arg in args {
                visit(arg, effects, errors);
            }
        }
        E::PackVariant(value) => visit(value, effects, errors),
        E::Collection(owner, _, args) => {
            visit(owner, effects, errors);
            for arg in args {
                visit(arg, effects, errors);
            }
        }
        E::Dictionary(pairs) => {
            for (key, value) in pairs {
                visit(key, effects, errors);
                visit(value, effects, errors);
            }
        }
        E::Select { condition, yes, no } => {
            for item in [condition, yes, no] {
                visit(item, effects, errors);
            }
        }
        E::Range(arguments)
        | E::Fixed(arguments)
        | E::Array(arguments)
        | E::EnumValue(_, _, arguments) => {
            for item in arguments {
                visit(item, effects, errors);
            }
        }
        E::RangeSlice(value, limits) => {
            visit(value, effects, errors);
            for item in limits.iter().flatten() {
                visit(item, effects, errors);
            }
        }
        E::Construct(_, None) | E::Literal(_) | E::Load(_) | E::Global(_) => {}
    }
}
