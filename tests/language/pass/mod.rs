use crate::support::{Case, Inputs, stderr};

fn integers(name: &str, expression: &str, expected: impl FnOnce(i64, i64) -> i64) {
    let mut inputs = Inputs::new(name);
    let a = inputs.next(-120, 120);
    let b = inputs.next(1, 25);
    let source = format!("var a: int = {a}; var b: int = {b}\nprintln({expression})\n");
    inputs.expect(&source, true, &format!("{}\n", expected(a, b)), 0);
}

#[test]
fn adds_signed_numbers() {
    integers("add", "a + b", |a, b| a + b);
}

#[test]
fn subtracts_a_negated_operand() {
    integers("sub", "a - -b", |a, b| a + b);
}

#[test]
fn multiplies_before_adding() {
    integers("mul", "a + b * a", |a, b| a + b * a);
}

#[test]
fn divides_with_truncation_toward_zero() {
    integers("div", "a / b", |a, b| a / b);
}

#[test]
fn remainder_keeps_the_dividend_sign() {
    integers("rem", "a % b", |a, b| a % b);
}

#[test]
fn groups_parenthesized_operands() {
    integers("group", "(a + b) * b", |a, b| (a + b) * b);
}

#[test]
fn accepts_static_hello_world_in_script_mode() {
    Inputs::new("hello").expect("println(\"Hello world\")\n", true, "Hello world\n", 0);
}

#[test]
fn emits_unicode_text_from_main() {
    let mut inputs = Inputs::new("main");
    let id = inputs.next(1, 99999);
    let source = format!("func main() -> void:\n\tprintln(\"C∆ {id}\")\n\treturn\n");
    inputs.expect(&source, false, &format!("C∆ {id}\n"), 0);
}

#[test]
fn prints_without_then_with_a_line_ending() {
    let mut inputs = Inputs::new("console");
    let id = inputs.next(1, 99999);
    inputs.expect(
        &format!("print(\"id=\"); println({id})\n"),
        true,
        &format!("id={id}\n"),
        0,
    );
}

#[test]
fn assigns_a_generated_value_to_mutable_storage() {
    let mut inputs = Inputs::new("assign");
    let a = inputs.next(1, 100);
    let b = inputs.next(1, 100);
    inputs.expect(
        &format!("var value: int = {a}\nvalue = {b}\nprintln(value)\n"),
        true,
        &format!("{b}\n"),
        0,
    );
}

#[test]
fn initializes_immutable_bindings() {
    let mut inputs = Inputs::new("const");
    let a = inputs.next(1, 100);
    let b = inputs.next(1, 100);
    inputs.expect(
        &format!("const first: int = {a}\nconst second: int = first * {b}\nprintln(second)\n"),
        true,
        &format!("{}\n", a * b),
        0,
    );
}

#[test]
fn chooses_the_correct_if_else_branch() {
    let mut inputs = Inputs::new("if");
    let value = inputs.next(-100, 100);
    let source = format!(
        "var value: int = {value}\nif value < 0:\n\tprintln(\"negative\")\nelse:\n\tprintln(\"nonnegative\")\n"
    );
    inputs.expect(
        &source,
        true,
        if value < 0 {
            "negative\n"
        } else {
            "nonnegative\n"
        },
        0,
    );
}

#[test]
fn chooses_the_first_matching_elif_arm() {
    let mut inputs = Inputs::new("elif");
    let value = inputs.next(1, 20);
    let source = format!(
        "var value: int = {value}\nif value < 7:\n\tprintln(1)\nelif value < 14:\n\tprintln(2)\nelse:\n\tprintln(3)\n"
    );
    inputs.expect(
        &source,
        true,
        if value < 7 {
            "1\n"
        } else if value < 14 {
            "2\n"
        } else {
            "3\n"
        },
        0,
    );
}

#[test]
fn preserves_the_outer_binding_after_shadowing() {
    let mut inputs = Inputs::new("shadow");
    let outer = inputs.next(100, 300);
    let inner = inputs.next(1, 99);
    let source = format!(
        "var value: int = {outer}\nif true:\n\tvar value: int = {inner}\n\tprintln(value)\nprintln(value)\n"
    );
    inputs.expect(&source, true, &format!("{inner}\n{outer}\n"), 0);
}

#[test]
fn sums_a_varied_range_with_a_while_loop() {
    let mut inputs = Inputs::new("while");
    let start = inputs.next(-50, 50);
    let len = inputs.next(1, 100);
    let seed_sum = inputs.next(-300, 300);
    let source = format!(
        "var i: int = {start}\nvar total: int = {seed_sum}\nwhile i < {}:\n\ttotal = total + i\n\ti = i + 1\nprintln(total)\n",
        start + len
    );
    let expected = seed_sum + (start..start + len).sum::<i64>();
    let expected = format!("{expected}\n");
    let baseline = Case::new(&source).build_and_run_at(true, "-O0");
    assert!(baseline.status.success(), "{}", stderr(&baseline));
    assert_eq!(String::from_utf8(baseline.stdout).unwrap(), expected);
    inputs.expect(&source, true, &expected, 0);
}

