use std::process::Command;

use crate::support::{Case, Inputs, stderr};

#[test]
fn runs_a_typed_cli_app_with_defaults_options_help_and_errors() {
    let n = Inputs::new("native_cli").next(2, 60).to_string();
    let case = Case::new(
        "import std.cli\n\
         func _app(name: str, repeat_count: int = 2, loud: bool = false) -> int:\n\
         \tprintln(name); println(repeat_count); println(loud)\n\treturn 4\n\
         func main() -> int:\n\treturn cli.run()\n",
    );
    let build = case.cdt(&["--release", "-Oz", "-o", "greet", "program.cdt"]);
    assert!(build.status.success(), "{}", stderr(&build));
    let run = |args: &[&str]| {
        Command::new(case.path("greet"))
            .args(args)
            .output()
            .unwrap()
    };
    let defaults = run(&["Hi"]);
    assert_eq!(defaults.status.code(), Some(4));
    assert_eq!(defaults.stdout, b"Hi\n2\nfalse\n");
    let explicit = run(&["--loud", "Hi", "--repeat-count", &n]);
    assert_eq!(explicit.status.code(), Some(4));
    assert_eq!(explicit.stdout, format!("Hi\n{n}\ntrue\n").as_bytes());
    let help = run(&["--help"]);
    assert!(help.status.success());
    assert_eq!(
        help.stdout,
        b"Usage: greet <name:str> [--repeat-count <int>] [--loud] [-h|--help]\n"
    );
    for (args, message) in [
        (&[][..], "missing argument"),
        (&["Hi", "--repeat-count=fraction"], "invalid value"),
        (&["Hi", "--unknown"], "unknown option"),
    ] {
        let invalid = run(args);
        assert_eq!(invalid.status.code(), Some(2), "{args:?}");
        assert!(invalid.stdout.is_empty(), "{args:?}");
        assert!(stderr(&invalid).contains(message), "{}", stderr(&invalid));
    }
}

#[test]
fn checks_native_cli_signatures_before_rust_emission() {
    for (function, message) in [
        ("", "needs exactly one function named '_app'"),
        (
            "func _app(name: Array[int]) -> void:\n\treturn\n",
            "_app parameters must be",
        ),
        (
            "func _app(help: int = 2) -> void:\n\treturn\n",
            "'--help' option is reserved",
        ),
    ] {
        let source =
            format!("import std.cli\n{function}\nfunc main() -> int:\n\treturn cli.run()\n");
        let result = Case::new(&source).cdt(&["-R", "-o", "rust", "program.cdt"]);
        assert!(!result.status.success(), "{source}");
        assert!(stderr(&result).contains(message), "{}", stderr(&result));
    }
}
