#!/usr/bin/env bash
set -euo pipefail

compiler=$(realpath "${1:-target/release/cdt}")
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
sample=$(mktemp -d)
trap 'find "$sample" -depth -delete' EXIT
runs=3
workload="$root/benchmarks/runtime/bounded_sum.cdt"
printf '250000\n' > "$sample/input"
"$compiler" --version
rustc --version
printf 'target %s\n' "$(rustc -vV | sed -n 's/^host: //p')"
printf 'profile\tbuild_ms\truntime_ms\tworkload_bytes\thello_bytes\n'

elapsed() {
    local start end
    start=$(date +%s%N)
    "$@"
    end=$(date +%s%N)
    printf '%s\n' "$(((end - start) / 1000000))"
}

median() {
    sort -n "$1" | sed -n '2p'
}

for level in O0 O2 Oz; do
    for ((attempt=0; attempt<runs; attempt++)); do
        elapsed "$compiler" --release "-$level" "$workload" -o "$sample/program"
    done > "$sample/builds"
    for ((attempt=0; attempt<runs; attempt++)); do
        elapsed bash -c '"$1" < "$2" > "$3"' _ "$sample/program" "$sample/input" "$sample/output"
        test "$(cat "$sample/output")" = 790000000
    done > "$sample/runs"
    "$compiler" --release "-$level" "$root/examples/hello.cdt" -o "$sample/hello"
    printf '%s\t%s\t%s\t%s\t%s\n' "$level" "$(median "$sample/builds")" "$(median "$sample/runs")" \
        "$(stat -c %s "$sample/program")" "$(stat -c %s "$sample/hello")"
done
