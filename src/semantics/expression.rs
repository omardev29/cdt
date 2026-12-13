use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{Expression, ExpressionKind as Kind, Literal, Number, Operator, Type},
    syntax::ast::{Expression as Source, ExpressionKind as Syntax},
};

use super::{Checker, constants, integer_type, require_type};

impl Checker<'_> {
    pub fn expression(
        &mut self,
        source: &Source,
        context: Option<Type>,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let position = source.position;
        let numeric = context.and_then(Type::number);
        let expression = match &source.kind {
            Syntax::Integer(value) => {
                integer_literal(position, i128::from(*value), numeric.unwrap_or(Number::I64))?
            }
            Syntax::Float(raw) => float_literal(
                position,
                raw,
                numeric
                    .filter(|kind| kind.floating())
                    .unwrap_or(Number::F64),
            )?,
            Syntax::Boolean(value) => {
                Expression::literal(position, Type::Bool, Literal::Boolean(*value))
            }
            Syntax::Text(value) => {
                Expression::literal(position, Type::Str, Literal::Text(value.clone()))
            }
            Syntax::Name(name) => {
                let binding = self.binding(name, position)?;
                let kind = binding
                    .constant
                    .map_or(Kind::Load(binding.symbol), Kind::Literal);
                Expression::new(position, binding.declared, kind)
            }
            Syntax::Unary(operator, operand) => {
                self.unary(position, *operator, operand, context, guaranteed)?
            }
            Syntax::Binary(left, operator, right) => {
                self.binary(position, *operator, left, right, context, guaranteed)?
            }
            Syntax::Call(name, argument) => {
                let argument = self.expression(argument, None, guaranteed)?;
                self.expand(name, argument, position, guaranteed, context)?
            }
            Syntax::Select { condition, yes, no } => {
                let condition = self.expect(condition, Type::Bool, guaranteed)?;
                let known = constants::boolean(&condition);
                let common = context.or_else(|| self.hint(yes)).or_else(|| self.hint(no));
                let yes = self.expression(yes, common, guaranteed && known == Some(true))?;
                let no = self.expression(no, common, guaranteed && known == Some(false))?;
                require_type(position, no.ty, yes.ty)?;
                Expression::new(
                    position,
                    yes.ty,
                    Kind::Select {
                        condition: Box::new(condition),
                        yes: Box::new(yes),
                        no: Box::new(no),
                    },
                )
            }
            Syntax::Convert {
                value,
                target,
                checked,
            } => {
                if *checked && self.lookup("convert").is_some() {
                    return Err(Diagnostic::new(
                        position,
                        "binding 'convert' is not callable",
                    ));
                }
                let value = self.expression(value, None, guaranteed)?;
                let origin = require_number(&value)?;
                if !checked && !origin.lossless_into(*target) {
                    return Err(Diagnostic::new(
                        position,
                        format!(
                            "conversion from {origin} to {target} can lose information; use convert"
                        ),
                    ));
                }
                let ty = if *checked {
                    Type::Conversion(*target)
                } else {
                    Type::Number(*target)
                };
                Expression::new(
                    position,
                    ty,
                    Kind::Convert {
                        value: Box::new(value),
                        target: *target,
                        checked: *checked,
                    },
                )
            }
            Syntax::Propagate(value) => {
                let value = self.expression(value, None, guaranteed)?;
                let Type::Conversion(target) = value.ty else {
                    return Err(Diagnostic::new(
                        position,
                        "'?' expects a checked conversion result in cdt 0.3",
                    ));
                };
                Expression::new(
                    position,
                    Type::Number(target),
                    Kind::Propagate(Box::new(value)),
                )
            }
        };
        Ok(expression)
    }

    fn hint(&self, source: &Source) -> Option<Type> {
        match &source.kind {
            Syntax::Name(name) => self.lookup(name).map(|binding| binding.declared),
            Syntax::Convert {
                target,
                checked: false,
                ..
            } => Some(Type::Number(*target)),
            Syntax::Unary(Operator::Not, _) | Syntax::Boolean(_) => Some(Type::Bool),
            Syntax::Unary(_, operand) => self.hint(operand),
            Syntax::Binary(_, operator, _) if operator.is_comparison() || is_logical(*operator) => {
                Some(Type::Bool)
            }
            Syntax::Binary(left, operator, right) => self.hint(left).or_else(|| {
                (!operator.is_shift() && *operator != Operator::Power)
                    .then(|| self.hint(right))
                    .flatten()
            }),
            _ => None,
        }
    }

    fn unary(
        &mut self,
        position: Position,
        operator: Operator,
        operand: &Source,
        context: Option<Type>,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        if operator == Operator::Subtract
            && let Syntax::Integer(magnitude) = operand.kind
        {
            return integer_literal(
                position,
                -i128::from(magnitude),
                context.and_then(Type::number).unwrap_or(Number::I64),
            );
        }
        let operand = self.expression(operand, context, guaranteed)?;
        match operator {
            Operator::Not => require_type(operand.position, operand.ty, Type::Bool)?,
            Operator::Complement => {
                integer_type(operand.position, operand.ty)?;
            }
            Operator::Add | Operator::Subtract => {
                let number = require_number(&operand)?;
                if operator == Operator::Subtract && !number.signed() && !number.floating() {
                    return Err(Diagnostic::new(
                        position,
                        "cannot negate an unsigned integer",
                    ));
                }
            }
            _ => unreachable!("invalid unary operator"),
        }
        Ok(Expression::new(
            position,
            operand.ty,
            Kind::Unary(operator, Box::new(operand)),
        ))
    }

    fn binary(
        &mut self,
        position: Position,
        operator: Operator,
        left: &Source,
        right: &Source,
        context: Option<Type>,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        use Operator::*;
        if is_logical(operator) {
            let left = self.expect(left, Type::Bool, guaranteed)?;
            let known = constants::boolean(&left);
            let skipped = match operator {
                And if known == Some(false) => Some(false),
                Or | Nor if known == Some(true) => Some(operator == Or),
                _ => None,
            };
            if let Some(value) = skipped {
                return Ok(Expression::literal(
                    position,
                    Type::Bool,
                    Literal::Boolean(value),
                ));
            }
            let right = self.expect(
                right,
                Type::Bool,
                guaranteed && (known.is_some() || matches!(operator, Xor | Xnor)),
            )?;
            return Ok(binary(position, Type::Bool, operator, left, right));
        }

        let left_hint = context
            .filter(|ty| ty.number().is_some())
            .or_else(|| self.hint(left));
        let separate_right = operator.is_shift() || operator == Power;
        let common = left_hint.or_else(|| (!separate_right).then(|| self.hint(right)).flatten());
        let left = self.expression(left, common, guaranteed)?;
        let right = self.expression(
            right,
            if separate_right { None } else { common },
            guaranteed,
        )?;

        match operator {
            Equal | NotEqual => {
                require_type(right.position, right.ty, left.ty)?;
                if matches!(left.ty, Type::Conversion(_)) {
                    return Err(Diagnostic::new(
                        position,
                        "conversion results cannot be compared in cdt 0.3",
                    ));
                }
            }
            Less | LessEqual | Greater | GreaterEqual => {
                require_number(&left)?;
                require_type(right.position, right.ty, left.ty)?;
            }
            ShiftLeft | ShiftRight => {
                let number = integer_type(left.position, left.ty)?;
                integer_type(right.position, right.ty)?;
                if constants::integer(&right)
                    .is_some_and(|count| !(0..i128::from(number.bits())).contains(&count))
                {
                    return Err(Diagnostic::new(
                        right.position,
                        "shift distance is outside the integer width",
                    ));
                }
            }
            BitAnd | BitOr | BitXor => {
                integer_type(left.position, left.ty)?;
                require_type(right.position, right.ty, left.ty)?;
            }
            Power => {
                let number = require_number(&left)?;
                if number.floating() {
                    require_number(&right)?;
                } else {
                    integer_type(right.position, right.ty)?;
                }
                if matches!(constants::evaluate(&right), Some(Literal::Integer(value)) if value < 0)
                    || matches!(constants::evaluate(&right), Some(Literal::Float(value)) if value < 0.0 || value.is_nan())
                {
                    return Err(Diagnostic::new(
                        right.position,
                        "power exponent must be nonnegative and not NaN",
                    ));
                }
            }
            Add | Subtract | Multiply | Divide | Remainder => {
                let number = require_number(&left)?;
                require_type(right.position, right.ty, left.ty)?;
                if guaranteed
                    && !number.floating()
                    && matches!(operator, Divide | Remainder)
                    && constants::integer(&right) == Some(0)
                {
                    return Err(Diagnostic::new(right.position, "integer divisor is zero"));
                }
            }
            _ => unreachable!("invalid binary operator"),
        }
        let ty = if operator.is_comparison() {
            Type::Bool
        } else {
            left.ty
        };
        Ok(binary(position, ty, operator, left, right))
    }
}

