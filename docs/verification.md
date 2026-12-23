# Verification on Linux with cdt 0.14

See also [automatic translation validation](translation-validation.md) for check levels 1 through 3.

A contract states what a caller must supply and what a function promises on
normal return. Start with the same source for the checks below. Each answers
a different question.

| Check | What passes | What remains open |
| --- | --- | --- |
| Run a build with `--contracts` | Every executed contract check passed on this run | Other inputs, branches and callers |
| `--contracts --verify=kani` | The selected harnesses passed Kani's checks on generated hosted Rust under their assumptions and bounds | Unselected callers, other builds, real thread schedules and behavior outside the model |
| `--verify-ir NAME` | A scalar IR reference calculation agrees with emitted Rust on the selected domain | Other functions, optimizer passes, native code and correctness of the reference model |
| `--verify-opt NAME` | Two translations return the same value within the checked domain | Shared backend errors and other programs |
| `--export-lean=aeneas` followed by Lake | The extracted Rust definitions typecheck | Contract proofs and source correspondence |
| `--export-lean` followed by `lean` | Lean checked a theorem about each exported definition for every input satisfying its hypotheses | Whether those inputs exist and whether compilation preserves the model |

There is no meaningful single percentage of the language verified. The unit
of coverage is a harness or a theorem. A filtered body proof can pass even if a caller violates the contract.
Run the default automatic Kani selection to include caller obligations.

## Setup

