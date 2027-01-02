//! The `pegboard` command line: manages the daemon, profiles, sessions and recordings, and
//! sends every other command to agent-browser through the daemon.

use std::io::{IsTerminal, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant};

mod mcp;
mod remote;
mod target;

use clap::{Parser, Subcommand};
use pegboard_core::actionlog::{valid_recording_id, ActionEntry, EntryKind};
use pegboard_core::api::{serve, Client};
use pegboard_core::daemon::Daemon;
use pegboard_core::link::BrowserLink;
use pegboard_core::lock::{DaemonLock, EXIT_LOCK_HELD};
use pegboard_core::paths::{
    ensure_home, migrate_legacy_home, migration_support_dir, paths, socket_path_fits, Migration,
    Paths,
};
use pegboard_core::policy::{self, ClassDefault};
use pegboard_core::recording::screen::valid_frame_name;
use pegboard_core::runner::succeeded;
use pegboard_core::service::{launch_config, DaemonStart};
use pegboard_core::settings::{BrowserKind, BrowserSettings};
use pegboard_protocol::{
    codes, ActionClass, BrowserStatus, CommandExecParams, CommandExecResult, FileInfo, ProfileInfo,
    RecordExtra, RecordingList, RecordingSummary, RpcError, SessionCreateParams, SessionInfo,
    SessionPolicy,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

const STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// Exit codes: 0 success, 1 command failure, 2 usage error or rejected command, 3 no daemon.
const EXIT_FAILURE: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_NO_DAEMON: i32 = 3;
/// A daemon the browser launched found the legacy home's daemon still running after
/// `LEGACY_HOSTED_WAIT`. Not `EXIT_LOCK_HELD` (4, "another daemon serves this home"): that
/// one serves the legacy home on another socket, so the browser treats this exit like any
/// failure and starts the daemon again (F8: a few times, then its notice).
const EXIT_LEGACY_DAEMON_RUNNING: i32 = 5;
/// How long a daemon the browser launched waits for the legacy daemon to let go of its lock
/// (the old app quitting during an update, or a stock daemon going idle).
const LEGACY_HOSTED_WAIT: Duration = Duration::from_secs(10);
const LEGACY_POLL: Duration = Duration::from_millis(250);

#[derive(Parser)]
#[command(
    name = "pegboard",
    version = pegboard_core::version(),
    about = "Drive a browser through isolated sessions.",
    after_help = "Any other command is an agent-browser command run in a session:\n  pegboard --session <id> snapshot -i",
    subcommand_required = true,
    arg_required_else_help = true
)]
struct Cli {
    /// Print results as one line of JSON.
    #[arg(long, global = true)]
    json: bool,
    /// Session for an agent-browser command (else $PEGBOARD_SESSION).
    #[arg(long, value_name = "ID")]
    session: Option<String>,
    /// The browser of an agent-browser command (else $PEGBOARD_BROWSER): it must agree with
    /// the session handle, which names its browser.
    #[arg(long, value_name = "BROWSER", env = "PEGBOARD_BROWSER")]
    browser: Option<String>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Start, stop or inspect the browser.
    Browser {
        #[command(subcommand)]
        command: BrowserCmd,
    },
    /// Manage browser profiles.
    Profile {
        #[command(subcommand)]
        command: ProfileCmd,
    },
    /// Manage sessions.
    Session {
        #[command(subcommand)]
        command: SessionCmd,
    },
    /// Read, keep and delete recordings.
    Recording {
        #[command(subcommand)]
        command: RecordingCmd,
    },
    /// The session's files (its downloads, screenshots and PDFs).
    Files {
        #[command(subcommand)]
        command: FilesCmd,
    },
    /// Serve MCP over stdin and stdout (for MCP clients).
    Mcp {
        /// Act on every session (list, info, close, recordings) and manage profiles and
        /// the browser; drive only the sessions this server created or was given.
        #[arg(long)]
        operator: bool,
        /// Browser action tool bundles to offer: core (page actions), tabs, state
        /// (cookies, storage), network (network, console, errors, vitals, a11y), all. State
        /// and network are off by default. The session and recording tools are always on.
        #[arg(
            long,
            value_enum,
            value_delimiter = ',',
            value_name = "BUNDLE,...",
            default_value = "core,tabs"
        )]
        tools: Vec<mcp::Bundle>,
        /// The policy of every session this server creates.
        #[command(flatten)]
        policy: PolicyArgs,
        /// The browsers the agent may use: local, relays by name or ID (a person chooses;
        /// the agent cannot reach any other). The first is the default.
        #[arg(
            long = "browser",
            value_delimiter = ',',
            value_name = "BROWSER,...",
            default_value = "local"
        )]
        browsers: Vec<String>,
    },
    /// Join an account on a Pegboard server: with --bootstrap, as its first device; without,
    /// by pairing (approve the code on a device of the account).
    Login {
        /// The server, https://host[:port].
        #[arg(long)]
        server: String,
        /// The bootstrap code the server's admin gave (first device only).
        #[arg(long)]
        bootstrap: Option<String>,
        /// This device's name in the account (default: the host name).
        #[arg(long)]
        name: Option<String>,
        /// A CA certificate (PEM) for a server with a private CA.
        #[arg(long)]
        ca_file: Option<std::path::PathBuf>,
    },
    /// Take this device out of its account and forget its key.
    Logout,
    /// The account, this device and the server.
    Whoami,
    /// Approve a new device or relay by the code its screen shows (at a terminal only).
    Approve { code: String },
    /// The account's devices.
    Device {
        #[command(subcommand)]
        command: remote::DeviceCmd,
    },
    /// Relays: on a remote machine (enroll, run, …) and a person's changes to them.
    Relay {
        #[command(subcommand)]
        command: RelayCmd,
    },
    #[command(hide = true)]
    Daemon {
        /// Run hosted by the browser, on the DevTools pipe it hands over: read fd 3, write
        /// fd 4. Exits 4 when another daemon holds the lock.
        #[arg(long)]
        cdp_pipe: bool,
    },
    #[command(external_subcommand)]
    Agent(Vec<String>),
}

#[derive(Subcommand)]
enum RelayCmd {
    /// Make this machine a relay of an account (pairs: approve its code on a device).
    Enroll {
        /// The server, https://host[:port].
        #[arg(long)]
        server: String,
        /// The relay's name in the account (default: the host name).
        #[arg(long)]
        name: Option<String>,
        /// A CA certificate (PEM) for a server with a private CA.
        #[arg(long)]
        ca_file: Option<std::path::PathBuf>,
    },
    /// Run the relay in this terminal (`relay install` runs it at login).
    Run,
    /// Run the relay at login, as a per-user LaunchAgent (the app's pegboard).
    Install {
        /// Install a pegboard that is not inside Pegboard.app (development only).
        #[arg(long)]
        allow_dev_binary: bool,
    },
    /// Stop running the relay at login.
    Uninstall,
    /// The relay's allow-list and caps over standard input and output (what `--browser
    /// ssh://` runs on the other machine).
    #[command(hide = true)]
    Stdio,
    /// The relay's enrollment and its last connection.
    Status,
    /// Forget this machine's relay key and enrollment (it stays in the account's log until
    /// a device removes it).
    Forget,
    #[command(flatten)]
    Admin(remote::RelayAdminCmd),
}

#[derive(Subcommand)]
enum BrowserCmd {
    Start {
        #[command(flatten)]
        at: At,
    },
    Stop {
        /// Do not ask before closing the Pegboard browser (it closes every window of it).
        #[arg(long)]
        yes: bool,
        #[command(flatten)]
        at: At,
    },
    Status {
        #[command(flatten)]
        at: At,
    },
    /// This machine's browser and the account's relays.
    List {
        /// Ask each connected relay for its browser and sessions (5 s each).
        #[arg(long)]
        details: bool,
    },
}

/// `--browser`: where a command goes.
#[derive(clap::Args, Debug, Default, Clone)]
struct At {
    /// local (default), a relay's name or r_… ID, or ssh://[user@]host[:port]
    /// (else $PEGBOARD_BROWSER).
    #[arg(long, value_name = "BROWSER", env = "PEGBOARD_BROWSER")]
    browser: Option<String>,
}

#[derive(Subcommand)]
enum ProfileCmd {
    List {
        #[command(flatten)]
        at: At,
    },
    Create {
        name: String,
    },
    Open {
        name: String,
    },
    Delete {
        name: String,
    },
}

