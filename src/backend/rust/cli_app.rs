use crate::ir::{CliApp, Number, Type, UseMode};

use super::{Emitter, expression::literal_rust};

impl Emitter {
    pub(super) fn cli_app(&mut self, app: &CliApp) {
        self.line(0, "fn cdt_cli_run() -> i64 {");
        self.line(1, "use cdelta_std::cli as cli;");
        self.line(1, "const PARAMETERS: &[cli::Parameter] = &[");
        for parameter in &app.parameters {
            let option = parameter.default.is_some();
            let flag = option && parameter.ty == Type::Bool;
            self.line(
                2,
                format_args!(
                    "cli::Parameter {{ name: {:?}, option: {option}, flag: {flag}, kind: {:?} }},",
                    parameter.name,
                    parameter.ty.to_string(),
                ),
            );
        }
        self.line(1, "];");
        self.line(1, "let mut values = match cli::arguments(PARAMETERS) {");
        self.line(2, "Ok(cli::Invocation::Run(values)) => values,");
        self.line(
            2,
            "Ok(cli::Invocation::Help) => { cli::help(PARAMETERS); return 0; }",
        );
        self.line(2, "Err(error) => { cli::report(error); return 2; }");
        self.line(1, "};");
        let modes = self.function_modes[&app.symbol].clone();
        let mut arguments = Vec::new();
        for (index, parameter) in app.parameters.iter().enumerate() {
            let ty = parameter.ty;
            let name = format!("arg_{index}");
            let default = parameter.default.as_ref().map(|value| {
                let text = literal_rust(value, ty);
                if ty == Type::Str {
                    format!("String::from({text})")
                } else {
                    text
                }
            });
            let parse = match ty {
                Type::Str | Type::String => "value".into(),
                _ => {
                    let rust_ty = self.rust_type(ty);
                    let parser = match ty {
                        Type::Number(Number::F32) => "parse_f32".into(),
                        Type::Number(Number::F64) => "parse_f64".into(),
                        _ => format!("parse_value::<{rust_ty}>"),
                    };
                    let parameter_name = &parameter.name;
                    let kind = ty.to_string();
                    format!(
                        "match cli::{parser}({parameter_name:?}, {kind:?}, &value) {{ Ok(value) => value, Err(error) => {{ cli::report(error); return 2; }} }}"
                    )
                }
            };
            let missing = default
                .as_deref()
                .unwrap_or("unreachable!(\"required CLI argument checked\")");
            self.line(1, format_args!("let mut {name} = match values[{index}].take() {{ Some(value) => {parse}, None => {missing} }};"));
            let argument = match (ty, modes[index]) {
                (Type::Str, _) => format!("{name}.as_str()"),
                (Type::String, UseMode::Read) => format!("&{name}"),
                (Type::String, UseMode::Modify) => format!("&mut {name}"),
                _ => name,
            };
            arguments.push(argument);
        }
        self.line(
            1,
            format_args!("match {}({}) {{", app.symbol, arguments.join(", ")),
        );
        if app.result == Type::Void {
            self.line(2, "Ok(()) => 0,");
        } else {
            self.line(2, "Ok(status) => status,");
        }
        self.line(
            2,
            "Err(error) => { cli::report(format_args!(\"C∆ error: {error}\")); 1 }",
        );
        self.line(1, "}");
        self.line(0, "}");
    }
}
