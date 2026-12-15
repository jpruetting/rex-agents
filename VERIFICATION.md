# Verification and remaining release gates

This source beta targets supervised local testing. All automated Rex checks use disposable servers and scripted workers. They require no provider accounts or changes to an existing Rex setup.

## Compatibility is measured per combination

| Combination | Status | Scope |
| --- | --- | --- |
| Linux x86-64, Rust 1.89.0, Rex server/CLI 1.0.1, API 31, local Unix socket | Verified for scripted workflow | Private-server integration suite; no graphical client attached |
| Linux x86-64, offline CLI/state stub | Verified for CLI/storage contracts | Machine output, errors, embedded guide, concurrent history, private files, XDG fallback, refusal to reset bad/newer state; not Rex compatibility evidence |
| macOS 27.2 arm64, Rust 1.89.0, Rex server/CLI 1.0.1, API 31, local Unix socket | Verified for scripted workflow | Build, formatting, clippy, portable and private-server integration tests; no graphical client attached |
| Rex Mac graphical client | Untested | Native unfocused tabs, input, resize, Ctrl-C, Program Resume and restore need maintainer-supervised checks |
| Claude Code, Codex, Cursor, OpenCode interactive CLIs | Untested | Real prompt/permission/TTY behavior and proactive original-chat reporting require permission to use accounts |
| Native OSC 7501 reporting through a verified controlling terminal | Limited | Scripted working/error/done records and provider-root coexistence verified against Rex's block method on Linux and macOS; visible artwork and real providers untested |
| Detached OSC delivery | Unsupported | Durable reports survive with explicit delivery diagnostics; no retained-terminal helper or provider hooks |
| Other Rex versions, remote transport, Windows | Unsupported | No compatibility claim |

The Rex downloads used for local testing were checked against the vendor's published SHA-256. The project does not vendor or redistribute Rex. Rust is edition 2024 and the declared minimum/pinned toolchain is 1.89.0. The portable CI matrix covers 1.89.0 and stable. The real-Rex suite runs separately with the supported binary on PATH.

The beta passed formatting, locked build, clippy with warnings denied, the portable suite and the real-Rex suite on both listed platforms with Rust 1.89.0. The portable checks also passed on Linux with Rust 1.100.1. Streaming tests parse each event and the final timeout as separate JSON lines, with and without `--json`.

The README demo ran twice on each platform with a temporary config on an isolated server. Each run started a separate team. Both workers and the coordinator submitted handoffs, the coordinator's window stayed active, and the second run left the first team's history intact. A separate four-second command returned its exit status despite exceeding the three-second connection timeout.

## The scripted scenario covers coordination, not model judgment

Run `cargo test --locked --test rex -- --ignored` with Rex 1.0.1 on PATH. The synthetic checkout test launches client and server workers concurrently, checks their initial context, exercises visible command splits, waits for distinct blockers, routes answers, and checks both handoffs while preserving the original active window and focused block. It checks server state rather than claiming a Mac screenshot or real-agent conversation.

The `session new` tests use a stand-in `agent` on an isolated PATH. It runs `context` and `artifact path` immediately, then records its literal arguments in the shared directory. The tests compare its identity with Rex's receipt, check the working directory and terminal streams, and exercise launch from inside and outside a session. After exit, the same block cannot submit a handoff or launch a worker. A lost or mismatched receipt prevents agent execution without retrying. A blocked state path prevents execution. Executable text without a shebang fails instead of running through a shell.

The artifact test moves the directory created by `session new` aside and launches two scripted workers in different working directories. Both can read their assignments. Coordinator and worker lookups leave the directory missing. After the fixture restores it, each worker uses `artifact path` and the same `mktemp` template, announces its file and reads both results. A second session starts empty and rejects a moved coordinator's lookup. Portable tests check exact path output, missing state and locks, retained history, permissions, unsafe directory replacements, session ID collisions and failed initial writes.

A separate launcher test restricts PATH to Rex and stand-ins for `claude`, `codex` and Cursor's `agent`. It checks the executable mapping, a single startup prompt, terminal attachment on all three standard streams, worker context and the submitted handoff. This tests how rex-agents starts a process, not whether a provider accepts the prompt or follows it.

