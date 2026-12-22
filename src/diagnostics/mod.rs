use std::{fmt, path::Path};

mod spelling;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

pub fn render_with<'a>(
    errors: &[Diagnostic],
    origin: impl Fn(Position) -> (usize, &'a Path, &'a str),
) -> String {
    use fmt::Write as _;
    use std::collections::HashSet;
    const LIMIT: usize = 5;
    let mut seen = HashSet::new();
    let mut output = String::new();
    for error in errors {
        if seen.insert((error.position, error.message.as_str())) && seen.len() <= LIMIT {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(&error.render(&origin));
        }
    }
    if seen.len() > LIMIT {
        write!(
            output,
            "\n  = note: {} more {}",
            seen.len() - LIMIT,
            if errors[0].warning.is_some() {
                "warnings."
            } else {
                "errors. Fix these first and run cdt again."
            }
        )
        .unwrap();
    }
    output
}

#[derive(Debug)]
pub struct Diagnostic {
    pub position: Position,
    pub message: String,
    warning: Option<&'static str>,
    help: Option<String>,
    notes: Vec<(Position, String)>,
}

impl Diagnostic {
    pub fn new(position: Position, message: impl Into<String>) -> Self {
        Self {
            position,
            message: message.into(),
            warning: None,
            help: None,
            notes: Vec::new(),
        }
    }

    pub fn warning(mut self, category: &'static str) -> Self {
        self.warning = Some(category);
        self
    }

    pub fn suggest<'a>(
        mut self,
        name: &str,
        candidates: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        if let Some(candidate) = spelling::closest(name, candidates) {
            self.help = Some(format!("did you mean '{candidate}'?"));
        }
        self
    }

    pub fn with_note(mut self, position: Position, message: impl Into<String>) -> Self {
        self.notes.push((position, message.into()));
        self
    }

    pub fn with_help(mut self, message: impl Into<String>) -> Self {
        self.help = Some(message.into());
        self
    }

    fn render<'a>(&self, origin: &impl Fn(Position) -> (usize, &'a Path, &'a str)) -> String {
        use fmt::Write as _;
        let (offset, path, source) = origin(self.position);
        let line = self.position.line - offset;
        let mut output = format!(
            "{}:{line}:{}: {} {}",
            path.display(),
            self.position.column,
            self.warning
                .map(|kind| format!("warning[{kind}]"))
                .unwrap_or_else(|| "error:".to_owned()),
            self.message
        );
        if let Some(line) = source.lines().nth(line - 1) {
            let column = self.position.column - 1;
            let prefix: String = line
                .char_indices()
                .take_while(|(offset, _)| *offset < column)
                .map(|(_, ch)| if ch == '\t' { '\t' } else { ' ' })
                .collect();
            let rest = line.get(column..).unwrap_or_default();
            let width = rest
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .count()
                .max(1);
            write!(
                output,
                "\n  | {line}\n  | {prefix}^{}",
                "~".repeat(width - 1)
            )
            .unwrap();
        }
        for (position, note) in &self.notes {
            let (offset, path, _) = origin(*position);
            write!(
                output,
                "\n  = note: {}:{}:{}: {note}",
                path.display(),
                position.line - offset,
                position.column
            )
            .unwrap();
        }
        if let Some(help) = &self.help {
            write!(output, "\n  = help: {help}").unwrap();
        }
        output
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
