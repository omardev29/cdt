# Verification on Linux

cdt 0.13 adds optional Kani verification of generated Rust. cdt 0.14 adds
checked contracts and an experimental Lean 4 model exporter. Verification
reports apply to the selected harnesses, tool versions, bounds and model.
The language edition and ordinary Cargo build require neither tool.

## Verify generated Rust with Kani

Install the supported verifier.

```sh
cargo install --locked kani-verifier --version 0.68.0
cargo kani setup
```

With a free C∆ function named `increment` as the first function in the
module, emit the Rust with `cdt -O0 -R` to see its generated symbol and
signature. A Rust harness attached to that source can call it as follows.

```rust
#[kani::proof]
fn increment_is_monotone() {
    let n: i64 = kani::any();
    kani::assume(n < i64::MAX);
    assert!(matches!(super::fn_0(n), Ok(result) if result > n));
}
```

```sh
cdt --verify=kani --harness-file proofs.rs --harness increment_is_monotone --unwind 10 app.cdt
```

cdt produces one JSON report on stdout. `verified` requires a successful
Kani run with reported checks. `counterexample` identifies failed
properties. `inconclusive` covers exhausted unwinding, unknown results,
unsatisfiable coverage objectives, or unavailable verification tooling.
The latter two outcomes exit with status 1. Kani locations in generated C∆
code map back to source when the location is available. The report includes
the selected tool, edition, target, profile, unwind setting and modeled
assumptions. Put the complete symbolic domain in hand-written harness
assumptions. The proof profile uses hosted Rust at `-O0` and represents C∆
fatal failures as panics that Kani can detect.

This profile is intended for bounded sequential verification. Treat a
result using modeled platform functions, concurrency, or external code
as evidence within the stated model. The checked compiler and its lowering
remain part of the proof boundary.

## Checked contracts

Use `--contracts` to enable annotations on ordinary synchronous functions
with concrete `int` or `bool` inputs and `int`, `bool`, or `void` results.
Predicates use parameters, literals, checked integer arithmetic and
Boolean operations. `result` is available in postconditions for functions
that return a value.

```cdelta
@requires(x >= 0 and x <= 100)
@ensures(result > x)
func increment(x: int) -> int:
	return x + 1

func main() -> void:
	println(increment(6))
```

`@requires` checks before body effects. `@ensures` checks every normal
return after evaluating its return value once, and checks normal
fallthrough from a void function. Predicates refer to the entry values of
parameters. Typed errors use their ordinary path. A contract violation is
fatal in every runtime profile.

```sh
cdt --contracts --verify=kani app.cdt
```

With no `--harness-file`, cdt generates a body harness per contracted
function. These harnesses assume the declared preconditions, check that
the symbolic domain is reachable and execute the real checked body.
Calls made from a harness still check the callee's preconditions. For
example, a separate harness calling `increment` with an unrestricted
integer exposes the missing caller obligation. An ordinary manual harness
can prove any property supported by the generated Rust and Kani.

## Experimental Lean export

```sh
cdt --export-lean app.cdt -o Model.lean
lean Model.lean
```

The pinned checker is **Lean 4.19.0**. The exporter handles contracted,
single-return functions over `int` and `bool`. It supports linear integer
arithmetic and Boolean predicates. The generated theorems use the
parameter bounds and explicit preconditions as assumptions and ask Lean
to prove the postcondition and signed 64-bit bounds for every arithmetic
intermediate. If the generated proof fails, Lean exits with an error.
This is evidence about the exported model. The correspondence between
that model and executable machine code remains outside the proof.
