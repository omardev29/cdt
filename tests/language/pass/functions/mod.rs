use crate::support::Inputs;

fn sample(test: &str, body: impl FnOnce(i64) -> (String, String)) {
    let mut inputs = Inputs::new(test);
    let value = inputs.next(4, 18);
    let (source, output) = body(value);
    inputs.expect(&source, true, &format!("{output}\n"), 0);
}

#[test]
fn calls_a_function_declared_later() {
    sample("function_forward", |n| {
        (
            format!("println(double({n}))\nfunc double(n: int) -> int:\n\treturn n * 2\n"),
            (2 * n).to_string(),
        )
    });
}

#[test]
fn calls_functions_from_statement_position() {
    sample("function_statement", |n| {
        (
            format!("func show(n: int) -> void:\n\tprintln(n)\nshow({n})\n"),
            n.to_string(),
        )
    });
}

#[test]
fn supports_recursive_functions() {
    sample("function_recursion", |n| {
        (
            format!(
                "func sum(n: int) -> int:\n\tif n == 0:\n\t\treturn 0\n\treturn n + sum(n - 1)\nprintln(sum({n}))\n"
            ),
            (n * (n + 1) / 2).to_string(),
        )
    });
}

#[test]
fn supports_mutual_recursion() {
    sample("mutual_recursion", |n| {
        (
            format!(
                "func even(n: int) -> bool:\n\treturn true if n == 0 else odd(n - 1)\nfunc odd(n: int) -> bool:\n\treturn false if n == 0 else even(n - 1)\nprintln(even({n}))\n"
            ),
            (n % 2 == 0).to_string(),
        )
    });
}

#[test]
fn selects_overloads_by_literal_default_type() {
    sample("overload_numbers", |n| {
        (
            format!(
                "func choose(x: u8) -> int:\n\treturn 1\nfunc choose(x: int) -> int:\n\treturn 2\nprintln(choose({n}))\n"
            ),
            "2".into(),
        )
    });
}

#[test]
fn preserves_the_type_of_nonliteral_arguments() {
    sample("overload_typed", |n| {
        (
            format!(
                "func choose(x: u8) -> int:\n\treturn 1\nfunc choose(x: int) -> int:\n\treturn 2\nvar small: u8 = {n}\nprintln(choose(small))\n"
            ),
            "1".into(),
        )
    });
}

#[test]
fn applies_default_arguments() {
    sample("function_default", |n| {
        (
            format!(
                "func scale(x: int, factor: int = 2 ** 3) -> int:\n\treturn x * factor\nprintln(scale({n}))\n"
            ),
            (8 * n).to_string(),
        )
    });
}

#[test]
fn places_named_arguments_after_evaluating_in_written_order() {
    sample("function_named", |n| {
        (
            format!(
                "func observed(n: int) -> int:\n\tprintln(n)\n\treturn n\nfunc sub(a: int, b: int) -> int:\n\treturn a - b\nprintln(sub(b: observed({n}), a: observed({})))\n",
                n + 1
            ),
            format!("{n}\n{}\n1", n + 1),
        )
    });
}

#[test]
fn prefers_fixed_arity() {
    sample("fixed_arity", |n| {
        (
            format!(
                "func choose(...values: int) -> int:\n\treturn 1\nfunc choose(x: int, y: int = 1) -> int:\n\treturn x + y\nprintln(choose({n}))\n"
            ),
            (n + 1).to_string(),
        )
    });
}

#[test]
fn evaluates_homogeneous_variadics_as_a_borrowed_slice() {
    sample("variadic_sum", |n| {
        (
            format!(
                "func sum(...values: int) -> int:\n\tauto total = 0\n\tfor x: int in values:\n\t\ttotal += x\n\treturn total\nprintln(sum({n}, 3, 5))\n"
            ),
            (n + 8).to_string(),
        )
    });
}

#[test]
fn accepts_an_empty_variadic_tail() {
    sample("variadic_empty", |n| {
        (
            format!(
                "func size(start: int, ...values: int) -> int:\n\treturn start + len(values)\nprintln(size({n}))\n"
            ),
            n.to_string(),
        )
    });
}

#[test]
fn constructs_and_matches_an_option() {
    sample("option_value", |n| {
        (
            format!(
                "func maybe(value: int) -> Option[int]:\n\treturn Some(value)\nmatch maybe({n}):\n\tcase Some(x: int):\n\t\tprintln(x)\n\tcase None:\n\t\tprintln(0)\n"
            ),
            n.to_string(),
        )
    });
}

#[test]
fn guards_leave_the_original_payload_for_later_cases() {
    sample("match_guard", |n| {
        (
            format!(
                "var value: Option[int] = Some({n})\nmatch value:\n\tcase Some(x: int) if x < 0:\n\t\tprintln(-1)\n\tcase Some(x: int):\n\t\tprintln(x)\n\tcase None:\n\t\tprintln(0)\n"
            ),
            n.to_string(),
        )
    });
}

#[test]
fn typed_propagation_is_independent_of_result_data() {
    sample("typed_propagation", |n| {
        (
            format!(
                "func fail(x: int) -> Result[int, int]:\n\treturn Err(x)\nfunc pass(x: int) -> int:\n\treturn fail(x)?\ntry:\n\tprintln(pass({n}))\ncatch x: int:\n\tprintln(x)\n"
            ),
            n.to_string(),
        )
    });
}

#[test]
fn throws_through_a_recursive_call_to_a_typed_catch() {
    sample("throw_recursion", |n| {
        (
            format!(
                "func fail(x: int) -> void:\n\tif x == 0:\n\t\tthrow \"done\"\n\tfail(x - 1)\ntry:\n\tfail({n})\ncatch number: int:\n\tprintln(number)\ncatch message: str:\n\tprintln(message)\n"
            ),
            "done".into(),
        )
    });
}

#[test]
fn catches_unmatched_errors_in_outer_scope() {
    sample("catch_outer", |n| {
        (
            format!(
                "try:\n\ttry:\n\t\tthrow {n}\n\tcatch flag: bool:\n\t\tprintln(flag)\ncatch error:\n\tprintln(error)\n"
            ),
            n.to_string(),
        )
    });
}

#[test]
fn supports_loop_control_from_a_try_block() {
    sample("catch_loop_control", |n| {
        (
            format!(
                "auto result = 0\nfor i: int in 0..{n}:\n\ttry:\n\t\tif i == 2:\n\t\t\tbreak\n\t\tresult += i\n\tcatch error:\n\t\tprintln(error)\nprintln(result)\n"
            ),
            "1".into(),
        )
    });
}

#[test]
fn matches_numeric_literals_and_bare_none() {
    sample("literal_patterns", |n| {
        let source = format!(
            "var empty: Option[int] = None\nmatch empty:\n\tcase Some(_):\n\t\tprintln(0)\n\tcase None:\n\t\tmatch -{n}:\n\t\t\tcase -{n}:\n\t\t\t\tmatch {n}.5:\n\t\t\t\t\tcase {n}.5:\n\t\t\t\t\t\tprintln({n})\n\t\t\t\t\tcase _:\n\t\t\t\t\t\tprintln(0)\n\t\t\tcase _:\n\t\t\t\tprintln(0)\n"
        );
        (source, n.to_string())
    });
}
