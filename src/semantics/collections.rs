use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{Atom, CollectionOp as Op, Expression, ExpressionKind as E, Type},
    syntax::ast::{Expression as Source, ExpressionKind as S},
};

use super::{Checker, require_type};

impl Checker<'_> {
    pub(super) fn array_literal(
        &mut self,
        values: &[Source],
        position: Position,
        context: Option<Type>,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let (item, expected) = match context {
            Some(Type::Fixed(item, size)) => {
                if size != values.len() {
                    return Err(Diagnostic::new(
                        position,
                        format!("expected {size} array elements, found {}", values.len()),
                    ));
                }
                (item, Type::Fixed(item, size))
            }
            Some(Type::Array(item)) => (item, Type::Array(item)),
            _ => {
                let first = values.first().ok_or_else(|| {
                    Diagnostic::new(position, "an empty array requires an element type")
                })?;
                let item = self
                    .expression(first, None, guaranteed)?
                    .ty
                    .atom()
                    .filter(|item| *item != Atom::Void)
                    .ok_or_else(|| {
                        Diagnostic::new(first.position, "unsupported array element type")
                    })?;
                (item, Type::Array(item))
            }
        };
        if matches!(expected, Type::Fixed(..)) && item.ty().linear() {
            return Err(Diagnostic::new(
                position,
                "fixed arrays currently require copyable elements",
            ));
        }
        let items = values
            .iter()
            .map(|value| self.owned_literal(value, item.ty(), guaranteed))
            .collect::<Result<_, _>>()?;
        Ok(Expression::new(
            position,
            expected,
            if matches!(expected, Type::Array(_)) {
                E::Array(items)
            } else {
                E::Fixed(items)
            },
        ))
    }

    pub(super) fn dictionary_literal(
        &mut self,
        pairs: &[(Source, Source)],
        position: Position,
        context: Option<Type>,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let Some(Type::Dictionary(key, item)) = context else {
            return Err(Diagnostic::new(
                position,
                "a dictionary literal requires a Dictionary key and value type",
            ));
        };
        if !self.valid_dictionary_key(key) {
            return Err(Diagnostic::new(
                position,
                "this enum key has a payload without hashing support",
            ));
        }
        let pairs = pairs
            .iter()
            .map(|(k, v)| {
                Ok((
                    self.owned_literal(k, key.ty(), guaranteed)?,
                    self.owned_literal(v, item.ty(), guaranteed)?,
                ))
            })
            .collect::<Result<_, _>>()?;
        Ok(Expression::new(
            position,
            Type::Dictionary(key, item),
            E::Dictionary(pairs),
        ))
    }

    pub(super) fn owned_literal(
        &mut self,
        source: &Source,
        ty: Type,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        if ty == Type::String && matches!(source.kind, S::Text(_)) {
            let text = self.expect(source, Type::Str, guaranteed)?;
            return Ok(Expression::new(
                text.position,
                Type::String,
                E::OwnText(Box::new(text)),
            ));
        }
        self.expect(source, ty, guaranteed)
    }

    pub(super) fn dictionary_key(
        &mut self,
        source: &Source,
        key: Atom,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        if key == Atom::String {
            let value = self.expression(source, None, guaranteed)?;
            if matches!(value.ty, Type::Str | Type::String) {
                return Ok(value);
            }
            return Err(Diagnostic::new(
                value.position,
                "a string dictionary key needs str or String",
            ));
        }
        self.expect(source, key.ty(), guaranteed)
    }

    pub(super) fn collection_call(
        &mut self,
        source: &Source,
        op: Op,
        args: &[Source],
        position: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        if op.mutates() {
            let S::Name(name) = &source.kind else {
                return Err(Diagnostic::new(
                    source.position,
                    "collection mutation requires a named owner",
                ));
            };
            let binding = self.binding(name, source.position)?;
            if !binding.mutable && !binding.parameter {
                return Err(Diagnostic::new(
                    source.position,
                    "collection mutation needs a mutable binding",
                ));
            }
        }
        let receiver = self.expression(source, None, guaranteed)?;
        let error = || {
            Diagnostic::new(
                position,
                format!(
                    "unsupported collection method or argument count for {}",
                    receiver.ty
                ),
            )
        };
        let (ty, args) = match (receiver.ty, op, args) {
            (Type::Array(item), Op::Push, [value]) => (
                Type::Void,
                vec![self.owned_literal(value, item.ty(), guaranteed)?],
            ),
            (Type::Array(item), Op::Pop, []) => (Type::Option(item), Vec::new()),
            (Type::Array(_), Op::Reserve, [len]) => {
                (Type::Void, vec![self.expect(len, Type::INT, guaranteed)?])
            }
            (
                Type::Array(item)
                | Type::Fixed(item, _)
                | Type::Slice(item)
                | Type::WritableSlice(item),
                Op::Get,
                [index],
            ) => {
                if item.ty().linear() {
                    return Err(Diagnostic::new(
                        position,
                        "checked access to a borrowed aggregate payload is not supported",
                    ));
                }
                (
                    Type::Option(item),
                    vec![self.expect(index, Type::INT, guaranteed)?],
                )
            }
            (Type::Dictionary(key, item), Op::Get | Op::Remove, [index]) => {
                if op == Op::Get && item.ty().linear() {
                    return Err(Diagnostic::new(
                        position,
                        "checked access to a borrowed aggregate payload is not supported",
                    ));
                }
                (
                    Type::Option(item),
                    vec![self.dictionary_key(index, key, guaranteed)?],
                )
            }
            (Type::Dictionary(key, item), Op::Insert, [index, value]) => (
                Type::Option(item),
                vec![
                    self.owned_literal(index, key.ty(), guaranteed)?,
                    self.owned_literal(value, item.ty(), guaranteed)?,
                ],
            ),
            (Type::Dictionary(key, item), Op::Keys | Op::Values | Op::Items, []) => {
                if !matches!(receiver.kind, E::Load(_)) {
                    return Err(Diagnostic::new(
                        position,
                        "dictionary iteration needs a named owner",
                    ));
                }
                (
                    if op == Op::Items {
                        Type::DictionaryItems(key, item)
                    } else {
                        Type::DictionaryIter(key, item, op == Op::Keys)
                    },
                    Vec::new(),
                )
            }
            _ => return Err(error()),
        };
        Ok(Expression::new(
            position,
            ty,
            E::Collection(Box::new(receiver), op, args),
        ))
    }

    pub(super) fn index(
        &mut self,
        value: &Source,
        index: &Source,
        position: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let owner = self.expression(value, None, guaranteed)?;
        let (item, index) = match owner.ty {
            Type::Slice(item)
            | Type::WritableSlice(item)
            | Type::Fixed(item, _)
            | Type::Array(item) => (item.ty(), self.expect(index, Type::INT, guaranteed)?),
            Type::Dictionary(key, item) => {
                (item.ty(), self.dictionary_key(index, key, guaranteed)?)
            }
            _ => {
                require_type(owner.position, owner.ty, Type::Range)?;
                (Type::INT, self.expect(index, Type::INT, guaranteed)?)
            }
        };
        let item = match item {
            Type::String => Type::Str,
            Type::Variant => Type::VariantView,
            ty => ty,
        };
        if matches!(item, Type::Str | Type::VariantView)
            && !matches!(owner.kind, E::Load(_) | E::Global(_))
        {
            return Err(Diagnostic::new(
                position,
                "a borrowed element requires a named collection",
            ));
        }
        Ok(Expression::new(
            position,
            item,
            E::RangeIndex(Box::new(owner), Box::new(index)),
        ))
    }
}

