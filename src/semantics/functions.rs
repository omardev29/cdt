use std::collections::{HashMap, HashSet};

use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{self, CallMode, Expression, ExpressionKind, Number, Operator, Type},
    syntax::ast,
};

use super::{Binding, Checker, constants, generics, require_type};

pub(super) type Overloads<'a> = HashMap<&'a str, Vec<(usize, &'a ast::Function)>>;
pub(super) type CandidateScore = (bool, usize, usize, bool);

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

impl<'a> Checker<'a> {
    pub(super) fn function_bodies(
        &mut self,
        functions: &[ast::Function],
    ) -> Result<Vec<ir::Function>, Diagnostic> {
        functions
            .iter()
            .enumerate()
            .filter(|(_, function)| {
                function.generics.is_empty() && !function.name.starts_with("#dyn")
            })
            .map(|(id, function)| self.lower_function(function, format!("fn_{id}")))
            .collect()
    }

    pub(super) fn lower_function(
        &mut self,
        function: &ast::Function,
        symbol: String,
    ) -> Result<ir::Function, Diagnostic> {
        for parameter in &function.parameters {
            if let Some(default) = &parameter.default {
                self.default_argument(
                    default,
                    self.resolve_type(parameter.ty, parameter.position)?,
                )?;
            }
        }
        self.scopes.push(HashMap::new());
        self.result = self.resolve_type(function.result, function.position)?;
        self.member = function.member.clone();
        self.present_refs.clear();
        let mut parameters = Vec::new();
        for parameter in &function.parameters {
            let symbol = self.symbol(&parameter.name);
            let parameter_type = self.resolve_type(parameter.ty, parameter.position)?;
            let ty = if parameter.variadic {
                Type::Slice(parameter_type.atom().ok_or_else(|| {
                    Diagnostic::new(parameter.position, "unsupported variadic element type")
                })?)
            } else {
                parameter_type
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
        self.asynchronous = function.asynchronous;
        let (body, returns) = self.statements(&function.body, true)?;
        if function.name.starts_with("#requires_")
            && let [
                ir::Statement {
                    kind: ir::StatementKind::Return(Some(predicate)),
                    ..
                },
            ] = body.as_slice()
        {
            crate::verification::contracts::check_resolved(predicate)?;
        }
        self.asynchronous = false;
        self.end_scope();
        self.ended_bindings.clear();
        self.member = None;
        if function.result != Type::Void && !returns {
            return Err(Diagnostic::new(
                function.position,
                format!(
                    "function '{}' can finish without returning {}",
                    function.name, function.result
                ),
            ));
        }
        Ok(ir::Function {
            asynchronous: function.asynchronous,
            symbol,
            result: self.result,
            errors: Vec::new(),
            position: function.position,
            parameters,
            modes: vec![ir::UseMode::Read; function.parameters.len()],
            return_origin: None,
            captures: 0,
            variadic: function
                .parameters
                .last()
                .is_some_and(|param| param.variadic),
            body,
        })
    }

    pub(super) fn call_function(
        &mut self,
        name: &str,
        arguments: &[ast::Argument],
        types: &[Type],
        position: Position,
        guaranteed: bool,
        context: Option<Type>,
    ) -> Result<Expression, Diagnostic> {
        if name == "#await" {
            return self.coroutine(CallMode::Await, arguments, position, guaranteed, context);
        }
        if self.lookup(name).is_some() {
            return Err(Diagnostic::new(
                position,
                format!("binding '{name}' is not callable"),
            ));
        }
        if let Some(local) = self
            .nested
            .iter()
            .rev()
            .find(|local| local.function.name == name)
            .cloned()
        {
            return self.call_nested(
                &local,
                arguments,
                CallSite {
                    mode: CallMode::Sync,
                    types,
                    position,
                    guaranteed,
                    context,
                    receiver: None,
                },
            );
        }
        if let Some(signature) = self.foreign.get(name) {
            if !types.is_empty() {
                return Err(Diagnostic::new(
                    position,
                    "foreign calls take no explicit C∆ type arguments",
                ));
            }
            return self.foreign_call(signature.clone(), None, arguments, position, guaranteed);
        }
        if let Some(op) = ir::Native::lookup(name)
            && !self.functions.contains_key(name)
        {
            if !types.is_empty() {
                return Err(Diagnostic::new(
                    position,
                    "standard library functions use their documented signatures",
                ));
            }
            return match op {
                ir::Native::TaskRun => {
                    self.coroutine(CallMode::Run, arguments, position, guaranteed, context)
                }
                ir::Native::ThreadSpawn => self.spawn(arguments, position, guaranteed),
                ir::Native::TaskYield => Err(Diagnostic::new(
                    position,
                    "task.yield_now() must be awaited inside an async function",
                )),
                _ => self.library_call(op, arguments, position, guaranteed, context),
            };
        }
        if let Some(&(id, variant)) = self.constructors.get(name) {
            return self.enum_constructor(id, variant, arguments, position, guaranteed);
        }
        if name == "Variant" {
            let [argument] = arguments else {
                return Err(Diagnostic::new(position, "Variant() takes one payload"));
            };
            if argument.name.is_some() {
                return Err(Diagnostic::new(
                    position,
                    "Variant() takes a positional payload",
                ));
            }
            let payload = self.expression(&argument.value, None, guaranteed)?;
            return if payload.ty == Type::Variant {
                Ok(payload)
            } else {
                Self::pack_variant(payload)
            };
        }
        if name == "same_ref" {
            return self.same_ref(arguments, position, guaranteed);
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
        if let Some(class) = name.strip_suffix(".new")
            && self
                .classes
                .nodes
                .values()
                .any(|info| info.name == class && info.abstract_class)
        {
            return Err(Diagnostic::new(
                position,
                "an abstract class cannot be constructed",
            ));
        }
        let Some(overloads) = self.functions.get(name) else {
            if !types.is_empty() {
                return Err(Diagnostic::new(
                    position,
                    "explicit type arguments require a generic function",
                ));
            }
            return self.expand(name, arguments, position, guaranteed, context);
        };
        self.call_overload(
            name,
            &overloads.clone(),
            arguments,
            CallSite {
                mode: CallMode::Sync,
                types,
                position,
                guaranteed,
                context,
                receiver: None,
            },
        )
    }

    pub(super) fn call_member(
        &mut self,
        name: &str,
        receiver: Expression,
        arguments: &[ast::Argument],
        position: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let overloads = self.functions.get(name).ok_or_else(|| {
            Diagnostic::new(position, "this method has no concrete implementation")
        })?;
        self.call_overload(
            name,
            &overloads.clone(),
            arguments,
            CallSite {
                mode: CallMode::Sync,
                types: &[],
                position,
                guaranteed,
                context: None,
                receiver: Some(receiver),
            },
        )
    }

    pub(super) fn call_overload(
        &mut self,
        name: &str,
        overloads: &[(usize, &'a ast::Function)],
        arguments: &[ast::Argument],
        site: CallSite<'_>,
    ) -> Result<Expression, Diagnostic> {
        let position = site.position;
        let mut viable = Vec::new();
        let mut first_failure = None;
        for &(id, function) in overloads {
            let mut trial = self.clone();
            match trial.candidate(id, function, arguments, site.clone()) {
                Ok((score, value)) => viable.push((
                    score,
                    value,
                    trial.next_symbol,
                    function.position,
                    trial.pending,
                    trial.dynamic_calls,
                    trial.cli_app,
                )),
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
        if let Some((_, expression, counter, _, pending, dynamic_calls, cli_app)) =
            viable.into_iter().next()
        {
            self.next_symbol = counter;
            self.pending = pending;
            self.dynamic_calls = dynamic_calls;
            self.cli_app = cli_app;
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

    pub(super) fn default_argument(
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

    pub(super) fn candidate(
        &mut self,
        id: usize,
        function: &ast::Function,
        arguments: &[ast::Argument],
        site: CallSite<'_>,
    ) -> Result<(CandidateScore, Expression), Diagnostic> {
        let CallSite {
            mode,
            types,
            position,
            guaranteed,
            context,
            receiver,
        } = site;
        if function.asynchronous != matches!(mode, CallMode::Await | CallMode::Run) {
            let message = if function.asynchronous {
                "an async function call needs await or task.run"
            } else {
                "expected a call to an async function"
            };
            return Err(Diagnostic::new(position, message));
        }
        if mode == CallMode::Spawn {
            super::concurrency::validate_worker(function, position)?;
        }
        let mut inferred = vec![None; function.generics.len()];
        if !types.is_empty() {
            if types.len() != inferred.len() {
                return Err(Diagnostic::new(
                    position,
                    "wrong number of explicit type arguments",
                ));
            }
            for (bound, ty) in inferred.iter_mut().zip(types) {
                *bound = Some(self.resolve_type(*ty, position)?);
            }
        }
        let params = &function.parameters;
        let variadic = params.last().filter(|p| p.variadic);
        let count = params.len() - usize::from(variadic.is_some());
        let mut fixed = vec![None; count];
        let mut tail = variadic.map(|_| Vec::new());
        let mut evaluated = Vec::new();
        let offset = usize::from(receiver.is_some());
        if let Some(value) = receiver {
            require_type(position, value.ty, params[0].ty)?;
            let temporary = self.symbol("receiver");
            fixed[0] = Some(Expression::new(
                position,
                value.ty,
                ExpressionKind::Load(temporary.clone()),
            ));
            evaluated.push((temporary, value));
        }
        let mut named = false;
        let mut numeric_cost = 0;
        for (index, argument) in arguments.iter().enumerate() {
            let source = &argument.value;
            let destination = if let Some(name) = &argument.name {
                named = true;
                params[offset..count]
                    .iter()
                    .position(|p| p.name == *name)
                    .map(|index| index + offset)
                    .ok_or_else(|| {
                        Diagnostic::new(source.position, format!("unknown named argument '{name}'"))
                    })?
            } else if named {
                return Err(Diagnostic::new(
                    source.position,
                    "positional arguments precede named arguments",
                ));
            } else {
                index + offset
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
            let ty = generics::substitute(parameter.ty, &inferred, source.position)?;
            let value = if generics::contains_parameter(ty) {
                let actual = self.expression(source, None, guaranteed)?;
                generics::unify(parameter.ty, actual.ty, &mut inferred, source.position)?;
                actual
            } else {
                self.expect(source, ty, guaranteed)?
            };
            numeric_cost += usize::from(default_numeric(source).is_some_and(|ty| ty != value.ty));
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
        if inferred.iter().any(Option::is_none)
            && let Some(context) = context
        {
            let mut probe = inferred.clone();
            if generics::unify(function.result, context, &mut probe, position).is_ok() {
                inferred = probe;
            }
        }
        let types = inferred
            .iter()
            .copied()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                Diagnostic::new(
                    position,
                    "cannot infer all type arguments; use explicit ::[Type] arguments",
                )
            })?;
        generics::validate_requirements(function, &types, position)?;
        let result = generics::substitute(function.result, &inferred, position)?;
        let symbol = self.specialization(id, types);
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
                self.default_argument(
                    source,
                    generics::substitute(parameter.ty, &inferred, source.position)?,
                )
            })
            .collect::<Result<_, _>>()?;
        Ok((
            (
                variadic.is_some(),
                defaults,
                numeric_cost,
                !function.generics.is_empty(),
            ),
            Expression::new(
                position,
                if mode == CallMode::Spawn {
                    Type::Thread(result.atom().unwrap(), id)
                } else {
                    result
                },
                ExpressionKind::Call {
                    mode,
                    symbol,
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

#[derive(Clone)]
pub(super) struct CallSite<'a> {
    pub mode: CallMode,
    pub types: &'a [Type],
    pub position: Position,
    pub guaranteed: bool,
    pub context: Option<Type>,
    pub receiver: Option<Expression>,
}