/// The session policy options, the same for `session create` and `mcp`.
#[derive(clap::Args, Debug, Default)]
pub(crate) struct PolicyArgs {
    /// Run these command classes without asking a person (upload, state) or open one that is
    /// denied by default (clipboard). Without it, upload and state ask a person each time.
    #[arg(long, value_delimiter = ',', value_name = "CLASS,...")]
    allow: Vec<ActionClass>,
    /// Deny these command classes without asking (e.g. eval, download, upload, state).
    #[arg(long, value_delimiter = ',', value_name = "CLASS,...")]
    deny: Vec<ActionClass>,
    /// Only these hosts (and their subdomains) can be reached.
    #[arg(long, value_delimiter = ',', value_name = "DOMAIN,...")]
    allow_domain: Vec<String>,
    /// Allow addresses on private networks.
    #[arg(long)]
    allow_private_network: bool,
    /// Do not allow localhost.
    #[arg(long)]
    no_localhost: bool,
    /// Directory the session uploads files from (needed by --allow upload; without --allow,
    /// each upload from it still asks a person).
    #[arg(long, value_name = "DIR")]
    upload_dir: Option<String>,
    /// Do not expire the session after it has been idle.
    #[arg(long)]
    no_expire: bool,
    /// Also record the session's network requests (metadata only, never headers or bodies)
    /// and/or its console messages: network, console.
    #[arg(long, value_enum, value_delimiter = ',', value_name = "WHAT,...")]
    record: Vec<RecordArg>,
}

/// What `--record` takes.
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordArg {
    Network,
    Console,
}

impl From<RecordArg> for RecordExtra {
    fn from(r: RecordArg) -> RecordExtra {
        match r {
            RecordArg::Network => RecordExtra::Network,
            RecordArg::Console => RecordExtra::Console,
        }
    }
}

impl PolicyArgs {
    /// The policy, checked as the daemon will check it again (usage error otherwise).
    fn checked(self) -> SessionPolicy {
        let policy = SessionPolicy {
            allow: self.allow,
            deny: self.deny,
            allow_domains: self.allow_domain,
            allow_private_network: self.allow_private_network,
            no_localhost: self.no_localhost,
            upload_dir: self.upload_dir,
            no_expire: self.no_expire,
            record: self.record.into_iter().map(RecordExtra::from).collect(),
        };
        if let Err(e) = policy::validate(&policy) {
            usage(&e.message);
        }
        policy
    }
}

#[derive(Subcommand)]
enum SessionCmd {
    /// Create a session and print its id.
    Create {
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        profile: Option<String>,
        #[command(flatten)]
        policy: PolicyArgs,
        #[command(flatten)]
        at: At,
    },
    List {
        #[command(flatten)]
        at: At,
    },
    Info {
        id: String,
        #[command(flatten)]
        at: At,
    },
    Close {
        id: String,
        /// Leave the session's tabs open (ungrouped).
        #[arg(long)]
        keep_tabs: bool,
        #[command(flatten)]
        at: At,
    },
}

#[derive(Subcommand)]
enum FilesCmd {
    /// List the files of the session (--session or $PEGBOARD_SESSION).
    List,
}

#[derive(Subcommand)]
enum RecordingCmd {
    /// List the recordings, oldest first, with their size, screen and failures.
    List {
        /// Only the recordings of this session (its id, or its handle).
        #[arg(long, value_name = "ID")]
        session: Option<String>,
        /// Only recordings with a failed or refused command.
        #[arg(long)]
        failed: bool,
        /// Only kept recordings.
        #[arg(long)]
        kept: bool,
    },
    /// Show the actions of a recording.
    Show { recording_id: String },
    /// Open the replay page of a recording in the default browser (a link that works for 30
    /// minutes, on this computer only).
    Open { recording_id: String },
    /// Keep a recording: the retention rules never delete it.
    Keep { recording_id: String },
    /// Let the retention rules delete a kept recording again.
    Unkeep { recording_id: String },
    /// Delete a recording (not one still being written).
    Delete { recording_id: String },
    /// Apply the retention rules now (14 days, then screens over the total size).
    Prune {
        /// Only tell what would be deleted.
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    let paths = paths();
    if !socket_path_fits(&paths) {
        usage("PEGBOARD_HOME is too long for a unix socket path");
    }
    let code = match run(cli, &paths) {
        Ok(()) => 0,
        Err(e) => report(&e),
    };
    std::process::exit(code);
}

/// The legacy home's message when its daemon still runs (phase 3c design, "pegboard 홈 나누기").
const LEGACY_DAEMON_RUNNING: &str =
    "an older pegboard daemon is running; quit Pegboard and try again";

/// Moves pegboard's entries out of the legacy home (the fork's user data directory) before
/// anything creates the home, when `PEGBOARD_HOME` is unset (`migrate_legacy_home`). While
/// a daemon of the legacy home runs nothing moves: a command fails with `browser_failed`
/// at once; a daemon the browser launched waits up to `LEGACY_HOSTED_WAIT` for it to go,
/// then exits `EXIT_LEGACY_DAEMON_RUNNING`, which the browser restarts. A legacy home left
/// alone (`Migration::LeftAlone`) is noted in the new home's `daemon.log` and pegboard goes on.
fn move_legacy_home(paths: &Paths, hosted: bool) -> Result<(), RpcError> {
    let Some(support) = migration_support_dir(
        std::env::var_os("PEGBOARD_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    ) else {
        return Ok(());
    };
    let wait = if hosted {
        LEGACY_HOSTED_WAIT
    } else {
        Duration::ZERO
    };
    match migrate_waiting(|| migrate_legacy_home(&support), wait, LEGACY_POLL) {
        Ok(Migration::NotNeeded) => Ok(()),
        Ok(Migration::Moved { entries }) => {
            note_in_daemon_log(
                paths,
                &format!(
                    "moved the home to {} (moved here: {})",
                    paths.home.display(),
                    if entries.is_empty() {
                        "-".to_string()
                    } else {
                        entries.join(", ")
                    }
                ),
            );
            Ok(())
        }
        Ok(Migration::LeftAlone { why }) => {
            note_in_daemon_log(paths, &format!("the legacy home was not moved: {why}"));
            Ok(())
        }
        Ok(Migration::LegacyDaemonRunning) if hosted => {
            eprintln!("pegboard: {LEGACY_DAEMON_RUNNING}");
            std::process::exit(EXIT_LEGACY_DAEMON_RUNNING);
        }
        Ok(Migration::LegacyDaemonRunning) => {
            Err(error(codes::BROWSER_FAILED, LEGACY_DAEMON_RUNNING))
        }
        Err(e) => Err(io_failure("moving the pegboard home", e)),
    }
}

/// Calls `attempt` until it is not `LegacyDaemonRunning` or `wait` has passed, `poll` apart
/// (once when `wait` is zero).
fn migrate_waiting(
    mut attempt: impl FnMut() -> std::io::Result<Migration>,
    wait: Duration,
    poll: Duration,
) -> std::io::Result<Migration> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        let m = attempt()?;
        if m != Migration::LegacyDaemonRunning || std::time::Instant::now() >= deadline {
            return Ok(m);
        }
        std::thread::sleep(poll);
    }
}

/// Appends a line to the home's `daemon.log`, creating the home if need be; best effort.
fn note_in_daemon_log(paths: &Paths, line: &str) {
    if ensure_home(paths).is_err() {
        return;
    }
    if let Ok(mut log) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(paths.home.join("daemon.log"))
    {
        let _ = writeln!(log, "pegboard: {line}");
    }
}

/// Prints the error and returns the exit code it stands for.
fn report(e: &RpcError) -> i32 {
    eprintln!("pegboard: {}", error_line(e));
    exit_code(&e.code)
}

/// `<code>: <message>`, and for a denied command why (`(reason: denied)`: a person denied
/// it, `timed_out`, `no_responder`, `cancelled`, `stale`).
fn error_line(e: &RpcError) -> String {
    match e.reason().filter(|_| e.code == codes::POLICY_DENIED) {
        Some(reason) => format!("{}: {} (reason: {reason})", e.code, e.message),
        None => format!("{}: {}", e.code, e.message),
    }
}

fn exit_code(code: &str) -> i32 {
    match code {
        codes::NOT_RUNNING => EXIT_NO_DAEMON,
        codes::ARGV_REJECTED
        | codes::INVALID_PARAMS
        | codes::LIMIT_EXCEEDED
        | codes::PROFILE_POLICY_CONFLICT => EXIT_USAGE,
        _ => EXIT_FAILURE,
    }
}

fn error(code: &str, message: impl Into<String>) -> RpcError {
    RpcError {
        code: code.to_string(),
        message: message.into(),
        data: None,
    }
}

fn usage(message: &str) -> ! {
    eprintln!("pegboard: {message}");
    std::process::exit(EXIT_USAGE)
}

/// A session as the user gives it: the id, and the token after a `.` when there is one.
/// A wrong or missing token is for the daemon to refuse; a malformed id is a usage error.
/// A session handle (`<id>.<token>[@<browser>]`), or a usage error.
fn parse_handle(text: &str) -> target::Handle {
    match target::handle(text) {
        Ok(h) => h,
        Err(e) => usage(&e.message),
    }
}

/// The id alone, for `session info` and `session close` (see `target::handle_or_id`).
fn parse_handle_or_id(text: &str) -> target::Handle {
    match target::handle_or_id(text) {
        Ok(h) => h,
        Err(e) => usage(&e.message),
    }
}

/// A handle's token, or null for the id alone (as before remote sessions).
fn token_or_null(h: &target::Handle) -> Value {
    if h.token.is_empty() {
        Value::Null
    } else {
        Value::String(h.token.clone())
    }
}

