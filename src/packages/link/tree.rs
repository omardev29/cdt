use std::collections::HashSet;

use crate::{
    diagnostics::{Diagnostic, Position},
    syntax::ast::{self, Expression, ExpressionKind as E, Pattern, Statement, StatementKind as S},
};

use super::{Names, using};

type Locals = HashSet<String>;

pub(super) fn rewrite_block(
    body: &mut Vec<Statement>,
    symbols: &Names,
    locals: Locals,
) -> Result<(), Diagnostic> {
    block(body, symbols.clone(), locals, &mut resolve)
}

pub(super) fn rewrite_expression(
    value: &mut Expression,
    symbols: &Names,
    locals: &Locals,
) -> Result<(), Diagnostic> {
    expression(value, symbols, locals, &mut resolve)
}

pub(crate) fn free_names(function: &ast::Function) -> (Locals, Locals) {
    let locals = function
        .parameters
        .iter()
        .map(|parameter| parameter.name.clone())
        .collect();
    let mut values = Locals::new();
    let mut calls = Locals::new();
    block(
        &mut function.body.clone(),
        Names::new(),
        locals,
        &mut |name, _, _, locals, call| {
            if !locals.contains(name) {
                if call {
                    calls.insert(name.clone());
                } else {
                    values.insert(name.clone());
                }
            }
            Ok(())
        },
    )
    .expect("linked function has no unresolved using declaration");
    (values, calls)
}

fn resolve(
    name: &mut String,
    position: Position,
    symbols: &Names,
    locals: &Locals,
    _call: bool,
) -> Result<(), Diagnostic> {
    if !locals.contains(name) {
        if let Some(resolved) = symbols.get(name) {
            *name = resolved.clone();
        } else if name.contains('.') {
            return Err(Diagnostic::new(
                position,
                format!("qualified symbol '{name}' is not visible"),
            ));
        }
    }
    Ok(())
}

pub(super) fn dependencies(
    value: &Expression,
    functions: &[ast::Function],
    macros: &[ast::Macro],
) -> Vec<String> {
    let mut names = Vec::new();
    let mut calls = Vec::new();
    let mut visit = |name: &mut String, _, _: &Names, locals: &Locals, call| {
        if !locals.contains(name) {
            if call {
                calls.push(name.clone());
            } else {
                names.push(name.clone());
            }
        }
        Ok(())
    };
    expression(
        &mut value.clone(),
        &Names::new(),
        &Locals::new(),
        &mut visit,
    )
    .unwrap();
    let mut seen = Locals::new();
    while let Some(call) = calls.pop() {
        if !seen.insert(call.clone()) {
            continue;
        }
        let mut visit = |name: &mut String, _, _: &Names, locals: &Locals, call| {
            if !locals.contains(name) {
                if call {
                    calls.push(name.clone());
                } else {
                    names.push(name.clone());
                }
            }
            Ok(())
        };
        for function in functions
            .iter()
            .filter(|function| function.name == call || function.aliases.contains(&call))
        {
            let locals = function
                .parameters
                .iter()
                .map(|param| param.name.clone())
                .collect();
            block(&mut function.body.clone(), Names::new(), locals, &mut visit).unwrap();
        }
        for definition in macros.iter().filter(|definition| definition.name == call) {
            let locals = Locals::from([definition.parameter.clone()]);
            expression(
                &mut definition.body.clone(),
                &Names::new(),
                &locals,
                &mut visit,
            )
            .unwrap();
        }
    }
    names
}

