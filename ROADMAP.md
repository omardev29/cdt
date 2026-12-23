# Roadmap

The version numbers below are cdt releases. C∆ 2027 is the language standard selected with `-std=2027`. Its draft remains open while the implementation and conformance corpus expose gaps.

Each release is a working vertical slice. The positive counts are cumulative minimums for distinct C∆ programs that compile, link, run, and meet an asserted expectation through the normal CLI. Negative tests, Rust snapshots, unit tests, CLI tests, and proofs have separate counts. All release gates apply on Linux. The first release is gated by Linux release-mode end-to-end tests, and differential `-O0` tests become required when optimization passes land.

| Release | Milestone | Exit criteria |
| --- | --- | --- |
| 0.1 | First executable toolchain | Implemented on Linux. From a clean checkout, build with the pinned Rust toolchain and vendored dependencies. Compile simple Linux programs through the CLI to Rust and native executables. Cover `main`, script mode, basic typed values, output, exit status, and a bad source file in release-mode end-to-end tests. **20 positive cases.** |
| 0.2 | Source-processing frontend | Implemented on Linux. Land indentation and comments, the expression parser, source spans, error recovery, and pre-parser branch selection. Validate one-parameter macro expansion, hygiene, and single evaluation. Establish positive and negative parser fixtures. **40 positive cases.** |
| 0.3 | Checked scalar language and Rust backend | Implemented on Linux. Run the typed frontend through backend-independent IR to Rust. Cover numeric conversions, comparisons, operators, control flow, scalar constants, fatal failures, and evaluation order. Add generated Rust checks and source-mapped diagnostics. **70 positive cases.** |
| 0.4 | Functions and typed error flow | Supports overloads, default and named arguments, variadic slices, recursion, scalar `Option` and `Result` payloads, inferred typed errors, and exhaustive matching on Linux. General owned-payload cleanup is exercised with the ownership track. **100 positive cases.** |
| 0.5 | Edition-aware packages and reproducible builds | Implemented for scalar functions and constants. Resolve local and commit-pinned Git packages, `export`, `using`, initialization cycles, and per-configuration lock resolutions. Check package editions, conditional edges, and stale locks. **120 positive cases.** |
| 0.6 | Ownership and borrowing | Implemented for owned text and scalar fixed arrays on Linux. Check inferred String parameter modes, moves, last-use views, disjoint slice reborrows, single-origin returns, and eligible immutable shared ownership. **150 positive cases.** |
| 0.7 | Generic values and standard collections | Implement initial constrained generic specializations, dynamic arrays, checked views, ordered dictionaries, nominal scalar-payload enums, and owned `Variant`. Diagnose unsupported escaping borrows. **180 positive cases.** |
| 0.8 | Portable standard library | Implemented typed console and file I/O, interpolation and UTF-8 views, checked math, time, and seeded random on Linux. Size profiles use fat LTO and release strips symbols. **210 positive cases.** |
| 0.9 | Classes, properties, and dispatch | Implemented on Linux. Value classes, constructors, access sections, inheritance, abstract methods, property accessors, nullable shared views, and explicit dynamic dispatch. Check definite initialization and cleanup on typed error paths. Exclusive class-reference views remain an extension to the initial implementation. **245 positive cases.** |
| 0.10 | Semantics-preserving optimization and native C∆ packages | Implemented on Linux. Checked constant folding, bounded loop evaluation, dead-code elimination, fixed-array range analysis, and optimization profiles. Compare `-O0` with optimized executions and report [runtime, binary size, and compile time](benchmarks/README.md). [`cdt create`, `cdt add`, and `cdt vendor`](docs/native-packages.md) scaffold and install native C∆ packages. Compile the same pinned [extended_math](https://github.com/omardev29/extended_math) revision through the cache and from an offline vendored dependency graph. **270 positive cases.** |
| 0.11 | Automatic Rust crate integration | Implemented on Linux. Use `cdt add --rust` or regular Cargo manifests. Discover reachable public signatures with the resolved Cargo features, call supported symbols directly, and inspect transitive sources in strict mode. Tested with memchr, regex, and a constructor-and-method fixture. [Supported Rust signatures and inspection limits](docs/interop.md#rust-crates). **285 positive cases.** |
| 0.12 | Best-effort native interoperability | Implemented on native Linux x86-64. Discover scalar and call-borrowed buffer signatures from GCC headers, validate C-string conversions, and compile C++17 bridges. Linux fixtures cover the official libc entry and a bridge with layout assertions, callback lifetime, thread affinity, and cleanup. Ownership-sensitive native types require a bridge. [Supported native contracts](docs/interop.md#c-headers-and-local-libraries). **300 positive cases.** |
| 0.13 | Formal verification with Kani | Implemented on Linux with Kani 0.68.0. Rust harnesses exercise verified properties, counterexamples and exhausted bounds. The JSON report records the profile, target, harness, bound and model assumptions and remaps supported locations. **315 positive language cases, separate from proofs.** |
| 0.14 | Contracts and experimental Lean export | Implemented `@requires`, `@ensures`, bounded loop invariants, aggregate contracts, automatic caller harnesses and domain reachability checks. Experimental `--verify-ir` compares scalar IR and emitted Rust with Kani. Direct Lean 4.19.0 checks pure branches, calls, records and bounded products. Optional Charon and Aeneas extract Rust models. Kani validates individual optimizations against the unoptimized translation with `--verify-opt`. See the [verification guide](docs/verification.md) for the subset and evidence boundary. **330 positive language cases.** |
| 0.15 | Release candidate and standard freeze review | Audit feature coverage against the draft, resolve gaps with executable conformance cases, and check offline reproducibility and backward compatibility of agreed semantics. Keep a separate negative and Rust-output suite. **350 positive cases.** |
| 1.0 | Stable Linux compiler for the closed 2027 standard | Publish the tested Linux support matrix, the conformance report with **at least 350 positive compile-and-run cases**, an independent generated-Rust suite, the offline build procedure, an automatic Rust interoperability coverage report, and verification instructions and support limits. Release after the 2027 standard closes and the stable backend and Kani gates pass. |

The [advanced and strict analysis profiles](docs/static-analysis.md) extend 0.14. The Linux proof job checks accepted programs, rejected obligations and deliberately corrupted abstract facts against pinned Z3.

Windows native support remains a future platform track. The formal verification extension provides results for the harnesses and models it can check. The experimental Lean path has its own scoped acceptance criteria.

## Translation validation track

1. Check source ownership rules and model aggregate values on typed IR. Rust remains responsible for low-level lifetime and alias safety.
2. Compare candidate transformations with pre-optimization computations. Expand the current scalar, loop and per-function checks.
3. Extend automatic IR to Rust comparison from pure scalar functions to aggregates and effects.
4. Keep Kani mandatory for the selected level 3 comparisons and automatic contract harnesses. Track unsupported domains.
5. Increase standard library proof coverage beyond the initial checked arithmetic implementations.
6. Extend the Lean core model and connect its theorems to concrete lowering rules.
7. Keep rustc and LLVM in the trusted base. Use optional compiler consistency checks during code generation.
8. Check machine instruction invariants where supported. Machine memory safety remains a toolchain assumption.
9. Inspect ELF layout and permissions after linking and before publication. No certificate format is planned.

See [current coverage and limitations](docs/translation-validation.md).
