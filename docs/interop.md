# Foreign libraries on Linux

cdt 0.11 added Cargo-backed Rust discovery. cdt 0.12 adds GCC header discovery and C++ bridges on native Linux x86-64. Both work with the default Rust runtime. Generated projects from `-R` keep their dependency lock and any paths to external sources.

## Rust crates

Start with `cdt create demo` and work from the new project directory. Install the crate with:

```sh
cdt add --rust regex
```

This creates a persistent Cargo manifest if necessary, forwards dependency options such as `--rename`, `--features`, and `--path` to Cargo, and fetches the locked sources. You can also use `cargo add` followed by `cargo fetch --locked` in an existing Cargo project. Use `cargo vendor` and Cargo source replacement to build from a local copy. Keep the Cargo manifest and Cargo lockfile at the C∆ project root. Compile with `cdt --release -o demo`.

```cdelta
import rust.regex.Regex

func main() -> void:
	auto pattern = Regex.new("[0-9]+")?
	println(pattern.is_match("C∆ 2027"))
```

Imports resolve Cargo aliases, including names with hyphens normalized to underscores. Imports can select a namespace or a reachable public symbol. cdt reads Rustdoc metadata using the pinned toolchain and emits direct calls checked by Rust. Supported signatures can use fixed-width numeric scalars, `bool`, owned `String`, `&str`, shared slices of supported primitives, and eligible concrete public structs as opaque values. Rust owns their representation and runs their destructors. cdt accepts eligible free functions, associated functions, and inherent methods. Shared parameters borrow the caller's storage, mutable opaque parameters require exclusive access to a named mutable value, and owned parameters transfer ownership. `Option` keeps its payload and alternatives. A supported `Result` preserves its success payload and maps the error to `ForeignError`, which identifies the failing API.

Unresolved generics, traits, borrowed returns, public macros, external re-exports beyond the discovered metadata, async functions, and unsafe signatures can require an adapter. An ordinary Rust crate with a compatible facade can serve as that adapter. For example, a facade can select a concrete instantiation of `serde_json::from_str` and export a non-generic function. The automatic path requires no changes to a compatible upstream crate.

`--deny-unsafe` conservatively inspects sources in the resolved Cargo graph and rejects unsafe tokens, build scripts, procedural macros, native linkage declarations, and unresolved source inclusions. This source policy can reject inactive code. It also asks the pinned Rust compiler for active expansions and checks them before accepting the graph.

## C headers and local libraries

Add a native dependency to the root `cdt.toml`. Headers can be project-relative paths or names resolved by GCC's include search. `sources`, `include_dirs`, and `library_dirs` are project-relative and stay inside the project. `defines` takes preprocessor definitions as strings. `link` takes library names without prefixes or filename extensions. Declare any transitive native libraries required by your bridge.

```toml
[dependencies.c.math_c]
headers = ["native/metrics.h"]
sources = ["native/metrics.c"]

[dependencies.c.math_c.contracts]
sum_bytes = "bytes_for_call"
```

Given these C declarations:

```c
#include <stddef.h>
#include <stdint.h>
int32_t twice(int32_t value);
size_t sum_bytes(const uint8_t *bytes, size_t count);
```

C∆ can call them with:

```cdelta
import c.math_c

func main() -> void:
	var bytes: Array[u8] = [3, 5, 7]
	println(math_c.twice(7))
	println(math_c.sum_bytes(bytes))
```

The generated C forwarding function uses the original header to call the native library. A Rust wrapper localizes the ABI call and supplies the lengths or string conversions described below. The library must honor its declared contract.

| Contract | C prototype shape | C∆ call |
| --- | --- | --- |
| Scalar signatures | Supported numeric or Boolean scalars and an optional `void` return | Passes scalars by value |
| `bytes_for_call` | `(const uint8_t *, size_t)` or `(const unsigned char *, size_t)` | Borrows a byte array or slice. C may read the buffer only during the call. |
| `utf8_cstr` | `(const char *)` with a supported non-void result | Passes temporary NUL-terminated UTF-8. Embedded NUL produces `ForeignError`. C may read the buffer only during the call. |

A built-in Linux binding exposes `import c.libc.strlen` with the `utf8_cstr` contract and returns the UTF-8 byte length. cdt warns when a C import adds an unsafe ABI boundary. `--deny-unsafe` rejects that import.

For a library such as raylib, configure the include and build paths, or link a separately built library. Primitive calls can fit automatically. Add a C bridge for structs, native handles, callbacks, retained pointers, thread affinity, or initialization and cleanup sequences. Keep layout assertions and ownership checks in the bridge.

## C++ bridges

Use a C-compatible header with `extern "C"` guards and add the C++ file to `sources`. cdt compiles C++17 sources with `CXX` and links the platform C++ runtime. The bridge handles class layout, lifetimes, retained callbacks, and exception translation. Export calls with the same scalar or call-scoped contracts as C. Keep exceptions inside the bridge.

Native discovery uses a GCC-compatible `CC` with `-aux-info`. Optional C++ builds also need `CXX` and both source routes use `AR`. Native cross-compilation, aggregate layout generation, owned pointer inference, variadic bindings, and automatic C++ signature discovery remain outside this implementation.
