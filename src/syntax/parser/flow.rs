use crate::{
    diagnostics::Diagnostic,
    ir::Tag,
    syntax::ast::{Catch, MatchArm, Pattern, PatternBinding},
};

use super::{Kind, Parser, StatementKind};

impl Parser {
    pub(super) fn try_block(&mut self) -> Result<StatementKind, Diagnostic> {
        let body = self.block()?;
        let mut catches = Vec::new();
        while self.take_if(&Kind::Catch) {
            let position = self.peek().position;
            let name = self.name()?;
            self.expect(Kind::Colon, "expected ':' after catch binding")?;
            let ty = if self.peek().kind == Kind::Newline {
                None
            } else {
                let ty = self.type_name()?;
                self.expect(Kind::Colon, "expected ':' after catch type")?;
                Some(ty)
            };
            let body = self.indented_block()?;
            catches.push(Catch {
                name,
                position,
                ty,
                body,
            });
        }
        if catches.is_empty() {
            return Err(Diagnostic::new(
                self.peek().position,
                "a try block requires at least one catch",
            ));
        }
        Ok(StatementKind::Try(body, catches))
    }

    pub(super) fn match_block(&mut self) -> Result<StatementKind, Diagnostic> {
        let value = self.expression(0)?;
        self.expect(Kind::Colon, "expected ':' after match expression")?;
        self.expect(Kind::Newline, "expected a newline before cases")?;
        self.expect(Kind::Indent, "expected a tab-indented case")?;
        let mut arms = Vec::new();
        while self.take_if(&Kind::Case) {
            let position = self.peek().position;
            let pattern = self.pattern()?;
            let guard = if self.take_if(&Kind::If) {
                Some(self.expression(0)?)
            } else {
                None
            };
            let body = self.block()?;
            arms.push(MatchArm {
                position,
                pattern,
                guard,
                body,
            });
        }
        self.expect(Kind::Dedent, "expected 'case' or end of match")?;
        Ok(StatementKind::Match(value, arms))
    }

    fn pattern(&mut self) -> Result<Pattern, Diagnostic> {
        if self.take_if(&Kind::True) {
            return Ok(Pattern::Boolean(true));
        }
        if self.take_if(&Kind::False) {
            return Ok(Pattern::Boolean(false));
        }
        let position = self.peek().position;
        let name = self.name()?;
        if name == "_" {
            return Ok(Pattern::Wildcard);
        }
        if let Some(tag) = Tag::from_name(&name) {
            let payload = if self.take_if(&Kind::LeftParen) && !self.take_if(&Kind::RightParen) {
                let position = self.peek().position;
                let name = self.name()?;
                let binding = if name == "_" {
                    None
                } else {
                    self.expect(Kind::Colon, "expected type annotation for pattern binding")?;
                    Some(PatternBinding {
                        name,
                        ty: self.type_name()?,
                        position,
                    })
                };
                self.expect(Kind::RightParen, "expected ')' after pattern payload")?;
                binding
            } else {
                None
            };
            return Ok(Pattern::Tag(tag, payload));
        }
        if self
            .tokens
            .0
            .front()
            .is_some_and(|tok| tok.kind == Kind::Colon)
            && self
                .tokens
                .0
                .get(1)
                .is_some_and(|tok| tok.kind != Kind::Newline)
        {
            self.take_if(&Kind::Colon);
            return Ok(Pattern::Binding(PatternBinding {
                name,
                ty: self.type_name()?,
                position,
            }));
        }
        Err(Diagnostic::new(
            position,
            "pattern bindings require a type annotation",
        ))
    }
}
