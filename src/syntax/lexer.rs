use crate::diagnostics::{Diagnostic, Position};

use crate::ir::Operator;

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Identifier(String),
    Reserved,
    Integer(u64),
    Float(String),
    Text(String),
    Func,
    Enum,
    Import,
    Export,
    Using,
    Throw,
    Try,
    Catch,
    Match,
    Case,
    Ellipsis,
    Var,
    Auto,
    Const,
    Constexpr,
    Inline,
    Return,
    If,
    Elif,
    Else,
    While,
    For,
    In,
    As,
    Break,
    Continue,
    True,
    False,
    Operator(Operator),
    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    LeftBrace,
    RightBrace,
    Dot,
    Colon,
    DoubleColon,
    Semicolon,
    Assign,
    Compound(Operator),
    Comma,
    Range,
    Question,
    Arrow,
    Newline,
    Indent,
    Dedent,
    End,
}

#[derive(Debug)]
pub struct Token {
    pub kind: Kind,
    pub position: Position,
}

pub fn lex(source: &str) -> Result<Vec<Token>, Diagnostic> {
    let mut tokens = Vec::new();
    let mut indent = 0;
    let mut parentheses = 0_usize;
    let mut comment = None;
    let mut end = Position { line: 1, column: 1 };

    for (index, line) in source.lines().enumerate() {
        let line_number = index + 1;
        let mut line_tokens = Vec::new();
        scan_line(line, line_number, &mut comment, &mut line_tokens)?;
        end = Position {
            line: line_number,
            column: line.len() + 1,
        };
        if line_tokens.is_empty() {
            continue;
        }
        let continued = parentheses != 0;
        for token in &line_tokens {
            match token.kind {
                Kind::LeftParen | Kind::LeftBracket | Kind::LeftBrace => parentheses += 1,
                Kind::RightParen | Kind::RightBracket | Kind::RightBrace => {
                    parentheses = parentheses.saturating_sub(1)
                }
                _ => {}
            }
        }
        if continued {
            tokens.extend(line_tokens);
            if parentheses == 0 {
                tokens.push(Token {
                    kind: Kind::Newline,
                    position: end,
                });
            }
            continue;
        }

        let first = line_tokens[0].position;
        let leading = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
        if leading.contains(' ') {
            return Err(Diagnostic::new(
                Position {
                    line: line_number,
                    column: 1,
                },
                "indentation must use tabs",
            ));
        }
        let next = leading.len();
        if next > indent + 1 {
            return Err(Diagnostic::new(
                first,
                "indentation increased by more than one tab",
            ));
        }
        if next > indent {
            tokens.push(Token {
                kind: Kind::Indent,
                position: first,
            });
        }
        for _ in next..indent {
            tokens.push(Token {
                kind: Kind::Dedent,
                position: first,
            });
        }
        indent = next;
        tokens.extend(line_tokens);
        if parentheses == 0 {
            tokens.push(Token {
                kind: Kind::Newline,
                position: end,
            });
        }
    }

    if let Some(position) = comment {
        return Err(Diagnostic::new(position, "unterminated block comment"));
    }
    if parentheses != 0 {
        return Err(Diagnostic::new(
            end,
            "unterminated parenthesized expression",
        ));
    }
    for _ in 0..indent {
        tokens.push(Token {
            kind: Kind::Dedent,
            position: end,
        });
    }
    tokens.push(Token {
        kind: Kind::End,
        position: end,
    });
    Ok(tokens)
}

pub fn macro_expression(source: &str, position: Position) -> Result<Vec<Token>, Diagnostic> {
    let mut tokens = Vec::new();
    let mut comment = None;
    scan_line(source, position.line, &mut comment, &mut tokens).map_err(|mut error| {
        error.position.column += position.column - 1;
        error
    })?;
    if let Some(mut position_in_expression) = comment {
        position_in_expression.column += position.column - 1;
        return Err(Diagnostic::new(
            position_in_expression,
            "unterminated block comment in macro",
        ));
    }
    for token in &mut tokens {
        token.position.column += position.column - 1;
    }
    tokens.push(Token {
        kind: Kind::End,
        position: Position {
            line: position.line,
            column: position.column + source.len(),
        },
    });
    Ok(tokens)
}

