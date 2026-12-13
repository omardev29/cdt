mod expression;

use std::fmt::Write as _;

use crate::{
    semantics::CheckedProgram,
    syntax::ast::{Statement, StatementKind, Type},
};

pub fn emit(program: &CheckedProgram, verbose: bool) -> String {
    let program = program.ast();
    let mut emitter = Emitter {
        output: String::new(),
        fatal: false,
        remainder: false,
        verbose,
    };
    emitter.output.push_str(
        "#![forbid(unsafe_code)]\n#![allow(unused_variables, unused_mut, unused_parens, unreachable_code)]\n\n",
    );
    if program.result == Type::Int {
        emitter.output.push_str("fn cdt_entry() -> i64 {\n");
    } else {
        emitter.output.push_str("fn main() {\n");
    }
    emitter.block(&program.globals, 1);
    emitter.block(&program.body, 1);
    emitter.output.push_str("}\n");

    if program.result == Type::Int {
        emitter.fatal = true;
        emitter.output.push_str(concat!(
            "\nfn main() -> std::process::ExitCode {\n",
            "    let status = u8::try_from(cdt_entry())\n",
            "        .unwrap_or_else(|_| cdt_fatal(\"main exit status must be between 0 and 255\"));\n",
            "    std::process::ExitCode::from(status)\n}\n",
        ));
    }
    if emitter.remainder {
        emitter.output.push_str(concat!(
            "\nfn cdt_remainder(left: i64, right: i64) -> i64 {\n",
            "    if right == -1 { return 0; }\n",
            "    left.checked_rem(right).unwrap_or_else(|| cdt_fatal(\"integer divisor is zero\"))\n}\n",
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
    emitter.output
}

struct Emitter {
    output: String,
    fatal: bool,
    remainder: bool,
    verbose: bool,
}

impl Emitter {
    fn line(&mut self, depth: usize, code: impl std::fmt::Display) {
        for _ in 0..depth {
            self.output.push_str("    ");
        }
        writeln!(self.output, "{code}").unwrap();
    }

    fn block(&mut self, statements: &[Statement], depth: usize) {
        for statement in statements {
            self.statement(statement, depth);
        }
    }

    fn statement(&mut self, statement: &Statement, depth: usize) {
        if self.verbose {
            let position = statement.position;
            self.line(
                depth,
                format_args!("// C∆ source {}:{}", position.line, position.column),
            );
        }
        match &statement.kind {
            StatementKind::Bind {
                name,
                declared,
                mutable,
                value,
            } => {
                let ty = match declared {
                    Type::Int => "i64",
                    Type::Bool => "bool",
                    Type::Str => "&str",
                    Type::Void => unreachable!("void bindings are rejected"),
                };
                let value = self.expression(value);
                let qualifier = if *mutable { "mut " } else { "" };
                self.line(
                    depth,
                    format_args!("let {qualifier}v_{name}: {ty} = {value};"),
                );
            }
            StatementKind::Assign { name, value } => {
                let value = self.expression(value);
                self.line(depth, format_args!("v_{name} = {value};"));
            }
            StatementKind::Output { value, newline } => {
                let value = self.expression(value);
                self.line(
                    depth,
                    format_args!("let _ = cdelta_std::console::write_stdout({value}, {newline});"),
                );
            }
            StatementKind::If { arms, alternative } => {
                for (index, (condition, body)) in arms.iter().enumerate() {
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
            StatementKind::Return(Some(value)) => {
                let value = self.expression(value);
                self.line(depth, format_args!("return {value};"));
            }
            StatementKind::Return(None) => self.line(depth, "return;"),
        }
    }
}
