#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
work=$(mktemp -d)
rustup set auto-self-update disable
cargo install --locked --root "$work/kani" kani-verifier --version 0.68.0
export PATH="$work/kani/bin:$PATH"
cargo kani setup
kani proofs/stdlib.rs

if ! command -v zstd >/dev/null; then
    apt-get update -qq
    apt-get install -y --no-install-recommends zstd
fi
archive="$work/lean-4.19.0-linux.tar.zst"
mkdir "$work/lean"
curl --fail --location --retry 3 --silent --show-error \
    https://github.com/leanprover/lean4/releases/download/v4.19.0/lean-4.19.0-linux.tar.zst \
    --output "$archive"
printf '%s  %s\n' 6fe3ce97a58f44e2b3567d455b994eacec5bfe9ae7774f2a573444480ba813fe "$archive" | sha256sum --check
tar --zstd -xf "$archive" --strip-components=1 -C "$work/lean"
export CDT_LEAN="$work/lean/bin/lean"
"$CDT_LEAN" proofs/Core.lean
"$CDT_LEAN" proofs/Generator.lean
cargo test --frozen --release --test verification -- --ignored --test-threads 2
cargo test --frozen --release --bin cdt -- --ignored verification::