fn block(
    body: &mut Vec<Statement>,
    mut symbols: Names,
    mut locals: Locals,
    visit: &mut impl FnMut(&mut String, Position, &Names, &Locals, bool) -> Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    for statement in &mut *body {
        match &mut statement.kind {
            S::Nested(function) => {
                let mut inner = locals.clone();
                inner.insert(function.name.clone());
                inner.extend(
                    function
                        .parameters
                        .iter()
                        .map(|parameter| parameter.name.clone()),
                );
                for parameter in &mut function.parameters {
                    if let Some(default) = &mut parameter.default {
                        expression(default, &symbols, &Locals::new(), visit)?;
                    }
                }
                block(&mut function.body, symbols.clone(), inner, visit)?;
                locals.insert(function.name.clone());
            }
            S::Using(path) => {
                using(&mut symbols, path)?;
            }
            S::Bind { name, value, .. } => {
                expression(value, &symbols, &locals, visit)?;
                locals.insert(name.clone());
            }
            S::Assign { name, value } => {
                visit(name, statement.position, &symbols, &locals, false)?;
                expression(value, &symbols, &locals, visit)?;
            }
            S::AssignMember(owner, _, _, value) => {
                expression(owner, &symbols, &locals, visit)?;
                expression(value, &symbols, &locals, visit)?;
            }
            S::Declare(..) => {}
            S::AssignIndex {
                owner,
                index,
                value,
                ..
            } => {
                for expression_at in [owner, index, value] {
                    expression(expression_at, &symbols, &locals, visit)?;
                }
            }
            S::Return(Some(value)) | S::Throw(value) | S::Discard(value) => {
                expression(value, &symbols, &locals, visit)?;
            }
            S::If { arms, alternative } => {
                for (condition, inner) in arms {
                    expression(condition, &symbols, &locals, visit)?;
                    block(inner, symbols.clone(), locals.clone(), visit)?;
                }
                block(alternative, symbols.clone(), locals.clone(), visit)?;
            }
            S::While { condition, body } => {
                expression(condition, &symbols, &locals, visit)?;
                block(body, symbols.clone(), locals.clone(), visit)?;
            }
            S::For {
                pair,
                name,
                iterable,
                end,
                body,
                ..
            } => {
                expression(iterable, &symbols, &locals, visit)?;
                if let Some(value) = end {
                    expression(value, &symbols, &locals, visit)?;
                }
                let mut inner = locals.clone();
                inner.insert(name.clone());
                if let Some(binding) = pair {
                    inner.insert(binding.name.clone());
                }
                block(body, symbols.clone(), inner, visit)?;
            }
            S::Try(body, catches) => {
                block(body, symbols.clone(), locals.clone(), visit)?;
                for catch in catches {
                    let mut inner = locals.clone();
                    inner.insert(catch.name.clone());
                    block(&mut catch.body, symbols.clone(), inner, visit)?;
                }
            }
            S::Match(value, arms) => {
                expression(value, &symbols, &locals, visit)?;
                for arm in arms {
                    let mut inner = locals.clone();
                    match &arm.pattern {
                        Pattern::Binding(binding)
                        | Pattern::Tag(_, Some(ast::PatternPayload::Binding(binding))) => {
                            inner.insert(binding.name.clone());
                        }
                        Pattern::Pair(bindings)
                        | Pattern::Tag(_, Some(ast::PatternPayload::Pair(bindings))) => {
                            inner.extend(bindings.iter().map(|binding| binding.name.clone()));
                        }
                        Pattern::Enum(_, bindings) => {
                            inner.extend(
                                bindings
                                    .iter()
                                    .flatten()
                                    .map(|binding| binding.name.clone()),
                            );
                        }
                        _ => {}
                    }
                    if let Pattern::Enum(name, _) = &mut arm.pattern {
                        visit(name, arm.position, &symbols, &locals, true)?;
                    }
                    if let Some(guard) = &mut arm.guard {
                        expression(guard, &symbols, &inner, visit)?;
                    }
                    block(&mut arm.body, symbols.clone(), inner, visit)?;
                }
            }
            S::Return(None) | S::Break | S::Continue => {}
        }
    }
    body.retain(|stmt| !matches!(stmt.kind, S::Using(_)));
    Ok(())
}

fn expression(
    value: &mut Expression,
    symbols: &Names,
    locals: &Locals,
    visit: &mut impl FnMut(&mut String, Position, &Names, &Locals, bool) -> Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    match &mut value.kind {
        E::Name(name) => visit(name, value.position, symbols, locals, false)?,
        E::Member(owner, _, arguments) => {
            expression(owner, symbols, locals, visit)?;
            for item in arguments.iter_mut().flatten() {
                expression(&mut item.value, symbols, locals, visit)?;
            }
        }
        E::Assemble(_, fields) => {
            for (_, value) in fields {
                expression(value, symbols, locals, visit)?;
            }
        }
        E::Null => {}
        E::Call(name, arguments, _) => {
            visit(name, value.position, symbols, locals, true)?;
            for item in arguments {
                expression(&mut item.value, symbols, locals, visit)?;
            }
        }
        E::DynIs(value, _)
        | E::DynReceiver(value, _)
        | E::Unary(_, value)
        | E::TextView(value)
        | E::Convert { value, .. }
        | E::Propagate(value)
        | E::RangeMember(value, _) => {
            expression(value, symbols, locals, visit)?;
        }
        E::Binary(left, _, right)
        | E::Split(left, right)
        | E::RangeIndex(left, right)
        | E::RangeSearch(left, _, right)
        | E::TextAppend(left, right) => {
            expression(left, symbols, locals, visit)?;
            expression(right, symbols, locals, visit)?;
        }
        E::Collection(owner, _, args) => {
            expression(owner, symbols, locals, visit)?;
            for arg in args {
                expression(arg, symbols, locals, visit)?;
            }
        }
        E::Dictionary(pairs) => {
            for (key, value) in pairs {
                expression(key, symbols, locals, visit)?;
                expression(value, symbols, locals, visit)?;
            }
        }
        E::Select { condition, yes, no } => {
            for item in [condition, yes, no] {
                expression(item, symbols, locals, visit)?;
            }
        }
        E::Range(items) | E::Fixed(items) | E::Interpolate(items) => {
            for item in items {
                expression(item, symbols, locals, visit)?;
            }
        }
        E::RangeSlice(value, limits) => {
            expression(value, symbols, locals, visit)?;
            for item in limits.iter_mut().flatten() {
                expression(item, symbols, locals, visit)?;
            }
        }
        E::Integer(_) | E::Float(_) | E::Boolean(_) | E::Text(_) => {}
    }
    Ok(())
}
