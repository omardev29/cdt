#![cfg(target_os = "linux")]

#[path = "../support/mod.rs"]
mod support;

use support::{Case, Inputs, cargo_project, stderr};

#[test]
fn exports_an_independent_offline_rust_project() {
    let mut inputs = Inputs::new("rust_export");
    let a = inputs.next(1, 100);
    let b = inputs.next(1, 100);
    let case = Case::new(&format!("var value: int = {a}\nprintln(value + {b})\n"));
    let export = case.cdt(&[
        "--script",
        "-R",
        "-verbose-rust",
        "-O2",
        "-o",
        "rust",
        "program.cdt",
    ]);
    assert!(export.status.success(), "{}", stderr(&export));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert!(source.contains(&format!("{}_i64", a + b)));
    assert!(!source.contains("checked_add"));
    assert!(source.contains("cdelta_std::console::write_stdout"));
    assert!(source.contains("// C∆ source 2:1"));
    assert!(
        !case.path("rust/target").exists(),
        "-R must stop after emission"
    );
    let native = cargo_project(&case.path("rust"));
    assert!(native.status.success(), "{}", stderr(&native));
    assert_eq!(
        String::from_utf8(native.stdout).unwrap(),
        format!("{}\n", a + b)
    );
}

#[test]
fn emits_stable_rust_and_changes_only_annotations_in_verbose_mode() {
    let mut inputs = Inputs::new("reproducible");
    let number = inputs.next(1, 99_999);
    let case = Case::new(&format!("println({number})\n"));
    for (directory, extra) in [("first", false), ("second", false), ("verbose", true)] {
        let mut args = vec!["--script", "-R", "-o", directory, "program.cdt"];
        if extra {
            args.push("-verbose-rust");
        }
        let export = case.cdt(&args);
        assert!(export.status.success(), "{}", stderr(&export));
    }
    let first = std::fs::read_to_string(case.path("first/src/main.rs")).unwrap();
    let second = std::fs::read_to_string(case.path("second/src/main.rs")).unwrap();
    let verbose = std::fs::read_to_string(case.path("verbose/src/main.rs")).unwrap();
    assert_eq!(first, second);
    let without_comments = verbose
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(first.trim_end(), without_comments);
}

#[test]
fn emits_one_evaluation_of_a_multiply_used_macro_argument() {
    let mut inputs = Inputs::new("macro_once");
    let number = inputs.next(1, 99_999);
    let case = Case::new(&format!(
        "#define TWICE(x) = x + x\nprintln(TWICE({number} * 2))\n"
    ));
    let export = case.cdt(&["--script", "-R", "-o", "rust", "program.cdt"]);
    assert!(export.status.success(), "{}", stderr(&export));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert_eq!(source.matches("checked_mul").count(), 1);
    assert!(source.contains("let v_macro_argument_"));
    let run = cargo_project(&case.path("rust"));
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, format!("{}\n", number * 4).as_bytes());
}

#[test]
fn exposes_source_mapping_and_resolved_static_values() {
    let mut inputs = Inputs::new("scalar_projection");
    let value = inputs.next(1, 1000);
    let case = Case::new(&format!(
        "constexpr size: int = {value} * 5\nprintln(size)\n"
    ));
    let export = case.cdt(&["--script", "-R", "-O0", "-o", "rust", "program.cdt"]);
    assert!(export.status.success(), "{}", stderr(&export));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    let map = std::fs::read_to_string(case.path("rust/source-map.tsv")).unwrap();
    assert!(source.contains(&format!("{}_i64", value * 5)));
    assert!(!source.contains("checked_mul"));
    let statement = source
        .lines()
        .position(|line| line.contains("write_stdout"))
        .unwrap()
        + 1;
    assert!(map.lines().any(|line| line == format!("{statement}\t2\t1")));
}

