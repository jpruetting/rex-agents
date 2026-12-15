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

pub enum OpenMode {
    Init,
    Read,
    Update,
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

fn missing(path: &Path) -> Error {
    Error::new(
        "state",
        format!(
            "{} is missing; ask the original coordinator to run rex-agents init with the same goal",
            path.display()
        ),
    )
}

fn check_dir(path: &Path) -> Result<fs::Metadata> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 => Err(Error::new(
            "state",
            format!(
                "{} must be a private directory (0700), not a symlink",
                path.display()
            ),
        )),
        Ok(meta) => Ok(meta),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(missing(path)),
        Err(e) => Err(e.into()),
    }
}

fn create_dir_if_missing(path: &Path) -> Result<bool> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn check_file(path: &Path, allow_missing: bool) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 => Err(Error::new(
            "state",
            format!("{} must be a private regular file (0600)", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && allow_missing => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(missing(path)),
        Err(e) => Err(e.into()),
    }
}

impl Store {
    pub fn open(session: &str, mode: OpenMode) -> Result<Self> {
        crate::rex::full_id(session, "session")?;
        let base = state_base()?;
        if base.to_str().is_none() {
            return Err(Error::new(
                "state",
                "Set a UTF-8 state path via XDG_STATE_HOME or HOME",
            ));
        }
        let init = matches!(mode, OpenMode::Init);
        if init {
            fs::create_dir_all(&base)?;
        }
        let mut dir = base;
        for part in ["rex-agents", "sessions", session] {
            dir.push(part);
            if init {
                create_dir_if_missing(&dir)?;
            }
            check_dir(&dir)?;
        }
        let lock_path = dir.join("session.lock");
        check_file(&lock_path, init)?;
        let read_only = matches!(mode, OpenMode::Read);
        let lock = OpenOptions::new()
            .read(true)
            .write(!read_only)
            .create(init)
            .truncate(false)
            .mode(0o600)
            .open(lock_path)?;
        if read_only {
            lock.lock_shared()?;
        } else {
            lock.lock()?;
        }
        let path = dir.join("session.json");
        check_file(&path, init)?;
        Ok(Self { path, _lock: lock })
    }

    pub fn initialize(&self, new_state: Option<&State>) -> Result<PathBuf> {
        let dir = self.path.with_file_name("artifacts");
        let created = create_dir_if_missing(&dir)?;
        let result = self.artifacts_dir().and_then(|dir| {
            if let Some(state) = new_state {
                self.save(state)?;
            }
            Ok(dir)
        });
        if created && result.is_err() {
            // Roll back only the empty directory we just created, never evidence.
            let _ = fs::remove_dir(&dir);
        }
        result
    }

    pub fn artifacts_dir(&self) -> Result<PathBuf> {
        let dir = self.path.with_file_name("artifacts");
        if check_dir(&dir)?.permissions().mode() & 0o700 != 0o700 {
            return Err(Error::new(
                "state",
                format!(
                    "{} requires owner access (0700); check permissions and umask",
                    dir.display()
                ),
            ));
        }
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
