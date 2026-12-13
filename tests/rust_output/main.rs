#![cfg(target_os = "linux")]

#[path = "../support/mod.rs"]
mod support;

use support::{Case, Inputs, cargo_project, stderr};

#[test]
fn exports_an_independent_offline_rust_project() {
    let mut inputs = Inputs::new("rust_export");
    let a = inputs.next(1, 100);
    let b = inputs.next(1, 100);
    let case = Case::new(&format!("var value: int = {a}\nprintln(value + {b})\n"));
    let export = case.cdt(&[
        "--script",
        "-R",
        "-verbose-rust",
        "-O2",
        "-o",
        "rust",
        "program.cdt",
    ]);
    assert!(export.status.success(), "{}", stderr(&export));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert!(source.contains(&format!("let mut v_value_0: i64 = {a}_i64;")));
    assert!(source.contains(&format!("checked_add({b}_i64)")));
    assert!(source.contains("cdelta_std::console::write_stdout"));
    assert!(source.contains("// C∆ source 2:1"));
    assert!(
        !case.path("rust/target").exists(),
        "-R must stop after emission"
    );
    let native = cargo_project(&case.path("rust"));
    assert!(native.status.success(), "{}", stderr(&native));
    assert_eq!(
        String::from_utf8(native.stdout).unwrap(),
        format!("{}\n", a + b)
    );
}

#[test]
fn emits_stable_rust_and_changes_only_annotations_in_verbose_mode() {
    let mut inputs = Inputs::new("reproducible");
    let number = inputs.next(1, 99_999);
    let case = Case::new(&format!("println({number})\n"));
    for (directory, extra) in [("first", false), ("second", false), ("verbose", true)] {
        let mut args = vec!["--script", "-R", "-o", directory, "program.cdt"];
        if extra {
            args.push("-verbose-rust");
        }
        let export = case.cdt(&args);
        assert!(export.status.success(), "{}", stderr(&export));
    }
    let first = std::fs::read_to_string(case.path("first/src/main.rs")).unwrap();
    let second = std::fs::read_to_string(case.path("second/src/main.rs")).unwrap();
    let verbose = std::fs::read_to_string(case.path("verbose/src/main.rs")).unwrap();
    assert_eq!(first, second);
    let without_comments = verbose
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(first.trim_end(), without_comments);
}

#[test]
fn emits_one_evaluation_of_a_multiply_used_macro_argument() {
    let mut inputs = Inputs::new("macro_once");
    let number = inputs.next(1, 99_999);
    let case = Case::new(&format!(
        "#define TWICE(x) = x + x\nprintln(TWICE({number} * 2))\n"
    ));
    let export = case.cdt(&["--script", "-R", "-o", "rust", "program.cdt"]);
    assert!(export.status.success(), "{}", stderr(&export));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert_eq!(source.matches("checked_mul").count(), 1);
    assert!(source.contains("let v_macro_argument_"));
    let run = cargo_project(&case.path("rust"));
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, format!("{}\n", number * 4).as_bytes());
}

#[test]
fn exposes_source_mapping_and_resolved_static_values() {
    let mut inputs = Inputs::new("scalar_projection");
    let value = inputs.next(1, 1000);
    let case = Case::new(&format!(
        "constexpr size: int = {value} * 5\nprintln(size)\n"
    ));
    let export = case.cdt(&["--script", "-R", "-O0", "-o", "rust", "program.cdt"]);
    assert!(export.status.success(), "{}", stderr(&export));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    let map = std::fs::read_to_string(case.path("rust/source-map.tsv")).unwrap();
    assert!(source.contains(&format!("{}_i64", value * 5)));
    assert!(!source.contains("checked_mul"));
    let statement = source
        .lines()
        .position(|line| line.contains("write_stdout"))
        .unwrap()
        + 1;
    assert!(map.lines().any(|line| line == format!("{statement}\t2\t1")));
}

#[test]
fn emits_a_lazy_range_with_one_evaluation_per_argument() {
    let mut inputs = Inputs::new("rust_range_export");
    let start = inputs.next(20, 32);
    let delta = inputs.next(2, 8);
    let step = inputs.next(1, 3);
    let case = Case::new(&format!(
        "auto seq = range({start}, {start} - {delta}, -{step})\nfor i in seq[:]:\n\tprintln(i)\n"
    ));
    let export = case.cdt(&["--script", "-R", "-o", "rust", "program.cdt"]);
    assert!(export.status.success(), "{}", stderr(&export));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert_eq!(source.matches("checked_sub").count(), 1);
    assert!(source.contains("let mut v_seq_0: cdelta_std::range::Range"));
    assert!(source.contains(".slice(None, None, None)"));
    assert!(!source.contains("Vec"));
    let run = cargo_project(&case.path("rust"));
    assert!(run.status.success(), "{}", stderr(&run));
    let expected = (start - delta + 1..=start)
        .rev()
        .step_by(step as usize)
        .map(|value| format!("{value}\n"))
        .collect::<String>();
    assert_eq!(run.stdout, expected.as_bytes());
}
