//! Starting the browser and its daemon (moved from the CLI so that the relay can do it too,
//! phase 4 design, "코어 변경"). Stock: the daemon is started, and it launches Chrome. Fork: the
//! Pegboard app is opened (`open -b`), and it starts the daemon.

use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use pegboard_protocol::{codes, BrowserStatus, RpcError};
use serde_json::json;

use crate::api::Client;
use crate::lock::DaemonLock;
use crate::paths::{ensure_home, Paths};
use crate::recording::config::RecordingConfig;
use crate::settings::{installed_app, BrowserKind, BrowserSettings, BUNDLE_ID};

const START_TIMEOUT: Duration = Duration::from_secs(20);

fn error(code: &str, message: impl Into<String>) -> RpcError {
    RpcError {
        code: code.to_string(),
        message: message.into(),
        data: None,
    }
}

fn io_failure(what: &str, e: impl std::fmt::Display) -> RpcError {
    error(codes::INTERNAL, format!("{what}: {e}"))
}

pub fn socket_answers(paths: &Paths) -> bool {
    UnixStream::connect(&paths.socket).is_ok()
}

/// Whether some process holds the daemon lock (a daemon is running or starting).
fn lock_is_held(paths: &Paths) -> bool {
    matches!(DaemonLock::try_acquire(paths), Ok(None))
}

/// SIGTERM, then SIGKILL after 10 s, so the daemon can close its browser first.
fn stop_child(child: &mut std::process::Child) {
    // SAFETY: plain syscall on a child process of ours.
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn spawn_daemon(paths: &Paths) -> Result<std::process::Child, RpcError> {
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(paths.home.join("daemon.log"))
        .map_err(|e| io_failure("opening daemon.log", e))?;
    let exe = self_exe().map_err(|e| io_failure("finding the executable", e))?;
    Command::new(exe)
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| io_failure("daemon.log", e))?)
        .stderr(log)
        // Its own process group, so a Ctrl-C in this terminal does not stop it.
        .process_group(0)
        .spawn()
        .map_err(|e| io_failure("starting the daemon", e))
}

/// This executable, symbolic links resolved: a `pegboard` on `PATH` that links to
/// `/Applications/Pegboard.app/Contents/Helpers/pegboard` (design R20) starts the app's own
/// daemon, which finds the app's agent-browser beside it.
pub fn self_exe() -> std::io::Result<std::path::PathBuf> {
    canonical_exe(std::env::current_exe()?)
}

pub fn canonical_exe(exe: std::path::PathBuf) -> std::io::Result<std::path::PathBuf> {
    exe.canonicalize()
}

/// A daemon that answers and is not shutting down.
pub fn daemon_is_usable(paths: &Paths) -> bool {
    Client::connect(paths)
        .and_then(|mut c| c.call::<_, BrowserStatus>("browser.status", json!({})))
        .is_ok_and(|s| !s.stopping)
}

/// Starts the browser and its daemon unless a daemon is usable; `true` when this call
/// started it. A `config.toml` that cannot be used is a usage error, found before anything
/// starts (the daemon checks it again). Stock: the daemon is started, and it launches
/// Chrome. Fork: the Pegboard app is opened, and it starts the daemon.
pub fn browser_start(paths: &Paths) -> Result<bool, RpcError> {
    RecordingConfig::load(paths).map_err(|e| error(codes::INVALID_PARAMS, e))?;
    let settings = BrowserSettings::load(paths).map_err(|e| error(codes::INVALID_PARAMS, e))?;
    ensure_home(paths).map_err(|e| io_failure("creating the pegboard home", e))?;
    match settings.kind {
        BrowserKind::Stock => start_daemon(paths),
        BrowserKind::Fork => start_app(paths),
    }
}

/// The message when the fork is chosen and not installed.
const APP_NOT_FOUND: &str = "Pegboard.app not found; set [browser] kind = \"stock\"";

/// Opens the Pegboard app (`open -b`) unless its daemon is usable, and waits for the daemon
/// it starts to answer.
fn start_app(paths: &Paths) -> Result<bool, RpcError> {
    if daemon_is_usable(paths) {
        return Ok(false);
    }
    if installed_app().is_none() {
        return Err(error(codes::BROWSER_FAILED, APP_NOT_FOUND));
    }
    let opened = Command::new("open")
        .args(["-b", BUNDLE_ID])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| io_failure("running open", e))?;
    if !opened.success() {
        return Err(error(codes::BROWSER_FAILED, APP_NOT_FOUND));
    }
    let deadline = Instant::now() + START_TIMEOUT;
    while !daemon_is_usable(paths) {
        if Instant::now() >= deadline {
            return Err(error(
                codes::BROWSER_FAILED,
                format!(
                    "Pegboard's daemon did not answer within 20 s; see {}",
                    paths.home.join("daemon.log").display()
                ),
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(true)
}

/// Starts the daemon (which launches the browser) unless one is usable.
fn start_daemon(paths: &Paths) -> Result<bool, RpcError> {
    let log_path = paths.home.join("daemon.log");
    let deadline = Instant::now() + START_TIMEOUT;
    let mut child: Option<std::process::Child> = None;
    let mut spawned = false;
    loop {
        if socket_answers(paths) {
            // A daemon that is shutting down is waited out, then replaced.
            if daemon_is_usable(paths) {
                return Ok(spawned);
            }
        } else if !spawned && !lock_is_held(paths) {
            // Nobody serves and nobody is starting (or the one that was has gone): start one.
            child = Some(spawn_daemon(paths)?);
            spawned = true;
        }
        if let Some(c) = child.as_mut() {
            if let Ok(Some(status)) = c.try_wait() {
                // It lost the race to another daemon, which is fine; otherwise it failed.
                if lock_is_held(paths) {
                    child = None;
                } else {
                    return Err(error(
                        codes::BROWSER_FAILED,
                        format!("the daemon exited ({status}); see {}", log_path.display()),
                    ));
                }
            }
        }
        if Instant::now() >= deadline {
            if let Some(c) = child.as_mut() {
                stop_child(c);
            }
            return Err(error(
                codes::BROWSER_FAILED,
                format!(
                    "the daemon did not answer within 20 s; see {}",
                    log_path.display()
                ),
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
