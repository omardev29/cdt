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
        let kind = match name.as_str() {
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
                    Diagnostic::new(position, format!("unknown member '{name}'"))
                        .suggest(&name, ["start", "stop", "step", "count", "index"]),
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
