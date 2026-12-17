#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "../support/mod.rs"]
mod support;

use std::{fs, path::Path, process::Command};
use support::{Case, Inputs, stderr};

fn success(output: std::process::Output) -> std::process::Output {
    assert!(output.status.success(), "{}", stderr(&output));
    output
}

fn write(case: &Case, path: &str, data: &str) {
    let path = case.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

fn stdout(case: &Case, expected: &str) {
    let output = case.build_and_run(false);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

fn manifest(case: &Case, extra: &str) {
    write(
        case,
        "cdt.toml",
        &format!("[package]\nname = \"app\"\nentry = \"program.cdt\"\n{extra}"),
    );
}

#[test]
fn rust_cargo_add_alias_resolves_features_and_opaque_methods() {
    let mut inputs = Inputs::new("rust_cargo_add_alias_resolves_features_and_opaque_methods");
    let n = inputs.next(1, 200);
    let case = Case::new(&format!(
        "import rust.tools.Tool\nimport rust.tools.doubled\nfunc main() -> void:\n\tauto tool = Tool.new(\"abc\")?\n\ttool.append(String(\"de\"))\n\tvar data: Array[i32] = [{n}]\n\tmatch tool.size(data):\n\t\tcase Some(value: usize):\n\t\t\tprintln(value)\n\t\tcase None:\n\t\t\tprintln(0)\n\tprintln(doubled({n}))\n"
    ));
    manifest(&case, "");
    write(
        &case,
        "kit/Cargo.toml",
        "[package]\nname = \"kit\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[features]\ndefault = [\"extra\"]\nextra = []\n",
    );
    write(
        &case,
        "kit/src/lib.rs",
        r#"
mod implementation {
    pub struct Tool(String);
    impl Tool {
        pub fn new(text: &str) -> Result<Self, std::io::Error> {
            Ok(Self(text.into()))
        }
        pub fn append(&mut self, text: String) {
            self.0.push_str(&text);
        }
        pub fn size(&self, data: &[i32]) -> Option<usize> {
            Some(data[0] as usize + self.0.len())
        }
    }
    pub fn times_two(value: i32) -> i32 { value * 2 }
}
pub use implementation::Tool;
#[cfg(feature = "extra")]
pub use implementation::times_two as doubled;
"#,
    );
    success(case.cdt(&[
        "add",
        "--rust",
        "--path",
        "kit",
        "--rename",
        "tools",
        "--no-default-features",
        "--features",
        "extra",
    ]));
    stdout(&case, &format!("{}\n{}\n", n + 5, n * 2));
    success(case.cdt(&["--deny-unsafe", "-R", "-o", "emitted"]));
    let emitted = fs::read_to_string(case.path("emitted/src/main.rs")).unwrap();
    assert!(emitted.contains("::tools::r#Tool::r#append"), "{emitted}");
    success(support::cargo_project(&case.path("emitted")));
}

#[test]
fn vendored_memchr_uses_plain_cargo_add_and_a_borrowed_array() {
    let mut inputs = Inputs::new("vendored_memchr_uses_plain_cargo_add_and_a_borrowed_array");
    let needle = inputs.next(1, 255);
    let position = inputs.next(0, 7) as usize;
    let mut haystack = vec![0; 8];
    haystack[position] = needle;
    let case = Case::new(&format!(
        "import rust.memchr.memchr\nfunc main() -> void:\n\tvar data: Array[u8] = {haystack:?}\n\tmatch memchr({needle}, data):\n\t\tcase Some(position: usize):\n\t\t\tprintln(position)\n\t\tcase None:\n\t\t\tprintln(99)\n"
    ));
    manifest(&case, "");
    write(
        &case,
        "Cargo.toml",
        "[package]\nname = \"interop_demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write(&case, "src/lib.rs", "");
    let memchr = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/registry/memchr-2.8.4");
    success(
        Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .current_dir(case.path(""))
            .args(["add", "--offline", "--path"])
            .arg(memchr)
            .output()
            .unwrap(),
    );
    stdout(&case, &format!("{position}\n"));
    let rejected = case.cdt(&["--check", "--deny-unsafe"]);
    assert!(!rejected.status.success());
    assert!(
        stderr(&rejected).contains("unsafe"),
        "{}",
        stderr(&rejected)
    );
}

#[test]
fn generic_and_unsafe_rust_calls_explain_the_unsupported_signature() {
    let case = Case::new("import rust.kit.generic\nfunc main() -> void:\n\tprintln(generic(1))\n");
    manifest(&case, "");
    write(
        &case,
        "kit/Cargo.toml",
        "[package]\nname = \"kit\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write(
        &case,
        "kit/src/lib.rs",
        "pub fn generic<T>(x: T) -> T { x }\npub unsafe fn unchecked() -> i32 { 3 }\n",
    );
    success(case.cdt(&["add", "--rust", "--path", "kit"]));
    let rejected = case.cdt(&["--check"]);
    assert!(!rejected.status.success());
    assert!(
        stderr(&rejected).contains("generic") && stderr(&rejected).contains("adapter"),
        "{}",
        stderr(&rejected)
    );
    write(
        &case,
        "program.cdt",
        "import rust.kit.unchecked\nfunc main() -> void:\n\tprintln(unchecked())\n",
    );
    let rejected = case.cdt(&["--check"]);
    assert!(!rejected.status.success());
    assert!(
        stderr(&rejected).contains("unsafe") && stderr(&rejected).contains("adapter"),
        "{}",
        stderr(&rejected)
    );
}

#[test]
fn strict_rust_policy_checks_transitive_crates_without_a_direct_import() {
    let case =
        Case::new("import rust.kit.identity\nfunc main() -> void:\n\tprintln(identity(1))\n");
    manifest(&case, "");
    write(
        &case,
        "kit/Cargo.toml",
        "[package]\nname = \"kit\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nleaf = { path = \"../leaf\" }\n",
    );
    write(
        &case,
        "kit/src/lib.rs",
        "pub fn identity(value: i32) -> i32 { leaf::call(value) }\n",
    );
    write(
        &case,
        "leaf/Cargo.toml",
        "[package]\nname = \"leaf\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write(
        &case,
        "leaf/src/lib.rs",
        "pub fn call(x: i32) -> i32 { unsafe { std::ptr::read(&x) } }\n",
    );
    success(case.cdt(&["add", "--rust", "--path", "kit"]));
    stdout(&case, "1\n");
    let rejected = case.cdt(&["--check", "--deny-unsafe"]);
    assert!(!rejected.status.success());
    assert!(
        stderr(&rejected).contains("unsafe") && stderr(&rejected).contains("leaf"),
        "{}",
        stderr(&rejected)
    );
    write(&case, "program.cdt", "func main() -> void:\n\tprintln(1)\n");
    let rejected = case.cdt(&["--check", "--deny-unsafe"]);
    assert!(!rejected.status.success());
    assert!(stderr(&rejected).contains("leaf"), "{}", stderr(&rejected));
}

#[test]
fn gcc_headers_link_scalars_and_checked_call_scoped_byte_buffers() {
    let mut inputs = Inputs::new("gcc_headers_link_scalars_and_checked_call_scoped_byte_buffers");
    let a = inputs.next(1, 100);
    let b = inputs.next(1, 100);
    let case = Case::new(&format!(
        "import c.math\nfunc main() -> void:\n\tvar data: Array[u8] = [{a}, {b}]\n\tprintln(math.twice({a}))\n\tprintln(math.sum(data))\n"
    ));
    manifest(
        &case,
        "[dependencies.c.math]\nheaders = [\"bridge/native.h\"]\nsources = [\"bridge/native.c\"]\n[dependencies.c.math.contracts]\nsum = \"bytes_for_call\"\n",
    );
    write(
        &case,
        "bridge/native.h",
        "#include <stdint.h>\n#include <stddef.h>\nint32_t twice(int32_t value);\nsize_t sum(const uint8_t *, size_t);\n",
    );
    write(
        &case,
        "bridge/native.c",
        "#include \"native.h\"\nint32_t twice(int32_t x) { return x * 2; }\nsize_t sum(const uint8_t *p, size_t n) { size_t s = 0; while (n--) s += *p++; return s; }\n",
    );
    stdout(&case, &format!("{}\n{}\n", a * 2, a + b));
    let output = success(case.cdt(&["-R", "-o", "emitted"]));
    assert!(stderr(&output).contains("unsafe C ABI"));
    success(support::cargo_project(&case.path("emitted")));
    let rejected = case.cdt(&["--check", "--deny-unsafe"]);
    assert!(!rejected.status.success());
    assert!(stderr(&rejected).contains("--deny-unsafe rejects C imports"));
}

#[test]
fn official_libc_binding_checks_nul_and_counts_utf8_bytes() {
    let case =
        Case::new("import c.libc.strlen\nfunc main() -> void:\n\tprintln(strlen(\"¡C∆!\")?)\n");
    manifest(&case, "");
    stdout(&case, "7\n");
    write(
        &case,
        "program.cdt",
        "import c.libc.strlen\nfunc main() -> void:\n\tprintln(strlen(\"a\0b\")?)\n",
    );
    let output = case.build_and_run(false);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("embedded NUL"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn unannotated_pointer_and_callback_require_an_explicit_bridge() {
    let case =
        Case::new("import c.native.measure\nfunc main() -> void:\n\tprintln(measure(\"abc\"))\n");
    manifest(&case, "[dependencies.c.native]\nheaders = [\"native.h\"]\n");
    write(
        &case,
        "native.h",
        "int measure(const char *text);\nint with_callback(int (*callback)(int));\n",
    );
    let rejected = case.cdt(&["--check"]);
    assert!(!rejected.status.success());
    assert!(
        stderr(&rejected).contains("contract or adapter"),
        "{}",
        stderr(&rejected)
    );
    write(
        &case,
        "program.cdt",
        "import c.native.with_callback\nfunc main() -> void:\n\tprintln(with_callback(1))\n",
    );
    let rejected = case.cdt(&["--check"]);
    assert!(!rejected.status.success());
    assert!(
        stderr(&rejected).contains("callback") && stderr(&rejected).contains("adapter"),
        "{}",
        stderr(&rejected)
    );
}

#[test]
fn cpp_bridge_checks_layout_affinity_callback_and_exactly_once_cleanup() {
    let mut inputs =
        Inputs::new("cpp_bridge_checks_layout_affinity_callback_and_exactly_once_cleanup");
    let n = inputs.next(1, 100);
    let case = Case::new(&format!(
        "import c.native.run_bridge\nfunc main() -> void:\n\tprintln(run_bridge({n}))\n"
    ));
    manifest(
        &case,
        "[dependencies.c.native]\nheaders = [\"bridge.h\"]\nsources = [\"bridge.cpp\"]\n",
    );
    write(
        &case,
        "bridge.h",
        "#include <stdint.h>\n#ifdef __cplusplus\nextern \"C\" {\n#endif\nint32_t run_bridge(int32_t);\n#ifdef __cplusplus\n}\n#endif\n",
    );
    write(
        &case,
        "bridge.cpp",
        r#"
#include "bridge.h"
#include <cstddef>
#include <thread>
struct Payload { int32_t first; int32_t second; };
static_assert(sizeof(Payload) == 8);
static_assert(alignof(Payload) == alignof(int32_t));
static_assert(offsetof(Payload, second) == 4);
class Resource {
    std::thread::id owner = std::this_thread::get_id();
    int& released;
    Payload payload;
public:
    Resource(int& released, int32_t value) : released(released), payload{value, 3} {}
    ~Resource() { if (owner == std::this_thread::get_id()) ++released; }
    int32_t call(int32_t (*callback)(const Payload*)) const {
        return owner == std::this_thread::get_id() ? callback(&payload) : -1;
    }
};
extern "C" int32_t run_bridge(int32_t value) {
    try {
        int released = 0;
        int32_t output;
        {
            Resource resource(released, value);
            output = resource.call([](const Payload* payload) {
                return payload->first * payload->second;
            });
        }
        return released == 1 ? output : -1;
    } catch (...) {
        return -2;
    }
}
"#,
    );
    stdout(&case, &format!("{}\n", n * 3));
}

#[test]
fn strict_rust_policy_checks_the_compilers_expanded_sources() {
    let case =
        Case::new("import rust.kit.identity\nfunc main() -> void:\n\tprintln(identity(9))\n");
    manifest(&case, "");
    write(
        &case,
        "kit/Cargo.toml",
        "[package]\nname = \"kit\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write(
        &case,
        "kit/src/lib.rs",
        "#[path = \"../../extra.rs\"]\nmod extra;\npub use extra::identity;\n",
    );
    write(
        &case,
        "extra.rs",
        "pub fn identity(value: i32) -> i32 { unsafe { std::ptr::read(&value) } }\n",
    );
    success(case.cdt(&["add", "--rust", "--path", "kit"]));
    stdout(&case, "9\n");
    let rejected = case.cdt(&["--check", "--deny-unsafe"]);
    assert!(!rejected.status.success());
    assert!(
        stderr(&rejected).contains("expanded") && stderr(&rejected).contains("unsafe"),
        "{}",
        stderr(&rejected)
    );
}
