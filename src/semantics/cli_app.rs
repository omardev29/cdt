use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{CliApp, CliParameter, ExpressionKind, Type},
};

use super::Checker;

impl Checker<'_> {
    pub(super) fn check_cli_app(&mut self, position: Position) -> Result<(), Diagnostic> {
        if !self.entry {
            return Err(Diagnostic::new(
                position,
                "cli.run() belongs in the executable entry point",
            ));
        }
        if self.cli_app.is_some() {
            return Ok(());
        }
        let Some(&[(id, app)]) = self.functions.get("_app").map(Vec::as_slice) else {
            return Err(Diagnostic::new(
                position,
                "cli.run() needs exactly one function named '_app' in the entry file",
            ));
        };
        if !app.generics.is_empty() || !matches!(app.result, Type::Void | Type::INT) {
            return Err(Diagnostic::new(
                app.position,
                "_app must be non-generic and return void or int",
            ));
        }
        let mut parameters = Vec::new();
        for parameter in &app.parameters {
            let ty = parameter.ty;
            if parameter.variadic
                || !(ty.number().is_some() || matches!(ty, Type::Bool | Type::Str | Type::String))
            {
                return Err(Diagnostic::new(
                    parameter.position,
                    "_app parameters must be numbers, bool, str, or String",
                ));
            }
            let name = parameter.name.replace('_', "-");
            let default = parameter
                .default
                .as_ref()
                .map(|value| {
                    if name == "help" {
                        return Err(Diagnostic::new(
                            parameter.position,
                            "the '--help' option is reserved",
                        ));
                    }
                    let ExpressionKind::Literal(literal) = self.default_argument(value, ty)?.kind
                    else {
                        unreachable!("defaults are checked scalar constants");
                    };
                    Ok(literal)
                })
                .transpose()?;
            parameters.push(CliParameter { name, ty, default });
        }
        self.cli_app = Some(CliApp {
            symbol: format!("fn_{id}"),
            result: app.result,
            parameters,
        });
        Ok(())
    }
}
