# Translation validation on Linux

The analysis flag selects the source analysis. The check level separately
controls how much work cdt does to validate the translation. No flags
means the usual base analysis at level 1. No certificate is generated.

| Invocation | Required work |
| --- | --- |
| `cdt app.cdt` | Type, ownership and effect checks, base analysis and normal build |
| `cdt -fanalyze-ultra app.cdt` | Also enable contracts and require the Z3 obligations before optimization |
| `cdt -fanalyze-ultra --check-level=2 -O3 app.cdt` | Also compare eligible pre-optimization functions with optimized emitted Rust on samples |
| `cdt -fanalyze-ultra --check-level=3 -O3 app.cdt` | Also require Kani 0.68.0 for the eligible translation comparisons |
| `cdt --release --check-llvm --check-binary app.cdt` | Request additional LLVM checks and inspect the linked Linux executable |

Levels 2 and 3 can also accompany base or advanced analysis. They use hosted
builds or Rust exports without foreign dependencies. They compile and run
generated **test functions** in a temporary Cargo project, even with `-R`.
Only the explicit `--replay-threads` option calls the application entry. Only use trusted projects and
toolchains. A failed gate prevents publication of the requested output.
The LLVM and ELF switches are independent and require a native executable
build.

## What is compared

```cdt
@requires(price >= 10 and price <= 10000)
@ensures(result == price - 10)
func discount(price: int) -> int:
	return price - 10

func main() -> void:
	println(discount(100))
```

Save as `app.cdt` and try the ultra commands above. Run `./app` to see 90.

1. Before cdt optimization, a [reference translator](../src/verification/equivalence.rs)
   emits a calculation separate from the production emitter. Each checked
   integer intermediate is evaluated in i128 and narrowed to i64.
2. After cdt optimization, level 2 runs this calculation beside the emitted
   candidate in Cargo's test profile. The samples include small integers,
   limits and Booleans. Up to 128 tuples are attempted per function.
   Precondition failures and exhausted reference fuel are excluded.
   On reference arithmetic or index faults the disposable build must raise
   the private marker substituted at the fatal exit. An unrelated panic,
   normal return or recoverable error fails this comparison. At least one successful comparison is required
   for each selected function. A mismatch fails the build. This is a test.
3. Level 3 additionally checks the comparison on symbolic inputs under the
   preconditions using the hosted Kani proof emission of the optimized IR.
   It checks reachability and result equality. The JSON report lists the
   requested harnesses. Unavailable Kani, missing harness evidence or an
   inconclusive result fails the build. Kani models fatal paths as panics.
   Level 3 also includes the [automatic contract and caller harnesses](verification.md)
   generated from the original call graph. Their input bounds still apply.
   An unsupported automatic harness fails the requested verification.

Eligible functions are synchronous, pure int/bool computations with scalar
parameters, scalar or scalar-payload Result returns, local nonempty scalar
arrays, indexed writes, acyclic calls, early returns, bindings, assignments, arithmetic,
branches and simple scalar while and unit range loops. Reference execution
uses a 4,096-iteration budget per returning block, shared by nested loops.
Exhaustion excludes that sample and fails a symbolic check if reachable.
Kani also enforces its own unwinding bound. Unsupported bodies, including recursion,
aggregate inputs and I/O, are outside this comparison. Skipped functions
are reported. Use `--require-coverage` at levels 2 or 3 to reject omitted
function roots and unsupported entry schedules. The count excludes generated
predicate helpers, the separately modeled entry point and the runtime.
It measures selection, never path coverage. At least one eligible function
is required unless using level 2 thread replay. The named `--verify-opt`
mode remains useful for deterministic loops outside the independent reference.

## Observable behavior and independent workers

Validation compares results and visible effects. A valid input must still
produce the same value. A recoverable error must keep its tag and payload.
Extra internal checks are allowed. A detected fatal source fault must still
stop the computation. Its exact diagnostic text and source position are
outside the comparison.

At levels 2 and 3, cdt also tries to interpret the entry point twice, before
and after optimization. It compares the entry return and the allowed traces
of console calls. A write records its stream, newline flag and formatted
value. Each isolated worker inherits the parent's preceding writes. The
parent can continue independently until a join merges the worker's writes
into its history. Dropping a handle joins at block exit. A discarded spawn
joins immediately. Output order within each lane remains observable.

The [search](../src/verification/schedules/graph.rs) explores all reachable
prefix states of the optimized graph and keeps **all** consistent prefixes
of the original graph, including ambiguous matches for identical writes.
The optimized graph may restrict scheduling. Every complete output order it
allows must also be allowed by the original. This is a finite language
inclusion check over two concrete IR executions. It assumes isolated worker
state, successful console calls and successful OS thread creation. It
does not explore byte-level I/O, shared memory, weak atomics, arbitrary
locks, external input or scheduler fairness.

