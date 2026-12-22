use crate::ir::{
    Catch, Expression, MatchArm, Pattern, PatternPayload, Program, Statement, Tag, Type,
};

use super::Emitter;

const ERRORS: [Type; 16] = [
    Type::Number(crate::ir::Number::I8),
    Type::Number(crate::ir::Number::I16),
    Type::Number(crate::ir::Number::I32),
    Type::INT,
    Type::Number(crate::ir::Number::U8),
    Type::Number(crate::ir::Number::U16),
    Type::Number(crate::ir::Number::U32),
    Type::Number(crate::ir::Number::U64),
    Type::Number(crate::ir::Number::Usize),
    Type::Number(crate::ir::Number::F32),
    Type::Number(crate::ir::Number::F64),
    Type::Bool,
    Type::Str,
    Type::Range,
    Type::ConversionError,
    Type::BoundsError,
];

fn error_variant(ty: Type) -> String {
    let name = match ty {
        Type::Number(number) => format!("{number:?}"),
        Type::Bool => "Bool".into(),
        Type::Str => "Str".into(),
        Type::Range => "Range".into(),
        Type::ConversionError => "Conversion".into(),
        Type::BoundsError => "Bounds".into(),
        Type::Enum(id) => format!("Enum{id}"),
        Type::StdError(error) => error.name().into(),
        _ => unreachable!("checked error type"),
    };
    format!("CdtError::{name}")
}

