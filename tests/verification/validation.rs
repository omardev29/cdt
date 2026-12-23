use super::{CONTRACT, Case, report, stderr, support::Inputs};
use std::{fs, process::Command};

#[test]
fn explicit_export_is_reproducible_and_never_falls_back() {
    let case = Case::new(CONTRACT);
    for (flag, path) in [
        ("--export-lean", "A.lean"),
        ("--export-lean=direct", "B.lean"),
    ] {
        let out = case.cdt(&[flag, "-o", path, "program.cdt"]);
        assert!(out.status.success(), "{}", stderr(&out));
    }
    assert_eq!(
        fs::read(case.path("A.lean")).unwrap(),
        fs::read(case.path("B.lean")).unwrap()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_cdt"))
        .env("PATH", case.path("empty"))
        .current_dir(case.path("."))
        .args(["--export-lean=aeneas", "-o", "Missing.lean", "program.cdt"])
        .output()
        .unwrap();
    assert!(
        !out.status.success() && stderr(&out).contains("cannot start Charon"),
        "{}",
        stderr(&out)
    );
    assert!(!case.path("Missing.lean").exists());
}

#[test]
fn rejects_impure_or_ambiguous_proof_requests() {
    let case = Case::new(
        "func echo(x: int) -> int:\n\tprintln(x)\n\treturn x\nfunc main() -> void:\n\treturn\n",
    );
    for flag in ["-O0", "-O3", "--verify-ir", "-R"] {
        let out = case.cdt(&["--verify-opt", "echo", flag, "program.cdt"]);
        assert!(
            !out.status.success() && !stderr(&out).contains("cannot start Kani"),
            "{}",
            stderr(&out)
        );
        if flag == "-O3" {
            assert!(stderr(&out).contains("deterministic"), "{}", stderr(&out));
        }
    }
    for flag in ["--export-lean=other", "--export-lean=aeneas", "-O3"] {
        assert!(
            !case
                .cdt(&["--export-lean", flag, "program.cdt"])
                .status
                .success()
        );
    }
}

#[test]
#[ignore = "requires Lean 4.19"]
fn lean_checks_structures_paths_products_and_caller_obligations() {
    for (source, valid) in [
        (include_str!("models/pure.cdt"), true),
        (include_str!("models/branch.cdt"), true),
        (include_str!("models/call.cdt"), false),
        (
            "@ensures(result >= 0)\nfunc square(x: int) -> int:\n\treturn x * x\nfunc main() -> void:\n\treturn\n",
            false,
        ),
    ] {
        let case = Case::new(source);
        let out = case.cdt(&["--export-lean=direct", "-o", "Model.lean", "program.cdt"]);
        assert!(out.status.success(), "{}", stderr(&out));
        let out = Command::new(std::env::var_os("CDT_LEAN").unwrap_or_else(|| "lean".into()))
            .arg(case.path("Model.lean"))
            .output()
            .unwrap();
        assert_eq!(out.status.success(), valid, "{source} {out:?}");
        if !valid {
            assert!(
                String::from_utf8_lossy(&out.stdout).contains("omega"),
                "{out:?}"
            );
        }
    }
}

#[test]
#[ignore = "requires Kani"]
fn compares_loop_folding_against_the_unoptimized_program() {
    let n = Inputs::new("optimizer-validation").next(3, 6);
    let case = Case::new(
        &include_str!("models/loopopt.cdt")
            .replace("i < 5", &format!("i < {n}"))
            .replace("+ 10", &format!("+ {}", n * (n - 1) / 2)),
    );
    for level in ["-O0", "-O3"] {
        let out = case.cdt(&["--contracts", level, "-R", "program.cdt"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(
            fs::read_to_string(case.path("program.rust/src/main.rs"))
                .unwrap()
                .contains("while "),
            level == "-O0"
        );
        fs::remove_dir_all(case.path("program.rust")).unwrap();
    }
    let args = [
        "--contracts",
        "--verify-opt",
        "accumulate",
        "-O3",
        "program.cdt",
    ];
    let result = report(&case, &args, "verified");
    assert_eq!(result["optimizer_validation"]["candidate"], "3");
    report(
        &case,
        &[
            "--unwind",
            "2",
            "--contracts",
            "--verify-opt",
            "accumulate",
            "program.cdt",
        ],
        "inconclusive",
    );
}

#[test]
#[ignore = "requires Kani"]
fn checks_other_levels_and_unsafe_domains() {
    let case = Case::new(CONTRACT);
    for flag in ["-O1", "-O2", "-Os", "-Oz"] {
        let result = report(
            &case,
            &[
                "--contracts",
                "--verify-opt",
                "increment",
                flag,
                "program.cdt",
            ],
            "verified",
        );
        assert_eq!(result["optimization"], &flag[2..]);
    }
    let case =
        Case::new("func add(x: int) -> int:\n\treturn x + 1\nfunc main() -> void:\n\treturn\n");
    report(
        &case,
        &["--verify-opt", "add", "program.cdt"],
        "counterexample",
    );
}

#[test]
#[ignore = "requires Kani"]
fn fixed_array_optimizer_proof_uses_the_declared_length() {
    let n = Inputs::new("optimizer-fixed").next(5, 9);
    let case = Case::new(&format!(
        "@ensures(result == xs[{last}])\nfunc pick(xs: [int; {n}]) -> int:\n\treturn xs[{last}]\nfunc main() -> void:\n\treturn\n",
        last = n - 1
    ));
    let result = report(
        &case,
        &["--contracts", "--verify-opt", "pick", "program.cdt"],
        "verified",
    );
    assert!(result["automatic_input_bounds"].is_null());
    assert_eq!(result["optimizer_validation"]["function"], "pick");
    assert_eq!(result["optimizer_validation"]["baseline"], "0");
    assert_eq!(result["optimizer_validation"]["candidate"], "3");
}

#[test]
fn translation_matches_nested_calls_array_updates_early_exits_and_recovery() {
    let n = Inputs::new("recover").next(2, 100);
    let case = Case::new(&format!(
        "func half(x: int) -> int:\n\treturn x / 2\nfunc choose(x: int, b: bool) -> int:\n\tauto vals = [half(x), x, {n}]\n\tif b:\n\t\tvals[0] = 4\n\treturn vals[0]\nfunc checked(x: int) -> Result[int, int]:\n\tif x == 0:\n\t\treturn Err({n})\n\treturn Ok(choose(x,true) / x)\nfunc main() -> void:\n\tprintln(choose(100, false))\n"
    ));
    let out = case.cdt(&[
        "-R",
        "--check-level=2",
        "--require-coverage",
        "-O3",
        "program.cdt",
    ]);
    assert!(
        out.status.success() && stderr(&out).contains("3 selected, 0 omitted"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn replay_worker_orders_with_explicit_and_implicit_joins() {
    let src = include_str!("models/workers.cdt");
    for source in [
        src.to_owned(),
        src.replace("println(thread.join(worker1))", "println(0)"),
    ] {
        let case = Case::new(&source);
        let out = case.cdt(&[
            "--check-level=2",
            "--replay-threads",
            "-R",
            "-O3",
            "program.cdt",
        ]);
        assert!(
            out.status.success()
                && stderr(&out).contains("16 generated Rust thread traces accepted"),
            "{}",
            stderr(&out)
        );
        let code =
            fs::read_to_string(case.path("program.rust/cdelta-std/src/console/mod.rs")).unwrap();
        assert!(!code.contains("static TRACE"));
    }
}

#[test]
fn coverage_and_replay_fail_closed_on_unmodeled_effects() {
    for flag in ["--require-coverage", "--replay-threads"] {
        let case = Case::new("func main() -> void:\n\tprintln(random())\n");
        assert_eq!(case.cdt(&[flag, "program.cdt"]).status.code(), Some(2));
        let out = case.cdt(&[flag, "--check-level=3", "-R", "program.cdt"]);
        assert!(
            !out.status.success() && stderr(&out).contains("entry schedule not covered"),
            "{}",
            stderr(&out)
        );
        assert!(!case.path("program.rust").exists());
    }
    let case = Case::new(include_str!("models/workers.cdt"));
    let out = case.cdt(&["--check-level=3", "--require-coverage", "-R", "program.cdt"]);
    assert!(
        stderr(&out).contains("incomplete translation coverage: worker"),
        "{}",
        stderr(&out)
    );
    let out = Case::new("func main() -> void:\n\tprintln(1)\n")
        .cdt(&["--export-lean=generator", "program.cdt"]);
    assert!(!out.status.success() && stderr(&out).contains("no eligible generator proof"));
}

#[test]
#[ignore = "requires Lean 4.19"]
fn generator_checks_optimized_instances_and_rejects_mutations() {
    for (source, old, new) in [
        (
            include_str!("models/translation.cdt"),
            "(.lit (6))",
            "(.lit (7))",
        ),
        (
            include_str!("models/generator_loop.cdt"),
            "(.lit (3))",
            "(.lit (4))",
        ),
        (include_str!("models/workers.cdt"), "⟨1,[0],", "⟨1,[],"),
    ] {
        let case = Case::new(source);
        let out = case.cdt(&[
            "--export-lean=generator",
            "-O3",
            "-o",
            "Gen.lean",
            "program.cdt",
        ]);
        assert!(out.status.success(), "{}", stderr(&out));
        let file = case.path("Gen.lean");
        let text = fs::read_to_string(&file).unwrap();
        let boundary = text
            .rfind(if old.starts_with('⟨') {
                "def afterEvents"
            } else {
                "def optimized0"
            })
            .unwrap();
        let corrupt = format!(
            "{}{}",
            &text[..boundary],
            text[boundary..].replacen(old, new, 1)
        );
        assert_ne!(corrupt, text);
        for (src, ok) in [(text, true), (corrupt, false)] {
            fs::write(&file, src).unwrap();
            let out = Command::new(std::env::var_os("CDT_LEAN").unwrap_or_else(|| "lean".into()))
                .arg(&file)
                .output()
                .unwrap();
            assert_eq!(out.status.success(), ok, "{out:?}");
        }
    }
}

#[test]
#[ignore = "requires Kani"]
fn kani_compares_nested_calls_with_recoverable_errors() {
    let source = "func half(x: int) -> int:\n\treturn x / 2\nfunc guarded(x: int) -> Result[int, int]:\n\tif x == 0:\n\t\treturn Err(7)\n\treturn Ok(half(x))\nfunc main() -> void:\n\treturn\n";
    report(
        &Case::new(source),
        &["--verify-ir", "guarded", "program.cdt"],
        "verified",
    );
}
