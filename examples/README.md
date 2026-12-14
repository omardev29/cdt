# Learn C∆ by example

These programs run with cdt 0.10. Read [Hello world](hello.cdt) first, then pick the topic you want to explore.

| Topic | What to look at |
| --- | --- |
| [Basics](basics/) | Typed variables, literals, arithmetic, booleans, bit masks, branches, loops, ranges, and platform selection |
| [Functions](functions/) | Named and default arguments, variadic slices, generics, recursion, inferred loans, and typed errors |
| [Classes](classes/) | Value classes, properties, inheritance, and nullable polymorphic views |
| [Collections](collections/) | Fixed arrays, loans and disjoint slices, variants, and enums |
| [Text](text/) | Interpolation, literal braces, and owned strings and views |
| [Constant evaluation](services/constexpr_power.cdt) | A compile-time calculation |

The standard library maintains its own [examples by module](https://github.com/omardev29/cdelta-std/tree/main/examples).

With [cdt installed](../README.md#install-with-cargo), compile from the repository root.

```sh
cdt --release examples/hello.cdt -o hello
./hello
```

Blocks use tabs. Each source file has its own `main`. Use `-R -verbose-rust` to read the Rust translation with source locations.

```sh
cdt -R -verbose-rust examples/collections/borrowed_slice.cdt -o slice-rust
```
