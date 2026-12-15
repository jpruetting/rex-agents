# Changelog

## 0.1.0 (unreleased)

Start each team with `rex-agents session new GOAL`. It creates shared storage and launches the interactive coordinator from your per-user `config.toml`. Existing teams keep their state. The standalone `init` command has been removed.

The first Rust source beta coordinates local workers in Rex tabs and keeps command output in visible splits. It verifies caller identity, saves messages and handoffs in private local state, and supports replay by event ID. The binary includes the agent guide and reports native Program Status when it can verify its controlling terminal.

Run `sh examples/checkout.sh` after building to try the two-worker workflow without a provider account. Detached-terminal delivery, real-provider behavior and Mac graphical verification remain release gates. Cargo publishing is disabled.
