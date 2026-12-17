#![cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]

#[path = "../support/mod.rs"]
mod support;

use std::{
    io::Write,
    process::{Command, Output, Stdio},
};
use support::{Case, Inputs, stderr};

fn build(case: &Case, profile: &str, name: &str) {
    let output = case.cdt(&[
        &format!("--runtime={profile}"),
        "--release",
        "-Oz",
        "-o",
        name,
        "program.cdt",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
}

fn run(case: &Case, name: &str, input: &[u8]) -> Output {
    let mut child = Command::new(case.path(name))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn minimal_hello_has_the_requested_linkage_and_size() {
    let case = Case::new(include_str!("../../examples/hello.cdt"));
    for (profile, limit) in [("libc", 16 * 1024), ("bare", 4 * 1024)] {
        build(&case, profile, profile);
        let output = run(&case, profile, b"");
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(output.stdout, b"Hello world\n");
        assert!(case.path(profile).metadata().unwrap().len() <= limit);
        let dynamic = Command::new("readelf")
            .arg("-d")
            .arg(case.path(profile))
            .output()
            .unwrap();
        assert!(dynamic.status.success());
        let dynamic = String::from_utf8_lossy(&dynamic.stdout);
        if profile == "libc" {
            assert!(dynamic.contains("[libc.so.6]"), "{dynamic}");
            assert_eq!(
                dynamic
                    .lines()
                    .filter(|line| line.contains("(NEEDED)"))
                    .count(),
                1
            );
        } else {
            assert!(dynamic.contains("no dynamic section"), "{dynamic}");
            let assembly = Command::new("objdump")
                .arg("-d")
                .arg(case.path(profile))
                .output()
                .unwrap();
            assert!(assembly.status.success());
            assert!(String::from_utf8_lossy(&assembly.stdout).contains("syscall"));
        }
    }
}

#[test]
fn minimal_profiles_match_dynamic_console_and_prelude() {
    let n = Inputs::new("minimal_console").next(2, 20);
    let case = Case::new(
        "func main() -> int:\n\tauto n = input(\"n? \", int)?\n\tauto text = input(\"text? \", String)?\n\tprintln(stderr, text)?\n\tfor i in range(n):\n\t\tprintln(i)\n\tprintln(random(4, 4))\n\treturn 3\n",
    );
    build(&case, "hosted", "hosted");
    for profile in ["libc", "bare"] {
        build(&case, profile, profile);
        for input in [
            format!("{n}\r\ncafé\r\n").into_bytes(),
            b"broken\n".to_vec(),
            b"".to_vec(),
        ] {
            let reference = run(&case, "hosted", &input);
            let actual = run(&case, profile, &input);
            assert_eq!(actual.status, reference.status, "{profile}");
            assert_eq!(actual.stdout, reference.stdout, "{profile}");
            assert_eq!(actual.stderr, reference.stderr, "{profile}");
        }
    }
}

#[test]
fn minimal_output_reports_errors_for_checked_writes() {
    let case = Case::new("func main() -> void:\n\tprintln(\"hello\")?\n");
    for profile in ["libc", "bare"] {
        build(&case, profile, profile);
        let full = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let actual = Command::new(case.path(profile))
            .stdout(full)
            .output()
            .unwrap();
        assert_eq!(actual.status.code(), Some(1), "{profile}");
        assert!(stderr(&actual).contains("no space left on device"));
    }
}

#[test]
fn minimal_runtime_exports_and_builds_offline_with_float_arithmetic() {
    let case = Case::new(
        "func main() -> void:\n\tauto n = input(\"\", float)?\n\tprintln(n ** 0.5)\n\tprintln(n % 3.0)\n",
    );
    for profile in ["libc", "bare"] {
        let export = case.cdt(&[
            &format!("--runtime={profile}"),
            "-R",
            "-o",
            profile,
            "program.cdt",
        ]);
        assert!(export.status.success(), "{}", stderr(&export));
        let directory = case.path(profile);
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let build = Command::new(cargo)
            .current_dir(&directory)
            .args(["build", "--frozen", "--quiet"])
            .output()
            .unwrap();
        assert!(build.status.success(), "{}", stderr(&build));
        let actual = run(
            &case,
            &format!("{profile}/target/debug/cdt_program"),
            b"16\n",
        );
        assert!(actual.status.success(), "{}", stderr(&actual));
        assert_eq!(actual.stdout, b"4\n1\n");
    }
}

#[test]
fn minimal_profiles_reject_standard_imports_even_in_dependencies() {
    let case = Case::new("import helper\nfunc main() -> void:\n\tprintln(\"hello\")\n");
    std::fs::write(case.path("helper.cdt"), "import std.math\n").unwrap();
    for profile in ["libc", "bare"] {
        let check = case.cdt(&[&format!("--runtime={profile}"), "--check", "program.cdt"]);
        assert!(!check.status.success());
        assert!(
            stderr(&check).contains("supports the prelude only"),
            "{}",
            stderr(&check)
        );
        assert!(stderr(&check).contains("std.math"));
    }
}

#[test]
fn minimal_buffer_accepts_long_utf8_lines_across_reads_and_flushes_in_order() {
    let count = Inputs::new("minimal_buffer_boundaries").next(2050, 3_000) as usize;
    let text = "é".repeat(count);
    let case = Case::new(
        "func main() -> void:\n\tauto text = input(\"\", String)?\n\tfor i in range(3):\n\t\tprintln(text)\n\tprintln(\"finished\")?\n",
    );
    let input = format!("{text}\r\n");
    let expected = format!("{text}\n{text}\n{text}\nfinished\n");
    for profile in ["libc", "bare"] {
        build(&case, profile, profile);
        let output = run(&case, profile, input.as_bytes());
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(output.stdout, expected.as_bytes());
    }
}
