#![cfg(unix)]

mod rex;
mod store;

use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, IsTerminal, Write},
    os::unix::process::CommandExt,
    process::Command,
    time::{Duration, Instant},
};
use store::{Member, State, Store};

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
struct Error {
    code: &'static str,
    message: String,
}

impl Error {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::new("io", e.to_string())
    }
}

#[derive(Parser)]
#[command(
    version,
    about = "Coordinate local coding agents through Rex. Agents use this CLI; people use Rex.",
    after_help = "Start with: rex-agents skill show\nTeam commands require your registered Rex main block. This development version supports one goal per Rex session."
)]
struct Cli {
    /// Emit one JSON value, or JSON Lines with wait --follow.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Adopt this existing main block as coordinator. Never creates a session.
    #[command(
        long_about = "Adopt this existing main block as coordinator. Never creates a session.\n\nRepeating the same goal in the same main block is safe. One goal per Rex session: completing a handoff does not reset the team."
    )]
    Init {
        /// Team objective and constraints; stored locally in plaintext.
        goal: String,
    },
    /// Show verified identity, assignment, state path and shared artifact directory.
    Context,
    /// Open an interactive worker in a named, unfocused window (coordinator only).
    #[command(
        after_help = "Choose exactly one launcher: --agent PROVIDER or -- COMMAND ...\nBuilt-in provider launchers are not yet verified with real accounts. Custom launchers must read rex-agents skill show and context --json.\nIf delivery is uncertain, inspect status before retrying; names are never reused.\n\nExamples:\n  rex-agents spawn server 'Measure latency; do not edit' --agent claude\n  rex-agents spawn server 'Measure latency; do not edit' -- ./worker"
    )]
    Spawn {
        /// Unique worker name: 1-48 ASCII letters, digits, - or _; not coordinator.
        name: String,
        /// Assignment, owned paths and constraints; stored in worker context.
        task: String,
        /// Installed interactive CLI: claude, codex, or cursor (agent).
        #[arg(long, conflicts_with = "command", required_unless_present = "command")]
        agent: Option<String>,
        #[arg(last = true, num_args = 1..)]
        command: Vec<String>,
    },
    /// Run a command in a visible unfocused split; retain output and child status.
    #[command(
        after_help = "Waits for a finite command in the team's recorded project directory. Output stays in Rex; the CLI returns the child's exit status. JSON kind=child_exit distinguishes a child exit 5 from a wait timeout.\nPass separate arguments after --. Shell syntax requires an explicit sh -c.\n\nExample:\n  rex-agents run --name tests --json -- cargo test"
    )]
    Run {
        /// Label for the evidence split, not a new worker name.
        #[arg(long, default_value = "command")]
        name: String,
        #[arg(last = true, required = true, num_args = 1..)]
        command: Vec<String>,
    },
    /// Show reports, handoffs, runtime evidence and the last durable event ID.
    Status,
    /// Share files with other agents in this Rex session.
    Artifact {
        #[command(subcommand)]
        command: Artifact,
    },
    /// Queue a durable addressed message. This never types into a terminal.
    Send { name: String, text: String },
    /// Report progress, a question, or terminal failure to the coordinator.
    #[command(
        after_help = "Reports are saved before best-effort OSC 7501 delivery to a verified controlling terminal. Detached tools retain the report and return a delivery diagnostic. A blocked report stays a native working/dependency wait, not a request for human attention; ask the person in the original chat.\n\nExamples:\n  rex-agents report 'Measuring receipt delivery'\n  rex-agents report 'Which dataset should I use?' --blocked"
    )]
    Report {
        text: String,
        /// Wait for an answer or dependency; an ordinary report resumes work.
        #[arg(long, conflicts_with = "failed")]
        blocked: bool,
        /// Mark this assignment terminally failed; it cannot resume.
        #[arg(long)]
        failed: bool,
    },
    /// Wait for addressed events without consuming them or cancelling workers.
    #[command(
        after_help = "Waits for team events, not process completion. Save the last handled event ID; --after 0 replays from the beginning. Ordinary waits omit progress and launch events. Exit 5 means timeout, never team success or cancellation. --follow includes progress and ends at the total deadline even after emitting events.\n\nExample (7 is a previously handled event ID):\n  rex-agents wait server --after 7 --progress --for 30s --json"
    )]
    Wait {
        /// Only return events from this sender; omission accepts all senders.
        name: Option<String>,
        /// Exclusive event cursor: only IDs greater than this value.
        #[arg(long, default_value_t = 0)]
        after: u64,
        /// Total wait limit: integer ms, s or m, from 0ms through 1440m.
        #[arg(long = "for", default_value = "5m", value_parser = duration)]
        timeout: Duration,
        /// Include progress and launch events normally omitted.
        #[arg(long)]
        progress: bool,
        /// Coordinator only. Flush JSON Lines until the total deadline.
        #[arg(long)]
        follow: bool,
    },
    /// Submit a final handoff. A submitted result is not independently verified.
    Done { summary: String },
    /// Print the version-matched guide, even outside Rex.
    Skill {
        #[command(subcommand)]
        command: Skill,
    },
    #[command(name = "__exec", hide = true)]
    Exec {
        name: String,
        attempt: String,
        session: String,
        #[arg(last = true, required = true, num_args = 1..)]
        command: Vec<String>,
    },
}

