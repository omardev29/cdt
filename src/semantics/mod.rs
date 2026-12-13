mod constants;

use std::collections::HashMap;

use crate::{
    diagnostics::{Diagnostic, Position},
    syntax::ast::{
        Expression, ExpressionKind, Macro, Operator, Program, Statement, StatementKind, Type,
    },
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
        scopes: vec![HashMap::new()],
        macros: program
            .macros
            .iter()
            .map(|definition| (definition.name.as_str(), definition))
            .collect(),
        next_symbol: 0,
    };
    checker.statements(&mut program.globals, true)?;
    let returns = if program.script {
        checker.statements(&mut program.body, true)?
    } else {
        checker.block(&mut program.body, true)?
    };
    if program.result == Type::Int && !returns {
        return Err(Diagnostic::new(
            program.position,
            "main can finish without returning an int",
        ));
    }
    Ok(CheckedProgram(program))
}

#[derive(Clone)]
struct Binding {
    declared: Type,
    mutable: bool,
    symbol: String,
    line: usize,
}

struct Checker<'a> {
    result: Type,
    scopes: Vec<HashMap<String, Binding>>,
    macros: HashMap<&'a str, &'a Macro>,
    next_symbol: usize,
}

impl Checker<'_> {
    fn block(&mut self, body: &mut [Statement], guaranteed: bool) -> Result<bool, Diagnostic> {
        self.scopes.push(HashMap::new());
        let result = self.statements(body, guaranteed);
        self.scopes.pop();
        result
    }

    fn statements(&mut self, body: &mut [Statement], guaranteed: bool) -> Result<bool, Diagnostic> {
        let mut returns = false;
        for statement in body {
            returns |= self.statement(statement, guaranteed && !returns)?;
        }
        Ok(returns)
    }

    fn symbol(&mut self, name: &str) -> String {
        let symbol = format!("{name}_{}", self.next_symbol);
        self.next_symbol += 1;
        symbol
    }

    fn binding(&self, name: &str, position: Position) -> Result<Binding, Diagnostic> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name))
            .cloned()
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
                if self.scopes.len() == 1 && self.macros.contains_key(name.as_str()) {
                    return Err(Diagnostic::new(
                        position,
                        format!("binding '{name}' conflicts with a macro"),
                    ));
                }
                let symbol = self.symbol(name);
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
                        symbol: symbol.clone(),
                        line: position.line,
                    },
                );
                *name = symbol;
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
                *name = binding.symbol;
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
        &mut self,
        value: &mut Expression,
        expected: Type,
        guaranteed: bool,
    ) -> Result<(), Diagnostic> {
        let actual = self.expression(value, guaranteed)?;
        require_type(value.position, actual, expected)
    }

    fn expression(&mut self, value: &mut Expression, guaranteed: bool) -> Result<Type, Diagnostic> {
        let position = value.position;
        match &mut value.kind {
            ExpressionKind::Integer(number) if *number > i64::MAX as u64 => Err(Diagnostic::new(
                position,
                "integer literal is out of range for int",
            )),
            ExpressionKind::Integer(_) => Ok(Type::Int),
            ExpressionKind::Boolean(_) => Ok(Type::Bool),
            ExpressionKind::Text(_) => Ok(Type::Str),
            ExpressionKind::Name(name) => {
                let binding = self.binding(name, position)?;
                *name = binding.symbol;
                Ok(binding.declared)
            }
            ExpressionKind::Call(name, argument) => {
                let declared = self.expression(argument, guaranteed)?;
                let (temporary, body, result) =
                    self.expand(name, declared, position, guaranteed)?;
                value.kind = ExpressionKind::Expansion {
                    temporary,
                    argument: argument.clone(),
                    body: Box::new(body),
                };
                Ok(result)
            }
            ExpressionKind::Expansion { .. } => {
                unreachable!("expansion is produced by the checker")
            }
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

    fn expand(
        &mut self,
        name: &str,
        declared: Type,
        position: Position,
        guaranteed: bool,
    ) -> Result<(String, Expression, Type), Diagnostic> {
        let definition = self
            .macros
            .get(name)
            .copied()
            .filter(|definition| definition.body.position.line < position.line)
            .ok_or_else(|| Diagnostic::new(position, format!("no visible macro '{name}'")))?;
        let temporary = self.symbol("macro_argument");
        let visible = self.scopes[0]
            .iter()
            .filter(|(_, binding)| binding.line < definition.body.position.line)
            .map(|(name, binding)| (name.clone(), binding.clone()))
            .collect();
        let parameter = Binding {
            declared,
            mutable: false,
            symbol: temporary.clone(),
            line: definition.body.position.line,
        };
        let caller = std::mem::replace(
            &mut self.scopes,
            vec![
                visible,
                HashMap::from([(definition.parameter.clone(), parameter)]),
            ],
        );
        let mut body = definition.body.clone();
        let result = self.expression(&mut body, guaranteed);
        self.scopes = caller;
        let result = result.map_err(|error| {
            Diagnostic::new(
                position,
                format!(
                    "in expansion of '{name}' ({}:{}): {}",
                    error.position.line, error.position.column, error.message
                ),
            )
        })?;
        Ok((temporary, body, result))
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
