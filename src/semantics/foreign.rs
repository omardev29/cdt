use crate::{
    diagnostics::{Diagnostic, Position},
    interop::Signature,
    ir::{Expression, ExpressionKind, Type, UseMode},
    syntax::ast::Argument,
};

use super::{Checker, require_type};

impl Checker<'_> {
    pub(super) fn foreign_call(
        &mut self,
        signature: Result<Signature, String>,
        receiver: Option<Expression>,
        arguments: &[Argument],
        position: Position,
        guaranteed: bool,
    ) -> Result<Expression, Diagnostic> {
        let signature = signature.map_err(|message| Diagnostic::new(position, message))?;
        let offset = usize::from(receiver.is_some());
        if signature.receiver != receiver.is_some() {
            return Err(Diagnostic::new(
                position,
                "a foreign method requires a value receiver",
            ));
        }
        if arguments.len() + offset != signature.parameters.len()
            || arguments.iter().any(|arg| arg.name.is_some())
        {
            return Err(Diagnostic::new(
                position,
                "foreign call has the wrong number of positional arguments",
            ));
        }
        let mut args = Vec::new();
        if let Some(receiver) = receiver {
            let (expected, mode) = signature.parameters[0];
            require_type(position, receiver.ty, expected)?;
            self.foreign_mutable(&receiver, mode)?;
            args.push(receiver);
        }
        for (argument, &(ty, mode)) in arguments.iter().zip(&signature.parameters[offset..]) {
            let value = match ty {
                Type::Str => {
                    let value = self.expression(&argument.value, None, guaranteed)?;
                    if value.ty != Type::String {
                        require_type(value.position, value.ty, ty)?;
                    }
                    value
                }
                Type::Slice(item) => {
                    let value = self.expression(&argument.value, None, guaranteed)?;
                    if !matches!(value.ty, Type::Array(other) | Type::Fixed(other, _) | Type::Slice(other) | Type::WritableSlice(other) if other == item)
                    {
                        require_type(value.position, value.ty, ty)?;
                    }
                    value
                }
                _ => self.expect(&argument.value, ty, guaranteed)?,
            };
            self.foreign_mutable(&value, mode)?;
            args.push(value);
        }
        Ok(Expression::new(
            position,
            signature.result,
            ExpressionKind::Foreign {
                path: signature.rust_path,
                modes: signature.parameters,
                args,
                map_error: signature.map_error,
            },
        ))
    }

    fn foreign_mutable(&self, value: &Expression, mode: UseMode) -> Result<(), Diagnostic> {
        if mode == UseMode::Modify {
            let ExpressionKind::Load(symbol) = &value.kind else {
                return Err(Diagnostic::new(
                    value.position,
                    "foreign mutable borrow requires a named variable",
                ));
            };
            let mutable = self
                .scopes
                .iter()
                .rev()
                .flat_map(|scope| scope.values())
                .any(|binding| &binding.symbol == symbol && (binding.mutable || binding.parameter));
            if !mutable {
                return Err(Diagnostic::new(
                    value.position,
                    "foreign mutable borrow requires a mutable variable",
                ));
            }
        }
        Ok(())
    }
}
