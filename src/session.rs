use crate::{
    Error, Result, rex, startup,
    store::{self, Member, OpenMode, State, Store},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env,
    ffi::CString,
    fs,
    io::{self, BufReader, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt,
        net::{SocketAddr, UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    executable: String,
    args: Option<Vec<String>>,
}

fn config() -> Result<(Config, String)> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .ok_or_else(|| Error::new("config", "Set an absolute HOME or XDG_CONFIG_HOME"))?;
    let path = base.join("rex-agents/config.toml");
    let file = path.display();
    let source = fs::read_to_string(&path).map_err(|e| {
        Error::new(
            "config",
            format!("Cannot read {file}: {e}. Set executable = \"agent\" there for Cursor"),
        )
    })?;
    let config: Config = toml::from_str(&source)
        .map_err(|e| Error::new("config", format!("Invalid {file}: {}", e.message())))?;
    let name = &config.executable;
    if name.trim().is_empty()
        || name.contains('\0')
        || (name.contains('/') && !Path::new(name).is_absolute())
    {
        return Err(Error::new(
            "config",
            format!("{file}: executable must be a name on PATH or an absolute path"),
        ));
    }
    if config.args.iter().flatten().any(|s| s.contains('\0')) {
        return Err(Error::new(
            "config",
            format!("{file}: args cannot contain NUL bytes"),
        ));
    }
    // Never resolve a configured name against the checkout via '.' or an empty PATH entry.
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs = env::split_paths(&path).filter(|dir| dir.is_absolute());
    let program = rex::find_executable(name, dirs).ok_or_else(|| {
        Error::new(
            "launcher",
            format!("{file}: {name:?} not found or not executable; install it on PATH or set an absolute executable path"),
        )
    })?;
    let program = program
        .into_os_string()
        .into_string()
        .map_err(|_| Error::new("launcher", "Executable path must be UTF-8"))?;
    Ok((config, program))
}

#[derive(Serialize, Deserialize)]
pub struct Receipt {
    pub session_id: String,
    window_id: String,
    block_id: String,
}

#[derive(Serialize, Deserialize)]
struct Launch {
    receipt: Receipt,
    instance_id: String,
    project: PathBuf,
    goal: String,
    config: Config,
    program: String,
}

pub const COORDINATOR_TAB: &str = "Coordinator";
const TIMEOUT: Duration = Duration::from_secs(10);

fn session_label(goal: &str) -> String {
    const MAX_CHARS: usize = 40;
    let clean = goal
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|s| !s.is_empty())
        .skip_while(|word| {
            !word.chars().any(char::is_alphanumeric)
                || word
                    .strip_suffix(['.', ')'])
                    .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut title = clean.as_str();
    for prefix in [
        "i would like you to ",
        "i would like to ",
        "i'd like to ",
        "i’d like to ",
        "i want you to ",
        "i want to ",
        "we need to ",
        "could you ",
        "can you ",
        "please ",
        "help me ",
        "work on ",
    ] {
        if title
            .get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        {
            title = &title[prefix.len()..];
        }
    }
    // Rex parses a leading hyphen as an option, even in a single argv element.
    let title = title.trim_start_matches(['-', ' ']);
    let mut words = Vec::new();
    let mut length = 0;
    for word in title.split_whitespace() {
        let text = word.trim_end_matches(['.', '?', '!', ';', '。', '？', '！']);
        if text.is_empty() {
            break;
        }
        length += text.chars().count();
        // Keep some of a long identifier rather than naming the session just "Fix".
        if words.len() == 6 || (words.len() >= 2 && length > MAX_CHARS) {
            if matches!(
                words.last(),
                Some(&("and" | "or" | "the" | "with" | "for" | "in" | "on" | "to"))
            ) {
                words.pop();
            }
            break;
        }
        words.push(text);
        length += 1;
        if text != word {
            break;
        }
    }
    if words.is_empty() {
        return "Agent session".into();
    }
    words.join(" ").chars().take(MAX_CHARS).collect()
}

// `rex new` can return before its terminal runs. A one-use connection between our
// two processes keeps argv out of Rex's saved command and reports setup errors.
pub fn new(goal: String) -> Result<Receipt> {
    let (config, program) = config()?;
    let project = env::current_dir()?;
    let binary = env::current_exe()?;
    store::state_base()?;
    if project.to_str().is_none() || binary.to_str().is_none() {
        return Err(Error::new(
            "launcher",
            "Rex requires UTF-8 project and binary paths",
        ));
    }
    let server = rex::server()?;
    let mut temp = tempfile::Builder::new();
    temp.permissions(fs::Permissions::from_mode(0o700));
    let mut dir = temp.tempdir()?;
    // A valid TMPDIR can exceed the platform's Unix socket pathname limit.
    if SocketAddr::from_pathname(dir.path().join("start")).is_err() {
        dir = temp.tempdir_in("/tmp")?;
    }
    let socket = dir.path().join("start");
    let listener = UnixListener::bind(&socket)?;
    listener.set_nonblocking(true)?;
    let mut cmd = rex::launcher(&server.endpoint, &binary)?;
    cmd.args(["new", "--json", "--keep-open", "--shell=none", "--cwd"])
        .arg(&project)
        .args(["--window", COORDINATOR_TAB])
        .arg(session_label(&goal));
    for key in ["PATH", "HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME"] {
        cmd.args(["--env", key]);
    }
    let out = cmd
        .arg("--env")
        .arg(format!("REX_SERVER={}", server.endpoint))
        .arg("--")
        .arg(binary)
        .arg("__coordinator")
        .arg(socket)
        .output()?;
    let uncertain = || {
        let diagnostic: String = String::from_utf8_lossy(&out.stderr)
            .trim()
            .chars()
            .take(512)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        Error::new(
            "launch_uncertain",
            format!(
                "No usable `rex new` receipt ({}). No coordinator was started. Check `rex ls` before retrying. {diagnostic}",
                out.status
            ).trim_end(),
        )
    };
    if !out.status.success() {
        return Err(uncertain());
    }
    let created: Value = serde_json::from_slice(&out.stdout).map_err(|_| uncertain())?;
    let window = &created["initial_windows"][0];
    let receipt = Receipt {
        session_id: created["session_id"].as_str().ok_or_else(uncertain)?.into(),
        window_id: window["window_id"].as_str().ok_or_else(uncertain)?.into(),
        block_id: window["block_ids"][0]
            .as_str()
            .ok_or_else(uncertain)?
            .into(),
    };
    let launch = Launch {
        receipt,
        instance_id: server.instance_id,
        project,
        goal,
        config,
        program,
    };
    let session = &launch.receipt.session_id;
    let reply = handoff(&listener, &launch).map_err(|e| {
        Error::new(
            "launch_uncertain",
            format!("Cannot confirm startup: {e}. Inspect {session} in Rex before retrying"),
        )
    })?;
    if reply.is_empty() {
        return Err(Error::new(
            "launch_uncertain",
            format!("No startup confirmation. Inspect {session} in Rex before retrying"),
        ));
    }
    if reply != "ready\n" {
        let reason = reply.strip_prefix("ready\n").unwrap_or(&reply);
        return Err(Error::new(
            "launcher",
            format!(
                "Coordinator startup failed in {session}: {reason}. Inspect the retained terminal"
            ),
        ));
    }
    Ok(launch.receipt)
}

fn handoff(listener: &UnixListener, launch: &Launch) -> io::Result<String> {
    let deadline = Instant::now() + TIMEOUT;
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(e),
        }
    };
    // macOS inherits the listener's nonblocking flag on accept; Linux doesn't.
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.write_all(&serde_json::to_vec(launch)?)?;
    stream.shutdown(Shutdown::Write)?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply)?;
    Ok(reply)
}

