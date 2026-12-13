# C∆ standard library

`cdelta-std` is the independent Rust implementation of C∆ standard library services. The [C∆ 2027 draft](https://github.com/omardev29/cdt/blob/main/docs/standard-2027.md) defines the language-facing contracts.

The 0.1 crate provides the fallible console output used by cdt's first Rust backend. It has no third-party dependencies and is built and tested on Linux. Later backends can share the Rust implementation through a versioned C ABI facade as those services are added.

The reference toolchain is Rust 1.100.1 and its bundled Cargo. The manifest declares a minimum Rust version, so newer compatible stable toolchains can be used with `cargo +stable test --frozen` or an explicit toolchain override.

```sh
cargo test --frozen
```
