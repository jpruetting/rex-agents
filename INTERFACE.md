# CLI contract, schema 1

`rex-agents` 0.1.0 is Unix-only, Rust edition 2024, minimum Rust 1.89. `--help` and `--version` work without Rex. All team commands require a verified local Rex 1.0.1 server / API revision 31. Only `session new` starts a team. It can run inside or outside Rex and always creates a separate session. Other team commands require full canonical IDs and registered main-block membership.

## Commands compose without terminal input

| Command | Data returned with `--json` |
| --- | --- |
| `session new GOAL` | New `session_id`, `window_id`, `block_id`; without `--json`, prints just the session ID and a newline |
| `context` | `name`, `role`, `guidance`, `assignment`, `goal`, `project`, `state_path`, `artifacts_dir` (nullable), full session/window/block IDs, endpoint and Rex version/revision |
| `spawn NAME TASK --agent claude\|codex\|cursor\|opencode` | `name`, assignment `attempt`, `launch`, optional Rex `creation` receipt |
| `spawn NAME TASK -- COMMAND ...` | Same receipt; custom launcher must request context itself |
| `run [--name LABEL] -- COMMAND ...` | `kind: child_exit`, `child_exit_code`, Rex split `creation` receipt; child output stays in the split |
| `status` | `goal`, `project`, `state_path`, `members`, `runtime`, `last_event_id`, `presentation` diagnostic |
| `artifact path` | Absolute `artifacts_dir`; without `--json`, prints just the path and a newline |
| `send NAME TEXT` | `event`, `delivery: queued`, `read: false` |
| `report TEXT [--blocked\|--failed]` | `event`, `presentation` diagnostic, `native_status`; ordinary reports resume blocked work |
| `wait [NAME] [--after ID] [--for DURATION] [--progress]` | Next addressed `event`, without consuming it; optional NAME filters sender |
| `wait ... --follow` | Coordinator-only stream of events including progress, ending with a timeout record |
| `done SUMMARY` | `event`, `outcome: submitted`, `verified: false`, `native_status`; identical repeats return `reused: true` without repeating terminal delivery |

All commands accept `--json` or `-json`. `-follow` aliases `--follow`. Arguments after `--` are never rewritten. Durations accept nonnegative integer `ms`, `s` or `m`, up to 24 hours. Worker names contain 1–48 ASCII letters, digits, `-` or `_`; `coordinator` is reserved. Stored team text is nonempty and at most 65536 UTF-8 bytes.

## Only `session new` reads the coordinator config

