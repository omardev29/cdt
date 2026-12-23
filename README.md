# cdt

`cdt` **0.14.0** transpiles C∆ 2027 to Rust and uses Cargo and rustc to build native Linux executables. This release adds nested functions, static classes, and optional Kani contracts and Lean export.

- [Learn C∆ with runnable language examples](examples/README.md)
- [Explore the standard library by module](https://github.com/omardev29/cdelta-std/tree/main/examples)
- [C∆ 2027 draft standard](docs/standard-2027.md)
- [Command-line flags and examples](docs/flags.md)
- [Translation validation, check levels and native checks](docs/translation-validation.md)
- [Roadmap from cdt 0.1 to 1.0](ROADMAP.md)
- [Repository rules](AGENT.md)
- [Independent C∆ standard library](https://github.com/omardev29/cdelta-std)

## Install with Cargo

The reference toolchain is Rust 1.100.1 with the bundled Cargo 1.100.1. Install it with rustup if needed. The checkout pins the reference toolchain and declares a minimum Rust version instead of checking for an exact version. Use `cargo +stable` or another compatible newer installed toolchain to override that pin. The backend invokes the executable in `CARGO` when set and otherwise finds `cargo` on `PATH`.

```sh
git clone https://github.com/omardev29/cdt.git
cd cdt
cargo install --path . --locked --offline
cdt --version
```

Cargo installs `cdt` in its binary directory, normally `~/.cargo/bin`. Add that directory to `PATH` to use `cdt` from any project.

## Compile a program

```sh
cdt --release examples/hello.cdt -o hello
./hello
```

Every build and Rust export runs [static safety analysis](docs/static-analysis.md) before optimization. Use `cdt -Wall app.cdt` for logic warnings or `cdt -Wall -Wextra -Werror app.cdt` for stricter CI checks. Add `-fanalyze` to search for concrete failing inputs or `-fanalyze-ultra` to require safety and termination proofs on the supported subset (Z3 4.8.12 on PATH, contracts enabled). Use `--script` for top-level statements. To inspect or separately build a Rust export, run the following.

```sh
cdt -R -verbose-rust examples/hello.cdt -o hello-rust
cargo run --frozen --manifest-path hello-rust/Cargo.toml
```

Verbose output annotates generated statements with their original C∆
location and source line. Export applies cdt's selected optimization pass
and writes the same optimization level into both Cargo profiles. Without
an explicit level, cdt defaults to `-O0` for debug and `-O3` for release.
Rust applies the Cargo profile when the exported project is built.

The exported project includes a lockfile and a pinned source copy of `cdelta-std`. Builds and tests require no registry access once the Rust toolchain is installed.

## Features

The current subset supports a parameterless `main` returning `void` or an integer exit status, or top-level statements in script mode. It includes typed `int`, `bool`, and `str` bindings, assignment, checked integer arithmetic, comparisons, Boolean operators, `if` / `elif` / `else`, `while`, `return`, and `print` / `println` statements. Output calls return a typed result that a statement can discard. The full standard is the language target for later releases. Optimization flags control the Rust backend profile.

The frontend supports multiline parenthesized expressions, source diagnostics with recovery, `#if` branches, and hygienic one-parameter macros. Directives read Boolean flags from `[cfg]` in `cdt.toml` and from `--cfg NAME=true`.

The semantic checker produces typed, backend-independent IR. The scalar subset includes signed and unsigned widths, `usize`, `float`, `f32`, numeric `as` and `convert(value, Type)?`, scalar `constexpr` bindings, bitwise operators, powers, and explicitly typed half-open ranges. Checked conversions can propagate to the executable entry point in this release. Version 0.4 adds typed user functions, overloads, named and default arguments, variadic slices, and recursive calls. Option and Result support scalar payloads, with exhaustive matching and inferred typed errors across calls. Typed propagation returns through Rust scopes so ordinary cleanup runs. Rust exports include `source-map.tsv` mapping generated statement lines to C∆ source lines and byte columns.

**Inferred locals and Python-style ranges.** `auto total = 0` infers a mutable local of type `int`. The prelude's `range()` supports one, two, or three integer arguments, exclusive stops, and either direction. A `Range` can be reused in `for`, sliced or indexed, and tested for membership without materializing its elements.

**Source diagnostics.** cdt underlines the relevant token, suggests a likely spelling, and points to the declaration when a name has gone out of scope. The default report shows up to five distinct C∆ errors. Rust backend errors include the C∆ location when available. Set `CDT_BACKEND_TRACE=1` to see the full Cargo diagnostics with the same source mapping.

**Replayable generated tests.** Set `CDT_TEST_SEED` to a decimal unsigned 64-bit integer to reproduce the same generated programs and expected values. Test cases derive independent streams by name, so test order does not affect a replay. The stress cases also vary nesting
depth, branch shapes, loop bounds, and the length of generated programs.
They compare Linux executables compiled at `-O0` and `-O3`.

## Tests

```sh
bash .github/scripts/test-smoke.sh
CDT_TEST_SEED=42 bash .github/scripts/test-shard.sh 3 10
```

GitHub Actions runs ten Linux jobs using the official Rust image for the pinned toolchain. Each job lists the tests, sorts names within each suite, and runs its share by ordinal modulo ten. CI derives distinct, replayable seeds from the commit and shard index. Use `--list` to see a shard without running its cases. The smoke command runs locally before a push.
Run `bash .github/scripts/watch-ci.sh` after pushing. The watcher subscribes to associated open pull requests and reports failed jobs as they complete.

The language conformance suite varies bounded inputs and reports the program and seed for replay. The separate teaching-example suite checks every example's output and the relevant structure of its generated Rust. Linux x86-64 GNU binary-size tests fail when a stripped `--release -Oz` executable grows more than 8% above its recorded baseline. CLI diagnostics and offline Rust export also have their own tests. [Size budgets](benchmarks/binary_size/README.md)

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

Create an application or a library scaffold, then choose a cached or
vendored installation for each native dependency.

```sh
cdt create demo
cd demo
cdt add omardev29/extended_math
cdt --release
```

`cdt vendor omardev29/extended_math` is the alternative installation mode
for a fresh dependency. Use `cdt create --lib my_library` to scaffold a
library and `cdt` to check its public module. See the [native package
guide](docs/native-packages.md) for aliases, pins, and offline builds.

## Ownership

Use `var title: String = "Hello"` to create an owned copy of a text literal
or `var title: String = view` to copy a `str` view. The explicit constructor
also works, for example `auto title = String(view)`. A plain literal with
`auto` infers `str`.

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
randomness. The prelude provides core functions such as `println`, `input`,
`random`, and `range`. Other library functions require an import. With
`import std` or `import std.*`, write `std.math.abs(value)`. With
`import std.math` or `import std.math.*`, write `math.abs(value)`.

See the [file and time examples](https://github.com/omardev29/cdelta-std/tree/main/examples) for complete programs.

Indent source blocks with tabs. Generated release projects use one codegen
unit, symbol stripping, and abort on Rust panic. Release uses Thin LTO at
numeric optimization levels and fat LTO for `-Os` and `-Oz`. Generated projects
compile only the C∆ runtime modules referenced by the emitted Rust. An import
alone adds no runtime dependency.

At `-O2`, `-O3`, `-Os`, and `-Oz`, cdt has a 4096-step budget per attempt
to fold a scalar loop. Steps count visited statements and loop iterations.
If the budget runs out, cdt emits the runtime loop.


## Truth values and native services

Conditions, `not`, `and`, and `or` accept Booleans, positive numbers,
nonempty strings, and nonempty arrays as true values. Negative numbers,
zero, empty strings, and empty arrays are false.

`schedule.every(0.5)?` creates a timer. Use `schedule.wait(timer)` to
wait for a tick or `schedule.pending(timer)` to check without blocking.
`watchsys.watch("config.toml")?` watches a path. Call
`watchsys.poll(watcher)?` to read the changes since the previous snapshot.

For a runnable CLI with a typed `_app`, see [the CLI examples](https://github.com/omardev29/cdelta-std/tree/main/examples/cli).

See the [service contracts](docs/standard-2027.md#scheduling-file-watches-and-command-line-apps)
for argument types, error handling, and polling behavior.

## Classes and properties

A class owns its fields. `Class.new(...)` evaluates field defaults and runs its
optional `_init`. Class methods can address fields directly or through `self`.
Use `private:` and `public:` at member indentation. An inline `get:` or
`set(value):` can validate a property or compute its value. A property can also
link to existing accessor methods.

Classes can extend one base and override methods explicitly. Concrete calls
use a statically resolved method. `Ref[C]` and `Ref[Dyn[C]]` are checked shared
views in cdt 0.9. A trailing `?` makes a view nullable. Check for `null` or
match both cases before accessing the view. Dynamic views carry the full
concrete receiver without heap allocation.

See the runnable [property](examples/classes/property.cdt) and
[polymorphic view](examples/classes/polymorphic_view.cdt) examples.


## Rust, C, and C++ dependencies

Use `cdt add --rust regex` to install a Rust crate, then `import rust.regex.Regex` to call its supported APIs. For C and C++, cdt discovers compatible functions from configured C headers and supports compiled bridges. The [Linux interoperability guide](docs/interop.md) has working examples, the ownership contracts, and the supported boundary.

## C∆ optimization in 0.10

`-O0` keeps the checked C∆ IR without optional passes. `-O1` folds
checked scalar expressions and removes unreachable code and unused literal
bindings. `-O2`, `-O3`, `-Os`, and `-Oz` also evaluate bounded deterministic
loops and use proven ranges for fixed-array reads. Rust still receives its
matching profile. The source checker reports a demonstrable integer
overflow on an unconditional path even at `-O0`. The runtime still checks
data-dependent arithmetic and paths the checker cannot establish. [Reproduce the benchmarks](benchmarks/README.md)

### Minimal Linux executables

On Linux x86-64 use `--runtime=libc` for prelude-only programs using the
system C library, or `--runtime=bare` for direct Linux syscalls.

```sh
cdt --release -Oz --runtime=bare examples/hello.cdt -o hello
./hello
```

See the [runtime and concurrency contracts](docs/standard-2027.md#concurrency)
for the optional hosted `std.thread` and `std.task` modules and the minimal
runtime restrictions.

## Verification and contracts

Save as `app.cdt`. The caller must satisfy `@requires`. Every normal return must satisfy `@ensures`.

```cdelta
@requires(x >= 0 and x <= 100)
@ensures(result > x)
func increment(x: int) -> int:
	return x + 1
func main() -> void:
	println(increment(6))
```

With cdt installed, choose any check. Kani needs rustup and Kani 0.68.0. Direct export uses [Lean 4.19.0](https://github.com/leanprover/lean4/releases/tag/v4.19.0) on `PATH`.

```sh
cdt --contracts app.cdt -o app && ./app                  # Runtime check for 6
cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup  # Once
cdt --contracts --verify=kani app.cdt                    # Expect "outcome":"verified"
cdt --contracts --verify-ir increment app.cdt           # Compare scalar IR with generated Rust
cdt --contracts --verify-opt increment -O3 app.cdt      # Compare against -O0
cdt --export-lean app.cdt -o Model.lean && lean Model.lean  # Fresh file, expect exit 0
cdt --export-lean=aeneas app.cdt -o RustModel.lean    # Optional Aeneas + Charon extraction
```

For [translation and interleaving checks](docs/translation-validation.md), try `cdt --export-lean=generator -O3 tests/verification/models/generator_loop.cdt -o Loop.lean && lean Loop.lean`.

Kani checks all 101 allowed inputs and the call from `main`. Use `@invariant(condition)` above a loop for bounded checks. Direct Lean checks the contract model. Aeneas extracts Rust definitions for separate proofs. [Scope, limits and troubleshooting](docs/verification.md).
