#![cfg(target_os = "linux")]

#[path = "../support/mod.rs"]
mod support;

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use support::{Case, stderr};

macro_rules! examples {
    ($group:literal; $($name:ident => ($stdout:expr, [$($rust:expr),+ $(,)?] $(, $stdin:expr, $stderr:expr)?);)+) => {
        const FILES: &[&str] = &[$(concat!($group, stringify!($name), ".cdt")),+];
        $(
            #[test]
            fn $name() {
                let path = concat!($group, stringify!($name), ".cdt");
                $crate::check(path, include_str!(concat!("../../examples/", $group, stringify!($name), ".cdt")),
                    &[$($rust),+], $stdout, example_io!($($stdin, $stderr)?));
            }
        )+
    };
}

macro_rules! example_io {
    () => {
        ("", "")
    };
    ($stdin:expr, $stderr:expr) => {
        ($stdin, $stderr)
    };
}

mod basics;
mod classes;
mod collections;
mod files;
mod functions;
mod services;
mod text;

examples! {
    "";
    hello => ("Hello world\n", ["cdelta_std::console::write_stdout", "\"Hello world\""]);
}

#[test]
fn every_example_has_a_test() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut actual = Vec::new();
    collect(&directory, &directory, &mut actual);
    let mut expected = [
        FILES,
        basics::paths(),
        classes::paths(),
        collections::paths(),
        files::paths(),
        functions::paths(),
        services::paths(),
        text::paths(),
    ]
    .concat()
    .into_iter()
    .map(PathBuf::from)
    .collect::<Vec<_>>();
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected);
}

fn collect(root: &Path, directory: &Path, examples: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            collect(root, &path, examples);
        } else if path.extension().is_some_and(|ext| ext == "cdt") {
            examples.push(path.strip_prefix(root).unwrap().to_owned());
        }
    }
}

fn check(
    path: &str,
    source: &str,
    rust: &[&str],
    stdout: &str,
    (stdin, expected_stderr): (&str, &str),
) {
    eprintln!("example {path}");
    let lines = source
        .lines()
        .filter(|line| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with("//")
        })
        .count();
    assert!(lines < 60, "{path} has {lines} code lines");
    let case = Case::new(source);
    let export = case.cdt(&["--release", "-O0", "-R", "-o", "rust", "program.cdt"]);
    assert!(export.status.success(), "cdt failed:\n{}", stderr(&export));
    let emitted = fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    for fragment in rust {
        assert!(
            emitted.contains(fragment),
            "example {path} is missing {fragment:?} in generated Rust"
        );
    }

    let project = case.path("rust");
    let target = project.join("target");
    let build = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&project)
        .args(["build", "--quiet", "--frozen", "--release", "--target-dir"])
        .arg(&target)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "example {path} could not build the exported project:\n{}",
        stderr(&build)
    );
    let mut run = Command::new(target.join("release/cdt_program"))
        .current_dir(project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    run.stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let output = run.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "example {path} failed:\n{}",
        stderr(&output)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        stdout,
        "stdout of {path}"
    );
    assert_eq!(stderr(&output), expected_stderr, "stderr of {path}");
}
