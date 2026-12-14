#![cfg(target_os = "linux")]

#[path = "../support/mod.rs"]
mod support;

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use support::{Case, Inputs, stderr};

const MATH_REVISION: &str = "69902eb698d86f40dc6c84f51f4207dcd6d15e34";

fn compiler(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cdt"));
    command.current_dir(directory);
    command
}

fn cdt(directory: &Path, args: &[&str]) -> Output {
    compiler(directory).args(args).output().unwrap()
}

fn success(output: Output) -> Output {
    assert!(output.status.success(), "cdt failed:\n{}", stderr(&output));
    output
}

fn project(case: &Case, name: &str) -> PathBuf {
    let root = case.path("");
    success(cdt(&root, &["create", name]));
    root.join(name)
}

fn repository(path: &Path) -> String {
    fn git(path: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(path)
            .args([
                "-c",
                "user.name=cdt test",
                "-c",
                "user.email=cdt-test@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }
    git(path, &["init", "--quiet"]);
    git(path, &["add", "."]);
    git(path, &["commit", "--quiet", "-m", "Fixture"]);
    git(path, &["rev-parse", "HEAD"])
}

fn executable(root: &Path) -> Output {
    success(
        Command::new(root.join("consumer"))
            .current_dir(root)
            .output()
            .unwrap(),
    )
}

#[test]
fn creates_distinct_application_and_library_templates_without_overwriting() {
    let case = Case::new("");
    let application = project(&case, "example_app");
    success(cdt(&application, &["--release", "-o", "consumer"]));
    assert_eq!(
        executable(&application).stdout,
        b"Hello from C\xe2\x88\x86\n"
    );
    let lib = case.path("fixture_lib");
    success(cdt(&case.path(""), &["create", "--lib", "fixture_lib"]));
    assert!(lib.join("src/lib.cdt").is_file());
    success(cdt(&lib, &["--check"]));
    let before = fs::read(lib.join("cdt.toml")).unwrap();
    let repeated = cdt(&case.path(""), &["create", "--lib", "fixture_lib"]);
    assert!(!repeated.status.success());
    assert_eq!(fs::read(lib.join("cdt.toml")).unwrap(), before);
}

fn use_extended_math(command: &str) {
    let case = Case::new("");
    let root = project(&case, "math_application");
    let number = Inputs::new(command).next(2, 20);
    fs::write(root.join("src/main.cdt"), format!(
        "import extended_math as math\nfunc main() -> void:\n\tprintln(math.hypot(3.0, 4.0))\n\tprintln(math.gcd({number} * 2, {number}))\n\tprintln(math.almost_equal(math.sin(math.PI / 6.0), 0.5, 1e-10, 1e-10))\n\tprintln(math.almost_equal(math.gamma(6.0), 120.0, 1e-10, 1e-10))\n"
    )).unwrap();
    success(cdt(
        &root,
        &[command, "omardev29/extended_math", "--rev", MATH_REVISION],
    ));
    let lock = fs::read_to_string(root.join("cdt.lock")).unwrap();
    assert!(lock.contains(MATH_REVISION));
    let arguments = ["--locked", "--release", "-o", "consumer"];
    if command == "vendor" {
        assert!(root.join("vendor/extended_math/src/trig.cdt").is_file());
        fs::remove_dir_all(root.join(".cdt")).unwrap();
        let tools = case.path("offline-tools");
        fs::create_dir(&tools).unwrap();
        let git = tools.join("git");
        fs::write(
            &git,
            "#!/bin/sh\necho 'Git is disabled during vendored builds' >&2\nexit 97\n",
        )
        .unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        let paths = std::iter::once(tools)
            .chain(env::split_paths(&env::var_os("PATH").unwrap()).collect::<Vec<_>>());
        success(
            compiler(&root)
                .env("PATH", env::join_paths(paths).unwrap())
                .env("CARGO_NET_OFFLINE", "true")
                .args(arguments)
                .output()
                .unwrap(),
        );
        assert!(!root.join(".cdt/git").exists());
    } else {
        assert!(!root.join("vendor").exists());
        success(cdt(&root, &arguments));
    }
    assert_eq!(
        executable(&root).stdout,
        format!("5\n{number}\ntrue\ntrue\n").as_bytes()
    );
}

#[test]
fn created_application_adds_the_real_extended_math_repository() {
    use_extended_math("add");
}

#[test]
fn created_application_vendors_the_real_extended_math_and_builds_offline() {
    use_extended_math("vendor");
}

#[test]
fn vendors_a_shared_local_dependency_and_preserves_a_conditional_edge() {
    let case = Case::new("");
    let root = project(&case, "consumer_app");
    let upstream = case.path("upstream");
    success(cdt(&case.path(""), &["create", "--lib", "upstream"]));
    success(cdt(&upstream, &["create", "--lib", "core"]));
    fs::write(upstream.join("cdt.toml"),
        "[package]\nname = 'upstream'\n[dependencies.cdelta.first]\npath = 'core'\n[dependencies.cdelta.second]\npath = 'core'\nprofile = 'release'\n").unwrap();
    fs::write(upstream.join("src/lib.cdt"),
        "import first\n#if __RELEASE__\nimport second\n#endif\nexport func answer(n: int) -> int:\n\tauto total = first.double(n)\n\t#if __RELEASE__\n\ttotal += second.double(1)\n\t#endif\n\treturn total\n").unwrap();
    repository(&upstream);
    success(cdt(&root, &["vendor", "../upstream"]));
    let staged = root.join("vendor/.cdt");
    assert_eq!(fs::read_dir(staged).unwrap().count(), 1);
    fs::write(
        root.join("src/main.cdt"),
        "import upstream\nfunc main() -> void:\n\tprintln(upstream.answer(21))\n",
    )
    .unwrap();
    fs::remove_dir_all(root.join(".cdt")).unwrap();
    success(cdt(&root, &["--locked", "-o", "consumer"]));
    assert_eq!(executable(&root).stdout, b"42\n");
    success(cdt(&root, &["--locked", "--release", "-o", "consumer"]));
    assert_eq!(executable(&root).stdout, b"44\n");
}

#[test]
fn reuses_a_pin_and_updates_only_to_an_explicit_revision() {
    let case = Case::new("");
    let root = project(&case, "consumer_app");
    let upstream = case.path("fixture");
    success(cdt(&case.path(""), &["create", "--lib", "fixture"]));
    let old = repository(&upstream);
    success(cdt(&root, &["add", "../fixture"]));
    fs::write(
        upstream.join("src/lib.cdt"),
        "export func double(n: int) -> int:\n\treturn n * 3\n",
    )
    .unwrap();
    let new = repository(&upstream);
    success(cdt(&root, &["add", "../fixture"]));
    let path = root.join("cdt.lock");
    assert!(fs::read_to_string(&path).unwrap().contains(&old));
    success(cdt(&root, &["add", "../fixture", "--rev", &new]));
    assert!(fs::read_to_string(path).unwrap().contains(&new));
}

#[test]
fn failed_install_leaves_manifest_lock_and_vendor_unchanged() {
    let case = Case::new("");
    let root = project(&case, "consumer_app");
    let upstream = case.path("broken");
    success(cdt(&case.path(""), &["create", "--lib", "broken"]));
    fs::write(
        upstream.join("src/lib.cdt"),
        "export func broken() -> int:\n\treturn true\n",
    )
    .unwrap();
    repository(&upstream);
    success(cdt(&root, &["--check"]));
    let manifest = fs::read(root.join("cdt.toml")).unwrap();
    let lock = fs::read(root.join("cdt.lock")).unwrap();
    let rejected = cdt(&root, &["vendor", "../broken"]);
    assert!(!rejected.status.success());
    assert!(stderr(&rejected).contains("expected int, found bool"));
    assert_eq!(fs::read(root.join("cdt.toml")).unwrap(), manifest);
    assert_eq!(fs::read(root.join("cdt.lock")).unwrap(), lock);
    assert!(!root.join("vendor").exists());
}

#[test]
fn cached_and_vendored_aliases_share_nominal_types_at_the_same_commit() {
    let case = Case::new("");
    let root = project(&case, "consumer_app");
    let upstream = case.path("fixture");
    success(cdt(&case.path(""), &["create", "--lib", "fixture"]));
    fs::write(
        upstream.join("src/lib.cdt"),
        concat!(
            "export class Reading:\n\tvar value: int = 0\n",
            "\tfunc _init(n: int) -> void:\n\t\tvalue = n\n",
            "export func read(item: Reading) -> int:\n\treturn item.value\n"
        ),
    )
    .unwrap();
    let revision = repository(&upstream);
    success(cdt(
        &root,
        &["add", "../fixture", "--as", "cached", "--rev", &revision],
    ));
    success(cdt(
        &root,
        &["vendor", "../fixture", "--as", "local", "--rev", &revision],
    ));
    fs::write(root.join("src/main.cdt"), "import cached\nimport local\nfunc main() -> void:\n\tauto item = local.Reading.new(42)\n\tprintln(cached.read(item))\n").unwrap();
    success(cdt(&root, &["--locked", "--release", "-o", "consumer"]));
    assert_eq!(executable(&root).stdout, b"42\n");
}