pub fn start(socket: &Path) -> Result<()> {
    let mut stream = UnixStream::connect(socket).map_err(|e| {
        Error::new(
            "launcher",
            format!(
                "Cannot reach the original session launcher: {e}. Coordinator startup cancelled"
            ),
        )
    })?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    let launch: Launch = serde_json::from_reader(BufReader::new(&stream)).map_err(|_| {
        Error::new(
            "launcher",
            "Missing session creation receipt; launch cancelled",
        )
    })?;
    let result = initialize_and_exec(launch, &mut stream);
    if let Err(e) = &result {
        let _ = write!(stream, "{}: {}", e.code, e.message);
    }
    result
}

fn register(store: &Store, id: rex::Identity, project: PathBuf, goal: String) -> Result<()> {
    let coordinator = Member {
        task: goal.clone(),
        attempt: uuid::Uuid::new_v4().to_string(),
        block_id: Some(id.block_id),
        window_id: Some(id.window_id),
        executor_pid: Some(std::process::id()),
        server_instance: id.instance_id,
        phase: "working".into(),
        latest: String::new(),
        handoff: None,
        launch: "registered".into(),
    };
    let mut state = State {
        format_version: store::FORMAT,
        session_id: id.session_id,
        host_id: id.host_id,
        project,
        goal: goal.clone(),
        members: [("coordinator".into(), coordinator)].into(),
        events: vec![],
        last_event_id: 0,
    };
    state.event("coordinator", "coordinator", "init", &goal);
    store.initialize(&state)
}

fn initialize_and_exec(launch: Launch, stream: &mut UnixStream) -> Result<()> {
    let id = rex::identity()?;
    if id.instance_id != launch.instance_id
        || id.session_id != launch.receipt.session_id
        || id.window_id != launch.receipt.window_id
        || id.block_id != launch.receipt.block_id
        || env::current_dir()? != launch.project
    {
        return Err(Error::new(
            "identity",
            "New terminal or working directory differs from the launch request",
        ));
    }
    let store = Store::open(&id.session_id, OpenMode::Create)?;
    // Only the configured name selects a provider. Explicit args (even []) stay literal.
    let (arguments, _plugin) = match launch.config.args {
        Some(args) => (args, None),
        None => startup::COORDINATOR.args(&launch.config.executable, store.dir())?,
    };
    register(&store, id, launch.project, launch.goal)?;
    drop(store);
    let program = launch.program;
    let args = std::iter::once(&program)
        .chain(&arguments)
        .map(|arg| CString::new(arg.as_str()))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| Error::new("launcher", "Invalid executable or argument"))?;
    let mut argv: Vec<_> = args.iter().map(|arg| arg.as_ptr()).collect();
    argv.push(std::ptr::null());
    // The stream closes on exec. An exec error instead follows the ready line.
    stream.write_all(b"ready\n")?;
    // SAFETY: restore the normal child SIGPIPE disposition in this single-threaded
    // launcher. argv is null-terminated and args owns the C strings through execv,
    // which, unlike execvp, never retries invalid executables in /bin/sh.
    unsafe {
        if libc::signal(libc::SIGPIPE, libc::SIG_DFL) == libc::SIG_ERR {
            return Err(io::Error::last_os_error().into());
        }
        libc::execv(argv[0], argv.as_ptr());
    }
    let err = io::Error::last_os_error();
    Err(Error::new(
        "launcher",
        format!("Cannot start {program:?}: {err}"),
    ))
}
