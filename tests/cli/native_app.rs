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
        b"Usage: greet <name:str> [--repeat-count <int>] [--loud] [--config <file>] [-h|--help]\n"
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
            "func _app(name: Dictionary[String, int]) -> void:\n\treturn\n",
            "CLI parameters must be",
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

#[test]
fn selects_subcommands_and_applies_cli_env_config_default_precedence() {
    let count = Inputs::new("cli_precedence").next(20, 200).to_string();
    let case = Case::new(
        "import std.cli\n\
         enum Level:\n\tSimple\n\tFull\n\
         func show(name: str, level: Level, tags: Array[String], limit: Option[int], times: int = 2) -> void:\n\
         \tprintln(name); println(times)\n\
         \tfor tag: str in tags:\n\t\tprintln(tag)\n\
         \tmatch limit:\n\t\tcase Some(value: int):\n\t\t\tprintln(value)\n\t\tcase None:\n\t\t\tprintln(\"unlimited\")\n\
         \tmatch level:\n\t\tcase Level.Simple:\n\t\t\tprintln(\"simple\")\n\t\tcase Level.Full:\n\t\t\tprintln(\"full\")\n\
         func version() -> void:\n\tprintln(\"1.0\")\n\
         func _app() -> void:\n\
         \tcli.command(\"show\", show, \"Show a record\")\n\tcli.command(\"version\", version)\n\
         \tcli.option(\"show\", \"times\", \"n\", \"Number of runs\", \"CDT_EXAMPLE_TIMES\")\n\
         func main() -> int:\n\treturn cli.run()\n",
    );
    std::fs::write(
        case.path("app.conf"),
        "[show]\ntimes=5\ntags=first\ntags=second\nlimit=8\n",
    )
    .unwrap();
    let built = case.cdt(&["--release", "-Oz", "-o", "records", "program.cdt"]);
    assert!(built.status.success(), "{}", stderr(&built));
    let run = |args: &[&str], environment: Option<&str>| {
        let mut command = Command::new(case.path("records"));
        command
            .current_dir(case.path("."))
            .args(args)
            .env_remove("CDT_EXAMPLE_TIMES");
        if let Some(value) = environment {
            command.env("CDT_EXAMPLE_TIMES", value);
        }
        command.output().unwrap()
    };
    let defaults = run(&["show", "Ada", "Simple"], None);
    assert!(defaults.status.success(), "{}", stderr(&defaults));
    assert_eq!(defaults.stdout, b"Ada\n2\nunlimited\nsimple\n");
    let file = run(&["--config", "app.conf", "show", "Ada", "Full"], None);
    assert!(file.status.success(), "{}", stderr(&file));
    assert_eq!(file.stdout, b"Ada\n5\nfirst\nsecond\n8\nfull\n");
    let env = run(&["show", "Ada", "Full", "--config=app.conf"], Some("12"));
    assert!(env.status.success(), "{}", stderr(&env));
    assert_eq!(env.stdout, b"Ada\n12\nfirst\nsecond\n8\nfull\n");
    let explicit = run(
        &[
            "--config",
            "app.conf",
            "show",
            "Ada",
            "Full",
            "-n",
            &count,
            "--tags",
            "third",
            "--tags=fourth",
        ],
        Some("12"),
    );
    assert!(explicit.status.success(), "{}", stderr(&explicit));
    assert_eq!(
        explicit.stdout,
        format!("Ada\n{count}\nthird\nfourth\n8\nfull\n").as_bytes()
    );
    assert_eq!(run(&["version"], None).stdout, b"1.0\n");
    let root_help = String::from_utf8(run(&["--help"], None).stdout).unwrap();
    assert!(root_help.contains("show  Show a record"));
    let show_help = String::from_utf8(run(&["show", "--help"], None).stdout).unwrap();
    assert!(show_help.contains("-n, --times"));
    assert!(show_help.contains("Simple|Full"));
    let invalid = run(&["show", "Ada", "Invalid"], None);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(stderr(&invalid).contains("Simple|Full"));
}
