#![cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]

#[path = "../support/mod.rs"]
mod support;

use support::{Case, stderr};

const GROWTH_PERCENT: u64 = 8;

#[test]
fn empty_main_stays_within_release_budget() {
    check("empty main", "func main() -> void:\n\treturn\n", 278_784);
}

#[test]
fn hello_world_stays_within_release_budget() {
    check(
        "hello world",
        include_str!("../../examples/hello.cdt"),
        282_424,
    );
}

fn check(name: &str, source: &str, baseline: u64) {
    let case = Case::new(source);
    let build = case.cdt(&["--release", "-Oz", "-o", "program", "program.cdt"]);
    assert!(build.status.success(), "cdt failed:\n{}", stderr(&build));
    let measured = case.path("program").metadata().unwrap().len();
    let budget = baseline + baseline * GROWTH_PERCENT / 100;
    assert!(
        measured <= budget,
        "binary size for {name} is {measured} bytes, above the {budget}-byte budget (baseline {baseline}, margin {GROWTH_PERCENT}%)"
    );
}
