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
No timing threshold is enforced in CI.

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