/// The core API for `at` and, when the command names a session, that session's handle.
fn core_at(
    paths: &Paths,
    at: &At,
    handle: Option<&target::Handle>,
) -> Result<target::Core, RpcError> {
    target::core_for(
        paths,
        at.browser.as_deref(),
        handle.and_then(|h| h.at.as_deref()),
    )
}

fn call<P: Serialize, R: DeserializeOwned>(
    paths: &Paths,
    method: &str,
    params: P,
) -> Result<R, RpcError> {
    Client::connect(paths)?.call(method, params)
}

fn print_json<T: Serialize>(value: &T) {
    println!("{}", serde_json::to_string(value).unwrap_or_default());
}

fn run(cli: Cli, paths: &Paths) -> Result<(), RpcError> {
    let json = cli.json;
    move_legacy_home(paths, matches!(cli.command, Cmd::Daemon { cdp_pipe: true }))?;
    match cli.command {
        Cmd::Daemon { cdp_pipe } => daemon_main(paths, cdp_pipe),
        Cmd::Mcp {
            operator,
            tools,
            policy,
            browsers,
        } => {
            let mut seen: Vec<String> = Vec::new();
            for b in &browsers {
                match pegboard_remote::client::parse_browser(b) {
                    Ok(pegboard_remote::client::Target::Ssh(_)) => usage(
                        "pegboard mcp --browser takes local and relays (ssh:// is for the CLI)",
                    ),
                    Ok(_) => {}
                    Err(e) => usage(&e),
                }
                if seen.contains(b) {
                    usage(&format!("--browser lists {b} twice"));
                }
                seen.push(b.clone());
            }
            if operator && seen.iter().any(|b| b != "local") {
                usage("pegboard mcp --operator drives this machine's browser only");
            }
            let mut bundles: Vec<mcp::Bundle> = Vec::new();
            for b in tools {
                if !bundles.contains(&b) {
                    bundles.push(b);
                }
            }
            let opts = mcp::Options {
                operator,
                browsers: seen,
                tools: bundles,
                policy: policy.checked(),
            };
            std::process::exit(mcp::run(opts, paths.clone()))
        }
        Cmd::Browser { command } => match command {
            BrowserCmd::Start { at } if at.browser.as_deref().is_some_and(|b| b != "local") => {
                let mut core = core_at(paths, &at, None)?;
                let v: Value = core.call("browser.start", json!({}))?;
                println!(
                    "{}",
                    if v["started"] == true {
                        "started"
                    } else {
                        "already running"
                    }
                );
                Ok(())
            }
            BrowserCmd::Start { .. } => {
                let started = browser_start(paths)?;
                println!(
                    "{}",
                    if started {
                        "started"
                    } else {
                        "already running"
                    }
                );
                Ok(())
            }
            BrowserCmd::Stop { at, .. } if at.browser.as_deref().is_some_and(|b| b != "local") => {
                let mut core = core_at(paths, &at, None)?;
                let _: Value = core.call("browser.stop", json!({}))?;
                println!("stopped");
                Ok(())
            }
            BrowserCmd::Stop { yes, .. } => browser_stop(paths, yes),
            BrowserCmd::List { details } => remote::browser_list(paths, json, details),
            BrowserCmd::Status { at } => {
                let s: BrowserStatus =
                    core_at(paths, &at, None)?.call("browser.status", json!({}))?;
                if json {
                    print_json(&s);
                } else {
                    println!(
                        "{} pid {} chrome {} sessions {}\ndaemon {}",
                        if s.stopping {
                            "stopping"
                        } else if s.running {
                            "running"
                        } else {
                            "stopped"
                        },
                        s.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into()),
                        s.chrome_version.as_deref().unwrap_or("-"),
                        s.sessions,
                        if s.version.is_empty() {
                            "-"
                        } else {
                            &s.version
                        }
                    );
                }
                Ok(())
            }
        },
        Cmd::Profile { command } => profile(paths, command, json),
        Cmd::Session { command } => session(paths, command, json),
        Cmd::Recording { command } => recording(paths, command, json),
        Cmd::Files {
            command: FilesCmd::List,
        } => files_list(paths, session_of(cli.session), json, cli.browser),
        Cmd::Agent(argv) => agent_command(paths, session_of(cli.session), argv, json, cli.browser),
        Cmd::Login {
            server,
            bootstrap,
            name,
            ca_file,
        } => remote::login(paths, &server, bootstrap, name, ca_file),
        Cmd::Logout => remote::logout(paths),
        Cmd::Whoami => remote::whoami(paths, json),
        Cmd::Approve { code } => remote::approve(paths, &code),
        Cmd::Device { command } => remote::device(paths, command, json),
        Cmd::Relay { command } => match command {
            RelayCmd::Enroll {
                server,
                name,
                ca_file,
            } => remote::relay_enroll(paths, &server, name, ca_file),
            RelayCmd::Run => std::process::exit(remote::relay_run(paths)),
            RelayCmd::Install { allow_dev_binary } => {
                remote::relay_install(paths, allow_dev_binary)
            }
            RelayCmd::Uninstall => remote::relay_uninstall(),
            RelayCmd::Stdio => std::process::exit(remote::relay_stdio(paths)),
            RelayCmd::Status => remote::relay_status(paths, json),
            RelayCmd::Forget => remote::relay_forget(paths),
            RelayCmd::Admin(c) => remote::relay_admin(paths, c),
        },
    }
}

/// The session handle of `--session`, else `$PEGBOARD_SESSION`: `<id>.<token>`.
fn session_of(flag: Option<String>) -> String {
    let id = flag
        .or_else(|| std::env::var("PEGBOARD_SESSION").ok())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| usage("no session: pass --session or set PEGBOARD_SESSION"));
    if !id
        .split_once('.')
        .is_some_and(|(_, token)| !token.is_empty())
    {
        usage("session handle must be <id>.<token> (the first line printed by `pegboard session create`)");
    }
    id
}

fn files_list(
    paths: &Paths,
    session: String,
    json: bool,
    browser: Option<String>,
) -> Result<(), RpcError> {
    let h = parse_handle(&session);
    let files: Vec<FileInfo> = core_at(paths, &At { browser }, Some(&h))?
        .call("files.list", json!({ "sessionId": h.id, "token": h.token }))?;
    if json {
        print_json(&files);
    } else {
        for f in &files {
            println!("{}  {}  {}", f.bytes, f.modified_at, f.name);
        }
    }
    Ok(())
}

/// One line per download the result tells about (on stderr, so stdout keeps the output).
fn tell_downloads(output: &Value) {
    for line in download_lines(output) {
        eprintln!("pegboard: {line}");
    }
}

/// What a command's result tells about downloads that ended (each told once).
pub(crate) fn download_lines(output: &Value) -> Vec<String> {
    let Some(list) = output.get("downloads").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|d| {
            let name = d["name"].as_str().unwrap_or("?");
            match (d["bytes"].as_u64(), d["dropped"].as_str()) {
                (Some(bytes), _) => Some(format!("downloaded {name} ({bytes} bytes)")),
                (_, Some(why)) => Some(format!("download {name} was deleted: {why}")),
                _ => None,
            }
        })
        .collect()
}

fn profile(paths: &Paths, command: ProfileCmd, json: bool) -> Result<(), RpcError> {
    match command {
        ProfileCmd::List { at } => {
            let list: Vec<ProfileInfo> =
                core_at(paths, &at, None)?.call("profile.list", json!({}))?;
            if json {
                print_json(&list);
            }
            for p in list.iter().filter(|_| !json) {
                let sessions: Vec<&str> = p.sessions.iter().map(|s| s.0.as_str()).collect();
                println!("{}  {:?}  {}", p.name, p.kind, sessions.join(","));
            }
        }
        ProfileCmd::Create { name } => {
            let p: ProfileInfo = call(paths, "profile.create", json!({ "name": name }))?;
            if json {
                print_json(&p);
            } else {
                println!("{}", p.name);
            }
        }
        ProfileCmd::Open { name } => {
            let _: Value = call(paths, "profile.open", json!({ "name": name }))?;
        }
        ProfileCmd::Delete { name } => {
            let _: Value = call(paths, "profile.delete", json!({ "name": name }))?;
        }
    }
    Ok(())
}

/// What is in force for localhost and for private networks (spec D7): with an allow-list the
/// list alone decides (localhost only when listed; a private address only when listed and
/// `--allow-private-network` is given); without one, localhost is open unless
/// `--no-localhost`, and private networks are closed unless `--allow-private-network`.
fn address_rules(p: &SessionPolicy) -> (&'static str, &'static str) {
    if p.allow_domains.is_empty() {
        (
            if p.no_localhost { "blocked" } else { "allowed" },
            if p.allow_private_network {
                "allowed"
            } else {
                "blocked"
            },
        )
    } else {
        (
            "only if listed",
            if p.allow_private_network {
                "only if listed"
            } else {
                "blocked"
            },
        )
    }
}

