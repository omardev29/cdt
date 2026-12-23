use super::{Case, Inputs, program, stderr};
use std::process::Command;

fn check(source: &str, flag: &str, expected: &str) {
    for opt in ["-O0", "-O3"] {
        let case = Case::new(source);
        let run = case.cdt(&[flag, opt, "-R", "program.cdt"]);
        assert_eq!(
            run.status.success(),
            expected.is_empty(),
            "{source} {}",
            stderr(&run)
        );
        assert!(stderr(&run).contains(expected), "{source} {}", stderr(&run));
        assert_eq!(case.path("program.rust").exists(), expected.is_empty());
    }
}

fn faults(flag: &str) {
    let n = Inputs::new("analysis_large_loop").next(10000, 5000000);
    for (body, reason) in [
        (
            "auto z = 0\nif random():\n\tprintln(1 / z)\nelse:\n\tprintln(2 / z)",
            "divisor",
        ),
        ("auto x = random()\nprintln(10 / (x - x))", "divisor"),
        ("auto a = [0, 0]\nprintln(10 / a[0])", "divisor"),
        (
            "auto a = [1]\nif random():\n\ta.push(2)\nprintln(a[len(a)])",
            "index",
        ),
        ("auto x = random()\nprintln(10 / ((2 * x) % 2))", "divisor"),
        (
            "var x: u8 = 0\nfor i: int in 0..N:\n\tif i >= 9500:\n\t\tx += 1\nprintln(x)",
            "overflow",
        ),
        (
            "auto x = random(0, 100)\nprintln(10 / ((x & 12) & 3))",
            "divisor",
        ),
    ] {
        let source = program(&body.replace('N', &n.to_string()));
        check(&source, flag, reason);
    }
}
#[test]
fn detects_inevitable_failures() {
    faults("-fanalyze");
    check(
        &program(
            "auto i = 0\nvar x: u8 = 0\nwhile i < 2000000:\n\tif i >= 1999000:\n\t\tx += 1\n\ti += 1",
        ),
        "-fanalyze",
        "overflow",
    );
}
const PARTIAL: &str =
    "func div(x: int) -> int:\n\treturn 12 / x\nfunc main() -> void:\n\tprintln(div(2))\n";

#[test]
fn warns_with_a_replayed_witness() {
    for (option, success, witness) in [
        ("-O2", true, true),
        ("-Werror", false, true),
        ("-Wno-counterexample", true, false),
    ] {
        let run = Case::new(PARTIAL).cdt(&["-fanalyze", option, "-R", "program.cdt"]);
        assert_eq!(run.status.success(), success, "{}", stderr(&run));
        assert_eq!(stderr(&run).contains("x=0"), witness, "{}", stderr(&run));
    }
}
#[test]
fn never_falls_back_to_partial_proofs() {
    let case = Case::new(&program("println(1)"));
    let run = case.cdt(&["-fanalyze", "-fanalyze-ultra", "-R", "program.cdt"]);
    assert!(stderr(&run).contains("only one analysis level"));
    let run = Command::new(env!("CARGO_BIN_EXE_cdt"))
        .env("PATH", case.path("empty"))
        .current_dir(case.path("."))
        .args(["-fanalyze-ultra", "-R", "program.cdt"])
        .output()
        .unwrap();
    assert!(stderr(&run).contains("requires Z3"), "{}", stderr(&run));
    assert!(!case.path("program.rust").exists());
    check(
        &program("println(0.5 ** 0.3)"),
        "-fanalyze-ultra",
        "cannot prove",
    );
}
fn execute(flag: &str) {
    let case = Case::new(&program("auto a = [0,1,2]\na[0] = 4\nprintln(8/a[0])"));
    let run = case.cdt(&[flag, "-o", "run", "program.cdt"]);
    assert!(run.status.success(), "{}", stderr(&run));
    let out = Command::new(case.path("run")).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"2\n");
}
#[test]
fn preserves_updates() {
    execute("-fanalyze");
}

const ULTRA: &str = "-fanalyze-ultra";
#[test]
#[ignore = "requires Z3 4.8.12"]
fn verifies_memory_and_faults() {
    faults(ULTRA);
    execute(ULTRA);
    check(PARTIAL, ULTRA, "divisor");
}
const WALK: &str = r#"
func walk(xs: Array[int]) -> void:
	auto i = 0
	while i < len(xs):
		println(xs[i])
		i += 1
func main() -> void:
	walk([2, 3])
"#;
const COUNT: &str = r#"
@requires(n >= 0)
@ensures(result == n)
func count(n: int) -> int:
	if n == 0:
		return 0
	return count(n - 1) + 1
func main() -> void:
	println(count(10))
"#;
const DYN: &str = r#"
@requires(len(xs) > 0)
@ensures(result == xs[0])
func first(xs: Array[int]) -> int:
	return xs[0]