Failure controls exercise duplicate-name races, instant executor exit without handoff, preflight failure without a stranded name, lost window-creation response without a duplicate, rejection of late handoffs after exit, exit 5 distinct from timeout, quotes/spaces/Unicode in argv, event replay and exclusive cursors, JSON Lines termination, unrelated sessions, denied nested spawn, private state permissions and unreadable/newer state preservation. Each integration fixture verifies its isolated server PID and shuts down only its own endpoint. The portable suite separately exercises concurrent durable writes without requiring Rex.

Regression cases also exercise a caller-only PATH tool in a split, HOME fallback when the caller and server differ, preservation of a submitted handoff after its disposable window closes, and machine-readable semantic usage errors with exit 2. These cases reproduced the review findings before the fixes and passed afterward on Linux and macOS.

A fresh Rust review identified those four defects. After the fixes, the same reviewer rechecked the current source and regressions and reran the Linux checks, finding no remaining substantive issue in those fixes. The submitted-handoff regression directly exercises window removal; executor changes and a handoff arriving during status reconciliation were checked by source inspection, not a forced interleaving test.

The Program Status integration test verifies native working/error/done records, complete replacement metadata, provider-root coexistence, retained final records, Unicode truncation/control removal with complete durable text, no OSC in redirected JSON, wrong-terminal rejection and detached-report persistence. Native dependency waits remain working, never an invented request for human attention. It inspects the supported `program_status` block method, not visible Mac artwork.

Mac verification exposed short writes and temporary backpressure with a maximum-sized report; the implementation now retries partial writes within a 100ms delivery budget. A fresh Rust reviewer separately reproduced a background-job/TOSTOP suspension holding the state lock. The write now blocks SIGTTOU on the calling thread and restores its previous mask afterward. The regression runs a background reporter with TOSTOP enabled and checks that a subsequent team command completes. A native-observation assertion waits for the expected native message as well as durable state, since those are not one atomic snapshot.

The reviewer rechecked these corrections and reran the targeted Linux native-status regression, finding no remaining substantive issue. The reviewer inspected syscall error paths but did not independently fault-inject every failure; the Mac short-write finding came from the implementation verification run.

The fixtures contain no real benchmark claim: printed synthetic evidence is not a timing measurement. Read `tests/fixtures/worker.sh` for the worker and `tests/rex.rs` for the coordinator. Provider-native status is represented by a synthetic root record; real-provider coexistence still needs permissioned verification.

The local source package passed `cargo package --locked --allow-dirty`, including a build from Cargo's extracted package directory. Installation from that extracted package into an empty local install root succeeded; the installed binary returned version 0.1.0 and its embedded guide without Rex. This is a local packaging check, not publication or a target-specific binary release.

A Linux debug-build sample using the offline Rex contract stub waited for five seconds with 4,820 KiB peak RSS and user/system CPU each below `/usr/bin/time`'s 0.01-second display resolution. It timed out with exit 5 as specified. Adding 100 identical 53-byte synthetic message payloads grew the state file from 851 to 18,947 bytes. The measurement includes CLI startup but excludes real Rex request cost; it does not establish a large-history scaling bound.

## Release still needs explicit gates

- Reproduce actual provider tool detachment and distinguish missing terminal access from provider-native record replacement. The current verified-terminal path deliberately refuses detached delivery; a retained-terminal helper would need a separate design and interaction/cleanup verification. Decide separately whether an explicit human-attention signal belongs in the public interface.
- Run the human scenario with at least two real interactive providers, with maintainer permission, on a Mac. Verify keyboard interaction, resize, Ctrl-C, exit codes, Program Resume, restart/restore and visible unfocused indicators.
- Add permissioned recovery if needed. This build retains uncertain reservations and old names; it does not automatically replace live workers, repair a moved coordinator, or migrate unknown prototype state.
- Measure and bound large histories before long-running use. Waits poll at 250ms; status performs explicit bounded Rex requests. There is no history compaction, filesystem watcher, or background runtime reconciliation during waits.
- Choose a private sensitive-report contact and distribution targets. Review dependency notices and exact release contents, produce target-specific versioned binaries/checksums, and approve package publication or binary releases separately.

Direct dependencies use MIT/Apache-2.0 alternatives. Transitive dependency metadata also includes Unicode-3.0 and optional alternative license expressions; `cargo metadata --locked --format-version 1` is the inventory source. A release must retain applicable notices, including the Unicode notice. This metadata inspection is not a legal audit or an SBOM.