/// The classes a person allowed for the rest of the session, answering a confirmation: a
/// line of its own, since the policy stays as the session was created. `None` when there
/// are none.
fn describe_grants(granted: &[ActionClass]) -> Option<String> {
    if granted.is_empty() {
        return None;
    }
    let names: Vec<&str> = granted.iter().map(|c| c.as_str()).collect();
    Some(format!(
        "allowed for this session by a person: {}",
        names.join(",")
    ))
}

fn describe_policy(p: &SessionPolicy) -> String {
    let names = |list: &[ActionClass]| {
        if list.is_empty() {
            "-".to_string()
        } else {
            list.iter()
                .map(|c| c.as_str())
                .collect::<Vec<_>>()
                .join(",")
        }
    };
    let (localhost, private) = address_rules(p);
    let record: Vec<&str> = p
        .record
        .iter()
        .map(|r| match r {
            RecordExtra::Network => "network",
            RecordExtra::Console => "console",
        })
        .collect();
    // Classes that ask a person: asking by default and neither allowed nor denied.
    let ask: Vec<ActionClass> = ActionClass::ALL
        .into_iter()
        .filter(|c| {
            policy::class_default(*c) == ClassDefault::Ask
                && !p.allow.contains(c)
                && !p.deny.contains(c)
        })
        .collect();
    format!(
        "policy: allow {}; deny {}; ask {}; allow-domain {}; localhost {localhost}; \
         private network {private}; upload-dir {}; expires {}; record {}",
        names(&p.allow),
        names(&p.deny),
        names(&ask),
        if p.allow_domains.is_empty() {
            "-".to_string()
        } else {
            p.allow_domains.join(",")
        },
        p.upload_dir.as_deref().unwrap_or("-"),
        if p.no_expire { "never" } else { "when idle" },
        if record.is_empty() {
            "-".to_string()
        } else {
            record.join(",")
        },
    )
}

/// A line of `recording show` for something a person may have done in a session tab.
fn describe_human(a: &ActionEntry) -> String {
    format!(
        "{}  {}  human: {}{}  tab {}  {}",
        a.seq,
        a.ts,
        a.what.as_deref().unwrap_or("-"),
        if a.certain == Some(true) {
            ""
        } else {
            " (possibly)"
        },
        a.target_id.as_deref().unwrap_or("-"),
        a.url.as_deref().unwrap_or("-"),
    )
}

/// A frame name as `recording show` prints it: only a well-formed `<targetId>/<file>`.
fn frame_shown(name: Option<&str>) -> &str {
    name.filter(|n| valid_frame_name(n)).unwrap_or("-")
}

/// A line of `recording show` for a command, with its frames when it has any.
fn describe_command(a: &ActionEntry) -> String {
    let words = std::iter::once(a.command.as_str())
        .chain(a.args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    let result = match (a.ok, &a.error) {
        (true, _) => "ok".to_string(),
        (false, Some(e)) => format!("failed: {e}"),
        (false, None) => "failed".to_string(),
    };
    let mut line = format!(
        "{}  {}  {}  {}  {}ms",
        a.seq, a.ts, words, result, a.duration_ms
    );
    if a.frame_before.is_some() || a.frame_after.is_some() {
        line.push_str(&format!(
            "  frames {} / {}",
            frame_shown(a.frame_before.as_deref()),
            frame_shown(a.frame_after.as_deref())
        ));
    }
    line
}

/// Bytes as `recording list` shows them (decimal units, as config.toml counts GB).
pub(crate) fn human_size(bytes: u64) -> String {
    let b = bytes as f64;
    if bytes < 1000 {
        format!("{bytes} B")
    } else if b < 1e6 {
        format!("{:.1} KB", b / 1e3)
    } else if b < 1e9 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.2} GB", b / 1e9)
    }
}

/// What became of a recording's screen, in words.
pub(crate) fn screen_words(screen: &str) -> &'static str {
    match screen {
        "recorded" => "screen",
        "capped" => "screen capped",
        "pruned" => "screen pruned",
        _ => "no screen",
    }
}

/// A line of `recording list`.
fn describe_recording(r: &RecordingSummary) -> String {
    format!(
        "{}  {}  {}  {}  {}  {}  {}  {}  {} failed  {} denied",
        r.recording_id,
        r.session_id,
        r.started_at,
        if r.running {
            "running"
        } else {
            r.ended_at.as_deref().unwrap_or("-")
        },
        r.session_name,
        human_size(r.total_bytes),
        screen_words(&r.screen),
        if r.keep { "kept" } else { "-" },
        r.failed,
        r.denied
    )
}

/// The filters of `recording list`.
#[derive(Default)]
struct ListFilter {
    session: Option<String>,
    failed: bool,
    kept: bool,
}

impl ListFilter {
    fn admits(&self, r: &RecordingSummary) -> bool {
        // A handle (`<id>.<token>`) names its session too; the token is not needed here.
        let session = self
            .session
            .as_deref()
            .map(|s| s.split_once('.').map_or(s, |(id, _)| id));
        session.is_none_or(|s| r.session_id == s)
            && (!self.failed || r.failed + r.denied > 0)
            && (!self.kept || r.keep)
    }
}

/// The lines of `recording list`: the recordings the filter admits, then the totals.
fn list_lines(list: &RecordingList, filter: &ListFilter) -> Vec<String> {
    list.recordings
        .iter()
        .filter(|r| filter.admits(r))
        .map(describe_recording)
        .chain(std::iter::once(format!(
            "total {}, kept {}",
            human_size(list.total_bytes),
            human_size(list.kept_bytes)
        )))
        .collect()
}

/// A recording id of a `recording` subcommand, checked before it is sent.
fn checked_recording_id(id: &str) {
    if !valid_recording_id(id) {
        usage(&format!("{id:?} is not a recording id"));
    }
}

fn describe(s: &SessionInfo) -> String {
    format!(
        "{}  {}  {}  {:?}  {} tabs",
        s.id.0,
        s.name,
        s.profile,
        s.state,
        s.targets.len()
    )
}

fn session(paths: &Paths, command: SessionCmd, json: bool) -> Result<(), RpcError> {
    match command {
        SessionCmd::Create {
            name,
            url,
            profile,
            policy,
            at,
        } => {
            // The daemon judges it again; this saves a round trip and works without one.
            let policy = policy.checked();
            let mut core = core_at(paths, &at, None)?;
            let s: SessionInfo = core.call(
                "session.create",
                SessionCreateParams {
                    name,
                    url,
                    profile,
                    policy,
                    origin: None,
                },
            )?;
            // The handle is `<id>.<token>` (and `@<relay>` for a remote session); this is the
            // only place a token is printed.
            let mut handle = format!("{}.{}", s.id.0, s.token.clone().unwrap_or_default());
            if let Some(at) = core.suffix() {
                handle = format!("{handle}@{at}");
            }
            if json {
                let mut v = serde_json::to_value(&s).unwrap_or_default();
                if let Some(map) = v.as_object_mut() {
                    map.remove("token");
                    map.insert("handle".into(), Value::String(handle));
                }
                print_json(&v);
            } else {
                // First line: the handle, so `export PEGBOARD_SESSION=$(pegboard session create)` works.
                println!("{handle}");
            }
        }
        SessionCmd::List { at } => {
            let list: Vec<SessionInfo> =
                core_at(paths, &at, None)?.call("session.list", json!({}))?;
            if json {
                print_json(&list);
            }
            for s in list.iter().filter(|_| !json) {
                println!("{}", describe(s));
            }
        }
        SessionCmd::Info { id, at } => {
            let h = parse_handle_or_id(&id);
            let s: SessionInfo = core_at(paths, &at, Some(&h))?.call(
                "session.info",
                json!({ "sessionId": h.id, "token": token_or_null(&h) }),
            )?;
            if json {
                print_json(&s);
            } else {
                println!("{}", describe(&s));
                println!("{}", describe_policy(&s.policy));
                if let Some(line) = describe_grants(&s.allowed_for_session) {
                    println!("{line}");
                }
            }
        }
        SessionCmd::Close { id, keep_tabs, at } => {
            let h = parse_handle_or_id(&id);
            let s: SessionInfo = core_at(paths, &at, Some(&h))?.call(
                "session.close",
                json!({ "sessionId": h.id, "keepTabs": keep_tabs, "token": token_or_null(&h) }),
            )?;
            if json {
                print_json(&s);
            } else {
                println!("closed {}", s.id.0);
            }
        }
    }
    Ok(())
}

