use crate::support::{Case, Inputs, stderr};

macro_rules! differential {
    ($name:ident, $source:literal, $expected:literal) => {
        #[test]
        fn $name() {
            expect(stringify!($name), $source, $expected);
        }
    };
}

fn expect(name: &str, source: &str, expected: &str) {
    let n = Inputs::new(name).next(5, 25);
    let source = source
        .replace("$plus", &(n + 2).to_string())
        .replace("$n", &n.to_string());
    let expected = [
        ("$n", n),
        ("$one", n + 1),
        ("$plus", n + 2),
        ("$minus", n - 2),
        ("$sum", n * (n - 1) / 2),
        ("$inclusive", n * (n + 1) / 2),
        ("$triple", 3 * n * (n - 1) / 2),
        ("$five", n + 5),
        ("$linear", 2 * n + 3),
        ("$large", n + 5000),
        ("$mask", i64::from(255_u8 << (n % 4))),
    ]
    .into_iter()
    .fold(
        expected.replace("$half", &((n as f64 + 0.5) / 2.0).to_string()),
        |text, (token, value)| text.replace(token, &value.to_string()),
    );
    let case = Case::new(&source);
    let baseline = case.build_and_run_at(true, "-O0");
    let optimized = case.build_and_run_at(true, "-O2");
    assert!(baseline.status.success(), "{source}\n{}", stderr(&baseline));
    assert_eq!(baseline.stdout, expected.as_bytes(), "{source}");
    assert_eq!(
        optimized.status,
        baseline.status,
        "{source}\n{}",
        stderr(&optimized)
    );
    assert_eq!(optimized.stdout, baseline.stdout, "{source}");
    assert_eq!(optimized.stderr, baseline.stderr, "{source}");
}
differential!(
    scalar_reassignment,
    "auto value = $n\nvalue *= 2\nvalue += 3\nprintln(value)\n",
    "$linear\n"
);
differential!(
    deterministic_for_sum,
    "auto total = 0\nfor index: int in 0..$n:\n\ttotal += index\nprintln(total)\n",
    "$sum\n"
);
differential!(
    deterministic_while_sum,
    "auto total = 0\nauto index = 0\nwhile index < $n:\n\ttotal += index\n\tindex += 1\nprintln(total)\n",
    "$sum\n"
);
differential!(
    nested_bounded_loops,
    "auto total = 0\nfor i: int in 0..$n:\n\tfor j: int in 0..3:\n\t\ttotal += i\nprintln(total)\n",
    "$triple\n"
);
differential!(
    descending_range,
    "auto total = 0\nfor i in range($n, 0, -1):\n\ttotal += i\nprintln(total)\n",
    "$inclusive\n"
);
differential!(
    loop_break_and_continue,
    "auto total = 0\nfor i: int in 0..100:\n\tif i == $n:\n\t\tbreak\n\tif i == 0:\n\t\tcontinue\n\ttotal += i\nprintln(total)\n",
    "$sum\n"
);
differential!(
    known_else_scope,
    "auto total = $n\nif false:\n\ttotal = 0\nelse:\n\ttotal += 2\nprintln(total)\n",
    "$plus\n"
);
differential!(
    known_first_arm,
    "auto total = 0\nif $n > 0:\n\ttotal = $n\nelif true:\n\ttotal = 0\nprintln(total)\n",
    "$n\n"
);
differential!(
    unknown_control_does_not_assume_an_arm,
    "func update(flag: bool, n: int) -> int:\n\tauto value = n\n\tif flag:\n\t\tvalue += 2\n\telse:\n\t\tvalue -= 2\n\treturn value\nprintln(update(true, $n))\nprintln(update(false, $n))\n",
    "$plus\n$minus\n"
);
differential!(
    while_false_removes_unexecuted_effects,
    "auto total = $n\nwhile false:\n\tprintln(0)\n\ttotal -= 1\nprintln(total)\n",
    "$n\n"
);
differential!(
    zero_iteration_keeps_previous_value,
    "auto total = $n\nfor index: int in 8..2:\n\ttotal += index\nprintln(total)\n",
    "$n\n"
);
differential!(
    loop_with_output_is_retained,
    "auto counter = $n\nwhile counter < $plus:\n\tprintln(counter)\n\tcounter += 1\nprintln(counter)\n",
    "$n\n$one\n$plus\n"
);
differential!(
    argument_evaluation_order,
    "func report(n: int) -> int:\n\tprintln(n)\n\treturn n\nfunc difference(a: int, b: int) -> int:\n\treturn a - b\nprintln(difference(b: report($n), a: report($plus)))\n",
    "$n\n$plus\n2\n"
);
differential!(
    caught_typed_errors_remain_observable,
    "func failure(n: int) -> void:\n\tthrow n\ntry:\n\tfailure($n)\n\tprintln(0)\ncatch n: int:\n\tprintln(n)\n",
    "$n\n"
);
differential!(
    fixed_array_range_analysis,
    "var values: [int; 3] = [$n, 2, 3]\nauto total = 0\nfor i: int in 0..3:\n\ttotal += values[i]\nprintln(total)\n",
    "$five\n"
);
differential!(
    fixed_array_literal_index,
    "var values: [int; 2] = [2, $n]\nauto index = 1\nprintln(values[index])\n",
    "$n\n"
);
differential!(
    loop_budget_falls_back_to_runtime,
    "auto total = $n\nfor index: int in 0..5000:\n\ttotal += 1\nprintln(total)\n",
    "$large\n"
);
differential!(
    floating_operations_keep_runtime_semantics,
    "var a: float = $n.5\nvar divisor: float = 2.0\nprintln(a / divisor)\n",
    "$half\n"
);
differential!(
    checked_shift_preserves_fixed_width,
    "var mask: u8 = 255\nauto count = $n\nprintln(mask << (count % 4))\n",
    "$mask\n"
);
differential!(
    immutable_and_mutable_storage_can_coexist,
    "auto before = $n\nauto text = String(\"stable\")\nauto view = text.view()\nprintln(before + 2)\nprintln(view)\n",
    "$plus\nstable\n"
);
