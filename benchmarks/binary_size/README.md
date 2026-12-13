# Linux executable size budgets

These two reference programs exercise cdt's Linux x86-64 GNU release output. Each test builds a fresh, stripped `--release -Oz` executable through the cdt CLI and checks its file length in bytes. The fixed cdt 0.8 baselines use Rust 1.100.1. The 8% margin covers ordinary linker and toolchain variation while limiting sustained growth.

| Input | Baseline | Maximum |
| --- | ---: | ---: |
| Empty `main` | 278,784 bytes | 301,086 bytes |
| [Hello world](../../examples/hello.cdt) | 282,424 bytes | 305,017 bytes |

```sh
cargo test --frozen --release --test binary_size
```

The tests are distributed by the regular Linux CI sharding script. Keep the inputs and flags stable. When an intentional change needs a larger budget, record the old and new measurements, target, toolchain, and reason in the change that updates the baseline. A fixed baseline lets repeated small increases accumulate against the same budget.
