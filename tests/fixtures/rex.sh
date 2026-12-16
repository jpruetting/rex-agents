#!/bin/sh
# Portable state/CLI contract stub only; never counted as real Rex verification.
case " $* " in
  *" new --json "*)
    while [ "$1" != -- ]; do shift; done
    shift
    if [ "${FIXTURE_FAIL_SAVE:-}" = 1 ]; then
      trap '' XFSZ
      ulimit -f 0
    fi
    # Every receipt deliberately has the same IDs to exercise collision refusal.
    printf '%s\n' '{"session_id":"session:00000000-0000-0000-0000-000000000001","initial_windows":[{"window_id":"window:00000000-0000-0000-0000-000000000002","block_ids":["block:00000000-0000-0000-0000-000000000003"]}]}'
    "$@" </dev/null >/dev/null 2>&1 &
    ;;
  *" whoami --json "*)
    printf '%s\n' '{"principal":{"transport":"unix"},"instance_id":"fixture-instance","host_id":"fixture-host","endpoint":"unix:///fixture.sock","rex_version":"1.0.1","api_revision":31,"session_id":"session:00000000-0000-0000-0000-000000000001","window_id":"window:00000000-0000-0000-0000-000000000002","block_id":"block:00000000-0000-0000-0000-000000000003"}' ;;
  *" session inspect "*)
    printf '%s\n' '{"windows":[{"window_id":"window:00000000-0000-0000-0000-000000000002","layers":[{"blocks":[{"block_id":"block:00000000-0000-0000-0000-000000000003"}]}]}]}' ;;
  *) printf '%s\n' 'Unsupported fixture operation' >&2; exit 1 ;;
esac
