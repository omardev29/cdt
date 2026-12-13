use crate::{
    diagnostics::{Diagnostic, Position},
    syntax::lexer::{self, Part},
};

use super::{Expression, ExpressionKind, Kind, Parser};

impl Parser {
    pub(super) fn interpolation(
        &self,
        parts: Vec<Part>,
        position: Position,
    ) -> Result<Expression, Diagnostic> {
        let expressions = parts
            .into_iter()
            .map(|part| match part {
                Part::Literal(text) => Ok(Expression {
                    position,
                    kind: ExpressionKind::Text(text),
                }),
                Part::Hole { offset, source } => {
                    let start = Position {
                        column: position.column + offset,
                        ..position
                    };
                    let tokens = lexer::macro_expression(&source, start)?;
                    let mut parser = Parser::new(tokens);
                    parser.imported_names = self.imported_names.clone();
                    parser.enum_types = self.enum_types.clone();
                    parser.type_variables = self.type_variables.clone();
                    let expression = parser.expression(0)?;
                    parser.expect(Kind::End, "unexpected text in interpolation")?;
                    Ok(expression)
                }
            })
            .collect::<Result<_, _>>()?;
        Ok(Expression {
            position,
            kind: ExpressionKind::Interpolate(expressions),
        })
    }
}
