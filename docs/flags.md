# cdt command-line flags

This reference covers cdt 0.14 on Linux. Start with `cdt [options] [file.cdt]`.
Without a file, cdt uses the package entry from `cdt.toml`. A normal application build
checks C∆, generates Rust and runs Cargo to link the executable. A library build
checks the generated project without linking an application.

| Goal | Command |
| --- | --- |
| Iterate locally | `cdt app.cdt` |
| Build for speed | `cdt --release app.cdt -o app` |
| Prioritize size | `cdt --release -Oz app.cdt -o small` |
| Inspect optimized Rust with source comments | `cdt -O3 -R -verbose-rust app.cdt -o app-rust` |
| Look for failing inputs | `cdt -fanalyze app.cdt` |
| Require proofs before building | `cdt -fanalyze-ultra --deny-unsafe --release app.cdt` |

Jump to [optimization](#optimization), [analysis](#safety-analysis),
[Rust output](#rust-output), [verification](#contracts-and-verification),
[runtimes](#runtimes), [build options](#build-options),
[packages](#packages) or [warnings](#warnings).

## Optimization

**Use uppercase `-O` for optimization and lowercase `-o PATH` for output.**
The last optimization flag wins. It controls both cdt's transformations before
Rust emission and the Rust optimization level in the generated Cargo manifest.

| Flag | Effect |
| --- | --- |
| `-O0` | Default development level. Skip the optional cdt optimizer. Required constant evaluation and safety checks still run. |
| `-O`, `-O1` | Fold known expressions, simplify control flow and remove eligible unused work. Set Rust level 1. |
| `-O2` | Also evaluate eligible scalar loops and simplify fixed-array accesses with proven bounds. Set Rust level 2. |
| `-O3` | Use the same cdt passes as `-O2` and request Rust level 3. Default with `--release`. |
| `-Os` | Use the higher cdt passes and Rust's size-oriented level `s`. |
| `-Oz` | Use the higher cdt passes and Rust's more aggressive size level `z`. Measure both size levels on your workload. |
| `--release` | Select the release build and directive profile. Default to `-O3` unless an optimization level is explicit. |

`-O3` alone keeps the development profile. `--release -O0` selects release
with level 0. Generated release profiles use one code generation unit, strip
symbols, abort on Rust panic and use thin LTO for numeric levels or fat LTO
for `-Os` and `-Oz`. Checked arithmetic keeps its C∆ semantics at every level.

Loop folding has a budget of 4,096 steps **per attempt**, counting visited
statements and loop iterations. A remaining loop in `-R` can still disappear
when rustc optimizes it. The analysis budgets below are independent.

## Safety analysis

Every build and export runs the base analysis on typed IR before optimization.
Choose at most one additional level. Neither level removes runtime checks.

| Level | What happens |
| --- | --- |
| Default | Reject proven unconditional faults using constants, intervals, bounds and bounded execution. Retain checks when facts are unknown. |
| `-fanalyze` | Track symbolic paths, bit masks, divisibility, array contents, dictionary keys, calls and loop summaries. Reject inevitable failures. Report concrete failing inputs as warnings. Unsupported cases can remain unresolved. |
| `-fanalyze-ultra` | Enable contracts and require Z3 4.8.12 on PATH. Reject unproved safety or termination obligations, unsupported constructs, inconsistent domains, missing tools and inconclusive results. |
| `--deny-unsafe` | Apply an independent policy to detected unsafe code and uninspectable foreign artifacts. Reject C imports and minimal runtimes. This policy can be combined with either level on hosted builds. |

For a function returning `12 / x`, an advanced build can warn about `x=0`
even if main passes 2. Ultra checks each function's allowed inputs. Handle
zero inside the function or use `@requires(x != 0)` when excluding zero is
part of the API. Ultra also checks the callers.

**What a proof covers.** For a guarded read, cdt asks Z3 whether the path
conditions can hold together with an index below zero or at least the array
length. An unsatisfiable query rules out that fault in the model. A satisfiable
query exposes a possible violating state. Feasibility checks instead require
a satisfiable domain. Ultra also checks inductive invariants, decreasing
measures and selected abstract deductions.

Ultra works on the pre-optimization model. It currently rejects foreign
dependencies, shared mutable state and other
unmodeled effects. It trusts the translation and solver. It does not check
the final machine code, stack capacity, allocation success or OS behavior.
See [static analysis](static-analysis.md) for proof rules, costs and limits.

### Cost and extra validation

| Flag | Effect |
| --- | --- |
| `--check-level=1` | Default. Run the selected source analysis, including mandatory Z3 with ultra. |
| `--check-level=2` | Compare eligible IR and Rust functions on samples and check supported entry schedules before and after optimization. |
| `--require-coverage` | At levels 2 and 3 reject omitted function roots or an unmodeled entry schedule. |
| `--replay-threads` | At levels 2 and 3 execute a trusted threaded entry 16 times in a temporary project and check its console traces. |
| `--check-level=3` | Also require Kani 0.68.0 symbolic translation checks before publication. |
| `--exact-float` | With ultra, require exact results for modeled floating arithmetic and square root. |
| `--check-llvm` | Request LLVM consistency checks during native application code generation. |
| `--check-binary` | Inspect ELF layout and execution permissions before publishing the Linux executable. |

See [translation validation](translation-validation.md) for supported functions,
tool dependencies, sample execution, proof scope and native checks.

## Rust output

| Flag | Effect |
| --- | --- |
| `-R` | Write a standalone Cargo project to a new directory, by default `app.rust` for `app.cdt`. Stop before building the executable. |
| `-verbose-rust` | Require `-R` and add C∆ source locations and source lines to generated Rust comments. |
| `-o PATH` | Set the executable path, new Rust directory with `-R`, or new Lean file with a Lean exporter. An ordinary library check has no executable output. |

Compare the two stages in fresh directories.

```sh
cdt -O0 -R app.cdt -o plain
cdt --release -R -verbose-rust app.cdt -o optimized
cargo build --frozen --release --manifest-path optimized/Cargo.toml
```

Inspect `src/main.rs`, `Cargo.toml` and `source-map.tsv` in the export.
The Cargo command selects the release profile separately. Match the profile
used during export when source directives depend on it.

## Contracts and verification

Ultra runs Z3. Level 3 additionally invokes Kani. The following explicit verification modes run separately at level 1. See the
[verification guide](verification.md) for setup, supported functions and
how to interpret results.

| Flag | Effect |
| --- | --- |
| `--contracts` | Enable runtime checks for `@requires`, `@ensures` and `@invariant`. Use explicitly for annotated programs unless ultra or a Lean exporter already enables them. |
| `--verify=kani` | Run Kani on hosted Rust and emit a JSON outcome. Use `--contracts` for automatic contract and caller checks. |
| `--verify-ir NAME` | Invoke Kani with a generated harness comparing a supported scalar function's IR reference calculation and emitted Rust. |
| `--verify-opt NAME` | Invoke Kani to compare the selected function before and after cdt optimization. Defaults to `-O3` and requires a nonzero level. |
| `--harness-file PATH` | Replace automatic selection with a Rust file containing `#[kani::proof]` harnesses. |
| `--harness NAME` | Filter Kani to a named harness. Other callers may then be unchecked. |
| `--unwind N` | Positive Kani loop unwinding bound. Defaults to 10 or 5 with automatically generated symbolic text. Exhaustion leaves the proof unresolved. |
| `--export-lean`, `--export-lean=direct` | Generate a Lean model and theorem statements with proof scripts for supported functions. Check the new file with Lean. Default path for `app.cdt` is `app.lean`. |
| `--export-lean=generator` | Export checked lowering, per-function optimization and isolated worker graph obligations for Lean 4.19. Accepts optimization flags. |
| `--export-lean=aeneas` | Extract Lean definitions from generated Rust via Charon and Aeneas. Typechecking those definitions alone establishes no contract theorem. |

```sh
cdt --contracts --verify=kani app.cdt
cdt --contracts --verify-ir increment app.cdt
cdt --contracts --verify-opt increment -O2 app.cdt
cdt --export-lean app.cdt -o Model.lean && lean Model.lean
```

Kani and Lean use hosted development mode at `-O0` except for the optimized
side of `--verify-opt`. Use separate commands for Kani, Lean and `-R`.
Kani does not accept `-o`. The two comparison modes generate their own
harnesses and cannot be combined with one another, a file or a harness filter.

## Runtimes

| Flag | Platform boundary |
| --- | --- |
| `--runtime=hosted` | Default. Use the hosted Rust runtime with access to C∆ standard modules. |
| `--runtime=libc` | Generate Rust `no_std` with C library startup, allocation and I/O. |
| `--runtime=bare` | Generate Rust `no_std` with a Linux entry point and direct syscalls, without libc or a dynamic interpreter. |

Both minimal profiles currently require `x86_64-unknown-linux-gnu` and
prelude-only programs. Standard module imports and foreign libraries are
rejected. Their low-level platform code requires unsafe Rust.

## Build options

| Flag | Effect |
| --- | --- |
| `--script` | Allow top-level statements in the entry file instead of requiring a main function. |
| `-std=2027` | Select the C∆ 2027 draft, the only supported edition. |
| `--target TRIPLE` | Explicitly select this compiler's native Linux target. Cross-compilation is unavailable. |
| `--cfg NAME=true`, `--cfg NAME=false` | Override a root package Boolean for directives such as `#if TRACE`. Repeat for different names. Conflicting values and reserved platform or profile names are rejected. |
| `--locked` | Require an existing package manifest and matching `cdt.lock` resolution for the selected configuration. |
| `--` | Stop parsing flags so the following filename can start with a dash. |
| `-h`, `--help` | Print usage and exit. |
| `-V`, `--version` | Print the cdt version and exit. |

## Packages

| Command | Effect |
| --- | --- |
| `cdt create [--lib] [--name NAME] [DIRECTORY]` | Create an application or, with `--lib`, a library. Override the package name with `--name`. The default directory is the current one. |
| `cdt add REPOSITORY [--as ALIAS] [--rev COMMIT]` | Add a native C∆ dependency using a Git URL or `owner/repo`. Set the import alias or pin a full commit ID. The initial resolution otherwise pins the default branch head. |
| `cdt vendor REPOSITORY [--as ALIAS] [--rev COMMIT]` | Resolve the same native dependency and copy it into `vendor/<alias>/`. |
| `cdt add --rust CRATE [CARGO OPTIONS]` | Add a Rust crate through Cargo. Use `cargo vendor` for Rust sources. |

See [native packages](native-packages.md) and [Rust interoperability](interop.md).

## Warnings

Warnings go to stderr. These controls do not disable mandatory safety errors.

| Flag | Effect |
| --- | --- |
| `-Wall` | Enable the logic diagnostics below. |
| `-Wextra` | Enable the additional risk diagnostics independently. Use both flags for both groups. |
| `-WNAME`, `-Wno-NAME` | Enable or disable a category, overriding group selection. |
| `-Werror`, `-Wno-error` | Promote enabled warnings to errors or restore ordinary severity. |
| `-Werror=NAME` | Enable one category and promote it to an error. |
| `-Wno-error=NAME` | Keep that category as a warning if enabled, even under `-Werror`. |
| `-w` | Silence ordinary warnings. Foreign safety diagnostics remain active. |

```sh
cdt -Wall -Wextra -Werror -Wno-error=shadow app.cdt
cdt -fanalyze -Werror=counterexample app.cdt
```

| Group | Category | Reports |
| --- | --- | --- |
| `-Wall` | `unused-variable`, `unused-parameter`, `unused-function` | Unused bindings, parameters or private functions. |
| `-Wall` | `unused-result` | A discarded result worth inspecting. |
| `-Wall` | `shadow`, `self-assignment` | A hidden binding or assignment to itself. |
| `-Wall` | `unreachable-code`, `constant-condition`, `empty-loop` | Unreachable work, fixed conditions or empty loop bodies. |
| `-Wall` | `redundant-comparison`, `duplicate-key` | Redundant comparisons or repeated dictionary keys. |
| `-Wall` | `infinite-recursion`, `conditional-fault` | Direct recursion before a visible base case or a fault on a conditional path. |
| `-Wextra` | `float-equal`, `invalid-conversion` | Floating-point equality or a suspect conversion. |
| `-Wextra` | `possible-overflow`, `possible-bounds` | Potential overflow or invalid indexing. |
| `-fanalyze` | `counterexample` | An input that reproduced a failure. Only advanced analysis performs this replay. |
