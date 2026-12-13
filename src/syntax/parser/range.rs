use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{RangeMember, RangeSearch},
};

use super::{Expression, ExpressionKind, Kind, Parser};

impl Parser {
    pub(super) fn range_member(&mut self, receiver: Expression) -> Result<Expression, Diagnostic> {
        let position = self.peek().position;
        let name = self.name()?;
        let receiver = Box::new(receiver);
        if crate::ir::Native::from_method(&name).is_some() {
            self.expect(Kind::LeftParen, "expected '(' after method name")?;
            let mut arguments = vec![crate::syntax::ast::Argument {
                name: None,
                value: *receiver,
            }];
            arguments.extend(self.call_arguments()?);
            return Ok(Expression {
                position,
                kind: ExpressionKind::Call(format!("#method_{name}"), arguments, Vec::new()),
            });
        }
        if let Some(operation) = crate::ir::CollectionOp::from_name(&name) {
            self.expect(Kind::LeftParen, "expected '(' after collection method")?;
            let arguments = self
                .call_arguments()?
                .into_iter()
                .map(|argument| {
                    if argument.name.is_some() {
                        Err(Diagnostic::new(
                            argument.value.position,
                            "collection methods take positional arguments",
                        ))
                    } else {
                        Ok(argument.value)
                    }
                })
                .collect::<Result<_, _>>()?;
            return Ok(Expression {
                position,
                kind: ExpressionKind::Collection(receiver, operation, arguments),
            });
        }
        let kind = match name.as_str() {
            "split_at" => {
                self.expect(Kind::LeftParen, "expected '(' after split_at")?;
                let cut = Box::new(self.expression(0)?);
                self.expect(Kind::RightParen, "expected ')' after the split position")?;
                ExpressionKind::Split(receiver, cut)
            }
            "view" => {
                self.expect(Kind::LeftParen, "expected '(' after view")?;
                self.expect(Kind::RightParen, "view() takes no arguments")?;
                ExpressionKind::TextView(receiver)
            }
            "append" => {
                self.expect(Kind::LeftParen, "expected '(' after append")?;
                let text = Box::new(self.expression(0)?);
                self.expect(Kind::RightParen, "expected ')' after append argument")?;
                ExpressionKind::TextAppend(receiver, text)
            }
            "start" => ExpressionKind::RangeMember(receiver, RangeMember::Start),
            "stop" => ExpressionKind::RangeMember(receiver, RangeMember::Stop),
            "step" => ExpressionKind::RangeMember(receiver, RangeMember::Step),
            "count" | "index" => {
                let method = if name == "count" {
                    RangeSearch::Count
                } else {
                    RangeSearch::Index
                };
                self.expect(Kind::LeftParen, "expected '(' after range method")?;
                let argument = Box::new(self.expression(0)?);
                self.expect(Kind::RightParen, "expected ')' after range method argument")?;
                ExpressionKind::RangeSearch(receiver, method, argument)
            }
            _ => {
                return Err(
                    Diagnostic::new(position, format!("unknown member '{name}'")).suggest(
                        &name,
                        ["start", "stop", "step", "count", "index", "view", "append"],
                    ),
                );
            }
        };
        Ok(Expression { position, kind })
    }

    pub(super) fn range_subscript(
        &mut self,
        receiver: Expression,
        position: Position,
    ) -> Result<Expression, Diagnostic> {
        let start = self.slice_bound()?;
        let receiver = Box::new(receiver);
        let kind = if self.take_if(&Kind::Colon) {
            let stop = self.slice_bound()?;
            let step = if self.take_if(&Kind::Colon) {
                self.slice_bound()?
            } else {
                None
            };
            ExpressionKind::RangeSlice(receiver, [start, stop, step])
        } else {
            let index = start.ok_or_else(|| {
                Diagnostic::new(self.peek().position, "expected a range index or slice")
            })?;
            ExpressionKind::RangeIndex(receiver, index)
        };
        self.expect(
            Kind::RightBracket,
            "expected ']' after range index or slice",
        )?;
        Ok(Expression { position, kind })
    }

    fn slice_bound(&mut self) -> Result<Option<Box<Expression>>, Diagnostic> {
        if matches!(self.peek().kind, Kind::Colon | Kind::RightBracket) {
            Ok(None)
        } else {
            self.expression(0).map(Box::new).map(Some)
        }
    }
}

impl Parser {
    pub(super) fn fixed_type(&mut self) -> Result<crate::ir::Type, Diagnostic> {
        use crate::ir::{Atom, Type};
        let position = self.peek().position;
        let item = self
            .type_name()?
            .atom()
            .filter(|item| *item != Atom::Void)
            .ok_or_else(|| {
                Diagnostic::new(
                    position,
                    "fixed arrays currently require a scalar element type",
                )
            })?;
        self.expect(
            Kind::Semicolon,
            "expected ';' before the fixed array length",
        )?;
        let position = self.peek().position;
        let Some(token) = self
            .tokens
            .next_if(|tok| matches!(tok.kind, Kind::Integer(_)))
        else {
            return Err(Diagnostic::new(
                position,
                "expected a fixed array length literal",
            ));
        };
        let Kind::Integer(size) = token.kind else {
            unreachable!()
        };
        let size = usize::try_from(size)
            .map_err(|_| Diagnostic::new(position, "fixed array length is out of range"))?;
        self.expect(Kind::RightBracket, "expected ']' after the array length")?;
        Ok(Type::Fixed(item, size))
    }

    pub(super) fn fixed_literal(&mut self, position: Position) -> Result<Expression, Diagnostic> {
        let mut elements = Vec::new();
        while !self.take_if(&Kind::RightBracket) {
            elements.push(self.expression(0)?);
            if !self.take_if(&Kind::Comma) {
                self.expect(
                    Kind::RightBracket,
                    "expected ',' or ']' after array element",
                )?;
                break;
            }
        }
        Ok(Expression {
            position,
            kind: ExpressionKind::Fixed(elements),
        })
    }
}

impl Parser {
    pub(super) fn dictionary_literal(
        &mut self,
        position: Position,
    ) -> Result<Expression, Diagnostic> {
        let mut entries = Vec::new();
        while !self.take_if(&Kind::RightBrace) {
            let key = self.expression(0)?;
            self.expect(Kind::Colon, "expected ':' between dictionary key and value")?;
            entries.push((key, self.expression(0)?));
            if !self.take_if(&Kind::Comma) {
                self.expect(
                    Kind::RightBrace,
                    "expected ',' or '}' after dictionary entry",
                )?;
                break;
            }
        }
        Ok(Expression {
            position,
            kind: ExpressionKind::Dictionary(entries),
        })
    }
}
