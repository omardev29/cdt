# Native C∆ packages in cdt 0.10

cdt 0.8 already resolves local paths and Git commits declared in `cdt.toml`. cdt 0.10 implements `cdt create`, `cdt add`, and `cdt vendor` on top of that resolver.

## Start a project

```sh
cdt create dashboard
cdt create --lib metrics
```

The optional directory defaults to the current directory. `--name NAME`
sets the package identifier. An application starts with `src/main.cdt`;
a library starts with an exported function in `src/lib.cdt`. Both declare
their source root and standard in `cdt.toml`. Existing files are preserved.
Use `cdt --check` in the library directory to check it as a module.

## Install a dependency

```sh
cdt add omardev29/extended_math
cdt vendor omardev29/extended_math
```

These are two ways to install the same package. Use either command. Both accept GitHub shorthand `owner/repo`, a Git URL, `--as ALIAS` and `--rev COMMIT`. With no revision, resolve the remote default branch once and record its full commit ID. An explicit revision must be a full commit ID. The default alias comes from `[package].name` or the repository basename for older packages. If that name is invalid or conflicts, require an explicit alias. Repeating the same command for an already recorded alias and origin reuses the recorded revision unless an explicit new `--rev` is supplied. A different origin or installation mode under the same alias requires a deliberate change to the dependency declaration.

The default dependency kind is native C∆. The `--rust` selector belongs to the Rust dependency track starting in 0.11, with `cdt add --rust` for declaration and Cargo-backed vendoring for Rust sources. A repository without a valid root `cdt.toml` produces a package diagnostic.

### `cdt add`

Record a Git dependency in the application manifest and pin its resolution in `cdt.lock`. cdt can fetch the pinned source into its managed cache when needed. The checkout stays outside the application's `vendor/` directory.

```toml
[dependencies.cdelta.metrics]
git = "https://github.com/acme/metrics"
rev = "0123456789abcdef0123456789abcdef01234567"
```

At build time, cdt resolves the public C∆ API, type-checks the library with its own standard and directives, and includes its code in the application's Rust build. Cargo and rustc link the resulting code into the executable. The first implementation can emit the library as Rust modules in the generated project. This preserves static specialization and cross-package optimization without defining a separate C∆ binary ABI.

### `cdt vendor`

Resolve and pin the same graph, then copy the package to `vendor/<alias>/`. Preserve its manifest, sources, licenses and tracked package data. Keep the Git origin, full revision and a digest of the installed contents in `cdt.lock`. Expose the local copy through the existing dependency table.

```toml
[dependencies.cdelta.metrics]
path = "vendor/metrics"
```

Also materialize the reachable native C∆ dependencies, including conditionally selected edges, under `vendor/.cdt/<package-id>/`. Rewrite the copied manifests to relative local paths, preserving aliases and conditions. Reuse shared dependencies by resolved package identity. A dependency whose source cannot be materialized portably, such as a Git package's path into an unrelated local checkout, is diagnosed before changing the project. cdt 0.10 vendors regular files and directories. Relative Git origins inside vendored dependency manifests and symbolic links are rejected.

Stage changes until package validation finishes. Reject a destination with unrelated contents or paths escaping the installed package tree. A failed operation leaves the previous manifest, lock and vendor tree usable. Once the source and lock are committed, a fully vendored C∆ graph can build without Git or a warmed cache. Installation records debug and release lock resolutions for the package's default flags. A configuration with different directive flags can record a new resolution by building without `--locked`. This guarantee covers C∆ sources and their required build tools. A project with foreign dependencies also needs their independently resolved sources and tools.

## Author a library

```text
metrics/
├── cdt.toml
├── LICENSE
└── src/
    ├── lib.cdt
    └── arithmetic.cdt
```

```toml
# metrics/cdt.toml
[package]
name = "metrics"
standard = 2027
source = "src"
```

```cdelta
// metrics/src/lib.cdt
import arithmetic

export func double(value: int) -> int:
	return arithmetic.add(value, value)
```

```cdelta
// metrics/src/arithmetic.cdt
func add(left: int, right: int) -> int:
	return left + right
```

`src/lib.cdt` is the package root module. Its directory belongs to the package's source root, which also determines the paths of nested modules. Libraries declare reusable functions and types and require no executable entry point. Use `export` for declarations consumers may import. cdt resolves exported signatures, nominal type identities and any inferred error or ownership information against the library's own package configuration. The helper above remains internal.

Either installation gives the application the same import.

```cdelta
// application/src/main.cdt
import metrics

func main() -> void:
	println(metrics.double(21))
```

The program prints `42`. The library layout and both manifest dependency forms also work with manual declarations. For a public package that exercises both flows, see [extended_math](https://github.com/omardev29/extended_math).

## 0.10 acceptance

- Build a consumer against the same pinned revision in both modes and compare the linked program's output. Run the vendored build with an empty cdt cache and no Git or network.
- Verify lock reuse and explicit revision changes, a shared transitive dependency, a conditional edge and the same public import in both modes. Keep vendored and cached references to the same resolved package identity consistent.
- Reject invalid manifests, missing public symbols, incompatible editions, escaping sources and alias or vendor path collisions. Verify that a failed install preserves the existing project files.
