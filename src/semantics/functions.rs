use std::collections::{HashMap, HashSet};

use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{self, Expression, ExpressionKind, Number, Operator, Type},
    syntax::ast,
};

use super::{Binding, Checker, constants};

pub(super) type Overloads<'a> = HashMap<&'a str, Vec<(usize, &'a ast::Function)>>;

pub(super) fn register(functions: &[ast::Function]) -> Result<Overloads<'_>, Diagnostic> {
    let mut groups = Overloads::new();
    for (id, function) in functions.iter().enumerate() {
        let group = groups.entry(function.name.as_str()).or_default();
        let shape = |other: &ast::Function| {
            other
                .parameters
                .iter()
                .map(|p| (p.ty, p.variadic))
                .collect::<Vec<_>>()
        };
        if let Some((_, other)) = group
            .iter()
            .find(|(_, other)| shape(other) == shape(function))
        {
            return Err(Diagnostic::new(
                function.position,
                format!("duplicate overload of '{}'", function.name),
            )
            .with_note(
                other.position,
                "previous declaration of this parameter shape",
            ));
        }
        let mut names = HashSet::new();
        for parameter in &function.parameters {
            if !names.insert(&parameter.name) {
                return Err(Diagnostic::new(
                    parameter.position,
                    format!("duplicate parameter '{}'", parameter.name),
                ));
            }
        }
        group.push((id, function));
        for alias in &function.aliases {
            groups
                .entry(alias.as_str())
                .or_default()
                .push((id, function));
        }
    }
    Ok(groups)
}

