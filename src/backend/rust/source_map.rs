use std::{fmt::Write as _, path::Path};

use crate::diagnostics::Position;

#[derive(Default)]
pub struct SourceMap(Vec<(usize, Position)>);

impl SourceMap {
    pub fn record(&mut self, generated_line: usize, source: Position) {
        self.0.push((generated_line, source));
    }

    pub fn serialize(&self) -> String {
        let mut output = String::from("rust_line\tcdelta_line\tcdelta_byte_column\n");
        for (generated_line, position) in &self.0 {
            writeln!(
                output,
                "{generated_line}\t{}\t{}",
                position.line, position.column
            )
            .unwrap();
        }
        output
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
                    self.0
                        .binary_search_by_key(&line, |(generated, _)| *generated)
                        .ok()
                        .map(|index| self.0[index].1)
                }) else {
                    return line.to_owned();
                };
                format!(
                    "{line} (C∆ source {}:{}:{})",
                    source.display(),
                    position.line,
                    position.column
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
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
}
