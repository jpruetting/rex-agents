//! Opt-in tests. Every test owns a child server on a private socket, never the user's.
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const CLI: &str = env!("CARGO_BIN_EXE_rex-agents");

struct Rex {
    dir: tempfile::TempDir,
    server: Child,
    socket: PathBuf,
    verified: bool,
    block: String,
    session: String,
}

impl Rex {
    fn new() -> Self {
        let mut rex = Self::server();
        let new = rex.call(
            "",
            &["session", "new", "Find why checkout is slow; measure only"],
        );
        rex.block = new["data"]["block_id"].as_str().unwrap().into();
        rex.session = new["data"]["session_id"].as_str().unwrap().into();
        rex
    }

    fn server() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("server.sock");
        let config = dir.path().join("init.lua");
        fs::write(&config, "-- No user configuration\n").unwrap();
        let log = fs::File::create(dir.path().join("server.log")).unwrap();
        let server = Command::new("rex")
            .args(["server", "run", "--listen"])
            .arg(&socket)
            .arg("--state-dir")
            .arg(dir.path().join("rex-state"))
            .args(["--restore=false", "--config"])
            .arg(config)
            .env("XDG_CONFIG_HOME", dir.path().join("server-config"))
            .env_remove("REX_SERVER")
            .env_remove("REX_BLOCK")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("Install Rex 1.0.1 on PATH for this opt-in suite");
        let mut rex = Self {
            dir,
            server,
            socket,
            verified: false,
            block: String::new(),
            session: String::new(),
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !rex.socket.exists() {
            assert!(
                rex.server.try_wait().unwrap().is_none(),
                "Isolated server failed"
            );
            assert!(Instant::now() < deadline, "Server start timed out");
            thread::sleep(Duration::from_millis(20));
        }
        let who = rex.rex(&["whoami", "--json"]);
        assert_eq!(
            who["pid"].as_u64(),
            Some(rex.server.id().into()),
            "Endpoint must be our child server"
        );
        assert_eq!(who["rex_version"], "1.0.1");
        assert_eq!(who["api_revision"], 31);
        rex.verified = true;
        let config = rex.dir.path().join("config/rex-agents/config.toml");
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(config, "executable = '/bin/sleep'\nargs = ['120']\n").unwrap();
        rex
    }

