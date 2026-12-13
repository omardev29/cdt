use crate::support::{Case, stderr};

#[test]
fn diagnoses_invalid_portable_library_calls_before_rust_export() {
    for (source, message) in [
        (
            "auto value = input(\"What? \", Range)\n",
            "invalid arguments",
        ),
        ("auto value = starts_with(1, \"\")\n", "expected str"),
        (
            "auto bad = trim(String(\"temporary\"))\n",
            "borrowed text requires a named owner",
        ),
        (
            "auto text = String(\"original\")\nauto alias = trim(text)\ntext.append(\"!\")\nprintln(alias)\n",
            "access conflicts with a live view",
        ),
        (
            "const rng: Rng = Rng.seeded(2)\nprintln(rng.random())\n",
            "needs a mutable binding",
        ),
        ("auto value = \"broken }\"\n", "unmatched"),
    ] {
        let response = Case::new(source).cdt(&["--script", "-R", "-o", "rust", "program.cdt"]);
        assert!(!response.status.success(), "{source}");
        assert!(
            stderr(&response).contains(message),
            "{source}\n{}",
            stderr(&response)
        );
    }
}
