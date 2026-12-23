# Static safety analysis

Every invocation that compiles C∆ runs the base pass after type, ownership and
effect checking and before optimization. It operates on typed IR without
running user code, importing a proof engine or invoking Cargo. It does not
rewrite the IR or authorize the removal of runtime guards.

```sh
cdt app.cdt
cdt -Wall app.cdt
cdt -Wall -Wextra -Werror app.cdt
cdt -Wall -Werror -Wno-error=shadow -Wno-unused-parameter app.cdt
cdt -R -Wall app.cdt
```

The former `--check` option has been removed. Normal applications go
through Cargo build, which checks the generated Rust and links the binary
in one invocation. Running `cdt` in a library checks the generated project
with Cargo without linking an application. Rust export (`-R`) runs the
C∆ checks and writes a project for separate compilation. Proof and model
export modes also receive the C∆ checks before their specialized tools.

## When does a build fail?

```cdt
func main() -> void:
	var count: u8 = 250
	println(count)
	for i: int in 0..10:
		count += 1
```

The sixth addition would overflow. The diagnostic prevents emission even
at `-O0`. The console write preserves the known value of the local.
In contrast, an operation that is invalid only on a particular path can
be reported with `-Wconditional-fault`.

```cdt
func divide(x: int) -> int:
	if x == 0:
		return 10 / x
	return x
```

The first return fails if reached. A known unconditional call with zero
can turn this into an error with a note at the call site. Unknown values
keep their runtime checks. Short-circuited operands and untaken branches
are skipped by the safety evaluator. The frontend still applies the
language's typing and mandatory constant-expression rules.

| Domain | Facts checked |
| --- | --- |
| Arithmetic | Integer division and remainder by zero, overflow including negation and absolute value, shift widths and negative or NaN exponents |
| Arrays | Fixed and dynamic lengths, negative indices, direct reads and writes, known views, push and pop, negative reservation sizes |
| Dictionaries | Known keys on reads and compound updates, insertions and removals |
| Ranges | Zero steps including slicing, index bounds including valid negative indexing, missing values and lengths or positions outside signed 64-bit range |
| Other | Reversed clamp bounds and integer entry status outside 0 through 255 |

## Base analysis boundaries

The pass tracks scalar values, inclusive integer intervals, lengths,
ranges and exact key sets. It refines integer comparisons against literals
on each branch, joins surviving paths and respects early returns. The
join of two integer intervals is the smallest interval containing both.
Other values must agree to survive a join. An unknown fact is distinct
from a proven invalid operation. Checked conversions and collection
lookups that return recoverable values remain valid.

The evaluator follows simple synchronous calls using resolved argument
temporaries. It avoids recursive expansion, captures, variadics, writable
parameters and concurrent execution. It forgets facts at unmodeled effects
and uncertain loop exits. Each root has a shared budget of 4096 steps
for loop iterations and statements in loops or expanded calls. The active
function stack is limited to 12. These limits are separate from optimization
budgets. Exhaustion loses precision and never establishes an error or proof.
Match and exception paths are conservative. There is no general termination,
alias, concurrency or whole-program correctness guarantee.

## Warning controls

Warnings go to stderr with a source location and category. `-Wall` selects
the first group below. `-Wextra` independently selects the second. Use
`-Wname` or `-Wno-name` for individual overrides. `-Werror` promotes enabled
warnings. `-Werror=name` enables and promotes a category. `-Wno-error=name`
preserves it as a warning when enabled. `-w` silences ordinary warnings.
Errors and the foreign safety boundary remain active. Unknown names
produce usage errors.

| Group | Categories |
| --- | --- |
| `-Wall` | `unused-variable`, `unused-parameter`, `unused-function`, `unused-result`, `shadow`, `unreachable-code`, `constant-condition`, `self-assignment`, `redundant-comparison`, `empty-loop`, `duplicate-key`, `infinite-recursion`, `conditional-fault` |
| `-Wextra` | `float-equal`, `invalid-conversion`, `possible-overflow`, `possible-bounds`, `counterexample` (with `-fanalyze`) |

Unused binding checks allow an intentional leading underscore. Public API
functions and registered CLI callbacks are exempt from the unused function
check. Discarding `print` and `println` is idiomatic. Other discarded
results such as `input` deserve inspection. The recursion warning covers
direct calls before a visible base case. Extra warnings flag potential
issues and can include intentional operations.

