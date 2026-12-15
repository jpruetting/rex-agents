use serde_json::Value;
use std::process::Command;

fn cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rex-agents"))
        .env_remove("REX_BLOCK")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn embedded_guide_works_without_rex_and_matches_binary() {
    let out = cli(&["skill", "show", "-json"]);
    assert!(out.status.success());
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["data"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(
        value["data"]["guide"]
            .as_str()
            .unwrap()
            .contains("Agents use the CLI. People use Rex")
    );
    assert!(!out.stdout.contains(&0x1b));
}

#[test]
fn missing_identity_and_usage_are_machine_readable() {
    for (args, code, error) in [
        (vec!["context", "--json"], 1, "identity"),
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
fn durable_history_survives_concurrent_commands_and_refuses_resets() {
    use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Stdio};
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("rex"), include_str!("fixtures/rex.sh")).unwrap();
    fs::set_permissions(dir.path().join("rex"), fs::Permissions::from_mode(0o700)).unwrap();
    let mut paths = vec![dir.path().to_path_buf()];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let path = std::env::join_paths(paths).unwrap();
    let command = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rex-agents"));
        cmd.current_dir(dir.path())
            .env("PATH", &path)
            .env("REX_SERVER", "/fixture.sock")
            .env("REX_BLOCK", "block:00000000-0000-0000-0000-000000000003")
            .env("HOME", dir.path())
            .env("XDG_STATE_HOME", "relative-is-ignored")
            .args(args);
        cmd
    };
    let init = command(&["init", "Synthetic state contract", "--json"])
        .output()
        .unwrap();
    assert!(init.status.success());
    let init: Value = serde_json::from_slice(&init.stdout).unwrap();
    let state_path = PathBuf::from(init["data"]["state_path"].as_str().unwrap());
    assert!(state_path.starts_with(dir.path().join(".local/state/rex-agents")));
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
        command(&["init", "Changed goal"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(1)
    );
    for bad in [
        b"{broken".as_slice(),
        b"{\"format_version\":99}".as_slice(),
        b"{}".as_slice(),
    ] {
        fs::write(&state_path, bad).unwrap();
        let out = command(&["init", "Synthetic state contract"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(fs::read(&state_path).unwrap(), bad);
    }
}
