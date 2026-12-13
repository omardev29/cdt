pub mod ast;
mod lexer;
mod parser;

use crate::diagnostics::Diagnostic;

pub fn parse(source: &str, script: bool) -> Result<ast::Program, Diagnostic> {
    parser::parse(lexer::lex(source)?, script)
}
