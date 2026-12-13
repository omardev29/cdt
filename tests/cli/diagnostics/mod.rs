use crate::support::{Case, Inputs, stderr};

#[test]
fn underlines_names_and_suggests_visible_corrections() {
    let mut inputs = Inputs::new("diagnostic_typo");
    let n = inputs.next(1, 1000);
    for (source, script, location, spelling, suggestion) in [
        (
            format!("fucn main() -> void:\n\tprintln({n})\n"),
            false,
            ":1:1:",
            "^~~~",
            "func",
        ),
        (
            format!("vra value: int = {n}\n"),
            true,
            ":1:1:",
            "^~~",
            "var",
        ),
        (
            format!("pritnln({n})\n"),
            true,
            ":1:1:",
            "^~~~~~~",
            "println",
        ),
        (
            format!("auto sequence = rnage(0, {n}, 2)\n"),
            true,
            ":1:17:",
            "^~~~~",
            "range",
        ),
        (
            format!("auto tally = {n}\nprintln(talyl)\n"),
            true,
            ":2:9:",
            "^~~~~",
            "tally",
        ),
        (
            format!("var shown: bol = {n}\n"),
            true,
            ":1:12:",
            "^~~",
            "bool",
        ),
        (
            format!("println(range({n}).stpe)\n"),
            true,
            ":1:",
            "^~~~",
            "step",
        ),
    ] {
        let mut args = vec!["--check", "program.cdt"];
        if script {
            args.push("--script");
        }
        let result = Case::new(&source).cdt(&args);
        let report = stderr(&result);
        assert!(!result.status.success());
        assert!(report.contains(location), "{source}\n{report}");
        assert!(report.contains(spelling), "{source}\n{report}");
        assert!(
            report.contains(&format!("did you mean '{suggestion}'?")),
            "{source}\n{report}"
        );
    }
}

#[test]
fn explains_an_ended_scope_and_points_to_its_declaration() {
    let result = Case::new("if true:\n\tauto score = 7\nprintln(score)\n").cdt(&[
        "--check",
        "--script",
        "program.cdt",
    ]);
    let report = stderr(&result);
    assert!(!result.status.success());
    assert!(
        report.contains(":3:9: error: binding 'score' is out of scope"),
        "{report}"
    );
    assert!(report.contains("program.cdt:2:7:"), "{report}");
    assert!(report.contains("no longer visible here"), "{report}");
}

#[test]
fn limits_reports_and_omits_ambiguous_suggestions() {
    let mut inputs = Inputs::new("diagnostic_limit");
    let count = inputs.next(8, 20);
    let source = "pritnln(1)\n".repeat(count as usize);
    let result = Case::new(&source).cdt(&["--check", "--script", "program.cdt"]);
    let report = stderr(&result);
    assert_eq!(report.matches(": error:").count(), 5, "{report}");
    assert!(
        report.contains(&format!("{} more errors", count - 5)),
        "{report}"
    );

    let result = Case::new("auto cast = 0; auto most = 0\nprintln(cost)\n").cdt(&[
        "--check",
        "--script",
        "program.cdt",
    ]);
    let report = stderr(&result);
    assert!(report.contains("unknown binding 'cost'"), "{report}");
    assert!(!report.contains("did you mean"), "{report}");
}

#[test]
fn skips_a_broken_headers_body_and_reports_the_next_independent_error() {
    let source = "for i range(5):\n\tbroken_inside()\n\tif true:\n\t\talso_broken()\npritnln(1)\n";
    let result = Case::new(source).cdt(&["--check", "--script", "program.cdt"]);
    let report = stderr(&result);
    assert!(!result.status.success());
    assert_eq!(report.matches(": error:").count(), 2, "{report}");
    assert!(report.contains("expected 'in'"), "{report}");
    assert!(report.contains("did you mean 'println'?"), "{report}");
    assert!(!report.contains("broken_inside"), "{report}");
}

#[test]
fn points_into_a_macro_body_and_keeps_the_call_site_and_hint() {
    let source = "#define SERIES(n) = rnage(0, n, 2)\nauto s = SERIES(7)\n";
    let result = Case::new(source).cdt(&["--check", "--script", "program.cdt"]);
    let report = stderr(&result);
    assert!(!result.status.success());
    assert!(report.contains("program.cdt:1:21: error:"), "{report}");
    assert!(
        report.contains("program.cdt:2:10: in expansion of 'SERIES'"),
        "{report}"
    );
    assert!(report.contains("did you mean 'range'?"), "{report}");
}

#[test]
fn explains_that_auto_is_local_in_executable_source() {
    for prefix in ["", "inline "] {
        let source = format!("{prefix}auto tally = 1\nfunc main() -> void:\n\tprintln(tally)\n");
        let result = Case::new(&source).cdt(&["--check", "program.cdt"]);
        assert!(!result.status.success());
        assert!(stderr(&result).contains("'auto' declares local variables"));
    }
}
