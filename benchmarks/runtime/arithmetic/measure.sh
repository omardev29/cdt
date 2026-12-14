#!/usr/bin/env bash
set -euo pipefail

check=()
if [[ ${1:-} == --check ]]; then
    check=(--check)
    shift
fi
compiler=$(realpath "${1:-target/release/cdt}")
root=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
sample=$(mktemp -d)
trap 'find "$sample" -depth -delete' EXIT
cc=${CC:-gcc}

readable_backend=LLVM
rustc_args=()
codegen=(-C lto=thin)
cdt_env=()
if [[ -n ${CDT_GCC_TOOLCHAIN:-} ]]; then
    if (( ${#check[@]} )); then
        printf '%s\n' 'The fixed budgets apply to the pinned LLVM baseline.' >&2
        exit 2
    fi
    if [[ ! -f ${CG_GCCJIT_LIBRARY_PATH:-} ]]; then
        printf '%s\n' 'Set CG_GCCJIT_LIBRARY_PATH to the matching libgccjit.so.' >&2
        exit 2
    fi
    readable_backend=GCC
    rustc_args=("+$CDT_GCC_TOOLCHAIN")
    codegen=(-Zcodegen-backend=gcc -C lto=off)
    cdt_env=("RUSTUP_TOOLCHAIN=$CDT_GCC_TOOLCHAIN" CARGO_PROFILE_RELEASE_LTO=off RUSTFLAGS=-Zcodegen-backend=gcc)
fi

"$compiler" --version
rustc "${rustc_args[@]}" --version
printf 'Rust codegen backend: %s\n' "$readable_backend"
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
    env "${cdt_env[@]}" "$compiler" --release -O3 --cfg "SMALL=$small" --cfg "RUNTIME=$runtime" \
        "$root/kernel.cdt" -o "$sample/$workload-cdelta"
    rustc "${rustc_args[@]}" --edition 2024 -C opt-level=3 "${codegen[@]}" -C codegen-units=1 -C panic=abort \
        "${rust_flags[@]}" "$root/kernel.rs" -o "$sample/$workload-rust"
    "$cc" -std=c17 -O3 -flto "${c_flags[@]}" "$root/kernel.c" -o "$sample/$workload-c"
done

rustc --edition 2024 -O "$root/time.rs" -o "$sample/time"
if (( ${#check[@]} )); then
    rustc --edition 2024 --test "$root/time.rs" -o "$sample/time-tests"
    "$sample/time-tests"
fi
"$sample/time" "$sample" "${check[@]}"
