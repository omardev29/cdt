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
    assert!(source.contains(&format!("let mut v_value: i64 = {a}_i64;")));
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