func main() -> void:
	println(first([1, 2]))
"#;
const SUM: &str = r#"
func sum(n: int) -> int:
	if n < 0 or n > 1000000:
		return 0
	auto total = 0
	for i: int in 0..n:
		total += i
	return total
func main() -> void:
	println(sum(100))
"#;
const INV: &str = r#"
func main() -> void:
	auto i = 0
	@invariant(i >= 0 and i <= 100)
	while i < 100:
		i += 1
	println(i)
"#;
const BADW: &str = r#"
func main() -> void:
	auto i = 0
	while i < 10000000:
		i += 0
	println(i)
"#;
const BADTERM: &str = r#"
func down(n: int) -> int:
	if n <= 0:
		return 0
	return down(n)
func main() -> void:
	println(down(12))
"#;
#[test]
#[ignore = "requires Z3 4.8.12"]
fn induction_and_contracts() {
    for src in [WALK, COUNT, DYN, SUM, INV] {
        check(src, ULTRA, "");
    }
    check(BADW, ULTRA, "termination");
    check(BADTERM, ULTRA, "decrease");
    check(&WALK.replace("i < len", "i <= len"), ULTRA, "index");
    check(
        &COUNT.replace("count(10)", "count(-1)"),
        ULTRA,
        "precondition",
    );
    check(
        &COUNT.replace("n >= 0", "n >= 0 and n < 0"),
        ULTRA,
        "inconsistent",
    );
    check(&INV.replace("i <= 100", "i < 100"), ULTRA, "invariant");
}