The [CLI cases](../tests/cli/analysis/mod.rs) exercise diagnostics with
`CDT_TEST_SEED`, both optimization extremes, warning severity and safe
counterexamples. Runtime tests use dynamic operands to exercise the guards
that remain in generated programs.

## Selecting an analysis level

| Command | Additional work before optimization | If proof is incomplete |
| --- | --- | --- |
| `cdt app.cdt` | Always-on base checks above | Keep runtime checks |
| `cdt -fanalyze app.cdt` | Split paths, summarize loops and calls, replay inputs | Keep runtime checks and report concrete witnesses when found |
| `cdt -fanalyze-ultra app.cdt` | Enable contracts, translate obligations to SMT and check safety and termination | Reject before Rust emission |

Choose at most one flag. The profiles apply to `-R` and every optimization
level. Only ultra needs Z3. The advanced profiles run after successful
base checks. Each emitted function is an analysis root, including functions
that happen to receive only safe inputs in the current main.

```cdt
func divide(x: int) -> int:
	return 12 / x

func main() -> void:
	println(divide(2))
```

With `-fanalyze`, the warning includes `x=0`. Use `-Werror=counterexample`
to block the build or `-Wno-counterexample` to silence this category.
With ultra, the possible zero blocks compilation. A guard returning early
on zero makes division safe. Alternatively place `@requires(x != 0)` above
the function. Ultra checks that this input domain is nonempty, verifies
the function under the assumption and requires each caller to establish it.
A precondition changes the public contract. Use a guard when zero is valid.

## Advanced analysis

* A scalar carries an interval, an affine expression over up to 32 atoms,
  known zero and one bits and a separate symbolic expression. Coefficient
  divisibility proves congruences such as `(6 * x) % 3 == 0` on successful
  multiplication. The multiplication still has its own overflow check.
  Branch equations can resolve a later difference such as `x + y - 53`.
  Short-circuit operands are checked under the path that evaluates them.
* Paths retain scalar contents of small arrays, fixed arrays and dictionaries
  with known keys. Updates replace cells, symbolic indices select between
  old and new values, and pushes and pops update lengths. Read-only array
  and slice arguments have symbolic lengths and typed cells. A read from
  `xs[len(xs)]` is invalid regardless of the incoming length.
* Direct calls bind evaluated arguments once. Branch returns are combined
  under their guards. Advanced mode caches up to 512 deterministic scalar
  results specialized to concrete arguments. Ultra expands calls and uses
  postconditions for recursive induction. No cached sample proves a general
  property.
* A diagnostic is mandatory when all modeled paths of a root fail. For
  partial failures the replay engine tries up to 64 tuples for functions
  with one to six scalar parameters, sampling small integers, source
  constants and neighbors, machine limits and booleans. Only exact
  deterministic replays produce witnesses. A missing warning proves nothing.
  Unmodeled effects or budget exhaustion can end analysis of a root.

## Strict analysis

Install Z3 4.8.12 on PATH (`apt install z3` on Debian 12). Check
`z3 -version`, then run `cdt -fanalyze-ultra -R app.cdt`. No separate
harness is needed. The [Linux job](../.github/scripts/test-analysis.sh)
verifies a pinned Debian archive by SHA-256 and runs both positive and
negative tests, including a deliberately false abstract bound.

The compiler builds mathematical integer, Boolean, array and fixed-width
bit-vector formulas. Machine bounds are obligations. Signed division
truncates toward zero. A path with guard G must make G combined with the
negation of each safety predicate unsatisfiable. Feasibility checks require
a satisfiable domain. Inferred scalar bounds, decided Boolean expressions
and known-bit facts receive separate checks against symbolic expressions.
The solver never receives user-provided SMT text. A missing or mismatched
tool, unknown, timeout, malformed reply, unsupported operation or failed
obligation blocks emission even with `-w`. An abstract violating state can
be unreachable in the concrete program. Strengthen an invariant or split a
function if the abstraction loses information.

### Loop and recursion proofs

```cdt
func walk(xs: Array[int]) -> void:
	auto i = 0
	while i < len(xs):
		println(xs[i])
		i += 1

func main() -> void:
	walk([2, 3])
```

For this loop the inferred candidate bounds i between zero and the length.
Ultra checks initialization and preservation, then uses the guard to prove
the read safe. The positive integer distance to the limit must decrease
on every back edge. Changing the increment to zero fails termination.
Leading `@invariant` annotations supply additional facts. Written scalars
start an arbitrary iteration fresh. Exit reasoning keeps the invariant and
the negated guard. Unsupported effects block induction.

