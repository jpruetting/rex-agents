use crate::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env,
    fs::{File, OpenOptions},
    io::{self, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod detached;

#[derive(Clone, Debug, Deserialize)]
pub struct Identity {
    pub session_id: String,
    pub window_id: String,
    pub block_id: String,
    pub host_id: String,
    pub instance_id: String,
    pub endpoint: String,
    pub rex_version: String,
    pub api_revision: u64,
}

pub fn full_id(value: &str, kind: &str) -> Result<()> {
    let valid = value
        .strip_prefix(&format!("{kind}:"))
        .and_then(|id| {
            uuid::Uuid::parse_str(id)
                .ok()
                .map(|parsed| parsed.to_string() == id)
        })
        .unwrap_or(false);
    if !valid {
        return Err(Error::new(
            "identity",
            format!("Expected full canonical {kind} ID, got {value:?}"),
        ));
    }
    Ok(())
}

pub fn command() -> Command {
    command_at(env::var("REX_SERVER").ok().as_deref())
}

fn command_at(endpoint: Option<&str>) -> Command {
    let mut cmd = Command::new("rex");
    // Pin an explicit endpoint. REX_SERVER alone can fall back to another server.
    if let Some(server) = endpoint {
        cmd.args(["-S", server]);
    }
    cmd.args(["--autostart=false", "--timeout", "3s"]);
    cmd
}

pub fn launcher(endpoint: &str, binary: &Path) -> Result<Command> {
    let path = env::var_os("PATH").unwrap_or_default();
    let paths = std::iter::once(binary.parent().expect("binary directory").to_owned())
        .chain(env::split_paths(&path));
    let mut cmd = command_at(Some(endpoint));
    cmd.env(
        "PATH",
        env::join_paths(paths).map_err(|e| Error::new("launcher", e.to_string()))?,
    );
    Ok(cmd)
}

pub fn output(args: &[&str]) -> Result<Output> {
    command().args(args).output().map_err(|e| {
        Error::new(
            "rex",
            format!("Cannot execute rex: {e}; install Rex 1.0.1 on PATH"),
        )
    })
}

pub fn json(args: &[&str]) -> Result<Value> {
    let out = output(args)?;
    if !out.status.success() {
        return Err(Error::new(
            "rex",
            format!(
                "rex {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|e| Error::new("rex_protocol", format!("Invalid Rex JSON: {e}")))
}

#[derive(Deserialize)]
pub struct Server {
    pub endpoint: String,
    pub instance_id: String,
}

pub fn server() -> Result<Server> {
    let who = json(&["whoami", "--json"])?;
    if who["principal"]["transport"] != "unix" {
        return Err(Error::new(
            "compatibility",
            "This version supports local Unix Rex servers only",
        ));
    }
    if who["rex_version"] != "1.0.1" || who["api_revision"] != 31 {
        return Err(Error::new(
            "compatibility",
            "Expected Rex server 1.0.1 / API revision 31; this version refuses untested protocols",
        ));
    }
    serde_json::from_value(who)
        .map_err(|_| Error::new("rex_protocol", "Missing Rex endpoint or server instance"))
}

pub fn identity() -> Result<Identity> {
    let block = env::var("REX_BLOCK").map_err(|_| {
        Error::new(
            "identity",
            "REX_BLOCK is missing; run in the agent's Rex main block",
        )
    })?;
    full_id(&block, "block")?;
    let server = server()?;
    // whoami loses context with explicit -S; a context-aware second call is safe only
    // after pinning the returned endpoint, with no server override.
    let located = Command::new("rex")
        .env("REX_SERVER", &server.endpoint)
        .args(["--autostart=false", "--timeout", "3s", "whoami", "--json"])
        .output()?;
    let located: Value = serde_json::from_slice(&located.stdout).map_err(|_| {
        Error::new(
            "identity",
            "Rex cannot locate this block; return to its original terminal",
        )
    })?;
    if located["instance_id"] != server.instance_id || located["block_id"] != block {
        return Err(Error::new(
            "identity",
            "Rex did not verify REX_BLOCK on the selected server; do not use a focused or partial ID",
        ));
    }
    let id: Identity = serde_json::from_value(located)
        .map_err(|_| Error::new("identity", "Missing Rex session/window/block identity"))?;
    full_id(&id.session_id, "session")?;
    full_id(&id.window_id, "window")?;
    let session = json(&["session", "inspect", &id.session_id, "--json"])?;
    if !member_of(&session, &id.window_id, &id.block_id) {
        return Err(Error::new(
            "identity",
            "Main block is missing or moved; return to the registered Rex window",
        ));
    }
    Ok(id)
}

pub fn member_of(session: &Value, window: &str, block: &str) -> bool {
    session["windows"].as_array().is_some_and(|windows| {
        windows.iter().any(|w| {
            w["window_id"] == window
                && w["layers"].as_array().is_some_and(|layers| {
                    layers.iter().any(|l| {
                        l["blocks"]
                            .as_array()
                            .is_some_and(|blocks| blocks.iter().any(|b| b["block_id"] == block))
                    })
                })
        })
    })
}

pub fn find_executable(program: &str, paths: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let executable = |path: &PathBuf| {
        path.is_file()
            && CString::new(path.as_os_str().as_bytes()).is_ok_and(|name| {
                // SAFETY: name is a live C string. Ask the OS about this user's access.
                unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
            })
    };
    if program.contains('/') {
        Some(PathBuf::from(program)).filter(executable)
    } else {
        paths.map(|p| p.join(program)).find(executable)
    }
}

pub fn executable(program: &str) -> Result<PathBuf> {
    let path = find_executable(
        program,
        env::split_paths(&env::var_os("PATH").unwrap_or_default()),
    )
    .ok_or_else(|| {
        Error::new(
            "launcher",
            format!("Executable {program:?} not found; install it or use -- COMMAND ..."),
        )
    })?;
    // Preserve the executable's basename: symlinks can select a multicall applet.
    std::path::absolute(path).map_err(Into::into)
}

pub enum StatusTerminal {
    Controlling(File),
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    Detached(detached::Terminal),
}

fn foreground_pid(id: &Identity) -> std::result::Result<i32, String> {
    let process = json(&["block", "call", "-b", &id.block_id, "process"]).map_err(|e| {
        format!(
            "Cannot verify the owning terminal: {}; durable report retained",
            e.message
        )
    })?;
    process["foreground"]["pid"]
        .as_i64()
        .and_then(|pid| i32::try_from(pid).ok())
        .filter(|pid| *pid > 0)
        .ok_or_else(|| "No foreground process evidence; durable report retained".into())
}

// Resolve before taking the state lock. Only a missing controlling terminal
// permits discovery, never a permission error or a failed ownership check.
pub fn status_terminal(id: &Identity) -> std::result::Result<StatusTerminal, String> {
    let tty = match OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
        .open("/dev/tty")
    {
        Ok(tty) => tty,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Err(e) if e.raw_os_error() == Some(libc::ENXIO) => {
            return detached::open(id).map(StatusTerminal::Detached).ok_or_else(|| {
                "No controlling terminal or verified foreground ancestor; durable report retained".into()
            });
        }
        Err(e) => {
            return Err(format!(
                "Cannot open controlling terminal: {e}; durable report retained"
            ));
        }
    };
    let pid = foreground_pid(id)?;
    // SAFETY: both calls only query process/terminal IDs; tty owns a live FD.
    let (terminal_group, process_group) =
        unsafe { (libc::tcgetpgrp(tty.as_raw_fd()), libc::getpgid(pid)) };
    if terminal_group <= 0 || process_group <= 0 || terminal_group != process_group {
        return Err(
            "Controlling terminal does not match this Rex main block; durable report retained"
                .into(),
        );
    }
    Ok(StatusTerminal::Controlling(tty))
}

// Called after the durable save, under its lock. Bounded writes keep
// concurrent CLI reports ordered without holding the lock across Rex requests.
pub fn report_status(
    terminal: &mut std::result::Result<StatusTerminal, String>,
    attempt: &str,
    name: &str,
    state: &str,
    text: &str,
) -> Value {
    let result = (|| {
        let tty = match terminal.as_mut().map_err(|e| e.clone())? {
            StatusTerminal::Controlling(tty) => tty,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            StatusTerminal::Detached(terminal) => terminal
                .recheck()
                .ok_or("Foreground ancestry changed before delivery; durable report retained")?,
        };
        let attempt = uuid::Uuid::parse_str(attempt)
            .map_err(|_| "Invalid assignment ID; durable report retained".to_string())?;
        // Records replace completely. Own a separate ID, never the provider's
        // root record, and repeat app/title on every update. Never clear root.
        let record_id = format!("rex-agents/{}", attempt.simple());
        let mut message = String::new();
        for c in text.chars() {
            let c = if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            };
            if message.len() + c.len_utf8() > 2048 {
                break;
            }
            message.push(c);
        }
        let sequence = format!(
            "\x1b]7501;state={state}:id={record_id}:app=rex-agents:title={}:msg={}\x1b\\",
            STANDARD.encode(name),
            STANDARD.encode(message),
        );
        // O_NONBLOCK prevents backpressure waits, not job-control suspension.
        // POSIX permits a background terminal write when SIGTTOU is blocked.
        // SAFETY: initialize both signal sets and restore this thread's mask
        // immediately after writing. No other operation can return in between.
        let (written, restored) = unsafe {
            let mut blocked: libc::sigset_t = std::mem::zeroed();
            let mut previous: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut blocked);
            libc::sigaddset(&mut blocked, libc::SIGTTOU);
            let error = libc::pthread_sigmask(libc::SIG_BLOCK, &blocked, &mut previous);
            if error != 0 {
                return Err(format!(
                    "Cannot protect terminal write: {}; durable report retained",
                    std::io::Error::from_raw_os_error(error)
                ));
            }
            let written = (|| -> io::Result<()> {
                let deadline = Instant::now() + Duration::from_millis(100);
                let mut remaining = sequence.as_bytes();
                while !remaining.is_empty() {
                    let budget = deadline.saturating_duration_since(Instant::now());
                    if budget.is_zero() {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "Terminal delivery exceeded 100ms",
                        ));
                    }
                    match tty.write(remaining) {
                        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                        Ok(n) => remaining = &remaining[n..],
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            let mut fd = libc::pollfd {
                                fd: tty.as_raw_fd(),
                                events: libc::POLLOUT,
                                revents: 0,
                            };
                            if libc::poll(&mut fd, 1, budget.as_millis().max(1) as i32) < 0 {
                                let error = io::Error::last_os_error();
                                if error.kind() != io::ErrorKind::Interrupted {
                                    return Err(error);
                                }
                            }
                        }
                        Err(e) => return Err(e),
                    }
                }
                Ok(())
            })();
            let restored =
                libc::pthread_sigmask(libc::SIG_SETMASK, &previous, std::ptr::null_mut());
            (written, restored)
        };
        if restored != 0 {
            return Err(
                "Could not restore signal mask after terminal delivery; durable report retained"
                    .into(),
            );
        }
        match written {
            Ok(()) => Ok(record_id),
            Err(e) => Err(format!(
                "Program Status write failed: {e}; durable report retained"
            )),
        }
    })();
    match result {
        Ok(record_id) => {
            json!({"status":"sent","record_id":record_id,"diagnostic":"Written to the verified terminal; inspect status for Rex's observed record"})
        }
        Err(diagnostic) => json!({"status":"unavailable","diagnostic":diagnostic}),
    }
}
