use std::collections::HashMap;

use crate::{
    diagnostics::Diagnostic,
    ir::{Operator, Type},
    syntax::ast::{self, Bound, ExpressionKind as E, StatementKind as S},
};

pub(in crate::semantics) fn check_templates(functions: &[ast::Function]) -> Result<(), Diagnostic> {
    for function in functions
        .iter()
        .filter(|function| !function.generics.is_empty())
    {
        let locals = function
            .parameters
            .iter()
            .map(|p| (p.name.clone(), p.ty))
            .collect();
        let bounds = &function.generics;
        check_block(&function.body, locals, bounds)?;
    }
    Ok(())
}

type Locals = HashMap<String, Type>;

fn check_block(
    body: &[ast::Statement],
    mut locals: Locals,
    bounds: &[ast::GenericParameter],
) -> Result<(), Diagnostic> {
    for statement in body {
        match &statement.kind {
            S::Bind {
                name,
                declared,
                value,
                ..
            } => {
                let initial = check_expression(value, &locals, bounds)?;
                if let Some(ty) = declared.or(initial) {
                    locals.insert(name.clone(), ty);
                }
            }
            S::Assign { value, .. }
            | S::Return(Some(value))
            | S::Discard(value)
            | S::Throw(value) => {
                check_expression(value, &locals, bounds)?;
            }
            S::AssignMember(owner, _, _, value) => {
                check_expression(owner, &locals, bounds)?;
                check_expression(value, &locals, bounds)?;
            }
            S::Declare(name, ty) => {
                locals.insert(name.clone(), *ty);
            }
            S::AssignIndex {
                owner,
                index,
                value,
                ..
            } => {
                for part in [owner, index, value] {
                    check_expression(part, &locals, bounds)?;
                }
            }
            S::If { arms, alternative } => {
                for (condition, inner) in arms {
                    check_expression(condition, &locals, bounds)?;
                    check_block(inner, locals.clone(), bounds)?;
                }
                check_block(alternative, locals.clone(), bounds)?;
            }
            S::While { condition, body } => {
                check_expression(condition, &locals, bounds)?;
                check_block(body, locals.clone(), bounds)?;
            }
            S::For {
                pair,
                name,
                declared,
                iterable,
                end,
                body,
                ..
            } => {
                let iterable = check_expression(iterable, &locals, bounds)?;
                if let Some(end) = end {
                    check_expression(end, &locals, bounds)?;
                }
                let mut scope = locals.clone();
                let ty = declared.or_else(|| iterable.and_then(element));
                if let Some(ty) = ty {
                    scope.insert(name.clone(), ty);
                }
                if let Some(binding) = pair {
                    scope.insert(binding.name.clone(), binding.ty);
                }
                check_block(body, scope, bounds)?;
            }
            S::Try(body, catches) => {
                check_block(body, locals.clone(), bounds)?;
                for catch in catches {
                    let mut scope = locals.clone();
                    if let Some(ty) = catch.ty {
                        scope.insert(catch.name.clone(), ty);
                    }
                    check_block(&catch.body, scope, bounds)?;
                }
            }
            S::Match(subject, arms) => {
                check_expression(subject, &locals, bounds)?;
                for arm in arms {
                    let mut scope = locals.clone();
                    let mut bind = |binding: &ast::PatternBinding| {
                        scope.insert(binding.name.clone(), binding.ty);
                    };
                    use ast::{Pattern, PatternPayload};
                    match &arm.pattern {
                        Pattern::Binding(binding)
                        | Pattern::Tag(_, Some(PatternPayload::Binding(binding))) => bind(binding),
                        Pattern::Pair(pair) | Pattern::Tag(_, Some(PatternPayload::Pair(pair))) => {
                            for binding in pair {
                                bind(binding);
                            }
                        }
                        Pattern::Enum(_, items) => {
                            for binding in items.iter().flatten() {
                                bind(binding);
                            }
                        }
                        _ => {}
                    }
                    if let Some(guard) = &arm.guard {
                        check_expression(guard, &scope, bounds)?;
                    }
                    check_block(&arm.body, scope, bounds)?;
                }
            }
            S::Nested(_) | S::Using(_) | S::Return(None) | S::Break | S::Continue => {}
        }
    }
    Ok(())
}

fn element(ty: Type) -> Option<Type> {
    match ty {
        Type::Array(item)
        | Type::Fixed(item, _)
        | Type::Slice(item)
        | Type::WritableSlice(item)
        | Type::Dictionary(_, item) => Some(item.ty()),
        _ => None,
    }
}

