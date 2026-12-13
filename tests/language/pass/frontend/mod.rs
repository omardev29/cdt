use crate::support::{Case, Inputs, stderr};

fn values(
    name: &str,
    program: impl FnOnce(i64, i64) -> String,
    expected: impl FnOnce(i64, i64) -> String,
) {
    let mut inputs = Inputs::new(name);
    let a = inputs.next(1, 200);
    let b = inputs.next(201, 400);
    inputs.expect(&program(a, b), true, &format!("{}\n", expected(a, b)), 0);
}

#[test]
fn selects_a_source_defined_flag() {
    values(
        "define_true",
        |a, b| format!("#define PICK 1\n#if PICK\nprintln({a})\n#else\nprintln({b})\n#endif\n"),
        |a, _| a.to_string(),
    );
}

#[test]
fn separates_flag_presence_from_its_value() {
    values(
        "define_false",
        |a, b| {
            format!(
                "#define PICK 0\n#if defined(PICK) && !PICK\nprintln({a})\n#else\nprintln({b})\n#endif\n"
            )
        },
        |a, _| a.to_string(),
    );
}

#[test]
fn permits_guarding_an_absent_flag() {
    values(
        "flag_absent",
        |a, b| {
            format!("#if defined(ABSENT) && ABSENT\nprintln({b})\n#else\nprintln({a})\n#endif\n")
        },
        |a, _| a.to_string(),
    );
}

#[test]
fn selects_the_first_eligible_elif() {
    values(
        "elif",
        |a, b| {
            format!(
                "#if __WIN32__\nprintln({b})\n#elif __UNIX__\nprintln({a})\n#elif true\nprintln({b})\n#endif\n"
            )
        },
        |a, _| a.to_string(),
    );
}

#[test]
fn handles_nested_conditional_directives_inside_a_block() {
    values(
        "nested",
        |a, b| {
            format!(
                "if true:\n\t#if __UNIX__\n\t#if __RELEASE__\n\tprintln({a})\n\t#else\n\tprintln({b})\n\t#endif\n\t#endif\n"
            )
        },
        |a, _| a.to_string(),
    );
}

#[test]
fn ignores_definitions_in_inactive_branches() {
    values(
        "inactive_definition",
        |a, b| {
            format!(
                "#if false\n#define PICK 1\n#endif\n#if defined(PICK)\nprintln({b})\n#else\nprintln({a})\n#endif\n"
            )
        },
        |a, _| a.to_string(),
    );
}

#[test]
fn skips_non_language_tokens_in_inactive_branches() {
    values(
        "inactive_body",
        |a, b| format!("#if false\n{b} @ intentionally not parsed\n#else\nprintln({a})\n#endif\n"),
        |a, _| a.to_string(),
    );
}

#[test]
fn ignores_directive_markers_in_comments_and_strings() {
    values(
        "hidden_markers",
        |a, _| format!("/*\n#if false\n*/\nprintln(\"#endif {a}\")\n"),
        |a, _| format!("#endif {a}"),
    );
}

#[test]
fn supports_expression_continuation_across_indentation() {
    values(
        "continuation",
        |a, b| format!("if true:\n\tprintln(\n  {a} +\n\t\t{b}\n )\n"),
        |a, b| (a + b).to_string(),
    );
}

#[test]
fn resolves_macros_in_their_definition_scope() {
    values(
        "scope",
        |a, b| {
            format!(
                "const offset: int = {a}\n#define MIX(x) = x + offset\nif true:\n\tvar offset: int = {b}\n\tprintln(MIX(offset))\n"
            )
        },
        |a, b| (a + b).to_string(),
    );
}

#[test]
fn resolves_a_macro_parameter_ahead_of_a_module_binding() {
    values(
        "parameter_shadow",
        |a, b| {
            format!(
                "const value: int = {b}\n#define TWICE(value) = value + value\nprintln(TWICE({a}))\n"
            )
        },
        |a, _| (a * 2).to_string(),
    );
}

#[test]
fn composes_macros_with_earlier_definitions() {
    values(
        "macro_composition",
        |a, b| {
            format!(
                "#define DOUBLE(x) = x + x\n#define SCALE(x) = DOUBLE(x) + {b}\nprintln(SCALE({a}))\n"
            )
        },
        |a, b| (2 * a + b).to_string(),
    );
}

#[test]
fn specializes_one_macro_for_distinct_types() {
    values(
        "macro_types",
        |a, _| format!("#define ID(x) = x\nprint(ID(true)); print(\":\"); println(ID({a}))\n"),
        |a, _| format!("true:{a}"),
    );
}

#[test]
fn tests_macro_presence_without_expanding_the_body() {
    values(
        "macro_presence",
        |a, b| {
            format!(
                "#define VALUE(x) = invalid_name + x\n#if defined(VALUE)\nprintln({a})\n#else\nprintln({b})\n#endif\n"
            )
        },
        |a, _| a.to_string(),
    );
}

#[test]
fn expands_macro_arguments_inside_ordinary_expressions() {
    values(
        "macro_operand",
        |a, b| format!("#define TWICE(x) = x + x\nprintln({a} * TWICE({b} - 1))\n"),
        |a, b| (a * 2 * (b - 1)).to_string(),
    );
}

#[test]
fn resolves_an_optional_module_constant_in_main() {
    let mut inputs = Inputs::new("module_constant");
    let number = inputs.next(1, 99_999);
    let source = format!(
        "const offset: int = {number}\n#define ADJUST(x) = offset + x\nfunc main() -> void:\n\tprintln(ADJUST(2))\n"
    );
    inputs.expect(&source, false, &format!("{}\n", number + 2), 0);
}

#[test]
fn cli_flags_override_a_nearby_manifest() {
    let mut inputs = Inputs::new("manifest");
    let value = inputs.next(1, 9999);
    let case = Case::new(&format!(
        "#if TRACE\nprintln({value})\n#else\nprintln(0)\n#endif\n"
    ));
    std::fs::write(case.path("cdt.toml"), "[cfg]\nTRACE = false\n").unwrap();
    let output = case.cdt(&[
        "--script",
        "--release",
        "--cfg",
        "TRACE=true",
        "program.cdt",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let native = std::process::Command::new(case.path("program"))
        .output()
        .unwrap();
    assert!(native.status.success());
    assert_eq!(native.stdout, format!("{value}\n").as_bytes());
}