#[derive(Subcommand)]
enum Artifact {
    /// List the session's artifact directory and file names.
    #[command(visible_alias = "list")]
    Ls,
    /// Save stdin to a new file without replacing existing work.
    #[command(
        after_help = "Example:\n  rex-agents artifact new client-trace.json --json < trace.json"
    )]
    New {
        /// One visible filename, not a path. Choose a new name on conflict.
        name: String,
    },
}

#[derive(Subcommand)]
enum Skill {
    /// Print the guide shipped with this binary; no installation or Rex needed.
    Show,
}

fn duration(s: &str) -> std::result::Result<Duration, String> {
    let (digits, multiplier) = if let Some(s) = s.strip_suffix("ms") {
        (s, 1)
    } else if let Some(s) = s.strip_suffix('s') {
        (s, 1000)
    } else if let Some(s) = s.strip_suffix('m') {
        (s, 60_000)
    } else {
        return Err("Use an integer duration such as 0s, 250ms or 5m".into());
    };
    let millis = digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .filter(|n| *n <= 86_400_000)
        .ok_or("Duration must be between 0ms and 1440m")?;
    Ok(Duration::from_millis(millis))
}

fn emit(value: &Value, machine: bool) -> Result<()> {
    let mut out = io::stdout().lock();
    if machine {
        serde_json::to_writer(&mut out, value)
    } else {
        serde_json::to_writer_pretty(&mut out, value)
    }
    .map_err(|e| Error::new("output", e.to_string()))?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

fn main() {
    // Accept the brief's single-dash spellings without changing launcher argv.
    let mut trailing = false;
    let args: Vec<_> = std::env::args_os()
        .map(|arg| {
            if arg == "--" {
                trailing = true;
            }
            if !trailing && arg == "-json" {
                "--json".into()
            } else if !trailing && arg == "-follow" {
                "--follow".into()
            } else {
                arg
            }
        })
        .collect();
    let machine = args
        .iter()
        .take_while(|a| *a != "--")
        .any(|a| a == "--json");
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(e)
            if matches!(
                e.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) =>
        {
            e.exit()
        }
        Err(e) => {
            if machine {
                let _ = emit(
                    &json!({"schema_version":1,"ok":false,"error":{"code":"usage","message":e.to_string()}}),
                    true,
                );
            } else {
                eprint!("{e}");
            }
            std::process::exit(2);
        }
    };
    match execute(cli.command, cli.json) {
        Ok((value, code)) => {
            if let Some(value) = value
                && emit(&value, cli.json).is_err()
            {
                std::process::exit(1);
            }
            std::process::exit(code);
        }
        Err(e) => {
            let exit = if e.code == "usage" { 2 } else { 1 };
            if cli.json {
                let _ = emit(
                    &json!({"schema_version":1,"ok":false,"error":{"code":e.code,"message":e.message}}),
                    true,
                );
            } else {
                eprintln!("{}: {}", e.code, e.message);
            }
            std::process::exit(exit);
        }
    }
}

fn ok(data: Value) -> (Option<Value>, i32) {
    (Some(json!({"schema_version":1,"ok":true,"data":data})), 0)
}

