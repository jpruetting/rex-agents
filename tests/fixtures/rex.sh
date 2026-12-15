#!/bin/sh
# Portable state/CLI contract stub only; never counted as real Rex verification.
case " $* " in
  *" whoami --json "*)
    printf '%s\n' '{"principal":{"transport":"unix"},"instance_id":"fixture-instance","host_id":"fixture-host","endpoint":"unix:///fixture.sock","rex_version":"1.0.1","api_revision":31,"session_id":"session:00000000-0000-0000-0000-000000000001","window_id":"window:00000000-0000-0000-0000-000000000002","block_id":"block:00000000-0000-0000-0000-000000000003"}' ;;
  *" session inspect "*)
    printf '%s\n' '{"windows":[{"window_id":"window:00000000-0000-0000-0000-000000000002","layers":[{"blocks":[{"block_id":"block:00000000-0000-0000-0000-000000000003"}]}]}]}' ;;
  *) printf '%s\n' 'Unsupported fixture operation' >&2; exit 1 ;;
esac
