use crate::ir::{Expression, ExpressionKind as E, StatementKind as S, Type};

use super::{
    Ranges,
    evaluate::{Facts, integer, value},
};

pub(super) fn fold(node: &mut Expression, facts: &Facts, ranges: &Ranges, bounded: bool) {
    if !matches!(node.kind, E::Literal(_))
        && let Some(literal) = value(node, facts)
    {
        node.kind = E::Literal(literal);
        return;
    }
    children(node, |child| fold(child, facts, ranges, bounded));
    if bounded
        && let E::RangeIndex(owner, index) = &node.kind
        && let Type::Fixed(item, size) = owner.ty
        && item.ty() == node.ty
        && matches!(node.ty, Type::Number(_) | Type::Bool | Type::Str)
    {
        let bounds = integer(index, facts).map(|item| (item, item)).or_else(|| {
            if let E::Load(name) = &index.kind {
                ranges.get(name).copied()
            } else {
                None
            }
        });
        if bounds.is_some_and(|(lo, hi)| lo >= 0 && hi < size as i128) {
            let E::RangeIndex(owner, index) = std::mem::replace(&mut node.kind, E::Null) else {
                unreachable!()
            };
            node.kind = E::ProvenIndex(owner, index);
        }
    }
}

pub(super) fn children(node: &mut Expression, mut visit: impl FnMut(&mut Expression)) {
    match &mut node.kind {
        E::Call { evaluated, .. } => {
            for (_, argument) in evaluated {
                visit(argument);
            }
        }
        E::Assemble(_, fields) => {
            for (_, expr) in fields {
                visit(expr);
            }
        }
        E::Select { condition, yes, no } => {
            visit(condition);
            visit(yes);
            visit(no);
        }
        E::Binary(left, _, right)
        | E::RangeIndex(left, right)
        | E::ProvenIndex(left, right)
        | E::RangeSearch(left, _, right)
        | E::Split(left, right, _)
        | E::TextAppend(left, right)
        | E::SameRef(left, right)
        | E::Scoped {
            argument: left,
            body: right,
            ..
        } => {
            visit(left);
            visit(right);
        }
        E::Dictionary(pairs) => {
            for (key, value) in pairs {
                visit(key);
                visit(value);
            }
        }
        E::Fixed(items)
        | E::Array(items)
        | E::EnumValue(_, _, items)
        | E::Interpolate(items)
        | E::Range(items)
        | E::Foreign { args: items, .. }
        | E::Native(_, items, _) => items.iter_mut().for_each(visit),
        E::RangeSlice(owner, bounds) => {
            visit(owner);
            bounds.iter_mut().flatten().for_each(|bound| visit(bound));
        }
        E::Collection(owner, _, args) => {
            visit(owner);
            args.iter_mut().for_each(visit);
        }
        E::Field(owner, _)
        | E::BorrowClass(owner)
        | E::RefPresent(owner)
        | E::DynIs(owner, _)
        | E::DynReceiver(owner, _)
        | E::RefValue(owner)
        | E::Unary(_, owner)
        | E::Convert { value: owner, .. }
        | E::Propagate(owner)
        | E::OwnText(owner)
        | E::ShareText(owner)
        | E::TextView(owner)
        | E::ArrayView(owner)
        | E::PackVariant(owner)
        | E::RangeMember(owner, _)
        | E::Construct(_, Some(owner)) => visit(owner),
        E::Literal(_) | E::Load(_) | E::Global(_) | E::Null | E::Construct(_, None) => {}
    }
}

pub(super) fn statement(statement: &mut S, mut visit: impl FnMut(&mut Expression)) {
    match statement {
        S::Return(Some(value))
        | S::Throw(value)
        | S::Discard(value)
        | S::Assign { value, .. }
        | S::Bind { value, .. } => visit(value),
        S::PutField(place, value) => {
            visit(place);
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
        S::While { condition, .. } => visit(condition),
        S::For { iterable, end, .. } => {
            visit(iterable);
            if let Some(end) = end {
                visit(end);
            }
        }
        S::If { arms, .. } => {
            for (condition, _) in arms {
                visit(condition);
            }
        }
        S::Match(subject, arms) => {
            visit(subject);
            for arm in arms {
                if let Some(guard) = &mut arm.guard {
                    visit(guard);
                }
            }
        }
        _ => {}
    }
}
