# Static safety analysis

Every invocation that compiles C∆ runs this pass after type, ownership and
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

## Analysis boundaries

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
| `-Wextra` | `float-equal`, `invalid-conversion`, `possible-overflow`, `possible-bounds` |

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
