# cdt 0.10 baselines

Build the pinned toolchain and run the benchmark from the repository root.

```sh
cargo build --frozen --release
bash benchmarks/measure.sh
```

The [runtime workload](runtime/bounded_sum.cdt) reads 250,000 repetitions from
stdin, repeatedly calculates the sum from 0 to 79, and prints 790,000,000.
The driver checks that result in every profile. These are medians of three
wall-clock measurements on Linux x86-64 GNU with Rust 1.100.1. Build time
includes cdt and Cargo building a fresh generated project. Runtime includes
starting the executable and its one input and output operation.

| C∆ release profile | Cold build | Runtime | Workload ELF | Hello world ELF |
| --- | ---: | ---: | ---: | ---: |
| `-O0` | 864 ms | 207 ms | 734,216 bytes | 716,544 bytes |
| `-O2` | 2,858 ms | 4 ms | 352,640 bytes | 315,912 bytes |
| `-Oz` | 3,448 ms | 5 ms | 312,360 bytes | 282,424 bytes |

This workload includes both cdt's bounded-loop evaluation and Rust's selected
optimization profile. The generated-Rust regressions isolate cdt's
transformations. The low millisecond runtime in optimized builds is close to
process-launch overhead on this machine. The [size budgets](binary_size/README.md)
use separate fixed inputs and limits in CI.

For a cross-language comparison, see
[checked arithmetic across C∆, Rust, and C](runtime/arithmetic/README.md).
