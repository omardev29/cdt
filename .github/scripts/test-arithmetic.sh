#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
cargo build --frozen --release

# Run the three workloads serially on one available logical CPU.
cpus=$(taskset -pc "$$")
first=${cpus##*: }
first=${first%%[,-]*}
taskset -c "$first" bash benchmarks/runtime/arithmetic/measure.sh --check
