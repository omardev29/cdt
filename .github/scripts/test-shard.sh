#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
if [[ $# -lt 2 || $# -gt 3 || ! $1 =~ ^(0|[1-9][0-9]{0,5})$ || ! $2 =~ ^[1-9][0-9]{0,5}$ ]] ||
   (( $1 >= $2 )) || [[ $# -eq 3 && $3 != --list ]]; then
    echo 'Usage: test-shard.sh SHARD_INDEX SHARD_COUNT [--list]' >&2
    exit 2
fi
shard=$1
count=$2
mode=${3:-}
export LC_ALL=C
if [[ -z ${CDT_TEST_SEED:-} ]]; then
    revision=${GITHUB_SHA:-$(git rev-parse HEAD)}
    export CDT_TEST_SEED=$((16#${revision:0:12} + shard))
fi
printf 'Shard %s/%s with CDT_TEST_SEED=%s\n' "$shard" "$count" "$CDT_TEST_SEED" >&2

ordinal=0
failed=0
log=$(mktemp)
trap 'unlink "$log"' EXIT
for suite in unit cli language rust_output std examples binary_size packages runtime_profiles interop verification; do
    command=(cargo test --frozen --release)
    case "$suite" in
        unit) command+=(--bin cdt) ;;
        std) command+=(--manifest-path vendor/cdelta-std/Cargo.toml --target-dir target/std-tests) ;;
        *) command+=(--test "$suite") ;;
    esac

    listing=$("${command[@]}" --quiet -- --list)
    names=$(sed -n 's/: test$//p' <<<"$listing" | sort)
    selected=()
    while IFS= read -r name; do
        [[ -n $name ]] || continue
        if (( ordinal % count == shard )); then
            selected+=("$name")
            if [[ $mode == --list ]]; then printf '%s\t%s\n' "$suite" "$name"; fi
        fi
        (( ordinal += 1 ))
    done <<<"$names"

    if [[ $mode != --list && ${#selected[@]} -gt 0 ]]; then
        printf '%s: %s cases\n' "$suite" "${#selected[@]}"
        if ! "${command[@]}" -- --exact --test-threads "${CDT_TEST_THREADS:-2}" "${selected[@]}" 2>&1 | tee "$log"; then
            failed=1
            awk '/FAILED|panicked at|^error|^cdt failed|^program.cdt:|^  = help:|^example |^binary size / {
                gsub(/%/, "%25"); gsub(/\r/, "%0D"); print "::error::" $0;
            }' "$log"
        fi
    fi
done

exit "$failed"