#[test]
fn samples_source_constants_and_keeps_safe_branches() {
    let n = Inputs::new("source_witness").next(1000, 100000);
    let src = PARTIAL.replace("12 / x", &format!("12 / (x - {n})"));
    let run = Case::new(&src).cdt(&["-fanalyze", "-R", "program.cdt"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert!(stderr(&run).contains(&format!("x={n}")), "{}", stderr(&run));
    check(
        &program("auto a = [0,1]\nif random():\n\ta[0] = 2\nelse:\n\ta[0] = 1\nprintln(10 / a[0])"),
        "-fanalyze",
        "",
    );
}

fn joint_domains(flag: &str) {
    check(
        &program(
            "auto x = random(0, 100)\nauto y = random(0, 100)\nif x + y == 53:\n\tprintln(1 / (x + y - 53))\nelse:\n\tprintln(1 / (x - x))",
        ),
        flag,
        "divisor",
    );
    check(
        &program("var d: Dictionary[int,int] = {5:4}\nd[5] -= 4\nprintln(10 / d[5])"),
        flag,
        "divisor",
    );
    check(
        &program("auto a = [1,2]\nauto i = random()\na[i] = 4\nprintln(8/a[i])"),
        flag,
        "",
    );
    check(
        "func plus(x: int) -> int:\n\treturn x + 1\nfunc main() -> void:\n\tauto a = [10, 4]\n\tprintln(8 / (plus(a[0]) - plus(a[0])))\n",
        flag,
        if flag == ULTRA { "overflow" } else { "divisor" },
    );
}
#[test]
fn relational_facts_memory_and_calls() {
    joint_domains("-fanalyze");
}
#[test]
#[ignore = "requires Z3 4.8.12"]
fn validates_relations_memory_and_every_function_domain() {
    joint_domains(ULTRA);
    check(
        "func div(x: int, y: int) -> int:\n\tif y == 0:\n\t\treturn 0\n\tif x == -9223372036854775808 and y == -1:\n\t\treturn 0\n\treturn x / y\nfunc main() -> void:\n\tprintln(div(5,2))\n",
        ULTRA,
        "",
    );
}

#[test]
#[ignore = "requires Z3 4.8.12"]
fn ieee_and_dynamic_power() {
    check(include_str!("models/fp.cdt"), ULTRA, "");
    check(&program("println(0.1 + 0.2)"), ULTRA, "");
    for (body, ok) in [
        ("println(0.5 + 0.25)", true),
        ("println(0.1 + 0.2)", false),
        ("var x: f32 = 0.5\nprintln(x * x)", true),
    ] {
        let case = Case::new(&program(body));
        let out = case.cdt(&[ULTRA, "--exact-float", "-R", "program.cdt"]);
        assert_eq!(out.status.success(), ok, "{}", stderr(&out));
        if !ok {
            assert!(stderr(&out).contains("precision"));
        }
    }
    for body in [
        "auto z = -0.0\nprintln(1.0 / z)",
        "auto z = 0.0\nprintln(z / z)",
        "auto n = 1e308\nprintln(n * n)",
    ] {
        check(&program(body), ULTRA, "non-finite");
    }
    let n = Inputs::new("pow_bound").next(3, 20);
    check(
        &program(&format!("println(2 ** random(0, {n}))")),
        ULTRA,
        "",
    );
    check(&program("println(2 ** random(0, 63))"), ULTRA, "overflow");
}

#[test]
#[ignore = "requires Z3 4.8.12"]
fn aggregates_and_control() {
    for src in [
        include_str!("models/object.cdt"),
        include_str!("models/tree.cdt"),
        include_str!("models/variant.cdt"),
        include_str!("models/mutual.cdt"),
        include_str!("models/dyn.cdt"),
        include_str!("models/thread.cdt"),
        include_str!("models/async.cdt"),
        include_str!("models/throw.cdt"),
        include_str!("models/matrix.cdt"),
        include_str!("models/checked.cdt"),
        include_str!("models/cast.cdt"),
        include_str!("models/dict.cdt"),
    ] {
        check(src, ULTRA, "");
    }
    check(
        &include_str!("models/dict.cdt").replace("d[k])", "d[k + 1])"),
        ULTRA,
        "missing dictionary",
    );
    check(
        &include_str!("models/throw.cdt").replace("fail(4)", "fail(0)"),
        ULTRA,
        "divisor",
    );
    check(
        &include_str!("models/object.cdt").replace("p.x = 2", "p.x = 0"),
        ULTRA,
        "divisor",
    );
    check(
        &include_str!("models/mutual.cdt").replace("(n - 1)", "(n)"),
        ULTRA,
        "decrease",
    );
    check(
        &include_str!("models/matrix.cdt").replace("a[1][1]", "a[random()][random(2)]"),
        ULTRA,
        "bounds",
    );
    check(
        &program(
            "auto a = [1,2]\nfor i: int in 0..2:\n\tif random():\n\t\ta[i] = 3\n\telse:\n\t\ta[i] = 4\nprintln(10 / a[1])",
        ),
        ULTRA,
        "",
    );
}

#[test]
fn translation_and_post_link() {
    let n = Inputs::new("row").next(1, 100);
    let case = Case::new(&format!(
        "func halve(n: int) -> int:\n\treturn n / 2\nfunc main() -> void:\n\tvar a: Array[Array[int]] = [[1,2],[3,{n}]]\n\tprintln(halve(a[1][1]))\n"
    ));
    let out = case.cdt(&[
        "--check-level=2",
        "--check-llvm",
        "--check-binary",
        "-O2",
        "-o",
        "run",
        "program.cdt",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stderr(&out).contains("sampled IR"));
    let out = Command::new(case.path("run")).output().unwrap();
    assert_eq!(out.stdout, format!("{}\n", n / 2).into_bytes());
}
#[test]
fn rejects_incompatible_validation_options() {
    for flags in [
        &["--check-level=0", "-R"],
        &["--check-level=4", "-R"],
        &["--check-level=2", "--check-level=3"],
        &["--check-binary", "-R"],
        &["--check-llvm", "-R"],
        &["--exact-float", "-R"],
    ] {
        let out = Case::new(&program("println(1)")).cdt(&[flags[0], flags[1], "program.cdt"]);
        assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    }
}

#[test]
#[ignore = "requires Z3 4.8.12"]
fn validates_folded_loop_against_original_ir() {
    let source = include_str!("../../verification/models/loopopt.cdt");
    let case = Case::new(source);
    let out = case.cdt(&[ULTRA, "--check-level=2", "-R", "-O3", "program.cdt"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stderr(&out).contains("sampled IR to Rust translation for accumulate"));
}

#[test]
fn no_empty_or_partial_claims() {
    let case = Case::new(&program("println(1)"));
    let out = case.cdt(&["--check-level=2", "-R", "program.cdt"]);
    assert!(!out.status.success() && stderr(&out).contains("no eligible scalar"));
    assert!(!case.path("program.rust").exists());
    let case = Case::new(
        "func show(x: int) -> void:\n\tprintln(x)\nfunc half(x: int) -> int:\n\treturn x / 2\nfunc main() -> void:\n\tshow(half(10))\n",
    );
    let out = case.cdt(&["--check-level=2", "-R", "program.cdt"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stderr(&out).contains("outside automatic scalar translation checks: show"));
}

#[test]
#[ignore = "requires Z3 4.8.12"]
fn distance_ranking_checks_all_back_edges() {
    let source = "func converge(n: int) -> int:\n\tauto i = n\n\twhile i != 0:\n\t\tif i < 0:\n\t\t\ti += 1\n\t\telse:\n\t\t\ti -= 1\n\treturn i\nfunc main() -> void:\n\tprintln(converge(-5))\n";
    check(source, ULTRA, "");
    check(&source.replace("i += 1", "i += 0"), ULTRA, "termination");
    check(
        "import std.math\nfunc main() -> void:\n\tauto i = math.clamp(random(),1,10)\n\tprintln(100 / i)\n",
        ULTRA,
        "",
    );
}
