use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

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
        (vec!["artifact", "ls", "--json"], 1, "identity"),
        (vec!["artifact", "new", "notes", "--json"], 1, "identity"),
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

fn fixture(dir: &Path) -> impl Fn(&[&str]) -> Command + '_ {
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
            .env("XDG_STATE_HOME", "relative-is-ignored")
            .args(args);
        cmd
    }
}

#[test]
fn concurrent_artifact_writers_publish_one_complete_private_file() {
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    let init = command(&["init", "Share evidence"]).output().unwrap();
    let init: Value = serde_json::from_slice(&init.stdout).unwrap();
    let state = Path::new(init["data"]["state_path"].as_str().unwrap());
    let original = fs::read(state).unwrap();
    let context = command(&["context", "--json"]).output().unwrap();
    let context: Value = serde_json::from_slice(&context.stdout).unwrap();
    let root = Path::new(context["data"]["artifacts_dir"].as_str().unwrap());
    assert_eq!(root, state.with_file_name("artifacts"));
    assert_eq!(
        fs::metadata(root).unwrap().permissions().mode() & 0o777,
        0o700
    );

    let name = "trace λ.bin";
    let path = root.join(name);
    let mut writers = [b"\0first\xff".as_slice(), b"\xffsecond\0"].map(|bytes| {
        let mut child = command(&["artifact", "new", name, "--json"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.as_mut().unwrap().write_all(bytes).unwrap();
        (child, bytes)
    });
    // Wait for both writers to start staging before letting either see EOF.
    let deadline = Instant::now() + Duration::from_secs(5);
    while fs::read_dir(root).unwrap().count() < 2 {
        assert!(
            Instant::now() < deadline,
            "Writers could not stage concurrently"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut listing = command(&["artifact", "ls", "--json"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    while listing.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "Listing blocked on a writer");
        std::thread::sleep(Duration::from_millis(10));
    }
    let listing = listing.wait_with_output().unwrap();
    let list: Value = serde_json::from_slice(&listing.stdout).unwrap();
    assert_eq!(list["data"]["files"], json!([]));
    assert!(!path.exists());
    for (child, _) in &mut writers {
        drop(child.stdin.take());
    }
    let mut winner = None;
    for (child, bytes) in writers {
        let out = child.wait_with_output().unwrap();
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        if out.status.success() {
            assert!(winner.replace(bytes).is_none(), "Both writers succeeded");
            assert_eq!(result["data"]["path"], json!(path));
        } else {
            assert_eq!(out.status.code(), Some(1));
            assert_eq!(result["error"]["code"], "conflict");
        }
    }
    assert_eq!(
        fs::read(&path).unwrap(),
        winner.expect("No writer succeeded")
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(fs::read(state).unwrap(), original);
}

#[test]
fn artifacts_stay_in_the_private_session_directory() {
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    let call = |args: &[&str], code| {
        let out = command(args).arg("--json").output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let init = call(&["init", "Keep evidence private"], 0);
    let state = Path::new(init["data"]["state_path"].as_str().unwrap());
    let root = state.with_file_name("artifacts");
    let outside = dir.path().join("outside");
    for bad in [
        "",
        "  ",
        ".",
        "..",
        "../other",
        "sub/dir",
        "sub\\dir",
        "x/",
        ".hidden",
        "a\nb",
        outside.to_str().unwrap(),
    ] {
        assert_eq!(call(&["artifact", "new", bad], 2)["error"]["code"], "usage");
    }
    assert!(!outside.exists());
    call(&["artifact", "new", "z.txt"], 0);
    call(&["artifact", "new", "a.txt"], 0);
    symlink(&outside, root.join("link")).unwrap();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join(".partial"), "unfinished").unwrap();
    assert_eq!(
        call(&["artifact", "new", "link"], 1)["error"]["code"],
        "conflict"
    );
    assert!(!outside.exists());
    assert_eq!(
        call(&["artifact", "ls"], 0)["data"],
        json!({"artifacts_dir":root,"files":["a.txt", "z.txt"]})
    );

    fs::set_permissions(&root, fs::Permissions::from_mode(0o300)).unwrap();
    if fs::File::open(&root).is_err() {
        assert_eq!(
            call(&["artifact", "new", "unreadable"], 1)["error"]["code"],
            "io"
        );
        assert!(!root.join("unreadable").exists());
    }
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(call(&["artifact", "ls"], 1)["error"]["code"], "state");
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(&root, &outside).unwrap();
    symlink(&outside, &root).unwrap();
    assert_eq!(
        call(&["artifact", "new", "other"], 1)["error"]["code"],
        "state"
    );
    assert!(!outside.join("other").exists());
}

#[test]
fn non_utf8_state_base_returns_json_before_writing() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let dir = tempfile::tempdir().unwrap();
    let command = fixture(dir.path());
    let invalid = dir.path().join(OsStr::from_bytes(b"state-\xff"));
    let out = command(&["init", "Share evidence", "--json"])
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