#[test]
fn evaluates_loop_condition_before_entering() {
    let mut inputs = Inputs::new("empty_loop");
    let value = inputs.next(1, 500);
    let source = format!(
        "var value: int = {value}\nwhile value < {value}:\n\tvalue = value + 1\nprintln(value)\n"
    );
    inputs.expect(&source, true, &format!("{value}\n"), 0);
}

#[test]
fn compares_two_independent_numeric_values() {
    let mut inputs = Inputs::new("comparisons");
    let a = inputs.next(-9, 9);
    let b = inputs.next(-9, 9);
    let source = format!("println({a} <= {b}); println({a} != {b})\n");
    inputs.expect(&source, true, &format!("{}\n{}\n", a <= b, a != b), 0);
}

#[test]
fn gives_not_and_or_their_documented_precedence() {
    let mut inputs = Inputs::new("boolean_precedence");
    let a = inputs.next(0, 1) == 1;
    let b = inputs.next(0, 1) == 1;
    let c = inputs.next(0, 1) == 1;
    let source = format!("println(not {a} and {b} or {c})\n");
    inputs.expect(&source, true, &format!("{}\n", !a && b || c), 0);
}

#[test]
fn semantically_skips_proven_short_circuit_operands() {
    let mut inputs = Inputs::new("short_circuit");
    let digit = inputs.next(1, 1000);
    let source =
        format!("println(false and not_defined_{digit}); println(true or not_defined_{digit})\n");
    inputs.expect(&source, true, "false\ntrue\n", 0);
}

#[test]
fn accepts_minimum_int_and_its_remainder_by_negative_one() {
    let mut inputs = Inputs::new("minimum");
    let shift = inputs.next(0, 12);
    let source = format!(
        "var minimum: int = -9223372036854775808\nprintln(minimum + {shift})\nprintln(minimum % -1)\n"
    );
    inputs.expect(&source, true, &format!("{}\n0\n", i64::MIN + shift), 0);
}

#[test]
fn preserves_the_programs_generated_exit_status() {
    let mut inputs = Inputs::new("status");
    let status = inputs.next(1, 255);
    let source = format!("func main() -> int:\n\treturn {status}\n");
    inputs.expect(&source, false, "", status as i32);
}

#[test]
fn accepts_complete_returns_in_both_branches() {
    let mut inputs = Inputs::new("return_paths");
    let yes = inputs.next(1, 126);
    let no = inputs.next(127, 254);
    let condition = inputs.next(0, 1) == 1;
    let source = format!(
        "func main() -> int:\n\tif {condition}:\n\t\treturn {yes}\n\telse:\n\t\treturn {no}\n"
    );
    inputs.expect(
        &source,
        false,
        "",
        if condition { yes as i32 } else { no as i32 },
    );
}

#[test]
fn supports_source_comments_and_wrapped_lines_in_strings() {
    let mut inputs = Inputs::new("comments");
    let value = inputs.next(1, 9999);
    let source = format!("/* title\n */\nprintln(\"{{{{{value}}}}}\\nline\") // ignored\n");
    inputs.expect(&source, true, &format!("{{{value}}}\nline\n"), 0);
}

#[test]
fn compares_text_by_content() {
    let mut inputs = Inputs::new("text_equal");
    let a = inputs.next(100, 500);
    let b = inputs.next(100, 500);
    let source = format!("var label: str = \"item {a}\"\nprintln(label == \"item {b}\")\n");
    inputs.expect(&source, true, &format!("{}\n", a == b), 0);
}

mod frontend;
mod scalars;

mod ranges;

mod functions;

mod packages;

mod ownership;

#[test]
fn routes_console_output_to_the_selected_stream() {
    let n = Inputs::new("console_streams").next(1, 100);
    let source = format!(
        "print(stderr, \"value=\"); println(stderr, {n}); println(stdout, {n}); print({n})\n"
    );
    let output = Case::new(&source).build_and_run(true);
    assert!(output.status.success());
    assert_eq!(output.stdout, format!("{n}\n{n}").as_bytes());
    assert_eq!(output.stderr, format!("value={n}\n").as_bytes());
}

mod collections;

mod library;

mod classes;

mod optimization;

mod stress;

mod services;

#[cfg(target_arch = "x86_64")]
mod foreign;

mod contracts;
mod nested;
mod static_classes;
