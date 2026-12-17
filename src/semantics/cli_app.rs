use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{CliApp, CliCommand, CliParameter, ExpressionKind, Type},
    syntax::ast::{self, ExpressionKind as E, StatementKind},
};

use super::Checker;

pub(super) fn declarations(functions: &mut [ast::Function]) -> Vec<ast::Statement> {
    functions
        .iter_mut()
        .filter(|function| function.name == "_app")
        .flat_map(|function| {
            function
                .body
                .extract_if(.., |statement| declaration(statement).is_some())
        })
        .collect()
}

fn declaration(statement: &ast::Statement) -> Option<(&str, &[ast::Argument])> {
    let StatementKind::Discard(ast::Expression {
        kind: E::Call(name, args, _),
        ..
    }) = &statement.kind
    else {
        return None;
    };
    matches!(name.as_str(), "#std.cli.command" | "#std.cli.option").then_some((name, args))
}

fn text(argument: &ast::Argument) -> Result<&str, Diagnostic> {
    if let E::Text(text) = &argument.value.kind {
        Ok(text)
    } else {
        Err(Diagnostic::new(
            argument.value.position,
            "expected a CLI string literal",
        ))
    }
}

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
        if app.asynchronous {
            return Err(Diagnostic::new(app.position, "_app must be synchronous"));
        }
        let mut commands = Vec::new();
        let mut options = Vec::new();
        for statement in self.cli_declarations {
            let (op, args) = declaration(statement).unwrap();
            let position = statement.position;
            if args.iter().any(|arg| arg.name.is_some()) {
                return Err(Diagnostic::new(
                    position,
                    "CLI declarations take positional arguments",
                ));
            }
            if op == "#std.cli.option" {
                options.push((args, position));
                continue;
            }
            let ([name, target] | [name, target, _]) = args else {
                return Err(Diagnostic::new(
                    position,
                    "cli.command needs a name, a function, and an optional description",
                ));
            };
            let name = text(name)?;
            if !name.starts_with(|c: char| c.is_ascii_alphanumeric())
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                || commands
                    .iter()
                    .any(|command: &CliCommand| command.name == name)
            {
                return Err(Diagnostic::new(
                    position,
                    "expected a unique CLI command name using ASCII letters, digits or hyphens",
                ));
            }
            let E::Name(target) = &target.value.kind else {
                return Err(Diagnostic::new(
                    position,
                    "expected a function name for the CLI command",
                ));
            };
            let Some(&[(id, function)]) = self.functions.get(target.as_str()).map(Vec::as_slice)
            else {
                return Err(Diagnostic::new(
                    position,
                    "a CLI command needs one non-overloaded function",
                ));
            };
            if function.name == "_app" {
                return Err(Diagnostic::new(
                    position,
                    "_app cannot register itself as a command",
                ));
            }
            let help = args.get(2).map(text).transpose()?.unwrap_or("");
            commands.push(self.cli_command(name, help, id, function)?);
        }
        if commands.is_empty() {
            commands.push(self.cli_command("", "", id, app)?);
        } else if !app.body.is_empty()
            || !app.parameters.is_empty()
            || !app.generics.is_empty()
            || app.result != Type::Void
        {
            return Err(Diagnostic::new(
                app.position,
                "a command registry _app must be parameterless, return void, and contain only CLI declarations",
            ));
        }
        let mut metadata = std::collections::HashSet::new();
        for (args, position) in options {
            let ([command, parameter, short]
            | [command, parameter, short, _]
            | [command, parameter, short, _, _]) = args
            else {
                return Err(Diagnostic::new(
                    position,
                    "cli.option needs the command, parameter and short alias, with optional description and environment variable",
                ));
            };
            let description = args.get(3).map(text).transpose()?.unwrap_or("");
            let environment = args.get(4).map(text).transpose()?.unwrap_or("");
            let command = text(command)?;
            let name = text(parameter)?.replace('_', "-");
            let short = match text(short)? {
                "" => None,
                value
                    if value.len() == 1
                        && value.as_bytes()[0].is_ascii_alphabetic()
                        && value != "h" =>
                {
                    value.chars().next()
                }
                _ => {
                    return Err(Diagnostic::new(
                        position,
                        "a short CLI alias must be an ASCII letter other than h",
                    ));
                }
            };
            let env = environment;
            if !env.is_empty()
                && (!env.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    || !env.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
            {
                return Err(Diagnostic::new(
                    position,
                    "invalid CLI environment variable name",
                ));
            }
            let Some(command) = commands.iter_mut().find(|item| item.name == command) else {
                return Err(Diagnostic::new(position, "no command with that name"));
            };
            if short.is_some() && command.parameters.iter().any(|item| item.short == short) {
                return Err(Diagnostic::new(position, "duplicate short CLI alias"));
            }
            let Some(item) = command
                .parameters
                .iter_mut()
                .find(|item| item.name == name && item.option())
            else {
                return Err(Diagnostic::new(
                    position,
                    "CLI metadata requires a named option in the selected command",
                ));
            };
            if !metadata.insert((command.name.clone(), name)) {
                return Err(Diagnostic::new(position, "duplicate CLI option metadata"));
            }
            item.short = short;
            item.help = description.to_owned();
            item.env = env.to_owned();
        }
        self.cli_app = Some(CliApp { commands });
        Ok(())
    }

    fn cli_command(
        &self,
        name: &str,
        help: &str,
        id: usize,
        app: &ast::Function,
    ) -> Result<CliCommand, Diagnostic> {
        if app.asynchronous {
            return Err(Diagnostic::new(
                app.position,
                "a CLI handler must be synchronous",
            ));
        }
        if !app.generics.is_empty() || !matches!(app.result, Type::Void | Type::INT) {
            return Err(Diagnostic::new(
                app.position,
                "a CLI handler must be non-generic and return void or int",
            ));
        }
        let mut parameters = Vec::new();
        for parameter in &app.parameters {
            let ty = parameter.ty;
            let scalar = match ty {
                Type::Option(atom) | Type::Array(atom) => atom.ty(),
                scalar => scalar,
            };
            let choices = if let Type::Enum(id) = scalar {
                self.enums
                    .get(&id)
                    .filter(|item| item.variants.iter().all(|(_, fields)| fields.is_empty()))
                    .map(|item| {
                        item.variants
                            .iter()
                            .map(|(name, _)| name.clone())
                            .collect::<Vec<_>>()
                    })
            } else {
                (scalar.number().is_some()
                    || matches!(scalar, Type::Bool | Type::String)
                    || scalar == Type::Str && ty == Type::Str)
                    .then(Vec::new)
            };
            let Some(choices) = choices.filter(|_| !parameter.variadic) else {
                return Err(Diagnostic::new(
                    parameter.position,
                    "CLI parameters must be numbers, bool, text, or payload-free enums, optionally in Option or Array",
                ));
            };
            let name = parameter.name.replace('_', "-");
            let default = parameter
                .default
                .as_ref()
                .map(|value| {
                    let ExpressionKind::Literal(literal) = self.default_argument(value, ty)?.kind
                    else {
                        unreachable!("defaults are checked scalar constants");
                    };
                    Ok(literal)
                })
                .transpose()?;
            let parameter = CliParameter {
                name,
                ty,
                scalar,
                choices,
                default,
                short: None,
                help: String::new(),
                env: String::new(),
            };
            if parameter.option() && matches!(parameter.name.as_str(), "help" | "config") {
                return Err(Diagnostic::new(
                    app.position,
                    format!("the '--{}' option is reserved", parameter.name),
                ));
            }
            parameters.push(parameter);
        }
        Ok(CliCommand {
            name: name.into(),
            help: help.into(),
            symbol: format!("fn_{id}"),
            result: app.result,
            parameters,
        })
    }
}
