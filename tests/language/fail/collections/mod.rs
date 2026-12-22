use crate::support::{Case, Inputs, stderr};

#[test]
fn rejects_bad_generic_calls_and_missing_requirements() {
    for (source, message) in [
        (
            "func act[T](x: T) -> T:\n\treturn x + x\n",
            "requires Numeric",
        ),
        (
            "func act[T: Integral](x: T) -> T:\n\treturn x\nprintln(act(1.0))\n",
            "does not meet Integral",
        ),
        (
            "func act[T](x: T) -> T:\n\treturn x\nprintln(act::[int, bool](1))\n",
            "wrong number",
        ),
        (
            "func act[T](x: int) -> int:\n\treturn x\nprintln(act(1))\n",
            "cannot infer all type arguments",
        ),
    ] {
        check(source, message);
    }
}

#[test]
fn checks_exhaustiveness_and_nominal_payloads() {
    for (source, message) in [
        (
            "enum X:\n\tA\n\tB\nmatch X.A:\n\tcase X.A:\n\t\tprintln(1)\n",
            "match is not exhaustive",
        ),
        (
            "enum X:\n\tA(x: int)\nprintln(X.A(false))\n",
            "expected int",
        ),
        (
            "var v: Variant = 42\nmatch v:\n\tcase x: int:\n\t\tprintln(x)\n",
            "match is not exhaustive",
        ),
    ] {
        check(source, message);
    }
}

#[test]
fn rejects_borrowed_aggregate_payloads_and_invalid_operations() {
    for (source, message) in [
        (
            "auto owner = String(\"x\")\nauto box = Variant(owner.view())\n",
            "borrowed payloads require a static origin",
        ),
        (
            "auto values = [1]\nauto view = values.view()\nvalues.push(2)\nprintln(view[0])\n",
            "access conflicts with a live view",
        ),
        (
            "const values: Array[int] = [1]\nvalues.push(2)\n",
            "collection mutation needs a mutable binding",
        ),
        (
            "var table: Dictionary[float, int] = {}\n",
            "invalid dictionary key",
        ),
        ("println(\"stderr\", 1)\n", "expected stdout or stderr"),
    ] {
        check(source, message);
    }
}

#[test]
fn invalid_index_and_absent_dictionary_key_are_fatal() {
    let n = Inputs::new("collection_fatal").next(5, 95);
    for (source, message) in [
        (
            format!("auto arr = [2]\nprintln(arr[random({n}, {n})])\n"),
            "index is out of bounds",
        ),
        (
            format!("var d: Dictionary[int, int] = {{1: 2}}\nprintln(d[random({n}, {n})])\n"),
            "key does not exist",
        ),
    ] {
        let run = Case::new(&source).build_and_run(true);
        assert_eq!(run.status.code(), Some(1));
        assert!(stderr(&run).contains(message), "{}", stderr(&run));
    }
}

fn check(source: &str, message: &str) {
    let case = Case::new(source);
    let response = case.cdt(&["--script", "-R", "-o", "invalid-rust", "program.cdt"]);
    assert!(!response.status.success());
    assert!(!case.path("invalid-rust").exists());
    assert!(
        stderr(&response).contains(message),
        "{source}\n{}",
        stderr(&response)
    );
}

#[test]
fn compound_dictionary_assignment_checks_presence_before_rhs() {
    let source = "func rhs() -> int:\n\tprintln(\"unexpected\")\n\treturn 1\nvar d: Dictionary[int, int] = {}\nd[random(1, 1)] += rhs()\n";
    let run = Case::new(source).build_and_run(true);
    assert_eq!(run.status.code(), Some(1));
    assert!(run.stdout.is_empty());
    assert!(stderr(&run).contains("key does not exist"));
}
