# Linux executable size budgets

The tests use cdt to build fresh, stripped `--release -Oz` executables.
Baselines are ELF file sizes in bytes on Linux x86-64 GNU with Rust 1.100.1.
Each budget allows up to 8% above its fixed baseline.

| Input | `-Oz` baseline | `-Oz` maximum | `-O2` comparison |
| --- | ---: | ---: | ---: |
| Empty `main` | 278,784 | 301,086 | |
| [Hello world](../../examples/hello.cdt) | 282,424 | 305,017 | 315,912 |
| [Console and file I/O](../../tests/binary_size/fixtures/file_io.cdt) | 286,752 | 309,692 | 322,328 |
| [Console, text, and checked math](../../tests/binary_size/fixtures/text_and_math.cdt) | 288,600 | 311,688 | 324,800 |
| [Eight core runtime modules](../../tests/binary_size/fixtures/all_runtime_modules.cdt) | 327,120 | 353,289 | 374,880 |

The last fixture reads runtime input and exercises collections, console,
files, math, random, range, text, and time. It is 44,696 bytes larger than
Hello world at `-Oz` (+15.8%) and 58,968 bytes larger at `-O2` (+18.7%).
These are measurements of the listed programs. The operations used and the
Rust code retained after linking determine the size of other programs.

The size suite also runs the multi-module programs and checks their output.
A separate test compares Hello world with and without an unused `import std.*`
byte for byte.

```sh
cargo test --frozen --release --test binary_size
```

The regular Linux CI sharding script distributes the tests. Keep the inputs
and flags stable. When an intentional change needs a larger budget, record
the old and new measurements, target, toolchain, and reason in the change
that updates the baseline.
