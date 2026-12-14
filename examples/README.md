# Learn C∆ by example

These 62 programs run with cdt 0.10. Read [Hello world](hello.cdt) first, then pick the topic you want to explore.

| Topic | What to look at |
| --- | --- |
| [Basics](basics/) | Typed variables, literals, arithmetic, booleans, bit masks, branches, loops, ranges, and platform selection |
| [Functions](functions/) | Named and default arguments, variadic slices, generics, recursion, inferred loans, and typed errors |
| [Classes](classes/) | Value classes, properties, inheritance, and nullable polymorphic views |
| [Collections](collections/) | Dynamic and fixed arrays, disjoint slices, ordered dictionaries, variants, enums, and lazy ranges |
| [Text](text/) | Interpolation, borrowed views, trimming, splitting, UTF-8 lengths, searches, and parsing |
| [Console and files](files/) | Typed input, output streams, paths, text and byte I/O, file handles, and recoverable errors |
| [Math, time, and random](services/) | Checked arithmetic, rounding, constant evaluation, clocks, sampling, and reproducible seeds |

With [cdt installed](../README.md#install-with-cargo), compile from the repository root.

```sh
cdt --release examples/hello.cdt -o hello
./hello
cdt --release examples/files/console_input.cdt -o ask
printf 'Ada\n2027\n' | ./ask
```

Blocks use tabs. Each source file has its own `main`. Examples that write files use `cdt-example-` filenames in the working directory. Run those examples in a scratch directory to keep the repository clear of their output.

Use `-R -verbose-rust` to read the Rust translation with source locations.

```sh
cdt -R -verbose-rust examples/collections/dictionary_entries.cdt -o dictionary-rust
```