fn check_expression(
    value: &ast::Expression,
    locals: &Locals,
    bounds: &[ast::GenericParameter],
) -> Result<Option<Type>, Diagnostic> {
    use Operator::*;
    let check = |value| check_expression(value, locals, bounds);
    let known = match &value.kind {
        E::Name(name) => locals.get(name).copied(),
        E::Null => None,
        E::DynIs(owner, _) => {
            check(owner)?;
            Some(Type::Bool)
        }
        E::DynReceiver(owner, id) => {
            check(owner)?;
            Some(Type::Class(*id))
        }

        E::Member(owner, _, args) => {
            check(owner)?;
            for arg in args.iter().flatten() {
                check(&arg.value)?;
            }
            None
        }
        E::Assemble(id, fields) => {
            for (_, value) in fields {
                check(value)?;
            }
            Some(Type::Class(*id))
        }
        E::Unary(op, inner) => {
            let ty = check(inner)?;
            if let Some(Type::Generic(index)) = ty {
                let bound = match op {
                    Add | Subtract => Bound::Numeric,
                    Complement => Bound::Integral,
                    _ => {
                        return Err(Diagnostic::new(
                            value.position,
                            "this operator needs a concrete Boolean operand",
                        ));
                    }
                };
                require(index, bound, value, bounds)?;
            }
            ty
        }
        E::Binary(left, op, right) => {
            let lhs = check(left)?;
            let rhs = check(right)?;
            for ty in [lhs, rhs] {
                if let Some(Type::Generic(index)) = ty {
                    let bound = match op {
                        Add | Subtract | Multiply | Divide | Remainder | Power => Bound::Numeric,
                        BitAnd | BitOr | BitXor | ShiftLeft | ShiftRight => Bound::Integral,
                        Equal | NotEqual => Bound::Equatable,
                        _ => {
                            return Err(Diagnostic::new(
                                value.position,
                                "this operator needs a concrete operand in a generic body",
                            ));
                        }
                    };
                    require(index, bound, value, bounds)?;
                }
            }
            if op.is_comparison() {
                Some(Type::Bool)
            } else {
                lhs.or(rhs)
            }
        }
        E::Select { condition, yes, no } => {
            check(condition)?;
            check(yes)?.or(check(no)?)
        }
        E::RangeIndex(owner, index) => {
            check(index)?;
            check(owner)?.and_then(element)
        }
        E::Call(_, args, _) => {
            for arg in args {
                check(&arg.value)?;
            }
            None
        }
        E::Range(args) | E::Fixed(args) | E::Interpolate(args) => {
            for arg in args {
                check(arg)?;
            }
            None
        }
        E::Dictionary(pairs) => {
            for (key, value) in pairs {
                check(key)?;
                check(value)?;
            }
            None
        }
        E::Collection(owner, _, args) => {
            check(owner)?;
            for arg in args {
                check(arg)?;
            }
            None
        }
        E::TextView(v) | E::Convert { value: v, .. } | E::Propagate(v) | E::RangeMember(v, _) => {
            check(v)?;
            None
        }
        E::TextAppend(a, b) | E::Split(a, b) | E::RangeSearch(a, _, b) => {
            check(a)?;
            check(b)?;
            None
        }
        E::RangeSlice(owner, bounds) => {
            check(owner)?;
            for bound in bounds.iter().flatten() {
                check(bound)?;
            }
            None
        }
        E::Integer(_) | E::Float(_) | E::Boolean(_) | E::Text(_) => None,
    };
    Ok(known)
}

fn require(
    index: usize,
    needed: Bound,
    value: &ast::Expression,
    bounds: &[ast::GenericParameter],
) -> Result<(), Diagnostic> {
    let parameter = &bounds[index];
    let direct = parameter.bounds.contains(&needed);
    let implied = match needed {
        Bound::Numeric => parameter.bounds.contains(&Bound::Integral),
        Bound::Equatable => parameter
            .bounds
            .iter()
            .any(|bound| matches!(bound, Bound::Numeric | Bound::Integral)),
        Bound::Integral => false,
    };
    if direct || implied {
        return Ok(());
    }
    Err(Diagnostic::new(
        value.position,
        format!("this use of '{}' requires {needed:?}", parameter.name),
    )
    .with_note(parameter.position, "type parameter declared here"))
}
