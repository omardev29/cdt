mod constants;

use std::collections::HashMap;

use crate::{
    diagnostics::{Diagnostic, Position},
    syntax::ast::{Expression, ExpressionKind, Operator, Program, Statement, StatementKind, Type},
};

pub struct CheckedProgram(Program);

impl CheckedProgram {
    pub fn ast(&self) -> &Program {
        &self.0
    }
}

pub fn check(mut program: Program) -> Result<CheckedProgram, Diagnostic> {
    let mut checker = Checker {
        result: program.result,
        scopes: Vec::new(),
    };
    let returns = checker.block(&mut program.body, true)?;
    if program.result == Type::Int && !returns {
        return Err(Diagnostic::new(
            program.position,
            "main can finish without returning an int",
        ));
    }
    Ok(CheckedProgram(program))
}

#[derive(Clone, Copy)]
struct Binding {
    declared: Type,
    mutable: bool,
}

struct Checker {
    result: Type,
    scopes: Vec<HashMap<String, Binding>>,
}

impl Checker {
    fn block(&mut self, body: &mut [Statement], guaranteed: bool) -> Result<bool, Diagnostic> {
        self.scopes.push(HashMap::new());
        let mut returns = false;
        for statement in body {
            returns |= self.statement(statement, guaranteed && !returns)?;
        }
        self.scopes.pop();
        Ok(returns)
    }

    fn binding(&self, name: &str, position: Position) -> Result<Binding, Diagnostic> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name))
            .copied()
            .ok_or_else(|| Diagnostic::new(position, format!("unknown binding '{name}'")))
    }

    fn statement(
        &mut self,
        statement: &mut Statement,
        guaranteed: bool,
    ) -> Result<bool, Diagnostic> {
        let position = statement.position;
        match &mut statement.kind {
            StatementKind::Bind {
                name,
                declared,
                mutable,
                value,
            } => {
                if *declared == Type::Void {
                    return Err(Diagnostic::new(position, "bindings cannot have type void"));
                }
                self.expect(value, *declared, guaranteed)?;
                let scope = self.scopes.last_mut().unwrap();
                if scope.contains_key(name) {
                    return Err(Diagnostic::new(
                        position,
                        format!("duplicate binding '{name}'"),
                    ));
                }
                scope.insert(
                    name.clone(),
                    Binding {
                        declared: *declared,
                        mutable: *mutable,
                    },
                );
            }
            StatementKind::Assign { name, value } => {
                let binding = self.binding(name, position)?;
                if !binding.mutable {
                    return Err(Diagnostic::new(
                        position,
                        format!("cannot assign to const binding '{name}'"),
                    ));
                }
                self.expect(value, binding.declared, guaranteed)?;
            }
            StatementKind::Output { value, newline } => {
                let name = if *newline { "println" } else { "print" };
                if self.scopes.iter().any(|scope| scope.contains_key(name)) {
                    return Err(Diagnostic::new(
                        position,
                        format!("binding '{name}' is not callable"),
                    ));
                }
                self.expression(value, guaranteed)?;
            }
            StatementKind::If { arms, alternative } => {
                let mut all_return = true;
                let mut next_is_guaranteed = guaranteed;
                for (condition, body) in arms {
                    self.expect(condition, Type::Bool, next_is_guaranteed)?;
                    let known = constants::boolean(condition);
                    all_return &= self.block(body, next_is_guaranteed && known == Some(true))?;
                    next_is_guaranteed &= known == Some(false);
                }
                let alternative_returns = self.block(alternative, next_is_guaranteed)?;
                return Ok(all_return && alternative_returns);
            }
            StatementKind::While { condition, body } => {
                self.expect(condition, Type::Bool, guaranteed)?;
                self.block(
                    body,
                    guaranteed && constants::boolean(condition) == Some(true),
                )?;
            }
            StatementKind::Return(value) => {
                match (self.result, value) {
                    (Type::Void, None) => {}
                    (Type::Int, Some(value)) => {
                        self.expect(value, Type::Int, guaranteed)?;
                        if guaranteed
                            && constants::integer(value).is_some_and(|n| !(0..=255).contains(&n))
                        {
                            return Err(Diagnostic::new(
                                value.position,
                                "main exit status must be between 0 and 255",
                            ));
                        }
                    }
                    (Type::Int, None) => {
                        return Err(Diagnostic::new(position, "expected an int return value"));
                    }
                    _ => {
                        return Err(Diagnostic::new(
                            position,
                            "a void entry point cannot return a value",
                        ));
                    }
                }
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn expect(
        &self,
        value: &mut Expression,
        expected: Type,
        guaranteed: bool,
    ) -> Result<(), Diagnostic> {
        let actual = self.expression(value, guaranteed)?;
        require_type(value.position, actual, expected)
    }

    fn expression(&self, value: &mut Expression, guaranteed: bool) -> Result<Type, Diagnostic> {
        let position = value.position;
        match &mut value.kind {
            ExpressionKind::Integer(number) if *number > i64::MAX as u64 => Err(Diagnostic::new(
                position,
                "integer literal is out of range for int",
            )),
            ExpressionKind::Integer(_) => Ok(Type::Int),
            ExpressionKind::Boolean(_) => Ok(Type::Bool),
            ExpressionKind::Text(_) => Ok(Type::Str),
            ExpressionKind::Name(name) => Ok(self.binding(name, position)?.declared),
            ExpressionKind::Unary(operator, operand) => {
                let expected = if *operator == Operator::Not {
                    Type::Bool
                } else {
                    Type::Int
                };
                if *operator != Operator::Subtract
                    || !matches!(operand.kind, ExpressionKind::Integer(n) if n == 1_u64 << 63)
                {
                    self.expect(operand, expected, guaranteed)?;
                }
                Ok(expected)
            }
            ExpressionKind::Binary(left, operator, right) => {
                let left_type = self.expression(left, guaranteed)?;
                if matches!(operator, Operator::And | Operator::Or) {
                    require_type(left.position, left_type, Type::Bool)?;
                    let known = constants::boolean(left);
                    let skipped = *operator == Operator::Or;
                    if known == Some(skipped) {
                        value.kind = ExpressionKind::Boolean(skipped);
                    } else {
                        self.expect(right, Type::Bool, guaranteed && known.is_some())?;
                    }
                    return Ok(Type::Bool);
                }

                let right_type = self.expression(right, guaranteed)?;
                require_type(right.position, right_type, left_type)?;
                match operator {
                    Operator::Equal | Operator::NotEqual => Ok(Type::Bool),
                    Operator::Less
                    | Operator::LessEqual
                    | Operator::Greater
                    | Operator::GreaterEqual => {
                        require_type(left.position, left_type, Type::Int)?;
                        Ok(Type::Bool)
                    }
                    Operator::Add
                    | Operator::Subtract
                    | Operator::Multiply
                    | Operator::Divide
                    | Operator::Remainder => {
                        require_type(left.position, left_type, Type::Int)?;
                        if guaranteed
                            && matches!(operator, Operator::Divide | Operator::Remainder)
                            && constants::integer(right) == Some(0)
                        {
                            return Err(Diagnostic::new(right.position, "integer divisor is zero"));
                        }
                        Ok(Type::Int)
                    }
                    _ => unreachable!("parser only emits binary operators here"),
                }
            }
        }
    }
}

fn require_type(position: Position, actual: Type, expected: Type) -> Result<(), Diagnostic> {
    if actual == expected {
        Ok(())
    } else {
        Err(Diagnostic::new(
            position,
            format!("expected {expected}, found {actual}"),
        ))
    }
}
