#![cfg(target_os = "linux")]

#[path = "../support/mod.rs"]
mod support;

use serde_json::Value;
use std::{fs, process::Command};
use support::{Case, stderr};

const CONTRACT: &str = "@requires(x >= 0 and x <= 100)\n@ensures(result > x)\nfunc increment(x: int) -> int:\n\treturn x + 1\nfunc main() -> void:\n\tprintln(increment(6))\n";

fn report(case: &Case, arguments: &[&str], expected: &str) -> Value {
    let output = case.cdt(arguments);
    assert_eq!(
        output.status.success(),
        expected == "verified",
        "{}",
        stderr(&output)
    );
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {}", stderr(&output)));
    assert_eq!(report["outcome"], expected, "{report}");
    if report["optimizer_validation"].is_null() {
        assert_eq!(report["optimization"], "0");
    }
    assert_eq!(report["edition"], 2027);
    report
}

#[test]
fn contracts_require_an_explicit_extension_flag_and_pure_predicates() {
    let case = Case::new(CONTRACT);
    let output = case.cdt(&["program.cdt"]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("--contracts"),
        "{}",
        stderr(&output)
    );
    fs::write(
        case.path("program.cdt"),
        CONTRACT.replace("x >= 0 and x <= 100", "random() == 0"),
    )
    .unwrap();
    let output = case.cdt(&["--contracts", "program.cdt"]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("pure operations"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn runtime_rejects_bad_preconditions_before_side_effects_and_bad_posts_after_them() {
    for (condition, call, label, expected) in [
        ("@requires(n > 0)", "bad(0)", "@requires failed", ""),
        (
            "@ensures(result > n)",
            "bad(1)",
            "@ensures failed",
            "body\n",
        ),
    ] {
        let case = Case::new(&format!(
            "{condition}\nfunc bad(n: int) -> int:\n\tprintln(\"body\")\n\treturn n\nfunc main() -> void:\n\tprintln({call})\n"
        ));
        let built = case.cdt(&["--contracts", "program.cdt", "-o", "program"]);
        assert!(built.status.success(), "{}", stderr(&built));
        let output = Command::new(case.path("program")).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
        assert!(stderr(&output).contains(label), "{}", stderr(&output));
    }
}

#[test]
fn nested_functions_are_not_visible_after_leaving_their_block() {
    let case = Case::new(
        "func main() -> void:\n\tif true:\n\t\tfunc private_call() -> int:\n\t\t\treturn 1\n\tprintln(private_call())\n",
    );
    let output = case.cdt(&["program.cdt"]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("private_call"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn static_classes_have_no_constructor_and_private_fields_do_not_escape() {
    for expression in ["Singleton.new()", "println(Singleton.hidden)"] {
        let case = Case::new(&format!(
            "static class Singleton:\n\tprivate:\n\tvar hidden: int = 1\nfunc main() -> void:\n\t{expression}\n"
        ));
        let output = case.cdt(&["program.cdt"]);
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("not visible"),
            "{}",
            stderr(&output)
        );
    }
}

#[test]
fn emits_lean_bounds_and_rejects_unsupported_definitions() {
    let case = Case::new(CONTRACT);
    let output = case.cdt(&["--export-lean", "-o", "Model.lean", "program.cdt"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = fs::read_to_string(case.path("Model.lean")).unwrap();
    assert!(text.contains("theorem cdt_increment_0_contract"));
    assert!(text.contains("InI64"));
    fs::write(
        case.path("program.cdt"),
        CONTRACT.replace("return x + 1", "return x / 2"),
    )
    .unwrap();
    let output = case.cdt(&["--export-lean", "-o", "Unsupported.lean", "program.cdt"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("Lean export requires pure"));
    assert!(!case.path("Unsupported.lean").exists());
}

#[test]
#[ignore = "requires Kani 0.68.0"]
fn kani_distinguishes_proof_counterexample_and_exhausted_bound() {
    let case =
        Case::new("func add(x: int) -> int:\n\treturn x + 1\nfunc main() -> void:\n\treturn\n");
    fs::write(
        case.path("proofs.rs"),
        r#"
#[kani::proof]
fn correct() {
    let n: i64 = kani::any();
    kani::assume(n < i64::MAX);
    assert!(matches!(super::fn_0(n), Ok(out) if out > n));
}
#[kani::proof]
fn wrong() {
    let n: i64 = kani::any();
    kani::assume(n >= 0 && n < 100);
    assert!(matches!(super::fn_0(n), Ok(out) if out == n));
}
#[kani::proof]
fn bounded() {
    let mut count = 0;
    while count < 10 {
        count += 1;
    }
    assert_eq!(count, 10);
}
"#,
    )
    .unwrap();
    for (name, expected) in [
        ("correct", "verified"),
        ("wrong", "counterexample"),
        ("bounded", "inconclusive"),
    ] {
        let report = report(
            &case,
            &[
                "--verify=kani",
                "--harness-file",
                "proofs.rs",
                "--harness",
                name,
                "--unwind",
                "2",
                "program.cdt",
            ],
            expected,
        );
        assert_eq!(report["default_unwind"], 2);
        if name == "wrong" {
            assert_eq!(
                report["harnesses"][0]["properties"][0]["location"]["file"],
                "proofs.rs"
            );
        } else if name == "bounded" {
            assert!(report.to_string().contains("unwinding assertion"));
        }
    }
}

#[test]
#[ignore = "requires Kani 0.68.0"]
fn kani_proves_a_body_under_its_domain_and_finds_a_caller_violation() {
    let case = Case::new(&format!(
        "{CONTRACT}\n@ensures(result >= 0)\nfunc bad_caller(x: int) -> int:\n\treturn increment(x)\n"
    ));
    let arguments = |name| {
        [
            "--contracts",
            "--verify=kani",
            "--harness",
            name,
            "program.cdt",
        ]
    };
    let success = report(&case, &arguments("contract_increment"), "verified");
    assert!(success.to_string().contains("assumptions are satisfiable"));
    let failure = report(&case, &arguments("contract_bad_caller"), "counterexample");
    assert!(failure.to_string().contains("@requires failed"));
    assert!(
        failure.to_string().contains(r#""language":"C∆""#),
        "{failure}"
    );
}

#[test]
#[ignore = "requires Kani 0.68.0"]
fn kani_reports_inconsistent_contract_assumptions_as_inconclusive() {
    let case = Case::new(&CONTRACT.replace("x >= 0 and x <= 100", "x < 0 and x > 0"));
    let report = report(
        &case,
        &[
            "--contracts",
            "--verify=kani",
            "--harness",
            "contract_increment",
            "program.cdt",
        ],
        "inconclusive",
    );
    assert!(report.to_string().contains("assumptions are satisfiable"));
}

#[test]
#[ignore = "requires Lean 4.19.0"]
fn lean_checks_a_real_theorem_and_rejects_an_invalid_contract() {
    let lean = std::env::var_os("CDT_LEAN").unwrap_or_else(|| "lean".into());
    let version = Command::new(&lean).arg("--version").output().unwrap();
    assert!(String::from_utf8_lossy(&version.stdout).contains("version 4.19.0"));
    for (postcondition, valid) in [("result > x", true), ("result < x", false)] {
        let case = Case::new(&CONTRACT.replace("result > x", postcondition));
        let result = case.cdt(&["--export-lean", "-o", "Model.lean", "program.cdt"]);
        assert!(result.status.success(), "{}", stderr(&result));
        let result = Command::new(&lean)
            .arg(case.path("Model.lean"))
            .output()
            .unwrap();
        assert_eq!(
            result.status.success(),
            valid,
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            stderr(&result)
        );
    }
}

mod obligations;
mod validation;

#[test]
#[ignore = "requires Kani 0.68.0"]
fn translation_gate_checks_optimized_emission_before_export() {
    let case = Case::new(CONTRACT);
    let output = case.cdt(&["--contracts", "--check-level=3", "-O3", "-R", "program.cdt"]);
    assert!(
        output.status.success(),
        "{} {}",
        stderr(&output),
        String::from_utf8_lossy(&output.stdout)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["outcome"], "verified");
    assert_eq!(report["translation_harnesses"][0], "translation_fn_0");
    assert!(
        report["translation_harnesses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "caller_main")
    );
    assert!(!report["contract_domains"].as_array().unwrap().is_empty());
    assert!(case.path("program.rust/src/main.rs").exists());
}
