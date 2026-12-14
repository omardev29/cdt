use std::{fs, path::Path, process::Command};

use crate::support::{Case, Inputs, stderr};

fn package(
    name: &str,
    program: impl FnOnce(i64) -> String,
    files: &[(&str, &str)],
    want: impl FnOnce(i64) -> String,
) {
    let n = Inputs::new(name).next(2, 20);
    let case = Case::new(&program(n));
    for (path, contents) in files {
        write(&case, path, contents);
    }
    let output = case.build_and_run(false);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(output.stdout, format!("{}\n", want(n)).as_bytes());
}

fn write(case: &Case, path: &str, contents: &str) {
    let path = case.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

const VALUES: &str = "export const offset: int = 2\nconst internal: int = 7\nexport func shift(n: int) -> int:\n\treturn n + offset\n";
const DEPENDENCY: &[(&str, &str)] = &[
    (
        "cdt.toml",
        "[package]\nstandard = 2027\n[dependencies.cdelta.math]\npath = 'vendor/math'\n",
    ),
    ("vendor/math/cdt.toml", "[package]\nstandard = 2027\n"),
    ("vendor/math/src/lib.cdt", VALUES),
];

#[test]
fn qualifies_a_module_function() {
    package(
        "module_qualified",
        |n| format!("import values\nfunc main() -> void:\n\tprintln(values.shift({n}))\n"),
        &[("values.cdt", VALUES)],
        |n| (n + 2).to_string(),
    );
}

#[test]
fn renames_a_module_import() {
    package(
        "module_alias",
        |n| format!("import values as v\nfunc main() -> void:\n\tprintln(v.shift({n}))\n"),
        &[("values.cdt", VALUES)],
        |n| (n + 2).to_string(),
    );
}

#[test]
fn renames_an_explicit_member_import() {
    package(
        "module_member_alias",
        |n| {
            format!(
                "import values.shift as increase\nfunc main() -> void:\n\tprintln(increase({n}))\n"
            )
        },
        &[("values.cdt", VALUES)],
        |n| (n + 2).to_string(),
    );
}

#[test]
fn sees_internal_values_in_the_same_package() {
    package(
        "module_internal_value",
        |n| format!("import values.internal\nfunc main() -> void:\n\tprintln(internal + {n})\n"),
        &[("values.cdt", VALUES)],
        |n| (n + 7).to_string(),
    );
}

#[test]
fn star_imports_exported_functions() {
    package(
        "module_star",
        |n| {
            format!("import values as *\nfunc main() -> void:\n\tprintln(shift({n})); shift({n})\n")
        },
        &[("values.cdt", VALUES)],
        |n| (n + 2).to_string(),
    );
}

#[test]
fn derives_an_alias_from_module_using() {
    package(
        "module_using",
        |n| {
            format!(
                "import values\nusing values.shift\nfunc main() -> void:\n\tprintln(shift({n}))\n"
            )
        },
        &[("values.cdt", VALUES)],
        |n| (n + 2).to_string(),
    );
}

#[test]
fn scopes_using_to_the_inner_block() {
    package(
        "local_using",
        |n| {
            format!(
                "import values\nfunc main() -> void:\n\tif true:\n\t\tusing values.shift\n\t\tprintln(shift({n}))\n\tauto shift = {n}\n\tprintln(shift)\n"
            )
        },
        &[("values.cdt", VALUES)],
        |n| format!("{}\n{n}", n + 2),
    );
}

#[test]
fn supports_reexported_functions() {
    package(
        "module_reexport",
        |n| format!("import facade.shift\nfunc main() -> void:\n\tprintln(shift({n}))\n"),
        &[
            ("values.cdt", VALUES),
            ("facade.cdt", "import values\nexport using values.shift\n"),
        ],
        |n| (n + 2).to_string(),
    );
}

#[test]
fn supports_nested_module_paths() {
    package(
        "nested_modules",
        |n| format!("import parent.child\nfunc main() -> void:\n\tprintln(child.shift({n}))\n"),
        &[("parent/child.cdt", VALUES)],
        |n| (n + 2).to_string(),
    );
}

#[test]
fn imports_a_package_root_module() {
    package(
        "local_package",
        |n| format!("import math\nfunc main() -> void:\n\tprintln(math.shift({n}))\n"),
        DEPENDENCY,
        |n| (n + 2).to_string(),
    );
}

#[test]
fn imports_only_the_exported_overload_across_packages() {
    let files = [
        DEPENDENCY[0],
        DEPENDENCY[1],
        (
            "vendor/math/src/lib.cdt",
            "export func value(x: u8) -> int:\n\treturn 1\nfunc value(x: int) -> int:\n\treturn 2\n",
        ),
    ];
    package(
        "public_overload",
        |n| format!("import math.value\nfunc main() -> void:\n\tprintln(value({n}))\n"),
        &files,
        |_| "1".into(),
    );
}

#[test]
fn permits_recursive_calls_across_module_cycles() {
    let files = [
        (
            "even.cdt",
            "import odd\nexport func even(n: int) -> bool:\n\treturn true if n == 0 else odd.odd(n - 1)\n",
        ),
        (
            "odd.cdt",
            "import even\nexport func odd(n: int) -> bool:\n\treturn false if n == 0 else even.even(n - 1)\n",
        ),
    ];
    package(
        "module_cycle",
        |n| format!("import even\nfunc main() -> void:\n\tprintln(even.even({n}))\n"),
        &files,
        |n| (n % 2 == 0).to_string(),
    );
}

#[test]
fn initializes_cross_module_dependencies_before_consumers() {
    let files = [
        (
            "first.cdt",
            "import second\nexport const VALUE: int = second.fetch() + 1\n",
        ),
        (
            "second.cdt",
            "export func fetch() -> int:\n\treturn VALUE\nconst VALUE: int = init()\nfunc init() -> int:\n\treturn 20\n",
        ),
    ];
    package(
        "value_initialization",
        |n| format!("import first\nfunc main() -> void:\n\tprintln(first.VALUE + {n})\n"),
        &files,
        |n| (21 + n).to_string(),
    );
}

#[test]
fn activates_dependencies_bound_to_the_release_profile() {
    let files = [
        (
            "cdt.toml",
            "[dependencies.cdelta.math]\npath = 'vendor/math'\nprofile = 'release'\n",
        ),
        DEPENDENCY[1],
        DEPENDENCY[2],
    ];
    package(
        "release_dependency",
        |n| {
            format!(
                "#if __RELEASE__\nimport math\n#endif\nfunc main() -> void:\n\tprintln(math.shift({n}))\n"
            )
        },
        &files,
        |n| (n + 2).to_string(),
    );
}

#[test]
fn selects_a_manifest_flag_without_inheriting_it_in_dependencies() {
    let files = [
        (
            "cdt.toml",
            "[cfg]\nFEATURE = true\n[dependencies.cdelta.math]\npath = 'vendor/math'\ncfg = 'FEATURE'\n",
        ),
        ("vendor/math/cdt.toml", "[cfg]\nFEATURE = false\n"),
        (
            "vendor/math/src/lib.cdt",
            "#if FEATURE\nexport const value: int = 80\n#else\nexport const value: int = 7\n#endif\n",
        ),
    ];
    package(
        "dependency_flags",
        |n| format!("import math\nfunc main() -> void:\n\tprintln(math.value + {n})\n"),
        &files,
        |n| (n + 7).to_string(),
    );
}

#[test]
fn uses_a_manifest_entry_when_the_cli_receives_no_file() {
    let n = Inputs::new("manifest_entry").next(2, 20);
    let case = Case::new("");
    write(&case, "cdt.toml", "[package]\nentry = 'src/start.cdt'\n");
    write(
        &case,
        "src/start.cdt",
        &format!("func main() -> void:\n\tprintln({n})\n"),
    );
    let built = case.cdt(&["--release", "-o", "manifest-program"]);
    assert!(built.status.success(), "{}", stderr(&built));
    assert_eq!(
        Command::new(case.path("manifest-program"))
            .output()
            .unwrap()
            .stdout,
        format!("{n}\n").as_bytes()
    );
}

#[test]
fn builds_a_dependency_pinned_to_a_local_git_commit() {
    let n = Inputs::new("git_package").next(2, 20);
    let case = Case::new(&format!(
        "import math\nfunc main() -> void:\n\tprintln(math.shift({n}))\n"
    ));
    write(&case, "origin/cdt.toml", "[package]\nstandard = 2027\n");
    write(&case, "origin/src/lib.cdt", VALUES);
    let origin = case.path("origin");
    git(&origin, &["init", "--quiet"]);
    git(&origin, &["add", "."]);
    git(
        &origin,
        &[
            "-c",
            "user.name=Cdt Test",
            "-c",
            "user.email=cdt@example.invalid",
            "commit",
            "-m",
            "Pinned",
        ],
    );
    let revision = git(&origin, &["rev-parse", "HEAD"]);
    write(
        &case,
        "cdt.toml",
        &format!(
            "[dependencies.cdelta.math]\ngit = './origin'\nrev = '{}'\n",
            revision.trim()
        ),
    );
    let output = case.build_and_run(false);
    assert_eq!(
        output.stdout,
        format!("{}\n", n + 2).as_bytes(),
        "{}",
        stderr(&output)
    );
    let checked = case.cdt(&["--release", "--check", "--locked", "program.cdt"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
}

fn git(path: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(path)
        .arg("-c")
        .arg("core.hooksPath=/dev/null")
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn imports_nested_module_wildcards_into_the_same_namespace() {
    package(
        "nested_namespace_wildcard",
        |n| format!("import parent.child.*\nfunc main() -> void:\n\tprintln(child.shift({n}))\n"),
        &[("parent/child.cdt", VALUES)],
        |n| (n + 2).to_string(),
    );
}

#[test]
fn imports_a_file_wildcard_as_its_own_namespace() {
    package(
        "file_namespace_wildcard",
        |n| format!("import values.*\nfunc main() -> void:\n\tprintln(values.shift({n}))\n"),
        &[("values.cdt", VALUES)],
        |n| (n + 2).to_string(),
    );
}
