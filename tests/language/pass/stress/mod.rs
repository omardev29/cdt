use std::fmt::Write as _;

use crate::support::{Case, Inputs, stderr};

fn line(source: &mut String, depth: usize, code: impl std::fmt::Display) {
    writeln!(source, "{}{code}", "\t".repeat(depth)).unwrap();
}

fn differential(source: &str, expected: &str) {
    let case = Case::new(source);
    for profile in ["-O0", "-O3"] {
        let output = case.build_and_run_at(false, profile);
        assert!(
            output.status.success(),
            "{profile}\n{source}\n{}",
            stderr(&output)
        );
        assert_eq!(output.stdout, expected.as_bytes(), "{profile}\n{source}");
        assert!(output.stderr.is_empty(), "{}", stderr(&output));
    }
}

#[test]
fn varies_deep_boolean_and_arithmetic_if_trees() {
    let mut draw = Inputs::new("deep_if_trees");
    let depth = draw.next(12, 38) as usize;
    let input = draw.next(4, 17);
    let mut source = String::new();
    line(&mut source, 0, "func calculate(input_value: int) -> int:");
    line(&mut source, 1, "auto total = 0");
    let mut expected = 0;
    for block in 0..6 {
        let mut active = true;
        for level in 0..depth {
            let cutoff = if block % 2 == 0 {
                input + draw.next(1, 4)
            } else {
                draw.next(3, 21)
            };
            let condition = match draw.next(0, 2) {
                0 => format!("input_value < {cutoff}"),
                1 => format!("input_value < {cutoff} and not false"),
                _ => format!("false or (input_value - {cutoff} < 0 and true)"),
            };
            line(&mut source, level + 1, format_args!("if {condition}:"));
            let step = draw.next(1, 9);
            line(&mut source, level + 2, format_args!("total += {step}"));
            active &= input < cutoff;
            if active {
                expected += step;
            }
        }
    }
    line(&mut source, 1, "return total");
    line(&mut source, 0, "func main() -> void:");
    line(&mut source, 1, format_args!("println(calculate({input}))"));
    differential(&source, &format!("{expected}\n"));
}

struct Generator {
    draw: Inputs,
    source: String,
    serial: usize,
}

impl Generator {
    fn emit(&mut self, depth: usize, code: impl std::fmt::Display) {
        line(&mut self.source, depth, code);
    }

    fn region(&mut self, indent: usize, depth: usize, selector: i64) -> i64 {
        if depth == 0 {
            let amount = self.draw.next(1, 13);
            self.emit(indent, format_args!("total += {amount}"));
            return amount;
        }
        let number = self.serial;
        self.serial += 1;
        match self.draw.next(0, 3) {
            0 => {
                let cutoff = self.draw.next(2, 9);
                self.emit(
                    indent,
                    format_args!("if selector >= {cutoff} and not false:"),
                );
                let success = self.region(indent + 1, depth - 1, selector);
                let fallback = self.draw.next(0, 7);
                self.emit(indent, "else:");
                self.emit(indent + 1, format_args!("total += {fallback}"));
                if selector >= cutoff {
                    success
                } else {
                    fallback
                }
            }
            1 => {
                let bound = self.draw.next(1, 3);
                self.emit(indent, format_args!("for i{number}: int in 0..{bound}:"));
                bound * self.region(indent + 1, depth - 1, selector)
            }
            2 => {
                let bound = self.draw.next(1, 3);
                self.emit(indent, format_args!("auto cursor{number} = 0"));
                self.emit(indent, format_args!("while cursor{number} < {bound}:"));
                self.emit(indent + 1, format_args!("cursor{number} += 1"));
                bound * self.region(indent + 1, depth - 1, selector)
            }
            _ => {
                let remainder = self.draw.next(0, 2);
                self.emit(indent, "match selector % 3:");
                self.emit(indent + 1, format_args!("case {remainder}:"));
                let matched = self.region(indent + 2, depth - 1, selector);
                let fallback = self.draw.next(0, 7);
                self.emit(indent + 1, "case _:");
                self.emit(indent + 2, format_args!("total += {fallback}"));
                if selector % 3 == remainder {
                    matched
                } else {
                    fallback
                }
            }
        }
    }
}

#[test]
fn generates_hundreds_of_lines_of_nested_mixed_control_flow() {
    let mut generator = Generator {
        draw: Inputs::new("large_mixed_program"),
        source: String::new(),
        serial: 0,
    };
    let selector = generator.draw.next(3, 11);
    let regions = generator.draw.next(42, 55);
    generator.emit(0, "func exercise(selector: int) -> void:");
    generator.emit(1, "auto total = 0");
    let mut expected = String::new();
    let mut running = 0;
    for _ in 0..regions {
        let depth = generator.draw.next(4, 8) as usize;
        running += generator.region(1, depth, selector);
        generator.emit(1, "println(total)");
        writeln!(expected, "{running}").unwrap();
    }
    generator.emit(0, "func main() -> void:");
    generator.emit(1, format_args!("exercise({selector})"));
    assert!(generator.source.lines().count() > 200);
    differential(&generator.source, &expected);
}

#[test]
fn varies_break_continue_and_match_inside_nested_loops() {
    let mut draw = Inputs::new("mixed_loop_exits");
    let outer = draw.next(4, 13);
    let inner = draw.next(5, 21);
    let boundary = draw.next(2, inner - 1);
    let increment = draw.next(1, 13);
    let mut expected = 0;
    for row in 0..outer {
        let mut column = 0;
        while column < inner {
            column += 1;
            match (row + column) % 3 {
                0 => continue,
                1 if column > boundary => break,
                1 => expected += increment,
                _ => expected += column,
            }
        }
    }
    let source = format!(
        "func main() -> void:\n\tauto total = 0\n\tfor row: int in 0..{outer}:\n\t\tauto column = 0\n\t\twhile column < {inner}:\n\t\t\tcolumn += 1\n\t\t\tmatch (row + column) % 3:\n\t\t\t\tcase 0:\n\t\t\t\t\tcontinue\n\t\t\t\tcase 1:\n\t\t\t\t\tif column > {boundary}:\n\t\t\t\t\t\tbreak\n\t\t\t\t\ttotal += {increment}\n\t\t\t\tcase _:\n\t\t\t\t\ttotal += column\n\tprintln(total)\n"
    );
    differential(&source, &format!("{expected}\n"));
}