fn recording(paths: &Paths, command: RecordingCmd, json: bool) -> Result<(), RpcError> {
    match command {
        RecordingCmd::List {
            session,
            failed,
            kept,
        } => {
            let filter = ListFilter {
                session,
                failed,
                kept,
            };
            let mut list: RecordingList = call(paths, "recording.list", json!({}))?;
            if json {
                list.recordings.retain(|r| filter.admits(r));
                print_json(&list);
            } else {
                for line in list_lines(&list, &filter) {
                    println!("{line}");
                }
            }
        }
        RecordingCmd::Show { recording_id } => {
            checked_recording_id(&recording_id);
            let v: Value = call(
                paths,
                "recording.get",
                json!({ "recordingId": recording_id }),
            )?;
            if json {
                print_json(&v);
                return Ok(());
            }
            let actions: Vec<ActionEntry> = serde_json::from_value(v["actions"].clone())
                .map_err(|e| error(codes::INTERNAL, e.to_string()))?;
            println!("seq  time  command  result  duration");
            for a in &actions {
                if a.kind == EntryKind::Human {
                    println!("{}", describe_human(a));
                } else {
                    println!("{}", describe_command(a));
                }
            }
        }
        RecordingCmd::Open { recording_id } => open_replay(paths, &recording_id, json)?,
        RecordingCmd::Keep { recording_id } => set_keep(paths, &recording_id, true, json)?,
        RecordingCmd::Unkeep { recording_id } => set_keep(paths, &recording_id, false, json)?,
        RecordingCmd::Delete { recording_id } => {
            checked_recording_id(&recording_id);
            let _: Value = call(
                paths,
                "recording.delete",
                json!({ "recordingId": recording_id }),
            )?;
            if json {
                print_json(&json!({ "deleted": recording_id }));
            } else {
                println!("deleted {recording_id}");
            }
        }
        RecordingCmd::Prune { dry_run } => {
            let v: Value = call(paths, "recording.prune", json!({ "dryRun": dry_run }))?;
            if json {
                print_json(&v);
                return Ok(());
            }
            let lines = prune_lines(&v, dry_run);
            if lines.is_empty() {
                println!("nothing to prune");
            }
            for line in lines {
                println!("{line}");
            }
        }
    }
    Ok(())
}

/// Whether `url` is a replay link as the daemon makes them: `http://127.0.0.1:<port>/r/<token>/`.
fn is_replay_link(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://127.0.0.1:") else {
        return false;
    };
    let Some((port, path)) = rest.split_once('/') else {
        return false;
    };
    let token = path.strip_prefix("r/").and_then(|p| p.strip_suffix('/'));
    port.parse::<u16>().is_ok_and(|p| p > 0)
        && token.is_some_and(|t| {
            !t.is_empty()
                && t.bytes()
                    .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
        })
}

/// Opens `url` in the person's default browser (macOS `open`). With the test hook
/// `PEGBOARD_TEST_OPEN_LOG=<file>` the URL is appended to that file instead.
fn open_in_browser(url: &str) -> Result<(), String> {
    if let Some(log) = pegboard_core::testenv::var("PEGBOARD_TEST_OPEN_LOG") {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .map_err(|e| format!("{log}: {e}"))?;
        return writeln!(f, "{url}").map_err(|e| format!("{log}: {e}"));
    }
    let status = std::process::Command::new("/usr/bin/open")
        .arg(url)
        .stdin(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("/usr/bin/open: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("/usr/bin/open: {status}"))
    }
}

fn open_replay(paths: &Paths, recording_id: &str, json: bool) -> Result<(), RpcError> {
    checked_recording_id(recording_id);
    let v: Value = call(
        paths,
        "recording.open",
        json!({ "recordingId": recording_id }),
    )?;
    // The fork shows it in its own page (chrome://pegboard/recordings/<id>, a person's
    // window): no link, no default browser.
    if v["opened"] == "pegboard" {
        if json {
            print_json(&json!({ "opened": "pegboard" }));
        } else {
            println!("opened {recording_id} in Pegboard");
        }
        return Ok(());
    }
    let url = v["url"].as_str().unwrap_or_default().to_string();
    if !is_replay_link(&url) {
        return Err(error(
            codes::INTERNAL,
            format!("the daemon answered with an unexpected link: {url:?}"),
        ));
    }
    let opened = open_in_browser(&url);
    if json {
        print_json(&json!({
            "url": url,
            "expiresAt": v["expiresAt"],
            "opened": opened.is_ok(),
        }));
    }
    match opened {
        Ok(()) => {
            if !json {
                println!(
                    "opened {recording_id} in the default browser (the link works for 30 minutes)"
                );
            }
            Ok(())
        }
        Err(e) => {
            eprintln!("pegboard: could not open the default browser: {e}");
            if !json {
                println!("{url}");
            }
            std::process::exit(EXIT_FAILURE)
        }
    }
}

fn set_keep(paths: &Paths, recording_id: &str, keep: bool, json: bool) -> Result<(), RpcError> {
    checked_recording_id(recording_id);
    let r: RecordingSummary = call(
        paths,
        "recording.keep",
        json!({ "recordingId": recording_id, "keep": keep }),
    )?;
    if json {
        print_json(&r);
    } else {
        println!(
            "{} {}",
            if r.keep { "kept" } else { "unkept" },
            r.recording_id
        );
    }
    Ok(())
}

/// One line per action of a `recording.prune` answer.
fn prune_lines(answer: &Value, dry_run: bool) -> Vec<String> {
    let verb = if dry_run { "would delete" } else { "deleted" };
    answer["actions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|a| {
            let id = a["id"].as_str().unwrap_or("?");
            match a["action"].as_str() {
                Some("deleteScreen") => format!("{verb} the screen of {id}"),
                _ => format!("{verb} {id}"),
            }
        })
        .collect()
}

/// The fields of agent-browser's `data` that are the answer of a command (eval's `result`,
/// `get text`/`value`/`title`/`url`), in the order one is chosen when several are there.
/// Whatever else `data` holds (`lifecycle`, `origin`, the selector) is not shown.
const PRIMARY_FIELDS: [&str; 5] = ["result", "text", "value", "title", "url"];

/// The text of an agent-browser result: its primary value when its data has one (a string as
/// it is, anything else as JSON), its data when that is one text, else JSON. `--json` shows
/// the whole output instead.
pub(crate) fn render_output(output: &Value) -> String {
    let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
    match output.get("data") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(map)) if PRIMARY_FIELDS.iter().any(|k| map.contains_key(*k)) => {
            let value = PRIMARY_FIELDS
                .iter()
                .find_map(|k| map.get(*k))
                .unwrap_or(&Value::Null);
            match value {
                Value::String(s) => s.clone(),
                other => pretty(other),
            }
        }
        Some(Value::Object(map)) => {
            let texts: Vec<&str> = map.values().filter_map(Value::as_str).collect();
            match (map.len(), texts.as_slice()) {
                (1, [text]) => (*text).to_string(),
                _ => match map.get("snapshot").and_then(Value::as_str) {
                    Some(s) => s.to_string(),
                    None => pretty(&Value::Object(map.clone())),
                },
            }
        }
        Some(Value::Null) | None => match output {
            Value::String(s) => s.clone(),
            other => pretty(other),
        },
        Some(other) => pretty(other),
    }
}

fn agent_command(
    paths: &Paths,
    session: String,
    argv: Vec<String>,
    json: bool,
    browser: Option<String>,
) -> Result<(), RpcError> {
    let h = parse_handle(&session);
    let r: CommandExecResult = core_at(paths, &At { browser }, Some(&h))?.call(
        "command.exec",
        CommandExecParams {
            session_id: h.id,
            argv,
            timeout_ms: None,
            token: Some(h.token),
        },
    )?;
    if json {
        print_json(&r.output);
    } else {
        if succeeded(&r) {
            let text = render_output(&r.output);
            if !text.is_empty() {
                println!("{text}");
            }
        }
        tell_downloads(&r.output);
    }
    if succeeded(&r) {
        return Ok(());
    }
    eprintln!("pegboard: command failed: {}", failure_reason(&r));
    std::process::exit(EXIT_FAILURE)
}

/// What a command that ran but failed said: its `error`, else its stderr.
pub(crate) fn failure_reason(r: &CommandExecResult) -> String {
    r.output
        .get("error")
        .and_then(Value::as_str)
        .map(String::from)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| r.stderr.trim().to_string())
}

fn io_failure(what: &str, e: impl std::fmt::Display) -> RpcError {
    error(codes::INTERNAL, format!("{what}: {e}"))
}

pub(crate) use pegboard_core::launcher::{browser_start, socket_answers};

