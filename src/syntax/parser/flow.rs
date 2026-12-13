use crate::{
    diagnostics::Diagnostic,
    ir::Tag,
    syntax::ast::{Catch, MatchArm, Pattern, PatternBinding, PatternPayload},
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
        if self.take_if(&Kind::Null) {
            return Ok(Pattern::Null);
        }
        if self.take_if(&Kind::True) {
            return Ok(Pattern::Boolean(true));
        }
        if self.take_if(&Kind::False) {
            return Ok(Pattern::Boolean(false));
        }
        if self.take_if(&Kind::LeftParen) {
            return self.pair_pattern().map(Pattern::Pair);
        }
        if matches!(
            self.peek().kind,
            Kind::Integer(_)
                | Kind::Float(_)
                | Kind::Text(_)
                | Kind::Operator(crate::ir::Operator::Add | crate::ir::Operator::Subtract)
        ) {
            let literal = self.expression(15)?;
            let valid = match &literal.kind {
                crate::syntax::ast::ExpressionKind::Integer(_)
                | crate::syntax::ast::ExpressionKind::Float(_)
                | crate::syntax::ast::ExpressionKind::Text(_) => true,
                crate::syntax::ast::ExpressionKind::Unary(_, value) => matches!(
                    value.kind,
                    crate::syntax::ast::ExpressionKind::Integer(_)
                        | crate::syntax::ast::ExpressionKind::Float(_)
                ),
                _ => false,
            };
            if !valid {
                return Err(Diagnostic::new(
                    literal.position,
                    "expected a literal pattern",
                ));
            }
            return Ok(Pattern::Literal(literal));
        }
        let position = self.peek().position;
        let name = self.name()?;
        if self.peek().kind == Kind::Dot {
            return self.enum_pattern(name);
        }
        if name == "_" {
            return Ok(Pattern::Wildcard);
        }
        if let Some(tag) = Tag::from_name(&name) {
            let payload = if self.take_if(&Kind::LeftParen) && !self.take_if(&Kind::RightParen) {
                let payload = if self.take_if(&Kind::LeftParen) {
                    Some(PatternPayload::Pair(self.pair_pattern()?))
                } else if matches!(&self.peek().kind, Kind::Identifier(name) if name == "_") {
                    self.tokens.next();
                    None
                } else {
                    Some(PatternPayload::Binding(self.pattern_binding()?))
                };
                self.expect(Kind::RightParen, "expected ')' after pattern payload")?;
                payload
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

    fn pattern_binding(&mut self) -> Result<PatternBinding, Diagnostic> {
        let position = self.peek().position;
        let name = self.name()?;
        self.expect(Kind::Colon, "expected type annotation for pattern binding")?;
        Ok(PatternBinding {
            name,
            ty: self.type_name()?,
            position,
        })
    }

    pub(super) fn pair_pattern(&mut self) -> Result<[PatternBinding; 2], Diagnostic> {
        let first = self.pattern_binding()?;
        self.expect(Kind::Comma, "expected ',' between tuple bindings")?;
        let second = self.pattern_binding()?;
        self.expect(Kind::RightParen, "expected ')' after tuple pattern")?;
        Ok([first, second])
    }
}
