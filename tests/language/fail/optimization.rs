use crate::support::{Case, Inputs, stderr};

#[test]
fn optimization_preserves_fatal_faults_after_observable_output() {
    let n = Inputs::new("optimized_fatal").next(2, 20);
    for (operation, diagnostic) in [
        ("9223372036854775807 + step", "integer overflow"),
        ("step / zero", "invalid integer division"),
    ] {
        let case = Case::new(&format!(
            "auto step = {n}\nauto zero = 0\nprintln(step)\nfor i: int in 0..2:\n\tauto unused = {operation}\nprintln(0)\n"
        ));
        let plain = case.build_and_run_at(true, "-O0");
        let optimized = case.build_and_run_at(true, "-O2");
        assert_eq!(plain.status.code(), Some(1));
        assert_eq!(plain.stdout, format!("{n}\n").as_bytes());
        assert!(stderr(&plain).contains(diagnostic), "{}", stderr(&plain));
        assert_eq!(optimized.status, plain.status);
        assert_eq!(optimized.stdout, plain.stdout);
        assert_eq!(optimized.stderr, plain.stderr);
    }
}