#[test]
fn emits_a_lazy_range_with_one_evaluation_per_argument() {
    let mut inputs = Inputs::new("rust_range_export");
    let start = inputs.next(20, 32);
    let delta = inputs.next(2, 8);
    let step = inputs.next(1, 3);
    let case = Case::new(&format!(
        "auto seq = range({start}, {start} - {delta}, -{step})\nfor i in seq[:]:\n\tprintln(i)\n"
    ));
    let export = case.cdt(&["--script", "-R", "-o", "rust", "program.cdt"]);
    assert!(export.status.success(), "{}", stderr(&export));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert_eq!(source.matches("checked_sub").count(), 1);
    assert!(source.contains("let mut v_seq_0: cdelta_std::range::Range"));
    assert!(source.contains(".slice(None, None, None)"));
    assert!(!source.contains("Vec"));
    let run = cargo_project(&case.path("rust"));
    assert!(run.status.success(), "{}", stderr(&run));
    let expected = (start - delta + 1..=start)
        .rev()
        .step_by(step as usize)
        .map(|value| format!("{value}\n"))
        .collect::<String>();
    assert_eq!(run.stdout, expected.as_bytes());
}

#[test]
fn emits_inferred_error_metadata_and_safe_ownership_modes() {
    let n = Inputs::new("rust_ownership").next(2, 20);
    let case = Case::new(&format!(
        "func modify(text: String) -> void:\n\ttext.append(\"!\")\nfunc fail(n: int) -> void:\n\tthrow n\nauto content = String(\"{n}\")\nmodify(content)\ntry:\n\tfail({n})\ncatch x: int:\n\tprintln(content)\nconst first: String = String(\"{n}\")\nconst alias: String = first\nprintln(first); println(alias)\n"
    ));
    let result = case.cdt(&[
        "--script",
        "-R",
        "-verbose-rust",
        "-o",
        "rust",
        "program.cdt",
    ]);
    assert!(result.status.success(), "{}", stderr(&result));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert!(source.contains("&mut String") && source.contains("// Inferred errors: int"));
    assert!(source.contains("// Read-only String ownership shared with Rc"));
    assert_eq!(source.matches("std::rc::Rc::new(").count(), 1);
    let output = cargo_project(&case.path("rust"));
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(output.stdout, format!("{n}!\n{n}\n{n}\n").as_bytes());
}

#[test]
fn preserves_source_files_and_stable_rust_through_package_resolution() {
    let n = Inputs::new("rust_modules").next(2, 20);
    let case = Case::new(&format!(
        "import values\nfunc main() -> void:\n\tprintln(values.twice({n}))\n"
    ));
    std::fs::write(
        case.path("values.cdt"),
        "export func twice(n: int) -> int:\n\treturn n * 2\n",
    )
    .unwrap();
    for dir in ["one", "two"] {
        let result = case.cdt(&["-R", "-verbose-rust", "-o", dir, "program.cdt"]);
        assert!(result.status.success(), "{}", stderr(&result));
    }
    let first = std::fs::read_to_string(case.path("one/src/main.rs")).unwrap();
    let second = std::fs::read_to_string(case.path("two/src/main.rs")).unwrap();
    assert_eq!(first, second);
    assert!(first.contains("values.cdt:2:2") && first.contains("program.cdt:3:2"));
    let map = std::fs::read_to_string(case.path("one/source-map.tsv")).unwrap();
    assert!(map.contains("cdelta_file") && map.contains("values.cdt"));
    let result = cargo_project(&case.path("one"));
    assert!(result.status.success(), "{}", stderr(&result));
    assert_eq!(result.stdout, format!("{}\n", n * 2).as_bytes());
}

#[test]
fn lowers_disjoint_writable_slices_to_checked_rust_reborrows() {
    let n = Inputs::new("rust_slices").next(2, 20);
    let case = Case::new(&format!(
        "var values: [int; 2] = [0, 0]\nmatch values.split_at(1)?:\n\tcase (left: Slice[int], right: Slice[int]):\n\t\tleft[0] = {n}\n\t\tright[0] = {n}\nprintln(values[0])\n"
    ));
    let result = case.cdt(&["--script", "-R", "-o", "rust", "program.cdt"]);
    assert!(result.status.success(), "{}", stderr(&result));
    let source = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert!(source.contains(".split_at_mut_checked("));
    assert!(!source.contains("unsafe {"));
    let output = cargo_project(&case.path("rust"));
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(output.stdout, format!("{n}\n").as_bytes());
}

