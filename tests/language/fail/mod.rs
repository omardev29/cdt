use crate::support::{Case, Inputs, stderr};
#[test]
fn traps_checked_overflow_in_release() {
    let mut inputs = Inputs::new("overflow");
    let increment = inputs.next(1, 10_000);
    let case = Case::new(&format!(
        "func overflow(step: int) -> int:\n\treturn 9223372036854775807 + step\nprintln(overflow(random({increment}, {increment})))\n"
    ));
    let output = case.build_and_run(true);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("integer overflow"));
    assert!(output.stdout.is_empty());
}

#[test]
fn traps_a_runtime_zero_divisor_without_losing_previous_output() {
    let mut inputs = Inputs::new("runtime_divisor");
    let value = inputs.next(1, 200);
    let case = Case::new(&format!(
        "var divisor: int = random(0, 0)\nprintln({value})\nprintln({value} / divisor)\n"
    ));
    let result = case.build_and_run(true);
    assert_eq!(result.status.code(), Some(1));
    assert!(stderr(&result).contains("invalid integer division"));
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        format!("{value}\n")
    );
}

#[test]
fn rejects_fractional_and_unrepresentable_runtime_conversions() {
    let mut generator = Inputs::new("lossy_conversion");
    let offset = generator.next(1, 76);
    for source in [
        format!("println(convert({offset}.5, int)?)\n"),
        format!("println(convert({}, u8)?)\n", 255 + offset),
        "println(convert(u, float)?)\n".to_string(),
        "println(convert(18446744073709551616.0, u64)?)\n".to_string(),
    ] {
        let case = Case::new(&format!("const u: u64 = 18446744073709551615\n{source}"));
        let output = case.build_and_run(true);
        assert_eq!(output.status.code(), Some(1), "{source}");
        assert!(stderr(&output).contains("conversion would change the numeric value"));
    }
}

#[test]
fn keeps_shift_width_and_power_checks_in_release() {
    let mut generator = Inputs::new("runtime_shifts");
    let offset = generator.next(1, 250);
    for (source, message) in [
        (
            format!(
                "var count: int = {} + random(0, 0)\nvar n: u8 = 2\nprintln(n << count)\n",
                8 + offset
            ),
            "shift distance",
        ),
        (
            format!("var power: int = -{offset} + random(0, 0)\nprintln(2 ** power)\n"),
            "invalid power exponent",
        ),
        (
            format!(
                "func cube(base: i8) -> i8:\n\treturn base ** 3\nprintln(cube(convert({} + random(0, 0), i8)?))\n",
                6 + offset % 20
            ),
            "integer overflow",
        ),
    ] {
        let case = Case::new(&source);
        let output = case.build_and_run(true);
        assert_eq!(output.status.code(), Some(1), "{source}");
        assert!(stderr(&output).contains(message), "{}", stderr(&output));
    }
}

mod ranges;

mod functions;

mod packages;

mod ownership;

mod collections;

mod library;

mod classes;

mod optimization;
