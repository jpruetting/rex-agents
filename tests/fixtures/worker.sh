#!/bin/sh
# Synthetic workflow only. No network, subscriptions, paid model or customer code.
set -eu
cli=$1
name=$2
"$cli" context >/dev/null
"$cli" report "Measuring synthetic $name fixture" >/dev/null
printf 'Checkout demo: %s\n\n' "$name"
question='Which dataset should I use?'
printf '%s\n' "$question"
"$cli" report "$question" --blocked >/dev/null
answer=$("$cli" wait coordinator --for 15s --json)
case "$answer" in
  *synthetic-checkout*) printf 'Coordinator: Use synthetic-checkout.\n\n' ;;
  *) "$cli" report "Wrong or missing addressed answer" --failed; exit 1 ;;
esac
"$cli" report "Resuming $name with synthetic-checkout" >/dev/null
case "$name" in
  client) phase='Client rendering'; start=140; end=175 ;;
  server) phase='Receipt delivery'; start=10; end=140 ;;
esac
result="$phase: $((end - start)) ms (synthetic)"
printf 'Sample trace: %s to %s ms\n%s\n' "$start" "$end" "$result"
"$cli" done "$result; trace: $start to $end ms; changed files: none" >/dev/null
