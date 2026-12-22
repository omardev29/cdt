//! Backend-independent checks on typed IR. This pass never rewrites the program.
mod deep;
pub use deep::{Level, analyze};
mod arithmetic;
mod collections;
mod expressions;
mod flow;
mod logic;
mod values;
mod warnings;
use crate::{
    diagnostics::{Diagnostic, Position},
    ir::{
        self, Expression as Expr, ExpressionKind as E, Literal, Native, Operator as Op, Statement,
        StatementKind as S, Type, UseMode,
    },
    syntax::ast,
};
use std::collections::{HashMap, HashSet};
use values::{State, Value as V};
use warnings::Report;
pub use warnings::Warnings;

pub struct SourceFunction {
    name: String,
    private: bool,
    params: Vec<Position>,
}
impl From<&ast::Function> for SourceFunction {
    fn from(f: &ast::Function) -> Self {
        Self {
            name: f.name.clone(),
            private: !f.exported && f.member.is_none(),
            params: f.parameters.iter().map(|p| p.position).collect(),
        }
    }
}

struct Analysis<'a> {
    functions: HashMap<&'a str, &'a ir::Function>,
    report: Report<'a>,
    fuel: usize,
    stack: Vec<&'a str>,
    calls: Vec<Position>,
    conditional: bool,
    in_loop: usize,
    entry: bool,
}

pub fn check(
    p: &ir::Program,
    info: &[SourceFunction],
    flags: &Warnings,
) -> (Vec<Diagnostic>, Vec<Diagnostic>) {
    let mut a = Analysis {
        functions: p.functions.iter().map(|f| (f.symbol.as_str(), f)).collect(),
        report: Report::new(flags),
        fuel: 0,
        stack: vec![],
        calls: vec![],
        conditional: false,
        in_loop: 0,
        entry: false,
    };
    if flags.active() {
        logic::check(p, info, &mut a.report);
    }
    a.root(&p.globals, State::new());
    for f in &p.functions {
        let vars = f
            .parameters
            .iter()
            .map(|(n, t)| (n.clone(), V::typed(*t)))
            .collect();
        a.stack.push(&f.symbol);
        a.root(&f.body, vars);
        a.stack.pop();
    }
    a.entry = true;
    a.root(&p.body, State::new());
    (a.report.errors, a.report.warnings)
}
impl Analysis<'_> {
    fn fault(&mut self, at: Position, msg: impl Into<String>) {
        if self.conditional {
            self.report.warn(
                at,
                "conditional-fault",
                format!("if reached, this operation will fail: {}", msg.into()),
            );
        } else if self.report.errors.len() < 6 {
            let mut diagnostic = Diagnostic::new(at, msg);
            if let Some(pos) = self.calls.last() {
                diagnostic = diagnostic
                    .with_note(*pos, "this call supplies values that trigger the failure");
            }
            self.report.warnings.retain(|d| d.position != at);
            self.report
                .errors
                .retain(|d| d.position != at || !d.message.starts_with("[conditional-fault]"));
            self.report.errors.push(diagnostic);
        }
    }
}
