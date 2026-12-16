# Changelog

## 0.1.0 (unreleased)

Start each team with `rex-agents session new GOAL`. The new Rex session takes a short name from the goal and opens with a `Coordinator` tab. The CLI creates shared storage and launches the interactive coordinator from your per-user `config.toml`. Existing teams keep their names and state. The standalone `init` command has been removed.

With `args` omitted, `agent`, `cursor-agent`, `claude`, `codex` and `opencode` receive the goal as background and instructions to ask how you want to proceed before starting work. The opening turn can use credits. Set `args = []` to retain unprompted startup. Built-in workers still receive immediate assignments, including the new `--agent opencode` option.

`rex-agents context --json` returns the caller's role guidance and assignment. It replaces `rex-agents skill show` and the companion skill. Remove the old Cursor example's `args` line to use automatic startup. The CLI leaves user configuration and previously installed files alone.

Agents now get instructions to keep routine checks in their normal tools. For requested output, `run` opens the bottom quarter of an unsplit tab. A second request returns `conflict` without executing the command while the first pane remains open.

The first Rust source beta coordinates local workers in Rex tabs. It verifies caller identity, saves messages and handoffs in private local state, and supports replay by event ID. Detached tools on Linux and macOS can report native Program Status through a verified foreground ancestor's terminal.

Run `sh examples/checkout.sh` after building to try the two-worker workflow without a provider account. Real-provider behavior and Mac graphical verification remain release gates. Cargo publishing is disabled.
