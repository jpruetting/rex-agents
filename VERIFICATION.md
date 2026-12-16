# Verification and remaining release gates

This source beta targets supervised local testing. The Rust tests use disposable servers and scripted workers. They require no provider accounts or changes to an existing Rex setup.

## Compatibility is measured per combination

| Combination | Status | Scope |
| --- | --- | --- |
| Linux x86-64, Rust 1.89.0, Rex server/CLI 1.0.1, API 31, local Unix socket | Verified for scripted workflow | Private-server integration suite; no graphical client attached |
| Linux x86-64, offline CLI/state stub | Verified for CLI/storage contracts | Machine output, errors, coordinator guidance, concurrent history, private files, XDG fallback, refusal to reset bad/newer state; not Rex compatibility evidence |
| macOS 27.2 arm64, Rust 1.89.0, Rex server/CLI 1.0.1, API 31, local Unix socket | Verified for scripted workflow | Private-server integration suite; no graphical client attached |
| Rex Mac graphical client | Untested | Native unfocused tabs, input, resize, Ctrl-C, Program Resume and restore need maintainer-supervised checks |
| Claude Code, Codex, Cursor, OpenCode interactive startup on Linux x86-64 | Limited | [Offline launch checks](#interactive-startup-without-a-live-provider) below. No signed-in sessions, live models or model behavior tested. |
| Native OSC 7501 reporting through a verified controlling terminal | Limited | Scripted working/error/done records and provider-root coexistence verified against Rex's block method on Linux and macOS; visible artwork and real providers untested |
| Detached OSC delivery | Limited | Scripted detached `report` and `done` verified on Linux and macOS with a foreground worker; unrelated callers retain durable events without native delivery |
| Other Rex versions, remote transport, Windows | Unsupported | No compatibility claim |

The Rex downloads used for local testing were checked against the vendor's published SHA-256. The project does not vendor or redistribute Rex. Rust is edition 2024 and the declared minimum/pinned toolchain is 1.89.0. The portable CI matrix covers 1.89.0 and stable. The real-Rex suite runs separately with the supported binary on PATH.

The beta passed formatting, locked build, clippy with warnings denied, the portable suite and the real-Rex suite on both listed platforms with Rust 1.89.0, including role-specific startup and detached reporting. The portable checks also passed on Linux with Rust 1.100.1 before those changes. Streaming tests parse each event and the final timeout as separate JSON lines, with and without `--json`.

The README demo ran twice on each platform with a temporary config on an isolated server. Each run started a separate team. Both workers and the coordinator submitted handoffs, the coordinator's window stayed active, and the second run left the first team's history intact. A separate four-second command returned its exit status despite exceeding the three-second connection timeout.

## Interactive startup without a live provider

On Linux x86-64 with Rex 1.0.1 / API 31, `session new` and `spawn --agent` started both roles in private Rex terminals with disposable homes and no network access beyond loopback. The Claude Code, Codex and OpenCode checks below predate the switch to generic prompts. A local HTTP fixture inspected their requests and returned errors without running a model. These checks are separate from the Rust suite.

| CLI | Result for both roles |
| --- | --- |
| Claude Code 2.1.348 | In a configured test home the request included the default system text plus only the static brief for that role. The user message contained the original goal or assignment. A fresh home stopped at onboarding. |
| Codex 0.177.4 | The user message contained the matching brief and task. The fixture's existing developer instructions remained present. |
| OpenCode 1.19.6 | `--prompt` submitted the matching brief and task in the user message. Both roles used the provider configured only in the caller's `XDG_CONFIG_HOME`, separate from the server's configuration. |
| Cursor `agent` 2026.12.15-99da7c2 | Both roles reached login. Each process received `--plugin-dir`, a distinct private path and a generic opening message. Neither goal nor assignment appeared in those arguments. [Cursor's template validator](https://github.com/cursor/plugin-template/blob/main/scripts/validate-template.mjs) accepted both generated plugins. Rule loading and the conversation after sign-in remain unverified. |

In a separate check, a delayed stand-in switched from a simulated approval screen to a prompt. Rex reported identical `process`, `program_status`, `modes` and `input_mode` results in both states. A second stand-in exited 7 without a prompt. Neither received terminal input. A test marker sent to a third, unfocused byte recorder by full block ID reached only that recorder. Revision 31's `write` method acknowledges queued bytes without a readiness check.

## The scripted scenario covers coordination, not model judgment

Run `cargo test --locked --test rex -- --ignored` with Rex 1.0.1 on PATH. The synthetic checkout test launches client and server workers concurrently, checks their initial context, routes answers and checks both handoffs. Each conversation keeps its whole tab and the coordinator keeps focus.

On Linux, the launcher tests verified that both roles receive the instruction to open splits only on request. A separate test races two `run` calls in a background worker tab. Rex retained one full-width output pane below the worker at 25% height. The concurrent and subsequent requests returned `conflict` without executing another command or changing focus. These checks cover the Rex server and scripted agents. The earlier Mac and offline provider checks predate this layout change.

On Linux, `rex session inspect` confirmed the short goal-based session name and `Coordinator` window, including repeated names and multiline Unicode goals. `context` retained each full goal. The earlier macOS checks predate generic prompts. A signed-in test still needs to confirm that the coordinator reads only `context` before asking about an imperative goal and that a worker starts its assignment without that pause.

The `session new` tests use a stand-in `agent` on an isolated PATH. It runs `context` and `artifact path` immediately, then records its literal arguments in the shared directory. The tests compare its identity with Rex's receipt, check the working directory and terminal streams, and exercise launch from inside and outside a session. After exit, the same block cannot submit a handoff or launch a worker. A lost or mismatched receipt prevents agent execution without retrying. A blocked state path prevents execution. Executable text without a shebang fails instead of running through a shell.

The artifact test moves the directory created by `session new` aside and launches two scripted workers in different working directories. Both can read their assignments. Coordinator and worker lookups leave the directory missing. After the fixture restores it, each worker uses `artifact path` and the same `mktemp` template, announces its file and reads both results. A second session starts empty and rejects a moved coordinator's lookup. Portable tests check exact path output, missing state and locks, retained history, permissions, unsafe directory replacements, session ID collisions and failed initial writes.

The launcher tests restrict PATH to Rex and stand-ins for all four providers. They compare exact arguments with the generic openers, verify distinct multiline tasks through `context` and check that each Cursor rule matches its role's guidance. They also check terminal attachment, worker handoffs and recovery while blocked. Cursor's previous optional prompt, explicit empty arguments and custom commands stay literal. A portable test forces a rule setup failure and checks that startup stops without leaving a partial plugin.

Failure controls exercise duplicate-name races, instant executor exit without handoff, preflight failure without a stranded name, lost window-creation response without a duplicate, rejection of late handoffs after exit, exit 5 distinct from timeout, quotes/spaces/Unicode in argv, event replay and exclusive cursors, JSON Lines termination, unrelated sessions, denied nested spawn, private state permissions and unreadable/newer state preservation. Each integration fixture verifies its isolated server PID and shuts down only its own endpoint. The portable suite separately exercises concurrent durable writes without requiring Rex.

Regression cases also exercise a caller-only PATH tool in a split, HOME fallback when the caller and server differ, preservation of a submitted handoff after its disposable window closes, and machine-readable semantic usage errors with exit 2. These cases reproduced the review findings before the fixes and passed afterward on Linux and macOS.

A fresh Rust review identified those four defects. After the fixes, the same reviewer rechecked the current source and regressions and reran the Linux checks, finding no remaining substantive issue in those fixes. The submitted-handoff regression directly exercises window removal; executor changes and a handoff arriving during status reconciliation were checked by source inspection, not a forced interleaving test.

The Program Status integration test verifies native working/error/done records, complete replacement metadata, provider-root coexistence, retained final records, Unicode truncation/control removal with complete durable text, no OSC in redirected JSON, wrong-terminal rejection and detached-report persistence. Native dependency waits remain working, never an invented request for human attention. It inspects the supported `program_status` block method, not visible Mac artwork.

The detached-child test launches a shell in a new session with all three standard streams redirected. Rex observes progress and the final handoff only in the worker's assignment record. The provider record and coordinator pane stay unchanged. Separate pseudo-terminal checks with a Rex stub on both systems rejected missing foreground evidence, a stale PID after device reuse, a background ancestor, and an ancestor exit or foreground change while waiting for the state lock. Each rejected delivery preserved the report.

A Rust reviewer found that a worker can switch terminals without changing its PID or process group. The Linux regression moves a live worker to another pane's released terminal while Rex's process reply is in flight. The CLI checks the ancestor's terminal before requesting foreground evidence and again before writing. The report stays saved and neither pane receives a native update.

Mac verification exposed short writes and temporary backpressure with a maximum-sized report; the implementation now retries partial writes within a 100ms delivery budget. A fresh Rust reviewer separately reproduced a background-job/TOSTOP suspension holding the state lock. The write now blocks SIGTTOU on the calling thread and restores its previous mask afterward. The regression runs a background reporter with TOSTOP enabled and checks that a subsequent team command completes. A native-observation assertion waits for the expected native message as well as durable state, since those are not one atomic snapshot.

The reviewer rechecked these corrections and reran the targeted Linux native-status regression, finding no remaining substantive issue. The reviewer inspected syscall error paths but did not independently fault-inject every failure; the Mac short-write finding came from the implementation verification run.

The fixtures contain no real benchmark claim: printed synthetic evidence is not a timing measurement. Read `tests/fixtures/worker.sh` for the worker and `tests/rex.rs` for the coordinator. Provider-native status is represented by a synthetic root record; real-provider coexistence still needs permissioned verification.

The local source package passed `cargo package --locked --allow-dirty`, including a build from Cargo's extracted package directory. The package includes both role briefs and no companion skill. The binary reports its version and help without Rex. This is a local packaging check, not publication or a target-specific binary release.

A Linux debug-build sample using the offline Rex contract stub waited for five seconds with 4,820 KiB peak RSS and user/system CPU each below `/usr/bin/time`'s 0.01-second display resolution. It timed out with exit 5 as specified. Adding 100 identical 53-byte synthetic message payloads grew the state file from 851 to 18,947 bytes. The measurement includes CLI startup but excludes real Rex request cost; it does not establish a large-history scaling bound.

## Release still needs explicit gates

- Verify the fallback with real detached provider tools. Compare `native_status` with the observed `program_status` to distinguish missing terminal access from provider-native record replacement. Decide separately whether an explicit human-attention signal belongs in the public interface.
- Run the human scenario with at least two real interactive providers, with maintainer permission, on a Mac. Verify keyboard interaction, resize, Ctrl-C, exit codes, Program Resume, restart/restore and visible unfocused indicators.
- Add permissioned recovery if needed. This build retains uncertain reservations and old names; it does not automatically replace live workers, repair a moved coordinator, or migrate unknown prototype state.
- Measure and bound large histories before long-running use. Waits poll at 250ms; status performs explicit bounded Rex requests. There is no history compaction, filesystem watcher, or background runtime reconciliation during waits.
- Choose a private sensitive-report contact and distribution targets. Review dependency notices and exact release contents, produce target-specific versioned binaries/checksums, and approve package publication or binary releases separately.

Direct dependencies use MIT/Apache-2.0 alternatives. Transitive dependency metadata also includes Unicode-3.0 and optional alternative license expressions; `cargo metadata --locked --format-version 1` is the inventory source. A release must retain applicable notices, including the Unicode notice. This metadata inspection is not a legal audit or an SBOM.
