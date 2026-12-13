mod condition;

use std::collections::BTreeMap;

use crate::diagnostics::{Diagnostic, Position};

use condition::{Definition, evaluate, identifier};

pub struct MacroSource<'a> {
    pub name: String,
    pub parameter: String,
    pub expression: &'a str,
    pub position: Position,
}

pub struct Selected<'a> {
    pub source: String,
    pub macros: Vec<MacroSource<'a>>,
}

struct Branch {
    position: Position,
    parent_active: bool,
    matched: bool,
    active: bool,
    saw_else: bool,
}

pub fn select<'a>(
    source: &'a str,
    flags: &BTreeMap<String, bool>,
) -> Result<Selected<'a>, Diagnostic> {
    let mut names: BTreeMap<_, _> = flags
        .iter()
        .map(|(name, value)| (name.clone(), Definition::Flag(*value)))
        .collect();
    let mut branches = Vec::<Branch>::new();
    let mut selected = Selected {
        source: String::with_capacity(source.len()),
        macros: Vec::new(),
    };
    let mut scanner = Scanner::default();
    for (index, line) in source.split_inclusive('\n').enumerate() {
        let line_number = index + 1;
        let active = branches.last().is_none_or(|branch| branch.active);
        let trimmed = line.trim_start_matches([' ', '\t']);
        if scanner.comment.is_none() && trimmed.starts_with('#') {
            let position = Position {
                line: line_number,
                column: line.len() - trimmed.len() + 1,
            };
            if line[..position.column - 1].contains(' ') {
                return Err(Diagnostic::new(
                    position,
                    "directive indentation must use tabs",
                ));
            }
            if scanner.parentheses != 0 {
                return Err(Diagnostic::new(
                    position,
                    "a directive cannot interrupt an expression",
                ));
            }
            let text = trimmed[1..].trim_end();
            let (keyword, arguments) = identifier(text)
                .ok_or_else(|| Diagnostic::new(position, "expected a directive name"))?;
            let arguments = arguments.trim_start();
            match keyword {
                "if" => {
                    let matched = evaluate(arguments, &names, position, active)?;
                    branches.push(Branch {
                        position,
                        parent_active: active,
                        matched,
                        active: active && matched,
                        saw_else: false,
                    });
                }
                "elif" | "else" | "endif" => {
                    let branch = branches
                        .last_mut()
                        .filter(|b| b.position.column == position.column)
                        .ok_or_else(|| {
                            Diagnostic::new(
                                position,
                                format!("unmatched #{keyword} at this indentation"),
                            )
                        })?;
                    if keyword != "elif" && !arguments.is_empty() {
                        return Err(Diagnostic::new(
                            position,
                            format!("unexpected argument to #{keyword}"),
                        ));
                    }
                    if keyword == "endif" {
                        branches.pop();
                    } else {
                        if branch.saw_else {
                            return Err(Diagnostic::new(
                                position,
                                format!("#{keyword} after #else"),
                            ));
                        }
                        let eligible = branch.parent_active && !branch.matched;
                        branch.saw_else = keyword == "else";
                        let matches =
                            branch.saw_else || evaluate(arguments, &names, position, eligible)?;
                        branch.active = eligible && matches;
                        branch.matched |= matches;
                    }
                }
                "define" => {
                    if position.column != 1 {
                        return Err(Diagnostic::new(
                            position,
                            "#define must appear at module level",
                        ));
                    }
                    if active {
                        define(line, arguments, position, &mut names, &mut selected.macros)?;
                    }
                }
                _ => {
                    return Err(Diagnostic::new(
                        position,
                        format!("unsupported directive '#{keyword}'"),
                    ));
                }
            }
        } else {
            scanner.scan(line, line_number, active)?;
            if active {
                selected.source.push_str(line);
                continue;
            }
        }
        for byte in line.bytes() {
            selected.source.push(if byte == b'\n' { '\n' } else { ' ' });
        }
    }
    if let Some(branch) = branches.last() {
        return Err(Diagnostic::new(branch.position, "missing #endif"));
    }
    if let Some(position) = scanner.comment {
        return Err(Diagnostic::new(position, "unterminated block comment"));
    }
    Ok(selected)
}

fn define<'a>(
    line: &'a str,
    text: &'a str,
    position: Position,
    names: &mut BTreeMap<String, Definition>,
    macros: &mut Vec<MacroSource<'a>>,
) -> Result<(), Diagnostic> {
    let invalid = || {
        Diagnostic::new(
            position,
            "expected '#define NAME 0', '#define NAME 1', or '#define NAME(parameter) = expression'",
        )
    };
    let (name, rest) = identifier(text).ok_or_else(invalid)?;
    if matches!(name, "true" | "false" | "defined") || names.contains_key(name) {
        return Err(Diagnostic::new(
            position,
            format!("duplicate or reserved definition '{name}'"),
        ));
    }
    if let Some(rest) = rest.strip_prefix('(') {
        if crate::syntax::PRELUDE_CALLS.contains(&name) {
            return Err(Diagnostic::new(
                position,
                format!("macro '{name}' conflicts with a prelude function"),
            ));
        }
        let (parameter, rest) = identifier(rest.trim_start()).ok_or_else(invalid)?;
        let expression = rest
            .trim_start()
            .strip_prefix(')')
            .and_then(|rest| rest.trim_start().strip_prefix('='))
            .map(str::trim_start)
            .filter(|text| !text.is_empty())
            .ok_or_else(invalid)?;
        let column = expression_start(line, expression) + 1;
        macros.push(MacroSource {
            name: name.into(),
            parameter: parameter.into(),
            expression,
            position: Position {
                line: position.line,
                column,
            },
        });
        names.insert(name.into(), Definition::Macro);
    } else {
        let value = match rest.trim() {
            "0" => false,
            "1" => true,
            _ => return Err(invalid()),
        };
        names.insert(name.into(), Definition::Flag(value));
    }
    Ok(())
}

fn expression_start(line: &str, expression: &str) -> usize {
    expression.as_ptr() as usize - line.as_ptr() as usize
}

#[derive(Default)]
struct Scanner {
    comment: Option<Position>,
    parentheses: usize,
}

impl Scanner {
    fn scan(&mut self, text: &str, line: usize, active: bool) -> Result<(), Diagnostic> {
        let mut quote = None;
        let mut chars = text.char_indices().peekable();
        while let Some((index, character)) = chars.next() {
            let next = chars.peek().map(|(_, ch)| *ch);
            if self.comment.is_some() {
                if character == '*' && next == Some('/') {
                    self.comment = None;
                    chars.next();
                }
            } else if quote.is_some() {
                match character {
                    '\\' => {
                        chars.next();
                    }
                    '"' => quote = None,
                    _ => {}
                }
            } else {
                match (character, next) {
                    ('/', Some('/')) => break,
                    ('/', Some('*')) => {
                        self.comment = Some(Position {
                            line,
                            column: index + 1,
                        });
                        chars.next();
                    }
                    ('"', _) => {
                        quote = Some(Position {
                            line,
                            column: index + 1,
                        })
                    }
                    ('(' | '[' | '{', _) if active => self.parentheses += 1,
                    (')' | ']' | '}', _) if active => {
                        self.parentheses = self.parentheses.saturating_sub(1)
                    }
                    _ => {}
                }
            }
        }
        if let Some(position) = quote {
            return Err(Diagnostic::new(position, "unterminated string"));
        }
        Ok(())
    }
}
