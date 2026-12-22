use crate::support::{Case, Inputs, stderr};

#[test]
fn optimization_preserves_fatal_faults_after_observable_output() {
    let n = Inputs::new("optimized_fatal").next(2, 20);
    for (operation, diagnostic) in [
        ("9223372036854775807 + step", "integer overflow"),
        ("step / zero", "invalid integer division"),
    ] {
        let case = Case::new(&format!(
            "auto step = random({n}, {n})\nauto zero = random(0, 0)\nprintln(step)\nfor i: int in 0..2:\n\tauto unused = {operation}\nprintln(0)\n"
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

#[test]
fn rejects_proven_integer_overflow_at_every_optimization_level() {
    let n = Inputs::new("static_overflow").next(2, 20);
    for source in [
        format!("var maximum: int = 9223372036854775807\nprintln(maximum + {n})\n"),
        format!("var small: u8 = 255\nsmall += {n}\n"),
        "var minimum: int = -9223372036854775808\nprintln(-minimum)\n".into(),
        "import std.math\nvar minimum: i8 = -128\nprintln(math.abs(minimum))\n".into(),
        "var minimum: int = -9223372036854775808\nprintln(minimum / -1)\n".into(),
        "var base: u64 = 10\nvar power: int = 20\nprintln(base ** power)\n".into(),
    ] {
        let case = Case::new(&source);
        for optimization in ["-O0", "-O3"] {
            let result = case.cdt(&[
                "--script",
                "-R",
                optimization,
                "-o",
                "invalid-rust",
                "program.cdt",
            ]);
            assert!(!result.status.success(), "{source}");
            assert!(
                stderr(&result).contains("error: integer overflow"),
                "{}",
                stderr(&result)
            );
            assert!(!case.path("invalid-rust").exists());
        }
    }
}
