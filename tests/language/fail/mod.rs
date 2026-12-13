use crate::support::{Case, Inputs, stderr};
#[test]
fn traps_checked_overflow_in_release() {
    let mut inputs = Inputs::new("overflow");
    let increment = inputs.next(1, 10_000);
    let case = Case::new(&format!(
        "var maximum: int = 9223372036854775807\nprintln(maximum + {increment})\n"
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
        "var divisor: int = 0\nprintln({value})\nprintln({value} / divisor)\n"
    ));
    let result = case.build_and_run(true);
    assert_eq!(result.status.code(), Some(1));
    assert!(stderr(&result).contains("invalid integer division"));
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        format!("{value}\n")
    );
}
