use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rex-agents"))
        .env_remove("REX_BLOCK")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn missing_identity_and_usage_are_machine_readable() {
    for (args, code, error) in [
        (vec!["context", "--json"], 1, "identity"),
        (vec!["skill", "show", "--json"], 2, "usage"),
        (vec!["init", "goal", "--json"], 2, "usage"),
        (vec!["session", "adopt", "goal", "--json"], 2, "usage"),
        (vec!["session", "new", "--json"], 2, "usage"),
        (vec!["session", "new", "  ", "--json"], 2, "usage"),
        (vec!["artifact", "path", "--json"], 1, "identity"),
        (vec!["artifact", "ls", "--json"], 2, "usage"),
        (vec!["artifact", "new", "notes", "--json"], 2, "usage"),
        (vec!["wait", "--for", "forever", "--json"], 2, "usage"),
        (vec!["spawn", "worker", "task", "--json"], 2, "usage"),
        (
            vec!["report", "x", "--blocked", "--failed", "--json"],
            2,
            "usage",
        ),
    ] {
        let out = cli(&args);
        assert_eq!(out.status.code(), Some(code));
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["ok"], false);
        assert_eq!(value["error"]["code"], error);
        assert!(out.stderr.is_empty());
    }
}

#[test]
fn session_new_preflights_only_the_user_config_before_contacting_rex() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let project = dir.path().join("project");
    let config = home.join(".config/rex-agents/config.toml");
    fs::create_dir_all(project.join(".config/rex-agents")).unwrap();
    fs::write(
        project.join(".config/rex-agents/config.toml"),
        "executable = '/bin/sh'",
    )
    .unwrap();
    symlink("/bin/sh", project.join("agent")).unwrap();
    let launch = |expected: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_rex-agents"))
            .current_dir(&project)
            .env_clear()
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", ".config")
            .env("PATH", ":.")
            .args(["session", "new", "Measure only", "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stderr.is_empty());
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["error"]["code"], expected, "{result}");
        let message = result["error"]["message"].as_str().unwrap();
        assert!(message.contains(config.to_str().unwrap()), "{message}");
    };
    launch("config");
    assert!(!home.exists());
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    for source in [
        "executable = [",
        "args = []",
        "executable = '  '",
        "executable = './agent'",
        "executable = 'agent'\nargs = [1]",
        "executable = 'agent'\nargs = [\"\\u0000\"]",
        "executable = 'agent'\narg = ['oops']",
    ] {
        fs::write(&config, source).unwrap();
        launch("config");
    }
    for name in ["agent", "not-installed", config.to_str().unwrap()] {
        fs::write(&config, format!("executable = {name:?}")).unwrap();
        launch("launcher");
    }
}

fn fixture(dir: &Path) -> impl Fn(&[&str]) -> Command + '_ {
    let config = dir.join(".config/rex-agents/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(config, "executable = '/usr/bin/true'").unwrap();
    fs::write(dir.join("rex"), include_str!("fixtures/rex.sh")).unwrap();
    fs::set_permissions(dir.join("rex"), fs::Permissions::from_mode(0o700)).unwrap();
    let mut paths = vec![dir.to_path_buf()];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let path = std::env::join_paths(paths).unwrap();
    move |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rex-agents"));
        cmd.current_dir(dir)
            .env("PATH", &path)
            .env("REX_SERVER", "/fixture.sock")
            .env("REX_BLOCK", "block:00000000-0000-0000-0000-000000000003")
            .env("HOME", dir)
            .env_remove("XDG_CONFIG_HOME")
            .env("XDG_STATE_HOME", "relative-is-ignored")
            .args(args);
        cmd
    }
}