The [Cursor example](README.md#start-a-new-session-with-your-preferred-agent) uses `$XDG_CONFIG_HOME/rex-agents/config.toml` on both platforms. An absent, empty or relative `XDG_CONFIG_HOME` falls back to `$HOME/.config`. No search starts in the checkout. TOML accepts only `executable` (a name in an absolute PATH directory or an absolute path) and optional `args` (an array of literal strings). No aliases, tilde expansion or shell evaluation. Config and executable checks precede session creation.

`session new` gives Rex a session name and a `Coordinator` window label at creation. The session name uses the opening words of the goal, skipping list markers and common request prefixes and stopping at six words or 40 characters. It appears in Rex and can repeat across sessions. Use the returned ID to identify the team. No existing session or window is renamed.

Worker names are case-sensitive. If you name a worker `Coordinator`, its tab reads `Coordinator (worker)` so you can tell the tabs apart. Address that worker as `Coordinator` in CLI commands.

`session new` targets a running local server and leaves the caller and client focus alone. Rex starts this binary directly in the caller's current directory with the same PATH setup as `spawn`, plus `XDG_CONFIG_HOME`. A private, one-use connection between the two `rex-agents` processes carries the goal, command and Rex creation receipt. The new terminal checks its server instance, full session/window/block IDs and working directory against that request. It registers the coordinator, saves the goal and creates the shared directory before replacing itself with the interactive program. No wrapper stays running. The goal is available immediately as `data.goal` and `data.assignment` in `context --json`.

Success confirms initialization and the handoff to the executable, not provider readiness or task completion. An initialization failure prevents execution. A failed exec can leave initialized state. Inspect the retained terminal for diagnostics. If a receipt or confirmation is lost (`launch_uncertain`), check `rex ls` and the new terminal before retrying. The CLI never retries or closes a session automatically.

## Role briefs at launch

`session new` with **no `args` key** and an exact executable name below uses the generic opener “Let's discuss the session goal.” The coordinator brief calls for just one tool on the opening turn: `rex-agents context --json`. The coordinator should acknowledge `data.goal`, ask how to approach it and wait for direction before investigating, editing or delegating. The CLI cannot enforce model behavior or detect a human reply.

`spawn --agent` uses “Start your assignment.” Workers should read `data.assignment` and the goal constraints from `rex-agents context --json`, report their start and begin immediately. Both roles must stop on a failed lookup or role mismatch. No built-in launcher inserts goal or assignment text into provider arguments, rules or opening prompts. The initial CLI invocation, Rex session title, local state, tool results and chat history can still contain task details. Keep secrets out.

| Coordinator executable | Worker `--agent` | Interactive startup |
| --- | --- | --- |
| `agent` or `cursor-agent` | `cursor` (runs `agent`) | Cursor gets `--plugin-dir PATH` with one `alwaysApply` role rule. Only the opening message goes in the positional prompt. |
| `claude` | `claude` | [Claude Code](https://code.claude.com/docs/en/cli-reference#system-prompt-flags) gets the static brief via `--append-system-prompt`, preserving its defaults. Only the opening message goes in the positional user prompt. |
| `codex` | `codex` | [Codex](https://developers.openai.com/codex/cli/reference#codex-interactive) gets one positional prompt with the brief and opening message. No override of `developer_instructions`. |
| `opencode` | `opencode` | [OpenCode](https://github.com/anomalyco/opencode/blob/v1.19.3/packages/opencode/src/cli/cmd/tui.ts#L112-L143) gets `--prompt` with the brief and opening message. A positional argument selects a project. |

Each automatic Cursor launch creates a fresh private `cursor-*` directory beside `session.json`, separate from shared artifacts. It contains only `.cursor-plugin/plugin.json` and `rules/rex-agents.mdc` and stays with the session so Cursor can reload it. Setup never writes to `.cursor` or installs a global plugin. A file creation error stops launch. Cursor must support `--plugin-dir` and allow local plugins. A successful launch does not confirm that Cursor applied the rule.

An explicit `args` list, even `[]`, replaces the automatic arguments. Other names, absolute paths and `spawn ... -- COMMAND ...` stay literal. To opt in with a custom launcher, supply a prompt using its own syntax asking the agent to run `rex-agents context --json` and follow `data.guidance` for its role.

`context` returns the brief for the verified block's role only, separate from the unchanged assignment. The team goal is shared. To refresh a running agent, ask it to read context in its own main block. Check `status` before resuming: reading context does not prove the original process is still running. The [workflow guide](guide.md) has examples for both roles.

The launcher never sends a second prompt through a terminal. `rex send -b BLOCK` can target a specific block, but the terminal accepts bytes for whatever currently reads input. Process identity, terminal modes and Program Status don't distinguish the agent's composer from a login or approval screen. `rex wait` observes exit, not readiness. Neither queued text nor a returned block ID confirms that the agent received a prompt.

## Artifacts belong to the verified session

Only `session new` creates the private `artifacts/` directory beside `session.json`. It refuses to reuse an existing session directory, even if the state is incomplete. The state directory must have a UTF-8 path.

`context` and `artifact path` are read-only. Both return the same absolute directory for registered coordinators and workers, regardless of the working directory. They require a real directory with owner-only read, write and search permissions (0700). They reject symlinks and never change existing permissions. If the directory is missing or unsafe, `context` returns `artifacts_dir: null` alongside the assignment and `artifact path` returns a `state` error. Without `--json`, errors go to stderr and leave stdout empty. Restore missing artifacts from backup or explicitly recreate the empty directory in the original session.

Use ordinary file tools to list, read and write artifacts. The CLI does not lock or track these writes. Reserve a unique filename with `mktemp` and announce the path after the write succeeds, as shown in the [guide](guide.md#share-evidence-across-working-directories).

## JSON distinguishes errors from child exits

With `--json`, each invocation except help/version and `wait --follow` writes exactly one JSON value and a newline. JSON mode writes no OSC, banners, logging, terminal capture or arbitrary child output. Consumers must ignore unknown object fields. Schema-breaking changes require incrementing `schema_version`; consumers should reject unsupported schemas. Development state changes require a format-version change or an explicit migration before a published upgrade.

Success:

```json
{"schema_version":1,"ok":true,"data":{"event":{"id":7,"from":"server","to":"coordinator","kind":"blocked","text":"Which synthetic dataset?"}}}
```

Timeout, exit 5:

```json
{"schema_version":1,"ok":false,"error":{"code":"timeout","message":"Wait ended; workers were not cancelled"},"after":7}
```

Child exit 5 is a successful CLI operation returning the child's status, **not** a timeout:

```json
{"schema_version":1,"ok":true,"data":{"kind":"child_exit","child_exit_code":5,"creation":{"block_ids":["block:00000000-0000-0000-0000-000000000001"]}}}
```

Both role briefs reserve `run` for a user-requested split. Invoking `run` directly requests one. It checks that the main block is alone in its window and opens an unfocused, full-width split below it using 25% of the height. Output stays after exit. An existing pane or concurrent `run` in the same window returns `conflict` before launching the command. A per-window lock covers the check and run without holding the team state lock. It cannot serialize layout changes made directly in Rex.

`run` verifies the child's `last_exit` using Rex after receiving the creation receipt. A wait/transport failure without exit evidence becomes `run_uncertain`, not a fabricated child exit. Signals retain Rex's negative `child_exit_code` and produce CLI exit 1 because there is no normal Unix exit code to propagate.

Other CLI errors use `{"schema_version":1,"ok":false,"error":{"code":"...","message":"..."}}`. Parse/usage errors exit 2; other CLI errors exit 1. Stable error codes in this version: `usage`, `identity`, `authority`, `compatibility`, `config`, `launcher`, `conflict`, `executor_changed`, `rex`, `rex_protocol`, `state`, `state_version`, `launch_uncertain`, `run_uncertain`, `io`, `output`, `timeout`. Error messages are diagnostic text, not a parsing interface. Stdout write failures can prevent a complete JSON record, as with any pipe.

`wait --follow` flushes one compact JSON value per line with or without `--json`, including its final timeout record. It exits 5 at the total deadline even after emitting events. End of stream does not mean team success. A broken output pipe stops the stream without cancelling workers.

## History and observations are separate

Events contain monotonically increasing `id`, `from`, `to`, `kind`, `text`. Kinds are `init`, `reserved`, `started`, `progress`, `blocked`, `failed`, `message`, `done`. Worker reports and handoffs go to `coordinator`; messages go only to the named recipient. Reading never consumes events. `--after` is exclusive and scoped to the selected recipient/sender/progress filter. Ordinary waits skip `init`, `reserved`, `started` and `progress`; filters may leave ID gaps. Resumption uses the last handled ID, not `last_event_id` from a later snapshot.

`members` is keyed by name. Each member contains `task`, unique `attempt`, optional `block_id`, optional `window_id`, optional `executor_pid`, `server_instance`, `phase`, `latest`, optional `handoff`, `launch`. Phases are `starting`, `working`, `blocked`, `failed`, `done`. `done` and `failed` cannot be resumed with `report`; a different handoff cannot overwrite a final one. There is no aggregate green/success field. A coordinator's handoff cannot erase failed workers.

`runtime` is keyed by name and reports independently sampled `activity` and `outcome`, with process/exit evidence when available. Known activities: `process_observed`, `exited`, `missing_or_moved_main_block`, `executor_changed`, `unavailable`. Outcomes: `unverified`, `submitted`, `incomplete`, `unknown`. Process evidence does not prove a provider is responsive. Missing process evidence is unknown, not a confirmed exit. Exit without handoff is incomplete, including exit 0. A durable handoff remains `submitted` even when its block disappears, moves or changes executors. Reports remain intact even when runtime observations change. `status` derives submission from its fresh durable-state reread after observing Rex, so a concurrent handoff wins over earlier runtime evidence. It is not an atomic Rex-and-disk snapshot.

`spawn` preflights before reserving a name, saves a unique attempt under the session lock, releases the lock before calling Rex, and commits against the same attempt. The short launcher registers its verified block and process before `exec` replaces it with the interactive program, retaining terminal input and signals without a permanent wrapper. Uncertain delivery preserves the reservation and never automatically retries. A delayed child may still register against that same reservation.

`spawn`, `report` and `done` require Rex to observe the launched process in the same server instance. An exited or replaced coordinator cannot reserve a worker name or open a worker window. Older format-1 coordinators without a recorded PID retain their original block-based checks.

`spawn` explicitly forwards the caller's PATH, HOME and XDG_STATE_HOME, plus the verified REX_SERVER endpoint. Built-in launchers also forward XDG_CONFIG_HOME so providers use the caller's configuration directory. The launcher prepends this binary's directory to PATH so startup instructions can find it. `run` explicitly forwards PATH so commands and their subprocesses resolve the caller's tools. Neither command copies the full caller environment. These values are persisted by Rex; credentials must not be embedded in them. No secret environment variable is added to a terminal's saved configuration by this CLI.

## Rex owns native presentation

`presentation.status` is `limited`. Each runtime observation may include `program_status: {status: "observed", records: [...]}` from Rex's supported `program_status` block method, or `status: "unavailable"` and a diagnostic. These are current observations, not durable team events or verified outcomes. Provider records remain untrusted task data. Missing main blocks do not have native observations.

`report` and `done` resolve a terminal before taking the update lock, save the event, then attempt OSC 7501 through that terminal, never stdout/stderr. The default is `/dev/tty`. Its foreground process group must match the foreground process Rex observes in the registered main block. Permission errors and ownership mismatches never trigger a fallback.

Only when the caller has no controlling terminal (`ENXIO`), Linux and macOS check up to 32 parents. The first ancestor with a terminal must share the Rex foreground process's terminal and belong to its foreground group. The CLI opens the device without acquiring it as a controlling terminal and verifies its device number. Linux also requires a matching open device node among the first 64 descriptors inspected for the foreground process, since different devpts mounts can reuse device numbers. Before writing, the CLI rechecks process identities, ancestry, devices and foreground groups. It never caches terminal paths.

Missing foreground evidence, failed terminal verification or a write failure preserves the durable event and returns `native_status: {status: "unavailable", diagnostic: "..."}`. Successful writes return `status: "sent"` and `record_id`; this does not assert that Rex processed the record or displayed artwork. Native observations in a later `status` provide separate server evidence.

Each assignment owns `rex-agents/<attempt UUID without hyphens>`, separate from the provider's root record. Every replacement repeats `app=rex-agents` and the member's title. The CLI never clears root or unrelated records. Progress maps to native `working`, terminal failure to `error`, and handoff to `done`. `--blocked` remains a durable blocked event but maps to native `working` with a coordinator/dependency waiting message: it is not evidence that a human must act. No percentage, permission/auth request or human-attention record is invented. Human questions stay in the original conversation.

Native messages replace control characters and Unicode line/paragraph separators with spaces and truncate at a UTF-8 boundary to 2048 decoded bytes. Base64 encoding stays within 2732 bytes and the whole sequence within 4096 bytes. The complete original text stays in durable state. Nonblocking writes handle short writes and retry backpressure within a 100ms budget, ordered under the state lock after saving, without Rex requests inside that transaction. SIGTTOU is blocked for the write and the previous thread signal mask is restored, so background job control cannot suspend the writer while it holds the lock. Delivery is best effort, not atomic with durable state or Rex observation.

The CLI retains no terminal access for detached tools and installs no provider hooks or helpers. Passive model wake-up, automated replacement, remote orchestration and automatic worktrees are outside this first development build. This version supports one goal per Rex session; final handoffs do not reset state or make names reusable.