fn scan_line(
    line: &str,
    line_number: usize,
    comment: &mut Option<Position>,
    tokens: &mut Vec<Token>,
) -> Result<(), Diagnostic> {
    let mut offset = 0;
    while offset < line.len() {
        let rest = &line[offset..];
        if comment.is_some() {
            let Some(close) = rest.find("*/") else { break };
            *comment = None;
            offset += close + 2;
            continue;
        }

        let position = Position {
            line: line_number,
            column: offset + 1,
        };
        let byte = rest.as_bytes()[0];
        let (kind, width) = match byte {
            b' ' | b'\t' => {
                offset += 1;
                continue;
            }
            b'/' if rest.starts_with("//") => break,
            b'/' if rest.starts_with("/*") => {
                *comment = Some(position);
                offset += 2;
                continue;
            }
            b'"' => scan_text(rest, position)?,
            b'0'..=b'9' => scan_number(rest, position)?,
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let width = rest
                    .bytes()
                    .take_while(|byte| identifier_byte(*byte))
                    .count();
                (identifier(&rest[..width]), width)
            }
            _ => punctuation(rest).ok_or_else(|| {
                Diagnostic::new(
                    position,
                    format!("unexpected character: {}", rest.chars().next().unwrap()),
                )
            })?,
        };
        tokens.push(Token { kind, position });
        offset += width;
    }
    Ok(())
}

fn identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn identifier(text: &str) -> Kind {
    match text {
        "func" => Kind::Func,
        "enum" => Kind::Enum,
        "import" => Kind::Import,
        "export" => Kind::Export,
        "using" => Kind::Using,
        "throw" => Kind::Throw,
        "try" => Kind::Try,
        "catch" => Kind::Catch,
        "match" => Kind::Match,
        "case" => Kind::Case,
        "var" => Kind::Var,
        "auto" => Kind::Auto,
        "const" => Kind::Const,
        "constexpr" => Kind::Constexpr,
        "inline" => Kind::Inline,
        "return" => Kind::Return,
        "if" => Kind::If,
        "elif" => Kind::Elif,
        "else" => Kind::Else,
        "while" => Kind::While,
        "for" => Kind::For,
        "in" => Kind::In,
        "as" => Kind::As,
        "break" => Kind::Break,
        "continue" => Kind::Continue,
        "true" => Kind::True,
        "false" => Kind::False,
        "and" => Kind::Operator(Operator::And),
        "or" => Kind::Operator(Operator::Or),
        "nor" => Kind::Operator(Operator::Nor),
        "xor" => Kind::Operator(Operator::Xor),
        "xnor" => Kind::Operator(Operator::Xnor),
        "not" => Kind::Operator(Operator::Not),
        "class" | "abstract" | "extends" | "override" | "private" | "public" | "self" | "super"
        | "null" => Kind::Reserved,
        _ => Kind::Identifier(text.to_owned()),
    }
}

fn scan_number(text: &str, position: Position) -> Result<(Kind, usize), Diagnostic> {
    let bytes = text.as_bytes();
    if !text.starts_with("0x") && !text.starts_with("0o") && !text.starts_with("0b") {
        let digits = |part: &[u8]| {
            part.iter()
                .take_while(|b| b.is_ascii_digit() || **b == b'_')
                .count()
        };
        let mut end = digits(bytes);
        let mut parts = vec![&text[..end]];
        if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
            let start = end + 1;
            end = start + digits(&bytes[start..]);
            parts.push(&text[start..end]);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let mut start = end + 1;
            if matches!(bytes.get(start), Some(b'+' | b'-')) {
                start += 1;
            }
            end = start + digits(&bytes[start..]);
            parts.push(&text[start..end]);
        }
        if parts.len() > 1 {
            if parts.iter().any(|part| part.split('_').any(str::is_empty))
                || bytes.get(end).is_some_and(|byte| identifier_byte(*byte))
            {
                return Err(Diagnostic::new(position, "invalid floating-point literal"));
            }
            return Ok((Kind::Float(text[..end].replace('_', "")), end));
        }
    }
    scan_integer(text, position)
}