The interpreter supports concrete scalar arithmetic, simple arrays, calls,
branches, bounded loops, spawn and join. Limits are 4,096 interpreter
steps, depth 48, 32 workers and 64 writes. The search budgets one million
source event inspections. Unsupported source schedules are reported.
After a source graph is accepted, an unsupported candidate, a search limit
or an unexpected order fails the comparison.

Use a trusted example for the optional executable check.

```sh
cdt --check-level=2 --replay-threads -O3 -R tests/verification/models/workers.cdt
```

This flag runs the generated entry point **16 times**. Only the temporary
console sinks are replaced with a synchronized event recorder. Each run
must have a successful entry result and a permitted trace within a shared
ten-second replay timeout. Instrumentation affects scheduling. These runs
sample real Rust execution and cannot establish every native interleaving.
Level 2 accepts replay as a standalone check for workers with output.
Level 3 always requires an eligible symbolic function too.

## Lean translation instances

```sh
cdt --export-lean=generator -O3 tests/verification/models/generator_loop.cdt -o Loop.lean
lean Loop.lean
cdt --export-lean=generator -O3 tests/verification/models/workers.cdt -o Workers.lean
lean Workers.lean
```

Use Lean 4.19.0 and fresh output files. This mode needs no user contract.
[Generator.lean](../proofs/Generator.lean) defines source expressions,
a separate guarded target, state updates, early returns, branches and
fuel-bounded loops. Structural inductions establish lowering for every
modeled tree, environment and loop fuel. Other theorems cover literal
folding, propagation, branch selection, successful pure loop simulation
with extra fuel, proven bounds, silent unused results, error propagation
and schedule refinement by adding precedence edges.

For each eligible scalar function the [independent template checker](../src/verification/lean/generator.rs)
matches the entire hosted Rust definition, including checked operators,
against the optimized IR. It emits the original and optimized trees and a
Lean goal comparing the observable result of compiled optimized code with
the original for all input environments, using 4,096 iterations per loop.
Arithmetic failure and exhausted fuel are distinct. Definitional equality
can fail on correct but complex transformations. Matching exhaustion on
both sides proves nothing about subsequent iterations or termination.
For isolated worker graphs, Lean checks matching event identities, labels
and preserved predecessors. Hex labels encode the stream, newline flag
and UTF-8 bytes. This sufficient condition is stricter than trace inclusion.

Export writes obligations. Only successful Lean checking discharges them.
Unsupported functions are named on stderr. No eligible instance is an error.
The frontend, IR serializer, Rust template matcher, event extraction and
the mapping of checked Rust primitives to the model remain trusted. Lean
does not parse Rust, verify the implementation of cdt itself, or establish
a theorem about rustc, LLVM, the linked executable or the OS.

## Source proofs and trust

The [ultra pass](static-analysis.md) still checks each supported function
over its input domain, even if a translation comparison skips it. Its
safety proof precedes optimization. Automatic comparison checks the combined
effect of cdt optimization and Rust generation for selected calculations.
Both share frontend type checking and precondition translation. A bug in
those shared components may escape both checks.

CI runs [Lean definitions and theorems](../proofs/Core.lean) for a fragment
of checked signed arithmetic and branching. They cover constant addition
folding, zero branches, successful narrowing and a separate strictly
increasing join-depth relation. These are model theorems. Connecting all
compiler rules and the scheduler implementation to them remains open.
[Standard library harnesses](../proofs/stdlib.rs) check the vendored
implementation of signed 8-bit checked addition, multiplication and division
and signed 64-bit checked addition against wider arithmetic.

## Native checks

* `--check-llvm` enables LLVM's dominator, loop, MemorySSA, register allocation
  and machine-instruction consistency checks through rustc on the final
  application crate. Availability depends on the bundled LLVM build.
  This does not compare the meaning of arbitrary LLVM transformations.
* `--check-binary` reads the linked file before publication on Linux x86-64
  and AArch64. It checks the ELF64 header, native machine, program-header
  table, segment file bounds, load layout and executable entry point. It
  rejects overlapping load address intervals, writable executable load
  segments and missing, duplicate or executable GNU stack declarations.
  It performs no execution, disassembly or inspection of external shared
  objects. Permissions are checked at the segment level.

Memory safety still relies on ownership checking, rustc, LLVM, runtime
implementations, the linker and platform. Neither native option proves the
absence of invalid memory accesses, allocation failures or stack exhaustion.