impl Checker<'_> {
    pub(super) fn pack_variant(value: Expression) -> Result<Expression, Diagnostic> {
        if matches!(value.ty, Type::Void | Type::Error | Type::VariantView)
            || super::ownership::borrowed(value.ty) && value.ty != Type::Str
        {
            return Err(Diagnostic::new(
                value.position,
                "Variant needs an owned value or a static payload",
            ));
        }
        Ok(Expression::new(
            value.position,
            Type::Variant,
            E::PackVariant(Box::new(value)),
        ))
    }
}

impl Checker<'_> {
    pub(super) fn assign_index(
        &mut self,
        source: &Source,
        index: &Source,
        value: &Source,
        compound: Option<crate::ir::Operator>,
        guaranteed: bool,
    ) -> Result<crate::ir::StatementKind, Diagnostic> {
        let S::Name(name) = &source.kind else {
            return Err(Diagnostic::new(
                source.position,
                "indexed assignment requires a named array or slice",
            ));
        };
        let binding = self.binding(name, source.position)?;
        let owner = self.expression(source, None, guaranteed)?;
        let mutable = binding.mutable || binding.parameter;
        let (item, index) = match owner.ty {
            Type::Dictionary(key, item) if mutable => (
                item,
                if compound.is_some() {
                    self.dictionary_key(index, key, guaranteed)?
                } else {
                    self.owned_literal(index, key.ty(), guaranteed)?
                },
            ),
            Type::Fixed(item, _) if binding.mutable => {
                (item, self.expect(index, Type::INT, guaranteed)?)
            }
            Type::Array(item) if mutable => (item, self.expect(index, Type::INT, guaranteed)?),
            Type::WritableSlice(item) => (item, self.expect(index, Type::INT, guaranteed)?),
            _ => {
                return Err(Diagnostic::new(
                    source.position,
                    "indexed assignment requires a writable array or slice",
                ));
            }
        };
        let (previous, value) = if let Some(operator) = compound {
            let placeholder = "#indexed_previous".to_owned();
            let symbol = self.symbol("previous");
            self.scopes.push(std::collections::HashMap::from([(
                placeholder.clone(),
                super::Binding {
                    declared: item.ty(),
                    mutable: false,
                    symbol: symbol.clone(),
                    position: source.position,
                    constant: None,
                    global: false,
                    parameter: false,
                },
            )]));
            let expression = Source {
                position: value.position,
                kind: S::Binary(
                    Box::new(Source {
                        position: source.position,
                        kind: S::Name(placeholder),
                    }),
                    operator,
                    Box::new(value.clone()),
                ),
            };
            let checked = self.expect(&expression, item.ty(), guaranteed);
            self.scopes.pop();
            (Some(symbol), checked?)
        } else {
            (None, self.owned_literal(value, item.ty(), guaranteed)?)
        };
        Ok(crate::ir::StatementKind::AssignIndex {
            owner,
            index,
            value,
            previous,
        })
    }
}

pub(super) fn iteration_type(item: Atom) -> (Type, Type) {
    match item {
        Atom::String => (Type::Str, Type::Str),
        Atom::Variant => (Type::Variant, Type::VariantView),
        _ => (item.ty(), item.ty()),
    }
}
