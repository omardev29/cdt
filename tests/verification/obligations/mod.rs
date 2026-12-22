use super::{CONTRACT, Case, Command, report, stderr};
use crate::support::Inputs;

fn run(source: &str, level: &str, expected: &str, failure: Option<&str>) {
    let case = Case::new(source);
    let result = case.cdt(&["--contracts", level, "program.cdt", "-o", "run"]);
    assert!(result.status.success(), "{}", stderr(&result));
    let output = Command::new(case.path("run")).output().unwrap();
    assert_eq!(
        output.status.success(),
        failure.is_none(),
        "{}",
        stderr(&output)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    if let Some(message) = failure {
        assert!(stderr(&output).contains(message), "{}", stderr(&output));
    }
}

#[test]
fn postconditions_keep_the_original_array_class_and_unicode_string() {
    let n = Inputs::new("aggregate_snapshot").next(12, 56);
    let program = include_str!("snapshots.cdt").replace("[2,3]", &format!("[{n},3]"));
    run(&program, "-O3", &format!("{n}\n1\n1\n"), None);
}

#[test]
fn postconditions_can_inspect_returned_values_and_fixed_arrays() {
    let source = "class Entry:\n\tvar flag: bool = true\n@ensures(result.flag)\nfunc entry() -> Entry:\n\treturn Entry.new()\n@ensures(len(result) == 1 and result[0] == xs[1])\nfunc pick(xs: [int; 2]) -> Array[int]:\n\treturn [xs[1]]\n@ensures(result.view() == \"ok\")\nfunc label() -> String:\n\treturn String(\"ok\")\nfunc main() -> void:\n\tvar xs: [int; 2] = [1, 2]\n\tauto e = entry()\n\tauto a = pick(xs)\n\tprintln(a[0])\n\tprintln(label())\n";
    run(source, "-O0", "2\nok\n", None);
}

#[test]
fn loop_failures_cover_zero_trips_break_continue_and_ordinary_back_edges() {
    for body in [
        "var x: int = 1\n\t@invariant(x == 0)\n\twhile false:\n\t\tbreak",
        "auto x = 0\n\t@invariant(x == 0)\n\tfor i: int in 0..2:\n\t\tx += 1\n\t\tbreak",
        "auto x = 0\n\t@invariant(x == 0)\n\twhile x < 1:\n\t\tx += 1\n\t\tif true:\n\t\t\tcontinue",
        "auto x = 0\n\t@invariant(x == 0)\n\twhile x < 1:\n\t\tx += 1",
    ] {
        run(
            &format!("func main() -> void:\n\t{body}\n"),
            "-O0",
            "",
            Some("@invariant failed"),
        );
    }
}

#[test]
fn nested_invariants_retain_lexical_identity_and_loop_targets() {
    let n = Inputs::new("loops").next(2, 8);
    run(
        &format!(
            "func main() -> void:\n\tauto x = 0\n\t@invariant(x >= 0)\n\t@invariant(x <= {n})\n\tfor i: int in 0..{n}:\n\t\tx += 1\n\t\tauto y = 0\n\t\t@invariant(y <= 2)\n\t\twhile y < 2:\n\t\t\ty += 1\n\t\t\tcontinue\n\t\tif true:\n\t\t\tauto x = -1\n\t\t\tcontinue\n\tprintln(x)\n"
        ),
        "-O3",
        &format!("{n}\n"),
        None,
    );
}

#[test]
fn invalid_annotations_and_unsupported_equivalence_fail_before_proof() {
    for (flags, source, message) in [
        (
            vec!["--check"],
            "func main() -> void:\n\t@invariant(true)\n\twhile false:\n\t\tbreak\n",
            "--contracts",
        ),
        (
            vec!["--check", "--contracts"],
            "func main() -> void:\n\t@invariant(random() == 0)\n\twhile false:\n\t\tbreak\n",
            "pure",
        ),
        (
            vec!["--check", "--contracts"],
            "func main() -> void:\n\t@invariant(true)\n\treturn\n",
            "immediately",
        ),
        (
            vec!["--verify-ir", "bad"],
            "func bad(n: int) -> int:\n\treturn n / 2\nfunc main() -> void:\n\treturn\n",
            "--verify-ir requires",
        ),
        (
            vec!["--verify-ir", "missing", "--contracts"],
            CONTRACT,
            "unambiguous",
        ),
        (
            vec!["--contracts", "--check"],
            "class Item:\n\tvar value: int = 1:\n\t\tget:\n\t\t\treturn value\n@requires(item.value > 0)\nfunc read(item: Item) -> void:\n\treturn\nfunc main() -> void:\n\treturn\n",
            "plain classes",
        ),
    ] {
        let case = Case::new(source);
        let mut args = flags;
        args.push("program.cdt");
        let out = case.cdt(&args);
        assert!(!out.status.success());
        assert!(stderr(&out).contains(message), "{}", stderr(&out));
    }
}

const AUTO: &[&str] = &["--contracts", "--verify=kani", "program.cdt"];

#[test]
#[ignore = "requires Kani 0.68.0"]
fn kani_follows_transitive_calls_and_main_without_annotations() {
    let source = CONTRACT.replace("increment(6)", "forward(101)")
        + "func forward(x: int) -> int:\n\treturn relay(x)\nfunc relay(x: int) -> int:\n\treturn increment(x)\n";
    let result = report(&Case::new(&source), AUTO, "counterexample");
    for name in ["caller_main", "caller_forward", "caller_relay"] {
        assert!(
            result["harnesses"]
                .as_array()
                .unwrap()
                .iter()
                .any(|h| h["name"].as_str().unwrap().contains(name) && h["status"] != "Success"),
            "{result}"
        );
    }
}

#[test]
#[ignore = "requires Kani 0.68.0"]
fn kani_checks_aggregate_domains() {
    for source in [
        include_str!("array.cdt"),
        include_str!("point.cdt"),
        include_str!("text.cdt"),
    ] {
        let result = report(&Case::new(source), AUTO, "verified");
        assert_eq!(result["automatic_input_bounds"]["array_elements"], 4);
        if source.contains("x: str") {
            assert_eq!(result["default_unwind"], 5);
            assert_eq!(result["automatic_input_bounds"]["utf8_bytes"], 4);
        }
    }
    let bad = include_str!("array.cdt").replace("xs[0]\nfunc main", "xs[1]\nfunc main");
    report(&Case::new(&bad), AUTO, "counterexample");
}

#[test]
#[ignore = "requires Kani 0.68.0"]
fn kani_invariants_are_checks_not_assumptions() {
    let source =
        "func main() -> void:\n\tauto x = 0\n\t@invariant(x <= 4)\n\twhile x < 4:\n\t\tx += 1\n";
    report(&Case::new(source), AUTO, "verified");
    let bad = source.replace("<= 4", "<= 3");
    assert!(
        report(&Case::new(&bad), AUTO, "counterexample")
            .to_string()
            .contains("@invariant failed")
    );
}

#[test]
#[ignore = "requires Kani 0.68.0"]
fn ir_comparison_reaches_both_models_and_enforces_range() {
    let args = ["--contracts", "--verify-ir", "increment", "program.cdt"];
    let result = report(&Case::new(CONTRACT), &args, "verified");
    assert!(result.to_string().contains("IR comparison reached"));
    assert_eq!(result["ir_equivalence"], "increment");
    assert_eq!(result["contract_domains"][0]["preconditions"][0]["line"], 1);
    let unchecked = CONTRACT.lines().skip(1).collect::<Vec<_>>().join("\n") + "\n";
    report(&Case::new(&unchecked), &args, "counterexample");
    let branch = "func capped(x: int) -> int:\n\tif x < 10:\n\t\treturn x + 1\n\telse:\n\t\treturn 10\nfunc main() -> void:\n\treturn\n";
    report(
        &Case::new(branch),
        &["--verify-ir", "capped", "program.cdt"],
        "verified",
    );
}

#[test]
fn overloaded_class_equality_is_not_a_pure_field_read() {
    for contract in ["@requires(a == b)", "@ensures(a == b)"] {
        let case = Case::new(&format!(
            "class Point:\n\tvar x: int = 0\n\tfunc equals(other: Point) -> bool:\n\t\tprintln(x)\n\t\treturn x == other.x\n{contract}\nfunc compare(a: Point, b: Point) -> void:\n\treturn\nfunc main() -> void:\n\treturn\n"
        ));
        let output = case.cdt(&["--contracts", "--check", "program.cdt"]);
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("pure contract"),
            "{}",
            stderr(&output)
        );
    }
}

#[test]
#[ignore = "requires Kani 0.68.0"]
fn guarded_caller_preserves_its_domain_and_impossible_domains_are_visible() {
    let source = CONTRACT.replace("increment(6)", "forward(-1)")
        + "func forward(x: int) -> int:\n\tif x >= 0 and x <= 100:\n\t\treturn increment(x)\n\treturn 0\n";
    let success = report(&Case::new(&source), AUTO, "verified");
    assert!(success.to_string().contains("caller_forward"));
    let invalid = CONTRACT.replace("x >= 0 and x <= 100", "x > 0 and x < 0");
    let result = report(&Case::new(&invalid), AUTO, "counterexample");
    assert!(result["harnesses"].as_array().unwrap().iter().any(|h| {
        h["name"].as_str().unwrap().contains("contract_increment")
            && !h["limitations"].as_array().unwrap().is_empty()
    }));
    assert!(result.to_string().contains("@requires failed"));
}
