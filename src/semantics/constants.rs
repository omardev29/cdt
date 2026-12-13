use crate::syntax::ast::{Expression, ExpressionKind, Operator};

pub fn integer(expression: &Expression) -> Option<i64> {
    match &expression.kind {
        ExpressionKind::Integer(value) => i64::try_from(*value).ok(),
        ExpressionKind::Unary(Operator::Add, operand) => integer(operand),
        ExpressionKind::Unary(Operator::Subtract, operand) => {
            if matches!(operand.kind, ExpressionKind::Integer(n) if n == 1_u64 << 63) {
                Some(i64::MIN)
            } else {
                integer(operand)?.checked_neg()
            }
        }
        ExpressionKind::Binary(left, operator, right) => {
            let (left, right) = (integer(left)?, integer(right)?);
            match operator {
                Operator::Add => left.checked_add(right),
                Operator::Subtract => left.checked_sub(right),
                Operator::Multiply => left.checked_mul(right),
                Operator::Divide => left.checked_div(right),
                Operator::Remainder if right == -1 => Some(0),
                Operator::Remainder => left.checked_rem(right),
                _ => None,
            }
        }
        _ => None,
    }
}

pub fn boolean(expression: &Expression) -> Option<bool> {
    match &expression.kind {
        ExpressionKind::Boolean(value) => Some(*value),
        ExpressionKind::Unary(Operator::Not, operand) => Some(!boolean(operand)?),
        ExpressionKind::Binary(left, Operator::And, right) => {
            Some(boolean(left)? && boolean(right)?)
        }
        ExpressionKind::Binary(left, Operator::Or, right) => {
            Some(boolean(left)? || boolean(right)?)
        }
        ExpressionKind::Binary(left, operator, right) if operator.is_comparison() => {
            let (left, right) = (integer(left)?, integer(right)?);
            Some(match operator {
                Operator::Equal => left == right,
                Operator::NotEqual => left != right,
                Operator::Less => left < right,
                Operator::LessEqual => left <= right,
                Operator::Greater => left > right,
                Operator::GreaterEqual => left >= right,
                _ => unreachable!(),
            })
        }
        _ => None,
    }
}
