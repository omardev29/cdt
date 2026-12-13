pub mod ast;
mod directives;
mod lexer;
mod parser;
pub use parser::PRELUDE_CALLS;

use crate::diagnostics::Diagnostic;
use std::collections::BTreeMap;

pub fn parse(
    source: &str,
    script: bool,
    flags: &BTreeMap<String, bool>,
) -> Result<ast::Program, Vec<Diagnostic>> {
    let selected = directives::select(source, flags).map_err(|error| vec![error])?;
    let tokens = lexer::lex(&selected.source).map_err(|error| vec![error])?;
    let mut program = parser::parse_recovering(tokens, script)?;
    for definition in selected.macros {
        let tokens = lexer::macro_expression(definition.expression, definition.position)
            .map_err(|error| vec![error])?;
        let body = parser::parse_expression(tokens).map_err(|error| vec![error])?;
        program.macros.push(ast::Macro {
            name: definition.name,
            parameter: definition.parameter,
            body,
        });
    }
    Ok(program)
}
