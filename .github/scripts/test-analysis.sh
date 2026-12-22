#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 https://deb.debian.org/debian/pool/main/z/z3/z3_4.8.12-3.1_amd64.deb -o "$work/z3.deb"
echo "ea6f8b31e4ab7912b9293f7a8acbbc3b74f3c36162fa3ce578d6bf17d2164e53  $work/z3.deb" | sha256sum --check
dpkg-deb -x "$work/z3.deb" "$work/tool"
export PATH="$work/tool/usr/bin:$PATH"
z3 -version
cargo test --frozen --release --bin cdt -- --ignored analysis::deep
cargo test --frozen --release --test cli -- --ignored analysis::deep
