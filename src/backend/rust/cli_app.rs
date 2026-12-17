use crate::ir::{CliApp, CliCommand, CliParameter, Number, Type, UseMode};

use super::{Emitter, expression::literal_rust};

impl Emitter<'_> {
    pub(super) fn cli_app(&mut self, app: &CliApp) {
        self.line(0, "fn cdt_cli_run() -> i64 {");
        self.line(1, "use cdelta_std::cli as cli;");
        self.line(1, "const COMMANDS: &[cli::Command] = &[");
        for command in &app.commands {
            self.line(
                2,
                format_args!(
                    "cli::Command {{ name: {:?}, help: {:?}, parameters: &[",
                    command.name, command.help
                ),
            );
            for parameter in &command.parameters {
                let option = parameter.option();
                let repeat = parameter.repeat();
                let flag = option && !repeat && parameter.scalar == Type::Bool;
                let kind = parameter.cli_kind();
                let short = parameter.short;
                self.line(3, format_args!(
                    "cli::Parameter {{ name: {:?}, option: {option}, flag: {flag}, repeat: {repeat}, kind: {kind:?}, short: {short:?}, help: {:?}, env: {:?} }},",
                    parameter.name, parameter.help, parameter.env,
                ));
            }
            self.line(2, "] },");
        }
        self.line(1, "];");
        self.line(
            1,
            "let (command, mut values) = match cli::arguments(COMMANDS) {",
        );
        self.line(
            2,
            "Ok(cli::Invocation::Run(command, values)) => (command, values),",
        );
        self.line(
            2,
            "Ok(cli::Invocation::Help(command)) => { cli::help(COMMANDS, command); return 0; }",
        );
        self.line(2, "Err(error) => { cli::report(error); return 2; }");
        self.line(1, "};");
        self.line(1, "match command {");
        for (index, command) in app.commands.iter().enumerate() {
            self.line(2, format_args!("{index} => {{"));
            self.cli_dispatch(command);
            self.line(2, "}");
        }
        self.line(2, "_ => unreachable!(\"command checked by CLI\"),");
        self.line(1, "}");
        self.line(0, "}");
    }

    fn cli_dispatch(&mut self, command: &CliCommand) {
        let modes = self.function_modes[&command.symbol].clone();
        let mut arguments = Vec::new();
        for (index, parameter) in command.parameters.iter().enumerate() {
            let ty = parameter.ty;
            let name = format!("arg_{index}");
            let parse = self.cli_value(parameter);
            let default = parameter.default.as_ref().map(|value| {
                let text = literal_rust(value, ty);
                if ty == Type::Str {
                    format!("String::from({text})")
                } else {
                    text
                }
            });
            if parameter.repeat() {
                self.line(
                    3,
                    format_args!("let mut {name} = Vec::with_capacity(values[{index}].len());"),
                );
                self.line(3, format_args!("for value in std::mem::take(&mut values[{index}]) {{ {name}.push({parse}); }}"));
            } else {
                let (parse, missing) = if matches!(ty, Type::Option(_)) {
                    (format!("Some({parse})"), "None")
                } else {
                    (
                        parse,
                        default
                            .as_deref()
                            .unwrap_or("unreachable!(\"required CLI argument checked\")"),
                    )
                };
                self.line(3, format_args!("let mut {name} = match values[{index}].pop() {{ Some(value) => {parse}, None => {missing} }};"));
            }
            let argument = match (ty, modes[index]) {
                (Type::Str, _) => format!("{name}.as_str()"),
                (ty, UseMode::Read) if ty.owned() => format!("&{name}"),
                (ty, UseMode::Modify) if ty.owned() => format!("&mut {name}"),
                _ => name,
            };
            arguments.push(argument);
        }
        self.line(
            3,
            format_args!("match {}({}) {{", command.symbol, arguments.join(", ")),
        );
        if command.result == Type::Void {
            self.line(4, "Ok(()) => 0,");
        } else {
            self.line(4, "Ok(status) => status,");
        }
        self.line(
            4,
            "Err(error) => { cli::report(format_args!(\"C∆ error: {error}\")); 1 }",
        );
        self.line(3, "}");
    }

    fn cli_value(&mut self, parameter: &CliParameter) -> String {
        use std::fmt::Write as _;
        let ty = parameter.scalar;
        let name = &parameter.name;
        let kind = parameter.cli_kind();
        match ty {
            Type::Str | Type::String => "value".into(),
            Type::Enum(id) => {
                let mut code = "match value.as_str() { ".to_owned();
                for (variant, choice) in parameter.choices.iter().enumerate() {
                    write!(code, "{choice:?} => CdtEnum{id}::V{variant}(), ").unwrap();
                }
                write!(
                    code,
                    "_ => {{ cli::report(cli::invalid({name:?}, {kind:?})); return 2; }} }}"
                )
                .unwrap();
                code
            }
            _ => {
                let rust_ty = self.rust_type(ty);
                let parser = match ty {
                    Type::Number(Number::F32) => "parse_f32".into(),
                    Type::Number(Number::F64) => "parse_f64".into(),
                    _ => format!("parse_value::<{rust_ty}>"),
                };
                format!(
                    "match cli::{parser}({name:?}, {kind:?}, &value) {{ Ok(value) => value, Err(error) => {{ cli::report(error); return 2; }} }}"
                )
            }
        }
    }
}

impl CliParameter {
    fn cli_kind(&self) -> String {
        if self.choices.is_empty() {
            self.scalar.to_string()
        } else {
            self.choices.join("|")
        }
    }
}