#[test]
fn long_temporary_directory_does_not_limit_session_launch() {
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    let deep = dir.path().join("d".repeat(120));
    fs::create_dir(&deep).unwrap();
    let out = command(&["session", "new", "Check startup"])
        .env("TMPDIR", deep)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn only_a_fresh_session_creates_the_shared_directory() {
    let dir = tempfile::Builder::new()
        .prefix("team λ ")
        .tempdir()
        .unwrap();
    let command = fixture(dir.path());
    let call = |args: &[&str], code| {
        let out = command(args).arg("--json").output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let lookup = ["artifact", "path"];
    let new = ["session", "new", "Share evidence"];
    call(&["context"], 1);
    call(&lookup, 1);
    assert!(!dir.path().join(".local").exists());

    call(&new, 0);
    let team = call(&["context"], 0);
    let state = Path::new(team["data"]["state_path"].as_str().unwrap());
    let root = state.with_file_name("artifacts");
    assert_eq!(team["data"]["artifacts_dir"], json!(root));
    assert_eq!(
        fs::metadata(&root).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let original = fs::read(state).unwrap();
    let evidence = root.join("trace.bin");
    fs::write(&evidence, b"\0trace\xff").unwrap();
    let out = command(&lookup).output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    assert_eq!(out.stdout, format!("{}\n", root.display()).as_bytes());
    assert_eq!(call(&lookup, 0)["data"], json!({"artifacts_dir":root}));
    assert_eq!(call(&["context"], 0)["data"]["artifacts_dir"], json!(root));
    // The stub returns the same receipt again. Never take over an existing team.
    let conflict = call(&new, 1);
    assert!(
        conflict["error"]["message"]
            .as_str()
            .unwrap()
            .contains("already exists")
    );
    assert_eq!(fs::read(&evidence).unwrap(), b"\0trace\xff");

    // A compatible pre-artifact session has the same state but no directory.
    fs::rename(&root, dir.path().join("retained")).unwrap();
    let context = call(&["context"], 0);
    assert_eq!(context["data"]["goal"], new[2]);
    assert_eq!(context["data"].get("artifacts_dir"), Some(&Value::Null));
    let error = command(&lookup).output().unwrap();
    assert_eq!(error.status.code(), Some(1));
    assert!(error.stdout.is_empty());
    assert!(
        String::from_utf8(error.stderr)
            .unwrap()
            .contains("restore this session's artifacts")
    );
    assert_eq!(call(&lookup, 1)["error"]["code"], "state");
    call(&["session", "new", "Other goal"], 1);
    assert!(!root.exists());
    fs::rename(dir.path().join("retained"), &root).unwrap();
    assert_eq!(call(&["context"], 0), team);
    assert_eq!(fs::read(&evidence).unwrap(), b"\0trace\xff");
    assert_eq!(fs::read(state).unwrap(), original);

    let lock = state.with_file_name("session.lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o400)).unwrap();
    call(&["context"], 0);
    call(&lookup, 0);
    fs::remove_file(&lock).unwrap();
    let missing = call(&["context"], 1);
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("session.lock")
    );
    call(&lookup, 1);
    call(&new, 1);
    assert!(!lock.exists());
    assert_eq!(fs::read(state).unwrap(), original);
}

#[test]
fn unsafe_artifact_paths_do_not_block_context_or_get_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    let out = command(&["session", "new", "Keep evidence private"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let out = command(&["context"]).output().unwrap();
    let team: Value = serde_json::from_slice(&out.stdout).unwrap();
    let root = Path::new(team["data"]["artifacts_dir"].as_str().unwrap());
    let check = || {
        let out = command(&["context"]).output().unwrap();
        assert!(out.status.success());
        let context: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(context["data"]["name"], "coordinator");
        assert!(context["data"]["artifacts_dir"].is_null());
        let out = command(&["artifact", "path", "--json"]).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        let error: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(error["error"]["code"], "state");
    };
    for mode in [0o755, 0o500, 0o000] {
        fs::set_permissions(root, fs::Permissions::from_mode(mode)).unwrap();
        check();
        assert_eq!(
            fs::metadata(root).unwrap().permissions().mode() & 0o777,
            mode
        );
    }
    fs::remove_dir(root).unwrap();
    symlink(dir.path(), root).unwrap();
    check();
    assert!(root.is_symlink());
    fs::remove_file(root).unwrap();
    fs::write(root, "preserve").unwrap();
    check();
    assert_eq!(fs::read(root).unwrap(), b"preserve");
}

#[test]
fn failed_initial_save_leaves_no_new_artifacts_directory() {
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    // Force a write error after directory creation, not a preflight failure.
    let out = command(&["session", "new", "Share evidence", "--json"])
        .env("FIXTURE_FAIL_SAVE", "1")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["error"]["code"], "launcher", "{error}");
    let sessions = dir.path().join(".local/state/rex-agents/sessions");
    let path = fs::read_dir(sessions)
        .unwrap_or_else(|e| panic!("{e}: {error}"))
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(path.join("session.lock").exists());
    assert!(!path.join("session.json").exists());
    assert!(!path.join("artifacts").exists());
}

#[test]
fn cursor_rule_failure_stops_launch_and_discards_the_partial_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    fs::write(
        dir.path().join(".config/rex-agents/config.toml"),
        "executable = 'agent'",
    )
    .unwrap();
    symlink("/usr/bin/true", dir.path().join("agent")).unwrap();
    let out = command(&["session", "new", "Check startup", "--json"])
        .env("FIXTURE_FAIL_SAVE", "1")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["error"]["code"], "launcher");
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Cursor")
    );
    let sessions = dir.path().join(".local/state/rex-agents/sessions");
    let session = fs::read_dir(sessions)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(session.join("session.lock").exists());
    assert_eq!(fs::read_dir(session).unwrap().count(), 1);
}

