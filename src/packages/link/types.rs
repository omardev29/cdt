use std::collections::HashMap;

use crate::{
    ir::{Atom, Type},
    syntax::ast::{self, ExpressionKind as E, Pattern, PatternPayload, StatementKind as S},
};

pub(super) fn program(program: &mut ast::Program, ids: &HashMap<usize, usize>) {
    let remap = |ty: &mut Type| {
        let id = |id: &mut usize| {
            if let Some(&known) = ids.get(id) {
                *id = known;
            }
        };
        let atom = |atom: &mut Atom| {
            if let Atom::Class(value) = atom {
                id(value);
            }
        };
        match ty {
            Type::Class(value) | Type::ClassRef(value, ..) => id(value),
            Type::Array(item) | Type::Slice(item) | Type::Option(item) | Type::Fixed(item, _) => {
                atom(item)
            }
            Type::Dictionary(key, item) | Type::Result(key, item) => {
                atom(key);
                atom(item);
            }
            _ => {}
        }
    };
    for function in &mut program.functions {
        signature(function, &remap);
    }
    for class in &mut program.classes {
        for method in &mut class.methods {
            signature(&mut method.function, &remap);
        }
        for field in &mut class.fields {
            remap(&mut field.ty);
            if let Some(value) = &mut field.initial {
                expression(value, &remap);
            }
            for accessor in [&mut field.getter, &mut field.setter].into_iter().flatten() {
                if let ast::Accessor::Inline(function) = accessor {
                    signature(function, &remap);
                }
            }
        }
    }
    for definition in &mut program.macros {
        expression(&mut definition.body, &remap);
    }
    block(&mut program.globals, &remap);
    block(&mut program.body, &remap);
}

fn signature(function: &mut ast::Function, remap: &impl Fn(&mut Type)) {
    remap(&mut function.result);
    for parameter in &mut function.parameters {
        remap(&mut parameter.ty);
        if let Some(value) = &mut parameter.default {
            expression(value, remap);
        }
    }
    block(&mut function.body, remap);
}

fn block(body: &mut [ast::Statement], remap: &impl Fn(&mut Type)) {
    let visit = |value: &mut ast::Expression| expression(value, remap);
    for statement in body {
        match &mut statement.kind {
            S::Nested(function) => signature(function, remap),
            S::Bind {
                declared, value, ..
            } => {
                if let Some(ty) = declared {
                    remap(ty);
                }
                visit(value);
            }
            S::Declare(_, ty) => remap(ty),
            S::Assign { value, .. }
            | S::Return(Some(value))
            | S::Throw(value)
            | S::Discard(value) => visit(value),
            S::AssignMember(owner, _, _, value) => {
                visit(owner);
                visit(value);
            }
            S::AssignIndex {
                owner,
                index,
                value,
                ..
            } => {
                visit(owner);
                visit(index);
                visit(value);
            }
            S::If { arms, alternative } => {
                for (condition, inner) in arms {
                    visit(condition);
                    block(inner, remap);
                }
                block(alternative, remap);
            }
            S::While { condition, body } => {
                visit(condition);
                block(body, remap);
            }
            S::For {
                declared,
                pair,
                iterable,
                end,
                body,
                ..
            } => {
                if let Some(ty) = declared {
                    remap(ty);
                }
                if let Some(binding) = pair {
                    remap(&mut binding.ty);
                }
                visit(iterable);
                if let Some(value) = end {
                    visit(value);
                }
                block(body, remap);
            }
            S::Try(body, catches) => {
                block(body, remap);
                for catch in catches {
                    if let Some(ty) = &mut catch.ty {
                        remap(ty);
                    }
                    block(&mut catch.body, remap);
                }
            }
            S::Match(value, arms) => {
                visit(value);
                for arm in arms {
                    match &mut arm.pattern {
                        Pattern::Binding(b) | Pattern::Tag(_, Some(PatternPayload::Binding(b))) => {
                            remap(&mut b.ty)
                        }
                        Pattern::Pair(pair) | Pattern::Tag(_, Some(PatternPayload::Pair(pair))) => {
                            for b in pair {
                                remap(&mut b.ty);
                            }
                        }
                        Pattern::Enum(_, items) => {
                            for b in items.iter_mut().flatten() {
                                remap(&mut b.ty);
                            }
                        }
                        _ => {}
                    }
                    if let Some(guard) = &mut arm.guard {
                        visit(guard);
                    }
                    block(&mut arm.body, remap);
                }
            }
            _ => {}
        }
    }
}

fn expression(node: &mut ast::Expression, remap: &impl Fn(&mut Type)) {
    let visit = |value: &mut ast::Expression| expression(value, remap);
    match &mut node.kind {
        E::Call(_, args, types) => {
            for ty in types {
                remap(ty);
            }
            for arg in args {
                visit(&mut arg.value);
            }
        }
        E::Member(owner, _, args) => {
            visit(owner);
            for arg in args.iter_mut().flatten() {
                visit(&mut arg.value);
            }
        }
        E::Unary(_, value)
        | E::DynIs(value, _)
        | E::DynReceiver(value, _)
        | E::Convert { value, .. }
        | E::TextView(value)
        | E::RangeMember(value, _)
        | E::Propagate(value) => visit(value),
        E::Binary(left, _, right)
        | E::RangeIndex(left, right)
        | E::RangeSearch(left, _, right)
        | E::TextAppend(left, right)
        | E::Split(left, right) => {
            visit(left);
            visit(right);
        }
        E::RangeSlice(value, limits) => {
            visit(value);
            for limit in limits.iter_mut().flatten() {
                visit(limit);
            }
        }
        E::Collection(owner, _, args) => {
            visit(owner);
            for arg in args {
                visit(arg);
            }
        }
        E::Select { condition, yes, no } => {
            visit(condition);
            visit(yes);
            visit(no);
        }
        E::Interpolate(values) | E::Fixed(values) | E::Range(values) => {
            for value in values {
                visit(value);
            }
        }
        E::Dictionary(values) => {
            for (key, value) in values {
                visit(key);
                visit(value);
            }
        }
        E::Assemble(_, fields) => {
            for (_, value) in fields {
                visit(value);
            }
        }
        _ => {}
    }
}
