use crate::syntax::ast::{Expression, ExpressionKind, Operator};

use super::Emitter;

impl Emitter {
    pub fn expression(&mut self, expression: &Expression) -> String {
        match &expression.kind {
            ExpressionKind::Integer(value) => format!("{value}_i64"),
            ExpressionKind::Boolean(value) => value.to_string(),
            ExpressionKind::Text(value) => format!("{value:?}"),
            ExpressionKind::Name(name) => format!("v_{name}"),
            ExpressionKind::Unary(operator, operand) => self.unary(*operator, operand),
            ExpressionKind::Binary(left, operator, right) => self.binary(left, *operator, right),
            ExpressionKind::Expansion {
                temporary,
                argument,
                body,
            } => {
                let argument = self.expression(argument);
                let body = self.expression(body);
                format!("{{ let v_{temporary} = {argument}; {body} }}")
            }
            ExpressionKind::Call(..) => {
                unreachable!("macro call should be expanded during checking")
            }
        }
    }

    fn unary(&mut self, operator: Operator, operand: &Expression) -> String {
        if operator == Operator::Subtract
            && matches!(operand.kind, ExpressionKind::Integer(n) if n == 1_u64 << 63)
        {
            return "i64::MIN".into();
        }
        let operand = self.expression(operand);
        match operator {
            Operator::Add => operand,
            Operator::Not => format!("!({operand})"),
            Operator::Subtract => {
                self.fatal = true;
                format!(
                    "({operand}).checked_neg().unwrap_or_else(|| cdt_fatal(\"integer overflow\"))"
                )
            }
            _ => unreachable!("invalid unary operator"),
        }
    }

    fn binary(&mut self, left: &Expression, operator: Operator, right: &Expression) -> String {
        let left = self.expression(left);
        let right = self.expression(right);
        let symbol = match operator {
            Operator::Equal => "==",
            Operator::NotEqual => "!=",
            Operator::Less => "<",
            Operator::LessEqual => "<=",
            Operator::Greater => ">",
            Operator::GreaterEqual => ">=",
            Operator::And => "&&",
            Operator::Or => "||",
            Operator::Add => return self.checked(&left, "checked_add", &right, "integer overflow"),
            Operator::Subtract => {
                return self.checked(&left, "checked_sub", &right, "integer overflow");
            }
            Operator::Multiply => {
                return self.checked(&left, "checked_mul", &right, "integer overflow");
            }
            Operator::Divide => {
                return self.checked(&left, "checked_div", &right, "invalid integer division");
            }
            Operator::Remainder => {
                self.fatal = true;
                self.remainder = true;
                return format!("cdt_remainder({left}, {right})");
            }
            Operator::Not => unreachable!("invalid binary operator"),
        };
        format!("(({left}) {symbol} ({right}))")
    }

    fn checked(&mut self, left: &str, method: &str, right: &str, failure: &str) -> String {
        self.fatal = true;
        format!("({left}).{method}({right}).unwrap_or_else(|| cdt_fatal({failure:?}))")
    }
}
