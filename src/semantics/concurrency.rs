use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{Atom, CallMode, Expression, ExpressionKind, Native, OutputStream, Type},
    syntax::ast,
};

use super::{Checker, functions::CallSite};

impl Checker<'_> {
    pub(super) fn coroutine(
        &mut self,
        mode: CallMode,
        arguments: &[ast::Argument],
        position: Position,
        guaranteed: bool,
        context: Option<Type>,
    ) -> Result<Expression, Diagnostic> {
        if self.asynchronous != (mode == CallMode::Await) {
            let message = if self.asynchronous {
                "await the coroutine inside an async function"
            } else {
                "await is only valid inside an async function"
            };
            return Err(Diagnostic::new(position, message));
        }
        let [argument] = arguments else {
            return Err(Diagnostic::new(
                position,
                "expected one async function call",
            ));
        };
        let ast::ExpressionKind::Call(name, args, types) = &argument.value.kind else {
            return Err(Diagnostic::new(
                argument.value.position,
                "expected an async function call",
            ));
        };
        if argument.name.is_some() {
            return Err(Diagnostic::new(
                position,
                "expected a positional async function call",
            ));
        }
        if Native::lookup(name) == Some(Native::TaskYield)
            && mode == CallMode::Await
            && args.is_empty()
            && types.is_empty()
        {
            return Ok(Expression::new(
                position,
                Type::Void,
                ExpressionKind::Native(Native::TaskYield, Vec::new(), OutputStream::Stdout),
            ));
        }
        self.concurrent_call(
            name,
            args,
            CallSite {
                mode,
                types,
                position,
                guaranteed,
                context,
                receiver: None,
            },
        )
    }

    pub(super) fn spawn(
        &mut self,
        arguments: &[ast::Argument],
        position: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let Some((worker, parameters)) = arguments.split_first() else {
            return Err(Diagnostic::new(
                position,
                "thread.spawn needs a worker function",
            ));
        };
        let ast::ExpressionKind::Name(name) = &worker.value.kind else {
            return Err(Diagnostic::new(
                worker.value.position,
                "expected a worker function name",
            ));
        };
        if worker.name.is_some() {
            return Err(Diagnostic::new(
                worker.value.position,
                "expected a positional worker function name",
            ));
        }
        self.concurrent_call(
            name,
            parameters,
            CallSite {
                mode: CallMode::Spawn,
                types: &[],
                position,
                guaranteed,
                context: None,
                receiver: None,
            },
        )
    }

    fn concurrent_call(
        &mut self,
        name: &str,
        arguments: &[ast::Argument],
        site: CallSite<'_>,
    ) -> Result<Expression, Diagnostic> {
        if self.lookup(name).is_some() {
            return Err(Diagnostic::new(
                site.position,
                format!("binding '{name}' is not callable"),
            ));
        }
        let overloads = self
            .functions
            .get(name)
            .ok_or_else(|| Diagnostic::new(site.position, format!("unknown function '{name}'")))?
            .clone();
        self.call_overload(name, &overloads, arguments, site)
    }
}

fn scalar(atom: Atom) -> bool {
    matches!(
        atom,
        Atom::Number(_) | Atom::Bool | Atom::String | Atom::Void | Atom::Range
    )
}

pub(super) fn validate_worker(
    function: &ast::Function,
    position: Position,
) -> Result<(), Diagnostic> {
    if !function.generics.is_empty()
        || function.member.is_some()
        || function.parameters.iter().any(|param| param.variadic)
    {
        return Err(Diagnostic::new(
            position,
            "a thread worker must be a non-generic, fixed-arity function",
        ));
    }
    for parameter in &function.parameters {
        let transferable = match parameter.ty {
            Type::Array(atom) | Type::Fixed(atom, _) => scalar(atom),
            ty => ty.atom().is_some_and(scalar),
        };
        if !transferable {
            return Err(Diagnostic::new(
                position,
                format!(
                    "worker parameter '{}' cannot cross a thread boundary",
                    parameter.name
                ),
            ));
        }
    }
    if !function.result.atom().is_some_and(scalar) {
        return Err(Diagnostic::new(
            position,
            "the worker result must be void or an owned scalar value",
        ));
    }
    Ok(())
}
