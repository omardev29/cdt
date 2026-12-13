use std::collections::HashSet;

use crate::{
    diagnostics::Diagnostic,
    ir::Type,
    syntax::ast::{Enumeration, Parameter, PatternBinding},
};

use super::{Kind, Parser};

impl Parser {
    pub(super) fn enumeration(&mut self, exported: bool) -> Result<Enumeration, Diagnostic> {
        let position = self.tokens.next().unwrap().position;
        let name = self.name()?;
        self.expect(Kind::Colon, "expected ':' after enum name")?;
        self.expect(Kind::Newline, "expected a newline before enum variants")?;
        self.expect(Kind::Indent, "expected tab-indented enum variants")?;
        let mut variants = Vec::new();
        let mut names = HashSet::new();
        while self.peek().kind != Kind::Dedent {
            let at = self.peek().position;
            let variant = self.name()?;
            if !names.insert(variant.clone()) {
                return Err(Diagnostic::new(at, "duplicate variant"));
            }
            let mut fields = Vec::new();
            if self.take_if(&Kind::LeftParen) {
                let mut field_names = HashSet::new();
                while !self.take_if(&Kind::RightParen) {
                    let position = self.peek().position;
                    let name = self.name()?;
                    if !field_names.insert(name.clone()) {
                        return Err(Diagnostic::new(position, "duplicate variant field"));
                    }
                    self.expect(Kind::Colon, "expected a variant field type")?;
                    let ty = self.type_name()?;
                    if !matches!(ty, Type::Number(_) | Type::Bool | Type::Str) {
                        return Err(Diagnostic::new(
                            position,
                            "enum payloads currently require scalar numbers, booleans, or static str",
                        ));
                    }
                    fields.push(Parameter {
                        name,
                        position,
                        ty,
                        default: None,
                        variadic: false,
                    });
                    if !self.take_if(&Kind::Comma) {
                        self.expect(Kind::RightParen, "expected ')' after variant fields")?;
                        break;
                    }
                }
            }
            variants.push((variant, fields));
            self.expect(Kind::Newline, "expected a newline after variant")?;
        }
        self.expect(Kind::Dedent, "expected end of enum")?;
        Ok(Enumeration {
            id: position.line,
            position,
            name,
            exported,
            variants,
        })
    }

    pub(super) fn enum_pattern(
        &mut self,
        mut path: String,
    ) -> Result<crate::syntax::ast::Pattern, Diagnostic> {
        self.qualified_tail(&mut path)?;
        let mut fields = Vec::new();
        if self.take_if(&Kind::LeftParen) {
            while !self.take_if(&Kind::RightParen) {
                if matches!(&self.peek().kind, Kind::Identifier(name) if name == "_") {
                    self.tokens.next();
                    fields.push(None);
                } else {
                    let position = self.peek().position;
                    let name = self.name()?;
                    self.expect(
                        Kind::Colon,
                        "expected a type annotation for a variant binding",
                    )?;
                    fields.push(Some(PatternBinding {
                        position,
                        name,
                        ty: self.type_name()?,
                    }));
                }
                if !self.take_if(&Kind::Comma) {
                    self.expect(Kind::RightParen, "expected ')' after variant pattern")?;
                    break;
                }
            }
        }
        Ok(crate::syntax::ast::Pattern::Enum(path, fields))
    }
}
