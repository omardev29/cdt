use crate::diagnostics::{Diagnostic, Position};

use super::Kind;

#[derive(Debug, PartialEq, Eq)]
pub enum Part {
    Literal(String),
    Hole { offset: usize, source: String },
}

pub(super) fn scan_text(text: &str, position: Position) -> Result<(Kind, usize), Diagnostic> {
    let mut buffer = String::new();
    let mut parts = Vec::new();
    let mut index = 1;
    while let Some(character) = text[index..].chars().next() {
        let start = index;
        index += character.len_utf8();
        let at = Position {
            column: position.column + start,
            ..position
        };
        match character {
            '"' => {
                if parts.is_empty() {
                    return Ok((Kind::Text(buffer), index));
                }
                if !buffer.is_empty() {
                    parts.push(Part::Literal(buffer));
                }
                return Ok((Kind::Interpolated(parts), index));
            }
            '\\' => {
                let escape = match text.as_bytes().get(index) {
                    Some(b'n') => '\n',
                    Some(b'r') => '\r',
                    Some(b't') => '\t',
                    Some(b'"') => '"',
                    Some(b'\\') => '\\',
                    _ => return Err(Diagnostic::new(at, "invalid string escape")),
                };
                index += 1;
                buffer.push(escape);
            }
            '{' | '}' if text[index..].starts_with(character) => {
                index += 1;
                buffer.push(character);
            }
            '{' => {
                if !buffer.is_empty() {
                    parts.push(Part::Literal(std::mem::take(&mut buffer)));
                }
                let end = hole_end(
                    &text[index..],
                    Position {
                        column: at.column + 1,
                        ..at
                    },
                )?;
                parts.push(Part::Hole {
                    offset: index,
                    source: text[index..index + end].to_owned(),
                });
                index += end + 1;
            }
            '}' => {
                return Err(Diagnostic::new(
                    at,
                    "unmatched '}' in string. Use '}}' for a literal brace.",
                ));
            }
            _ => buffer.push(character),
        }
    }
    Err(Diagnostic::new(position, "unterminated string"))
}

fn hole_end(text: &str, position: Position) -> Result<usize, Diagnostic> {
    let mut braces = 0;
    let mut index = 0;
    while let Some(character) = text[index..].chars().next() {
        let next = &text[index..];
        let at = Position {
            column: position.column + index,
            ..position
        };
        match character {
            '"' => {
                index += scan_text(next, at)?.1;
                continue;
            }
            '/' if next.starts_with("/*") => {
                let Some(end) = next[2..].find("*/") else {
                    return Err(Diagnostic::new(
                        at,
                        "unterminated block comment in interpolation",
                    ));
                };
                index += end + 4;
                continue;
            }
            '/' if next.starts_with("//") => break,
            '{' => braces += 1,
            '}' if braces == 0 => return Ok(index),
            '}' => braces -= 1,
            _ => {}
        }
        index += character.len_utf8();
    }
    Err(Diagnostic::new(
        position,
        "expected '}' to close interpolation",
    ))
}