#[test]
fn optional_optimizer_folds_bounded_loops_but_preserves_the_write() {
    let n = Inputs::new("bounded_loop_rust").next(5, 24);
    let source =
        format!("auto total = 0\nfor value: int in 0..{n}:\n\ttotal += value\nprintln(total)\n");
    let case = Case::new(&source);
    let plain = case.cdt(&["--script", "-R", "-O0", "-o", "plain", "program.cdt"]);
    let folded = case.cdt(&["--script", "-R", "-O2", "-o", "folded", "program.cdt"]);
    assert!(plain.status.success(), "{}", stderr(&plain));
    assert!(folded.status.success(), "{}", stderr(&folded));
    let plain = std::fs::read_to_string(case.path("plain/src/main.rs")).unwrap();
    let folded = std::fs::read_to_string(case.path("folded/src/main.rs")).unwrap();
    assert!(plain.contains("cdt_loop_") && plain.contains("checked_add"));
    assert!(!folded.contains("cdt_loop_") && !folded.contains("checked_add"));
    assert!(folded.contains(&format!("{}_i64", n * (n - 1) / 2)));
    assert!(folded.contains("write_stdout"));
}

#[test]
fn optional_range_analysis_proves_fixed_array_reads() {
    let n = Inputs::new("proven_index_rust").next(5, 24);
    let source =
        format!("var values: [int; 3] = [{n}, 3, 5]\nfor i: int in 0..3:\n\tprintln(values[i])\n");
    let case = Case::new(&source);
    let plain = case.cdt(&["--script", "-R", "-O0", "-o", "plain", "program.cdt"]);
    let folded = case.cdt(&["--script", "-R", "-O2", "-o", "folded", "program.cdt"]);
    assert!(plain.status.success(), "{}", stderr(&plain));
    assert!(folded.status.success(), "{}", stderr(&folded));
    let plain = std::fs::read_to_string(case.path("plain/src/main.rs")).unwrap();
    let folded = std::fs::read_to_string(case.path("folded/src/main.rs")).unwrap();
    assert!(plain.contains("array or slice index is out of bounds"));
    assert!(!folded.contains("array or slice index is out of bounds"));
    assert!(folded.contains("as usize") && folded.contains("cdt_loop_"));
}