#[test]
fn non_utf8_state_base_returns_json_before_writing() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    let invalid = dir.path().join(OsStr::from_bytes(b"state-\xff"));
    let out = command(&["session", "new", "Share evidence", "--json"])
        .env("XDG_STATE_HOME", &invalid)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["error"]["code"], "state");
    assert!(out.stderr.is_empty());
    assert!(!invalid.exists());
}

#[test]
fn durable_history_survives_concurrent_commands_and_refuses_resets() {
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    let new = ["session", "new", "Synthetic state contract"];
    let out = command(&new).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let context = command(&["context", "--json"]).output().unwrap();
    let team: Value = serde_json::from_slice(&context.stdout).unwrap();
    assert_eq!(team["data"]["role"], "coordinator");
    assert_eq!(team["data"]["assignment"], new[2]);
    let guidance = team["data"]["guidance"].as_str().unwrap();
    for essential in [
        "coordinator",
        "harness rules",
        "Wait for the user",
        "before investigating, editing or delegating",
        "rex-agents context --json",
        "data.goal",
        "rex-agents spawn",
        "rex-agents status",
        "rex-agents wait --progress --after",
        "rex-agents send",
        "rex-agents done",
    ] {
        assert!(guidance.contains(essential), "missing {essential}");
    }
    assert!(!guidance.contains("rex-agents skill"));
    assert!(!guidance.contains("rex-agents init"));
    let state_path = PathBuf::from(team["data"]["state_path"].as_str().unwrap());
    assert!(state_path.starts_with(dir.path().join(".local/state/rex-agents")));
    // Existing format-1 coordinators have no recorded launcher PID.
    let mut legacy: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    legacy["members"]["coordinator"]["launch"] = json!("adopted");
    legacy["members"]["coordinator"]["executor_pid"] = Value::Null;
    fs::write(&state_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    for args in [vec!["report", ""], vec!["send", "unknown", "test"]] {
        let out = command(&args).arg("--json").output().unwrap();
        assert_eq!(out.status.code(), Some(2));
        let error: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(error["error"]["code"], "usage");
        assert!(out.stderr.is_empty());
    }
    let mut children = vec![];
    for i in 0..12 {
        children.push(
            command(&["send", "coordinator", &format!("evidence {i} 'λ'")])
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
    }
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    let state: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    assert_eq!(state["last_event_id"], 13);
    let events = state["events"].as_array().unwrap();
    assert_eq!(events.len(), 13);
    for (i, event) in events.iter().enumerate() {
        assert_eq!(event["id"], i + 1);
    }
    for i in 0..12 {
        assert_eq!(
            events
                .iter()
                .filter(|e| e["text"] == format!("evidence {i} 'λ'"))
                .count(),
            1
        );
    }
    assert_eq!(
        fs::metadata(&state_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(state_path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    let replay = command(&["wait", "--after", "1", "--for", "0s"])
        .output()
        .unwrap();
    let event: Value = serde_json::from_slice(&replay.stdout).unwrap();
    assert_eq!(event["data"]["event"]["id"], 2);
    for flags in [vec!["--follow"], vec!["-follow", "-json"]] {
        let stream = command(&["wait", "--after", "11", "--for", "0s"])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(stream.status.code(), Some(5));
        let stdout = String::from_utf8(stream.stdout).unwrap();
        let records: Vec<Value> = stdout
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0]["data"]["event"]["id"], 12);
        assert_eq!(records[1]["data"]["event"]["id"], 13);
        assert_eq!(records[2]["error"]["code"], "timeout");
        assert_eq!(records[2]["after"], 13);
    }
    assert_eq!(
        state["members"]["coordinator"],
        legacy["members"]["coordinator"]
    );
    for bad in [
        b"{broken".as_slice(),
        b"{\"format_version\":99}".as_slice(),
        b"{}".as_slice(),
    ] {
        fs::write(&state_path, bad).unwrap();
        for args in [&new[..], &["send", "coordinator", "keep state"]] {
            let out = command(args).output().unwrap();
            assert_eq!(out.status.code(), Some(1));
        }
        assert_eq!(fs::read(&state_path).unwrap(), bad);
    }
}
