#!/usr/bin/env bash
set -euo pipefail

compiler=$(realpath "${1:-target/release/cdt}")
root=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
sample=$(mktemp -d)
trap 'find "$sample" -depth -delete' EXIT
cc=${CC:-gcc}

"$compiler" --version
rustc --version
"$cc" --version | sed -n '1p'
printf '123456789\n100000000\n' > "$sample/input"
printf '0\n0\n' > "$sample/zero-input"

for workload in small large runtime; do
    small=false
    runtime=false
    rust_flags=()
    c_flags=()
    if [[ $workload == small ]]; then
        small=true
        rust_flags+=(--cfg small)
        c_flags+=(-DSMALL)
    elif [[ $workload == runtime ]]; then
        runtime=true
        rust_flags+=(--cfg runtime)
        c_flags+=(-DRUNTIME)
    fi
    "$compiler" --release -O3 --cfg "SMALL=$small" --cfg "RUNTIME=$runtime" \
        "$root/kernel.cdt" -o "$sample/$workload-cdelta"
    rustc --edition 2024 -C opt-level=3 -C lto=thin -C codegen-units=1 -C panic=abort \
        "${rust_flags[@]}" "$root/kernel.rs" -o "$sample/$workload-rust"
    "$cc" -std=c17 -O3 -flto "${c_flags[@]}" "$root/kernel.c" -o "$sample/$workload-c"
done

rustc --edition 2024 -O "$root/time.rs" -o "$sample/time"
"$sample/time" "$sample"
