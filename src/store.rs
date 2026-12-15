use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub const FORMAT: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Member {
    pub task: String,
    pub attempt: String,
    pub block_id: Option<String>,
    pub window_id: Option<String>,
    pub executor_pid: Option<u32>,
    pub server_instance: String,
    pub phase: String,
    pub latest: String,
    pub handoff: Option<String>,
    pub launch: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    pub from: String,
    pub to: String,
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub format_version: u32,
    pub session_id: String,
    pub host_id: String,
    pub project: PathBuf,
    pub goal: String,
    pub members: BTreeMap<String, Member>,
    pub events: Vec<Event>,
    pub last_event_id: u64,
}

impl State {
    pub fn event(&mut self, from: &str, to: &str, kind: &str, text: &str) -> Event {
        self.last_event_id += 1;
        let event = Event {
            id: self.last_event_id,
            from: from.into(),
            to: to.into(),
            kind: kind.into(),
            text: text.into(),
        };
        self.events.push(event.clone());
        event
    }

    pub fn caller(&self, block: &str, window: &str) -> Result<String> {
        let mut matches = self.members.iter().filter(|(_, m)| {
            m.block_id.as_deref() == Some(block) && m.window_id.as_deref() == Some(window)
        });
        let name = matches.next().map(|(name, _)| name.clone());
        if matches.next().is_some() {
            return Err(Error::new(
                "state",
                "Ambiguous registered identity; preserve state and inspect session.json",
            ));
        }
        name.ok_or_else(|| Error::new("identity", "This main block is not registered here; run init in the coordinator's original block, or context in a launched worker"))
    }
}

pub struct Store {
    pub path: PathBuf,
    _lock: File,
}

pub fn state_base() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from)
        && path.is_absolute()
    {
        return Ok(path);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| Error::new("state", "Set an absolute HOME or XDG_STATE_HOME"))?;
    Ok(home.join(".local/state"))
}

fn private_dir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_dir()
                || meta.file_type().is_symlink()
                || meta.permissions().mode() & 0o077 != 0
            {
                return Err(Error::new(
                    "state",
                    format!(
                        "{} must be a private directory (0700), not a symlink",
                        path.display()
                    ),
                ));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            match fs::DirBuilder::new().mode(0o700).create(path) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    return private_dir(path);
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

fn check_file(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 => Err(Error::new(
            "state",
            format!("{} must be a private regular file (0600)", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub fn valid_artifact_name(name: &str) -> bool {
    !name.trim().is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.contains(char::is_control)
}

pub fn list_artifacts(dir: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if let Ok(name) = entry.file_name().into_string()
            && valid_artifact_name(&name)
            && entry.file_type()?.is_file()
        {
            files.push(name);
        }
    }
    files.sort_unstable();
    Ok(files)
}

pub fn publish_artifact(dir: &Path, name: &str, file: tempfile::NamedTempFile) -> Result<PathBuf> {
    // The directory may have changed while reading stdin.
    private_dir(dir)?;
    let directory = File::open(dir)?;
    let path = dir.join(name);
    file.persist_noclobber(&path).map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            Error::new(
                "conflict",
                "Artifact already exists; choose a different name",
            )
        } else {
            e.error.into()
        }
    })?;
    directory.sync_all().map_err(|e| {
        Error::new(
            "artifact_sync",
            format!("Artifact published but directory sync failed: {e}. Check artifact ls before retrying"),
        )
    })?;
    Ok(path)
}

impl Store {
    pub fn open(session: &str) -> Result<Self> {
        crate::rex::full_id(session, "session")?;
        let base = state_base()?;
        if base.to_str().is_none() {
            return Err(Error::new(
                "state",
                "Set a UTF-8 state path via XDG_STATE_HOME or HOME",
            ));
        }
        fs::create_dir_all(&base)?;
        let mut dir = base;
        for part in ["rex-agents", "sessions", session] {
            dir.push(part);
            private_dir(&dir)?;
        }
        let lock_path = dir.join("session.lock");
        check_file(&lock_path)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(lock_path)?;
        lock.lock()?;
        let path = dir.join("session.json");
        check_file(&path)?;
        Ok(Self { path, _lock: lock })
    }

    pub fn artifacts_dir(&self) -> Result<PathBuf> {
        let dir = self.path.with_file_name("artifacts");
        private_dir(&dir)?;
        Ok(dir)
    }

    pub fn load(&self) -> Result<State> {
        let value: serde_json::Value =
            serde_json::from_slice(&fs::read(&self.path)?).map_err(|e| {
                Error::new(
                    "state",
                    format!(
                        "Unreadable state: {e}; preserve {} for recovery",
                        self.path.display()
                    ),
                )
            })?;
        if value["format_version"].as_u64() != Some(FORMAT.into()) {
            return Err(Error::new(
                "state_version",
                "Unsupported or prototype state format; preserve it and migrate explicitly, never reset it",
            ));
        }
        let state: State = serde_json::from_value(value)
            .map_err(|e| Error::new("state", format!("Invalid state: {e}")))?;
        if state.last_event_id != state.events.last().map_or(0, |e| e.id)
            || state.events.windows(2).any(|p| p[0].id >= p[1].id)
        {
            return Err(Error::new(
                "state",
                "Invalid event history; preserve state for recovery",
            ));
        }
        Ok(state)
    }

    pub fn save(&self, state: &State) -> Result<()> {
        let parent = self.path.parent().expect("state directory");
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut file, state)
            .map_err(|e| Error::new("state", e.to_string()))?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(&self.path)
            .map_err(|e| Error::new("state", e.to_string()))?;
        File::open(parent)?.sync_all()?;
        Ok(())
    }
}
