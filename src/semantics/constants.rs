use std::collections::HashMap;

use crate::ir::{Expression, ExpressionKind, Literal, Number, Operator};

pub fn integer(expression: &Expression) -> Option<i128> {
    match evaluate(expression)? {
        Literal::Integer(value) => Some(value),
        _ => None,
    }
}

pub fn boolean(expression: &Expression) -> Option<bool> {
    match evaluate(expression)? {
        Literal::Boolean(value) => Some(value),
        _ => None,
    }
}

pub fn evaluate(expression: &Expression) -> Option<Literal> {
    Evaluator::default().evaluate(expression)
}

pub(crate) fn checked_integer_expression<'a>(
    expression: &'a Expression,
    locals: impl Iterator<Item = (&'a str, &'a Literal)>,
) -> Option<Literal> {
    Evaluator {
        locals: locals
            .filter(|(_, value)| !matches!(value, Literal::Float(_)))
            .map(|(name, value)| (name, value.clone()))
            .collect(),
        integer_only: true,
    }
    .evaluate(expression)
}

#[derive(Default)]
struct Evaluator<'a> {
    locals: HashMap<&'a str, Literal>,
    integer_only: bool,
}

impl<'a> Evaluator<'a> {
    fn evaluate(&mut self, expression: &'a Expression) -> Option<Literal> {
        use ExpressionKind as Kind;
        use Literal::*;
        use Operator::*;
        if self.integer_only && expression.ty.number().is_some_and(Number::floating) {
            return None;
        }
        let result = match &expression.kind {
            Kind::Literal(value) => return Some(value.clone()),
            Kind::Load(name) => return self.locals.get(name.as_str()).cloned(),
            Kind::Global(_) | Kind::Call { .. } | Kind::Foreign { .. } => return None,
            Kind::Unary(operator, operand) => match (operator, self.evaluate(operand)?) {
                (Add, value) => value,
                (Not, Boolean(value)) => Boolean(!value),
                (Subtract, Integer(value)) => Integer(value.checked_neg()?),
                (Subtract, Float(value)) => Float(-value),
                (Complement, Integer(value)) => Integer(wrap(!value, expression.ty.number()?)),
                _ => return None,
            },
            Kind::Binary(left, operator, right) => {
                let lhs = self.evaluate(left)?;
                match (operator, &lhs) {
                    (And, Boolean(false)) | (Nor, Boolean(true)) => return Some(Boolean(false)),
                    (Or, Boolean(true)) => return Some(Boolean(true)),
                    _ => {}
                }
                let rhs = self.evaluate(right)?;
                evaluate_binary(left.ty.number(), *operator, lhs, rhs)?
            }
            Kind::Scoped {
                temporary,
                argument,
                body,
            } => {
                let argument = self.evaluate(argument)?;
                self.locals.insert(temporary, argument);
                let result = self.evaluate(body);
                self.locals.remove(temporary.as_str());
                return result;
            }
            Kind::Select { condition, yes, no } => {
                let Boolean(value) = self.evaluate(condition)? else {
                    return None;
                };
                return self.evaluate(if value { yes } else { no });
            }
            Kind::Convert {
                value,
                target,
                checked: false,
            } => cast(self.evaluate(value)?, *target)?,
            Kind::Propagate(conversion) => {
                let Kind::Convert {
                    value,
                    target,
                    checked: true,
                } = &conversion.kind
                else {
                    return None;
                };
                cast(self.evaluate(value)?, *target)?
            }
            Kind::Convert { checked: true, .. }
            | Kind::Range(..)
            | Kind::RangeMember(..)
            | Kind::RangeIndex(..)
            | Kind::ProvenIndex(..)
            | Kind::RangeSlice(..)
            | Kind::RangeSearch(..)
            | Kind::OwnText(..)
            | Kind::ShareText(..)
            | Kind::TextView(..)
            | Kind::ArrayView(..)
            | Kind::Split(..)
            | Kind::Fixed(..)
            | Kind::Array(..)
            | Kind::EnumValue(..)
            | Kind::Native(..)
            | Kind::Interpolate(..)
            | Kind::Dictionary(..)
            | Kind::Collection(..)
            | Kind::PackVariant(..)
            | Kind::TextAppend(..)
            | Kind::SameRef(..)
            | Kind::DynIs(..)
            | Kind::DynReceiver(..)
            | Kind::Field(..)
            | Kind::Assemble(..)
            | Kind::Null
            | Kind::BorrowClass(..)
            | Kind::RefPresent(..)
            | Kind::RefValue(..)
            | Kind::Construct(..) => return None,
        };
        if let Integer(value) = result
            && !expression.ty.number()?.holds(value)
        {
            return None;
        }
        Some(result)
    }
}