impl Checker<'_> {
    pub(super) fn function_bodies(
        &mut self,
        functions: &[ast::Function],
    ) -> Result<Vec<ir::Function>, Diagnostic> {
        let mut lowered = Vec::new();
        for (id, function) in functions.iter().enumerate() {
            for parameter in &function.parameters {
                if let Some(default) = &parameter.default {
                    self.default_argument(default, parameter.ty)?;
                }
            }
            self.scopes.push(HashMap::new());
            self.result = function.result;
            let mut parameters = Vec::new();
            for parameter in &function.parameters {
                let symbol = self.symbol(&parameter.name);
                let ty = if parameter.variadic {
                    Type::Slice(parameter.ty.atom().unwrap())
                } else {
                    parameter.ty
                };
                self.bind(
                    &parameter.name,
                    Binding {
                        declared: ty,
                        mutable: false,
                        symbol: symbol.clone(),
                        position: parameter.position,
                        constant: None,
                        global: false,
                        parameter: true,
                    },
                    parameter.position,
                )?;
                parameters.push((symbol, ty));
            }
            let (body, returns) = self.statements(&function.body, true)?;
            self.scopes.pop();
            self.ended_bindings.clear();
            if function.result != Type::Void && !returns {
                return Err(Diagnostic::new(
                    function.position,
                    format!(
                        "function '{}' can finish without returning {}",
                        function.name, function.result
                    ),
                ));
            }
            lowered.push(ir::Function {
                symbol: format!("fn_{id}"),
                result: function.result,
                errors: Vec::new(),
                position: function.position,
                parameters,
                modes: vec![ir::UseMode::Read; function.parameters.len()],
                return_origin: None,
                variadic: function
                    .parameters
                    .last()
                    .is_some_and(|param| param.variadic),
                body,
            });
        }
        Ok(lowered)
    }

    pub(super) fn call_function(
        &mut self,
        name: &str,
        arguments: &[ast::Argument],
        position: Position,
        guaranteed: bool,
        context: Option<Type>,
    ) -> Result<Expression, Diagnostic> {
        if self.lookup(name).is_some() {
            return Err(Diagnostic::new(
                position,
                format!("binding '{name}' is not callable"),
            ));
        }
        if name == "String" {
            let [argument] = arguments else {
                return Err(Diagnostic::new(
                    position,
                    "String() takes one text argument",
                ));
            };
            if argument.name.is_some() {
                return Err(Diagnostic::new(
                    position,
                    "String() takes a positional argument",
                ));
            }
            let value = self.expect(&argument.value, Type::Str, guaranteed)?;
            return Ok(Expression::new(
                position,
                Type::String,
                ExpressionKind::OwnText(Box::new(value)),
            ));
        }
        if let Some(tag) = ir::Tag::from_name(name) {
            return self.construct(tag, arguments, position, guaranteed, context);
        }
        let Some(overloads) = self.functions.get(name) else {
            return self.expand(name, arguments, position, guaranteed, context);
        };
        let mut viable = Vec::new();
        let mut first_failure = None;
        for &(id, function) in overloads {
            let mut trial = self.clone();
            match trial.candidate(id, function, arguments, position, guaranteed) {
                Ok((score, value)) => {
                    viable.push((score, value, trial.next_symbol, function.position))
                }
                Err(error) if first_failure.is_none() => first_failure = Some(error),
                Err(_) => {}
            }
        }
        viable.sort_by_key(|item| item.0);
        if viable.len() > 1 && viable[0].0 == viable[1].0 {
            return Err(
                Diagnostic::new(position, format!("ambiguous call to '{name}'"))
                    .with_note(viable[0].3, "equally ranked candidate")
                    .with_note(viable[1].3, "equally ranked candidate"),
            );
        }
        if let Some((_, expression, counter, _)) = viable.into_iter().next() {
            self.next_symbol = counter;
            Ok(expression)
        } else {
            let error = first_failure.unwrap();
            if overloads.len() == 1 {
                Err(error)
            } else {
                Err(Diagnostic::new(
                    position,
                    format!("no overload of '{name}' matches these arguments"),
                )
                .with_note(error.position, error.message))
            }
        }
    }

    fn default_argument(
        &self,
        source: &ast::Expression,
        ty: Type,
    ) -> Result<Expression, Diagnostic> {
        let mut trial = self.clone();
        trial.scopes.truncate(1);
        // Defaults are scalar constants; calls are outside the current static evaluator.
        trial.functions.clear();
        let value = trial.expect(source, ty, true)?;
        let literal = constants::evaluate(&value).ok_or_else(|| {
            Diagnostic::new(
                source.position,
                "a default argument must be a static constant",
            )
        })?;
        Ok(Expression::literal(source.position, ty, literal))
    }

    fn candidate(
        &mut self,
        id: usize,
        function: &ast::Function,
        arguments: &[ast::Argument],
        position: Position,
        guaranteed: bool,
    ) -> Result<((bool, usize, usize), Expression), Diagnostic> {
        let params = &function.parameters;
        let variadic = params.last().filter(|p| p.variadic);
        let count = params.len() - usize::from(variadic.is_some());
        let mut fixed = vec![None; count];
        let mut tail = variadic.map(|_| Vec::new());
        let mut evaluated = Vec::new();
        let mut named = false;
        let mut numeric_cost = 0;
        for (index, argument) in arguments.iter().enumerate() {
            let source = &argument.value;
            let destination = if let Some(name) = &argument.name {
                named = true;
                params[..count]
                    .iter()
                    .position(|p| p.name == *name)
                    .ok_or_else(|| {
                        Diagnostic::new(source.position, format!("unknown named argument '{name}'"))
                    })?
            } else if named {
                return Err(Diagnostic::new(
                    source.position,
                    "positional arguments precede named arguments",
                ));
            } else {
                index
            };
            let parameter = if destination < count {
                if fixed[destination].is_some() {
                    return Err(Diagnostic::new(
                        source.position,
                        "parameter already received an argument",
                    ));
                }
                &params[destination]
            } else {
                variadic.ok_or_else(|| Diagnostic::new(source.position, "too many arguments"))?
            };
            let value = self.expect(source, parameter.ty, guaranteed)?;
            numeric_cost +=
                usize::from(default_numeric(source).is_some_and(|ty| ty != parameter.ty));
            let temporary = self.symbol("argument");
            let saved = Expression::new(
                source.position,
                value.ty,
                ExpressionKind::Load(temporary.clone()),
            );
            evaluated.push((temporary, value));
            if destination < count {
                fixed[destination] = Some(saved);
            } else {
                tail.as_mut().unwrap().push(saved);
            }
        }
        let mut defaults = 0;
        let fixed = fixed
            .into_iter()
            .zip(params)
            .map(|(value, parameter)| {
                if let Some(value) = value {
                    return Ok(value);
                }
                defaults += 1;
                let source = parameter.default.as_ref().ok_or_else(|| {
                    Diagnostic::new(position, format!("missing argument '{}'", parameter.name))
                })?;
                self.default_argument(source, parameter.ty)
            })
            .collect::<Result<_, _>>()?;
        Ok((
            (variadic.is_some(), defaults, numeric_cost),
            Expression::new(
                position,
                function.result,
                ExpressionKind::Call {
                    symbol: format!("fn_{id}"),
                    evaluated,
                    fixed,
                    variadic: tail,
                },
            ),
        ))
    }
}

fn default_numeric(expression: &ast::Expression) -> Option<Type> {
    use ast::ExpressionKind::*;
    match &expression.kind {
        Integer(_) => Some(Type::INT),
        Float(_) => Some(Type::Number(Number::F64)),
        Unary(Operator::Add | Operator::Subtract, value) => default_numeric(value),
        _ => None,
    }
}
