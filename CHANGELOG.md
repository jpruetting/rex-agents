# Changelog

## 0.1.0 (unreleased)

Start each team with `rex-agents session new GOAL`. It creates shared storage and launches the interactive coordinator from your per-user `config.toml`. Existing teams keep their state. The standalone `init` command has been removed.

With `args` omitted, `agent`, `cursor-agent`, `claude`, `codex` and `opencode` now start with the coordinator brief and goal and can use credits immediately. Set `args = []` to retain unprompted startup. Built-in workers get their own brief and assignment, including the new `--agent opencode` option.

`rex-agents context --json` returns the caller's role guidance and assignment. It replaces `rex-agents skill show` and the companion skill. Remove the old Cursor example's `args` line to use automatic startup. The CLI leaves user configuration and previously installed files alone.

The first Rust source beta coordinates local workers in Rex tabs and keeps command output in visible splits. It verifies caller identity, saves messages and handoffs in private local state, and supports replay by event ID. Detached tools on Linux and macOS can report native Program Status through a verified foreground ancestor's terminal.

Run `sh examples/checkout.sh` after building to try the two-worker workflow without a provider account. Real-provider behavior and Mac graphical verification remain release gates. Cargo publishing is disabled.