impl Emitter<'_> {
    pub(super) fn error_variant(&mut self, ty: Type) -> String {
        self.error_types.insert(ty);
        error_variant(ty)
    }

    pub(super) fn errors(&mut self, program: &Program) {
        let errors: Vec<_> = ERRORS
            .into_iter()
            .chain(program.enums.iter().map(|item| Type::Enum(item.id)))
            .chain(crate::ir::StdError::ALL.map(Type::StdError))
            .filter(|ty| self.error_types.contains(ty))
            .collect();
        self.line(0, "#[allow(dead_code)]");
        self.line(0, "#[derive(Clone, Copy)]");
        self.line(0, "enum CdtError {");
        for &ty in &errors {
            let name = error_variant(ty);
            let name = name.trim_start_matches("CdtError::");
            let ty = self.rust_type(ty).replace("&str", "&'static str");
            self.line(1, format_args!("{name}({ty}),"));
        }
        self.line(0, "}");
        self.line(0, "impl std::fmt::Display for CdtError {");
        self.line(
            1,
            "fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {",
        );
        self.line(
            2,
            if errors.is_empty() {
                "match *self {"
            } else {
                "match self {"
            },
        );
        for ty in errors {
            let variant = error_variant(ty);
            self.line(3, format_args!("{variant}(value) => value.fmt(out),"));
        }
        self.line(2, "}");
        self.line(1, "}");
        self.line(0, "}");
    }

    pub(super) fn entry(&mut self, program: &Program) {
        if self.verification && !program.globals.is_empty() {
            self.line(0, "fn cdt_verify_globals() -> Result<(), CdtError> {");
            self.block(&program.globals, 1);
            self.line(1, "Ok(())");
            self.line(0, "}");
        }
        let ty = self.rust_type(program.result);
        self.line(
            0,
            format_args!("fn cdt_entry() -> Result<{ty}, CdtError> {{"),
        );
        self.block(&program.globals, 1);
        self.block(&program.body, 1);
        if program.result == Type::Void {
            self.line(1, "Ok(())");
        } else {
            self.line(1, "unreachable!(\"checked that main exits\")");
        }
        self.line(0, "}");
        let minimal = self.runtime.minimal();
        self.line(
            0,
            if minimal {
                "fn cdt_main() -> u8 {"
            } else {
                "fn main() -> std::process::ExitCode {"
            },
        );
        self.line(1, "match cdt_entry() {");
        if program.result == Type::Void {
            self.line(
                2,
                if minimal {
                    "Ok(()) => 0,"
                } else {
                    "Ok(()) => std::process::ExitCode::SUCCESS,"
                },
            );
        } else {
            self.fatal = true;
            let checked = r#"u8::try_from(status).unwrap_or_else(|_| cdt_fatal("main exit status must be between 0 and 255"))"#;
            if minimal {
                self.line(2, format_args!("Ok(status) => {checked},"));
            } else {
                self.line(
                    2,
                    format_args!("Ok(status) => std::process::ExitCode::from({checked}),"),
                );
            }
        }
        self.line(2, "Err(error) => {");
        self.line(3, "use std::io::Write as _;");
        self.line(
            3,
            "let _ = writeln!(std::io::stderr().lock(), \"C∆ error: {error}\");",
        );
        self.line(
            3,
            if minimal {
                "1"
            } else {
                "std::process::ExitCode::FAILURE"
            },
        );
        self.line(2, "}");
        self.line(1, "}");
        self.line(0, "}");
    }

    pub(super) fn propagate_error(&self, error: &str) -> String {
        if let Some(handler) = self.handlers.last() {
            format!("break 'cdt_try_{handler} Some({error})")
        } else {
            format!("return Err({error})")
        }
    }

    pub(super) fn propagating(&mut self, value: &str, wrap: Option<Type>) -> String {
        let error = match wrap {
            Some(ty) => format!("{}(cdt_error)", self.error_variant(ty)),
            None => "cdt_error".into(),
        };
        let action = self.propagate_error(&error);
        format!("(match {value} {{ Ok(cdt_value) => cdt_value, Err(cdt_error) => {action} }})")
    }

    pub(super) fn try_block(&mut self, body: &[Statement], catches: &[Catch], depth: usize) {
        let label = self.next_handler;
        self.next_handler += 1;
        self.line(
            depth,
            format_args!("let cdt_caught: Option<CdtError> = 'cdt_try_{label}: {{"),
        );
        self.handlers.push(label);
        self.block(body, depth + 1);
        self.handlers.pop();
        self.line(depth + 1, "None");
        self.line(depth, "};");
        self.line(depth, "if let Some(cdt_error) = cdt_caught {");
        self.line(depth + 1, "match cdt_error {");
        for catch in catches {
            let symbol = &catch.symbol;
            let pattern = catch.ty.map_or_else(
                || format!("v_{symbol}"),
                |ty| format!("{}(v_{symbol})", self.error_variant(ty)),
            );
            self.line(depth + 2, format_args!("{pattern} => {{"));
            self.block(&catch.body, depth + 3);
            self.line(depth + 2, "}");
        }
        if catches.last().is_some_and(|catch| catch.ty.is_some()) {
            let action = self.propagate_error("cdt_error");
            self.line(depth + 2, format_args!("cdt_error => {{ {action}; }}"));
        }
        self.line(depth + 1, "}");
        self.line(depth, "}");
    }

    pub(super) fn match_block(&mut self, value: &Expression, arms: &[MatchArm], depth: usize) {
        if matches!(value.ty, Type::Variant | Type::VariantView) {
            self.variant_match(value, arms, depth);
            return;
        }
        let value = self.expression(value);
        self.line(depth, format_args!("match {value} {{"));
        for arm in arms {
            let pattern = match &arm.pattern {
                Pattern::Wildcard => "_".into(),
                Pattern::Binding(symbol) => format!("v_{symbol}"),
                Pattern::Boolean(value) => value.to_string(),
                Pattern::Literal(
                    crate::ir::Literal::Float(value),
                    Type::Number(crate::ir::Number::F32),
                ) => {
                    format!("{:?}_f32", *value as f32)
                }
                Pattern::Literal(crate::ir::Literal::Float(value), _) => format!("{value:?}_f64"),
                Pattern::Literal(value, ty) => super::expression::literal_rust(value, *ty),
                Pattern::Pair([first, second]) => format!("(v_{first}, v_{second})"),
                Pattern::Enum(id, variant, fields) => {
                    let fields = fields
                        .iter()
                        .map(|field| {
                            field
                                .as_ref()
                                .map_or_else(|| "_".into(), |name| format!("v_{name}"))
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("CdtEnum{id}::V{variant}({fields})")
                }
                Pattern::Variant(..) => unreachable!("Variant match has its own lowering"),
                Pattern::Tag(Tag::None, _) => "None".into(),
                Pattern::Tag(tag, symbol) => {
                    let payload = match symbol {
                        None => "_".into(),
                        Some(PatternPayload::Binding(symbol)) => format!("v_{symbol}"),
                        Some(PatternPayload::Pair([first, second])) => {
                            format!("(v_{first}, v_{second})")
                        }
                    };
                    format!("{}({payload})", tag.name())
                }
            };
            let guard = arm.guard.as_ref().map_or_else(String::new, |guard| {
                format!(" if {}", self.expression(guard))
            });
            self.line(depth + 1, format_args!("{pattern}{guard} => {{"));
            self.block(&arm.body, depth + 2);
            self.line(depth + 1, "}");
        }
        self.line(depth, "}");
    }
}
