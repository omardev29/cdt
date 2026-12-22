use crate::support::{Case, Inputs, stderr};

fn program(body: &str) -> String {
    if body.starts_with("func ") || body.starts_with("import ") {
        body.to_owned() + "\n"
    } else {
        format!("func main() -> void:\n\t{}\n", body.replace('\n', "\n\t"))
    }
}
fn reject(source: &str, reason: &str) {
    let case = Case::new(&program(source));
    for level in ["-O0", "-O3"] {
        let run = case.cdt(&["-w", level, "-R", "program.cdt"]);
        assert_eq!(run.status.code(), Some(1), "{source} {}", stderr(&run));
        assert!(stderr(&run).contains(reason), "{source} {}", stderr(&run));
        assert!(!case.path("program.rust").exists());
    }
}

#[test]
fn rejects_known_invalid_arithmetic_before_emission() {
    let n = Inputs::new("static_arithmetic").next(2, 30);
    for (body, message) in [
        ("auto z = N - N\nprintln(N / z)", "integer divisor is zero"),
        ("auto z = 0\nprintln(N % z)", "integer divisor is zero"),
        (
            "auto x = 9223372036854775807\nprintln(x)\nx += N",
            "integer overflow",
        ),
        (
            "auto distance = 64 + N\nprintln(1 << distance)",
            "shift distance",
        ),
        (
            "auto exponent = -N\nprintln(2 ** exponent)",
            "power exponent",
        ),
        (
            "auto step = N - N\nfor i: int in range(0,N,step):\n\tprintln(i)",
            "step cannot be zero",
        ),
        (
            "import std.math\nfunc main() -> void:\n\tprintln(math.clamp(1,N,0))",
            "invalid clamp bounds",
        ),
        (
            "func main() -> int:\n\tauto code = 255 + N\n\treturn code",
            "exit status",
        ),
        (
            "println(len(range(-9223372036854775808, N)))",
            "range length",
        ),
    ] {
        reject(&body.replace('N', &n.to_string()), message);
    }
}

#[test]
fn checks_collections_and_updates_length_and_key_facts() {
    let n = Inputs::new("static_bounds").next(3, 30);
    for (body, message) in [
        ("var a: [int; 2] = [1,2]\na[N] = 4", "out of bounds"),
        ("auto a = [1,2]\nprintln(a[-N])", "out of bounds"),
        ("println(range(N)[N])", "out of bounds"),
        ("auto a = [1,2]\na.reserve(-N)", "capacity"),
        (
            "auto a = [N]\na.push(2)\nprintln(a[len(a)])",
            "out of bounds",
        ),
        (
            "auto a = [N]\nauto view = a.view()\nprintln(view[1])",
            "out of bounds",
        ),
        (
            "var d: Dictionary[int,int] = {N:2}\nprintln(d[N+1])",
            "key does not exist",
        ),
        (
            "var d: Dictionary[int,int] = {}\nd[N] += 1",
            "key does not exist",
        ),
        (
            "var d: Dictionary[int,int] = {N:2}\nd.remove(N)\nprintln(d[N])",
            "key does not exist",
        ),
        (
            "auto a = [1,2]\nfor i: int in 0..N:\n\tprintln(a[i])",
            "out of bounds",
        ),
    ] {
        reject(&body.replace('N', &n.to_string()), message);
    }
}

#[test]
fn checks_paths_loops_and_known_calls() {
    let n = Inputs::new("static_paths").next(6, 40);
    for (body, message) in [
        (
            "var x: u8 = 250\nfor i: int in 0..N:\n\tx += 1",
            "integer overflow",
        ),
        (
            "var x: i8 = 120\nauto i = 0\nwhile i < N:\n\tx += 2\n\ti += 1",
            "integer overflow",
        ),
        (
            "func inc(x: u8) -> u8:\n\treturn x + 1\nfunc main() -> void:\n\tprintln(inc(255))",
            "integer overflow",
        ),
        (
            "auto z = N\nif random():\n\tz = 0\nelse:\n\tz = 0\nprintln(N / z)",
            "integer divisor is zero",
        ),
        (
            "func f(x: u8) -> u8:\n\tif x >= 254:\n\t\treturn x + 2\n\treturn x\nfunc main() -> void:\n\tprintln(f(254))",
            "integer overflow",
        ),
    ] {
        reject(&body.replace('N', &n.to_string()), message);
    }
}

