use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};
use tempfile::TempDir;

pub struct Role {
    pub name: &'static str,
    pub guidance: &'static str,
    opening: &'static str,
}

pub const COORDINATOR: Role = Role {
    name: "coordinator",
    guidance: include_str!("../startup/coordinator.md"),
    opening: "Let's discuss the session goal.",
};

pub const WORKER: Role = Role {
    name: "worker",
    guidance: include_str!("../startup/worker.md"),
    opening: "Start your assignment.",
};

impl Role {
    // Keep the guard until exec: errors drop the plugin, successful exec leaves it for Cursor.
    pub fn args(
        &self,
        program: &str,
        session_dir: &Path,
    ) -> io::Result<(Vec<String>, Option<TempDir>)> {
        let brief = self.guidance;
        let prompt = self.opening;
        let args = match program {
            "agent" | "cursor-agent" => {
                let plugin = self.cursor_plugin(session_dir).map_err(|e| {
                    io::Error::new(e.kind(), format!("Cannot prepare Cursor role rules: {e}"))
                })?;
                let path = plugin.path().display().to_string();
                return Ok((
                    vec!["--plugin-dir".into(), path, prompt.into()],
                    Some(plugin),
                ));
            }
            "claude" => vec!["--append-system-prompt".into(), brief.into(), prompt.into()],
            "codex" => vec![format!("{brief}\n{prompt}")],
            "opencode" => vec!["--prompt".into(), format!("{brief}\n{prompt}")],
            _ => Vec::new(),
        };
        Ok((args, None))
    }

    fn cursor_plugin(&self, session_dir: &Path) -> io::Result<TempDir> {
        // Cursor discovers other components in a plugin, so never reuse an existing directory.
        let dir = tempfile::Builder::new()
            .prefix("cursor-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(session_dir)?;
        let write = |folder: &str, file: &str, content: String| {
            let path = dir.path().join(folder);
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path.join(file))?
                .write_all(content.as_bytes())
        };
        write(
            ".cursor-plugin",
            "plugin.json",
            format!(r#"{{"name":"rex-agents-{}"}}"#, self.name),
        )?;
        write(
            "rules",
            "rex-agents.mdc",
            format!(
                "---\ndescription: Rex {} instructions\nalwaysApply: true\n---\n\n{}",
                self.name, self.guidance
            ),
        )?;
        Ok(dir)
    }
}
