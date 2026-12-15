#!/bin/sh
# Synthetic workflow only. No network, subscriptions, paid model or customer code.
set -eu
cli=$1
name=$2
"$cli" context --json
"$cli" report "Measuring synthetic $name fixture" --json
"$cli" run --name "$name measurement" -- /bin/sh -c 'printf "%s\n" "$1"' fixture "synthetic $name evidence: spaces 'quotes' λ"
"$cli" report "Which synthetic dataset should $name use?" --blocked --json
answer=$("$cli" wait coordinator --for 15s --json)
case "$answer" in
  *synthetic-checkout*) ;;
  *) "$cli" report "Wrong or missing addressed answer" --failed; exit 1 ;;
esac
"$cli" report "Resuming $name with synthetic-checkout" --json
"$cli" done "Synthetic $name measurement complete; changed files: none; verification: visible split and addressed reply; limitations: scripted fixture, no real timing or provider; evidence: retained Rex measurement split" --json
