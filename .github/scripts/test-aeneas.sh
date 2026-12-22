#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() {
    curl --fail --location --retry 3 --silent --show-error "$1" -o "$work/archive"
    printf '%s  %s\n' "$2" "$work/archive" | sha256sum --check
    shift 2
    tar -xzf "$work/archive" -C "$work" "$@"
    rm "$work/archive"
}

cargo build --frozen --release
rustup set auto-self-update disable
rustup toolchain install nightly-2026-11-25 --profile minimal
fetch https://github.com/AeneasVerif/aeneas/releases/download/nightly-2026.12.22-6aaefc2/aeneas-linux-x86_64.tar.gz \
    58f3b7b8790c33d6bfdf85d30c553b1d1bb53d727aa136b5205d3222369526ba \
    aeneas charon charon-driver backends/lean
export PATH="$work:$PATH"
model="$work/backends/lean/Model.lean"
target/release/cdt --export-lean=aeneas tests/verification/models/app.cdt -o "$model"
grep -F 'def fn_0 ' "$model"
grep -F 'I64.checked_add' "$model"
grep -F 'massert' "$model"

fetch https://github.com/leanprover/elan/releases/download/v4.5.0/elan-x86_64-unknown-linux-gnu.tar.gz \
    797beeb1244d07a6887942f85b32b5c03339c5a69adbb24ffa6ca747eb6bd5e4 elan-init
export ELAN_HOME="$work/elan"
"$work/elan-init" -y --no-modify-path --default-toolchain none
export PATH="$ELAN_HOME/bin:$PATH"
cd "$work/backends/lean"
lean --version
# Use the release's prebuilt Aeneas and only its Mathlib import closure.
mapfile -t modules < <(grep -hER '^(public |meta )*import (all )?Mathlib' Aeneas AeneasMeta --include='*.lean' |
    sed -nE 's/.*import (all )?(Mathlib[^ ]*).*/\2/p' | sort -u)
(( ${#modules[@]} > 0 ))
lake exe cache get "${modules[@]}"
# Aeneas also imports this Batteries module outside the Mathlib closure.
lake build Batteries.Data.BitVec.Lemmas
cat >> Model.lean <<'LEAN'

#guard (match (model.fn_0 6#i64).match with | .ok (.Ok n) => n.val == 7 | _ => false)
#guard (match (model.fn_0 101#i64).match with | .vis (.fail .assertionFailure) _ => true | _ => false)
LEAN
lake env lean Model.lean