/// Stock: the daemon closes its sessions and its browser (`browser.stop`). Fork: the
/// browser is asked to quit (`browser.quit`), which closes the person's windows too, so a
/// person at a terminal confirms it and anyone else passes `--yes`.
///
/// A `config.toml` that cannot be read does not keep the browser from being stopped: the
/// running daemon says then whether the browser launched it.
fn browser_stop(paths: &Paths, yes: bool) -> Result<(), RpcError> {
    let fork = match BrowserSettings::load(paths) {
        Ok(settings) => settings.kind == BrowserKind::Fork,
        Err(e) => {
            let status: BrowserStatus = call(paths, "browser.status", json!({}))?;
            eprintln!("pegboard: {e}; going by the running daemon");
            status.hosted
        }
    };
    let method = match fork {
        false => "browser.stop",
        true => {
            if !yes {
                if !std::io::stdin().is_terminal() {
                    usage(
                        "browser stop closes every Pegboard window, including yours; \
                         pass --yes when not at a terminal",
                    );
                }
                if !confirmed(
                    "This closes every Pegboard window, including yours. Continue? [y/N] ",
                ) {
                    eprintln!("pegboard: not stopped");
                    return Ok(());
                }
            }
            "browser.quit"
        }
    };
    let _: Value = call(paths, method, json!({}))?;
    // The daemon answers first and then removes its socket.
    let deadline = Instant::now() + STOP_TIMEOUT;
    while socket_answers(paths) {
        if Instant::now() >= deadline {
            return Err(error(codes::INTERNAL, "the daemon did not stop in time"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("stopped");
    Ok(())
}

/// Asks on the terminal; only `y` or `yes` is a yes.
fn confirmed(question: &str) -> bool {
    eprint!("{question}");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// `pegboard daemon`: runs until `browser.stop` (or `browser.quit`), SIGTERM/SIGINT, or the
/// end of the browser or of the connection to it. On every path the sessions close first,
/// then the browser (when the daemon launched it), then the socket goes, and the lock is
/// released when the process exits.
///
/// With `--cdp-pipe` the browser launched this daemon and handed it a DevTools pipe on fds 3
/// (read) and 4 (write): the daemon writes its own log, takes the pipe, and exits
/// `EXIT_LOCK_HELD` when another daemon holds the lock.
fn daemon_main(paths: &Paths, cdp_pipe: bool) -> Result<(), RpcError> {
    ensure_home(paths).map_err(|e| io_failure("creating the pegboard home", e))?;
    if cdp_pipe {
        log_to_daemon_log(paths)?;
    }
    let pipe = if cdp_pipe {
        Some(inherited_pipe().unwrap_or_else(|e| {
            usage(&format!(
                "--cdp-pipe needs the DevTools pipe on fds 3 and 4: {e}"
            ))
        }))
    } else {
        None
    };
    // Before anything is started or cleaned up, and held until the process ends.
    // A short grace: a client probing the lock (see `lock_is_held`) holds it for an instant.
    // It must stay short: a daemon that waits long could take over the lock from a daemon
    // that is being stopped, and nobody would be left to stop it.
    let mut tries = 0;
    let _lock = loop {
        match DaemonLock::try_acquire(paths) {
            Ok(Some(lock)) => break lock,
            Ok(None) if tries < 5 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) if cdp_pipe => {
                // The browser does not start this daemon again (F8).
                eprintln!(
                    "pegboard: another daemon holds {}; not starting",
                    paths.home.join("daemon.lock").display()
                );
                std::process::exit(EXIT_LOCK_HELD);
            }
            Ok(None) => return Err(error(codes::INTERNAL, "already running")),
            Err(e) => return Err(io_failure("taking the daemon lock", e)),
        }
    };
    let runtime =
        tokio::runtime::Runtime::new().map_err(|e| io_failure("starting the runtime", e))?;
    let pid_file = paths.home.join("daemon.pid");
    let result = runtime.block_on(async {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate())?;
        let mut int = signal(SignalKind::interrupt())?;
        let how = match pipe {
            Some((read, write)) => DaemonStart::Hosted(BrowserLink::pipe(read, write)?),
            None => DaemonStart::Launch(launch_config()?),
        };
        let daemon = Daemon::start(paths.clone(), how).await?;
        // The account role (phase 5 S2): settings read, newcomers given the account key, and
        // the Pegboard page's remote and account methods (the daemon holds it from here).
        if let Some(account) = pegboard_remote::agent::AccountAgent::start(
            paths.home.clone(),
            pegboard_remote::keystore::default_store(),
            agent_period(),
        ) {
            daemon.set_remote_backend(std::sync::Arc::new(account));
        }
        if cdp_pipe {
            close_pipe_write_on_usr1()?;
        }
        let mut pid = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&pid_file)?;
        writeln!(pid, "{}", std::process::id())?;
        eprintln!(
            "pegboard: daemon {} serving {}",
            std::process::id(),
            paths.socket.display()
        );
        // The server keeps answering (new sessions are refused) while the daemon shuts
        // down; it is dropped, and its socket removed, only after that.
        let stopper = async {
            tokio::select! {
                _ = daemon.wait_stopped() => {}
                _ = term.recv() => eprintln!("pegboard: SIGTERM; stopping"),
                _ = int.recv() => eprintln!("pegboard: SIGINT; stopping"),
            }
            daemon.shutdown().await;
            Ok(())
        };
        tokio::select! {
            r = serve(paths, daemon.clone()) => {
                daemon.shutdown().await;
                r
            }
            r = stopper => r,
        }
    });
    let _ = std::fs::remove_file(&pid_file);
    result.map_err(|e: anyhow::Error| error(codes::INTERNAL, format!("{e:#}")))
}

/// How often the account role reads the log: a minute (a test may set
/// `PEGBOARD_TEST_AGENT_MS`).
fn agent_period() -> Duration {
    pegboard_core::testenv::var("PEGBOARD_TEST_AGENT_MS")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|ms| (10..=600_000).contains(ms))
        .map(Duration::from_millis)
        .unwrap_or(pegboard_remote::agent::PERIOD)
}

/// Test-only (`PEGBOARD_TEST_PIPE_CLOSE_ON_USR1=1` with test hooks): on SIGUSR1 the hosted
/// daemon closes the end of the DevTools pipe it writes (fd 4) and nothing else, as a daemon
/// that hangs up and stays would (e2e_bootstrap). The descriptor number is kept by
/// /dev/null, so the pipe's writer goes on writing into nothing.
fn close_pipe_write_on_usr1() -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    if pegboard_core::testenv::var("PEGBOARD_TEST_PIPE_CLOSE_ON_USR1").as_deref() != Some("1") {
        return Ok(());
    }
    let mut usr1 = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::user_defined1())?;
    tokio::spawn(async move {
        while usr1.recv().await.is_some() {
            if let Ok(null) = std::fs::OpenOptions::new().write(true).open("/dev/null") {
                // SAFETY: dup2 of an open descriptor onto fd 4, which this process owns.
                unsafe { libc::dup2(null.as_raw_fd(), 4) };
                eprintln!("pegboard: closed the pipe's write end (test hook)");
            }
        }
    });
    Ok(())
}

/// A hosted daemon's stdout and stderr go to `<home>/daemon.log` (appended, owner only):
/// the browser gives it no log of its own.
fn log_to_daemon_log(paths: &Paths) -> Result<(), RpcError> {
    use std::os::fd::AsRawFd;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(paths.home.join("daemon.log"))
        .map_err(|e| io_failure("opening daemon.log", e))?;
    for fd in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        // SAFETY: plain dup2 of an open descriptor onto a standard one.
        if unsafe { libc::dup2(log.as_raw_fd(), fd) } < 0 {
            return Err(io_failure(
                "sending output to daemon.log",
                std::io::Error::last_os_error(),
            ));
        }
    }
    Ok(())
}

