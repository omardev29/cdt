use crate::support::{Case, Inputs, stderr};
use std::fs;

fn execute(case: &Case, expected: &str) {
    let output = case.build_and_run(false);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

fn rust_case(source: &str, expected: &str) {
    let case = Case::new(source);
    fs::create_dir_all(case.path("lib/src")).unwrap();
    fs::write(
        case.path("lib/Cargo.toml"),
        "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        case.path("lib/src/lib.rs"),
        r#"
pub fn owned(mut value: String) -> String {
    value.push('!');
    value
}
pub fn bytes(value: &str) -> usize { value.len() }
pub fn maybe(value: i32) -> Option<i32> {
    (value > 0).then_some(value)
}
pub fn fail() -> Result<i32, &'static str> { Err("broken") }

pub struct Counter(i64);
impl Counter {
    pub fn new(value: i64) -> Self { Self(value) }
    pub fn take(self) -> i64 { self.0 }
}
"#,
    )
    .unwrap();
    let added = case.cdt(&["add", "--rust", "--path", "lib"]);
    assert!(added.status.success(), "{}", stderr(&added));
    execute(&case, expected);
}

fn native_case(source: &str, expected: &str) {
    let case = Case::new(source);
    fs::write(
        case.path("cdt.toml"),
        r#"
[package]
name = "native_probe"
entry = "program.cdt"

[dependencies.c.probe]
headers = ["probe.h"]
sources = ["probe.c"]

[dependencies.c.probe.contracts]
sum = "bytes_for_call"
"#,
    )
    .unwrap();
    fs::write(
        case.path("probe.h"),
        r#"
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
void set_counter(int32_t value);
int32_t get_counter(void);
bool positive(int32_t value);
float scale_float(float value);
double scale_double(double value);
size_t sum(const uint8_t *, size_t);
"#,
    )
    .unwrap();
    fs::write(
        case.path("probe.c"),
        r#"
#include "probe.h"
static int32_t counter;
void set_counter(int32_t value) { counter = value; }
int32_t get_counter(void) { return counter; }
bool positive(int32_t value) { return value > 0; }
float scale_float(float value) { return value * 2; }
double scale_double(double value) { return value * 3; }
size_t sum(const uint8_t *bytes, size_t count) {
    size_t result = 0;
    for (size_t i = 0; i < count; ++i) result += bytes[i];
    return result;
}
"#,
    )
    .unwrap();
    execute(&case, expected);
}

#[test]
fn rust_returns_a_transferred_owned_string() {
    let n = Inputs::new("rust_returns_a_transferred_owned_string").next(1, 200);
    rust_case(
        &format!(
            "import rust.probe.owned\nfunc main() -> void:\n\tvar value: String = \"∆{n}\"\n\tprintln(owned(value))\n"
        ),
        &format!("∆{n}!\n"),
    );
}

#[test]
fn rust_borrows_a_text_owner_twice() {
    let n = Inputs::new("rust_borrows_a_text_owner_twice").next(1, 200);
    let name = format!("∆{n}");
    rust_case(
        &format!(
            "import rust.probe.bytes\nfunc main() -> void:\n\tvar value: String = \"{name}\"\n\tprintln(bytes(value)); println(bytes(value)); println(value)\n"
        ),
        &format!("{}\n{}\n{name}\n", name.len(), name.len()),
    );
}

#[test]
fn rust_option_none_reaches_the_matching_case() {
    let n = Inputs::new("rust_option_none_reaches_the_matching_case").next(-200, 0);
    rust_case(
        &format!(
            "import rust.probe.maybe\nfunc main() -> void:\n\tmatch maybe({n}):\n\t\tcase Some(value: i32):\n\t\t\tprintln(value)\n\t\tcase None:\n\t\t\tprintln(\"empty\")\n"
        ),
        "empty\n",
    );
}

#[test]
fn rust_error_can_be_caught_as_foreign_error() {
    let n = Inputs::new("rust_error_can_be_caught_as_foreign_error").next(1, 200);
    rust_case(
        &format!(
            "import rust.probe.fail\nfunc main() -> void:\n\ttry:\n\t\tprintln(fail()?)\n\tcatch problem: ForeignError:\n\t\tprintln({n})\n"
        ),
        &format!("{n}\n"),
    );
}

#[test]
fn rust_consuming_method_can_take_an_opaque_value() {
    let n = Inputs::new("rust_consuming_method_can_take_an_opaque_value").next(1, 200);
    rust_case(
        &format!(
            "import rust.probe.Counter\nfunc main() -> void:\n\tauto state = Counter.new({n})\n\tprintln(state.take())\n"
        ),
        &format!("{n}\n"),
    );
}

#[test]
fn c_void_calls_preserve_the_order_of_effects() {
    let mut values = Inputs::new("c_void_calls_preserve_the_order_of_effects");
    let a = values.next(-100, 0);
    let b = values.next(1, 100);
    native_case(
        &format!(
            "import c.probe as api\nfunc main() -> void:\n\tapi.set_counter({a})\n\tprintln(api.get_counter())\n\tapi.set_counter({b})\n\tprintln(api.get_counter())\n"
        ),
        &format!("{a}\n{b}\n"),
    );
}

#[test]
fn c_boolean_return_is_a_cdelta_boolean() {
    let n = Inputs::new("c_boolean_return_is_a_cdelta_boolean").next(1, 100);
    native_case(
        &format!(
            "import c.probe.positive\nfunc main() -> void:\n\tprintln(positive({n}) and not positive(-{n}))\n"
        ),
        "true\n",
    );
}

#[test]
fn c_float_arguments_have_f32_context() {
    let n = Inputs::new("c_float_arguments_have_f32_context").next(1, 100);
    native_case(
        &format!(
            "import c.probe.scale_float\nfunc main() -> void:\n\tvar value: f32 = scale_float({n}.5)\n\tprintln(value)\n"
        ),
        &format!("{}\n", n * 2 + 1),
    );
}

#[test]
fn c_double_arguments_have_float_context() {
    let n = Inputs::new("c_double_arguments_have_float_context").next(1, 100);
    native_case(
        &format!(
            "import c.probe.scale_double\nfunc main() -> void:\n\tvar value: float = scale_double({n}.5)\n\tprintln(value)\n"
        ),
        &format!("{}.5\n", n * 3 + 1),
    );
}

#[test]
fn call_scoped_native_bytes_accept_a_fixed_array() {
    let n = Inputs::new("call_scoped_native_bytes_accept_a_fixed_array").next(1, 100);
    native_case(
        &format!(
            "import c.probe.sum\nfunc main() -> void:\n\tvar bytes: [u8; 2] = [{n}, 3]\n\tprintln(sum(bytes)); println(bytes[0])\n"
        ),
        &format!("{}\n{n}\n", n + 3),
    );
}

#[test]
fn call_scoped_native_bytes_accept_an_empty_array() {
    native_case(
        "import c.probe.sum\nfunc main() -> void:\n\tvar bytes: Array[u8] = []\n\tprintln(sum(bytes))\n",
        "0\n",
    );
}
