# Checked arithmetic across C∆, Rust, and C

Run from the root of the cdt checkout on Linux.

```sh
cargo build --frozen --release
bash benchmarks/runtime/arithmetic/measure.sh
```

The benchmark runs the same integer recurrence in [C∆](kernel.cdt),
[Rust](kernel.rs), and [C](kernel.c). The two evolving states feed the next
iteration and the final checksum is printed. The sources check unsigned
64-bit addition and multiplication. The per-iteration masks bound the
states and make the arithmetic representable. The optimized compiler
can remove checks after proving their failure paths are unreachable.

- **Small deterministic** uses a fixed seed and 384 iterations.
- **Large deterministic** uses the same fixed seed and 100 million iterations.
- **Runtime input** reads both the seed (123456789) and the iteration count
  (100 million) from stdin. An additional untimed run checks that a zero
  iteration count produces zero in each language.

C∆ uses `--release -O3`, Rust uses `opt-level=3`, and both use Thin LTO,
one codegen unit, and panic abort. The C build uses GCC `-O3 -flto`
and checked arithmetic builtins. The benchmark excludes compilation,
includes executable startup and I/O, rotates language order, discards one
warmup per binary, and verifies that all checksums agree. It reports 31
samples for the small case and nine for each large case. The large-case
CPU time is the child process's user plus system time reported by Bash.
The Linux arithmetic budgets CI job uses the original nine wall medians
below and fails if a new median exceeds its reference by more than 20%.
Thresholds are exact. The unit test covers equality and either side of the
limit. The timing check emits a separate GitHub Actions error for every
workload and language that exceeds budget. Per-run extremes remain visible
in the output.

Run the same gate on Linux with the pinned Rust compiler and GCC 14:

```sh
bash .github/scripts/test-arithmetic.sh
```

The check uses one available logical CPU. Wall times are sensitive to
hardware and contention. The ceilings stay fixed across machines and are
never recalculated from recent runs.

## Why the shapes differ

At C∆ `-O3`, the generated Rust for the small workload writes the literal
`1288868672_u64`. At `-O0`, the emitted Rust contains the loop. The
disassembly of hand-written Rust and C retains the small loop with the
toolchains below. The wall time at this scale is dominated by executable
startup and printing.

For 100 million iterations, the C∆ bounded evaluator reaches its step
budget even when the input is fixed. With stdin input, the values are
unknown at transpilation. In both cases the emitted Rust retains the
loop and explicit checked operations. The hot machine-code loops for
C∆ and hand-written Rust have the same arithmetic instruction sequence
apart from register allocation and are unrolled by two. GCC retains
one iteration per back edge with a different instruction schedule. The
overflow branches are absent from all three hot loops. The checks
remain in the source semantics.

## Reference measurement

Linux x86-64 on an AMD EPYC 9V74, pinned to a single logical CPU with
`taskset`, using cdt 0.10.0, Rust 1.100.1, and GCC 14.2.0. All numbers are
milliseconds. The range is the observed minimum and maximum wall time.

| Workload | Language | Median wall | Wall range | Median CPU | Checksum |
| --- | --- | ---: | ---: | ---: | ---: |
| 384 fixed iterations | C∆ | 0.907 | 0.813–1.434 | | 1288868672 |
| 384 fixed iterations | Rust | 0.966 | 0.849–1.149 | | 1288868672 |
| 384 fixed iterations | C | 0.692 | 0.626–1.146 | | 1288868672 |
| 100 million fixed iterations | C∆ | 204 | 198–222 | 204 | 2719766912 |
| 100 million fixed iterations | Rust | 205 | 198–213 | 205 | 2719766912 |
| 100 million fixed iterations | C | 185 | 181–200 | 185 | 2719766912 |
| 100 million iterations read from stdin | C∆ | 205 | 201–438 | 205 | 2719766912 |
| 100 million iterations read from stdin | Rust | 218 | 202–278 | 218 | 2719766912 |
| 100 million iterations read from stdin | C | 201 | 189–418 | 201 | 2719766912 |

C∆ and Rust have nearly identical median times for the large fixed run.
GCC finishes it sooner on this machine with a differently generated
loop. The ranges overlap for the runtime inputs, and the two LLVM hot
loops match. The measurements do not establish a general advantage
between the C∆ and Rust programs.

## Experimental Rust GCC backend

The ordinary cdt release uses rustc's LLVM backend. A separate local
comparison can use `rustc_codegen_gcc` for both hand-written Rust and
cdt's emitted Rust. It needs a compatible nightly with the
`rustc-codegen-gcc` component and the matching patched `libgccjit.so`
from the [upstream GCC builds](https://github.com/rust-lang/gcc/releases).
Set the library path to the complete file name.

```sh
rustup toolchain install nightly-2026-12-14 --profile minimal --component rustc-codegen-gcc
CDT_GCC_TOOLCHAIN=nightly-2026-12-14 CG_GCCJIT_LIBRARY_PATH=/absolute/path/libgccjit.so \
  bash benchmarks/runtime/arithmetic/measure.sh
```

This comparison uses `-Zcodegen-backend=gcc` and disables LTO in the
two Rust builds because the original Thin LTO setting targets LLVM.
The C entry still uses the system GCC with `-flto`. The nightly's
precompiled Rust standard library is reused. Keep these exploratory
results separate from the pinned LLVM thresholds.

Measured on the same AMD EPYC 9V74 with `rustc 1.102.0-nightly`
(`a27f10be2`). The matching upstream libgccjit build was
[`b2c0b1740db2`](https://github.com/rust-lang/gcc/releases/tag/master-b2c0b1740db2e3b574f99f3bea161257a3eb15d5).
These are wall medians and observed ranges, in milliseconds.

| Workload | C∆ via Rust GCC | Hand-written Rust via GCC | System C via GCC 14.2 |
| --- | ---: | ---: | ---: |
| 384 fixed iterations | 0.833 (0.793–1.107) | 0.836 (0.799–1.151) | 0.660 (0.619–1.099) |
| 100 million fixed iterations | 188 (182–231) | 186 (183–249) | 189 (183–210) |
| 100 million iterations read from stdin | 195 (182–270) | 191 (182–266) | 197 (183–211) |

cdt still folds the 384-iteration workload before Rust codegen.
For the stdin workload, disassembly shows one iteration per back edge
in both Rust GCC binaries. Their instruction and register choices are
slightly different, with no overflow branches in either hot loop.
The observed ranges overlap throughout. Comparison with the pinned
LLVM run also changes the Rust toolchain and LTO setting.
