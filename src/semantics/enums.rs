use std::collections::HashMap;

use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{self, Expression, ExpressionKind, Type},
    syntax::ast,
};

use super::Checker;

pub(super) fn constructors(enums: &[ast::Enumeration]) -> HashMap<String, (usize, usize)> {
    enums
        .iter()
        .flat_map(|item| {
            (0..item.variants.len()).map(|index| (item.constructor(index), (item.id, index)))
        })
        .collect()
}

pub(super) fn lower(enums: &[ast::Enumeration]) -> Vec<ir::Enumeration> {
    enums
        .iter()
        .map(|item| ir::Enumeration {
            id: item.id,
            variants: item
                .variants
                .iter()
                .map(|(_, fields)| fields.iter().map(|field| field.ty).collect())
                .collect(),
        })
        .collect()
}

impl Checker<'_> {
    pub(super) fn enum_constructor(
        &mut self,
        id: usize,
        variant: usize,
        args: &[ast::Argument],
        position: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let declaration = self.enums[&id];
        let (name, fields) = &declaration.variants[variant];
        if args.len() != fields.len() || args.iter().any(|arg| arg.name.is_some()) {
            return Err(Diagnostic::new(
                position,
                format!(
                    "{}.{name} expects {} positional arguments",
                    declaration.name,
                    fields.len()
                ),
            ));
        }
        let args = args
            .iter()
            .zip(fields)
            .map(|(arg, field)| self.expect(&arg.value, field.ty, guaranteed))
            .collect::<Result<_, _>>()?;
        Ok(Expression::new(
            position,
            Type::Enum(id),
            ExpressionKind::EnumValue(id, variant, args),
        ))
    }

    pub(super) fn valid_dictionary_key(&self, key: ir::Atom) -> bool {
        match key {
            ir::Atom::Enum(id) => self.enums[&id]
                .variants
                .iter()
                .flat_map(|(_, fields)| fields)
                .all(|field| field.ty.number().is_none_or(|number| !number.floating())),
            _ => key.key(),
        }
    }
}
