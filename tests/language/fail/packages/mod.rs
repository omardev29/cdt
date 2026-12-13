use std::fs;

use crate::support::{Case, stderr};

fn write(case: &Case, path: &str, content: &str) {
    let path = case.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn rejects_stale_locks_before_export_and_keeps_multiple_profiles() {
    let case = Case::new("func main() -> void:\n\tprintln(1)\n");
    write(&case, "cdt.toml", "[package]\nstandard = 2027\n");
    let missing = case.cdt(&["--locked", "-R", "-o", "missing", "program.cdt"]);
    assert!(!missing.status.success() && !case.path("missing").exists());
    for flags in [&[][..], &["--release"][..]] {
        let mut args = vec!["--check", "program.cdt"];
        args.extend_from_slice(flags);
        let result = case.cdt(&args);
        assert!(result.status.success(), "{}", stderr(&result));
    }
    for flags in [&[][..], &["--release"][..]] {
        let mut args = vec!["--locked", "--check", "program.cdt"];
        args.extend_from_slice(flags);
        let result = case.cdt(&args);
        assert!(result.status.success(), "{}", stderr(&result));
    }
    write(
        &case,
        "cdt.toml",
        "[dependencies.cdelta.lib]\npath = 'vendor/lib'\n",
    );
    write(&case, "vendor/lib/cdt.toml", "");
    let stale = case.cdt(&["--locked", "-R", "-o", "stale", "program.cdt"]);
    assert!(!stale.status.success() && !case.path("stale").exists());
    assert!(stderr(&stale).contains("missing or stale"));
}

#[test]
fn refuses_internal_access_across_package_boundaries() {
    let case = Case::new("import dep.hidden\nfunc main() -> void:\n\tprintln(hidden)\n");
    write(
        &case,
        "cdt.toml",
        "[dependencies.cdelta.dep]\npath = 'vendor/dep'\n",
    );
    write(&case, "vendor/dep/cdt.toml", "");
    write(&case, "vendor/dep/lib.cdt", "const hidden: int = 1\n");
    let result = case.cdt(&["--check", "program.cdt"]);
    assert!(stderr(&result).contains("member 'hidden' is not visible"));
}

#[test]
fn reports_initialization_cycles_at_their_source() {
    let case = Case::new("import a\nfunc main() -> void:\n\tprintln(a.x)\n");
    write(&case, "a.cdt", "import b\nexport const x: int = b.y\n");
    write(&case, "b.cdt", "import a\nexport const y: int = a.x\n");
    let result = case.cdt(&["--check", "program.cdt"]);
    let report = stderr(&result);
    assert!(report.contains("value initialization cycle"), "{report}");
    assert!(
        report.contains("b.cdt:2:8") || report.contains("a.cdt:2:8"),
        "{report}"
    );
}

#[test]
fn checks_each_packages_edition_independently() {
    let case = Case::new("func main() -> void:\n\tprintln(1)\n");
    write(&case, "cdt.toml", "[package]\nstandard = 2040\n");
    let default = case.cdt(&["--check", "program.cdt"]);
    assert!(stderr(&default).contains("unsupported standard 2040"));
    let override_entry = case.cdt(&["-std=2027", "--check", "program.cdt"]);
    assert!(
        override_entry.status.success(),
        "{}",
        stderr(&override_entry)
    );
    write(
        &case,
        "cdt.toml",
        "[dependencies.cdelta.dep]\npath = 'vendor/dep'\n",
    );
    write(&case, "vendor/dep/cdt.toml", "[package]\nstandard = 2040\n");
    let dependency = case.cdt(&["-std=2027", "--check", "program.cdt"]);
    let report = stderr(&dependency);
    assert!(
        report.contains("vendor/dep/cdt.toml") && report.contains("unsupported standard 2040"),
        "{report}"
    );
}

#[test]
fn points_to_the_imported_file_for_a_semantic_error() {
    let case = Case::new("import values\nfunc main() -> void:\n\tprintln(values.bad())\n");
    write(
        &case,
        "values.cdt",
        "export func bad() -> int:\n\treturn false\n",
    );
    let result = case.cdt(&["--check", "program.cdt"]);
    let report = stderr(&result);
    assert!(
        report.contains("values.cdt:2:9: error: expected int"),
        "{report}"
    );
}

#[test]
fn rejects_package_cycles_with_their_paths() {
    let case = Case::new("func main() -> void:\n\tprintln(1)\n");
    write(
        &case,
        "cdt.toml",
        "[dependencies.cdelta.dep]\npath = 'vendor/dep'\n",
    );
    write(
        &case,
        "vendor/dep/cdt.toml",
        "[dependencies.cdelta.root]\npath = '../..'\n",
    );
    let result = case.cdt(&["--check", "program.cdt"]);
    assert!(stderr(&result).contains("package dependency cycle"));
}
