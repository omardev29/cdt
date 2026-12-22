use crate::support::{Case, Inputs, stderr};

macro_rules! nested {
    ($name:ident, $source:literal, $expected:expr) => {
        #[test]
        fn $name() {
            let n = Inputs::new(stringify!($name)).next(2, 20);
            let source = $source.replace("$n", &n.to_string());
            let expected = $expected(n).to_string();
            let output = Case::new(&source).build_and_run(false);
            assert!(output.status.success(), "{}", stderr(&output));
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                format!("{expected}\n")
            );
        }
    };
}

nested!(
    calls_local_function,
    "func main() -> void:\n\tfunc twice(x: int) -> int:\n\t\treturn x * 2\n\tprintln(twice($n))\n",
    |n| n * 2
);
nested!(
    reads_enclosing_parameter,
    "func outside(n: int) -> int:\n\tfunc inside() -> int:\n\t\treturn n + 1\n\treturn inside()\nfunc main() -> void:\n\tprintln(outside($n))\n",
    |n| n + 1
);
nested!(
    captures_the_current_value_at_each_call,
    "func main() -> void:\n\tauto n = $n\n\tfunc read() -> int:\n\t\treturn n\n\tn += 1\n\tprintln(read())\n",
    |n| n + 1
);
nested!(
    recurses_with_a_mutable_capture,
    "func main() -> void:\n\tauto n = 0\n\tfunc sum(left: int) -> void:\n\t\tif left > 0:\n\t\t\tn += left\n\t\t\tsum(left - 1)\n\tsum($n)\n\tprintln(n)\n",
    |n| n * (n + 1) / 2
);
nested!(
    forwards_captures_to_a_visible_sibling,
    "func main() -> void:\n\tauto n = $n\n\tfunc bump() -> void:\n\t\tn += 2\n\tfunc call() -> void:\n\t\tbump()\n\tcall()\n\tprintln(n)\n",
    |n| n + 2
);
nested!(
    reads_a_capture_across_two_levels,
    "func main() -> void:\n\tauto n = $n\n\tfunc outer(x: int) -> int:\n\t\tfunc inner() -> int:\n\t\t\treturn x + n\n\t\treturn inner()\n\tprintln(outer(3))\n",
    |n| n + 3
);
nested!(
    shadows_a_module_function_locally,
    "func step(x: int) -> int:\n\treturn x * 10\nfunc main() -> void:\n\tfunc step(x: int) -> int:\n\t\treturn x + 1\n\tprintln(step($n))\n",
    |n| n + 1
);
nested!(
    uses_named_arguments_and_a_default,
    "func main() -> void:\n\tfunc combine(a: int, b: int = 2) -> int:\n\t\treturn a * b\n\tprintln(combine(a: $n))\n",
    |n| n * 2
);
nested!(
    updates_owned_text_through_a_capture,
    "func main() -> void:\n\tvar message: String = \"$n\"\n\tfunc decorate() -> void:\n\t\tmessage.append(\"!\")\n\tdecorate()\n\tprintln(message)\n",
    |n| format!("{n}!")
);
nested!(
    captures_a_per_iteration_binding,
    "func main() -> void:\n\tauto total = 0\n\tfor i: int in 0..$n:\n\t\tfunc add() -> void:\n\t\t\ttotal += i\n\t\tadd()\n\tprintln(total)\n",
    |n| n * (n - 1) / 2
);
nested!(
    propagates_typed_errors,
    "func main() -> void:\n\tfunc fail() -> void:\n\t\tthrow $n\n\ttry:\n\t\tfail()\n\tcatch code: int:\n\t\tprintln(code)\n",
    |n| n
);

#[test]
fn captured_assignment_has_the_same_observable_effect_at_o0_and_o3() {
    let n =
        Inputs::new("captured_assignment_has_the_same_observable_effect_at_o0_and_o3").next(2, 20);
    let source = format!(
        "func main() -> void:\n\tauto n = {n}\n\tfunc set() -> void:\n\t\tn = 42\n\tset()\n\tprintln(n)\n"
    );
    for level in ["-O0", "-O3"] {
        let output = Case::new(&source).build_and_run_at(false, level);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(output.stdout, b"42\n");
    }
}