A unit-step range with a single constant increment or index accumulation
can use a closed form, including an optional lower cutoff. For example
adding indices starting at a gives a change of k(2a+k−1)/2 after k steps.
Ultra checks the initial value, recurrence, progress and every prefix bound
using a symbolic k. Advanced mode checks endpoints and the sign change for
known limits, including suitable increasing while loops. This works beyond
the base step budget. Other concrete ranges can unroll up to 64 iterations.
Longer unit ranges can use an arbitrary iteration and a finite distance.

Direct and mutual recursion use a fixed lexicographic order over integer parameters
in declaration order. Finite machine types supply a lower bound. Every
recursive edge must strictly decrease and satisfy the preconditions before
the inductive postcondition can justify the result. For example:

```cdt
@requires(n >= 0)
@ensures(result == n)
func count(n: int) -> int:
	if n == 0:
		return 0
	return count(n - 1) + 1
```

### Scope and resource limits

The model covers a subset of typed IR. It includes checked integer operations,
constant powers through 64, booleans, branches, the memory and control flow
above, literal output and integer random draws overapproximated by their
bounds. It rejects foreign dependencies, shared module state,
unmodeled native calls, mutable parameter
effects and other unsupported IR. An unmodeled feature can require
isolating a smaller library for strict verification.

Limits include 256 tracked literal cells, 128 paths per block, 30,000
expression and statement visits per root traversal, 16 active calls,
4 MB of symbolic declarations checked during scalar validation and 4,096
obligations or 8 MB of goal text per compilation. Z3 has 3 seconds per
query and 30 seconds for the batch. These limits are independent of
the base analyzer and optimizer.

The trusted boundary includes type checking, IR construction, the model
translation, the induction rules and Z3. The checks validate individual
obligations within that model. They do not certify the analyzer itself,
optimizer, emitted Rust, machine code, OS services, successful I/O or entropy,
allocation, stack capacity or elapsed time. Termination assumes primitives
return and sufficient resources. See [verification](verification.md) for
separate Kani and Lean checks.

## Additional ultra models

* Binary32 and binary64 expressions use SMT floating-point sorts with exact
  literal bit patterns, signed zeros, subnormals, infinities and NaN-aware
  comparisons. Arithmetic checks finite results. The model supports basic
  arithmetic, remainder, absolute value, square root, rounding, truncation
  and small constant nonnegative integer powers. With `--exact-float` it
  compares arithmetic against real values of the **stored operands** and
  checks the square of a square root. Decimal literal conversion and explicit
  rounding are outside that additional check. Fractional powers, arbitrary
  transcendental library functions, NaN payloads, exception flags and
  nondefault hardware rounding environments are outside the model.
* Dynamic integer powers require a nonnegative exponent. Exponents of 64
  or more are safe only for bases of magnitude at most one. Nonlinear
  multiplication, absolute distances for unequal integers and polynomial terms in integer ranking expressions
  may still exceed the solver budget.
* The pass supports rectangular local numeric and Boolean matrices with
  symbolic indices and concrete indexing of ragged rows. Integer and Boolean
  dictionary keys can be symbolic with up to 64 ordered writes. It models
  stored class fields, direct field updates, nested records, concrete child
  paths in finite trees and dispatch across known receiver variants.
  Arbitrarily deep heap shapes and general aliased updates remain outside.
* Concrete ranges of up to 64 iterations can retain separate paths through
  branches and collection updates. Large ranges still need summaries or
  induction. For mutual recursion each repeated callee must decrease relative
  to its active invocation. This sufficient condition can reject terminating
  programs with more complicated progress measures.
* Direct typed throws and matching catches are tracked. A binding or return
  that propagates a numeric conversion, checked integer addition, multiplication or division
  splits into success and typed error paths. A callee with multiple unresolved
  exceptional outcomes remains unsupported.
* The isolated worker model follows owned arguments and join results.
  No global state, transferred thread handles or externally synchronized
  data are admitted. Independent workers can be analyzed separately for
  arithmetic safety. The model treats await, run and yield as sequential
  computation and assumes successful scheduling. It does not check output
  ordering, fairness, general lock graphs, channel protocols, atomics or
  weak-memory interleavings. See [translation validation](translation-validation.md)
  for the independent bounded console-order comparison at levels 2 and 3.
