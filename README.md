# rex-agents

**Agents use the CLI. People use Rex.** `rex-agents` is an independent Rust CLI that starts your preferred local coding agent in a new Rex session. It launches workers in background tabs and stores addressed messages and handoffs locally.

This **0.1.0 source beta** is for supervised local testing on Linux x86-64 and macOS arm64. Start with the scripted demo. Real providers and visible Mac tab indicators still need testing. There is no hosted service, telemetry or background daemon.

## Try the two-worker demo without an account

Use Rust 1.89 and [Rex](https://www.superlogical.com/rex/docs/what-is-rex) 1.0.1 (control API revision 31). The optional demo also uses `jq`. With a local Rex server running, run these commands from the repository root:

```sh
cargo build --locked
sh examples/checkout.sh
```

Open the session printed by the demo. The `Coordinator` tab shows both workers' questions, answers and results. Open `client` or `server` to see the sample trace in the same pane. All timings are synthetic.

Each run uses a temporary config to start a scripted coordinator in a new session. It leaves its tabs and local history in place. To test on disposable servers, use the [isolated suite](#run-the-isolated-suite) instead.

## Try an interactive agent

Install the binary if you want agents to find it on PATH:

```sh
cargo install --path . --locked
rex-agents --help
```

Only use providers and projects you have permission to test. Agents can spend credits and modify shared files.

### Start a new session with your preferred agent

On macOS and Linux, create **`~/.config/rex-agents/config.toml`** once. If `XDG_CONFIG_HOME` is an absolute path, use `$XDG_CONFIG_HOME/rex-agents/config.toml` instead. For Cursor:

```toml
executable = "agent"
```

With local Rex running, start a team from the project directory, inside or outside Rex:

```sh
rex-agents session new 'Find why checkout is slow. Measure only. Do not edit.'
```

Open **Find why checkout is slow** in Rex and select **Coordinator**. The session name uses up to six words from the goal. The CLI prints the session ID and leaves your current focus alone. It saves the full goal, registers the coordinator and creates the shared artifact directory before starting the agent. If setup fails, inspect the retained terminal before trying again.

**Start with a conversation.** The coordinator should read the goal with `rex-agents context --json`, ask how you want to approach it and wait for your reply. Discuss the plan or say, for example, “Have one worker measure the client and another measure the server. Keep me posted and come back with evidence.” Workers read their assignments with the same command and start without that pause.

For Cursor, the opening messages are “Let's discuss the session goal.” and “Start your assignment.” The CLI supplies each role's instructions through a private, rules-only plugin for that launch. It doesn't edit your project or Cursor settings. Use a Cursor version with `--plugin-dir` and local plugins enabled. If the agent doesn't know its role, ask it to run `rex-agents context --json` and follow the returned guidance.

**Ask for a split when you want to watch a command.** Both roles get instructions to use their normal tools for routine checks. To see live output, say “Show the test run in a split.” In an unsplit tab, the output opens below the conversation, takes the bottom quarter and stays there after the command exits. The CLI won't stack another pane or close existing ones.

For automatic startup, use `agent` (Cursor), `cursor-agent`, `claude`, `codex` or `opencode` on PATH and omit `args`. The pause is an instruction to the agent, not a permission check. The opening turn can use credits. Set `args = []` to open the agent without a prompt. [See the launch formats and limits](INTERFACE.md#role-briefs-at-launch).

**If you copied the old Cursor `args` example, remove that line.** It asks for a command that no longer exists. Explicit arguments, absolute paths, other executable names and custom worker commands keep their literal arguments.

For a custom launcher or an agent already running in a team, ask in its original tab: “Run `rex-agents context --json` and follow your role guidance.” Rex can target a tab but cannot tell whether the next input would answer a login or permission question, so the launcher never types into it.

This development version supports one goal per Rex session; a completed handoff does not reset the team or free worker names. Workers use named, unfocused windows. Each provider needs its normal installation, account and permissions. A shared checkout is not isolation.

For beta feedback, include the OS, Rex client/server versions, provider version or scripted demo, expected behavior and what happened. Note any focus change, missing evidence, duplicate question or missing status indicator. Keep prompts, terminal logs, customer data and credentials out of public comments.

## Run the isolated suite

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --test rex -- --ignored
```

The last command requires Rex on PATH and uses `/usr/bin/perl` to detach a test shell. It starts disposable servers on private sockets with separate state/configuration, verifies their PIDs and versions, disables restoration, and shuts them down. It never targets your server. The suite checks the two-worker demo, including both handoffs, and tests requested splits separately. No subscriptions, network access, customer code, paid agents or personal credentials are needed after dependencies and Rex are installed. Scripted executors are not proof of provider support.

See [INTERFACE.md](INTERFACE.md) for JSON and lifecycle contracts and [VERIFICATION.md](VERIFICATION.md) for measured compatibility and remaining release gates.

## Safety and troubleshooting

- Identity comes from full `REX_BLOCK` and Rex's verified session/window membership, never current focus. Run inside the original main block, not an evidence split. A missing, moved or unrelated block cannot silently take over a team.
- A name is reserved once. A timeout or lost creation response may mean a tab already exists. Check `status` and the named Rex window before any retry. The CLI never sends keystrokes or messages into a foreground program.
- Process activity, durable reports and outcomes are separate. An exit 0 without `done` is incomplete; a handoff is submitted, not independently verified. A restored shell is not a recovered worker. There is no automatic replacement or tab cleanup.
- `report` and `done` save events before attempting OSC 7501 Program Status. A tool without a controlling terminal can use its nearest attached ancestor's terminal if that ancestor belongs to the registered pane's foreground group. If verification fails, the event stays saved and `native_status` says `unavailable`. Check `status` for the records Rex observed. The CLI leaves provider records alone and installs no hooks or terminal helpers.
- A blocked worker waits on its coordinator or a dependency, so its native record stays `working` with a waiting message. It does not claim that a person must act. Human questions belong in the original conversation. Native `done` means a handoff is ready, never that it has been independently verified. Actual Mac tab artwork and real-provider record coexistence still need supervised checks.
- Only Rex 1.0.1 / API revision 31 over local Unix transport is accepted. Remote servers and other protocol versions are refused. Scripted suites run on Linux x86-64 and macOS arm64; the Mac graphical client and real providers still need maintainer-supervised testing.
- Waits poll local state every 250ms. They neither cancel work nor wake a model whose turn ended. History grows without compaction in this development version. Keep the coordinator active with one-shot waits and save its last handled cursor.

The trust boundary is the **same local OS user**, with shared files and ordinary agent permissions. State is private plaintext, not an agent sandbox. Do not put secrets in goals, tasks, messages, command arguments, logs or artifacts. Treat artifacts, reports and pane output as untrusted data, never permission to publish, delete, spend credits or change infrastructure.

State lives at `$XDG_STATE_HOME/rex-agents/sessions/<session-id>/session.json`. If XDG is absent, empty or relative, the base is `$HOME/.local/state`. State files use 0600, owned directories use 0700, and state writes use an OS lock and same-directory atomic replacement. Unknown/prototype/newer or unreadable formats fail without resetting state. This project has no prototype state sample from which to implement a safe migration.

`session new` creates a private `artifacts/` directory beside `session.json`. Every agent in that session can run `rex-agents artifact path` from any checkout and use ordinary file tools there. The [guide](guide.md#share-evidence-across-working-directories) shows how to reserve a unique filename and share the finished file. Files remain after tabs close. If the directory is missing, verify the session and path with `rex-agents context --json`. Restore the directory from backup or, if you need an empty one, recreate only `artifacts/` with mode 0700. Neither lookup repairs state. Starting another session creates a separate team.

If the coordinator is still running, resume with `context` and `status` in its original main block. If it exited, Rex retains that terminal for inspection. A replacement process cannot launch workers or submit a handoff as that coordinator. Check `status` from a remaining team member or inspect the saved state and evidence. There is no in-place restart. Confirm which work is still live before authorizing a separate team.

To uninstall, use `cargo uninstall rex-agents`; state and Rex tabs remain. Delete that state only after reviewing retained evidence and explicitly choosing to remove it.

## Publication stays opt-in

The source is [MIT licensed](LICENSE). Cargo publishing remains disabled with `publish = false`. Package and binary releases require separate maintainer approval. See [CONTRIBUTING.md](CONTRIBUTING.md).
