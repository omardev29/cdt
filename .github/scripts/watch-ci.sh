#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
revision=$(git rev-parse "${1:-HEAD}")
repository=$(gh repo view --json nameWithOwner --jq .nameWithOwner)
if ! prs=$(gh api "repos/$repository/commits/$revision/pulls" --jq '.[] | select(.state == "open") | .node_id'); then
    printf 'Could not discover pull requests for %s. Continuing to monitor the run.\n' "$revision" >&2
    prs=
fi
while IFS= read -r pr; do
    [[ -n $pr ]] || continue
    if ! gh api graphql -f query='
        mutation($id: ID!) {
            updateSubscription(input: {subscribableId: $id, state: SUBSCRIBED}) {
                subscribable { viewerSubscription }
            }
        }' -F id="$pr" --jq '.data.updateSubscription.subscribable.viewerSubscription'; then
        printf 'Could not subscribe to PR %s. Continuing to monitor the run.\n' "$pr" >&2
    fi
done <<<"$prs"

run=
for ((attempt=0; attempt<60; attempt++)); do
    run=$(gh run list -R "$repository" --workflow test.yml --commit "$revision" --limit 1 \
        --json databaseId --jq '.[0].databaseId // empty')
    [[ -z $run ]] || break
    sleep 3
done
if [[ -z $run ]]; then
    printf 'The Linux workflow did not appear for %s\n' "$revision" >&2
    exit 1
fi

url="https://github.com/$repository/actions/runs/$run"
printf 'Watching %s\n' "$url"
declare -A reported=()
while true; do
    snapshot=$(gh run view "$run" -R "$repository" --json status,conclusion,jobs --jq '
        [.status, .conclusion] | @tsv')
    IFS=$'\t' read -r status conclusion <<<"$snapshot"
    failures=$(gh run view "$run" -R "$repository" --json jobs --jq '
        .jobs[] | select(.status == "completed" and .conclusion != "success"
                          and .conclusion != "skipped")
        | [.databaseId, .conclusion, .name] | @tsv')
    while IFS=$'\t' read -r id result name; do
        [[ -n $id ]] || continue
        [[ -z ${reported[$id]+seen} ]] || continue
        reported[$id]=1
        printf '%s: %s (%s/job/%s)\n' "$name" "$result" "$url" "$id" >&2
        if ! gh api "repos/$repository/check-runs/$id/annotations" --jq '.[] | select(.annotation_level == "failure") | .message' >&2; then
            printf 'Read failing step details on the job page.\n' >&2
        fi
    done <<<"$failures"

    if [[ $status == completed ]]; then
        printf 'Linux workflow finished: %s\n' "$conclusion"
        [[ $conclusion == success ]]
        exit
    fi
    sleep 5
done
