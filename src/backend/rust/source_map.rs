use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

use crate::diagnostics::Position;

#[derive(Default)]
pub struct SourceMap {
    positions: Vec<(usize, Position)>,
    files: Vec<(usize, PathBuf, Vec<String>)>,
}

impl SourceMap {
    pub fn record(&mut self, generated_line: usize, source: Position) {
        self.positions.push((generated_line, source));
    }

    pub(super) fn set_files<'a>(
        &mut self,
        files: impl IntoIterator<Item = (usize, PathBuf, &'a str)>,
        verbose: bool,
    ) {
        self.files = files
            .into_iter()
            .map(|(offset, path, text)| {
                let lines = if verbose {
                    text.lines().map(str::to_owned).collect()
                } else {
                    Vec::new()
                };
                (offset, path, lines)
            })
            .collect();
    }

    pub(super) fn annotation(&self, position: Position) -> String {
        let (file, line) = self.original(position, Path::new(""));
        let mut annotation = if self.files.len() > 1 {
            format!(
                "{}:{line}:{}",
                comment_text(&file.to_string_lossy()),
                position.column
            )
        } else {
            format!("{line}:{}", position.column)
        };
        if let Some((offset, _, text)) = self.file(position)
            && let Some(source) = text.get(position.line - offset - 1)
        {
            write!(annotation, " | {}", comment_text(source)).unwrap();
        }
        annotation
    }

    fn file(&self, position: Position) -> Option<&(usize, PathBuf, Vec<String>)> {
        self.files
            .iter()
            .rev()
            .find(|(offset, _, _)| *offset < position.line)
    }

    fn original<'a>(&'a self, position: Position, default: &'a Path) -> (&'a Path, usize) {
        self.file(position)
            .map_or((default, position.line), |(offset, path, _)| {
                (path, position.line - offset)
            })
    }

    pub fn serialize(&self) -> String {
        let multiple = self.files.len() > 1;
        let mut output = String::from("rust_line\tcdelta_line\tcdelta_byte_column");
        if multiple {
            output.push_str("\tcdelta_file");
        }
        output.push('\n');
        for (generated_line, position) in &self.positions {
            let (path, line) = self.original(*position, Path::new(""));
            write!(output, "{generated_line}\t{line}\t{}", position.column).unwrap();
            if multiple {
                write!(output, "\t{}", path.display()).unwrap();
            }
            output.push('\n');
        }
        output
    }

    pub fn locate<'a>(
        &'a self,
        generated_line: usize,
        default: &'a Path,
    ) -> Option<(&'a Path, usize, usize)> {
        let index = self
            .positions
            .binary_search_by_key(&generated_line, |(line, _)| *line)
            .ok()?;
        let position = self.positions[index].1;
        let (file, line) = self.original(position, default);
        Some((file, line, position.column))
    }

    pub fn remap(&self, diagnostics: &str, source: &Path) -> String {
        diagnostics
            .lines()
            .map(|line| {
                let Some(location) = line.trim_start().strip_prefix("--> src/main.rs:") else {
                    return line.to_owned();
                };
                let Some((line_number, _)) = location.split_once(':') else {
                    return line.to_owned();
                };
                let Some(position) = line_number.parse::<usize>().ok().and_then(|line| {
                    self.positions
                        .binary_search_by_key(&line, |(generated, _)| *generated)
                        .ok()
                        .map(|index| self.positions[index].1)
                }) else {
                    return line.to_owned();
                };
                let (source, original) = self.original(position, source);
                format!(
                    "{line} (C∆ source {}:{}:{})",
                    source.display(),
                    original,
                    position.column
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn summarize(&self, diagnostics: &str, source: &Path) -> String {
        const LIMIT: usize = 3;
        const FALLBACK_LINES: usize = 8;
        let trace = self.remap(diagnostics, source);
        let mut report = String::new();
        let mut shown = 0;
        let mut location = false;
        for line in trace.lines() {
            let trimmed = line.trim();
            if (trimmed.starts_with("error:") || trimmed.starts_with("error["))
                && !trimmed.starts_with("error: could not compile")
            {
                if shown == LIMIT {
                    writeln!(report, "  = note: further backend errors omitted").unwrap();
                    break;
                }
                writeln!(report, "{trimmed}").unwrap();
                shown += 1;
                location = false;
            } else if shown > 0 && !location && trimmed.starts_with("-->") {
                writeln!(report, "{line}").unwrap();
                location = true;
            } else if shown > 0 && trimmed == "Caused by:" {
                if let Some(cause) = trace
                    .lines()
                    .skip_while(|line| line.trim() != "Caused by:")
                    .skip(1)
                    .map(str::trim)
                    .find(|line| !line.is_empty())
                {
                    writeln!(report, "  = cause: {cause}").unwrap();
                }
                break;
            }
        }
        if report.is_empty() {
            for line in trace
                .lines()
                .filter(|line| !line.trim().is_empty())
                .take(FALLBACK_LINES)
            {
                writeln!(report, "{line}").unwrap();
            }
        }
        write!(
            report,
            "  = help: set CDT_BACKEND_TRACE=1 for the Cargo diagnostic trace"
        )
        .unwrap();
        report
    }
}

fn comment_text(text: &str) -> String {
    let mut output = String::new();
    for ch in text.chars() {
        if (ch.is_control() && ch != '\t')
            || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            output.extend(ch.escape_unicode());
        } else {
            output.push(ch);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaps_generated_diagnostics_without_rewriting_dependency_errors() {
        let mut mapping = SourceMap::default();
        mapping.record(5, Position { line: 9, column: 2 });
        let result = mapping.remap(
            "  --> src/main.rs:5:4\n  --> dependency/src/lib.rs:5:4",
            Path::new("demo.cdt"),
        );
        assert!(result.contains("src/main.rs:5:4 (C∆ source demo.cdt:9:2)"));
        assert!(result.ends_with("  --> dependency/src/lib.rs:5:4"));
        assert!(mapping.serialize().ends_with("5\t9\t2\n"));
    }

    #[test]
    fn summarizes_backend_errors_and_keeps_source_locations() {
        let mut mapping = SourceMap::default();
        mapping.record(5, Position { line: 9, column: 2 });
        let result = mapping.summarize(
            "warning: incidental\nerror[E0000]: first\n  --> src/main.rs:5:4\n  | verbose Rust snippet\nerror: second\nerror: third\nerror: fourth\nerror: could not compile",
            Path::new("demo.cdt"),
        );
        assert!(result.contains("demo.cdt:9:2"));
        assert!(result.contains("first"));
        assert!(result.contains("third"));
        assert!(result.contains("further backend errors omitted"));
        assert!(!result.contains("fourth"));
        assert!(!result.contains("verbose Rust snippet"));
        assert!(!result.contains("incidental"));
    }
}
