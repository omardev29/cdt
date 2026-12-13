use crate::support::{Case, Inputs, stderr};

fn rejects(source: &str, message: &str) {
    let n = Inputs::new(message).next(4, 18).to_string();
    let result = Case::new(&source.replace("$n", &n)).cdt(&[
        "--script",
        "-R",
        "-o",
        "invalid-rust",
        "program.cdt",
    ]);
    let report = stderr(&result);
    assert!(!result.status.success(), "{source}");
    assert!(report.contains(message), "{source}\n{report}");
}

#[test]
fn rejects_moved_values_on_straight_line_branch_and_loop_paths() {
    for source in [
        "auto owner = String(\"$n\")\nauto other = owner\nprintln(owner)\n",
        "auto owner = String(\"$n\")\nauto condition = true\nif condition:\n\tauto other = owner\nprintln(owner)\n",
        "auto owner = String(\"$n\")\nfor i: int in 0..2:\n\tauto other = owner\n\tprintln(other)\n",
        "func take(text: String) -> String:\n\treturn text\nauto owner = String(\"$n\")\nprintln(take(owner))\nprintln(owner)\n",
    ] {
        rejects(source, "use of a moved String");
    }
}

#[test]
fn rejects_exclusive_aliasing_and_modifying_immutable_containers() {
    for source in [
        "func modify(left: String, right: String) -> void:\n\tleft.append(\"x\")\n\tright.append(\"y\")\nauto owner = String(\"$n\")\nmodify(owner, owner)\n",
        "auto owner = String(\"$n\")\nauto view = owner.view()\nowner.append(\"!\")\nprintln(view)\n",
        "auto owner = String(\"$n\")\nowner.append(owner.view())\n",
        "var array: [int; 2] = [$n, 2]\nmatch array.split_at(1)?:\n\tcase (left: Slice[int], right: Slice[int]):\n\t\tprintln(array[0])\n\t\tprintln(left[0])\n",
        "var array: [int; 2] = [$n, 2]\nauto view = array.view()\narray[0] = 0\nprintln(view[0])\n",
        "var array: [int; 3] = [0, $n, 0]\nmatch array.split_at(2)?:\n\tcase (left: Slice[int], right: Slice[int]):\n\t\tmatch left.split_at(1)?:\n\t\t\tcase (a: Slice[int], b: Slice[int]):\n\t\t\t\tleft[0] = 20\n\t\t\t\tprintln(a[0])\n",
    ] {
        rejects(source, "access conflicts with a live view");
    }
    rejects(
        "const array: [int; 1] = [$n]\nmatch array.split_at(0)?:\n\tcase (left: Slice[int], right: Slice[int]):\n\t\tright[0] = 0\n",
        "requires a writable array or slice",
    );
}

#[test]
fn rejects_escaping_and_ambiguous_view_origins() {
    rejects(
        "func bad() -> str:\n\tauto owner = String(\"$n\")\n\treturn owner.view()\n",
        "a view cannot outlive its local owner",
    );
    rejects(
        "var saved: str = \"initial\"\nif true:\n\tauto owner = String(\"$n\")\n\tsaved = owner.view()\nprintln(saved)\n",
        "a view cannot outlive its local owner",
    );
    rejects(
        "func bad(a: String, b: String, flag: bool) -> str:\n\treturn a.view() if flag else b.view()\n",
        "single identifiable argument origin",
    );
    rejects(
        "func bad(...values: int) -> Slice[int]:\n\treturn values\n",
        "variadic slice cannot escape",
    );
}

#[test]
fn rejects_borrowed_payloads_and_mutation_during_iteration() {
    rejects(
        "func bad(text: String) -> Option[str]:\n\treturn Some(text.view())\n",
        "borrowed payloads require a static origin",
    );
    rejects(
        "var array: [int; 1] = [$n]\nfor item: int in array.view():\n\tarray[0] = item + 1\n",
        "access conflicts with a live view",
    );
}

#[test]
fn text_copy_is_specific_to_annotated_variable_initializers() {
    for (source, message) in [
        ("var text: String = $n\n", "expected String, found int"),
        (
            "var text: String = \"a\"\ntext = \"b\"\n",
            "expected String, found str",
        ),
        ("const text: String = \"a\"\n", "expected String, found str"),
        (
            "func text() -> String:\n\treturn \"a\"\n",
            "expected String, found str",
        ),
    ] {
        rejects(source, message);
    }
}
