use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{
        Atom, Expression, ExpressionKind as E, Literal, Native, Number, Operator, OutputStream,
        StdError, Type,
    },
    syntax::ast::{Argument, Expression as Source, ExpressionKind as S},
};

use super::{Checker, require_type};

impl Checker<'_> {
    pub(super) fn library_call(
        &mut self,
        operation: Native,
        arguments: &[Argument],
        position: Position,
        guaranteed: bool,
        expected: Option<Type>,
    ) -> Result<Expression, Diagnostic> {
        use Native::*;
        let error = || {
            Diagnostic::new(
                position,
                format!("invalid arguments for {}", operation.names().1),
            )
        };
        if arguments.iter().any(|arg| arg.name.is_some()) {
            return Err(error());
        }
        let args: Vec<_> = arguments.iter().map(|arg| &arg.value).collect();
        let mut stream = OutputStream::Stdout;
        let result = |value, error| Type::Result(value, Atom::StdError(error));
        let bytes = Type::Array(Atom::Number(Number::U8));
        let (ty, args) = match (operation, args.as_slice()) {
            (ContractInvariant, _) if !self.contracts => {
                return Err(Diagnostic::new(
                    position,
                    "enable @invariant with --contracts",
                ));
            }
            (ContractSnapshot, [value]) => {
                let value = self.expression(value, None, guaranteed)?;
                (value.ty, vec![value])
            }
            (ContractRequires | ContractEnsures | ContractInvariant, [value]) => {
                let predicate = self.expect(value, Type::Bool, guaranteed)?;
                if operation != ContractRequires {
                    crate::verification::contracts::check_resolved(&predicate)?;
                }
                (Type::Void, vec![predicate])
            }

            (Print | Println, [value] | [_, value]) => {
                if let [selector, _] = args.as_slice() {
                    stream = match &selector.kind {
                        S::Name(name) if name == "stdout" => OutputStream::Stdout,
                        S::Name(name) if name == "stderr" => OutputStream::Stderr,
                        _ => {
                            return Err(Diagnostic::new(
                                selector.position,
                                "expected stdout or stderr before the output value",
                            ));
                        }
                    };
                }
                let value = self.expression(value, None, guaranteed)?;
                displayable(&value)?;
                (result(Atom::Void, StdError::Io), vec![value])
            }
            (Input, [prompt, target]) => {
                let S::Name(name) = &target.kind else {
                    return Err(error());
                };
                let item = match name.as_str() {
                    "bool" => Atom::Bool,
                    "String" => Atom::String,
                    name => Atom::Number(Number::from_name(name).ok_or_else(error)?),
                };
                (
                    result(item, StdError::Input),
                    vec![self.library_text(prompt, guaranteed)?],
                )
            }
            (ParseInt | ParseFloat | Trim | LenBytes | LenChars, [text]) => {
                let text = self.library_text(text, guaranteed)?;
                let ty = match operation {
                    ParseInt => result(Atom::Number(Number::I64), StdError::Parse),
                    ParseFloat => result(Atom::Number(Number::F64), StdError::Parse),
                    Trim => Type::Str,
                    _ => Type::INT,
                };
                if operation == Trim {
                    named_text_origin(&text)?;
                }
                (ty, vec![text])
            }
            (Split | StartsWith | EndsWith | Find, [text, part]) => {
                let text = self.library_text(text, guaranteed)?;
                let part = self.library_text(part, guaranteed)?;
                let ty = match operation {
                    Split => {
                        named_text_origin(&text)?;
                        named_text_origin(&part)?;
                        Type::TextSplit
                    }
                    Find => Type::Option(Atom::Number(Number::I64)),
                    _ => Type::Bool,
                };
                (ty, vec![text, part])
            }
            (ReadText | ReadBytes | Exists, [path]) => {
                let path = self.library_path(path, guaranteed)?;
                let item = match operation {
                    ReadText => Atom::String,
                    ReadBytes => Atom::Bytes,
                    _ => Atom::Bool,
                };
                (result(item, StdError::File), vec![path])
            }
            (WriteText | WriteBytes | Open, [path, value]) => {
                let path = self.library_path(path, guaranteed)?;
                let value = if operation == WriteBytes {
                    self.library_bytes(value, bytes, guaranteed)?
                } else {
                    self.library_text(value, guaranteed)?
                };
                let item = if operation == Open {
                    Atom::File
                } else {
                    Atom::Void
                };
                (result(item, StdError::File), vec![path, value])
            }
            (Path, [text]) => (Type::Path, vec![self.library_text(text, guaranteed)?]),
            (FileRead | FileWrite, [file, argument]) => {
                let file = self.library_mutable(file, Type::File, guaranteed)?;
                let (ty, argument) = if operation == FileRead {
                    (Atom::Bytes, self.expect(argument, Type::INT, guaranteed)?)
                } else {
                    (
                        Atom::Number(Number::I64),
                        self.library_bytes(argument, bytes, guaranteed)?,
                    )
                };
                (result(ty, StdError::File), vec![file, argument])
            }
            (Monotonic | Wall, []) => (Type::INT, Vec::new()),
            (Sleep | ScheduleEvery, [seconds]) => {
                let seconds = self.expression(seconds, None, guaranteed)?;
                if !matches!(seconds.ty, Type::INT | Type::Number(Number::F64)) {
                    return Err(Diagnostic::new(
                        seconds.position,
                        format!("{} requires int or float seconds", operation.names().1),
                    ));
                }
                let ty = if operation == Sleep {
                    result(Atom::Void, StdError::Time)
                } else {
                    result(Atom::Schedule, StdError::Schedule)
                };
                (ty, vec![seconds])
            }
            (SchedulePending | ScheduleWait, [timer]) => (
                if operation == SchedulePending {
                    Type::Bool
                } else {
                    Type::Void
                },
                vec![self.library_mutable(timer, Type::Schedule, guaranteed)?],
            ),
            (Planner, [] | [_]) => (
                result(Atom::Planner, StdError::Schedule),
                args.iter()
                    .map(|value| self.library_text(value, guaranteed))
                    .collect::<Result<_, _>>()?,
            ),
            (ScheduleInterval | ScheduleOnce, [planner, id, value]) => (
                result(Atom::Void, StdError::Schedule),
                vec![
                    self.library_mutable(planner, Type::Planner, guaranteed)?,
                    self.library_text(id, guaranteed)?,
                    self.expect(value, Type::INT, guaranteed)?,
                ],
            ),
            (ScheduleCron, [planner, id, rule] | [planner, id, rule, _]) => (
                result(Atom::Void, StdError::Schedule),
                vec![
                    self.library_mutable(planner, Type::Planner, guaranteed)?,
                    self.library_text(id, guaranteed)?,
                    self.library_text(rule, guaranteed)?,
                    match args.get(3) {
                        Some(zone) => self.library_text(zone, guaranteed)?,
                        None => {
                            Expression::literal(position, Type::Str, Literal::Text("UTC".into()))
                        }
                    },
                ],
            ),
            (ScheduleNext | ScheduleTake, [planner]) => (
                result(Atom::ScheduledJob, StdError::Schedule),
                vec![self.library_mutable(planner, Type::Planner, guaranteed)?],
            ),
            (ScheduleTimestamp, [text]) => (
                result(Atom::Number(Number::I64), StdError::Schedule),
                vec![self.library_text(text, guaranteed)?],
            ),
            (ScheduleTzVersion, []) => (Type::Str, Vec::new()),
            (Watch, [path] | [path, _]) => {
                let recursive = match args.get(1) {
                    Some(value) => self.expect(value, Type::Bool, guaranteed)?,
                    None => Expression::literal(position, Type::Bool, Literal::Boolean(false)),
                };
                (
                    result(Atom::Watcher, StdError::Watch),
                    vec![self.library_path(path, guaranteed)?, recursive],
                )
            }
            (WatchPoll, [watcher]) => (
                result(Atom::WatchEvents, StdError::Watch),
                vec![self.library_mutable(watcher, Type::Watcher, guaranteed)?],
            ),
            (WatchPath | WatchKind, [event]) => (
                if operation == WatchPath {
                    Type::String
                } else {
                    Type::Str
                },
                vec![self.expect(event, Type::WatchEvent, guaranteed)?],
            ),
            (CliRegister | CliMetadata, _) => {
                return Err(Diagnostic::new(
                    position,
                    "CLI declarations must be at the top level of _app",
                ));
            }
            (CliRun, []) => {
                self.check_cli_app(position)?;
                (Type::INT, Vec::new())
            }
            (ThreadJoin, [handle]) => {
                let handle = self.expression(handle, None, guaranteed)?;
                let Type::Thread(item, _) = handle.ty else {
                    return Err(Diagnostic::new(
                        handle.position,
                        "thread.join needs an owned thread handle",
                    ));
                };
                (item.ty(), vec![handle])
            }
            (Seeded, [seed]) => (
                Type::Rng,
                vec![self.expect(seed, Type::Number(Number::U64), guaranteed)?],
            ),
            (Random | TryRandom | SeedRandom | SeedTryRandom, _) => {
                let mut raw = args.as_slice();
                let mut values = Vec::new();
                if operation.modifies_first() {
                    let [rng, remainder @ ..] = raw else {
                        return Err(error());
                    };
                    values.push(self.library_mutable(rng, Type::Rng, guaranteed)?);
                    raw = remainder;
                }
                if raw.len() > 3 {
                    return Err(error());
                }
                let checked = matches!(operation, TryRandom | SeedTryRandom);
                let ty = self.random_args(raw, position, guaranteed, &mut values)?;
                (
                    if checked {
                        result(ty.atom().unwrap(), StdError::Random)
                    } else {
                        ty
                    },
                    values,
                )
            }
            (
                Abs | Min | Max | Clamp | Sqrt | Round | Trunc | CheckedAdd | CheckedMul
                | CheckedDiv,
                _,
            ) => {
                let arity = match operation {
                    Clamp => 3,
                    Min | Max | CheckedAdd | CheckedMul | CheckedDiv => 2,
                    _ => 1,
                };
                if args.len() != arity {
                    return Err(error());
                }
                let checked = matches!(operation, CheckedAdd | CheckedMul | CheckedDiv);
                let floating = matches!(operation, Sqrt | Round | Trunc);
                let context = match expected {
                    Some(Type::Result(ok, _)) => Some(ok.ty()),
                    other => other,
                };
                let kind = args
                    .iter()
                    .find_map(|arg| self.hint(arg).and_then(Type::number))
                    .or_else(|| context.and_then(Type::number))
                    .or_else(|| {
                        args.iter()
                            .any(|arg| float_literal(arg))
                            .then_some(Number::F64)
                    })
                    .unwrap_or(if floating { Number::F64 } else { Number::I64 });
                if (checked && kind.floating()) || (floating && !kind.floating()) {
                    return Err(Diagnostic::new(
                        position,
                        if checked {
                            "checked arithmetic requires integer arguments"
                        } else {
                            "this operation requires floating-point arguments"
                        },
                    ));
                }
                let ty = Type::Number(kind);
                let values = args
                    .iter()
                    .map(|arg| self.expect(arg, ty, guaranteed))
                    .collect::<Result<_, _>>()?;
                (
                    if checked {
                        result(Atom::Number(kind), StdError::Math)
                    } else {
                        ty
                    },
                    values,
                )
            }
            _ => return Err(error()),
        };
        Ok(Expression::new(
            position,
            ty,
            E::Native(operation, args, stream),
        ))
    }

    fn library_text(
        &mut self,
        source: &Source,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let value = self.expression(source, None, guaranteed)?;
        if !matches!(value.ty, Type::Str | Type::String) {
            require_type(value.position, value.ty, Type::Str)?;
        }
        Ok(value)
    }

    fn library_path(
        &mut self,
        source: &Source,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let value = self.expression(source, None, guaranteed)?;
        if !matches!(value.ty, Type::Str | Type::String | Type::Path) {
            return Err(Diagnostic::new(
                value.position,
                "a file path needs Path, str, or String",
            ));
        }
        Ok(value)
    }

    fn library_bytes(
        &mut self,
        source: &Source,
        bytes: Type,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let context = matches!(source.kind, S::Fixed(_)).then_some(bytes);
        let value = self.expression(source, context, guaranteed)?;
        if value.ty != bytes
            && !matches!(
                value.ty,
                Type::Slice(Atom::Number(Number::U8))
                    | Type::WritableSlice(Atom::Number(Number::U8))
                    | Type::Fixed(Atom::Number(Number::U8), _)
            )
        {
            require_type(value.position, value.ty, bytes)?;
        }
        Ok(value)
    }

    fn library_mutable(
        &mut self,
        source: &Source,
        ty: Type,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let S::Name(name) = &source.kind else {
            return Err(Diagnostic::new(
                source.position,
                "this operation needs a named mutable owner",
            ));
        };
        let binding = self.binding(name, source.position)?;
        if !binding.mutable && !binding.parameter {
            return Err(Diagnostic::new(
                source.position,
                "this operation needs a mutable binding",
            ));
        }
        self.expect(source, ty, guaranteed)
    }

    fn random_args(
        &mut self,
        args: &[&Source],
        position: Position,
        guaranteed: bool,
        values: &mut Vec<Expression>,
    ) -> Result<Type, Diagnostic> {
        let first = args
            .first()
            .map(|source| self.expression(source, None, guaranteed))
            .transpose()?;
        let ty = first.as_ref().map_or(Type::INT, |value| value.ty);
        if !matches!(ty, Type::INT | Type::Number(Number::F64)) {
            return Err(Diagnostic::new(position, "random bounds need int or float"));
        }
        let literal = |integer, float| {
            Expression::literal(
                position,
                ty,
                if ty == Type::INT {
                    Literal::Integer(integer)
                } else {
                    Literal::Float(float)
                },
            )
        };
        match args {
            [] => {
                values.push(literal(0, 0.0));
                values.push(literal(1, 1.0));
            }
            [_] => {
                values.push(literal(0, 0.0));
                values.push(first.unwrap());
            }
            [_, stop, ..] => {
                values.push(first.unwrap());
                values.push(self.expect(stop, ty, guaranteed)?);
            }
        }
        let step = if let Some(step) = args.get(2) {
            let value = self.expression(step, None, guaranteed)?;
            if value.ty != ty && !(ty != Type::INT && value.ty == Type::INT) {
                require_type(value.position, value.ty, ty)?;
            }
            value
        } else {
            literal(1, 0.0001)
        };
        values.push(step);
        Ok(ty)
    }
}

fn float_literal(source: &Source) -> bool {
    match &source.kind {
        S::Float(_) => true,
        S::Unary(Operator::Add | Operator::Subtract, operand) => float_literal(operand),
        _ => false,
    }
}

fn named_text_origin(value: &Expression) -> Result<(), Diagnostic> {
    if value.ty == Type::String && !matches!(value.kind, E::Load(_)) {
        return Err(Diagnostic::new(
            value.position,
            "borrowed text requires a named owner",
        ));
    }
    Ok(())
}

pub(super) fn displayable(value: &Expression) -> Result<(), Diagnostic> {
    if matches!(value.ty, Type::Conversion(_)) {
        return Err(Diagnostic::new(
            value.position,
            "use '?' to print the value of a checked conversion",
        ));
    }
    if !matches!(
        value.ty,
        Type::Number(_)
            | Type::Bool
            | Type::Str
            | Type::String
            | Type::Range
            | Type::Enum(_)
            | Type::Error
            | Type::ConversionError
            | Type::BoundsError
            | Type::StdError(_)
    ) {
        return Err(Diagnostic::new(
            value.position,
            format!("{} has no console representation", value.ty),
        ));
    }
    Ok(())
}
