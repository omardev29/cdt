# cdt

`cdt` transpiles C∆ to Rust and uses Cargo and rustc to build native executables. Version 0.8 implements the portable library milestone of the C∆ 2027 draft on Linux.

- [C∆ 2027 draft standard](docs/standard-2027.md)
- [Roadmap from cdt 0.1 to 1.0](ROADMAP.md)
- [Repository rules](AGENT.md)
- [Independent C∆ standard library](https://github.com/omardev29/cdelta-std)

## Build and run

The reference toolchain is Rust 1.100.1 with the bundled Cargo 1.100.1. Install it with rustup if needed. The checkout pins the reference toolchain and declares a minimum Rust version instead of checking for an exact version. Use `cargo +stable` or another compatible newer installed toolchain to override that pin. The backend invokes the executable in `CARGO` when set and otherwise finds `cargo` on `PATH`.

```sh
cargo build --frozen --release
cargo run --frozen --release -- --release examples/hello.cdt -o hello
./hello
```

Check a file without linking with `--check`. Use `--script` for top-level statements. To inspect or separately build a Rust export, run the following.

```sh
cargo run --frozen --release -- -R -verbose-rust examples/hello.cdt -o hello-rust
cargo run --frozen --manifest-path hello-rust/Cargo.toml
```

The exported project includes a lockfile and a pinned source copy of `cdelta-std`. Builds and tests require no registry access once the Rust toolchain is installed.

## Features

The current subset supports a parameterless `main` returning `void` or an integer exit status, or top-level statements in script mode. It includes typed `int`, `bool`, and `str` bindings, assignment, checked integer arithmetic, comparisons, Boolean operators, `if` / `elif` / `else`, `while`, `return`, and `print` / `println` statements. Output calls return a typed result that a statement can discard. The full standard is the language target for later releases. Optimization flags control the Rust backend profile.

The frontend supports multiline parenthesized expressions, source diagnostics with recovery, `#if` branches, and hygienic one-parameter macros. Directives read Boolean flags from `[cfg]` in `cdt.toml` and from `--cfg NAME=true`.

The semantic checker produces typed, backend-independent IR. The scalar subset includes signed and unsigned widths, `usize`, `float`, `f32`, numeric `as` and `convert(value, Type)?`, scalar `constexpr` bindings, bitwise operators, powers, and explicitly typed half-open ranges. Checked conversions can propagate to the executable entry point in this release. Version 0.4 adds typed user functions, overloads, named and default arguments, variadic slices, and recursive calls. Option and Result support scalar payloads, with exhaustive matching and inferred typed errors across calls. Typed propagation returns through Rust scopes so ordinary cleanup runs. Rust exports include `source-map.tsv` mapping generated statement lines to C∆ source lines and byte columns.

**Inferred locals and Python-style ranges.** `auto total = 0` infers a mutable local of type `int`. The prelude's `range()` supports one, two, or three integer arguments, exclusive stops, and either direction. A `Range` can be reused in `for`, sliced or indexed, and tested for membership without materializing its elements.

**Source diagnostics.** cdt underlines the relevant token, suggests a likely spelling, and points to the declaration when a name has gone out of scope. The default report shows up to five distinct C∆ errors. Rust backend errors include the C∆ location when available. Set `CDT_BACKEND_TRACE=1` to see the full Cargo diagnostics with the same source mapping.

**Replayable generated tests.** Set `CDT_TEST_SEED` to a decimal unsigned 64-bit integer to reproduce the same generated programs and expected values. Test cases derive independent streams by name, so test order does not affect a replay.

## Tests

```sh
bash .github/scripts/test-smoke.sh
CDT_TEST_SEED=42 bash .github/scripts/test-shard.sh 3 10
```

GitHub Actions runs ten Linux jobs using the official Rust image for the pinned toolchain. Each job lists the tests, sorts names within each suite, and runs its share by ordinal modulo ten. CI derives distinct, replayable seeds from the commit and shard index. Use `--list` to see a shard without running its cases. The smoke command runs locally before a push.
Run `bash .github/scripts/watch-ci.sh` after pushing. The watcher subscribes to associated open pull requests and reports failed jobs as they complete.

The default run varies bounded inputs in most language cases. Failures report the program and seed for replay. The language suite compiles and executes Linux binaries. CLI diagnostics and the offline generated Rust project are checked separately.

## Modules and packages

Version 0.5 resolves C∆ modules from the manifest's source root. The default is
`src/` when present, otherwise the manifest directory. Use `import`, `using`,
and `export` with functions and module constants. A package can specify
`[package].entry` for `cdt` invocations without an input file. Dependency changes
update the selected resolution in `cdt.lock`. Use `--locked` to require an
existing matching resolution.

C∆ dependencies support a relative `path` or `git` with a full commit `rev`.
Git is required only when resolving Git dependencies. Checkouts are cached
under `.cdt/git/` in the workspace. An entry can also select a `target`,
a `profile` of `debug` or `release`, and a Boolean `cfg` name with optional
`!` negation. Dependencies use their own edition and directive configuration.

## Ownership

Version 0.6 supports local owned `String` values via `String(text)`.
`owner.view()` borrows UTF-8 text and `owner.append(text)` modifies a
writable owner. cdt infers read, modify, and consume modes from bodies and
resolved calls, including recursion. A view's loan follows its uses.
A returned view needs an identifiable parameter or static origin. Eligible
read-only `const String` owners can share storage when both bindings need
the value.

Fixed arrays with scalar elements support checked indices, borrowed views,
and `split_at(cut)`. Matching the two slices lets each side be used
independently. A writable parent resumes use after its reborrow ends.
The ownership checks run before Rust export.

## Generic functions and collections

Version 0.7 specializes generic functions with inferred or explicit
`f::[Type](value)` arguments. The initial requirements are `Numeric`,
`Integral`, and `Equatable`. `Array[T]` adds dynamic contiguous storage.
`Dictionary[K, V]` retains insertion order and supports borrowed `str`
queries for owned `String` keys. Enums have nominal identities and scalar
payloads. `Variant` accepts owned values and static payloads and uses typed
patterns for checked extraction. Embedded non-static borrows are diagnosed.

`println(stderr, value)` and `print(stderr, value)` select standard error.
`stdout` explicitly selects the default stream.

## Portable library and release builds

Version 0.8 provides typed console input and output, UTF-8 text views and
interpolation, checked math, file paths and binary I/O, clocks, and seeded
randomness. The functions can be called from the prelude or imported from
`std.console`, `std.text`, `std.math`, `std.fs`, `std.time`, and `std.random`.

```cdelta
import std.fs.exists

func main() -> void:
	auto name = input("Name? ", String)?
	if exists("config.txt")?:
		println("Hello, {name}")
```

Indent source blocks with tabs. Generated release projects use one codegen
unit, symbol stripping, and abort on Rust panic. Release uses Thin LTO at
numeric optimization levels and fat LTO for `-Os` and `-Oz`. The library's
services are called directly so the linker can discard unused services.