#[test]
fn verbose_rust_quotes_original_lines_from_the_entry_and_imports() {
    let entry =
        "import support\nfunc main() -> void:\n\tprintln(support.answer()) // Original entry\n";
    let case = Case::new(entry);
    std::fs::write(
        case.path("support.cdt"),
        "func answer() -> int:\n\treturn 42 // Original module\n",
    )
    .unwrap();
    let output = case.cdt(&["-R", "-verbose-rust", "-o", "rust", "program.cdt"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let rust = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert!(rust.contains("program.cdt:3:2 | \tprintln(support.answer()) // Original entry"));
    assert!(rust.contains("support.cdt:2:2 | \treturn 42 // Original module"));
}

#[test]
fn named_while_limits_obey_cdt_and_cargo_optimization_profiles() {
    let n = Inputs::new("named_while_limit").next(5, 24);
    let sample = format!(
        "auto limit = {n}\nauto index = 0\nauto total = 0\nwhile index < limit:\n\ttotal += index\n\tindex += 1\nprintln(total)\n"
    );
    let case = Case::new(&sample);
    for (directory, level) in [("default", None), ("optimized", Some("-O3"))] {
        let mut arguments = vec!["--script", "-R", "-o", directory, "program.cdt"];
        arguments.extend(level);
        let output = case.cdt(&arguments);
        assert!(output.status.success(), "{}", stderr(&output));
    }
    let read = |profile: &str, file: &str| {
        std::fs::read_to_string(case.path(&format!("{profile}/{file}"))).unwrap()
    };
    let plain = read("default", "src/main.rs");
    let optimized = read("optimized", "src/main.rs");
    assert!(plain.contains("while") && plain.contains("checked_add"));
    assert!(!optimized.contains("while") && !optimized.contains("checked_add"));
    assert!(optimized.contains(&format!("{}_i64", n * (n - 1) / 2)));
    for (directory, level) in [("default", 0), ("optimized", 3)] {
        let project = read(directory, "Cargo.toml");
        assert!(project.contains(&format!("[profile.dev]\nopt-level = {level}")));
        assert!(project.contains(&format!("[profile.release]\nopt-level = {level}")));
    }
}

#[test]
fn retains_while_loops_that_exceed_the_cdt_evaluation_budget() {
    let case = Case::new(
        "auto limit = 5000\nauto position = 0\nwhile position < limit:\n\tposition += 1\nprintln(position)\n",
    );
    let output = case.cdt(&["--script", "-R", "-O3", "-o", "rust", "program.cdt"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let rust = std::fs::read_to_string(case.path("rust/src/main.rs")).unwrap();
    assert!(rust.contains("while") && rust.contains("checked_add"));
    let run = cargo_project(&case.path("rust"));
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, b"5000\n");
}

#[test]
fn exports_only_the_runtime_modules_referenced_by_rust() {
    let n = Inputs::new("runtime_features").next(1, 1000);
    for (source, features) in [
        ("auto unused = 1\n".to_owned(), None),
        (
            format!("import std.*\nprintln(\"cdelta_std::files {n}\")\n"),
            Some(r#"["console"]"#),
        ),
        (
            format!("import std.math\nprintln(math.abs(-{n}))\n"),
            Some(r#"["console"]"#),
        ),
        (
            "import std.time\nimport std.fs\ntime.sleep(0)?\n".to_owned(),
            Some(r#"["time"]"#),
        ),
        (
            format!("import std.math\nprintln(math.checked_add({n}, 1)?)\n"),
            Some(r#"["console", "math"]"#),
        ),
    ] {
        let case = Case::new(&source);
        let export = case.cdt(&["--script", "-R", "-O0", "-o", "rust", "program.cdt"]);
        assert!(export.status.success(), "{source}\n{}", stderr(&export));
        let manifest = std::fs::read_to_string(case.path("rust/Cargo.toml")).unwrap();
        if let Some(features) = features {
            assert!(
                manifest.contains(&format!("default-features = false, features = {features}")),
                "{manifest}"
            );
        } else {
            assert!(!manifest.contains("cdelta-std"), "{manifest}");
            assert!(!case.path("rust/cdelta-std").exists());
        }
        let run = cargo_project(&case.path("rust"));
        assert!(run.status.success(), "{source}\n{}", stderr(&run));
    }
}

#[test]
fn exports_each_optional_service_with_its_own_cargo_feature() {
    for (feature, source) in [
        (
            "schedule",
            "import std.schedule\nfunc main() -> void:\n\tauto timer = schedule.every(0.001)?\n\tschedule.wait(timer)\n",
        ),
        (
            "watchsys",
            "import std.watchsys\nfunc main() -> void:\n\tauto watcher = watchsys.watch(\".\")?\n\tauto changes = watchsys.poll(watcher)?\n",
        ),
        (
            "cli",
            "import std.cli\nfunc _app(flag: bool = false) -> void:\n\treturn\nfunc main() -> int:\n\treturn cli.run()\n",
        ),
    ] {
        let case = Case::new(source);
        let export = case.cdt(&["-R", "-o", "rust", "program.cdt"]);
        assert!(export.status.success(), "{source}\n{}", stderr(&export));
        let manifest = std::fs::read_to_string(case.path("rust/Cargo.toml")).unwrap();
        assert!(
            manifest.contains(&format!(
                "default-features = false, features = [{feature:?}]"
            )),
            "{manifest}"
        );
        let run = cargo_project(&case.path("rust"));
        assert!(run.status.success(), "{source}\n{}", stderr(&run));
    }
}
