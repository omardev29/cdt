use crate::{
    diagnostics::Diagnostic,
    ir::{Operator, Type},
    syntax::ast::{Bound, GenericParameter},
};

use super::{Kind, Parser};

impl Parser {
    pub(super) fn generic_parameters(&mut self) -> Result<Vec<GenericParameter>, Diagnostic> {
        if !self.take_if(&Kind::LeftBracket) {
            return Ok(Vec::new());
        }
        let mut parameters = Vec::new();
        loop {
            let position = self.peek().position;
            let name = self.name()?;
            if self
                .type_variables
                .insert(name.clone(), parameters.len())
                .is_some()
            {
                return Err(Diagnostic::new(position, "duplicate type parameter"));
            }
            let mut bounds = Vec::new();
            if self.take_if(&Kind::Colon) {
                loop {
                    let position = self.peek().position;
                    let name = self.name()?;
                    let bound = match name.as_str() {
                        "Numeric" => Bound::Numeric,
                        "Integral" => Bound::Integral,
                        "Equatable" => Bound::Equatable,
                        _ => {
                            return Err(Diagnostic::new(
                                position,
                                format!("unknown generic requirement '{name}'"),
                            ));
                        }
                    };
                    if bounds.contains(&bound) {
                        return Err(Diagnostic::new(position, "repeated generic requirement"));
                    }
                    bounds.push(bound);
                    if !self.take_if(&Kind::Operator(Operator::Add)) {
                        break;
                    }
                }
            }
            parameters.push(GenericParameter {
                name,
                position,
                bounds,
            });
            if !self.take_if(&Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::RightBracket, "expected ']' after type parameters")?;
        Ok(parameters)
    }

    pub(super) fn explicit_types(&mut self) -> Result<Vec<Type>, Diagnostic> {
        if !self.has_double_colon() {
            return Ok(Vec::new());
        }
        self.tokens.next();
        self.tokens.next();
        self.expect(Kind::LeftBracket, "expected '[' after '::'")?;
        let mut types = Vec::new();
        loop {
            types.push(self.type_name()?);
            if !self.take_if(&Kind::Comma) {
                break;
            }
        }
        self.expect(Kind::RightBracket, "expected ']' after type arguments")?;
        Ok(types)
    }
}