/// The DevTools pipe the browser handed over: fd 3 to read, fd 4 to write. They are made
/// close-on-exec, so agent-browser and other children of the daemon never hold the pipe
/// (the browser must see its end when the daemon goes).
fn inherited_pipe() -> std::io::Result<(std::os::fd::OwnedFd, std::os::fd::OwnedFd)> {
    use std::os::fd::FromRawFd;
    for fd in [3, 4] {
        // SAFETY: fcntl on a descriptor number; it fails cleanly when nothing is open there.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    // SAFETY: both are open (checked above) and nothing else in this process owns them.
    Ok(unsafe {
        (
            std::os::fd::OwnedFd::from_raw_fd(3),
            std::os::fd::OwnedFd::from_raw_fd(4),
        )
    })
}

#[cfg(test)]
mod tests {
    use pegboard_core::paths::Migration;
    use std::time::Duration;

    /// A daemon the browser launched waits for the legacy daemon to go, then moves on; when
    /// it never goes the result is still `LegacyDaemonRunning` (exit 5, restarted), and a
    /// command (no wait) tries once.
    /// The settings the built-in page copies for what was typed there (browser/webui/src/
    /// connect.tsx; its tests copy each of these), read as an MCP client and this program read
    /// them: they open what was typed and nothing else.
    #[test]
    fn a_setting_the_page_copies_opens_what_was_typed() {
        use pegboard_core::address::{judge_url, Verdict};
        let cases: Vec<Value> = serde_json::from_str(include_str!(
            "../../../browser/webui/test/mcp-settings.json"
        ))
        .unwrap();
        assert!(cases.len() > 3);
        for case in &cases {
            let text = case["setting"].as_str().unwrap();
            let setting: Value = serde_json::from_str(text).unwrap();
            let server = &setting["mcpServers"]["pegboard"];
            let args = server["args"].as_array().unwrap();
            let line = std::iter::once(&server["command"]).chain(args);
            let cli = Cli::try_parse_from(line.map(|a| a.as_str().unwrap()))
                .unwrap_or_else(|e| panic!("{text}: {e}"));
            let Cmd::Mcp { policy, .. } = cli.command else {
                panic!("{text} is not mcp");
            };
            let policy = policy.checked();
            // Nothing but the domains: no other option came of what was typed.
            let only_domains = SessionPolicy {
                allow_domains: policy.allow_domains.clone(),
                ..SessionPolicy::default()
            };
            assert_eq!(policy, only_domains, "{text}");
            let policy = policy::normalized(&policy);
            let urls = |key: &str| case[key].as_array().unwrap().clone();
            for url in urls("opens") {
                let v = judge_url(url.as_str().unwrap(), &policy, &[]);
                assert_eq!(v, Verdict::Allow, "{url} with {text}");
            }
            for url in urls("closed") {
                let v = judge_url(url.as_str().unwrap(), &policy, &[]);
                assert!(matches!(v, Verdict::Deny(_)), "{url} with {text}");
            }
        }
    }

    #[test]
    fn a_hosted_daemon_waits_for_the_legacy_lock() {
        let mut calls = 0;
        let m = super::migrate_waiting(
            || {
                calls += 1;
                Ok(if calls < 3 {
                    Migration::LegacyDaemonRunning
                } else {
                    Migration::Moved { entries: vec![] }
                })
            },
            Duration::from_secs(5),
            Duration::from_millis(1),
        )
        .unwrap();
        assert_eq!(m, Migration::Moved { entries: vec![] });
        assert_eq!(calls, 3);

        let start = std::time::Instant::now();
        let m = super::migrate_waiting(
            || Ok(Migration::LegacyDaemonRunning),
            Duration::from_millis(60),
            Duration::from_millis(5),
        )
        .unwrap();
        assert_eq!(m, Migration::LegacyDaemonRunning);
        assert!(start.elapsed() >= Duration::from_millis(60));

        let mut calls = 0;
        let m = super::migrate_waiting(
            || {
                calls += 1;
                Ok(Migration::LegacyDaemonRunning)
            },
            Duration::ZERO,
            Duration::from_millis(5),
        )
        .unwrap();
        assert_eq!((m, calls), (Migration::LegacyDaemonRunning, 1));
    }

    /// The browser restarts every exit code but `EXIT_LOCK_HELD` (daemon_launcher.cc).
    #[test]
    fn the_legacy_daemon_exit_is_restartable() {
        assert_ne!(
            super::EXIT_LEGACY_DAEMON_RUNNING,
            pegboard_core::lock::EXIT_LOCK_HELD
        );
        assert_eq!(super::LEGACY_HOSTED_WAIT, Duration::from_secs(10));
    }

    /// Design R20: through a symbolic link (or a chain of them) on `PATH`, the CLI's own
    /// path is the app's copy, so the daemon it starts is the app's.
    #[test]
    fn a_linked_cli_resolves_to_the_app_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let helpers = tmp.path().join("Pegboard.app/Contents/Helpers");
        std::fs::create_dir_all(&helpers).unwrap();
        let inside = helpers.join("pegboard");
        std::fs::write(&inside, b"").unwrap();
        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        std::os::unix::fs::symlink(&inside, &first).unwrap();
        std::os::unix::fs::symlink(&first, &second).unwrap();
        let want = std::fs::canonicalize(&inside).unwrap();
        assert_eq!(
            pegboard_core::launcher::canonical_exe(second).unwrap(),
            want
        );
        assert!(want.ends_with("Pegboard.app/Contents/Helpers/pegboard"));
    }

    #[test]
    fn limit_exceeded_is_a_usage_exit() {
        assert_eq!(super::exit_code("limit_exceeded"), 2);
        assert_eq!(super::exit_code("argv_rejected"), 2);
        assert_eq!(super::exit_code("timeout"), super::EXIT_FAILURE);
    }

    use super::*;

    #[test]
    fn output_shows_the_primary_value_only() {
        let r = |data: Value| render_output(&json!({ "success": true, "data": data }));
        // Lifecycle and other fields next to the value are left out.
        let noise = json!({ "restarted": false });
        assert_eq!(
            r(json!({ "url": "https://a.test/", "lifecycle": noise })),
            "https://a.test/"
        );
        assert_eq!(r(json!({ "title": "T", "lifecycle": noise })), "T");
        assert_eq!(
            r(json!({ "text": "0", "selector": "#a", "lifecycle": noise })),
            "0"
        );
        assert_eq!(r(json!({ "value": "v", "lifecycle": noise })), "v");
        // An eval result: a string as it is, anything else as JSON.
        assert_eq!(
            r(json!({ "result": "main", "origin": "o", "lifecycle": noise })),
            "main"
        );
        assert_eq!(r(json!({ "result": "", "lifecycle": noise })), "");
        assert_eq!(r(json!({ "result": 42, "lifecycle": noise })), "42");
        assert_eq!(r(json!({ "result": null, "lifecycle": noise })), "null");
        assert_eq!(
            r(json!({ "result": { "a": [1] }, "lifecycle": noise })),
            "{\n  \"a\": [\n    1\n  ]\n}"
        );
        // The result of eval comes before what else it tells.
        assert_eq!(r(json!({ "result": "r", "url": "u", "title": "t" })), "r");
        // Without a primary value: as before.
        assert_eq!(r(json!({ "snapshot": "- a", "refs": {} })), "- a");
        assert_eq!(r(json!({ "only": "one" })), "one");
        assert_eq!(
            r(json!({ "tabs": [], "lifecycle": noise })),
            "{\n  \"lifecycle\": {\n    \"restarted\": false\n  },\n  \"tabs\": []\n}"
        );
        assert_eq!(r(json!("plain")), "plain");
    }

    fn policy(domains: &[&str], private: bool, no_localhost: bool) -> SessionPolicy {
        SessionPolicy {
            allow_domains: domains.iter().map(|d| d.to_string()).collect(),
            allow_private_network: private,
            no_localhost,
            ..SessionPolicy::default()
        }
    }

    #[test]
    fn recording_show_tells_a_possible_human_intervention() {
        let mut a = ActionEntry::human(
            "s_abcdefgh",
            "2026-01-01T00:00:00Z",
            "T1",
            Some("https://a.test/x?q".into()),
            "switched to this tab",
            false,
        );
        a.seq = 7;
        assert_eq!(
            describe_human(&a),
            "7  2026-01-01T00:00:00Z  human: switched to this tab (possibly)  tab T1  https://a.test/x"
        );
    }

    fn summary(id: &str, session: &str) -> RecordingSummary {
        RecordingSummary {
            recording_id: id.into(),
            session_id: session.into(),
            session_name: "demo".into(),
            profile: "default".into(),
            started_at: "2026-01-01T00:00:00Z".into(),
            ended_at: Some("2026-01-01T00:10:00Z".into()),
            running: false,
            keep: false,
            screen: "recorded".into(),
            screen_bytes: 1_500_000,
            total_bytes: 1_600_000,
            commands: 4,
            failed: 0,
            denied: 0,
            human: 0,
        }
    }

    #[test]
    fn sizes_are_decimal() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1500), "1.5 KB");
        assert_eq!(human_size(2_340_000), "2.3 MB");
        assert_eq!(human_size(5_000_000_000), "5.00 GB");
    }

    #[test]
    fn recording_list_lines_and_filters() {
        let a = summary("r_aaaaaaaa", "s_aaaaaaaa");
        let b = RecordingSummary {
            keep: true,
            screen: "pruned".into(),
            failed: 1,
            ..summary("r_bbbbbbbb", "s_bbbbbbbb")
        };
        let c = RecordingSummary {
            running: true,
            ended_at: None,
            screen: "none".into(),
            denied: 2,
            ..summary("r_cccccccc", "s_cccccccc")
        };
        let d = RecordingSummary {
            screen: "capped".into(),
            ..summary("r_dddddddd", "s_dddddddd")
        };
        let list = RecordingList {
            recordings: vec![a, b, c, d],
            total_bytes: 6_400_000,
            kept_bytes: 1_600_000,
        };
        let all = list_lines(&list, &ListFilter::default());
        assert_eq!(
            all,
            vec![
                "r_aaaaaaaa  s_aaaaaaaa  2026-01-01T00:00:00Z  2026-01-01T00:10:00Z  demo  1.6 MB  screen  -  0 failed  0 denied",
                "r_bbbbbbbb  s_bbbbbbbb  2026-01-01T00:00:00Z  2026-01-01T00:10:00Z  demo  1.6 MB  screen pruned  kept  1 failed  0 denied",
                "r_cccccccc  s_cccccccc  2026-01-01T00:00:00Z  running  demo  1.6 MB  no screen  -  0 failed  2 denied",
                "r_dddddddd  s_dddddddd  2026-01-01T00:00:00Z  2026-01-01T00:10:00Z  demo  1.6 MB  screen capped  -  0 failed  0 denied",
                "total 6.4 MB, kept 1.6 MB",
            ]
        );
        let ids = |f: ListFilter| -> Vec<String> {
            list_lines(&list, &f)
                .iter()
                .filter_map(|l| l.split_whitespace().next().filter(|w| w.starts_with("r_")))
                .map(String::from)
                .collect()
        };
        assert_eq!(
            ids(ListFilter {
                failed: true,
                ..ListFilter::default()
            }),
            ["r_bbbbbbbb", "r_cccccccc"]
        );
        assert_eq!(
            ids(ListFilter {
                kept: true,
                ..ListFilter::default()
            }),
            ["r_bbbbbbbb"]
        );
        for session in ["s_cccccccc", "s_cccccccc.sometoken"] {
            assert_eq!(
                ids(ListFilter {
                    session: Some(session.into()),
                    ..ListFilter::default()
                }),
                ["r_cccccccc"]
            );
        }
        assert!(ids(ListFilter {
            session: Some("s_cccccccc".into()),
            kept: true,
            ..ListFilter::default()
        })
        .is_empty());
    }

    #[test]
    fn recording_show_names_the_frames() {
        let target = "A".repeat(32);
        let mut a = ActionEntry {
            seq: 3,
            ts: "t".into(),
            command: "click".into(),
            args: vec!["click".into(), "#a".into()],
            ok: true,
            duration_ms: 12,
            frame_before: Some(format!("{target}/000001.jpg")),
            frame_after: Some(format!("{target}/000002.jpg")),
            ..ActionEntry::default()
        };
        assert_eq!(
            describe_command(&a),
            format!(
                "3  t  click click #a  ok  12ms  frames {target}/000001.jpg / {target}/000002.jpg"
            )
        );
        // Only well-formed names are shown.
        a.frame_before = Some("../../etc/passwd".into());
        a.frame_after = None;
        assert_eq!(
            describe_command(&a),
            "3  t  click click #a  ok  12ms  frames - / -"
        );
        a.frame_before = None;
        assert_eq!(describe_command(&a), "3  t  click click #a  ok  12ms");
    }

    #[test]
    fn prune_lines_tell_each_action() {
        let answer = json!({ "actions": [
            { "action": "delete", "id": "r_aaaaaaaa" },
            { "action": "deleteScreen", "id": "r_bbbbbbbb" },
        ]});
        assert_eq!(
            prune_lines(&answer, false),
            ["deleted r_aaaaaaaa", "deleted the screen of r_bbbbbbbb"]
        );
        assert_eq!(
            prune_lines(&answer, true),
            [
                "would delete r_aaaaaaaa",
                "would delete the screen of r_bbbbbbbb"
            ]
        );
        assert!(prune_lines(&json!({ "actions": [] }), true).is_empty());
    }

    #[test]
    fn only_a_loopback_replay_link_is_opened() {
        let token = "a".repeat(52);
        assert!(is_replay_link(&format!("http://127.0.0.1:4321/r/{token}/")));
        for bad in [
            format!("http://127.0.0.1:4321/r/{token}"),
            format!("https://127.0.0.1:4321/r/{token}/"),
            format!("http://localhost:4321/r/{token}/"),
            format!("http://127.0.0.1:0/r/{token}/"),
            format!("http://127.0.0.1:x/r/{token}/"),
            format!("http://127.0.0.1:4321/r/{token}/x"),
            format!("http://127.0.0.1:4321/r/A{token}/"),
            "http://127.0.0.1:4321/r//".to_string(),
            format!("file:///r/{token}/"),
            format!("-a Calculator http://127.0.0.1:4321/r/{token}/"),
            String::new(),
        ] {
            assert!(!is_replay_link(&bad), "{bad}");
        }
    }

    #[test]
    fn recording_subcommands_parse() {
        use clap::Parser;
        let rec = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
            Cmd::Recording { command } => command,
            _ => panic!("{args:?}"),
        };
        assert!(matches!(
            rec(&["pegboard", "recording", "list", "--session", "s_aaaaaaaa", "--failed", "--kept"]),
            RecordingCmd::List { session: Some(s), failed: true, kept: true } if s == "s_aaaaaaaa"
        ));
        assert!(matches!(
            rec(&["pegboard", "recording", "prune", "--dry-run"]),
            RecordingCmd::Prune { dry_run: true }
        ));
        assert!(matches!(
            rec(&["pegboard", "recording", "open", "r_aaaaaaaa"]),
            RecordingCmd::Open { recording_id } if recording_id == "r_aaaaaaaa"
        ));
        for (word, id) in [
            ("keep", "r_aaaaaaaa"),
            ("unkeep", "r_aaaaaaaa"),
            ("delete", "r_aaaaaaaa"),
        ] {
            let parsed = rec(&["pegboard", "recording", word, id]);
            let got = match parsed {
                RecordingCmd::Keep { recording_id } => ("keep", recording_id),
                RecordingCmd::Unkeep { recording_id } => ("unkeep", recording_id),
                RecordingCmd::Delete { recording_id } => ("delete", recording_id),
                _ => panic!(),
            };
            assert_eq!(got, (word, id.to_string()));
        }
    }

    #[test]
    fn record_is_a_policy_option_of_session_create_and_mcp() {
        use clap::Parser;
        let policy_of = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
            Cmd::Session {
                command: SessionCmd::Create { policy, .. },
            } => policy.checked(),
            Cmd::Mcp { policy, .. } => policy.checked(),
            _ => panic!("{args:?}"),
        };
        assert_eq!(
            policy_of(&[
                "pegboard",
                "session",
                "create",
                "--record",
                "network,console"
            ])
            .record,
            vec![RecordExtra::Network, RecordExtra::Console]
        );
        assert_eq!(
            policy_of(&["pegboard", "mcp", "--record", "console"]).record,
            vec![RecordExtra::Console]
        );
        assert!(policy_of(&["pegboard", "session", "create"])
            .record
            .is_empty());
        assert!(
            Cli::try_parse_from(["pegboard", "session", "create", "--record", "video"]).is_err()
        );
        let line = describe_policy(&SessionPolicy {
            record: vec![RecordExtra::Network, RecordExtra::Console],
            ..SessionPolicy::default()
        });
        assert!(line.ends_with("; record network,console"), "{line}");
        assert!(describe_policy(&SessionPolicy::default()).ends_with("; record -"));
    }

    #[test]
    fn session_info_shows_what_a_person_allowed_apart_from_the_policy() {
        assert_eq!(describe_grants(&[]), None);
        assert_eq!(
            describe_grants(&[ActionClass::State, ActionClass::Upload]).as_deref(),
            Some("allowed for this session by a person: state,upload")
        );
    }

    #[test]
    fn error_line_shows_why_a_command_was_denied() {
        let denied = RpcError {
            code: codes::POLICY_DENIED.into(),
            message: "a person denied this state command".into(),
            data: Some(serde_json::json!({ "reason": "denied", "confirmId": "c" })),
        };
        assert_eq!(
            error_line(&denied),
            "policy_denied: a person denied this state command (reason: denied)"
        );
        // No reason, or not a denial: as it was.
        let plain = RpcError {
            code: codes::POLICY_DENIED.into(),
            message: "eval is not allowed in this session".into(),
            data: None,
        };
        assert_eq!(
            error_line(&plain),
            "policy_denied: eval is not allowed in this session"
        );
        let other = RpcError {
            code: codes::INTERNAL.into(),
            message: "m".into(),
            data: Some(serde_json::json!({ "reason": "x" })),
        };
        assert_eq!(error_line(&other), "internal: m");
    }

    #[test]
    fn policy_line_shows_what_asks() {
        let line = describe_policy(&SessionPolicy::default());
        assert!(
            line.starts_with("policy: allow -; deny -; ask upload,state; "),
            "{line}"
        );
        let line = describe_policy(&SessionPolicy {
            deny: vec![ActionClass::State],
            ..SessionPolicy::default()
        });
        assert!(
            line.starts_with("policy: allow -; deny state; ask upload; "),
            "{line}"
        );
        let line = describe_policy(&SessionPolicy {
            allow: vec![ActionClass::Upload],
            deny: vec![ActionClass::State],
            upload_dir: Some("/up".into()),
            ..SessionPolicy::default()
        });
        assert!(
            line.starts_with("policy: allow upload; deny state; ask -; "),
            "{line}"
        );
    }

    #[test]
    fn address_rules_say_what_is_in_force() {
        // No list: localhost open unless --no-localhost; private closed unless allowed.
        assert_eq!(
            address_rules(&policy(&[], false, false)),
            ("allowed", "blocked")
        );
        assert_eq!(
            address_rules(&policy(&[], true, false)),
            ("allowed", "allowed")
        );
        assert_eq!(
            address_rules(&policy(&[], false, true)),
            ("blocked", "blocked")
        );
        // A list: it alone decides, localhost included.
        assert_eq!(
            address_rules(&policy(&["a.test"], false, false)),
            ("only if listed", "blocked")
        );
        assert_eq!(
            address_rules(&policy(&["a.test"], true, false)),
            ("only if listed", "only if listed")
        );
        let line = describe_policy(&policy(&["a.test"], false, false));
        assert!(line.contains("localhost only if listed"), "{line}");
        assert!(!line.contains("localhost allowed"), "{line}");
    }
}
