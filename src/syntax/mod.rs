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
    module: bool,
    line_offset: usize,
    flags: &BTreeMap<String, bool>,
) -> Result<ast::Program, Vec<Diagnostic>> {
    let selected = directives::select(source, flags).map_err(|mut error| {
        error.position.line += line_offset;
        vec![error]
    })?;
    let mut tokens = lexer::lex(&selected.source).map_err(|mut error| {
        error.position.line += line_offset;
        vec![error]
    })?;
    for token in &mut tokens {
        token.position.line += line_offset;
    }
    let mut program = parser::parse_recovering(tokens, script, module)?;
    for mut definition in selected.macros {
        definition.position.line += line_offset;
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
