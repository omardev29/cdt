# cdt

`cdt` is the planned Rust implementation of the C∆ transpiler. Its first backend emits Rust and uses Cargo and rustc to build native executables. Linux is the initial tested platform.

This repository contains the implementation layout and design documents for the first development cycle. The C∆ 2027 standard remains a draft.

- [C∆ 2027 draft standard](docs/standard-2027.md)
- [Roadmap from cdt 0.1 to 1.0](ROADMAP.md)
- [Repository rules](AGENT.md)
- [Spanish design repository](https://github.com/omardev29/cdelta)

The version of cdt and the year of a C∆ standard are independent. The planned `-std=2027` option selects the language rules of the first draft.
