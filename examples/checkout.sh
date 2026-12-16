#!/bin/sh
# Run from the repository root with local Rex running. Leaves the demo session open.
set -eu
cli="$PWD/target/debug/rex-agents"
worker="$PWD/tests/fixtures/worker.sh"
if ! command -v jq >/dev/null || [ ! -x "$cli" ] || [ ! -r "$worker" ]; then
    echo 'Install jq and run cargo build --locked from the repository root first.' >&2
    exit 1
fi

if [ "${1:-}" != coordinator ]; then
    # Select the scripted coordinator without reading or editing the user's config.
    config=$(mktemp -d)
    config=$(cd "$config" && pwd -P)
    trap 'rm -rf "$config"' EXIT
    mkdir "$config/rex-agents"
    cat > "$config/rex-agents/config.toml" <<'TOML'
executable = "/bin/sh"
args = ["examples/checkout.sh", "coordinator"]
TOML
    session=$(XDG_CONFIG_HOME="$config" "$cli" session new 'Synthetic checkout demo; measure only')
    printf 'Open %s in Rex to see the demo.\n' "$session"
    exit 0
fi

"$cli" context --json | jq -er '.data | select(.role == "coordinator") | .goal'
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
"$cli" done 'Received both synthetic handoffs; changed files: none; evidence: sample traces in the client and server tabs. No real timing data.' >/dev/null
