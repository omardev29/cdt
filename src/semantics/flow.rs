use std::collections::{HashMap, HashSet};

use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{self, Atom, Expression, ExpressionKind, Tag, Type},
    syntax::ast,
};

use super::{Binding, Checker, require_type};

impl Checker<'_> {
    pub(super) fn construct(
        &mut self,
        tag: Tag,
        arguments: &[ast::Argument],
        position: Position,
        guaranteed: bool,
        context: Option<Type>,
    ) -> Result<Expression, Diagnostic> {
        if arguments.len() > 1 || arguments.iter().any(|arg| arg.name.is_some()) {
            return Err(Diagnostic::new(
                position,
                "a variant takes at most one positional payload",
            ));
        }
        let source = arguments.first().map(|arg| &arg.value);
        let (ty, payload) = if let Some(ty) = context {
            let item = tag_payload(ty, tag).ok_or_else(|| {
                Diagnostic::new(position, format!("{} does not construct {ty}", tag.name()))
            })?;
            let payload = match (item, source) {
                (Some(item), Some(value)) if item != Type::Void => {
                    Some(self.expect(value, item, guaranteed)?)
                }
                (Some(Type::Void) | None, None) => None,
                _ => {
                    return Err(Diagnostic::new(
                        position,
                        "incorrect payload for this variant",
                    ));
                }
            };
            (ty, payload)
        } else if tag == Tag::Some
            && let Some(source) = source
        {
            let value = self.expression(source, None, guaranteed)?;
            let atom = value
                .ty
                .atom()
                .filter(|atom| *atom != Atom::Void)
                .ok_or_else(|| {
                    Diagnostic::new(position, "Some requires a scalar payload in this release")
                })?;
            (Type::Option(atom), Some(value))
        } else {
            return Err(Diagnostic::new(
                position,
                format!("{} requires an expected Option or Result type", tag.name()),
            ));
        };
        Ok(Expression::new(
            position,
            ty,
            ExpressionKind::Construct(tag, payload.map(Box::new)),
        ))
    }

    pub(super) fn try_block(
        &mut self,
        statements: &[ast::Statement],
        catches: &[ast::Catch],
        guaranteed: bool,
    ) -> Result<(ir::StatementKind, bool), Diagnostic> {
        let (body, mut returns) = self.block(statements, guaranteed)?;
        let mut seen = HashSet::new();
        let mut lowered = Vec::new();
        for catch in catches {
            if seen.contains(&None) || !seen.insert(catch.ty) {
                return Err(Diagnostic::new(catch.position, "unreachable catch clause"));
            }
            if catch
                .ty
                .is_some_and(|ty| ty == Type::Void || ty.atom().is_none() || ty.linear())
            {
                return Err(Diagnostic::new(
                    catch.position,
                    "catch requires a scalar error type",
                ));
            }
            self.scopes.push(HashMap::new());
            let symbol =
                self.pattern_binding(&catch.name, catch.ty.unwrap_or(Type::Error), catch.position)?;
            let (body, exits) = self.statements(&catch.body, false)?;
            self.end_scope();
            returns &= exits;
            lowered.push(ir::Catch {
                symbol,
                ty: catch.ty,
                body,
            });
        }
        Ok((ir::StatementKind::Try(body, lowered), returns))
    }

    pub(super) fn match_block(
        &mut self,
        source: &ast::Expression,
        arms: &[ast::MatchArm],
        guaranteed: bool,
    ) -> Result<(ir::StatementKind, bool), Diagnostic> {
        let value = self.expression(source, None, guaranteed)?;
        let variant_count = match value.ty {
            Type::Enum(id) => self.enums[&id].variants.len(),
            _ => 2,
        };
        let mut covering = HashSet::new();
        let mut all = false;
        let mut returns = true;
        let mut lowered = Vec::new();
        for arm in arms {
            if all {
                return Err(Diagnostic::new(arm.position, "unreachable match case"));
            }
            self.scopes.push(HashMap::new());
            let (pattern, coverage) = match &arm.pattern {
                ast::Pattern::Wildcard => (ir::Pattern::Wildcard, None),
                ast::Pattern::Null => {
                    if !matches!(value.ty, Type::ClassRef(_, _, true)) {
                        return Err(Diagnostic::new(
                            arm.position,
                            "case null requires a nullable class reference",
                        ));
                    }
                    (ir::Pattern::Tag(Tag::None, None), Some(1))
                }
                ast::Pattern::Binding(binding)
                    if let Type::ClassRef(id, dynamic, true) = value.ty
                        && binding.ty == Type::ClassRef(id, dynamic, false) =>
                {
                    let symbol =
                        self.pattern_binding(&binding.name, binding.ty, binding.position)?;
                    (
                        ir::Pattern::Tag(Tag::Some, Some(ir::PatternPayload::Binding(symbol))),
                        Some(0),
                    )
                }
                ast::Pattern::Binding(binding) => {
                    if matches!(value.ty, Type::Variant | Type::VariantView) {
                        if binding.ty == Type::Variant {
                            if value.ty == Type::Variant && arm.guard.is_some() {
                                return Err(Diagnostic::new(
                                    binding.position,
                                    "whole Variant bindings cannot move in a guard",
                                ));
                            }
                            let symbol =
                                self.pattern_binding(&binding.name, value.ty, binding.position)?;
                            (ir::Pattern::Binding(symbol), None)
                        } else {
                            if value.ty == Type::VariantView && binding.ty.linear() {
                                return Err(Diagnostic::new(
                                    binding.position,
                                    "cannot move an owned payload out of a borrowed Variant",
                                ));
                            }
                            if binding.ty.linear() && arm.guard.is_some() {
                                return Err(Diagnostic::new(
                                    binding.position,
                                    "guarded extraction currently requires a copyable payload",
                                ));
                            }
                            if matches!(binding.ty, Type::Void | Type::Error)
                                || super::ownership::borrowed(binding.ty) && binding.ty != Type::Str
                            {
                                return Err(Diagnostic::new(
                                    binding.position,
                                    "this type is not an owned Variant payload",
                                ));
                            }
                            let symbol =
                                self.pattern_binding(&binding.name, binding.ty, binding.position)?;
                            (ir::Pattern::Variant(binding.ty, symbol), None)
                        }
                    } else {
                        let symbol = self.lower_pattern_binding(binding, value.ty)?;
                        (ir::Pattern::Binding(symbol), None)
                    }
                }
                ast::Pattern::Boolean(literal) => {
                    require_type(arm.position, value.ty, Type::Bool)?;
                    (ir::Pattern::Boolean(*literal), Some(usize::from(*literal)))
                }
                ast::Pattern::Enum(name, bindings) => {
                    let Some(&(id, variant)) = self.constructors.get(name) else {
                        return Err(Diagnostic::new(arm.position, "unknown enum variant"));
                    };
                    require_type(arm.position, value.ty, Type::Enum(id))?;
                    let fields = &self.enums[&id].variants[variant].1;
                    if fields.len() != bindings.len() {
                        return Err(Diagnostic::new(
                            arm.position,
                            "enum pattern must cover each variant field",
                        ));
                    }
                    let symbols = bindings
                        .iter()
                        .zip(fields)
                        .map(|(binding, field)| {
                            binding
                                .as_ref()
                                .map(|binding| self.lower_pattern_binding(binding, field.ty))
                                .transpose()
                        })
                        .collect::<Result<_, _>>()?;
                    (ir::Pattern::Enum(id, variant, symbols), Some(variant))
                }
                ast::Pattern::Literal(literal) => {
                    let literal = self.expect(literal, value.ty, guaranteed)?;
                    let constant = super::constants::evaluate(&literal).ok_or_else(|| {
                        Diagnostic::new(literal.position, "expected a literal pattern")
                    })?;
                    (ir::Pattern::Literal(constant, value.ty), None)
                }
                ast::Pattern::Pair(bindings) => (
                    ir::Pattern::Pair(self.lower_pair(bindings, value.ty)?),
                    None,
                ),
                ast::Pattern::Tag(tag, binding) => {
                    let payload = tag_payload(value.ty, *tag).ok_or_else(|| {
                        Diagnostic::new(
                            arm.position,
                            format!("{} is not a variant of {}", tag.name(), value.ty),
                        )
                    })?;
                    let payload = binding
                        .as_ref()
                        .map(|binding| {
                            let ty = payload.ok_or_else(|| {
                                Diagnostic::new(arm.position, "this variant has no payload")
                            })?;
                            match binding {
                                ast::PatternPayload::Binding(binding) => self
                                    .lower_pattern_binding(binding, ty)
                                    .map(ir::PatternPayload::Binding),
                                ast::PatternPayload::Pair(bindings) => {
                                    self.lower_pair(bindings, ty).map(ir::PatternPayload::Pair)
                                }
                            }
                        })
                        .transpose()?;
                    let variant = match tag {
                        Tag::Some | Tag::Ok => 0,
                        Tag::None | Tag::Err => 1,
                    };
                    (ir::Pattern::Tag(*tag, payload), Some(variant))
                }
            };
            if let Some(variant) = coverage
                && covering.contains(&variant)
            {
                return Err(Diagnostic::new(arm.position, "unreachable match case"));
            }
            let guard = arm
                .guard
                .as_ref()
                .map(|guard| self.expect(guard, Type::Bool, false))
                .transpose()?;
            if guard.is_some()
                && (value.ty.linear() && !matches!(value.ty, Type::Variant)
                    || matches!(
                        value.ty,
                        Type::SplitPair(_, true) | Type::SplitResult(_, true)
                    ))
            {
                return Err(Diagnostic::new(
                    arm.position,
                    "guards on owned aggregate payloads are not supported",
                ));
            }
            if guard.is_none()
                && !matches!(pattern, ir::Pattern::Literal(..) | ir::Pattern::Variant(..))
            {
                if let Some(variant) = coverage {
                    covering.insert(variant);
                    all = covering.len() == variant_count;
                } else {
                    all = true;
                }
            }
            let (body, exits) = self.statements(&arm.body, false)?;
            self.end_scope();
            returns &= exits;
            lowered.push(ir::MatchArm {
                pattern,
                guard,
                body,
            });
        }
        if !all {
            return Err(Diagnostic::new(source.position, "match is not exhaustive")
                .with_help("cover each variant with an unguarded case or add 'case _:'"));
        }
        Ok((ir::StatementKind::Match(value, lowered), returns))
    }

    fn lower_pattern_binding(
        &mut self,
        binding: &ast::PatternBinding,
        ty: Type,
    ) -> Result<String, Diagnostic> {
        if !matches!((binding.ty, ty), (Type::Slice(a), Type::WritableSlice(b)) if a == b) {
            require_type(binding.position, binding.ty, ty)?;
        }
        self.pattern_binding(&binding.name, ty, binding.position)
    }

    fn lower_pair(
        &mut self,
        bindings: &[ast::PatternBinding; 2],
        ty: Type,
    ) -> Result<[String; 2], Diagnostic> {
        let Type::SplitPair(item, writable) = ty else {
            return Err(Diagnostic::new(
                bindings[0].position,
                "this tuple pattern needs a split_at pair",
            ));
        };
        let slice = if writable {
            Type::WritableSlice(item)
        } else {
            Type::Slice(item)
        };
        let [first, second] = bindings;
        Ok([
            self.lower_pattern_binding(first, slice)?,
            self.lower_pattern_binding(second, slice)?,
        ])
    }

    pub(super) fn pattern_binding(
        &mut self,
        name: &str,
        ty: Type,
        position: Position,
    ) -> Result<String, Diagnostic> {
        let symbol = self.symbol(name);
        self.bind(
            name,
            Binding {
                declared: ty,
                mutable: false,
                symbol: symbol.clone(),
                position,
                constant: None,
                global: false,
                parameter: false,
            },
            position,
        )?;
        Ok(symbol)
    }
}

fn tag_payload(ty: Type, tag: Tag) -> Option<Option<Type>> {
    Some(match (ty, tag) {
        (Type::Option(item), Tag::Some)
        | (Type::Result(item, _), Tag::Ok)
        | (Type::Result(_, item), Tag::Err) => Some(item.ty()),
        (Type::Option(_), Tag::None) => None,
        (Type::Conversion(number), Tag::Ok) => Some(Type::Number(number)),
        (Type::Conversion(_), Tag::Err) => Some(Type::ConversionError),
        (Type::SplitResult(item, writable), Tag::Ok) => Some(Type::SplitPair(item, writable)),
        (Type::SplitResult(..), Tag::Err) => Some(Type::BoundsError),
        _ => return None,
    })
}