Start with [cdt installed](../README.md#install-with-cargo) on Linux. The
reference build uses Rust and Cargo 1.100.1. Runtime contracts need only
the normal toolchain. Both verification tools are optional and independent.

* **Kani** needs rustup, Cargo and the exact supported Kani release. From
  outside the checkout, run the following once with network access. This
  avoids inheriting the repository's offline Cargo source configuration.

  ```sh
  cargo install --locked kani-verifier --version 0.68.0
  cargo kani setup
  cargo kani --version
  ```

  Put Cargo's bin directory (usually `~/.cargo/bin`) on `PATH`. Setup
  provisions the verifier toolchain, including its nightly Rust and CBMC
  (6.11.0 in the reference run). cdt invokes `cargo kani` offline, using
  `CARGO` if set. Make dependencies available before running a proof.
* **Lean** needs [Lean 4.19.0](https://github.com/leanprover/lean4/releases/tag/v4.19.0)
  to check the file. Extract the Linux archive with `tar --zstd` and add
  its `bin` to `PATH`, or use an existing elan installation with
  `elan toolchain install leanprover/lean4:v4.19.0` and
  `elan run leanprover/lean4:v4.19.0 lean Model.lean`. Check the active
  version with `lean --version`. The output imports `Lean` and needs no
  Mathlib project. cdt can emit the file without Lean installed.

## One example from source to proof

Save this as `app.cdt` using tabs for indentation.

```cdelta
@requires(x >= 0 and x <= 100)
@ensures(result > x)
func increment(x: int) -> int:
	return x + 1
func main() -> void:
	println(increment(6))
```

```sh
cdt --contracts app.cdt -o app && ./app
cdt --contracts --verify=kani app.cdt > report.json
cdt --export-lean app.cdt -o Model.lean && lean Model.lean
```

The first command checks and builds the application, then prints `7`. Kani
checks all 101 permitted values symbolically and reports `verified`.
Lean exits successfully after proving strict increase and range safety.
Neither property distinguishes adding one from adding two. To specify
the exact answer, add `@ensures(result == x + 1)` before `func`.

### Try breaking one thing at a time

Start each row from the original example. Use a fresh Lean output name
each time. The table assumes `main` still calls `increment(6)` unless stated.

| Change | Runtime | Automatic Kani | Lean |
| --- | --- | --- | --- |
| Call `increment(101)` in `main` | Precondition fails | Counterexample in `caller_main`, helper passes | Same theorem |
| Replace `>` in the postcondition with `<` | Postcondition fails | Counterexample | Proof fails |
| Remove the entire `@requires` line | Prints 7 | Counterexample at the largest signed 64-bit input | Cannot prove the upper bound |
| Require `x > 0 and x < 0` | Precondition fails | Body inconclusive, `caller_main` fails | Theorem passes vacuously |
| Return `x * x` | Prints 36 | Counterexample, e.g. zero | Proof fails at zero |

A vacuous proof is logically valid. From contradictory hypotheses any
conclusion follows. Keep the automatic Kani reachability check or supply
a concrete witness for each Lean domain. One witness only establishes
that some input exists. Check separately that the domain includes the
boundary cases your application needs.

## Contract semantics

Use annotations immediately above a synchronous top-level `func`. Put
application logic in a helper called by `main`. The extension excludes
`main`, methods, nested declarations, async functions, generics and
variadic signatures. Scalar inputs include `int` (signed 64-bit) and `bool`. The table below lists
additional types. Results may also be `void` for runtime checks and Kani.

* Each `@requires` must hold before body effects. Multiple requirements
  narrow the domain together. Without one, the full parameter types apply.
* Each `@ensures` must hold on every normal return. cdt saves parameter
  entry values, so local shadowing cannot change their meaning. It
  evaluates the return expression once, binds its value to `result` for
  the checks, then returns that value. The name is reserved in contracted
  parameter lists and unavailable in preconditions and void postconditions.
* The rewrite covers early returns inside branches, loops, matches and
  try/catch blocks. Void fallthrough also runs the checks. A propagated
  typed error skips normal postconditions. A function that always returns
  an error can therefore satisfy a normal-return promise. Check successful
  completion explicitly in a manual harness when required.
* A violated contract is fatal. A failing postcondition cannot undo
  earlier effects. Arithmetic inside predicates is checked too. Prefer
  `x < 9223372036854775807` over evaluating `x + 1` to decide if adding
  one would be safe.

Predicates must type-check as Boolean expressions. They admit integer, floating-point, text and
Boolean literals, parameters, eligible `result`, parentheses, unary
`+`, `-`, `not`, binary `+`, `-`, `*`, `/`, `%`, comparisons `== != < <= > >=`
and `and` / `or`. They also allow length, indexing, views and stored fields.
Calls such as `random()`, state reads outside the parameters and
arbitrary C∆ expressions are rejected.
Lean further restricts this list below. The purity rule applies to the
predicate. Runtime checks and Kani can handle a broader function body.

cdt rejects annotations without `--contracts` in normal builds, checks
and Kani runs. Lean export enables the extension automatically. See
[contract preparation](../src/verification/contracts.rs) for the rewrite
before semantic checking and [the driver](../src/driver/mod.rs) for the
order of the two verification paths.

## Arrays, text and plain classes

```cdelta
class Point:
	var x: int = 0

@requires(len(xs) > 0)
@ensures(result == xs[0])
func first(xs: Array[int]) -> int:
	return xs[0]

@ensures(result == p.x)
func coordinate(p: Point) -> int:
	return p.x

@requires(len(s) > 0)
@ensures(result == len(s))
func count(s: str) -> int:
	return len(s)

func main() -> void:
	println(first([2, 3]))
	println(coordinate(Point.new()))
	println(count("Δ"))
```

| Type | Runtime | Automatic symbolic inputs per parameter |
| --- | --- | --- |
| `int`, `bool` | Ordinary checked values | All signed 64-bit values or both Booleans |
| `Array[int]`, `Array[bool]` | Actual size | Length 0 through 4, every element symbolic |
| `[int; N]`, `[bool; N]` | Declared size | Exactly N symbolic elements |
| `str`, `String` | Actual UTF-8 string | Valid UTF-8 sequences of 0 through 4 **bytes** |
| Plain class | Stored fields | Independent symbolic values for all stored fields |

`len("Δ")` is 1. Text length counts Unicode scalar values. The proof bound
is measured in bytes, so a four-byte character can use the whole domain.
The harness chooses four symbolic bytes, validates UTF-8 and selects a
prefix ending at a character boundary. Every shorter valid string can be
extended with NUL bytes. Runtime values and concrete calls from `main`
are independent of these input-generation limits. See
`automatic_input_bounds` in the report. Increasing `--unwind` changes the
loop limit only. Use a manual harness for larger inputs.

A plain class must be concrete, without a base, and contain at least one
field. Every field must store an `int` or `bool` without accessors. Use
`p.x == q.x` to avoid invoking custom equality. Field visibility still
applies. The symbolic generator bypasses constructors, so explicitly
require any relationship among fields that the implementation relies on.

Guard indexing with an earlier requirement or short-circuiting `and`.
An invalid index in the predicate itself is a checked failure. In
`@ensures`, owned parameters referenced by the predicate are cloned on
entry, including arrays and owned strings. Budget for a linear copy of
such buffers. A postcondition mentioning only `result` avoids this cost.
The [mutation example](../tests/verification/obligations/snapshots.cdt)
shows how the saved value survives changes to the caller's object.

## Loop invariants

```cdelta
func main() -> void:
	auto done = 0
	@invariant(done >= 0)
	@invariant(done <= 4)
	while done < 4:
		done += 1
	@invariant(done <= 6)
	for i: int in 0..2:
		done += 1
```

Place the annotations directly above the loop and use `--contracts`.
The predicate must be a pure Boolean expression over surrounding values.
The new iteration variable is outside that scope. cdt copies resolved IR
expressions so an inner binding with the same spelling cannot redirect
a check. It checks the initial state even for zero iterations, every body
entry, every normal back edge and `continue`, and the state after normal
loop exit or `break`. Each nested loop owns its own checks. A function
return or propagated error leaves the loop without an exit check.

Change `done <= 4` to `done < 4` to observe a failure after iteration four.
Kani checks actual assertions in the bounded execution. It never assumes
the invariant to justify the next iteration. This provides neither an
inductive proof for arbitrary trip counts nor a termination proof.

## Kani in detail

### What cdt generates

Except for `--verify-opt`, the verifier uses a temporary hosted Cargo project at `-O0`. Use a
separate invocation for `-R`, release builds, executable
output or Lean export. The minimal libc and bare runtimes are outside
this profile. In a discarded `print` or `println` statement the verifier evaluates
the argument, preserving calls and checks, and omits formatting and OS
output. cdt makes fatal runtime paths panic so Kani can observe
failures. Ordinary harnesses exclude the optimizer and final binary.

Without a manual file, cdt generates one Rust proof entry point
(a *harness*) per contracted function. For `increment`, cdt follows these steps.

1. Generate a symbolic `i64` using `kani::any()`. Each Boolean parameter
   would get a symbolic Rust `bool`. These stand for all possible values.
2. Call the same generated predicate helpers used at runtime. Apply
   `kani::assume` to each requirement, restricting execution to legal inputs.
3. Insert `kani::cover!(true, ...)` after the assumptions. Kani must find a
   reachable state here for cdt to report success.
4. Call the instrumented function. Its own checks remain in the body.
   Calls into other functions execute their checks too. The automatic
   harness discards the returned Rust result, including typed errors.
5. [cdt's Kani driver](../src/verification/kani.rs) adds the harness module
   under `cfg(kani)`, invokes Kani, reads its JSON and maps locations where
   possible. Kani uses CBMC to search the bounded symbolic execution for
   violations such as failed assertions, panics or arithmetic faults.

[Automatic selection](../src/verification/automatic.rs) builds a reverse
call graph from resolved IR symbols, so overloads remain distinct. It
starts at functions with requirements or loop invariants and includes
transitive callers until the set stops growing. Each contracted function
also has its own body harness. The `caller_*` harnesses include unannotated
callers and `caller_main` where applicable. Independent function roots start
after global initialization with symbolic arguments. An unannotated
wrapper can fail for inputs that the current application never passes.
Declare the wrapper's own real requirements or handle those inputs.

A caller harness executes the callee checks with the actual arguments.
A successful caller proof covers calls reachable in that execution.
It does not establish that each call site was reached. Inspect the selected
harnesses when using a filter. Automatic generation rejects unsupported
roots such as variadic or asynchronous callers. Supply a manual file to
define your own scope in those cases.

A caller's obligation needs a reachable call. For a concrete demonstration,
append this helper to a separate copy of the example called `caller.cdt`.

```cdelta
@ensures(result >= 0)
func forward(x: int) -> int:
	return increment(x)
```

```sh
cdt --contracts --verify=kani --harness contract_increment caller.cdt
cdt --contracts --verify=kani --harness contract_forward caller.cdt
```

The first harness assumes the restricted domain. The second admits all
signed inputs, including `-1`, so the call to `increment` can fail its
precondition. Decide whether to restrict `forward` or handle out-of-range
values. Adding an assumption solely to make a failure disappear narrows
the claim.

### Custom Rust harnesses

Use a manual harness for an unannotated program, a relation between calls,
a stronger property or an explicit check for a successful return.
Inspect `app.rust/src/main.rs` after `cdt --contracts -O0 -R app.cdt`.
Generated names such as `fn_0` can change with declaration order or linking.
For the original example, save this as `proofs.rs`.

```rust
#[kani::proof]
fn exact_increment() {
    let n: i64 = kani::any();
    kani::assume((0..=100).contains(&n));
    kani::cover!(true, "reachable input");
    assert!(matches!(super::fn_0(n), Ok(out) if out == n + 1));
}
```

```sh
cdt --contracts --verify=kani --harness-file proofs.rs --harness exact_increment --unwind 10 app.cdt
```

The file **replaces** the generated harnesses. Run both commands separately
to retain both sets of evidence. Manual assumptions and coverage checks
are your responsibility. Omit `--contracts` for unannotated code. Omit
`--harness` to run the full selected file. Inspect the returned harness
names to confirm the filter selected the intended proofs.

### Bounds and results

`--unwind N` takes a positive integer and defaults to 10. Automatic suites
that generate symbolic text use 5 by default to limit the cost of UTF-8
validation. An explicit bound overrides either default. It bounds loop
unwinding, including loops inside called code. It does not limit symbolic
inputs to ten values. With a harness filter cdt passes `--unwind` to Kani.
Otherwise it passes `--default-unwind` and harness annotations can override
the default. An exhausted bound leaves work unresolved. Inspect the loop,
justify a finite maximum and retry with a sufficient bound. Larger bounds
can cost substantial time and memory.

| JSON `outcome` | Exit | Interpretation |
| --- | --- | --- |
| `verified` | 0 | Tool succeeded, nonempty harness results, each successful with reported checks and no classified limitations |
| `counterexample` | 1 | At least one failed property outside the unwind/unsupported categories. Other checks may still be unresolved |
| `inconclusive` | 1 | No such failure, but insufficient evidence, e.g. an exhausted bound, unreachable cover, undetermined check, unsupported operation, missing report or wrong Kani version |

Read stdout as JSON once the verifier produces a report. A CLI, source,
harness-file or process-launch error can stop earlier with a diagnostic
on stderr and no JSON. Treat any nonzero exit as a failed verification gate.

* Keep `version`, `edition`, `target`, `profile`, `optimization`,
  `default_unwind`, `harness_file`, `harness_filter` and `assumptions` with
  the source revision. `contract_domains` records selected automatic
  preconditions with file and line information when available.
* For each entry in `harnesses`, read `name`, `status`, `checks`,
  `properties` and `limitations`. The count includes internal checks.
  The property list highlights failures and satisfied objectives. A
  satisfied cover means a path exists. It says nothing about other paths.
* Inspect `model_warnings` and `diagnostic` when present. Generated Rust
  locations map back to C∆ where the source map permits. Manual harness
  locations point back to the supplied file. Optional `playback` is a
  truncated excerpt and may describe a successful cover witness too.

Treat the model as sequential. Kani success cannot establish race freedom,
deadlock freedom, all schedules of thread or async execution, OS behavior,
real I/O, or the correctness of foreign implementations. Review any
stubs, dependencies and tool warnings. Keep platform integration tests.

## Comparing IR and Rust with Kani

```sh
cdt --contracts --verify-ir increment app.cdt
```

This separate mode selects exactly one unambiguous concrete function.
It invokes Kani itself and accepts `--unwind`. Omit `--contracts` on
unannotated source. Run `--verify=kani` separately for caller checks.
Manual files and harness filters conflict with this mode.

1. cdt selects the checked, unoptimized function and generates symbolic
   scalar inputs. The same precondition helpers restrict both calculations.
2. [A second translator](../src/verification/equivalence.rs) reads the
   typed IR without using the production expression emitter. It computes
   each arithmetic intermediate in signed 128-bit space and checks that
   narrowing to signed 64 bits succeeds. Two signed 64-bit operands fit
   this wider calculation even for multiplication.
3. The harness executes the actual generated Rust on the same inputs.
   A panic, unexpected error or reference overflow fails verification.
   A cover objective requires a reachable comparison. An assertion requires
   equal results. The report names the function in `ir_equivalence`.
4. A regression test deliberately replaces the generated return of an
   identity function with zero and requires a real Kani counterexample.

The subset has `int` and `bool` inputs, scalar and scalar-payload Result returns, scalar bindings,
literals, unary signs and `not`, addition, subtraction, multiplication,
division, remainder, scalar assignments, basic while and range loops,
comparisons, `and`, `or`, conditional expressions and final `if` statements
with explicit returns in every arm including `else`. Unsupported operations
such as recursion or aggregate parameters
produce a diagnostic before verification. Acyclic scalar calls, early returns, local nonempty scalar arrays, indexed reads and simple indexed updates are supported.

This is per-function translation validation under the generated assumptions.
A shared frontend error, incorrect precondition translation or incorrect
reference rule can escape detection. Both paths use Rust and Kani. This
check excludes the optimizer, machine code, effects and Lean correspondence.

## Comparing optimizations with Kani

```sh
cdt --contracts --verify-opt accumulate -O3 --unwind 12 tests/verification/models/loopopt.cdt
```

This checks **one translation**. In [the example](../tests/verification/models/loopopt.cdt)
the original loop sums 0 through 4. The optimized body adds 10 to an
unknown input. The test suite also varies the loop bound with `CDT_TEST_SEED`
and inspects both Rust files to ensure the loop actually disappeared.

1. cdt resolves the named function and emits a reference Rust module before
   running any optimization pass. It keeps the original callees, checks and
   contract helpers in that module.
2. cdt runs the actual requested passes on typed IR and emits a second
   Rust implementation. Choose `-O1`, `-O2`, `-O3` (default), `-Os` or `-Oz`.
3. Kani supplies the same symbolic values to both versions. Only the
   original root preconditions restrict the domain. Both versions execute
   their own assertions. The harness requires a reachable domain and
   comparison, successful completion within bounds and equal return values.
4. Read `optimizer_validation.function`, `baseline`, `candidate`, the
   unwind setting and the checks in the JSON report. A counterexample may
   expose an original panic, a broken contract or a changed result. An
   insufficient unwind bound is inconclusive even if the optimized version
   contains no loop. CI deliberately corrupts a folded constant to check
   that the equality assertion fails.

Use one unambiguous synchronous function returning `int` or `bool` with
scalar or fixed-array inputs of those element types. Use `--contracts` for
annotations. This mode owns the harness. It excludes module state,
observable effects, foreign calls, mutable parameters and asynchronous
work. Unsupported requests fail before a proof. Two runs that both panic
cannot establish success. Identical translations can pass even if no pass
fired. Both share the Rust emitter and proof runtime. Use `--verify-ir`
separately to check the smaller reference interpreter subset. Neither
check establishes correctness of a pass for all programs or of LLVM.

## Lean in detail

### Direct export from typed IR

```sh
cdt --export-lean=direct tests/verification/models/pure.cdt -o Model.lean
lean Model.lean
```

See [generator proofs and worker schedules](translation-validation.md#lean-translation-instances) for the separate `--export-lean=generator` mode with optimization.

The short spelling `--export-lean` selects the direct path. Direct and Aeneas exports
enable contract processing and use the hosted unoptimized profile. Give
each command a fresh output path. cdt typechecks first and refuses to
overwrite an existing file. Export success only means the model was written.

The [example](../tests/verification/models/pure.cdt) defines a point with
an integer and a Boolean field. Its score is zero when disabled and the
square of its coordinate otherwise. The proof states that every score is
between 0 and 10,000 given a coordinate between −100 and 100.

* Each contracted function requires an `@ensures`. cdt writes a definition
  and a theorem named after the function and its internal index. It models
  `int` as mathematical `Int` with signed 64-bit bounds, `bool` as `Bool`
  and plain classes with scalar fields as Lean structures. It supports
  record construction and field reads. Identity and mutable aliases are
  outside the model.
* cdt substitutes local values and expands pure, synchronous, nonrecursive
  calls. Root requirements become hypotheses. Nested requirements are proof
  obligations on the paths where the call occurs. See the deliberately
  invalid [caller](../tests/verification/models/call.cdt). Only contracted
  roots are selected. Run automatic Kani to include unannotated callers.
* Conditional expressions and returning branches translate to Lean
  conditionals. A trailing return can supply the fallback. Branch tests
  and short-circuit conditions guard obligations. The [guarded increment](../tests/verification/models/branch.cdt)
  therefore needs no extra assumption at the maximum integer.
* Addition, subtraction, negation and multiplication carry intermediate
  range checks. The generated tactics simplify definitions, split cases
  and use `omega` for integer reasoning. For products cdt suggests factor
  bounds from literals and the safe square threshold 3,037,000,499. Lean
  must prove each bound before using the absolute-value product lemma.
  A separate lemma handles nonnegative squares. General nonlinear
  arithmetic can defeat this automation even for a true statement.
* Unsupported operations such as division, loops, recursion, effectful
  calls or unsupported field types in an exported computation produce a
  diagnostic. Expansion is limited to 64 active calls and 16,384 expression
  visits per root, with additional expression length limits.

Inspect every hypothesis. Contradictory assumptions make a theorem vacuous.
Lean checks the resulting proof term. A failed tactic leaves an open
obligation and does not by itself supply a counterexample.

### Extracting Rust with Aeneas

Install the [Linux x86-64 bundle](https://github.com/AeneasVerif/aeneas/releases/tag/nightly-2026.12.22-6aaefc2).
The [CI script](../.github/scripts/test-aeneas.sh) pins archive checksums,
Charon's nightly and elan. Keep the matching `charon`, `charon-driver`,
`aeneas` and `backends/lean` together. With elan installed and the extracted
directory in `AE`, run from this checkout:

```sh
export PATH="$AE:$PATH"
rustup toolchain install nightly-2026-11-25 --profile minimal
cdt --export-lean=aeneas tests/verification/models/app.cdt -o "$AE/backends/lean/Model.lean"
cd "$AE/backends/lean"
lake exe cache get
lake build Batteries.Data.BitVec.Lemmas
lake env lean Model.lean
```

The backend pins Lean and Mathlib 4.36.0. The first check needs network
access for the toolchain and packages. These tools are optional. Normal
cdt builds and direct export have no dependency on them.

cdt emits standalone verification Rust with checked arithmetic, panic
paths and contract assertions. The proof profile omits console output.
Charon (`bea3fcc27f625ee05ffe2a1acd1d761e8d2f32b9`) reads Rust through
rustc and produces low-level borrow calculus (LLBC). Aeneas translates
that representation into Lean. cdt selects contracted free functions,
or all free functions when there are no contracts, and records the
symbol mapping in the file header. It rejects missing tools, version
mismatches, external runtime dependencies, extraction failures and
missing root definitions. It never silently switches exporters.

The extracted `model.fn_0` in this example returns an Aeneas computation
containing a Rust result. Its precondition becomes `massert` and the
addition uses `I64.checked_add`. CI checks the model on 6 and 101,
expecting 7 and an assertion failure respectively. Typechecking these
definitions and testing two inputs leaves the universal contract open.
State and prove that theorem separately against the extracted semantics.
The two exporters use different models and do not establish equivalence
with one another.

### Trust and reproducibility

Lean proves the generated statement. Review the definition and hypotheses
against the C∆ source. The translation, Rust backend, machine code and
runtime are outside that theorem. Kani exercises a different translation
path and also relies on its toolchain and model. Keep the original source,
harnesses, versions, flags, JSON and checked Lean file together. Re-run
both tools after changing the implementation or its assumptions.

The [integration suite](../tests/verification/main.rs) exercises successful
proofs, invalid contracts, a caller violation, an empty domain, insufficient
unwinding and rejected exports. With both pinned tools available, run

```sh
cargo test --frozen --test verification
cargo test --frozen --release --test verification -- --ignored --test-threads 2
cargo test --frozen --release --bin cdt -- --ignored verification::
```

The last two commands run the external-tool cases. `CDT_LEAN` can point the
tests to a specific Lean executable. The [Linux verification job](../.github/scripts/test-verification.sh)
shows the exact setup and archive checksum used in CI.
