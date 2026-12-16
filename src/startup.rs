pub const COORDINATOR: &str = include_str!("../startup/coordinator.md");
pub const WORKER: &str = include_str!("../startup/worker.md");

pub fn coordinator_args(program: &str, goal: &str) -> Vec<String> {
    let opening = format!(
        "Session goal (background only):\n{goal}\n\nBriefly acknowledge the goal and ask how the user wants to approach it. Wait for their reply without using tools."
    );
    arguments(program, COORDINATOR, opening)
}

pub fn worker_args(program: &str, task: &str) -> Vec<String> {
    arguments(program, WORKER, format!("Task:\n{task}"))
}

fn arguments(program: &str, brief: &str, prompt: String) -> Vec<String> {
    match program {
        "claude" => vec!["--append-system-prompt".into(), brief.into(), prompt],
        "agent" | "cursor-agent" | "codex" => vec![format!("{brief}\n{prompt}")],
        "opencode" => vec!["--prompt".into(), format!("{brief}\n{prompt}")],
        _ => Vec::new(),
    }
}
