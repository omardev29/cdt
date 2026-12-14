#![cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]

#[path = "../support/mod.rs"]
mod support;

use std::{
    fs,
    io::Write as _,
    path::PathBuf,
    process::{Command, Stdio},
};
use support::{Case, stderr};

const GROWTH_PERCENT: u64 = 8;
const HELLO: &str = include_str!("../../examples/hello.cdt");

#[test]
fn empty_main_stays_within_release_budget() {
    check(
        "empty main",
        "func main() -> void:\n\treturn\n",
        278_784,
        None,
    );
}

#[test]
fn hello_world_stays_within_release_budget() {
    check("hello world", HELLO, 282_424, None);
}

#[test]
fn unused_standard_imports_leave_hello_world_byte_identical() {
    let case = Case::new(HELLO);
    let plain = build(&case, "program.cdt", "plain");
    fs::write(
        case.path("imported.cdt"),
        format!("import std.*\n\n{HELLO}"),
    )
    .unwrap();
    let imported = build(&case, "imported.cdt", "imported");
    assert!(
        fs::read(plain).unwrap() == fs::read(imported).unwrap(),
        "unused standard library imports changed the hello world executable"
    );
}

#[test]
fn file_io_stays_within_release_budget() {
    check(
        "file I/O",
        include_str!("../../examples/files/text_round_trip.cdt"),
        286_752,
        Some(("", "Qué tal\n")),
    );
}

#[test]
fn text_and_math_stay_within_release_budget() {
    check(
        "text and math",
        include_str!("fixtures/text_and_math.cdt"),
        288_600,
        Some((" 4 \n", "12\ntrue\n")),
    );
}

#[test]
fn all_runtime_modules_stay_within_release_budget() {
    check(
        "all runtime modules",
        include_str!("fixtures/all_runtime_modules.cdt"),
        327_120,
        Some(("4\n", "value=10\ntrue\n1\n3\ntrue\ntrue\ntrue\ntrue\n")),
    );
}

fn build(case: &Case, source: &str, name: &str) -> PathBuf {
    let output = case.cdt(&["--release", "-Oz", "-o", name, source]);
    assert!(output.status.success(), "cdt failed:\n{}", stderr(&output));
    case.path(name)
}

fn check(name: &str, source: &str, baseline: u64, io: Option<(&str, &str)>) {
    let case = Case::new(source);
    let program = build(&case, "program.cdt", "program");
    let measured = program.metadata().unwrap().len();
    let budget = baseline + baseline * GROWTH_PERCENT / 100;
    assert!(
        measured <= budget,
        "binary size for {name} is {measured} bytes, above the {budget}-byte budget (baseline {baseline}, margin {GROWTH_PERCENT}%)"
    );
    if let Some((stdin, expected)) = io {
        let mut child = Command::new(program)
            .current_dir(case.path("."))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "fixture {name} failed:\n{}",
            stderr(&output)
        );
        assert_eq!(output.stdout, expected.as_bytes(), "fixture {name} output");
        assert!(
            output.stderr.is_empty(),
            "fixture {name}: {}",
            stderr(&output)
        );
    }
}
