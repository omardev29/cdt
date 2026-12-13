use crate::support::{Case, Inputs, stderr};

#[test]
fn rejects_invalid_callable_signatures_arguments_and_matches() {
    let n = Inputs::new("function_diagnostics").next(2, 20);
    for (source, expected) in [
        (
            "func same(x: int) -> void:\n\treturn\nfunc same(y: int) -> int:\n\treturn y\n".into(),
            "duplicate overload",
        ),
        (
            "func value(x: int, x: int) -> int:\n\treturn x\n".into(),
            "duplicate parameter",
        ),
        (
            "func value(x: int) -> int:\n\tprintln(x)\n".into(),
            "can finish without returning",
        ),
        (
            "func value(x: int = 1, y: int) -> void:\n\treturn\n".into(),
            "required parameters precede",
        ),
        (
            "func value(...x: int, y: int) -> void:\n\treturn\n".into(),
            "variadic parameter must be last",
        ),
        (
            format!("func f(x: int, y: int) -> int:\n\treturn x\nprintln(f(x: {n}, 3))\n"),
            "positional arguments precede",
        ),
        (
            format!("func f(x: int, y: int) -> int:\n\treturn x\nprintln(f(x: {n}, x: 3))\n"),
            "already received an argument",
        ),
        (
            format!(
                "func f(x: u8) -> int:\n\treturn 1\nfunc f(x: u16) -> int:\n\treturn 2\nprintln(f({n}))\n"
            ),
            "ambiguous call",
        ),
        (
            format!(
                "auto x = Some({n})\nmatch x:\n\tcase Some(y: int) if y > 0:\n\t\tprintln(y)\n\tcase None:\n\t\tprintln(0)\n"
            ),
            "match is not exhaustive",
        ),
        (
            "try:\n\tthrow true\ncatch x:\n\tprintln(x)\ncatch same: int:\n\tprintln(same)\n"
                .into(),
            "unreachable catch",
        ),
    ] {
        let result = Case::new(&source).cdt(&["--script", "--check", "program.cdt"]);
        assert!(!result.status.success(), "{source}");
        assert!(
            stderr(&result).contains(expected),
            "{source}\n{}",
            stderr(&result)
        );
    }
}
