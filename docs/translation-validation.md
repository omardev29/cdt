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
The application entry point is not called. Only use trusted projects and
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
   Precondition failures and panicking reference computations are excluded
   from the sample comparison. At least one successful comparison is required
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
parameters and results, supported bindings, assignments, arithmetic,
branches and simple scalar while and unit range loops. Reference execution
uses a 4,096-iteration budget per returning block, shared by nested loops.
Exhaustion excludes that sample and fails a symbolic check if reachable.
Kani also enforces its own unwinding bound. Unsupported bodies, including nested calls,
aggregate inputs and I/O, are outside this comparison. Skipped functions
are reported. The application entry, compiler helpers and runtime are not
comparison targets. A program with no eligible function fails a level 2 or
3 request. Use level 1 for a main-only program. The named `--verify-opt`
mode remains useful for deterministic loops outside the independent reference.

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
