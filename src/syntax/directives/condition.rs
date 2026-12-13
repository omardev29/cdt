use std::collections::BTreeMap;

use crate::diagnostics::{Diagnostic, Position};

#[derive(Clone, Copy)]
pub enum Definition {
    Flag(bool),
    Macro,
}

pub fn evaluate(
    text: &str,
    names: &BTreeMap<String, Definition>,
    position: Position,
    active: bool,
) -> Result<bool, Diagnostic> {
    let mut condition = Condition {
        rest: text,
        names,
        position,
    };
    let value = condition.disjunction(active)?;
    if !condition.rest.trim().is_empty() {
        return Err(condition.error("unexpected text in directive condition"));
    }
    Ok(value)
}

pub fn identifier(text: &str) -> Option<(&str, &str)> {
    let first = *text.as_bytes().first()?;
    if !first.is_ascii_alphabetic() && first != b'_' {
        return None;
    }
    let count = text
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    Some(text.split_at(count))
}

struct Condition<'a> {
    rest: &'a str,
    names: &'a BTreeMap<String, Definition>,
    position: Position,
}

impl Condition<'_> {
    fn error(&self, detail: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.position, detail)
    }

    fn take(&mut self, token: &str) -> bool {
        if let Some(rest) = self.rest.trim_start().strip_prefix(token) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn name(&mut self) -> Result<&str, Diagnostic> {
        let (name, rest) = identifier(self.rest.trim_start())
            .ok_or_else(|| self.error("expected a name in directive condition"))?;
        self.rest = rest;
        Ok(name)
    }

    fn disjunction(&mut self, active: bool) -> Result<bool, Diagnostic> {
        let mut value = self.conjunction(active)?;
        while self.take("||") {
            let right = self.conjunction(active && !value)?;
            value |= right;
        }
        Ok(value)
    }

    fn conjunction(&mut self, active: bool) -> Result<bool, Diagnostic> {
        let mut value = self.prefix(active)?;
        while self.take("&&") {
            let right = self.prefix(active && value)?;
            value &= right;
        }
        Ok(value)
    }

    fn prefix(&mut self, active: bool) -> Result<bool, Diagnostic> {
        if self.take("!") {
            return Ok(!self.prefix(active)?);
        }
        if self.take("(") {
            let value = self.disjunction(active)?;
            return if self.take(")") {
                Ok(value)
            } else {
                Err(self.error("expected ')' in directive condition"))
            };
        }
        let name = self.name()?.to_owned();
        if name == "defined" {
            if !self.take("(") {
                return Err(self.error("expected '(' after defined"));
            }
            let name = self.name()?.to_owned();
            if !self.take(")") {
                return Err(self.error("expected ')' after defined name"));
            }
            return Ok(self.names.contains_key(&name));
        }
        match name.as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ if !active => Ok(false),
            _ => match self.names.get(&name) {
                Some(Definition::Flag(value)) => Ok(*value),
                Some(Definition::Macro) => {
                    Err(self.error(format!("'{name}' is a macro, not a Boolean flag")))
                }
                None => Err(self.error(format!("unknown directive flag '{name}'"))),
            },
        }
    }
}
