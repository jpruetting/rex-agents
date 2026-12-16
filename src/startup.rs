pub const COORDINATOR: &str = include_str!("../startup/coordinator.md");
pub const WORKER: &str = include_str!("../startup/worker.md");

// A fixed prefix keeps a task that starts with an option or slash command in the prompt.
pub fn arguments(program: &str, brief: &'static str, task: &str) -> Vec<String> {
    match program {
        "claude" => vec![
            "--append-system-prompt".into(),
            brief.into(),
            format!("Task:\n{task}"),
        ],
        "agent" | "cursor-agent" | "codex" => vec![format!("{brief}\nTask:\n{task}")],
        "opencode" => vec!["--prompt".into(), format!("{brief}\nTask:\n{task}")],
        _ => Vec::new(),
    }
}
