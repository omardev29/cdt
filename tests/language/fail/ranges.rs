use crate::support::{Case, Inputs, stderr};

#[test]
fn rejects_invalid_range_and_auto_types_while_checking() {
    let mut inputs = Inputs::new("range_rejected_arguments");
    let n = inputs.next(2, 40);
    for (source, message) in [
        ("auto tally\n".into(), "expected '=' and an initializer"),
        (
            format!("auto tally: int = {n}\n"),
            "use 'var' to write the type explicitly",
        ),
        (format!("auto tally = {n}\ntally = true\n"), "expected int"),
        (
            format!("auto tally = tally + {n}\n"),
            "unknown binding 'tally'",
        ),
        ("auto sequence = range()\n".into(), "at least one argument"),
        (
            format!("auto sequence = range(0, {n}, 1, 2)\n"),
            "one, two, or three",
        ),
        (format!("auto sequence = range({n}.5)\n"), "expected int"),
        (
            format!("auto sequence = range(0, {n}, 0)\n"),
            "step cannot be zero",
        ),
        (
            format!("for i: u8 in range({n}):\n\tprintln(i)\n"),
            "loop binding must be int",
        ),
        (
            format!("for i in 0..{n}:\n\tprintln(i)\n"),
            "expected a type annotation",
        ),
        (format!("for i in {n}:\n\tprintln(i)\n"), "expected Range"),
        (format!("println({n} in 0)\n"), "expected Range"),
        (format!("println(range({n})[false])\n"), "expected int"),
    ] {
        let result = Case::new(&source).cdt(&["--script", "program.cdt"]);
        assert!(!result.status.success(), "{source}");
        assert!(
            stderr(&result).contains(message),
            "{source}\n{}",
            stderr(&result)
        );
    }
}

#[test]
fn traps_invalid_range_operations_at_runtime() {
    let mut inputs = Inputs::new("range_runtime_errors");
    let n = inputs.next(2, 40);
    for (source, message) in [
        (
            format!("auto step = random(0, 0)\nauto sequence = range(0, {n}, step)\n"),
            "step cannot be zero",
        ),
        (
            format!("println(range(random({n}, {n}))[-{}])\n", n + 1),
            "range index is out of bounds",
        ),
        (
            format!("println(range(random({n}, {n})).index({n}))\n"),
            "value is not in the range",
        ),
        (
            "println(len(range(-9223372036854775808, 9223372036854775807 - random(0, 0))))\n"
                .into(),
            "range length does not fit in int",
        ),
        (
            "println(range(-9223372036854775808, 9223372036854775807 - random(0, 0)).index(0))\n"
                .into(),
            "range index does not fit in int",
        ),
    ] {
        let result = Case::new(&source).build_and_run(true);
        assert_eq!(result.status.code(), Some(1), "{source}");
        assert!(
            stderr(&result).contains(message),
            "{source}\n{}",
            stderr(&result)
        );
    }
}
