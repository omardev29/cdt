#![cfg(target_os = "linux")]

#[path = "../support/mod.rs"]
mod support;

use support::{Case, stderr};

#[test]
fn reports_tool_version_and_usage_errors() {
    let case = Case::new("println(0)\n");
    let version = case.cdt(&["--version"]);
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap().trim(),
        concat!("cdt ", env!("CARGO_PKG_VERSION"))
    );
    for args in [
        vec!["--check", "-R", "program.cdt"],
        vec!["-verbose-rust", "program.cdt"],
        vec!["-std=2040", "program.cdt"],
        vec!["--check", "-o", "file", "program.cdt"],
        vec!["--target", "fictional-os", "program.cdt"],
    ] {
        let output = case.cdt(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn checks_without_linking_and_accepts_explicit_native_target() {
    let case = Case::new("func main() -> void:\n\tprintln(12)\n");
    let target_env = if cfg!(target_env = "musl") {
        "musl"
    } else {
        "gnu"
    };
    let triple = format!("{}-unknown-linux-{target_env}", std::env::consts::ARCH);
    std::fs::write(case.path("cdt.toml"), "").unwrap();
    let prepared = case.cdt(&["--check", "--target", &triple, "program.cdt"]);
    assert!(prepared.status.success(), "{}", stderr(&prepared));
    let checked = case.cdt(&[
        "--check",
        "--target",
        &triple,
        "-std=2027",
        "--locked",
        "--deny-unsafe",
        "program.cdt",
    ]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert!(!case.path("program").exists());
    let built = case.cdt(&["--target", &triple, "--release", "program.cdt"]);
    assert!(built.status.success(), "{}", stderr(&built));
    assert!(case.path("program").is_file());
}

#[test]
fn keeps_source_and_existing_export_directory_intact() {
    let source = "println(12)\n";
    let case = Case::new(source);
    let overwrite = case.cdt(&["--script", "-o", "program.cdt", "program.cdt"]);
    assert_eq!(overwrite.status.code(), Some(1));
    assert!(stderr(&overwrite).contains("overwrite the source"));
    assert_eq!(
        std::fs::read_to_string(case.path("program.cdt")).unwrap(),
        source
    );
    std::fs::create_dir(case.path("existing")).unwrap();
    let export = case.cdt(&["--script", "-R", "-o", "existing", "program.cdt"]);
    assert_eq!(export.status.code(), Some(1));
    assert_eq!(std::fs::read_dir(case.path("existing")).unwrap().count(), 0);
}

#[test]
fn diagnoses_invalid_input_before_producing_an_artifact() {
    for (source, expected) in [
        ("var number = 2\n", "expected a type annotation"),
        ("var number: bool = 2\n", "expected bool, found int"),
        (
            "if input(\"\", int):\n\tprintln(1)\n",
            "expected bool, a number, a string, or an array",
        ),
        (
            "const value: int = 2\nvalue = 3\n",
            "cannot assign to const",
        ),
        ("println(1 < 2 < 3)\n", "comparisons cannot be chained"),
        ("println(8 / (2 - 2))\n", "integer divisor is zero"),
        ("println(9223372036854775808)\n", "out of range for int"),
        ("println(missing)\n", "unknown binding"),
        ("var export: int = 1\n", "expected an identifier"),
        (
            "var print: int = 1\nprint(2)\n",
            "binding 'print' is not callable",
        ),
        (
            "if true:\n\tprintln(1)\nelse:\n\tprintln(unknown)\n",
            "unknown binding",
        ),
        (
            "var value: int = 1\nvar value: int = 2\n",
            "duplicate binding",
        ),
    ] {
        let case = Case::new(source);
        let output = case.cdt(&["--script", "--release", "-o", "result", "program.cdt"]);
        assert_eq!(output.status.code(), Some(1), "{source}");
        let message = stderr(&output);
        assert!(message.contains(expected), "{source}: {message}");
        assert!(message.contains("program.cdt:"));
        assert!(!case.path("result").exists());
    }
}

#[test]
fn rejects_missing_int_return_and_script_entry_conflict() {
    let incomplete = Case::new("func main() -> int:\n\tprintln(1)\n");
    assert!(stderr(&incomplete.cdt(&["program.cdt"])).contains("without returning an int"));
    let manual = Case::new("func main() -> void:\n\tprintln(1)\n");
    assert!(
        stderr(&manual.cdt(&["--script", "program.cdt"]))
            .contains("main must be unique, parameterless")
    );
}

#[test]
fn recovers_at_statement_boundaries_and_reports_multiple_errors() {
    let case = Case::new("var a: int =\nvar b = 4\nprintln(1)\n");
    let output = case.cdt(&["--script", "--check", "program.cdt"]);
    let message = stderr(&output);
    assert_eq!(output.status.code(), Some(1));
    assert!(message.contains("program.cdt:1:"));
    assert!(message.contains("program.cdt:2:"));
    assert!(message.contains("  | var b = 4"));
}

#[test]
fn checks_directive_structure_and_conditions() {
    for (source, expected) in [
        ("#if true\nprintln(1)\n", "missing #endif"),
        ("#else\n", "unmatched #else"),
        ("#if UNKNOWN\n#endif\n", "unknown directive flag"),
        ("#if true\n#else\n#elif false\n#endif\n", "after #else"),
        (
            "#define MODE 1\n#define MODE 0\n",
            "duplicate or reserved definition",
        ),
        (
            "println(1 +\n#if true\n 2)\n#endif\n",
            "cannot interrupt an expression",
        ),
    ] {
        let case = Case::new(source);
        let output = case.cdt(&["--script", "--check", "program.cdt"]);
        assert_eq!(output.status.code(), Some(1), "{source}");
        assert!(stderr(&output).contains(expected), "{}", stderr(&output));
    }
}

#[test]
fn diagnoses_wrong_macro_scope_or_argument_type() {
    for (source, expected) in [
        (
            "#define DOUBLE(x) = x + x\nprintln(DOUBLE(true))\n",
            "in expansion of 'DOUBLE'",
        ),
        (
            "#define TAKE(x) = local\nif true:\n\tvar local: int = 1\n\tprintln(TAKE(0))\n",
            "unknown binding 'local'",
        ),
        (
            "println(LATER(0))\n#define LATER(x) = x\n",
            "no visible macro",
        ),
    ] {
        let case = Case::new(source);
        let output = case.cdt(&["--script", "--check", "program.cdt"]);
        assert_eq!(output.status.code(), Some(1), "{source}");
        assert!(stderr(&output).contains(expected), "{}", stderr(&output));
    }
}

#[test]
fn checks_numeric_types_and_constant_requirements_before_rust_emission() {
    for (source, expected) in [
        ("var n: i8 = 128\n", "out of range for i8"),
        ("println(1 + 2.0)\n", "expected int, found float"),
        ("println(4 as i8)\n", "can lose information"),
        (
            "var n: int = 4\nconstexpr value: int = n\n",
            "cannot be evaluated statically",
        ),
        ("println(2 ** -1)\n", "power exponent"),
        ("var n: u8 = 1\nprintln(n >> 8)\n", "shift distance"),
        ("continue\n", "outside a loop"),
        (
            "for x: float in 1..3:\n\tprintln(x)\n",
            "range bindings require an integer type",
        ),
    ] {
        let case = Case::new(source);
        let output = case.cdt(&["--script", "-R", "-o", "rust", "program.cdt"]);
        assert_eq!(output.status.code(), Some(1), "{source}");
        assert!(
            stderr(&output).contains(expected),
            "{source}: {}",
            stderr(&output)
        );
        assert!(!case.path("rust").exists());
    }
}

mod diagnostics;

mod native_app;
