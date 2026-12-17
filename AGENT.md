# Repository rules

## Language and scope

- Write repository documentation, source comments, diagnostics, test names, fixture messages, and commit messages in English.
- Use C∆ for the language and `cdt` for the executable. Treat the [C∆ 2027 draft](docs/standard-2027.md) as the implementation reference. Record any semantic change there with its conformance cases.
- Develop and test the initial implementation on Linux. Qualify new targets through their own test matrix before describing them as supported.

## Source layout

- Organize code into focused subdirectories. Keep entry points and top-level module files small. Split a growing subsystem by responsibility and keep closely related code and unit tests together.
- Keep command parsing in `src/cli/`, configuration in `src/config/`, orchestration in `src/driver/`, and diagnostics and package resolution in their own directories.
- Keep syntax, semantic analysis, IR, optimization, and Rust emission in separate directories. Preserve the independence of the frontend and IR from Rust backend types and Cargo.
- Put Rust emission under `src/backend/rust/`, library support under `src/stdlib/`, foreign interfaces under `src/interop/`, and optional proof integrations under `src/verification/`.
- Keep integration fixtures by purpose under `tests/`. Put user examples under `examples/` and measurements under the appropriate `benchmarks/` subdirectory.

## Tests

- Every behavior change needs an automated test. Cover successful paths, boundary inputs, failure paths, and regressions at the level where the behavior is observable.
- Exercise language features through the normal `cdt` entry point. Positive conformance programs must compile, link, run, and produce the expected output, exit status, or observable state. Negative cases assert the relevant diagnostic and failure stage.
- By 1.0, keep at least **350 distinct positive compile-and-run C∆ cases** under `tests/language/pass/`. This count excludes negative cases, Rust output snapshots, diagnostic tests, Rust unit tests, CLI tests, property-test seeds, verifier harnesses, and repeated execution of the same fixture in different profiles.
- Keep generated Rust snapshots and structural assertions in `tests/rust_output/`. An output snapshot supplements a behavior test and has its own acceptance criteria.
- For optimization changes, compare optimized and `-O0` behavior and assert which transformation happened. Include effects, faults, cleanup, and evaluation order where relevant.
- Test each verifier integration with a proof that succeeds, a counterexample, and an unsupported or inconclusive case. Preserve the reported bounds and assumptions in the checks.
- Run the local smoke suite before pushing. GitHub Actions owns the full Linux release suite and runs twenty mutually exclusive shards on every push. Explain any unverified result in the change summary.

## Builds and dependencies

- Rust and Cargo are required. Pin a stable Rust toolchain for cdt and the generated Rust. Commit the workspace lockfile.
- Vendor every third-party Rust dependency used to build or test cdt, including direct, transitive, development, build-script, proc-macro, optional, and target-specific dependencies in supported configurations. Use `cargo vendor` or commit a source copy as a local path dependency. Preserve license and origin details.
- Commit Cargo source replacement configuration with vendored registry and Git sources. Verify a fresh checkout with a preinstalled toolchain, an empty Cargo cache, and no network using `cargo build --workspace --frozen` and `cargo test --workspace --frozen` once the workspace is implemented.
- Keep foreign tools used by optional features separate from the core build. Document and test their supported versions in the relevant integration.

## Monitoring GitHub Actions

- After every push that triggers CI, start `bash .github/scripts/watch-ci.sh` from the checkout. Pass the pushed SHA as its first argument if it differs from `HEAD`.
- The watcher uses the authenticated GitHub CLI. It subscribes to the open PRs associated with the commit through GitHub's `updateSubscription` mutation, then monitors the Linux run for that SHA. On a direct push to `main`, monitor the run itself.
- Read a failing job's annotations as soon as the watcher reports it. Diagnose and fix the failure while the other jobs continue. Watch the replacement run and verify its conclusion before reporting the change as green.
- To subscribe manually, open the PR's **Subscribe** control. For immediate job status outside the script, use `gh run view RUN_ID --json jobs` and inspect the failing job's annotations with `gh api repos/OWNER/REPO/check-runs/JOB_ID/annotations`.