    fn rex(&self, args: &[&str]) -> Value {
        let out = Command::new("rex")
            .arg("-S")
            .arg(&self.socket)
            .args(["--autostart=false", "--timeout", "3s"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "rex: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn command(&self, block: &str, args: &[&str]) -> Command {
        let mut cmd = Command::new(CLI);
        cmd.current_dir(self.dir.path())
            .env("REX_SERVER", &self.socket)
            .env("XDG_CONFIG_HOME", self.dir.path().join("config"))
            .env("XDG_STATE_HOME", self.dir.path().join("state"))
            .args(args)
            .arg("--json");
        if block.is_empty() {
            cmd.env_remove("REX_BLOCK");
        } else {
            cmd.env("REX_BLOCK", block);
        }
        cmd
    }

    fn call(&self, block: &str, args: &[&str]) -> Value {
        let out = self.command(block, args).output().unwrap();
        decode(out, 0)
    }

    fn spawn(&self, name: &str, command: &[&str]) -> Command {
        let mut cmd = self.command(&self.block, &["spawn", name, "Measure only. Do not edit."]);
        cmd.arg("--").args(command);
        cmd
    }

    fn status(&self) -> Value {
        self.call(&self.block, &["status"])["data"].clone()
    }

    fn report_file(&self, name: &str) -> Option<Value> {
        let bytes = fs::read(self.dir.path().join(name)).ok()?;
        assert!(!bytes.contains(&0x1b), "No OSC in redirected JSON");
        serde_json::from_slice(&bytes).ok()
    }

    fn until(&self, condition: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let status = self.status();
            if condition(&status) {
                return status;
            }
            assert!(Instant::now() < deadline, "Condition timed out: {status:#}");
            thread::sleep(Duration::from_millis(40));
        }
    }
}

impl Drop for Rex {
    fn drop(&mut self) {
        // Setup can unwind before the PID and protocol checks finish.
        if self.verified && self.server.try_wait().is_ok_and(|s| s.is_none()) {
            let _ = Command::new("rex")
                .arg("-S")
                .arg(&self.socket)
                .args(["--autostart=false", "--timeout", "3s", "server", "stop"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        } else {
            let _ = self.server.kill();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.server.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.server.kill(); // Last resort targets only the owned child handle.
        let _ = self.server.wait();
    }
}

fn decode(out: Output, code: i32) -> Value {
    assert_eq!(
        out.status.code(),
        Some(code),
        "stdout: {} stderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !out.stdout.contains(&0x1b),
        "OSC must not enter machine output"
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn synthetic_checkout_question_reply_progress_and_handoff() {
    let rex = Rex::new();
    let context = rex.call(&rex.block, &["context"]);
    let path = PathBuf::from(context["data"]["state_path"].as_str().unwrap());
    assert!(!path.starts_with(env!("CARGO_MANIFEST_DIR")));
    let before = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/worker.sh");
    let mut client = rex
        .spawn(
            "client",
            &["/bin/sh", fixture.to_str().unwrap(), CLI, "client"],
        )
        .spawn()
        .unwrap();
    let mut server = rex
        .spawn(
            "server",
            &["/bin/sh", fixture.to_str().unwrap(), CLI, "server"],
        )
        .spawn()
        .unwrap();
    assert!(client.wait().unwrap().success());
    assert!(server.wait().unwrap().success());
    let blocked = rex.until(|s| {
        s["members"]["client"]["phase"] == "blocked" && s["members"]["server"]["phase"] == "blocked"
    });
    assert_ne!(
        blocked["members"]["client"]["block_id"],
        blocked["members"]["server"]["block_id"]
    );
    let server_block = blocked["members"]["server"]["block_id"].as_str().unwrap();
    let recovered = rex.call(server_block, &["context"]);
    let guidance = recovered["data"]["guidance"].as_str().unwrap();
    assert!(guidance.contains("rex-agents status --json"));
    assert!(guidance.contains("already blocked"));
    assert_eq!(rex.status()["members"]["server"]["phase"], "blocked");
    let after = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    assert_eq!(before["active_window_id"], after["active_window_id"]);
    assert_eq!(
        before["windows"][0]["focused_block_id"],
        after["windows"][0]["focused_block_id"]
    );
    for window in after["windows"].as_array().unwrap() {
        assert_eq!(window["layers"].as_array().unwrap().len(), 1);
        assert_eq!(
            window["layers"][0]["layout"]["block_id"], window["focused_block_id"],
            "routine work should leave each tab unsplit"
        );
    }
    let event = rex.call(&rex.block, &["wait", "server", "--for", "0s"]);
    assert_eq!(event["data"]["event"]["kind"], "blocked");
    let event_id = event["data"]["event"]["id"].as_u64().unwrap().to_string();
    let replay = rex.call(&rex.block, &["wait", "server", "--for", "0s"]);
    assert_eq!(replay, event);
    decode(
        rex.command(
            &rex.block,
            &["wait", "server", "--after", &event_id, "--for", "0s"],
        )
        .output()
        .unwrap(),
        5,
    );
    for name in ["client", "server"] {
        let sent = rex.call(&rex.block, &["send", name, "Use synthetic-checkout"]);
        assert_eq!(sent["data"]["delivery"], "queued");
    }
    let final_state = rex.until(|s| {
        s["members"]["client"]["phase"] == "done" && s["members"]["server"]["phase"] == "done"
    });
    assert_eq!(final_state["presentation"]["status"], "limited");
    for name in ["client", "server"] {
        assert!(
            final_state["members"][name]["handoff"]
                .as_str()
                .unwrap()
                .contains("changed files: none")
        );
        let block = final_state["members"][name]["block_id"].as_str().unwrap();
        let mut nested = rex.command(block, &["spawn", "nested", "not allowed"]);
        nested.args(["--", "true"]);
        let denied = decode(nested.output().unwrap(), 1);
        assert_eq!(denied["error"]["code"], "authority");
    }
    let completed_window = final_state["members"]["server"]["window_id"]
        .as_str()
        .unwrap();
    assert!(
        Command::new("rex")
            .arg("-S")
            .arg(&rex.socket)
            .args(["--autostart=false", "window", "close", completed_window])
            .output()
            .unwrap()
            .status
            .success()
    );
    let removed = rex.status();
    assert_eq!(
        removed["runtime"]["server"]["activity"],
        "missing_or_moved_main_block"
    );
    assert_eq!(removed["runtime"]["server"]["outcome"], "submitted");
    assert_eq!(
        removed["members"]["server"]["handoff"],
        final_state["members"]["server"]["handoff"]
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn lifecycle_failures_argv_and_state_refusal() {
    let rex = Rex::new();
    let missing = decode(
        rex.spawn("retryable", &["/definitely/missing/program"])
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(missing["error"]["code"], "launcher");
    assert!(
        rex.status()["members"]["retryable"].is_null(),
        "Preflight must not reserve a name"
    );
    decode(rex.spawn("retryable", &["true"]).output().unwrap(), 0);
    let status = rex.until(|s| s["runtime"]["retryable"]["activity"] == "exited");
    assert_eq!(status["runtime"]["retryable"]["outcome"], "incomplete");
    assert!(status["members"]["retryable"]["handoff"].is_null());
    let exited_block = status["members"]["retryable"]["block_id"].as_str().unwrap();
    let late = decode(
        rex.command(
            exited_block,
            &["done", "Late handoff from a replacement shell"],
        )
        .output()
        .unwrap(),
        1,
    );
    assert_eq!(late["error"]["code"], "executor_changed");
    assert!(rex.status()["members"]["retryable"]["handoff"].is_null());
    let duplicate = decode(rex.spawn("retryable", &["true"]).output().unwrap(), 1);
    assert_eq!(duplicate["error"]["code"], "conflict");
    let output_path = rex.dir.path().join("argv.txt");
    let mut run = rex.command(&rex.block, &["run", "--name", "quoted λ"]);
    run.args([
        "--",
        "/bin/sh",
        "-c",
        r#"printf '%s\n' "$1" "$2" > "$3"; exit 5"#,
        "fixture",
        "a b",
        "'quote' λ",
        output_path.to_str().unwrap(),
    ]);
    let exited = decode(run.output().unwrap(), 5);
    assert_eq!(exited["data"]["kind"], "child_exit");
    assert_eq!(exited["data"]["child_exit_code"], 5);
    assert_eq!(fs::read_to_string(output_path).unwrap(), "a b\n'quote' λ\n");
    let follow = rex
        .command(&rex.block, &["wait", "--follow", "--for", "0s"])
        .output()
        .unwrap();
    assert_eq!(follow.status.code(), Some(5));
    let lines: Vec<Value> = String::from_utf8(follow.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(
        lines
            .iter()
            .any(|l| l["data"]["event"]["kind"] == "started")
    );
    assert_eq!(lines.last().unwrap()["error"]["code"], "timeout");
    let path = PathBuf::from(status["state_path"].as_str().unwrap());
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"{broken").unwrap();
    assert_eq!(
        decode(rex.command(&rex.block, &["context"]).output().unwrap(), 1)["error"]["code"],
        "state"
    );
    assert_eq!(fs::read(&path).unwrap(), b"{broken");
    fs::write(&path, b"{\"format_version\":99}").unwrap();
    assert_eq!(
        decode(rex.command(&rex.block, &["status"]).output().unwrap(), 1)["error"]["code"],
        "state_version"
    );
    fs::write(&path, original).unwrap();
}

fn rex_executable() -> PathBuf {
    let found = Command::new("sh")
        .args(["-c", "command -v rex"])
        .output()
        .unwrap();
    fs::canonicalize(String::from_utf8(found.stdout).unwrap().trim()).unwrap()
}

fn check_prompt(program: &str, argv: &str, data: &Value, user: &str) {
    use std::os::unix::fs::PermissionsExt;
    let args: Vec<_> = argv.split_terminator('\0').collect();
    let guidance = data["guidance"].as_str().unwrap();
    assert!(!argv.contains(data["goal"].as_str().unwrap()));
    assert!(!argv.contains(data["assignment"].as_str().unwrap()));
    assert!(!guidance.contains("$(false)"));
    assert!(!guidance.contains("rex-agents skill"));
    assert!(guidance.contains("rex-agents context --json"));
    assert!(guidance.contains("only if the user asks for a split"));
    let combined = format!("{guidance}\n{user}");
    match program {
        "agent" | "cursor-agent" => {
            assert_eq!(args.len(), 4);
            assert_eq!(args, [program, "--plugin-dir", args[2], user]);
            let plugin = Path::new(args[2]);
            let state = Path::new(data["state_path"].as_str().unwrap());
            assert_eq!(plugin.parent(), state.parent());
            let manifest = plugin.join(".cursor-plugin/plugin.json");
            let rule = plugin.join("rules/rex-agents.mdc");
            for path in [plugin, &manifest, &rule] {
                let meta = fs::symlink_metadata(path).unwrap();
                assert!(!meta.is_symlink());
                assert_eq!(meta.permissions().mode() & 0o077, 0);
            }
            let role = data["role"].as_str().unwrap();
            let json: Value = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
            assert_eq!(
                json,
                serde_json::json!({"name": format!("rex-agents-{role}")})
            );
            let rule = fs::read_to_string(rule).unwrap();
            let (header, body) = rule
                .strip_prefix("---\n")
                .unwrap()
                .split_once("\n---\n")
                .unwrap();
            assert!(header.lines().any(|line| line == "alwaysApply: true"));
            assert_eq!(body.trim(), guidance.trim());
        }
        "claude" => assert_eq!(args, [program, "--append-system-prompt", guidance, user]),
        "opencode" => assert_eq!(args, [program, "--prompt", &combined]),
        "codex" => assert_eq!(args, [program, &combined]),
        _ => panic!("unexpected automatic launcher {program}"),
    }
}

#[test]
#[ignore = "requires local Rex 1.0.1; uses only a scripted coordinator"]
fn session_names_describe_the_goal_without_changing_it_or_the_calling_session() {
    let rex = Rex::new();
    let original = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    assert_eq!(original["label"], "Find why checkout is slow");
    let long_word = "測".repeat(100);
    for (goal, expected) in [
        (
            "Find why checkout is slow. Start now!",
            "Find why checkout is slow",
        ),
        (
            "1. Investigate checkout latency. 2. Measure server time.",
            "Investigate checkout latency",
        ),
        (
            "... Investigate checkout latency",
            "Investigate checkout latency",
        ),
        (
            "Can you please fix checkout on slow mobile networks before Monday?",
            "fix checkout on slow mobile networks",
        ),
        (
            "I'd like to work on adding support for invoice exports and receipts",
            "adding support for invoice exports",
        ),
        (
            "Assess stale user notifications and broken icons",
            "Assess stale user notifications",
        ),
        (
            "  --window\tλ\nparsing\u{7}in src/main.rs",
            "window λ parsing in src/main.rs",
        ),
        (
            &format!("Fix {long_word}"),
            &format!("Fix {}", "測".repeat(36)),
        ),
        (&long_word, &"測".repeat(40)),
        ("...", "Agent session"),
    ] {
        let receipt = rex.call(&rex.block, &["session", "new", goal]);
        let id = receipt["data"]["session_id"].as_str().unwrap();
        assert_ne!(id, rex.session);
        let session = rex.rex(&["session", "inspect", id, "--json"]);
        assert_eq!(session["label"], expected);
        assert_eq!(session["windows"][0]["label"], "Coordinator");
        let block = receipt["data"]["block_id"].as_str().unwrap();
        assert_eq!(rex.call(block, &["context"])["data"]["goal"], goal);
    }
    let after = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    assert_eq!(after["label"], original["label"]);
    assert_eq!(after["active_window_id"], original["active_window_id"]);
}

#[test]
#[ignore = "requires local Rex 1.0.1; uses only a scripted worker"]
fn coordinator_tab_stays_distinct_from_a_worker_with_the_same_name() {
    let rex = Rex::new();
    decode(
        rex.spawn("Coordinator", &["/bin/sleep", "60"])
            .output()
            .unwrap(),
        0,
    );
    let status = rex.until(|s| s["members"]["Coordinator"]["block_id"].is_string());
    let block = status["members"]["Coordinator"]["block_id"]
        .as_str()
        .unwrap();
    assert_eq!(rex.call(block, &["context"])["data"]["role"], "worker");
    let session = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    assert_eq!(session["windows"][0]["label"], "Coordinator");
    assert_eq!(session["windows"][1]["label"], "Coordinator (worker)");
}

#[test]
#[ignore = "requires local Rex 1.0.1; uses only a scripted coordinator"]
fn session_new_initializes_before_the_first_agent_command() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let rex = Rex::new();
    let home = rex.dir.path();
    let tools = home.join("fixture tools");
    let project = home.join("project 'λ' with spaces");
    let config = home.join("settings/rex-agents/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::create_dir(&project).unwrap();
    fs::create_dir(&tools).unwrap();
    symlink(rex_executable(), tools.join("rex")).unwrap();
    fs::write(
        tools.join("agent"),
        r#"#!/bin/sh
set -eu
rex-agents context --json > context.json
dir=$(rex-agents artifact path)
test -d "$dir"
test -t 0 && test -t 1 && test -t 2 || exit 1
printf '%s\0' "${0##*/}" "$@" > "$dir/argv"
"#,
    )
    .unwrap();
    fs::set_permissions(tools.join("agent"), fs::Permissions::from_mode(0o700)).unwrap();
    for name in ["cursor-agent", "claude", "codex", "opencode", "custom"] {
        symlink("agent", tools.join(name)).unwrap();
    }
    let previous = [
        "Run `rex-agents context --json` and follow the goal and any guidance it returns. See `rex-agents skill show` for the workflow.",
    ];
    let literal = [
        "--json",
        "",
        "two words 'λ'",
        "$(echo bad > evaluated); $HOME *",
        "-follow",
    ];
    let absolute = tools.join("agent");
    let original = rex.call(&rex.block, &["context"]);
    let before = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    for (i, (program, args)) in [
        ("agent", None),
        ("agent", Some(previous.as_slice())),
        ("agent", Some(literal.as_slice())),
        ("agent", Some(&[])),
        ("cursor-agent", None),
        ("claude", None),
        ("codex", None),
        ("opencode", None),
        ("custom", None),
        (absolute.to_str().unwrap(), None),
    ]
    .into_iter()
    .enumerate()
    {
        let mut source = format!("executable = {program:?}\n");
        if let Some(args) = args {
            source.push_str(&format!("args = {args:?}\n"));
        }
        fs::write(&config, source).unwrap();
        let goal = format!("/check 'λ' & $HOME {i}.\nKeep `$(false)` literal.\n");
        let mut cmd = rex.command(&rex.block, &["session", "new", &goal]);
        if i == 0 {
            cmd.env_remove("REX_BLOCK");
        }
        let result = decode(
            cmd.current_dir(&project)
                .env("PATH", &tools)
                .env("HOME", home)
                .env("XDG_CONFIG_HOME", home.join("settings"))
                .output()
                .unwrap(),
            0,
        );
        let receipt = &result["data"];
        assert_ne!(receipt["session_id"], rex.session);
        let block = receipt["block_id"].as_str().unwrap();
        let context = rex.call(block, &["context"]);
        let data = &context["data"];
        assert_eq!(data["role"], "coordinator");
        assert_eq!(data["goal"], goal);
        assert_eq!(data["assignment"], goal);
        assert_eq!(
            data["project"],
            serde_json::json!(project.canonicalize().unwrap())
        );
        for id in ["session_id", "window_id", "block_id"] {
            assert_eq!(data[id], receipt[id]);
        }
        let dir = Path::new(data["artifacts_dir"].as_str().unwrap());
        assert_ne!(data["artifacts_dir"], original["data"]["artifacts_dir"]);
        assert!(dir.is_dir());
        rex.rex(&["wait", block, "--for", "5s", "--json"]);
        let first: Value =
            serde_json::from_slice(&fs::read(project.join("context.json")).unwrap()).unwrap();
        assert_eq!(first, context);
        let guidance = data["guidance"].as_str().unwrap();
        assert!(guidance.contains("rex-agents spawn"));
        assert!(guidance.contains("Verify handoffs"));
        assert!(!guidance.contains("--blocked"));
        assert!(!guidance.contains("Do not delegate"));
        let argv = fs::read_to_string(dir.join("argv")).unwrap();
        if args.is_some() || program == "custom" || Path::new(program).is_absolute() {
            let mut actual = argv.split_terminator('\0');
            assert_eq!(actual.next(), program.rsplit('/').next());
            assert_eq!(actual.collect::<Vec<_>>(), args.unwrap_or_default());
        } else {
            check_prompt(program, &argv, data, "Let's discuss the session goal.");
            assert!(guidance.contains("ask how the user wants to approach it"));
        }
        assert!(!project.join(".cursor").exists());
        assert!(!home.join(".cursor").exists());
        assert!(!project.join("evaluated").exists());
        let late = decode(
            rex.command(block, &["done", "Late handoff"])
                .output()
                .unwrap(),
            1,
        );
        assert_eq!(late["error"]["code"], "executor_changed");
        let late = decode(
            rex.command(block, &["spawn", "late", "Do not launch"])
                .args(["--", "/usr/bin/true"])
                .output()
                .unwrap(),
            1,
        );
        assert_eq!(late["error"]["code"], "executor_changed");
        assert_eq!(rex.call(block, &["status"])["data"]["last_event_id"], 1);
        let session = rex.rex(&[
            "session",
            "inspect",
            data["session_id"].as_str().unwrap(),
            "--json",
        ]);
        assert_eq!(session["windows"].as_array().unwrap().len(), 1);
    }
    let after = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    assert_eq!(before["active_window_id"], after["active_window_id"]);
    assert_eq!(rex.status()["last_event_id"], 1);
}

#[test]
#[ignore = "requires local Rex 1.0.1; uses only a scripted coordinator"]
fn session_new_never_retries_or_starts_an_agent_without_a_matching_receipt() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let rex = Rex::server();
    let home = rex.dir.path();
    fs::write(
        home.join("config/rex-agents/config.toml"),
        "executable = '/usr/bin/touch'\nargs = ['ran']",
    )
    .unwrap();
    symlink(rex_executable(), home.join("real-rex")).unwrap();
    // Append each real creation receipt: more than one attempt fails JSON parsing.
    fs::write(home.join("rex"), r#"#!/bin/sh
case " $* " in
  *" new --json "*)
    real-rex "$@" >> "$HOME/$FAULT.json" || exit 1
    case "$FAULT" in
      lost) exit 4 ;;
      wrong) /usr/bin/sed 's/window:[0-9a-f-]*/window:00000000-0000-0000-0000-000000000001/' "$HOME/$FAULT.json" ;;
    esac ;;
  *) exec real-rex "$@" ;;
esac
"#).unwrap();
    fs::set_permissions(home.join("rex"), fs::Permissions::from_mode(0o700)).unwrap();
    for (fault, code) in [("lost", "launch_uncertain"), ("wrong", "launcher")] {
        let out = rex
            .command("", &["session", "new", "Check receipt"])
            .env("HOME", home)
            .env("PATH", home)
            .env("FAULT", fault)
            .output()
            .unwrap();
        assert_eq!(decode(out, 1)["error"]["code"], code);
        let receipt: Value =
            serde_json::from_slice(&fs::read(home.join(format!("{fault}.json"))).unwrap()).unwrap();
        let block = receipt["initial_windows"][0]["block_ids"][0]
            .as_str()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while rex.rex(&["block", "call", "-b", block, "process"])["last_exit"].is_null() {
            assert!(
                Instant::now() < deadline,
                "Unconfirmed launcher did not exit"
            );
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!home.join("state/rex-agents").exists());
        assert!(!home.join("ran").exists());
    }
}

#[test]
#[ignore = "requires local Rex 1.0.1; uses only a scripted coordinator"]
fn session_new_stops_on_setup_or_exec_failure() {
    use std::os::unix::fs::PermissionsExt;
    let rex = Rex::server();
    let home = rex.dir.path();
    let config = home.join(".config/rex-agents/config.toml");
    let script = home.join("custom agent");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(config, format!("executable = {:?}", script)).unwrap();
    fs::write(&script, "#!/bin/sh\n: > ran\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let launch = || {
        let out = rex
            .command(&rex.block, &["session", "new", "Check startup"])
            .env("HOME", home)
            .env_remove("XDG_CONFIG_HOME")
            .output()
            .unwrap();
        let error = decode(out, 1);
        assert_eq!(error["error"]["code"], "launcher");
        assert!(!home.join("ran").exists());
        error["error"]["message"].as_str().unwrap().to_owned()
    };
    fs::create_dir(home.join("state")).unwrap();
    let blocked = home.join("state/rex-agents");
    fs::write(&blocked, "preserve").unwrap();
    let failure = launch();
    assert!(
        failure.contains("session:") && failure.contains("private directory"),
        "{failure}"
    );
    assert_eq!(fs::read_to_string(&blocked).unwrap(), "preserve");
    fs::remove_file(blocked).unwrap();
    // Executable text without a shebang must not silently run via /bin/sh.
    fs::write(&script, ": > ran\n").unwrap();
    assert!(launch().contains("Cannot start"));

    // Control: the same path with a valid interpreter stays alive after launch.
    fs::write(
        &script,
        "#!/bin/sh\nset -eu\ntest \"$#\" -eq 0\necho $$ > ran\nexec /bin/sleep 60\n",
    )
    .unwrap();
    let out = Command::new(CLI)
        .current_dir(home)
        .env_remove("REX_BLOCK")
        .env("REX_SERVER", &rex.socket)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_STATE_HOME")
        .args(["session", "new", "Check startup"])
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let output = String::from_utf8(out.stdout).unwrap();
    let session = output.strip_suffix('\n').unwrap();
    let created = rex.rex(&["session", "inspect", session, "--json"]);
    let block = created["windows"][0]["focused_block_id"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let pid = loop {
        if let Ok(text) = fs::read_to_string(home.join("ran"))
            && let Ok(pid) = text.trim().parse::<u32>()
        {
            break pid;
        }
        assert!(Instant::now() < deadline, "Coordinator did not start");
        thread::sleep(Duration::from_millis(20));
    };
    let process = rex.rex(&["block", "call", "-b", block, "process"]);
    assert_eq!(process["child"]["pid"], pid);
    assert!(process["last_exit"].is_null());
    assert!(
        home.join(".local/state/rex-agents/sessions")
            .join(session)
            .join("artifacts")
            .is_dir()
    );
}

#[test]
#[ignore = "requires local Rex 1.0.1; uses only stand-ins for provider CLIs"]
fn built_in_launchers_pass_one_prompt_and_an_interactive_terminal() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let mut rex = Rex::server();
    let task =
        |name: &str| format!("Measure {name}'s 'λ' path.\nDo not edit. Keep `$(false)` literal.");
    // Give the launcher no path to any installed provider or account.
    let tools = rex.dir.path().join("fixture-tools");
    fs::create_dir(&tools).unwrap();
    symlink(rex_executable(), tools.join("rex")).unwrap();
    fs::write(
        rex.dir.path().join("config/rex-agents/config.toml"),
        "executable = 'cursor-agent'",
    )
    .unwrap();
    let script = tools.join("cursor-agent");
    fs::write(
        &script,
        r#"#!/bin/sh
set -eu
printf '%s\0' cursor-agent "$@" > coordinator.argv
exec /bin/sleep 120
"#,
    )
    .unwrap();
    fs::set_permissions(script, fs::Permissions::from_mode(0o700)).unwrap();
    let new = decode(
        rex.command("", &["session", "new", "Measure checkout. Do not edit."])
            .env("PATH", &tools)
            .env("HOME", rex.dir.path())
            .output()
            .unwrap(),
        0,
    );
    rex.block = new["data"]["block_id"].as_str().unwrap().into();
    let coordinator = rex.call(&rex.block, &["context"]);
    let spawn = |name: &str, provider: &str| {
        decode(
            rex.command(
                &rex.block,
                &["spawn", name, &task(name), "--agent", provider],
            )
            .env("PATH", &tools)
            .env("HOME", rex.dir.path())
            .output()
            .unwrap(),
            0,
        );
    };
    let providers = [
        ("claude", "claude"),
        ("codex", "codex"),
        ("cursor", "agent"),
        ("opencode", "opencode"),
    ];
    for (provider, executable) in providers {
        let path = tools.join(executable);
        fs::write(
            &path,
            r#"#!/bin/sh
set -eu
test -t 0 && test -t 1 && test -t 2 || exit 1
name=${0##*/}
printf '%s' "${XDG_CONFIG_HOME:-}" > "$name.config"
printf '%s\0' "$name" "$@" > "$name.argv"
rex-agents context --json > "$name.context"
rex-agents done "Scripted $name launcher" --json
"#,
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        spawn(provider, provider);
    }
    let status = rex.until(|s| {
        providers
            .iter()
            .all(|(name, _)| s["runtime"][name]["activity"] == "exited")
    });
    for (provider, executable) in providers {
        assert_eq!(
            fs::read_to_string(rex.dir.path().join(format!("{executable}.config"))).unwrap(),
            rex.dir.path().join("config").to_str().unwrap()
        );
        let argv = fs::read_to_string(rex.dir.path().join(format!("{executable}.argv"))).unwrap();
        let context: Value = serde_json::from_slice(
            &fs::read(rex.dir.path().join(format!("{executable}.context"))).unwrap(),
        )
        .unwrap();
        let block = status["members"][provider]["block_id"].as_str().unwrap();
        assert_eq!(rex.call(block, &["context"]), context);
        let guidance = context["data"]["guidance"].as_str().unwrap();
        check_prompt(
            executable,
            &argv,
            &context["data"],
            "Start your assignment.",
        );
        assert!(!guidance.contains("ask how the user wants to approach it"));
        for essential in [
            "worker",
            "harness rules",
            "Do not delegate",
            "rex-agents context --json",
            "data.assignment",
            "rex-agents report",
            "--blocked",
            "rex-agents wait coordinator --after",
            "--failed",
            "rex-agents done",
            "evidence paths",
        ] {
            assert!(
                guidance.contains(essential),
                "{provider} missing {essential}"
            );
        }
        assert!(!guidance.contains("rex-agents spawn"));
        assert!(!guidance.contains("rex-agents send"));
        assert!(!guidance.contains("Verify handoffs"));
        assert_eq!(context["data"]["name"], provider);
        assert_eq!(context["data"]["role"], "worker");
        assert_ne!(context["data"]["guidance"], coordinator["data"]["guidance"]);
        assert_eq!(context["data"]["goal"], coordinator["data"]["goal"]);
        assert_eq!(context["data"]["assignment"], task(provider));
        assert_eq!(status["members"][provider]["task"], task(provider));
        assert_eq!(
            status["members"][provider]["handoff"],
            format!("Scripted {executable} launcher")
        );
    }

    // A failed worker exec must leave the other two Cursor plugins intact.
    fs::write(tools.join("agent"), "#!/missing-interpreter\n").unwrap();
    spawn("broken", "cursor");
    let status = rex.until(|s| s["runtime"]["broken"]["activity"] == "exited");
    assert_eq!(status["members"]["broken"]["phase"], "failed");
    let argv = fs::read_to_string(rex.dir.path().join("coordinator.argv")).unwrap();
    check_prompt(
        "cursor-agent",
        &argv,
        &coordinator["data"],
        "Let's discuss the session goal.",
    );
    let session = Path::new(coordinator["data"]["state_path"].as_str().unwrap())
        .parent()
        .unwrap();
    let plugins = fs::read_dir(session)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|path| path.join(".cursor-plugin").is_dir());
    assert_eq!(plugins.count(), 2);
}

#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn duplicate_race_lost_response_and_unrelated_session() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let rex = Rex::new();
    let first = rex
        .spawn("same", &["/bin/sleep", "60"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let second = rex.spawn("same", &["/bin/sleep", "60"]).output().unwrap();
    let first = first.wait_with_output().unwrap();
    let codes = [first.status.code().unwrap(), second.status.code().unwrap()];
    assert!(
        codes == [0, 1] || codes == [1, 0],
        "Exactly one reservation must win: {codes:?}"
    );
    rex.until(|s| s["members"]["same"]["block_id"].is_string());

    // Lose only the creation response, after real Rex has executed the operation.
    let wrapper = rex.dir.path().join("wrapper");
    fs::create_dir(&wrapper).unwrap();
    symlink(rex_executable(), wrapper.join("real-rex")).unwrap();
    fs::write(
        wrapper.join("rex"),
        r#"#!/bin/sh
case " $* " in
  *" window new "*) "$(dirname "$0")/real-rex" "$@" >/dev/null; exit 4 ;;
  *) exec "$(dirname "$0")/real-rex" "$@" ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(wrapper.join("rex"), fs::Permissions::from_mode(0o700)).unwrap();
    let mut paths = vec![wrapper];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let out = rex
        .spawn("lost", &["/bin/sleep", "60"])
        .env("PATH", std::env::join_paths(paths).unwrap())
        .output()
        .unwrap();
    assert!(matches!(out.status.code(), Some(0 | 1)));
    let response: Value = serde_json::from_slice(&out.stdout).unwrap();
    if !out.status.success() {
        assert_eq!(response["error"]["code"], "launch_uncertain");
    }
    rex.until(|s| s["members"]["lost"]["block_id"].is_string());
    assert_eq!(
        decode(
            rex.spawn("lost", &["/bin/sleep", "60"]).output().unwrap(),
            1
        )["error"]["code"],
        "conflict"
    );
    let session = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    for name in ["same", "lost"] {
        assert_eq!(
            session["windows"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|w| w["label"] == name)
                .count(),
            1
        );
    }

    let other = rex.rex(&[
        "new",
        "unrelated",
        "--keep-open",
        "--shell=none",
        "--json",
        "--",
        "/bin/sleep",
        "60",
    ]);
    let other_block = other["initial_windows"][0]["block_ids"][0]
        .as_str()
        .unwrap();
    let cross = decode(
        rex.command(other_block, &["send", "same", "must not cross sessions"])
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(cross["ok"], false);
    assert_eq!(cross["error"]["code"], "state");
    let team = rex.call(other_block, &["session", "new", "Unrelated goal"]);
    let team_block = team["data"]["block_id"].as_str().unwrap();
    assert_ne!(team_block, other_block);
    assert_eq!(
        decode(
            rex.command(team_block, &["send", "same", "must not cross sessions"])
                .output()
                .unwrap(),
            2
        )["error"]["code"],
        "usage"
    );
    assert_eq!(rex.status()["members"].as_object().unwrap().len(), 3);
}

#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn workers_share_artifacts_across_directories_but_not_sessions() {
    let rex = Rex::new();
    let lookup = ["artifact", "path"];
    let context = rex.call(&rex.block, &["context"]);
    let root = Path::new(context["data"]["artifacts_dir"].as_str().unwrap());
    let backup = root.with_file_name("backup");
    fs::rename(root, &backup).unwrap();

    let script = r#"
        cd "$1"
        rex-agents context --json > before.json
        if rex-agents artifact path > path.txt 2> error.txt; then exit 1; fi
        rex-agents report 'Missing directory' --blocked
        rex-agents wait coordinator --for 15s
        rex-agents context --json > after.json
        dir="$(rex-agents artifact path)"
        file=$(mktemp "$dir/trace.XXXXXX")
        printf '%s\n' "$1" > "$file"
        rex-agents send "$2" "$file"
        rex-agents wait "$2" --for 15s
        ls "$dir" > listing.txt
        cat "$dir"/trace.* > received.txt
        rex-agents done "$file"
    "#;
    let workers = ["client", "server"];
    for (name, peer) in [("client", "server"), ("server", "client")] {
        fs::create_dir(rex.dir.path().join(name)).unwrap();
        decode(
            rex.spawn(name, &["/bin/sh", "-ec", script, "fixture", name, peer])
                .output()
                .unwrap(),
            0,
        );
    }
    rex.until(|s| {
        workers
            .iter()
            .all(|name| s["members"][name]["phase"] == "blocked")
    });
    for name in workers {
        let cwd = rex.dir.path().join(name);
        let before: Value =
            serde_json::from_slice(&fs::read(cwd.join("before.json")).unwrap()).unwrap();
        assert_eq!(before["data"]["name"], name);
        assert!(before["data"]["artifacts_dir"].is_null());
        assert!(fs::read(cwd.join("path.txt")).unwrap().is_empty());
        assert!(
            fs::read_to_string(cwd.join("error.txt"))
                .unwrap()
                .contains("restore this session's artifacts")
        );
    }
    assert!(rex.call(&rex.block, &["context"])["data"]["artifacts_dir"].is_null());
    let denied = decode(rex.command(&rex.block, &lookup).output().unwrap(), 1);
    assert_eq!(denied["error"]["code"], "state");
    assert!(!root.exists());
    fs::rename(&backup, root).unwrap();
    assert_eq!(rex.call(&rex.block, &["context"]), context);
    for name in workers {
        rex.call(&rex.block, &["send", name, "Directory restored"]);
    }
    let finished = rex.until(|s| {
        workers
            .iter()
            .all(|name| s["runtime"][name]["activity"] == "exited")
    });
    for name in workers {
        let cwd = rex.dir.path().join(name);
        let after: Value =
            serde_json::from_slice(&fs::read(cwd.join("after.json")).unwrap()).unwrap();
        assert_eq!(
            after["data"]["artifacts_dir"],
            context["data"]["artifacts_dir"]
        );
        let file = Path::new(finished["members"][name]["handoff"].as_str().unwrap());
        assert_eq!(file.parent(), Some(root));
        assert_eq!(fs::read_to_string(file).unwrap(), format!("{name}\n"));
        assert_eq!(
            fs::read_to_string(cwd.join("listing.txt"))
                .unwrap()
                .lines()
                .count(),
            2
        );
        let received = fs::read_to_string(cwd.join("received.txt")).unwrap();
        let mut names: Vec<_> = received.lines().collect();
        names.sort_unstable();
        assert_eq!(names, workers);
    }

    let other = rex.call(&rex.block, &["session", "new", "Share synthetic evidence"]);
    let block = other["data"]["block_id"].as_str().unwrap();
    let path = rex.call(block, &lookup);
    let other_root = Path::new(path["data"]["artifacts_dir"].as_str().unwrap());
    assert_ne!(other_root, root);
    assert_eq!(fs::read_dir(other_root).unwrap().count(), 0);

    // A moved coordinator is not a registered member of the other team.
    let moved = Command::new("rex")
        .arg("-S")
        .arg(&rex.socket)
        .args([
            "--autostart=false",
            "--timeout",
            "3s",
            "window",
            "move",
            "-s",
            &rex.session,
            context["data"]["window_id"].as_str().unwrap(),
            "--to",
            other["data"]["session_id"].as_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(moved.status.success(), "{moved:?}");
    let refused = decode(rex.command(&rex.block, &lookup).output().unwrap(), 1);
    assert_eq!(refused["error"]["code"], "identity");
}

#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn requested_output_keeps_the_conversation_full_width_and_never_stacks() {
    let rex = Rex::new();
    decode(
        rex.spawn("worker", &["/bin/sleep", "60"]).output().unwrap(),
        0,
    );
    let status = rex.until(|s| s["members"]["worker"]["block_id"].is_string());
    let worker = &status["members"]["worker"];
    let block = worker["block_id"].as_str().unwrap();
    let window = worker["window_id"].as_str().unwrap();
    let inspect = || rex.rex(&["window", "inspect", window, "--json"]);
    let run = || {
        let mut cmd = rex.command(block, &["run", "--name", "Tests"]);
        cmd.args(["--", "/bin/sh", "-c", "echo run >> runs; echo result"]);
        cmd
    };
    let first = run().stdout(Stdio::piped()).spawn().unwrap();
    let second = run().output().unwrap();
    let mut results = [first.wait_with_output().unwrap(), second];
    results.sort_by_key(|out| !out.status.success());
    let [success, conflict] = results;
    let output = decode(success, 0)["data"]["creation"]["block_ids"][0].clone();
    assert_eq!(decode(conflict, 1)["error"]["code"], "conflict");

    let tab = inspect();
    let split = &tab["layers"][0]["layout"]["split"];
    assert_eq!(split["before"]["block_id"], block);
    assert_eq!(split["before"]["rect"], serde_json::json!([0, 0, 1, 0.75]));
    assert_eq!(split["after"]["block_id"], output);
    assert_eq!(
        split["after"]["rect"],
        serde_json::json!([0, 0.75, 1, 0.25])
    );
    assert_eq!(tab["focused_block_id"], block);
    let session = rex.rex(&["session", "inspect", &rex.session, "--json"]);
    assert_eq!(
        session["active_window_id"],
        status["members"]["coordinator"]["window_id"]
    );

    let refused = decode(run().output().unwrap(), 1);
    assert_eq!(refused["error"]["code"], "conflict");
    assert_eq!(
        fs::read_to_string(rex.dir.path().join("runs")).unwrap(),
        "run\n"
    );
    assert_eq!(inspect()["layers"], tab["layers"]);
}

#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn split_inherits_caller_path_not_server_path() {
    use std::os::unix::fs::PermissionsExt;
    let rex = Rex::new();
    let tools = rex.dir.path().join("caller-tools");
    fs::create_dir(&tools).unwrap();
    let helper = tools.join("only-rex-fixture-tool");
    fs::write(
        &helper,
        "#!/bin/sh\nprintf '%s' 'caller PATH reached' > \"$1\"\n",
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut paths = vec![tools];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let evidence = rex.dir.path().join("path-evidence.txt");
    let mut run = rex.command(&rex.block, &["run"]);
    run.env("PATH", std::env::join_paths(paths).unwrap()).args([
        "--",
        "/bin/sh",
        "-c",
        "only-rex-fixture-tool \"$1\"",
        "fixture",
        evidence.to_str().unwrap(),
    ]);
    assert_eq!(
        decode(run.output().unwrap(), 0)["data"]["child_exit_code"],
        0
    );
    assert_eq!(fs::read_to_string(evidence).unwrap(), "caller PATH reached");
}

#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn worker_uses_caller_home_state_fallback() {
    let mut rex = Rex::server();
    let home = rex.dir.path().join("caller-home");
    let output = rex.dir.path().join("worker-context.json");
    let team = decode(
        rex.command("", &["session", "new", "Home fallback"])
            .env("HOME", &home)
            .env_remove("XDG_STATE_HOME")
            .output()
            .unwrap(),
        0,
    );
    rex.block = team["data"]["block_id"].as_str().unwrap().into();
    let coordinator = decode(
        rex.command(&rex.block, &["context"])
            .env("HOME", &home)
            .env_remove("XDG_STATE_HOME")
            .output()
            .unwrap(),
        0,
    );
    assert!(
        Path::new(coordinator["data"]["state_path"].as_str().unwrap())
            .starts_with(home.join(".local/state"))
    );
    decode(
        rex.spawn(
            "home",
            &[
                "/bin/sh",
                "-c",
                r#"test "$#" -eq 3 && test "$3" = -json && "$1" context --json > "$2""#,
                "fixture",
                CLI,
                output.to_str().unwrap(),
                "-json",
            ],
        )
        .env("HOME", &home)
        .env_remove("XDG_STATE_HOME")
        .output()
        .unwrap(),
        0,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let context: Value = loop {
        if let Ok(bytes) = fs::read(&output)
            && let Ok(value) = serde_json::from_slice(&bytes)
        {
            break value;
        }
        assert!(
            Instant::now() < deadline,
            "Worker never produced context using the caller's HOME"
        );
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(context["data"]["name"], "home");
    assert_eq!(context["data"]["assignment"], "Measure only. Do not edit.");
    assert!(
        context["data"]["guidance"]
            .as_str()
            .unwrap()
            .contains("worker")
    );
    assert_eq!(
        context["data"]["state_path"],
        coordinator["data"]["state_path"]
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn detached_child_updates_only_its_foreground_workers_assignment() {
    let rex = Rex::new();
    // Keep the worker in the foreground while a new session runs the tool
    // shell with all three streams redirected. macOS has no setsid command.
    let worker = r#"
printf '\033]7501;state=idle:app=provider:msg=UHJvdmlkZXIgcHJvbXB0\033\\'
/usr/bin/perl -MPOSIX=setsid -e 'defined(setsid()) or die $!; exec @ARGV or die $!' \
    /bin/sh -ec "$1" tool "$2" "$3" </dev/null >tool.out 2>tool.err
touch finished
"#;
    let tool = r#"
REX_BLOCK="$2" "$1" report 'Wrong pane' --json >wrong.json
"$1" report 'Detached progress' --json >progress.json
"$1" wait coordinator --for 15s --json >reply.json
"$1" done 'Detached handoff' --json >done.json
"#;
    decode(
        rex.spawn(
            "worker",
            &["/bin/sh", "-ec", worker, "fixture", tool, CLI, &rex.block],
        )
        .output()
        .unwrap(),
        0,
    );
    let progress = rex.until(|s| {
        rex.report_file("progress.json").is_some_and(|r| {
            r["data"]["native_status"]["status"] == "unavailable"
                || s["runtime"]["worker"]["program_status"]["records"][1]["msg"]
                    == "Detached progress"
        })
    });
    assert_eq!(progress["members"]["worker"]["latest"], "Detached progress");
    assert_eq!(progress["members"]["coordinator"]["latest"], "Wrong pane");
    assert_eq!(
        rex.report_file("wrong.json").unwrap()["data"]["native_status"]["status"],
        "unavailable"
    );
    let sent = rex.report_file("progress.json").unwrap();
    assert_eq!(sent["data"]["native_status"]["status"], "sent", "{sent}");
    let records = &progress["runtime"]["worker"]["program_status"]["records"];
    assert_eq!(records[0]["app"], "provider");
    assert_eq!(records[0]["msg"], "Provider prompt");
    assert_eq!(records[1]["id"], sent["data"]["native_status"]["record_id"]);
    assert_eq!(records[1]["state"], "working");

    rex.call(&rex.block, &["send", "worker", "Submit the handoff"]);
    let done = rex.until(|s| {
        rex.dir.path().join("finished").exists() && s["runtime"]["worker"]["activity"] == "exited"
    });
    assert_eq!(
        rex.report_file("done.json").unwrap()["data"]["native_status"]["status"],
        "sent"
    );
    assert_eq!(done["members"]["worker"]["handoff"], "Detached handoff");
    let final_records = &done["runtime"]["worker"]["program_status"]["records"];
    assert_eq!(final_records.as_array().unwrap().len(), 2);
    assert_eq!(final_records[0], records[0]);
    assert_eq!(final_records[1]["id"], records[1]["id"]);
    assert_eq!(final_records[1]["state"], "done");
    assert_eq!(final_records[1]["msg"], "Detached handoff");
    assert_eq!(
        done["runtime"]["coordinator"]["program_status"]["records"],
        serde_json::json!([])
    );
    for file in ["tool.out", "tool.err"] {
        assert!(fs::read(rex.dir.path().join(file)).unwrap().is_empty());
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires local Rex 1.0.1; moves only disposable workers between private PTYs"]
fn detached_report_rejects_a_stale_foreground_pid_after_a_terminal_switch() {
    for during in ["executor check", "foreground check"] {
        check_terminal_switch(during);
    }
}

#[cfg(target_os = "linux")]
fn check_terminal_switch(during: &str) {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let rex = Rex::new();
    let dir = rex.dir.path();
    // Hold a real process reply until the same PID and group have
    // acquired the other pane's released terminal. Both workers stay alive.
    if during == "foreground check" {
        fs::write(dir.join("skip-first"), "").unwrap();
    }
    symlink(rex_executable(), dir.join("real-rex")).unwrap();
    fs::write(
        dir.join("rex"),
        r#"#!/bin/sh
set -eu
case " $* " in
  *" process "*)
    if [ -f skip-first ]; then
      rm skip-first
    elif [ ! -f observed ]; then
      reply=$(./real-rex "$@")
      touch observed
      while [ ! -f switched ] && [ -f observed ]; do sleep 0.02; done
      printf '%s\n' "$reply"
      exit
    fi ;;
esac
exec ./real-rex "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(dir.join("rex"), fs::Permissions::from_mode(0o700)).unwrap();
    let release = r#"
        alarm 30;
        $SIG{HUP} = 'IGNORE';
        my $tty = POSIX::ttyname(0);
        ioctl(STDIN, $ARGV[0], 0) or die $!;
        open my $file, '>', 'released' or die $!;
        print $file $tty;
        close $file;
        select undef, undef, undef, 0.05 while -f 'released';
    "#;
    let switch = r#"
        alarm 30;
        $SIG{HUP} = 'IGNORE';
        defined(my $child = fork) or die $!;
        if (!$child) {
            defined(POSIX::setsid()) or die $!;
            $ENV{PATH} = "./:$ENV{PATH}";
            open STDOUT, '>', 'result.json' or die $!;
            exec $ARGV[2], 'report', 'Switched', '--json' or die $!;
        }
        select undef, undef, undef, 0.02 until -f 'observed' && -s 'released';
        ioctl(STDIN, $ARGV[0], 0) or die $!;
        open my $file, '<', 'released' or die $!;
        my $tty = <$file>;
        open my $other, '+<', $tty or die $!;
        ioctl($other, $ARGV[1], 0) or die $!;
        open my $marker, '>', 'switched' or die $!;
        waitpid($child, 0);
        select undef, undef, undef, 0.05 while -f 'switched';
    "#;
    for (name, script) in [("other", release), ("moving", switch)] {
        let args = [
            "/usr/bin/perl",
            "-MPOSIX",
            "-e",
            script,
            &libc::TIOCNOTTY.to_string(),
            &libc::TIOCSCTTY.to_string(),
            CLI,
        ];
        decode(rex.spawn(name, &args).output().unwrap(), 0);
    }
    let status = rex.until(|s| {
        s["members"]["moving"]["latest"] == "Switched" && rex.report_file("result.json").is_some()
    });
    assert!(dir.join("switched").exists(), "No switch during {during}");
    for name in ["moving", "other"] {
        assert_eq!(status["runtime"][name]["activity"], "process_observed");
        assert_eq!(
            status["runtime"][name]["program_status"]["records"],
            serde_json::json!([]),
            "Unexpected delivery to {name} during {during}"
        );
    }
    assert_eq!(
        rex.report_file("result.json").unwrap()["data"]["native_status"]["status"],
        "unavailable",
        "Switch during {during}"
    );
}

#[test]
#[ignore = "requires local Rex 1.0.1; creates only a disposable private server"]
fn native_status_preserves_provider_records_and_detached_reports() {
    use std::os::unix::process::CommandExt;
    let rex = Rex::new();
    let message = format!("Measure λ\n\t\u{85}{}", "界".repeat(1000));
    let script = r#"
set -eu
cli=$1; dir=$2
printf '\033]7501;state=idle:app=provider:msg=UHJvdmlkZXIgcHJvbXB0\033\\'
"$cli" report "$3" --json > "$dir/working.json"
REX_BLOCK="$4" "$cli" report 'Wrong terminal attempt' --json > "$dir/wrong-tty.json"
while [ ! -f "$dir/allow-blocked" ]; do sleep 0.05; done
"$cli" report 'Needs dataset' --blocked --json > "$dir/blocked.json"
while [ ! -f "$dir/allow-done" ]; do sleep 0.05; done
printf '\033]7501;state=working:app=provider:msg=UHJvdmlkZXIgcmVzdW1lZA==\033\\'
"$cli" report 'Resuming with dataset' --json > "$dir/resumed.json"
"$cli" done 'Measured; changed files: none; verified by fixture' --json > "$dir/done.json"
"#;
    decode(
        rex.spawn(
            "native",
            &[
                "/bin/sh",
                "-c",
                script,
                "fixture",
                CLI,
                rex.dir.path().to_str().unwrap(),
                &message,
                &rex.block,
            ],
        )
        .output()
        .unwrap(),
        0,
    );
    let observed = rex.until(|s| {
        rex.report_file("working.json").is_some_and(|report| {
            report["data"]["native_status"]["status"] == "unavailable"
                || s["runtime"]["native"]["program_status"]["records"]
                    .as_array()
                    .is_some_and(|records| records.len() == 2)
        }) && rex.report_file("wrong-tty.json").is_some()
    });
    let working = rex.report_file("working.json").unwrap();
    assert_eq!(
        working["data"]["native_status"]["status"], "sent",
        "{working}"
    );
    let records = observed["runtime"]["native"]["program_status"]["records"]
        .as_array()
        .unwrap();
    assert_eq!(records[0]["app"], "provider");
    assert_eq!(records[0]["state"], "idle");
    assert_eq!(records[0]["msg"], "Provider prompt");
    let own = &records[1];
    assert_eq!(own["app"], "rex-agents");
    assert_eq!(own["title"], "native");
    assert_eq!(own["state"], "working");
    assert!(own["progress"].is_null());
    let native_message = own["msg"].as_str().unwrap();
    assert!(native_message.starts_with("Measure λ   界"));
    assert!(native_message.len() <= 2048 && native_message.len() > 2040);
    assert!(!native_message.chars().any(char::is_control));
    assert_eq!(observed["members"]["native"]["latest"], message);
    let wrong_tty = rex.report_file("wrong-tty.json").unwrap();
    assert_eq!(wrong_tty["data"]["native_status"]["status"], "unavailable");
    assert!(
        wrong_tty["data"]["native_status"]["diagnostic"]
            .as_str()
            .unwrap()
            .contains("does not match")
    );
    assert_eq!(
        observed["runtime"]["coordinator"]["program_status"]["records"],
        serde_json::json!([])
    );
    let id = own["id"].clone();

    fs::write(rex.dir.path().join("allow-blocked"), "").unwrap();
    let blocked = rex.until(|s| {
        s["members"]["native"]["phase"] == "blocked"
            && s["runtime"]["native"]["program_status"]["records"][1]["msg"]
                == "Waiting for coordinator/dependency: Needs dataset"
            && rex.report_file("blocked.json").is_some()
    });
    let own = &blocked["runtime"]["native"]["program_status"]["records"][1];
    assert_eq!(own["id"], id);
    assert_eq!(
        own["state"], "working",
        "Dependency wait must not demand human attention"
    );
    assert_eq!(
        own["msg"],
        "Waiting for coordinator/dependency: Needs dataset"
    );

    let block = blocked["members"]["native"]["block_id"].as_str().unwrap();
    let mut detached = rex.command(block, &["report", "Detached tool evidence"]);
    // SAFETY: setsid is async-signal-safe and changes only this owned child.
    unsafe {
        detached.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let delivered = decode(detached.output().unwrap(), 0);
    assert_eq!(delivered["data"]["native_status"]["status"], "unavailable");
    assert!(
        delivered["data"]["native_status"]["diagnostic"]
            .as_str()
            .unwrap()
            .contains("No controlling terminal")
    );
    let after_detached = rex.status();
    assert_eq!(
        after_detached["members"]["native"]["latest"],
        "Detached tool evidence"
    );
    assert_eq!(
        after_detached["runtime"]["native"]["program_status"]["records"][1],
        *own
    );

    fs::write(rex.dir.path().join("allow-done"), "").unwrap();
    let done = rex.until(|s| {
        s["runtime"]["native"]["activity"] == "exited" && rex.report_file("done.json").is_some()
    });
    let records = done["runtime"]["native"]["program_status"]["records"]
        .as_array()
        .unwrap();
    let own = records.iter().find(|record| record["id"] == id).unwrap();
    assert_eq!(own["state"], "done", "Done survives executor exit");
    assert_eq!(own["app"], "rex-agents");
    assert_eq!(own["title"], "native");
    assert_eq!(done["runtime"]["native"]["outcome"], "submitted");
    assert_eq!(
        rex.report_file("resumed.json").unwrap()["data"]["native_status"]["status"],
        "sent"
    );
    assert_eq!(
        rex.report_file("done.json").unwrap()["data"]["verified"],
        false
    );

    decode(
        rex.spawn(
            "failure",
            &[
                "/bin/sh",
                "-c",
                "\"$1\" report 'Measurement failed' --failed --json",
                "fixture",
                CLI,
            ],
        )
        .output()
        .unwrap(),
        0,
    );
    let failed = rex.until(|s| s["runtime"]["failure"]["activity"] == "exited");
    assert_eq!(failed["members"]["failure"]["phase"], "failed");
    assert_eq!(
        failed["runtime"]["failure"]["program_status"]["records"][0]["state"],
        "error"
    );
    assert!(failed["members"]["failure"]["handoff"].is_null());

    // A background tool with a controlling terminal differs from a detached
    // tool. TOSTOP must never suspend the reporter while it owns the state lock.
    let background = r#"
set -eu
set -m
stty tostop
"$1" report 'Background evidence' --json > "$2/background.json" &
bg=$!
wait "$bg"
stty -tostop
"#;
    decode(
        rex.spawn(
            "background",
            &[
                "/bin/sh",
                "-c",
                background,
                "fixture",
                CLI,
                rex.dir.path().to_str().unwrap(),
            ],
        )
        .output()
        .unwrap(),
        0,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let background = loop {
        if let Some(report) = rex.report_file("background.json") {
            break report;
        }
        assert!(
            Instant::now() < deadline,
            "Background reporter stopped or hung before returning JSON"
        );
        thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(background["data"]["native_status"]["status"], "sent");
    let mut sender = rex
        .command(
            &rex.block,
            &["send", "background", "Lock remains available"],
        )
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    loop {
        if let Some(status) = sender.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Background terminal write retained the team lock"
        );
        thread::sleep(Duration::from_millis(20));
    }
}