fn scan_integer(text: &str, position: Position) -> Result<(Kind, usize), Diagnostic> {
    let width = text
        .bytes()
        .take_while(|byte| identifier_byte(*byte))
        .count();
    let raw = &text[..width];
    let (radix, digits) = if let Some(digits) = raw.strip_prefix("0x") {
        (16, digits)
    } else if let Some(digits) = raw.strip_prefix("0o") {
        (8, digits)
    } else if let Some(digits) = raw.strip_prefix("0b") {
        (2, digits)
    } else {
        (10, raw)
    };
    if digits
        .split('_')
        .any(|part| part.is_empty() || !part.chars().all(|c| c.is_digit(radix)))
    {
        return Err(Diagnostic::new(position, "invalid integer literal"));
    }
    let value = u64::from_str_radix(&digits.replace('_', ""), radix)
        .map_err(|_| Diagnostic::new(position, "integer literal is out of range"))?;
    Ok((Kind::Integer(value), width))
}

fn scan_text(text: &str, position: Position) -> Result<(Kind, usize), Diagnostic> {
    let mut output = String::new();
    let mut characters = text.char_indices().skip(1).peekable();
    while let Some((index, character)) = characters.next() {
        match character {
            '"' => return Ok((Kind::Text(output), index + 1)),
            '\\' => {
                let escape = match characters.next().map(|(_, escape)| escape) {
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some('"') => '"',
                    Some('\\') => '\\',
                    _ => return Err(Diagnostic::new(position, "invalid string escape")),
                };
                output.push(escape);
            }
            '{' | '}' => {
                if characters.next_if(|(_, next)| *next == character).is_none() {
                    return Err(Diagnostic::new(
                        position,
                        "string interpolation is not supported in this release of cdt",
                    ));
                }
                output.push(character);
            }
            _ => output.push(character),
        }
    }
    Err(Diagnostic::new(position, "unterminated string"))
}

fn punctuation(text: &str) -> Option<(Kind, usize)> {
    if text.starts_with("...") {
        return Some((Kind::Ellipsis, 3));
    }
    for (spelling, operator) in [
        ("**=", Operator::Power),
        ("<<=", Operator::ShiftLeft),
        (">>=", Operator::ShiftRight),
        ("+=", Operator::Add),
        ("-=", Operator::Subtract),
        ("*=", Operator::Multiply),
        ("/=", Operator::Divide),
        ("%=", Operator::Remainder),
        ("&=", Operator::BitAnd),
        ("|=", Operator::BitOr),
        ("^=", Operator::BitXor),
    ] {
        if text.starts_with(spelling) {
            return Some((Kind::Compound(operator), spelling.len()));
        }
    }
    let pair = match text.as_bytes().get(..2) {
        Some(b"->") => Some(Kind::Arrow),
        Some(b"::") => Some(Kind::DoubleColon),
        Some(b"==") => Some(Kind::Operator(Operator::Equal)),
        Some(b"!=") => Some(Kind::Operator(Operator::NotEqual)),
        Some(b"<=") => Some(Kind::Operator(Operator::LessEqual)),
        Some(b">=") => Some(Kind::Operator(Operator::GreaterEqual)),
        Some(b"**") => Some(Kind::Operator(Operator::Power)),
        Some(b"<<") => Some(Kind::Operator(Operator::ShiftLeft)),
        Some(b">>") => Some(Kind::Operator(Operator::ShiftRight)),
        Some(b"..") => Some(Kind::Range),
        _ => None,
    };
    if let Some(kind) = pair {
        return Some((kind, 2));
    }
    let kind = match text.as_bytes()[0] {
        b'(' => Kind::LeftParen,
        b')' => Kind::RightParen,
        b'[' => Kind::LeftBracket,
        b']' => Kind::RightBracket,
        b'{' => Kind::LeftBrace,
        b'}' => Kind::RightBrace,
        b'.' => Kind::Dot,
        b':' => Kind::Colon,
        b';' => Kind::Semicolon,
        b',' => Kind::Comma,
        b'?' => Kind::Question,
        b'=' => Kind::Assign,
        b'+' => Kind::Operator(Operator::Add),
        b'-' => Kind::Operator(Operator::Subtract),
        b'*' => Kind::Operator(Operator::Multiply),
        b'/' => Kind::Operator(Operator::Divide),
        b'%' => Kind::Operator(Operator::Remainder),
        b'<' => Kind::Operator(Operator::Less),
        b'>' => Kind::Operator(Operator::Greater),
        b'&' => Kind::Operator(Operator::BitAnd),
        b'|' => Kind::Operator(Operator::BitOr),
        b'^' => Kind::Operator(Operator::BitXor),
        b'~' => Kind::Operator(Operator::Complement),
        _ => return None,
    };
    Some((kind, 1))
}

#[cfg(test)]
mod tests;