fn load(id: &rex::Identity) -> Result<(Store, State, String)> {
    let store = Store::open(&id.session_id)?;
    let state = store.load()?;
    if state.session_id != id.session_id || state.host_id != id.host_id {
        return Err(Error::new(
            "identity",
            "Stored session or host differs; no state was changed",
        ));
    }
    let caller = state.caller(&id.block_id, &id.window_id)?;
    Ok((store, state, caller))
}

fn coordinator(caller: &str) -> Result<()> {
    if caller != "coordinator" {
        return Err(Error::new(
            "authority",
            "Only the registered coordinator may do this; nested delegation is not supported",
        ));
    }
    Ok(())
}

fn text(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.len() > 65_536 {
        return Err(Error::new(
            "usage",
            "Text must be nonempty and at most 65536 UTF-8 bytes",
        ));
    }
    Ok(())
}

fn verify_executor(id: &rex::Identity) -> Result<()> {
    let (store, state, caller) = load(id)?;
    drop(store);
    let member = &state.members[&caller];
    if let Some(pid) = member.executor_pid {
        let process = rex::json(&["block", "call", "-b", &id.block_id, "process"])?;
        if member.server_instance != id.instance_id
            || process["child"]["pid"].as_u64() != Some(pid.into())
        {
            return Err(Error::new(
                "executor_changed",
                "Cannot verify the original executor: it exited, changed, or process evidence is unavailable. Preserve the assignment and ask the coordinator to recover explicitly",
            ));
        }
    }
    Ok(())
}