fn binary(
    position: Position,
    ty: Type,
    operator: Operator,
    left: Expression,
    right: Expression,
) -> Expression {
    Expression::new(
        position,
        ty,
        Kind::Binary(Box::new(left), operator, Box::new(right)),
    )
}

fn is_logical(operator: Operator) -> bool {
    matches!(
        operator,
        Operator::And | Operator::Or | Operator::Nor | Operator::Xor | Operator::Xnor
    )
}

fn require_number(value: &Expression) -> Result<Number, Diagnostic> {
    value.ty.number().ok_or_else(|| {
        Diagnostic::new(
            value.position,
            format!("expected a numeric type, found {}", value.ty),
        )
    })
}

fn integer_literal(
    position: Position,
    value: i128,
    number: Number,
) -> Result<Expression, Diagnostic> {
    if !number.holds(value) {
        return Err(Diagnostic::new(
            position,
            format!(
                "integer literal is out of range for {number} or cannot be represented exactly"
            ),
        ));
    }
    let literal = if number.floating() {
        Literal::Float(value as f64)
    } else {
        Literal::Integer(value)
    };
    Ok(Expression::literal(position, Type::Number(number), literal))
}

fn float_literal(position: Position, raw: &str, number: Number) -> Result<Expression, Diagnostic> {
    let value = if number == Number::F32 {
        raw.parse::<f32>().ok().map(f64::from)
    } else {
        raw.parse::<f64>().ok()
    };
    let value = value.filter(|value| value.is_finite()).ok_or_else(|| {
        Diagnostic::new(
            position,
            format!("floating-point literal is out of range for {number}"),
        )
    })?;
    Ok(Expression::literal(
        position,
        Type::Number(number),
        Literal::Float(value),
    ))
}