pub(crate) fn cast(value: Literal, target: Number) -> Option<Literal> {
    match value {
        Literal::Integer(value) if target.holds(value) => {
            if target.floating() {
                Some(Literal::Float(value as f64))
            } else {
                Some(Literal::Integer(value))
            }
        }
        Literal::Float(value) if target == Number::F64 => Some(Literal::Float(value)),
        Literal::Float(value) if target == Number::F32 => {
            let narrowed = f64::from(value as f32);
            (value.is_nan() || value == narrowed).then_some(Literal::Float(narrowed))
        }
        Literal::Float(value) if !target.floating() => {
            let (min, limit) = target.bounds();
            (value.is_finite()
                && value.fract() == 0.0
                && value >= min as f64
                && value < limit as f64)
                .then_some(Literal::Integer(value as i128))
        }
        _ => None,
    }
}

fn wrap(value: i128, number: Number) -> i128 {
    let masked = value & ((1_i128 << number.bits()) - 1);
    let (min, limit) = number.bounds();
    if number.signed() && masked >= limit {
        min + (masked - limit)
    } else {
        masked
    }
}

pub(crate) fn evaluate_binary(
    number: Option<Number>,
    operator: Operator,
    lhs: Literal,
    rhs: Literal,
) -> Option<Literal> {
    use Literal::*;
    use Operator::*;
    macro_rules! compare {
        ($lhs:expr, $rhs:expr) => {
            match operator {
                Equal => Some(Boolean($lhs == $rhs)),
                NotEqual => Some(Boolean($lhs != $rhs)),
                Less => Some(Boolean($lhs < $rhs)),
                LessEqual => Some(Boolean($lhs <= $rhs)),
                Greater => Some(Boolean($lhs > $rhs)),
                GreaterEqual => Some(Boolean($lhs >= $rhs)),
                _ => None,
            }
        };
    }
    match (lhs, rhs) {
        (Integer(x), Integer(y)) => {
            let number = number?;
            if operator.is_comparison() {
                return compare!(x, y);
            }
            Some(Integer(match operator {
                Add => x.checked_add(y)?,
                Subtract => x.checked_sub(y)?,
                Multiply => x.checked_mul(y)?,
                Divide => x.checked_div(y)?,
                Remainder => x.checked_rem(y)?,
                Power => {
                    if y < 0 {
                        return None;
                    }
                    match x {
                        0 => i128::from(y == 0),
                        1 => 1,
                        -1 => {
                            if y % 2 == 0 {
                                1
                            } else {
                                -1
                            }
                        }
                        _ => x.checked_pow(u32::try_from(y).ok()?)?,
                    }
                }
                BitAnd => x & y,
                BitOr => x | y,
                BitXor => x ^ y,
                ShiftLeft | ShiftRight => {
                    let count = u32::try_from(y)
                        .ok()
                        .filter(|count| *count < number.bits())?;
                    if operator == ShiftLeft {
                        wrap(x << count, number)
                    } else {
                        x >> count
                    }
                }
                _ => return None,
            }))
        }
        (Float(x), Float(y)) => {
            if operator.is_comparison() {
                return compare!(x, y);
            }
            macro_rules! math {
                ($x:expr, $y:expr) => {
                    match operator {
                        Add => $x + $y,
                        Subtract => $x - $y,
                        Multiply => $x * $y,
                        Divide => $x / $y,
                        Remainder => $x % $y,
                        _ => return None,
                    }
                };
            }
            Some(Float(if number? == Number::F32 {
                f64::from(math!(x as f32, y as f32))
            } else {
                math!(x, y)
            }))
        }
        (Boolean(x), Boolean(y)) => Some(Boolean(match operator {
            And => x && y,
            Or => x || y,
            Nor => !(x || y),
            Xor | NotEqual => x != y,
            Xnor | Equal => x == y,
            _ => return None,
        })),
        (Text(x), Text(y)) => match operator {
            Equal => Some(Boolean(x == y)),
            NotEqual => Some(Boolean(x != y)),
            _ => None,
        },
        _ => None,
    }
}
