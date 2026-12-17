use crate::support::{Case, stderr};

#[test]
fn diagnoses_invalid_portable_library_calls_before_rust_export() {
    for (source, message) in [
        (
            "auto value = input(\"What? \", Range)\n",
            "invalid arguments",
        ),
        (
            "import std.text\nauto value = text.starts_with(1, \"\")\n",
            "expected str",
        ),
        (
            "import std.text\nauto bad = text.trim(String(\"temporary\"))\n",
            "borrowed text requires a named owner",
        ),
        (
            "import std.text\nauto owner = String(\"original\")\nauto alias = text.trim(owner)\nowner.append(\"!\")\nprintln(alias)\n",
            "access conflicts with a live view",
        ),
        (
            "import std.random\nconst rng: Rng = random.Rng.seeded(2)\nprintln(rng.random())\n",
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

#[test]
fn standard_modules_require_their_import_and_bound_namespace() {
    for (source, message) in [
        ("println(abs(-5))\n", "add 'import std.math'"),
        ("abs(-5)\n", "add 'import std.math'"),
        ("println(std.math.abs(-5))\n", "unknown binding"),
        ("import std\nprintln(abs(-5))\n", "abs"),
        ("import std.*\nprintln(abs(-5))\n", "abs"),
        (
            "import std.math\nprintln(std.math.abs(-5))\n",
            "unknown binding",
        ),
        (
            "import std.text\nprintln(math.abs(-5))\n",
            "unknown binding",
        ),
        (
            "import std.math as *\nprintln(abs(-5))\n",
            "retain their namespace",
        ),
        (
            "import std.math.abs.*\nprintln(abs(-5))\n",
            "star imports require a module",
        ),
        (
            "import std.time\ntime.sleep(true)?\n",
            "sleep requires int or float",
        ),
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

#[test]
fn rejects_truthiness_for_non_scalar_resources_and_non_boolean_nor() {
    for (source, message) in [
        (
            "if input(\"\", int):\n\tprintln(1)\n",
            "found Result[int, InputError]",
        ),
        (
            "var values: Dictionary[String, int] = {\"a\": 1}\nwhile values:\n\tbreak\n",
            "found Dictionary",
        ),
        ("println(1 nor true)\n", "expected bool"),
        ("println(not Some(1))\n", "found Option[int]"),
    ] {
        let output = Case::new(source).cdt(&["--script", "-R", "-o", "rust", "program.cdt"]);
        assert!(!output.status.success(), "{source}");
        assert!(
            stderr(&output).contains(message),
            "{source}\n{}",
            stderr(&output)
        );
    }
}

#[test]
fn rejects_borrowed_thread_arguments_and_async_calls_without_a_runtime_boundary() {
    for (source, message) in [
        (
            "import std.thread\nfunc worker(text: str) -> void:\n\tprintln(text)\nauto job = thread.spawn(worker, \"text\")\n",
            "cannot cross a thread boundary",
        ),
        (
            "import std.thread\nfunc worker() -> void:\n\tprintln(1)\nauto job = thread.spawn(worker)\nthread.join(job)\nthread.join(job)\n",
            "move",
        ),
        (
            "async func answer() -> int:\n\treturn 42\nprintln(answer())\n",
            "needs await or task.run",
        ),
        (
            "async func answer() -> int:\n\treturn 42\nprintln(await answer())\n",
            "await is only valid inside an async function",
        ),
        (
            "import std.task\nfunc answer() -> int:\n\treturn 42\nprintln(task.run(answer()))\n",
            "expected a call to an async function",
        ),
    ] {
        let check = Case::new(source).cdt(&["--script", "--check", "program.cdt"]);
        assert!(!check.status.success(), "{source}");
        assert!(
            stderr(&check).contains(message),
            "{source}\n{}",
            stderr(&check)
        );
    }
}
