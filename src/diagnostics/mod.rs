use std::{fmt, path::Path};

#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug)]
pub struct Diagnostic {
    pub position: Position,
    pub message: String,
}

impl Diagnostic {
    pub fn new(position: Position, message: impl Into<String>) -> Self {
        Self {
            position,
            message: message.into(),
        }
    }

    pub fn render(&self, path: &Path, source: &str) -> String {
        let start = format!("{}:{self}", path.display());
        let Some(line) = source.lines().nth(self.position.line - 1) else {
            return start;
        };
        let prefix: String = line
            .char_indices()
            .take_while(|(offset, _)| *offset < self.position.column - 1)
            .map(|(_, ch)| if ch == '\t' { '\t' } else { ' ' })
            .collect();
        format!("{start}\n  | {line}\n  | {prefix}^")
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{}:{}: error: {}",
            self.position.line, self.position.column, self.message
        )
    }
}
