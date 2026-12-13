# cdt

`cdt` transpiles C∆ to Rust and uses Cargo and rustc to build native executables. Version 0.1 implements the first C∆ 2027 draft subset on Linux.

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

The exported project includes a lockfile and a source copy of the console component from `cdelta-std`. Builds and tests require no registry access once the Rust toolchain is installed.

## Language subset

The first milestone supports a parameterless `main` returning `void` or an integer exit status, or top-level statements in script mode. It includes typed `int`, `bool`, and `str` bindings, assignment, checked integer arithmetic, comparisons, Boolean operators, `if` / `elif` / `else`, `while`, `return`, and `print` / `println` statements. Output results are discarded in this subset. The full standard is the language target for later releases. Optimization flags control rustc's optimization level at this milestone.

## Tests

```sh
cargo test --workspace --frozen --release
CDT_TEST_SEED=42 cargo test --workspace --frozen --release
```

The default run varies bounded inputs in most language cases. Failures report the program and seed for replay. The language suite compiles and executes Linux binaries. CLI diagnostics and the offline generated Rust project are checked separately.
