use crate::support::{Case, Inputs, stderr};
use std::process::Command;

fn run(case: &Case) -> std::process::Output {
    let build = case.cdt(&["--contracts", "--release", "program.cdt", "-o", "program"]);
    assert!(build.status.success(), "{}", stderr(&build));
    Command::new(case.path("program"))
        .current_dir(case.path(""))
        .output()
        .unwrap()
}

macro_rules! contract {
    ($name:ident, $source:literal, $expected:expr) => {
        #[test]
        fn $name() {
            let n = Inputs::new(stringify!($name)).next(2, 20);
            let output = run(&Case::new(&$source.replace("$n", &n.to_string())));
            assert!(output.status.success(), "{}", stderr(&output));
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                format!("{}\n", $expected(n))
            );
        }
    };
}

contract!(
    accepts_a_true_precondition,
    "@requires(n > 0)\nfunc valid(n: int) -> int:\n\treturn n\nfunc main() -> void:\n\tprintln(valid($n))\n",
    |n| n
);
contract!(
    accepts_a_true_postcondition,
    "@ensures(result >= n)\nfunc inc(n: int) -> int:\n\treturn n + 1\nfunc main() -> void:\n\tprintln(inc($n))\n",
    |n| n + 1
);
contract!(
    checks_multiple_contracts,
    "@requires(n > 0)\n@requires(n < 100)\n@ensures(result > n)\n@ensures(result < 101)\nfunc inc(n: int) -> int:\n\treturn n + 1\nfunc main() -> void:\n\tprintln(inc($n))\n",
    |n| n + 1
);
contract!(
    checks_boolean_results,
    "@ensures(result == not initial)\nfunc toggle(initial: bool) -> bool:\n\treturn not initial\nfunc main() -> void:\n\tprintln(toggle($n < 0))\n",
    |_| true
);
contract!(
    handles_an_early_return,
    "@ensures(result >= 0)\nfunc magnitude(n: int) -> int:\n\tif n < 0:\n\t\treturn -n\n\treturn n\nfunc main() -> void:\n\tprintln(magnitude(-$n))\n",
    |n| n
);
contract!(
    uses_the_parameter_even_when_locally_shadowed,
    "@ensures(result > n)\nfunc f(n: int) -> int:\n\tif n > 0:\n\t\tvar n: int = 1000\n\t\treturn $n + 1\n\treturn 0\nfunc main() -> void:\n\tprintln(f($n))\n",
    |n| n + 1
);
contract!(
    leaves_typed_errors_on_their_own_path,
    "@ensures(false)\nfunc f(n: int) -> int:\n\tthrow n\nfunc main() -> void:\n\ttry:\n\t\tprintln(f($n))\n\tcatch code: int:\n\t\tprintln(code)\n",
    |n| n
);
contract!(
    checks_void_fallthrough,
    "@ensures(n > 0)\nfunc show(n: int) -> void:\n\tprintln(n)\nfunc main() -> void:\n\tshow($n)\n",
    |n| n
);