fn execute(action: Action, machine: bool) -> Result<(Option<Value>, i32)> {
    if matches!(
        action,
        Action::Skill {
            command: Skill::Show
        }
    ) {
        let guide = include_str!("../guide.md");
        if machine {
            return Ok(ok(
                json!({"version":env!("CARGO_PKG_VERSION"),"guide":guide}),
            ));
        }
        println!("{guide}");
        return Ok((None, 0));
    }
    let id = rex::identity()?;
    let mut terminal = if matches!(action, Action::Report { .. } | Action::Done { .. }) {
        verify_executor(&id)?;
        rex::status_terminal(&id)
    } else {
        Err("No report requested".into())
    };
    match action {
        Action::Init { goal } => {
            text(&goal)?;
            let store = Store::open(&id.session_id)?;
            if store.path.try_exists()? {
                let state = store.load()?;
                if state.host_id != id.host_id
                    || state.session_id != id.session_id
                    || state.goal != goal
                    || state.caller(&id.block_id, &id.window_id)? != "coordinator"
                {
                    return Err(Error::new(
                        "conflict",
                        "Session already assigned; return to the original coordinator and goal. Reassignment is never implicit",
                    ));
                }
                return Ok(ok(
                    json!({"name":"coordinator","state_path":store.path,"reused":true}),
                ));
            }
            let mut state = State {
                format_version: store::FORMAT,
                session_id: id.session_id,
                host_id: id.host_id,
                project: std::env::current_dir()?,
                goal: goal.clone(),
                members: BTreeMap::new(),
                events: vec![],
                last_event_id: 0,
            };
            state.members.insert(
                "coordinator".into(),
                Member {
                    task: goal.clone(),
                    attempt: uuid::Uuid::new_v4().to_string(),
                    block_id: Some(id.block_id),
                    window_id: Some(id.window_id),
                    executor_pid: None,
                    server_instance: id.instance_id,
                    phase: "working".into(),
                    latest: String::new(),
                    handoff: None,
                    launch: "adopted".into(),
                },
            );
            state.event("coordinator", "coordinator", "init", &goal);
            store.save(&state)?;
            Ok(ok(
                json!({"name":"coordinator","state_path":store.path,"reused":false}),
            ))
        }
        Action::Exec {
            name,
            attempt,
            session,
            command,
        } => {
            if id.session_id != session {
                return Err(Error::new(
                    "identity",
                    "Launch session changed; refusing registration",
                ));
            }
            let store = Store::open(&session)?;
            let mut state = store.load()?;
            if state.host_id != id.host_id {
                return Err(Error::new("identity", "Launch host changed"));
            }
            if state
                .members
                .values()
                .any(|m| m.block_id.as_deref() == Some(&id.block_id))
            {
                return Err(Error::new(
                    "identity",
                    "Block is already registered; refusing to repurpose it",
                ));
            }
            let worker = state
                .members
                .get_mut(&name)
                .filter(|m| m.attempt == attempt && m.phase == "starting")
                .ok_or_else(|| {
                    Error::new(
                        "conflict",
                        "Launch reservation is missing or superseded; do not retry automatically",
                    )
                })?;
            worker.block_id = Some(id.block_id.clone());
            worker.window_id = Some(id.window_id.clone());
            worker.executor_pid = Some(std::process::id());
            worker.server_instance = id.instance_id.clone();
            worker.phase = "working".into();
            worker.launch = "registered".into();
            state.event(
                &name,
                "coordinator",
                "started",
                "Interactive executor registered",
            );
            store.save(&state)?;
            drop(store);
            let err = Command::new(&command[0]).args(&command[1..]).exec();
            let (store, mut state, _) = load(&id)?;
            state.members.get_mut(&name).expect("registered").phase = "failed".into();
            state.event(
                &name,
                "coordinator",
                "failed",
                "Executor could not start; inspect retained window",
            );
            store.save(&state)?;
            Err(Error::new(
                "launcher",
                format!("Executor could not start: {err}"),
            ))
        }
        Action::Spawn {
            name,
            task,
            agent,
            mut command,
        } => {
            if name == "coordinator"
                || name.is_empty()
                || name.len() > 48
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
            {
                return Err(Error::new(
                    "usage",
                    "Worker name must contain 1–48 ASCII letters, digits, - or _ and cannot be coordinator",
                ));
            }
            text(&task)?;
            if let Some(agent) = agent {
                command = vec![
                    match agent.as_str() {
                        "claude" => "claude",
                        "codex" => "codex",
                        "cursor" => "agent",
                        _ => {
                            return Err(Error::new(
                                "usage",
                                "Use --agent claude|codex|cursor or -- COMMAND ...",
                            ));
                        }
                    }
                    .into(),
                ];
                command.push("Read `rex-agents skill show` and `rex-agents context --json`. Carry out the assignment in context, follow its constraints, report meaningful progress, and finish with an evidence-backed handoff through rex-agents. Do not delegate to other agents.".into());
            }
            let program = rex::executable(&command[0])?;
            command[0] = program.to_string_lossy().into_owned();
            let binary = std::env::current_exe()?;
            let binary_path = binary
                .to_str()
                .ok_or_else(|| Error::new("launcher", "Binary path is not UTF-8"))?;
            let mut paths = vec![binary.parent().expect("binary directory").to_path_buf()];
            paths.extend(std::env::split_paths(
                &std::env::var_os("PATH").unwrap_or_default(),
            ));
            let launch_path =
                std::env::join_paths(paths).map_err(|e| Error::new("launcher", e.to_string()))?;
            let (store, mut state, caller) = load(&id)?;
            coordinator(&caller)?;
            if state.members.contains_key(&name) {
                return Err(Error::new(
                    "conflict",
                    "Name already reserved; inspect status and its window before choosing a new assignment name. Never retry an uncertain launch",
                ));
            }
            if !state.project.is_dir() {
                return Err(Error::new(
                    "launcher",
                    "Project directory is missing; restore it before launching",
                ));
            }
            let attempt = uuid::Uuid::new_v4().to_string();
            let project = state.project.clone();
            state.members.insert(
                name.clone(),
                Member {
                    task: task.clone(),
                    attempt: attempt.clone(),
                    block_id: None,
                    window_id: None,
                    executor_pid: None,
                    server_instance: id.instance_id.clone(),
                    phase: "starting".into(),
                    latest: String::new(),
                    handoff: None,
                    launch: "reserved".into(),
                },
            );
            state.event(
                "coordinator",
                "coordinator",
                "reserved",
                &format!("Reserved {name}"),
            );
            store.save(&state)?;
            drop(store);
            // No lock spans a Rex operation. The child claims this attempt before exec,
            // so even an instant provider's first context sees its registration.
            let mut launch = rex::command();
            launch.env("PATH", launch_path);
            launch
                .args([
                    "window",
                    "new",
                    "-s",
                    &id.session_id,
                    &name,
                    "--focus=false",
                    "--keep-open",
                    "--shell=none",
                    "--json",
                    "--cwd",
                ])
                .arg(project)
                .args([
                    "--env",
                    "PATH",
                    "--env",
                    "HOME",
                    "--env",
                    "XDG_STATE_HOME",
                    "--env",
                    &format!("REX_SERVER={}", id.endpoint),
                    "--",
                    binary_path,
                    "__exec",
                    &name,
                    &attempt,
                    &id.session_id,
                    "--",
                ])
                .args(&command);
            let launched = launch.output();
            let (store, mut state, _) = load(&id)?;
            let worker = state
                .members
                .get_mut(&name)
                .filter(|m| m.attempt == attempt)
                .ok_or_else(|| {
                    Error::new(
                        "conflict",
                        "Launch attempt superseded; inspect retained windows",
                    )
                })?;
            let registered = worker.block_id.is_some();
            let creation = launched
                .as_ref()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok());
            if !registered {
                worker.launch = "uncertain".into();
                // IDs returned by Rex help diagnosis but do not authorize an agent.
                if let Some(created) = &creation {
                    worker.window_id = created["window_id"].as_str().map(str::to_owned);
                }
            }
            let launch_state = worker.launch.clone();
            store.save(&state)?;
            if creation.is_none() && !registered {
                return Err(Error::new(
                    "launch_uncertain",
                    format!(
                        "Launch of {name} may have reached Rex. Reservation retained; inspect status and the named window before any retry"
                    ),
                ));
            }
            Ok(ok(
                json!({"name":name,"attempt":attempt,"launch":launch_state,"creation":creation}),
            ))
        }
        Action::Run { name, mut command } => {
            text(&name)?;
            command[0] = rex::executable(&command[0])?.to_string_lossy().into_owned();
            let (store, state, _) = load(&id)?;
            let project = state.project.clone();
            drop(store);
            let out = rex::command()
                .args([
                    "split",
                    "-s",
                    &id.session_id,
                    "-b",
                    &id.block_id,
                    "--label",
                    &name,
                    "--focus=false",
                    "--keep-open",
                    "--shell=none",
                    "--json",
                    "--wait",
                    "--cwd",
                ])
                .arg(project)
                .args(["--env", "PATH"])
                .arg("--")
                .args(command)
                .output()?;
            let creation: Value = serde_json::from_slice(&out.stdout).map_err(|_| {
                Error::new(
                    "run_uncertain",
                    "No split creation receipt; inspect Rex before retrying this command",
                )
            })?;
            let block = creation["block_ids"][0].as_str().ok_or_else(|| {
                Error::new("rex_protocol", "Split receipt is missing its block ID")
            })?;
            rex::full_id(block, "block")?;
            let process = rex::json(&["block", "call", "-b", block, "process"])?;
            let exit = process["last_exit"]["exit_code"].as_i64().ok_or_else(|| Error::new("run_uncertain", "Split exists but exit evidence is unavailable; do not assume it stopped or rerun blindly"))?;
            let code = if (0..=255).contains(&exit) {
                exit as i32
            } else {
                1
            };
            Ok((
                Some(
                    json!({"schema_version":1,"ok":true,"data":{"kind":"child_exit","child_exit_code":exit,"creation":creation}}),
                ),
                code,
            ))
        }
        Action::Wait {
            name,
            after,
            timeout,
            progress,
            follow,
        } => {
            let (store, state, caller) = load(&id)?;
            if let Some(name) = &name
                && !state.members.contains_key(name)
            {
                return Err(Error::new("usage", "Unknown event sender"));
            }
            if follow {
                coordinator(&caller)?;
            }
            drop(store);
            let start = Instant::now();
            let mut cursor = after;
            loop {
                let (store, state, current) = load(&id)?;
                if current != caller {
                    return Err(Error::new(
                        "identity",
                        "Caller registration changed while waiting",
                    ));
                }
                let events: Vec<_> = state
                    .events
                    .iter()
                    .filter(|e| {
                        e.id > cursor
                            && e.to == caller
                            && name.as_ref().is_none_or(|n| *n == e.from)
                            && (progress
                                || follow
                                || !matches!(
                                    e.kind.as_str(),
                                    "progress" | "started" | "reserved" | "init"
                                ))
                    })
                    .cloned()
                    .collect();
                drop(store);
                for event in events {
                    cursor = event.id;
                    let value = json!({"schema_version":1,"ok":true,"data":{"event":event}});
                    if follow {
                        emit(&value, true)?;
                    } else {
                        return Ok((Some(value), 0));
                    }
                }
                if start.elapsed() >= timeout {
                    let value = json!({"schema_version":1,"ok":false,"error":{"code":"timeout","message":"Wait ended; workers were not cancelled"},"after":cursor});
                    if follow {
                        emit(&value, true)?;
                        return Ok((None, 5));
                    }
                    return Ok((Some(value), 5));
                }
                std::thread::sleep(
                    Duration::from_millis(250).min(timeout.saturating_sub(start.elapsed())),
                );
            }
        }
        Action::Context => {
            let (store, state, caller) = load(&id)?;
            Ok(ok(
                json!({"name":caller,"role":if caller == "coordinator" {"coordinator"} else {"worker"},"assignment":state.members[&caller].task,
                "artifacts_dir":store.artifacts_dir()?,
                "goal":state.goal,"project":state.project,"state_path":store.path,"session_id":id.session_id,"window_id":id.window_id,"block_id":id.block_id,
                "rex_version":id.rex_version,"api_revision":id.api_revision,"endpoint":id.endpoint}),
            ))
        }
        Action::Artifact { command } => {
            let (store, _, _) = load(&id)?;
            let dir = store.artifacts_dir()?;
            drop(store);
            match command {
                Artifact::Ls => Ok(ok(
                    json!({"artifacts_dir":dir, "files":store::list_artifacts(&dir)?}),
                )),
                Artifact::New { name } => {
                    if !store::valid_artifact_name(&name) {
                        return Err(Error::new(
                            "usage",
                            "Use one nonblank filename without a leading dot, slashes or control characters",
                        ));
                    }
                    if io::stdin().is_terminal() {
                        return Err(Error::new(
                            "usage",
                            "Pipe or redirect the artifact contents into stdin, e.g. artifact new trace.json < trace.json",
                        ));
                    }
                    // Never hold the session lock while waiting for a producer.
                    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
                    io::copy(&mut io::stdin().lock(), &mut file)?;
                    file.as_file().sync_all()?;
                    if rex::identity()? != id {
                        return Err(Error::new(
                            "identity",
                            "Rex location changed while reading stdin; artifact not published",
                        ));
                    }
                    verify_executor(&id)?;
                    let path = store::publish_artifact(&dir, &name, file)?;
                    Ok(ok(json!({"path":path})))
                }
            }
        }
        Action::Status => {
            let (store, state, _) = load(&id)?;
            drop(store);
            let session = rex::json(&["session", "inspect", &id.session_id, "--json"]);
            let mut runtime = BTreeMap::new();
            for (name, member) in &state.members {
                let mut evidence = match (&session, &member.window_id, &member.block_id) {
                    (Ok(session), Some(window), Some(block))
                        if !rex::member_of(session, window, block) =>
                    {
                        json!({"activity":"missing_or_moved_main_block","outcome":"incomplete"})
                    }
                    (Ok(_), Some(_), Some(block)) => {
                        match rex::json(&["block", "call", "-b", block, "process"]) {
                            Ok(p) if !p["last_exit"].is_null() => {
                                json!({"activity":"exited","last_exit":p["last_exit"],"outcome":"incomplete"})
                            }
                            Ok(p)
                                if member.executor_pid.is_some()
                                    && (member.server_instance != id.instance_id
                                        || (p["child"]["pid"].is_u64()
                                            && p["child"]["pid"].as_u64()
                                                != member.executor_pid.map(u64::from))) =>
                            {
                                json!({"activity":"executor_changed","outcome":"incomplete","process":p["child"]})
                            }
                            Ok(p) if p["child"].is_object() => {
                                json!({"activity":"process_observed","process":p["child"],"outcome":"unverified"})
                            }
                            _ => json!({"activity":"unavailable","outcome":"unknown"}),
                        }
                    }
                    _ => json!({"activity":"unavailable","outcome":"unknown"}),
                };
                if let (Ok(session), Some(window), Some(block)) =
                    (&session, &member.window_id, &member.block_id)
                    && rex::member_of(session, window, block)
                {
                    evidence["program_status"] =
                        match rex::json(&["block", "call", "-b", block, "program_status"]) {
                            Ok(records) => {
                                json!({"status":"observed","records":records["records"]})
                            }
                            Err(e) => json!({"status":"unavailable","diagnostic":e.message}),
                        };
                }
                runtime.insert(name.clone(), evidence);
            }
            // Re-read reports after observations. Runtime evidence never mutates phases
            // and can therefore never overwrite a concurrent handoff.
            let (store, state, _) = load(&id)?;
            for (name, evidence) in &mut runtime {
                if state
                    .members
                    .get(name)
                    .is_some_and(|member| member.handoff.is_some())
                {
                    evidence["outcome"] = json!("submitted");
                }
            }
            Ok(ok(
                json!({"goal":state.goal,"project":state.project,"state_path":store.path,"members":state.members,"runtime":runtime,"last_event_id":state.last_event_id,
                "presentation":{"status":"limited","diagnostic":"OSC delivery requires a verified controlling terminal. Native records are observations, not outcomes; detached tools retain durable reports without native delivery"}}),
            ))
        }
        Action::Send {
            name,
            text: message,
        } => {
            text(&message)?;
            let (store, mut state, caller) = load(&id)?;
            if !state.members.contains_key(&name) {
                return Err(Error::new(
                    "usage",
                    "Unknown recipient; use status to list registered names",
                ));
            }
            let event = state.event(&caller, &name, "message", &message);
            store.save(&state)?;
            Ok(ok(json!({"event":event,"delivery":"queued","read":false})))
        }
        Action::Report {
            text: report,
            blocked,
            failed,
        } => {
            text(&report)?;
            let (store, mut state, caller) = load(&id)?;
            let member = state.members.get_mut(&caller).expect("caller");
            if member.handoff.is_some() || member.phase == "failed" {
                return Err(Error::new(
                    "conflict",
                    "Assignment is terminal; preserve its handoff and start a separately named assignment",
                ));
            }
            let kind = if failed {
                "failed"
            } else if blocked {
                "blocked"
            } else {
                "progress"
            };
            member.phase = if failed {
                "failed"
            } else if blocked {
                "blocked"
            } else {
                "working"
            }
            .into();
            member.latest = report.clone();
            let attempt = member.attempt.clone();
            let event = state.event(&caller, "coordinator", kind, &report);
            store.save(&state)?;
            let native_text = if blocked {
                format!("Waiting for coordinator/dependency: {report}")
            } else {
                report
            };
            let native = rex::report_status(
                &mut terminal,
                &attempt,
                &caller,
                if failed { "error" } else { "working" },
                &native_text,
            );
            Ok(ok(
                json!({"event":event,"presentation":"Durable report saved; see native_status for terminal delivery","native_status":native}),
            ))
        }
        Action::Done { summary } => {
            text(&summary)?;
            let (store, mut state, caller) = load(&id)?;
            let member = state.members.get_mut(&caller).expect("caller");
            if member.phase == "failed" {
                return Err(Error::new(
                    "conflict",
                    "Failed assignment cannot become successful; preserve failure and report it in the coordinator handoff",
                ));
            }
            if let Some(existing) = &member.handoff {
                if existing == &summary {
                    return Ok(ok(json!({"outcome":"submitted","reused":true})));
                }
                return Err(Error::new(
                    "conflict",
                    "A different final handoff already exists; it was not overwritten",
                ));
            }
            member.handoff = Some(summary.clone());
            member.latest = summary.clone();
            member.phase = "done".into();
            let attempt = member.attempt.clone();
            let event = state.event(&caller, "coordinator", "done", &summary);
            store.save(&state)?;
            let native = rex::report_status(&mut terminal, &attempt, &caller, "done", &summary);
            Ok(ok(
                json!({"event":event,"outcome":"submitted","verified":false,"native_status":native}),
            ))
        }
        Action::Skill { .. } => unreachable!(),
    }
}
