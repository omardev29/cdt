mod expression;
mod source_map;

use std::fmt::Write as _;

use crate::{
    diagnostics::Position,
    ir::{Program, Statement, StatementKind, Type},
};
pub use source_map::SourceMap;

pub struct Emission {
    pub source: String,
    pub source_map: SourceMap,
}

pub fn emit(program: &Program, verbose: bool) -> Emission {
    let mut emitter = Emitter {
        output: String::new(),
        fatal: false,
        propagation: false,
        verbose,
        line_number: 1,
        source_map: SourceMap::default(),
    };
    emitter.line(0, "#![forbid(unsafe_code)]");
    emitter.line(
        0,
        "#![allow(unused_variables, unused_mut, unused_parens, unreachable_code)]",
    );
    emitter.line(0, "");
    if program.result == Type::INT {
        emitter.line(0, "fn cdt_entry() -> i64 {");
    } else {
        emitter.line(0, "fn main() {");
    }
    emitter.block(&program.globals, 1);
    emitter.block(&program.body, 1);
    emitter.line(0, "}");

    if program.result == Type::INT {
        emitter.fatal = true;
        emitter.output.push_str(concat!(
            "\nfn main() -> std::process::ExitCode {\n",
            "    let status = u8::try_from(cdt_entry())\n",
            "        .unwrap_or_else(|_| cdt_fatal(\"main exit status must be between 0 and 255\"));\n",
            "    std::process::ExitCode::from(status)\n}\n",
        ));
    }
    if emitter.fatal {
        emitter.output.push_str(concat!(
            "\nfn cdt_fatal(message: &str) -> ! {\n",
            "    use std::io::Write as _;\n",
            "    let _ = writeln!(std::io::stderr().lock(), \"C∆ runtime error: {message}\");\n",
            "    std::process::exit(1)\n}\n",
        ));
    }
    if emitter.propagation {
        emitter.output.push_str(concat!(
            "\nfn cdt_propagate<T>(value: Result<T, &str>) -> T {\n",
            "    value.unwrap_or_else(|message| {\n",
            "        use std::io::Write as _;\n",
            "        let _ = writeln!(std::io::stderr().lock(), \"C∆ error: {message}\");\n",
            "        std::process::exit(1)\n",
            "    })\n}\n",
        ));
    }
    Emission {
        source: emitter.output,
        source_map: emitter.source_map,
    }
}

struct Emitter {
    output: String,
    fatal: bool,
    propagation: bool,
    verbose: bool,
    line_number: usize,
    source_map: SourceMap,
}

fn rust_type(ty: Type) -> String {
    match ty {
        Type::Number(number) => number.rust().into(),
        Type::Bool => "bool".into(),
        Type::Str => "&str".into(),
        Type::Range => "cdelta_std::range::Range".into(),
        Type::Conversion(number) => format!("Result<{}, &'static str>", number.rust()),
        Type::Void => unreachable!("void bindings are rejected"),
    }
}

impl Emitter {
    fn line(&mut self, depth: usize, code: impl std::fmt::Display) {
        for _ in 0..depth {
            self.output.push_str("    ");
        }
        writeln!(self.output, "{code}").unwrap();
        self.line_number += 1;
    }

    fn origin(&mut self, depth: usize, position: Position) {
        if self.verbose {
            self.line(
                depth,
                format_args!("// C∆ source {}:{}", position.line, position.column),
            );
        }
        self.source_map.record(self.line_number, position);
    }

    fn block(&mut self, statements: &[Statement], depth: usize) {
        for statement in statements {
            self.statement(statement, depth);
        }
    }

    fn statement(&mut self, statement: &Statement, depth: usize) {
        self.origin(depth, statement.position);
        match &statement.kind {
            StatementKind::Bind {
                symbol,
                mutable,
                value,
            } => {
                let ty = rust_type(value.ty);
                let value = self.expression(value);
                let qualifier = if *mutable { "mut " } else { "" };
                self.line(
                    depth,
                    format_args!("let {qualifier}v_{symbol}: {ty} = {value};"),
                );
            }
            StatementKind::Assign { symbol, value } => {
                let value = self.expression(value);
                self.line(depth, format_args!("v_{symbol} = {value};"));
            }
            StatementKind::Output { value, newline } => {
                let value = self.expression(value);
                self.line(
                    depth,
                    format_args!("let _ = cdelta_std::console::write_stdout({value}, {newline});"),
                );
            }
            StatementKind::Discard(value) => {
                let value = self.expression(value);
                self.line(depth, format_args!("let _ = {value};"));
            }
            StatementKind::If { arms, alternative } => {
                for (index, (condition, body)) in arms.iter().enumerate() {
                    if index != 0 {
                        self.origin(depth, condition.position);
                    }
                    let condition = self.expression(condition);
                    let prefix = if index == 0 { "if" } else { "else if" };
                    self.line(depth, format_args!("{prefix} {condition} {{"));
                    self.block(body, depth + 1);
                    self.line(depth, "}");
                }
                if !alternative.is_empty() {
                    self.line(depth, "else {");
                    self.block(alternative, depth + 1);
                    self.line(depth, "}");
                }
            }
            StatementKind::While { condition, body } => {
                let condition = self.expression(condition);
                self.line(depth, format_args!("while {condition} {{"));
                self.block(body, depth + 1);
                self.line(depth, "}");
            }
            StatementKind::For {
                symbol,
                iterable,
                end,
                body,
            } => {
                let iterable = self.expression(iterable);
                let iterable = if let Some(end) = end {
                    let end = self.expression(end);
                    format!("({iterable})..({end})")
                } else {
                    iterable
                };
                self.line(depth, format_args!("for v_{symbol} in {iterable} {{"));
                self.block(body, depth + 1);
                self.line(depth, "}");
            }
            StatementKind::Return(Some(value)) => {
                let value = self.expression(value);
                self.line(depth, format_args!("return {value};"));
            }
            StatementKind::Return(None) => self.line(depth, "return;"),
            StatementKind::Break => self.line(depth, "break;"),
            StatementKind::Continue => self.line(depth, "continue;"),
        }
    }
}