#[test]
fn wall_covers_logic_and_dataflow() {
    for (body, kind) in [
        ("auto forgot = 2", "unused-variable"),
        (
            "func helper(x: int) -> int:\n\treturn 1\nfunc main() -> void:\n\tprintln(helper(3))",
            "unused-parameter",
        ),
        (
            "func helper() -> int:\n\treturn 1\nfunc main() -> void:\n\treturn",
            "unused-function",
        ),
        ("input(\"?\", int)", "unused-result"),
        (
            "auto n = 1\nif random():\n\tauto n = 2\n\tprintln(n)\nprintln(n)",
            "shadow",
        ),
        ("return\nprintln(1)", "unreachable-code"),
        ("if 1:\n\treturn", "constant-condition"),
        ("auto n = 1\nn = n", "self-assignment"),
        (
            "func f(x: int) -> bool:\n\treturn x < 1 and x > 2\nfunc main() -> void:\n\tprintln(f(1))",
            "redundant-comparison",
        ),
        ("for i: int in 4..1:\n\tprintln(i)", "empty-loop"),
        (
            "var d: Dictionary[int,int] = {1:2,1:3}\nprintln(d[1])",
            "duplicate-key",
        ),
        (
            "func f(x: int) -> int:\n\treturn f(x)\nfunc main() -> void:\n\tprintln(f(1))",
            "infinite-recursion",
        ),
        (
            "func f(x: int) -> int:\n\tif x == 0:\n\t\treturn 1 / x\n\treturn x\nfunc main() -> void:\n\tprintln(f(2))",
            "conditional-fault",
        ),
    ] {
        let case = Case::new(&program(body));
        let out = case.cdt(&["-Wall", "-R", "program.cdt"]);
        assert!(
            out.status.success() && stderr(&out).contains(&format!("warning[{kind}]")),
            "{body} {}",
            stderr(&out)
        );
    }
}

#[test]
fn warnings_have_independent_severity_and_never_hide_errors() {
    for (flags, success, warn) in [
        (vec![], true, false),
        (vec!["-Wall", "-Werror"], false, false),
        (vec!["-Wall", "-Wno-unused-variable"], true, false),
        (vec!["-Werror=unused-variable"], false, false),
        (
            vec!["-Wall", "-Werror", "-Wno-error=unused-variable"],
            true,
            true,
        ),
        (vec!["-Wunused-variable"], true, true),
        (vec!["-Wall", "-w"], true, false),
    ] {
        let case = Case::new(&program("auto x = 3"));
        let args = [flags, vec!["-R", "program.cdt"]].concat();
        let out = case.cdt(&args);
        assert_eq!(out.status.success(), success, "{args:?} {}", stderr(&out));
        assert_eq!(stderr(&out).contains("warning[unused-variable]"), warn);
        assert_eq!(case.path("program.rust").exists(), success);
    }
    let case = Case::new(&program("convert(300, u8)"));
    let out = case.cdt(&["-Wextra", "-R", "program.cdt"]);
    assert!(
        stderr(&out).contains("warning[invalid-conversion]"),
        "{}",
        stderr(&out)
    );
    for flag in ["--check", "-Wmade-up"] {
        assert_eq!(case.cdt(&[flag, "program.cdt"]).status.code(), Some(2));
    }
}

#[test]
fn safe_paths_and_mutations_are_accepted() {
    for body in [
        "auto a = [1]\na.push(2)\nprintln(a[1])",
        "auto a = [1]\nif false:\n\tprintln(a[1])\nprintln(false and a[1])",
        "var d: Dictionary[int,int] = {}\nd[1] = 2\nprintln(d[1])",
        "auto a = [1]\nauto maybe = a.get(1)",
        "println(range(10)[-1])",
        "auto z = 0\nif random():\n\tz = 1\nif z:\n\tprintln(1 / z)",
        "for i: int in 0..100000000:\n\tif i == 2:\n\t\tbreak\n\tprintln(i)",
        "func push(xs: Array[int]) -> void:\n\txs.push(3)\nfunc main() -> void:\n\tauto xs = [1]\n\tpush(xs)\n\tprintln(xs[1])",
    ] {
        let case = Case::new(&program(body));
        let out = case.cdt(&["-R", "program.cdt"]);
        assert!(out.status.success(), "{body}: {}", stderr(&out));
    }
}

#[test]
fn extra_flags_and_warnings_as_errors_have_precise_scope() {
    for (body, kind) in [
        (
            "func f(x: u8) -> u8:\n\treturn x + 1\nfunc main() -> void:\n\tprintln(f(10))",
            "possible-overflow",
        ),
        (
            "func f(x: int) -> int:\n\tauto xs = [1,2]\n\treturn xs[x]\nfunc main() -> void:\n\tprintln(f(0))",
            "possible-bounds",
        ),
        ("println(1.0 == 1.0)", "float-equal"),
        ("auto x = convert(-1, u8)", "invalid-conversion"),
    ] {
        let case = Case::new(&program(body));
        let out = case.cdt(&["-Wextra", "-Werror", "program.cdt"]);
        assert!(
            stderr(&out).contains(&format!("error: [{kind}]")),
            "{body} {}",
            stderr(&out)
        );
        assert!(!case.path("program").exists());
    }
}

#[test]
fn avoids_diagnostics_for_safe_paths_and_folded_reads() {
    for body in [
        "const count: int = 5\nprintln(count)",
        "func inc(x: u8) -> u8:\n\tif x < 255:\n\t\treturn x + 1\n\treturn x\nfunc main() -> void:\n\tprintln(inc(10))",
        "func f(x: int) -> bool:\n\treturn x != 0 and 1 / x > 2\nfunc main() -> void:\n\tprintln(f(0))",
        "func f(x: float) -> bool:\n\treturn not x\nfunc main() -> void:\n\tprintln(f(-1.0))",
        "auto n = 0\nfor i: int in 0..50000:\n\tn += 1\nprintln(n)",
    ] {
        let case = Case::new(&program(body));
        let out = case.cdt(&["-Wall", "-Wextra", "-Werror", "-R", "program.cdt"]);
        assert!(out.status.success(), "{body} {}", stderr(&out));
    }
}
mod deep;
