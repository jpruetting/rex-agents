#!/bin/sh
# Run from the repository root in a fresh local Rex session. Leaves both tabs open.
set -eu
cli="$PWD/target/debug/rex-agents"
worker="$PWD/tests/fixtures/worker.sh"
if ! command -v jq >/dev/null || [ ! -x "$cli" ] || [ ! -r "$worker" ]; then
    echo 'Install jq and run cargo build --locked from the repository root first.' >&2
    exit 1
fi

team=$("$cli" init 'Synthetic checkout demo; measure only')
if ! printf '%s\n' "$team" | jq -e '.data.reused == false' >/dev/null; then
    echo 'This session already has a team. Open a fresh Rex session for the demo.' >&2
    exit 1
fi

for name in client server; do
    "$cli" spawn "$name" "Measure the synthetic $name fixture" -- /bin/sh "$worker" "$cli" "$name" >/dev/null
done
for name in client server; do
    question=$("$cli" wait "$name" --for 15s)
    printf '%s\n' "$question" | jq -r '.data.event | "\(.from): \(.text)"'
    cursor=$(printf '%s\n' "$question" | jq -er '.data.event | select(.kind == "blocked") | .id')
    "$cli" send "$name" 'Use synthetic-checkout' >/dev/null
    printf 'coordinator to %s: Use synthetic-checkout\n' "$name"
    result=$("$cli" wait "$name" --after "$cursor" --for 15s)
    printf '%s\n' "$result" | jq -er '.data.event | select(.kind == "done") | "\(.from) submitted: \(.text)"'
done
