//! The long-running daemon: owns the browser, the proxy, the session manager and the
//! runner, and answers the core API methods (see `api` for the socket).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use pegboard_protocol::{
    codes, ActionClass, BrowserStatus, CommandExecParams, CommandExecResult, Request, Response,
    RpcError, SessionCloseParams, SessionCreateParams, SessionId, SessionInfo, JSONRPC,
};
use rand::RngCore;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use subtle::ConstantTimeEq;
use tokio::sync::{watch, Mutex as AsyncMutex};

use crate::actionlog::{ActionLog, LastCommand, Manifest, SessionLog};
use crate::browser::{find_chrome, test_fork_binary, Browser, BrowserConfig};
use crate::confirm::{confirm_method, confirm_timeout, ConfirmBroker, ConfirmSubscription};
use crate::daemon::run_command;
use crate::downloads::list_files;
use crate::link::BrowserLink;
use crate::paths::{ensure, Paths};
use crate::profiles::{rpc_error, Profiles};
use crate::proxy::server::{LinkUpstream, ProxyServer};
use crate::recording::config::{LiveConfig, RecordingConfig};
use crate::recording::recorder::{Recorder, RecorderOptions};
use crate::recording::replay::remote::recording_method;
use crate::recording::replay::ReplayServer;
use crate::recording::store::RecordingStore;
use crate::runner::{Runner, AGENT_BROWSER_VERSION};
use crate::session::SessionManager;
use crate::ui::history::History;
use crate::ui::{Topic, UiAnswer, UiBackend, UiError, UiNotifier};

/// Time one session may take to close while the daemon shuts down.
const SESSION_CLOSE_LIMIT: Duration = Duration::from_secs(15);

/// How often the retention rules run (besides at start and after each session).
const PRUNE_EVERY: Duration = Duration::from_secs(3600);

/// The prune period: `PEGBOARD_TEST_PRUNE_SECS` (a test hook, with `PEGBOARD_TEST_HOOKS`)
/// or `PRUNE_EVERY`.
fn prune_period(var: Option<&str>) -> Duration {
    match var.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(secs) if secs > 0 => Duration::from_secs(secs),
        _ => PRUNE_EVERY,
    }
}

/// What the daemon keeps per open session.
struct Slot {
    log: SessionLog,
    /// The log's last command, read while a command holds the log.
    last: LastCommand,
    /// Authorizes commands in the session. In memory only: never on disk or in a log.
    token: String,
    /// A close is running.
    closing: AtomicBool,
    /// Commands accepted and not finished yet (running, or waiting for the log).
    busy: AtomicUsize,
    /// When the session was created or its last command ended.
    last_end: Mutex<Instant>,
}

/// How long a session may sit without a command before it is closed.
const DEFAULT_IDLE: Duration = Duration::from_secs(3600);

/// The idle period: `PEGBOARD_TEST_IDLE_SECS` (a test hook, with `PEGBOARD_TEST_HOOKS`, read once when the daemon
/// starts, so only whoever starts the daemon can set it) or an hour.
fn idle_period(var: Option<&str>) -> Duration {
    match var.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(secs) if secs > 0 => Duration::from_secs(secs),
        _ => DEFAULT_IDLE,
    }
}

impl Slot {
    fn new(log: SessionLog, last: LastCommand, token: String) -> Slot {
        Slot {
            log,
            last,
            token,
            closing: AtomicBool::new(false),
            busy: AtomicUsize::new(0),
            last_end: Mutex::new(Instant::now()),
        }
    }

    /// No command is running or waiting, and the last one ended at least `period` ago.
    fn idle_for(&self, period: Duration) -> bool {
        self.busy.load(Ordering::SeqCst) == 0 && self.last_end.lock().unwrap().elapsed() >= period
    }
}

/// A command in flight; the session's idle time counts from when it is dropped.
struct Active<'a>(&'a Slot);

impl<'a> Active<'a> {
    fn begin(slot: &'a Slot) -> Active<'a> {
        slot.busy.fetch_add(1, Ordering::SeqCst);
        Active(slot)
    }
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        *self.0.last_end.lock().unwrap() = Instant::now();
        self.0.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct Daemon {
    paths: Paths,
    browser: Arc<Browser>,
    sessions: SessionManager,
    runner: Arc<Runner>,
    /// Records the sessions' screens.
    recorder: Arc<Recorder>,
    /// The recordings on disk and their retention.
    store: Arc<RecordingStore>,
    /// Serves the replay page (`recording.open`) on stock Chrome; its tokens end with the
    /// daemon. None on the fork: chrome://pegboard shows recordings there (3-3 U18), and the
    /// daemon listens for nothing but the session proxies.
    replay: Option<Arc<ReplayServer>>,
    /// Kept alive for the daemon's lifetime (it serves the session endpoints).
    _proxy: Arc<ProxyServer>,
    /// Commands that ask a person wait here (`confirm.*`).
    confirm: Arc<ConfirmBroker>,
    /// The sessions' live screens for this machine's relay, and who controls their tabs
    /// (`screen.*`, phase 5 S12, S16).
    screen: crate::screen::Screen,
    /// Tells the built-in Pegboard page what changed (fork only).
    ui_notifier: Option<UiNotifier>,
    /// The page's phase 5a methods (remote browsers, the account), answered with the
    /// account role given at start (`set_remote_backend`); none of them is the socket's.
    remote_page: crate::ui::remote::RemotePage,
    /// The page's past decisions, cached per recording.
    history: History,
    /// One settings write at a time.
    settings_lock: tokio::sync::Mutex<()>,
    /// The recording settings in force (the recorder and the store read them).
    recording: LiveConfig,
    /// What `refresh_sync` last read and put in force (one lock around reading and setting).
    sync_memo: Mutex<crate::sync::RulesReader>,
    chrome_version: String,
    /// What the recordings take, as the page's overview says it.
    usage: Arc<crate::ui::usage::UsageMemo>,
    /// This program, its links resolved (`connect` of the page's overview).
    exe: Option<std::path::PathBuf>,
    slots: Mutex<HashMap<SessionId, Arc<Slot>>>,
    /// Set once shutdown begins; new sessions and commands are refused from then on.
    stopping: AtomicBool,
    /// Sessions without a command for this long are closed (unless their policy says
    /// `no_expire`).
    idle: Duration,
    shutdown_done: AsyncMutex<bool>,
    stop: watch::Sender<bool>,
    me: Weak<Daemon>,
}

fn now() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

fn internal(message: impl Into<String>) -> RpcError {
    rpc_error(codes::INTERNAL, message)
}

/// How often the daemon looks for changed rules: 2 s (a test may set
/// `PEGBOARD_TEST_SYNC_MS`).
fn sync_period(test: Option<&str>) -> Duration {
    test.and_then(|v| v.parse::<u64>().ok())
        .filter(|ms| (10..=60_000).contains(ms))
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_secs(2))
}

/// Longest a command may be given.
const MAX_TIMEOUT_MS: u64 = 600_000;

/// `timeout_ms` of `command.exec`: when given, 1 to `MAX_TIMEOUT_MS`.
fn checked_timeout(timeout_ms: Option<u64>) -> Result<(), RpcError> {
    match timeout_ms {
        Some(ms) if ms == 0 || ms > MAX_TIMEOUT_MS => Err(invalid(format!(
            "timeoutMs must be between 1 and {MAX_TIMEOUT_MS}"
        ))),
        _ => Ok(()),
    }
}

/// Longest argv word, whole argv and word count `command.exec` accepts.
pub const MAX_ARGV_WORD_BYTES: usize = 64 * 1024;
pub const MAX_ARGV_TOTAL_BYTES: usize = 256 * 1024;
pub const MAX_ARGV_WORDS: usize = 256;

fn limit_exceeded(message: impl Into<String>) -> RpcError {
    rpc_error(codes::LIMIT_EXCEEDED, message)
}

/// The size of the command line of `command.exec`. The message never quotes a word.
fn checked_argv_size(argv: &[String]) -> Result<(), RpcError> {
    if argv.len() > MAX_ARGV_WORDS {
        return Err(limit_exceeded(format!(
            "a command line has at most {MAX_ARGV_WORDS} words"
        )));
    }
    if argv.iter().any(|w| w.len() > MAX_ARGV_WORD_BYTES) {
        return Err(limit_exceeded(format!(
            "a word of a command line has at most {MAX_ARGV_WORD_BYTES} bytes"
        )));
    }
    if argv.iter().map(String::len).sum::<usize>() > MAX_ARGV_TOTAL_BYTES {
        return Err(limit_exceeded(format!(
            "a command line has at most {MAX_ARGV_TOTAL_BYTES} bytes"
        )));
    }
    Ok(())
}

/// The session's log, locked for one command. Once the session's close has begun nothing
/// is logged any more, so nothing runs either.
async fn begin_command<'a>(
    slot: &'a Slot,
    id: &SessionId,
) -> Result<tokio::sync::MutexGuard<'a, ActionLog>, RpcError> {
    let log = slot.log.lock().await;
    // Checked after the lock: `finish_session` takes the same lock to finalize the recording
    // once `closing` is set, so a command that gets here first is logged before that.
    if slot.closing.load(Ordering::SeqCst) {
        return Err(no_session(id));
    }
    Ok(log)
}

fn invalid(message: impl Into<String>) -> RpcError {
    rpc_error(codes::INVALID_PARAMS, message)
}

/// `$PEGBOARD_EXTENSION`, else `extension/bridge` next to the executable or, in a
/// development build only, in the repository this crate was built from.
pub fn find_extension() -> anyhow::Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = std::env::var_os("PEGBOARD_EXTENSION") {
        candidates.push(PathBuf::from(p));
    } else {
        if let Some(dir) = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .ok()
            .as_deref()
            .and_then(|p| p.parent())
        {
            candidates.push(dir.join("extension/bridge"));
        }
        if let Some(repo) = crate::BUILD_REPO {
            candidates.push(PathBuf::from(repo).join("extension/bridge"));
        }
    }
    candidates
        .iter()
        .find(|p| p.join("manifest.json").is_file())
        .and_then(|p| p.canonicalize().ok())
        .ok_or_else(|| anyhow!("bridge extension not found (looked at {candidates:?})"))
}

/// Parses the params of a request; a missing `params` is treated as an empty object.
fn params<T: DeserializeOwned>(value: &Value) -> Result<T, RpcError> {
    let value = if value.is_null() {
        json!({})
    } else {
        value.clone()
    };
    serde_json::from_value(value).map_err(|e| invalid(format!("bad params: {e}")))
}

/// Session ids arrive through `Deserialize`, which does not check them, and become file and
/// socket names.
fn checked_session(id: &SessionId) -> Result<SessionId, RpcError> {
    SessionId::parse(&id.0).ok_or_else(|| invalid(format!("{:?} is not a session id", id.0)))
}

#[derive(Deserialize)]
struct NameParams {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionIdParams {
    session_id: SessionId,
    #[serde(default)]
    token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FilesGetParams {
    session_id: SessionId,
    #[serde(default)]
    token: Option<String>,
    name: String,
}

/// Unknown fields are refused: a misspelt `keepTabs` would close the tabs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CloseParams {
    session_id: SessionId,
    #[serde(default)]
    keep_tabs: bool,
    #[serde(default)]
    token: Option<String>,
}

/// `session.close_any` (operator use): no token; the socket's owner check is the only check.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CloseAnyParams {
    session_id: SessionId,
    #[serde(default)]
    keep_tabs: bool,
}

/// `session.info_any` (operator use): no token.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InfoAnyParams {
    session_id: SessionId,
}

/// 16 random bytes from the OS generator as 26 lowercase base32 characters.
fn new_token() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let mut out = String::with_capacity(26);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((acc << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn no_session(id: &SessionId) -> RpcError {
    rpc_error(codes::SESSION_NOT_FOUND, format!("no session {}", id.0))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DropPolicyParams {
    session_id: SessionId,
    #[serde(default)]
    token: Option<String>,
    hold_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordTargetParams {
    session_id: SessionId,
    #[serde(default)]
    token: Option<String>,
    target_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TestSettingsParams {
    session_id: SessionId,
    #[serde(default)]
    token: Option<String>,
    recording: crate::ui::settings::RecordingSettings,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetScreenParams {
    session_id: SessionId,
    #[serde(default)]
    token: Option<String>,
    on: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordingParams {
    recording_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeepParams {
    recording_id: String,
    keep: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenParams {
    recording_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeleteParams {
    recording_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PruneParams {
    #[serde(default)]
    dry_run: bool,
}

fn to_value<T: Serialize>(v: T) -> Result<Value, RpcError> {
    serde_json::to_value(v).map_err(|e| internal(e.to_string()))
}

/// How the daemon gets its browser.
pub enum DaemonStart {
    /// The daemon launches the browser and closes it when it ends.
    Launch(BrowserConfig),
    /// The browser launched the daemon (`pegboard daemon --cdp-pipe`) and handed it this
    /// DevTools pipe. The daemon neither launches nor closes it.
    Hosted(BrowserLink),
}

/// The browser `pegboard daemon` launches: the fork when the test variable
/// `PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>` says so (F13), else stock Chrome with the
/// bridge extension.
pub fn launch_config() -> anyhow::Result<BrowserConfig> {
    if let Some(binary) = test_fork_binary() {
        return Ok(BrowserConfig::ForkLaunched { binary });
    }
    Ok(BrowserConfig::Stock {
        chrome: find_chrome()?,
        extension_dir: find_extension()?,
    })
}

/// The refusal of `browser.stop` on a daemon the browser launched: stopping only the daemon
/// would make the browser start it again (F8).
pub const HOSTED_STOP_REFUSED: &str = "this daemon belongs to the Pegboard browser; quit the \
     browser or run `pegboard browser stop`";

/// Whether `browser.stop` may stop the daemon of `browser`.
fn stop_allowed(browser: &Browser) -> Result<(), RpcError> {
    if browser.is_hosted() {
        return Err(invalid(HOSTED_STOP_REFUSED));
    }
    Ok(())
}

/// Returns once the browser has ended: its connection ended (in every configuration: a
/// daemon whose link is gone cannot reconnect its guard, recorder or downloads), or
/// `exited` says so (checked every half second).
async fn browser_ended(link: &BrowserLink, exited: impl Fn() -> bool) {
    let polled = async {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if exited() {
                return;
            }
        }
    };
    tokio::select! {
        _ = link.closed() => {}
        _ = polled => {}
    }
}

impl Daemon {
    /// Starts (or takes over) the browser, the proxy and everything that depends on them.
    pub async fn start(paths: Paths, how: DaemonStart) -> anyhow::Result<Arc<Daemon>> {
        // Before anything is started: a daemon does not run with settings it cannot use.
        let recording = RecordingConfig::load(&paths).map_err(|e| anyhow!(e))?;
        crate::sync::LocalPolicy::load(&paths).map_err(|e| anyhow!(e))?;
        // In force from the start: the local file tightened by the synced settings.
        let recording =
            crate::sync::tighten_recording(&recording, &crate::sync::Synced::load(&paths));
        ensure(&paths)?;
        // Copies of uploads a stopped daemon was asking about (no session of it is left).
        crate::confirm::staging::remove_leftovers(&paths.sessions_dir());
        // First, so a missing or wrong agent-browser fails before a window opens.
        let runner =
            Arc::new(Runner::new(paths.clone()).map_err(|e| anyhow!("{}: {}", e.code, e.message))?);
        runner.cleanup_leftovers();
        let browser = Arc::new(match how {
            DaemonStart::Launch(cfg) => Browser::launch(&paths, &cfg).await?,
            DaemonStart::Hosted(link) => Browser::hosted(&paths, link).await?,
        });
        match Self::assemble(paths, runner, browser.clone(), recording).await {
            Ok(daemon) => Ok(daemon),
            Err(e) => {
                browser.close().await;
                Err(e)
            }
        }
    }

    async fn assemble(
        paths: Paths,
        runner: Arc<Runner>,
        browser: Arc<Browser>,
        recording: RecordingConfig,
    ) -> anyhow::Result<Arc<Daemon>> {
        let version = browser
            .conn
            .send("Browser.getVersion", json!({}), None)
            .await
            .context("asking the browser for its version")?;
        let chrome_version = version["product"].as_str().unwrap_or("unknown").to_string();
        let proxy = Arc::new(
            ProxyServer::start(Arc::new(LinkUpstream {
                link: browser.link.clone(),
            }))
            .await?,
        );
        // While a person controls a session's tab from a remote screen, its clients wait.
        let human_control = Arc::new(crate::screen::HumanControl::default());
        proxy.set_human_control(human_control.clone());
        let profiles = Profiles::load(&paths)?;
        // The settings read at start, then those the Pegboard page saves (`apply_settings`).
        let recording = LiveConfig::new(recording);
        let store = RecordingStore::new(paths.clone(), recording.clone());
        let recorder = Recorder::start(RecorderOptions {
            link: browser.link.clone(),
            agents: browser.agents.clone(),
            config: recording.clone(),
        });
        // Before the sessions: its port is one of pegboard's own, which they never reach.
        let replay = if browser.is_fork() {
            None
        } else {
            Some(ReplayServer::start(paths.clone()).await?)
        };
        let sessions = SessionManager::new(
            browser.clone(),
            proxy.clone(),
            profiles,
            paths.clone(),
            recorder.clone(),
            replay.iter().map(|r| r.port()).collect(),
        );
        let screen = crate::screen::Screen::new(
            human_control,
            Arc::new(crate::screen::LinkCasts {
                link: browser.link.clone(),
                recorder: recorder.clone(),
            }),
        );
        // Once, here: it is what lets the runner tell `tab_gone` from other failures.
        runner.set_session_targets_provider(sessions.targets_fn());
        let (stop, _) = watch::channel(false);
        let idle = idle_period(crate::testenv::var("PEGBOARD_TEST_IDLE_SECS").as_deref());
        let confirm = ConfirmBroker::new(confirm_timeout());
        // The fork's dialog asks a person about account changes and remote confirmations;
        // stock Chrome has none (every account change is refused there).
        let asker: Option<Arc<dyn crate::ui::remote::PersonAsker>> = browser
            .is_fork()
            .then(|| Arc::new(crate::ui::remote::DomainAsker::new(browser.conn.clone())) as Arc<_>);
        // Subscribed before any dialog is shown: no answer is lost.
        let answers = browser.is_fork().then(|| browser.conn.events());
        let daemon = Arc::new_cyclic(|me: &Weak<Daemon>| {
            // The built-in page's requests are answered by this daemon (fork only); until
            // it is assembled they get `internal`.
            let backend: Weak<dyn UiBackend> = me.clone();
            let ui_notifier = browser.serve_ui(backend).map(|(_, notifier)| notifier);
            let notify_me = me.clone();
            let remote_page = crate::ui::remote::RemotePage::new(asker, move |t| {
                if let Some(d) = notify_me.upgrade() {
                    d.changed(&[t]);
                }
            });
            Daemon {
                paths,
                browser,
                sessions,
                runner,
                recorder,
                store,
                replay,
                _proxy: proxy,
                confirm,
                screen,
                ui_notifier,
                remote_page,
                history: History::default(),
                settings_lock: tokio::sync::Mutex::new(()),
                recording,
                sync_memo: Mutex::new(crate::sync::RulesReader::default()),
                chrome_version,
                usage: Arc::default(),
                exe: crate::launcher::self_exe().ok(),
                slots: Mutex::new(HashMap::new()),
                stopping: AtomicBool::new(false),
                idle,
                shutdown_done: AsyncMutex::new(false),
                stop,
                me: me.clone(),
            }
        });
        // A confirmation asked or ended: the page reads them again.
        if daemon.ui_notifier.is_some() {
            let mut notices = daemon.confirm.observe();
            let weak = Arc::downgrade(&daemon);
            tokio::spawn(async move {
                loop {
                    match notices.recv().await {
                        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    }
                    let Some(d) = weak.upgrade() else { return };
                    d.changed(&[Topic::Confirmations]);
                }
            });
        }
        // What a person may allow for the rest of a session depends on its policy.
        let weak = Arc::downgrade(&daemon);
        daemon
            .confirm
            .set_policy_lookup(Arc::new(move |id: &SessionId| {
                weak.upgrade()?.sessions.policy(id).ok()
            }));
        // Which device made a session through the relay: a subscriber scoped to that
        // device answers only those sessions' questions (design 3a-53).
        let weak = Arc::downgrade(&daemon);
        daemon
            .confirm
            .set_origin_lookup(Arc::new(move |id: &SessionId| {
                crate::confirm::relay_device(weak.upgrade()?.sessions.info(id).ok()?.origin)
            }));
        // The fork's domain shows questions in the agent windows while the link lives;
        // stock Chrome has no dialog (only API subscribers answer).
        let _ = daemon.browser.serve_confirmations(&daemon.confirm);
        // The dialog's answers to the page's own questions (account changes, remote
        // confirmations); the broker's are answered above.
        if let Some(mut events) = answers {
            let weak = Arc::downgrade(&daemon);
            let link = daemon.browser.link.clone();
            tokio::spawn(async move {
                loop {
                    let e = tokio::select! {
                        () = link.closed() => return,
                        e = events.recv() => e,
                    };
                    match e {
                        Ok(e) => {
                            let Some(a) = crate::bridge::domain::confirmation_answer(&e) else {
                                continue;
                            };
                            let Some(d) = weak.upgrade() else { return };
                            d.remote_page.on_person_answer(&a.confirm_id, a.answer);
                        }
                        // A lost answer leaves its question unanswered: nothing is signed.
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    }
                }
            });
        }
        // A profile whose download policy could not be set again in time loses its sessions.
        let weak = Arc::downgrade(&daemon);
        daemon
            .sessions
            .on_download_policy_lost(Arc::new(move |context: &str| {
                let Some(d) = weak.upgrade() else { return };
                let context = context.to_string();
                tokio::spawn(async move { d.close_sessions_in(&context).await });
            }));
        // The daemon ends with its browser, or with its connection to it.
        let weak = Arc::downgrade(&daemon);
        let link = daemon.browser.link.clone();
        tokio::spawn(async move {
            let exited = {
                let weak = weak.clone();
                move || weak.upgrade().is_none_or(|d| d.browser.has_exited())
            };
            browser_ended(&link, exited).await;
            if crate::testenv::var("PEGBOARD_TEST_IGNORE_PIPE_EOF").as_deref() == Some("1")
                && weak.upgrade().is_some_and(|d| d.browser.is_hosted())
            {
                // Test-only: a hosted daemon that outlives its pipe, for the browser's
                // SIGTERM after 5 s (e2e_bootstrap).
                eprintln!("pegboard: the connection ended; staying (test hook)");
                return;
            }
            if let Some(d) = weak.upgrade() {
                eprintln!("pegboard: the browser or its connection ended; stopping");
                d.request_stop();
            }
        });
        // Retention: recordings cut off by an earlier daemon get their end, then the rules
        // run; again every prune period (and after each session, `finish_session`).
        let store = daemon.store.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(e) = store.close_orphans() {
                eprintln!("pegboard: closing cut-off recordings: {e}");
            }
            prune_now(&store);
        });
        let weak = Arc::downgrade(&daemon);
        let period = prune_period(crate::testenv::var("PEGBOARD_TEST_PRUNE_SECS").as_deref());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(period).await;
                let Some(d) = weak.upgrade() else { return };
                d.prune_soon();
            }
        });
        // The machine's rules: now, then whenever `config.toml` or `synced.json` changes
        // (phase 5 S7: tightening reaches open sessions at once; loosening applies to them
        // too only where a session asked for it, never beyond what it was created with).
        daemon.refresh_sync(None, true);
        let weak = Arc::downgrade(&daemon);
        let every = sync_period(crate::testenv::var("PEGBOARD_TEST_SYNC_MS").as_deref());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                let Some(d) = weak.upgrade() else { return };
                d.refresh_sync(None, false);
                // Again every round: a close that failed is tried again (review I-2).
                d.end_sessions_the_rules_forbid();
            }
        });
        // Sessions nobody has used for the idle period are closed like `session close` does.
        let weak = Arc::downgrade(&daemon);
        let every = (idle / 4).clamp(Duration::from_millis(100), Duration::from_secs(30));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                let Some(d) = weak.upgrade() else { return };
                d.expire_idle().await;
            }
        });
        Ok(daemon)
    }

    /// Closes the sessions that have been idle for the idle period. A session with a
    /// command in flight is never closed (its idle time starts when the command ends).
    async fn expire_idle(&self) {
        if self.stopping.load(Ordering::SeqCst) {
            return;
        }
        let due: Vec<(SessionId, Arc<Slot>)> = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, slot)| slot.idle_for(self.idle))
            .map(|(id, slot)| (id.clone(), slot.clone()))
            .collect();
        for (id, slot) in due {
            // Shutdown may have begun while an earlier session was closing.
            if self.stopping.load(Ordering::SeqCst) {
                return;
            }
            if matches!(self.sessions.policy(&id), Ok(p) if p.no_expire) {
                continue;
            }
            // Same path as `session close`. The log is what a command holds while it runs
            // and takes before it starts: with it in hand nothing is running, and `busy`
            // shows whether one is on its way to it. Only then is the session marked
            // closing, so a command is either seen here or refused as coming too late.
            let Ok(guard) = slot.log.try_lock() else {
                continue;
            };
            if !slot.idle_for(self.idle) || slot.closing.swap(true, Ordering::SeqCst) {
                continue;
            }
            drop(guard);
            if let Err(e) = self.close_slot(id.clone(), slot, false).await {
                eprintln!(
                    "pegboard: expiring session {}: {}: {}",
                    id.0, e.code, e.message
                );
            }
        }
    }

    /// Closes the open sessions the machine's rules now forbid outright: a session that
    /// allowed the clipboard once the rules forbid it (its profile's clipboard was left
    /// unshielded; security review I3), and one without `--allow-domain` once the rules
    /// require it. Tightening takes effect at once (design 6.4.4).
    fn end_sessions_the_rules_forbid(&self) {
        // The rules as they are now: a session made after a loosening may ask for what
        // they allow again.
        let rules = self.sessions.rules().for_new();
        let ids: Vec<SessionId> = self
            .sessions
            .list()
            .into_iter()
            .filter(|i| {
                (rules.forbid_clipboard && i.policy.allow.contains(&ActionClass::Clipboard))
                    || (rules.require_allow_domain && i.policy.allow_domains.is_empty())
            })
            .map(|i| i.id)
            .collect();
        if ids.is_empty() {
            return;
        }
        let Ok(me) = self.me() else { return };
        tokio::spawn(async move {
            for id in ids {
                let slot = me.slots.lock().unwrap().get(&id).cloned();
                let Some(slot) = slot else { continue };
                if slot.closing.swap(true, Ordering::SeqCst) {
                    continue;
                }
                eprintln!(
                    "pegboard: closing session {}: the machine's rules no longer allow it",
                    id.0
                );
                if let Err(e) = me.close_slot(id.clone(), slot, false).await {
                    eprintln!(
                        "pegboard: closing session {}: {}: {}",
                        id.0, e.code, e.message
                    );
                }
            }
        });
    }

    /// Closes every session of a browser context (its download policy is gone).
    async fn close_sessions_in(&self, context: &str) {
        for id in self.sessions.sessions_in_context(context) {
            let slot = self.slots.lock().unwrap().get(&id).cloned();
            let Some(slot) = slot else { continue };
            if slot.closing.swap(true, Ordering::SeqCst) {
                continue;
            }
            eprintln!(
                "pegboard: closing session {}: its profile's download policy could not be set again",
                id.0
            );
            if let Err(e) = self.close_slot(id.clone(), slot, false).await {
                eprintln!(
                    "pegboard: closing session {}: {}: {}",
                    id.0, e.code, e.message
                );
            }
        }
    }

    /// Asks whoever runs the daemon to end it (`wait_stopped` then returns).
    pub fn request_stop(&self) {
        self.stop.send_replace(true);
    }

    /// Returns when the daemon should end: `browser.stop` was answered or the browser ended.
    pub async fn wait_stopped(&self) {
        let mut rx = self.stop.subscribe();
        let _ = rx.wait_for(|stopped| *stopped).await;
    }

    pub async fn handle(&self, req: Request) -> Response {
        let outcome = self.dispatch(&req.method, &req.params).await;
        let (result, error) = match outcome {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e)),
        };
        Response {
            jsonrpc: JSONRPC.to_string(),
            id: req.id,
            result,
            error,
        }
    }

    async fn dispatch(&self, method: &str, p: &Value) -> Result<Value, RpcError> {
        match method {
            "browser.status" => to_value(self.status()),
            "browser.stop" => {
                stop_allowed(&self.browser)?;
                self.shutdown().await;
                Ok(json!({}))
            }
            // The browser ends, whoever launched it (`pegboard browser stop` on the fork):
            // the sessions close first, then `Browser.close` on the control connection. Not
            // offered over MCP.
            "browser.quit" => {
                self.shutdown().await;
                self.browser.quit().await;
                Ok(json!({}))
            }
            "profile.list" => to_value(self.sessions.list_profiles().await),
            "profile.create" => {
                let p: NameParams = params(p)?;
                to_value(self.sessions.create_profile(&p.name).await?)
            }
            "profile.open" => {
                let p: NameParams = params(p)?;
                self.running()?;
                self.sessions.open_profile(&p.name).await?;
                Ok(json!({}))
            }
            "profile.delete" => {
                let p: NameParams = params(p)?;
                self.sessions.delete_profile(&p.name).await?;
                Ok(json!({}))
            }
            "session.create" => to_value(self.create_session(params(p)?).await?),
            "session.list" => to_value(
                self.sessions
                    .list()
                    .into_iter()
                    .map(|s| with_grants(&self.confirm, s))
                    .collect::<Vec<_>>(),
            ),
            "session.info" => {
                let p: SessionIdParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                to_value(with_grants(&self.confirm, self.sessions.info(&id)?))
            }
            "session.close" => {
                let p: CloseParams = params(p)?;
                to_value(self.close_session(p).await?)
            }
            // Operator methods (`pegboard mcp --operator`): like `session.info` and
            // `session.close` without the token. Whoever reaches the socket is its owner
            // (the same level as `browser.stop`); the CLI does not offer them.
            "session.info_any" => {
                let p: InfoAnyParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.open_slot(&id)?;
                to_value(with_grants(&self.confirm, self.sessions.info(&id)?))
            }
            "session.close_any" => {
                let p: CloseAnyParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                let slot = self.open_slot(&id)?;
                to_value(self.close_open_slot(id, slot, p.keep_tabs).await?)
            }
            "command.exec" => to_value(self.exec(params(p)?).await?),
            // Phase 5 (S12, S14-S16): the live screen of a session for this machine's relay
            // (its `screen` channel decides which device may see and control which
            // session). Never offered over MCP; no CLI command.
            "screen.next" | "screen.input" | "screen.control" => {
                crate::screen::screen_method(&self.screen, &DaemonScreen(self), method, p)
                    .await
                    .unwrap_or_else(|| Err(internal("not a screen method")))
            }
            // Owner methods: answering a person's confirmations from outside the browser
            // (any client of the socket; not offered over MCP, no CLI command).
            // `confirm.subscribe` is served by the API connection itself.
            "confirm.list" | "confirm.respond" => confirm_method(&self.confirm, method, p)
                .unwrap_or_else(|| Err(internal("not a confirmation method"))),
            // Test hook, only when the daemon was started with `PEGBOARD_TEST_HOOKS`: drops
            // the download policy connection of the session's profile and keeps it down for
            // `holdMs`. Needs the session's token; unknown otherwise.
            "test.dropDownloadPolicy" if crate::testenv::hooks() => {
                let p: DropPolicyParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                let hold = Duration::from_millis(p.hold_ms.min(60_000));
                Ok(json!({ "dropped": self.sessions.drop_download_policy_for_test(&id, hold) }))
            }
            // Test hook: tells the recorder that the target is in the session's scope (as the
            // session manager would) and answers whether it attached to it.
            "test.recordTarget" if crate::testenv::hooks() => {
                let p: RecordTargetParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                let recorded = self
                    .recorder
                    .record_target_for_test(&id, &p.target_id)
                    .await;
                Ok(json!({ "recorded": recorded }))
            }
            // Test hook: closes the recorder's browser connection and keeps it closed for
            // `holdMs` (at most a minute). Needs a session's token, like the other hooks.
            "test.dropRecorder" if crate::testenv::hooks() => {
                let p: DropPolicyParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                let hold = Duration::from_millis(p.hold_ms.min(60_000));
                Ok(json!({ "dropped": self.recorder.drop_connection_for_test(hold) }))
            }
            // Test hook: switches the session's screen recording off (no stream, no frames
            // around commands) or on again, to compare command times. Needs the token.
            "test.setScreen" if crate::testenv::hooks() => {
                let p: SetScreenParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                let set = self.recorder.set_screen_for_test(&id, p.on).await;
                Ok(json!({ "set": set }))
            }
            // Test hook: saves the recording settings as the Pegboard page does (stock Chrome
            // has no page): written to config.toml and put in force. Needs a session's
            // token, like the other hooks.
            "test.setSettings" if crate::testenv::hooks() => {
                let p: TestSettingsParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                // The file as it is when the save takes its turn.
                let (config, _) = self
                    .save_settings(p.recording, None)
                    .await
                    .map_err(|e| invalid(format!("{}: {}", e.code, e.message)))?;
                Ok(json!({ "recording": crate::ui::settings::recording_json(&config) }))
            }
            // Test hook: how many virtual connections ride the daemon's one browser
            // connection now. Needs a session's token, like the other hooks.
            "test.linkStats" if crate::testenv::hooks() => {
                let p: SessionIdParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                Ok(json!({ "virtual": self.browser.link.virtual_connections() }))
            }
            // Test hook: the bridge of the session's profile detaches from its worker (a
            // diagnostic of how the worker stops and starts without pegboard holding it).
            "test.detachBridge" if crate::testenv::hooks() => {
                let p: SessionIdParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                Ok(json!({ "detached": self.sessions.detach_bridge_for_test(&id).await }))
            }
            "files.list" => {
                let p: SessionIdParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                to_value(list_files(&self.paths.session_files(&id)))
            }
            // A file of the session's files directory by name (a remote screenshot, design
            // 6.10): a regular file directly inside, links not followed, 5 MiB at most.
            "files.get" => {
                let p: FilesGetParams = params(p)?;
                let id = checked_session(&p.session_id)?;
                self.authorize(&id, p.token.as_deref())?;
                let dir = self.paths.session_files(&id);
                let name = p.name.clone();
                let bytes = tokio::task::spawn_blocking(move || {
                    crate::downloads::read_session_file(&dir, &name, crate::downloads::MAX_FILE_GET)
                })
                .await
                .map_err(|e| internal(e.to_string()))??;
                to_value(pegboard_protocol::FileData {
                    name: p.name,
                    bytes: bytes.len() as u64,
                    data: data_encoding::BASE64.encode(&bytes),
                })
            }
            "recording.list" => {
                let store = self.store.clone();
                let list = tokio::task::spawn_blocking(move || store.list())
                    .await
                    .map_err(|e| internal(e.to_string()))?
                    .map_err(|e| internal(e.to_string()))?;
                to_value(list)
            }
            "recording.get" => {
                let p: RecordingParams = params(p)?;
                let (manifest, actions) = self.store.get(&p.recording_id)?;
                Ok(json!({ "manifest": manifest, "actions": actions }))
            }
            // Phase 5 (S10, S12): a recording's replay model and frames for this machine's
            // relay (its `recording` channel decides which device may read which recording).
            // The same model and frame checks as the built-in page's; never a frame of a
            // screen-off page.
            "recording.model" | "recording.frame" => {
                let paths = self.paths.clone();
                let config = self.recording.get();
                let (method, p) = (method.to_string(), p.clone());
                tokio::task::spawn_blocking(move || {
                    recording_method(&paths, &config, &method, &p)
                        .unwrap_or_else(|| Err(internal("not a recording method")))
                })
                .await
                .map_err(|e| internal(e.to_string()))?
            }
            // Owner method (the CLI only): a link to the replay page of a recording, for the
            // person's own browser.
            "recording.open" => {
                let p: OpenParams = params(p)?;
                // Checks the id and that the recording is there (and not being deleted).
                self.store.get(&p.recording_id)?;
                // The fork: the person's window shows chrome://pegboard/recordings/<id>.
                let Some(replay) = &self.replay else {
                    self.browser
                        .conn
                        .send(
                            "Pegboard.openUi",
                            json!({ "path": format!("recordings/{}", p.recording_id) }),
                            None,
                        )
                        .await
                        .map_err(|e| {
                            internal(format!("could not open the Pegboard page: {e:#}"))
                        })?;
                    return Ok(json!({ "opened": "pegboard" }));
                };
                let (url, expires) = replay.grant(&p.recording_id);
                let expires_at = expires
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap_or_default();
                Ok(json!({ "url": url, "expiresAt": expires_at }))
            }
            // Owner methods: what a person decides about recordings (the CLI, and
            // `pegboard mcp --operator`).
            "recording.keep" => {
                let p: KeepParams = params(p)?;
                let summary = self.store.set_keep(&p.recording_id, p.keep)?;
                self.changed(&[Topic::Recordings]);
                to_value(summary)
            }
            "recording.delete" => {
                let p: DeleteParams = params(p)?;
                let store = self.store.clone();
                tokio::task::spawn_blocking(move || store.delete(&p.recording_id))
                    .await
                    .map_err(|e| internal(e.to_string()))??;
                self.changed(&[Topic::Recordings]);
                Ok(json!({}))
            }
            "recording.prune" => {
                let p: PruneParams = params(p)?;
                let store = self.store.clone();
                let now = time::OffsetDateTime::now_utc();
                let actions = tokio::task::spawn_blocking(move || store.prune(now, p.dry_run))
                    .await
                    .map_err(|e| internal(e.to_string()))?
                    .map_err(|e| internal(e.to_string()))?;
                if !actions.is_empty() {
                    self.changed(&[Topic::Recordings]);
                }
                Ok(json!({ "actions": actions }))
            }
            other => Err(rpc_error(
                codes::UNKNOWN_METHOD,
                format!("unknown method {other:?}"),
            )),
        }
    }

    fn status(&self) -> BrowserStatus {
        status_of(
            &self.browser,
            &self.chrome_version,
            self.sessions.list().len(),
            self.stopping.load(Ordering::SeqCst),
        )
    }

    fn running(&self) -> Result<(), RpcError> {
        if self.stopping.load(Ordering::SeqCst) || self.browser.has_exited() {
            return Err(rpc_error(codes::NOT_RUNNING, "pegboard is shutting down"));
        }
        Ok(())
    }

    fn me(&self) -> Result<Arc<Daemon>, RpcError> {
        self.me.upgrade().ok_or_else(|| internal("daemon is gone"))
    }

    /// Runs in a task of its own: `SessionManager::create` cannot clean up when its future
    /// is dropped, so it must finish even if the requesting connection goes away.
    async fn create_session(&self, p: SessionCreateParams) -> Result<SessionInfo, RpcError> {
        self.running()?;
        let me = self.me()?;
        tokio::spawn(async move { me.create_session_task(p).await })
            .await
            .map_err(|e| internal(format!("session creation failed: {e}")))?
    }

    async fn create_session_task(
        &self,
        mut p: SessionCreateParams,
    ) -> Result<SessionInfo, RpcError> {
        // Judged by the rules as they are on disk now (phase 5 S7).
        self.refresh_sync(None, true);
        p.policy = crate::sync::check_session(&self.sessions.rules().for_new(), &p.policy)?;
        let info = self.sessions.create(p).await?;
        let id = info.id.clone();
        let mut manifest = Manifest::new(
            &info.recording_id,
            &id.0,
            &info.name,
            &info.profile,
            &info.created_at,
            &self.chrome_version,
            AGENT_BROWSER_VERSION,
        );
        manifest.record = info.policy.record.clone();
        manifest.origin = info.origin.clone();
        let (log, manifest, last) = match self.store.open(manifest) {
            Ok(log) => {
                let (manifest, last) = (log.manifest_handle(), log.last_command());
                (Arc::new(AsyncMutex::new(log)), manifest, last)
            }
            Err(e) => {
                self.discard(&id, None, true).await;
                return Err(internal(format!("could not open the action log: {e}")));
            }
        };
        // The screen: when it cannot start, the session goes on without it.
        match self.sessions.context_of(&id) {
            Ok(context) => {
                self.recorder
                    .begin_session(
                        &id,
                        &context,
                        log.clone(),
                        manifest,
                        info.policy.record.clone(),
                    )
                    .await
            }
            Err(e) => eprintln!(
                "pegboard: session {}: the screen is not recorded: {}",
                id.0, e.message
            ),
        }
        let attached = match self.sessions.endpoint(&id) {
            Ok(endpoint) => self.runner.attach(&id, &endpoint).await,
            Err(e) => Err(e),
        };
        if let Err(e) = attached {
            self.discard(&id, Some(log), true).await;
            return Err(e);
        }
        let token = new_token();
        let slot = Arc::new(Slot::new(log.clone(), last, token.clone()));
        // Checked under the lock `shutdown` drains with: a session is either drained by
        // the shutdown or refused here, never left behind.
        let refused = {
            let mut slots = self.slots.lock().unwrap();
            if self.stopping.load(Ordering::SeqCst) {
                true
            } else {
                slots.insert(id.clone(), slot);
                false
            }
        };
        if refused {
            self.discard(&id, Some(log), true).await;
            return Err(rpc_error(codes::NOT_RUNNING, "pegboard is shutting down"));
        }
        self.changed(&[Topic::Sessions, Topic::Recordings]);
        // Rules that tightened while it was being made reach it too (review I-3).
        self.end_sessions_the_rules_forbid();
        Ok(SessionInfo {
            token: Some(token),
            ..info
        })
    }

    /// Takes back a session whose creation failed after the session existed.
    async fn discard(&self, id: &SessionId, log: Option<SessionLog>, close_tabs: bool) {
        let _ = self.runner.detach(id).await;
        self.recorder.end_session(id).await;
        if close_tabs {
            let p = SessionCloseParams {
                session_id: id.clone(),
                keep_tabs: false,
            };
            let _ = self.sessions.close(p).await;
        }
        if let Some(log) = log {
            let _ = self.store.finish(&mut *log.lock().await, &now());
        }
        self.remove_files(id);
    }

    /// The session's files directory goes with the session; the recording stays.
    /// A session nobody was told about (nobody has its token) is closed again.
    async fn discard_undelivered(&self, id: &SessionId) {
        let slot = self.slots.lock().unwrap().remove(id);
        let (Some(slot), Ok(me)) = (slot, self.me()) else {
            return;
        };
        let p = SessionCloseParams {
            session_id: id.clone(),
            keep_tabs: false,
        };
        let _ =
            tokio::spawn(async move { me.finish_session(p, slot.log.clone(), true).await }).await;
    }

    fn remove_files(&self, id: &SessionId) {
        // Copies an upload made for a person's confirmation (its command deletes its own;
        // one still being made when the session closed is caught here or at the next start).
        let _ = std::fs::remove_dir_all(self.paths.session_confirm_dir(id));
        let files = self.paths.session_files(id);
        let _ = std::fs::remove_dir_all(&files);
        if let Some(dir) = files.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }

    /// The session's slot, if `token` is its token. An unknown id, a missing token and a
    /// wrong token are the same error, and the comparison takes the same time.
    fn authorize(&self, id: &SessionId, token: Option<&str>) -> Result<Arc<Slot>, RpcError> {
        let slot = self.slots.lock().unwrap().get(id).cloned();
        let expected = slot.as_ref().map_or("", |s| s.token.as_str());
        let same: bool = token
            .unwrap_or("")
            .as_bytes()
            .ct_eq(expected.as_bytes())
            .into();
        match slot {
            Some(slot) if same => Ok(slot),
            _ => Err(no_session(id)),
        }
    }

    /// The session's slot without a token (operator methods).
    fn open_slot(&self, id: &SessionId) -> Result<Arc<Slot>, RpcError> {
        self.slots
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| no_session(id))
    }

    async fn close_session(&self, p: CloseParams) -> Result<SessionInfo, RpcError> {
        let id = checked_session(&p.session_id)?;
        let slot = self.authorize(&id, p.token.as_deref())?;
        self.close_open_slot(id, slot, p.keep_tabs).await
    }

    async fn close_open_slot(
        &self,
        id: SessionId,
        slot: Arc<Slot>,
        keep_tabs: bool,
    ) -> Result<SessionInfo, RpcError> {
        // One close at a time.
        if slot.closing.swap(true, Ordering::SeqCst) {
            return Err(no_session(&id));
        }
        self.close_slot(id, slot, keep_tabs).await
    }

    /// Closes a session whose slot has `closing` set by the caller.
    async fn close_slot(
        &self,
        id: SessionId,
        slot: Arc<Slot>,
        keep_tabs: bool,
    ) -> Result<SessionInfo, RpcError> {
        let p = SessionCloseParams {
            session_id: id.clone(),
            keep_tabs,
        };
        let me = self.me()?;
        let closed = tokio::spawn(async move {
            let result = me.finish_session(p, slot.log.clone(), true).await;
            // The session leaves the daemon's table once it is closed. If closing failed
            // but the session manager still has it, it stays so that it can be closed
            // again; otherwise it is gone (its recording is finalized) and so is the slot.
            if result.is_ok() || me.sessions.info(&id).is_err() {
                me.slots.lock().unwrap().remove(&id);
            } else {
                slot.closing.store(false, Ordering::SeqCst);
            }
            result
        });
        closed
            .await
            .map_err(|e| internal(format!("closing the session failed: {e}")))?
    }

    /// Stops the session's commands and agent-browser daemon, closes its tabs (unless the
    /// browser is gone), ends its recording and deletes its files.
    async fn finish_session(
        &self,
        p: SessionCloseParams,
        log: SessionLog,
        close_tabs: bool,
    ) -> Result<SessionInfo, RpcError> {
        let id = p.session_id.clone();
        // First: a command waiting for a person holds the session's log, which the close
        // takes below. Its question ends now (`cancelled`), so the command ends and lets go.
        self.confirm.cancel_session(&id);
        // A person's control and the live screen end with the session.
        self.screen.end_session(&id).await;
        if let Err(e) = self.runner.detach(&id).await {
            eprintln!("pegboard: {}: {}", e.code, e.message);
        }
        // Before the tabs close: the settled screen of each tab is written, and the
        // manifest's screen status is final before the log ends (a writer that does not
        // finish within its limit no longer touches the manifest).
        self.recorder.end_session(&id).await;
        let result = if close_tabs {
            self.sessions.close(p).await
        } else {
            self.sessions.info(&id)
        };
        // Downloads no command result told about go to the log before it ends: taken after
        // the close, so one that ended while the session closed is not missed (none is
        // reported once the session is closed).
        let reports = self.sessions.take_download_reports(&id);
        // Taken after `detach` stopped the running command, which releases the lock.
        {
            let mut log = log.lock().await;
            for r in &reports {
                let _ = log.append(r.log_entry(&id));
            }
            if let Err(e) = self.store.finish(&mut log, &now()) {
                eprintln!("pegboard: recording of session {}: {e}", id.0);
            }
        }
        self.remove_files(&id);
        // As `close_slot` judges it: a session the manager still has stays open (it can
        // be closed again) and may be asked again; one that is gone takes its grants along.
        if result.is_ok() || self.sessions.info(&id).is_err() {
            self.confirm.forget_session(&id);
        } else {
            self.confirm.reopen_session(&id);
        }
        self.changed(&[Topic::Sessions, Topic::Recordings]);
        self.prune_soon();
        result
    }

    /// Runs the retention rules on a thread of their own (not while shutting down).
    fn prune_soon(&self) {
        if self.stopping.load(Ordering::SeqCst) {
            return;
        }
        let store = self.store.clone();
        let notifier = self.ui_notifier.clone();
        let usage = self.usage.clone();
        tokio::task::spawn_blocking(move || {
            if prune_now(&store) {
                usage.forget();
                if let Some(n) = notifier {
                    n.notify(Topic::Recordings);
                }
            }
        });
    }

    async fn exec(&self, p: CommandExecParams) -> Result<CommandExecResult, RpcError> {
        self.running()?;
        let id = checked_session(&p.session_id)?;
        let slot = self.authorize(&id, p.token.as_deref())?;
        checked_timeout(p.timeout_ms)?;
        checked_argv_size(&p.argv)?;
        // A person controls the session's tab from a remote screen: the agent waits (S16).
        self.screen.control.check_agent(&id)?;
        // Counted from here, so the session is not closed for idleness under the command.
        let _active = Active::begin(&slot);
        // One command at a time per session; other sessions are not held up.
        let mut log = begin_command(&slot, &id).await?;
        // Again: a person may have taken control while this waited for the command before.
        self.screen.control.check_agent(&id)?;
        let result = run_command(
            &self.sessions,
            &self.runner,
            &self.paths,
            &self.confirm,
            &mut log,
            &id,
            &p.argv,
            p.timeout_ms,
        )
        .await;
        if matches!(&result, Err(e) if e.code == codes::TIMEOUT) {
            // The agent-browser daemon may still be busy with the command; the next one
            // starts a fresh daemon.
            self.runner.kill_daemon(&id);
        }
        // Its last command and its recording changed.
        self.changed(&[Topic::Sessions, Topic::Recordings]);
        result
    }

    /// Closes every session, then the browser if the daemon launched it. Safe to call more
    /// than once.
    pub async fn shutdown(&self) {
        // Before anything waits: commands waiting for a person end at once.
        self.confirm.cancel_all();
        let mut done = self.shutdown_done.lock().await;
        if *done {
            return;
        }
        *done = true;
        stop_taking_requests(&self.stopping, self.replay.as_deref());
        let slots: Vec<(SessionId, Arc<Slot>)> = self.slots.lock().unwrap().drain().collect();
        let browser_alive = !self.browser.has_exited();
        for (id, slot) in slots {
            let log = slot.log.clone();
            let p = SessionCloseParams {
                session_id: id,
                keep_tabs: false,
            };
            let finish = self.finish_session(p, log, browser_alive);
            let _ = tokio::time::timeout(SESSION_CLOSE_LIMIT, finish).await;
        }
        self.browser.close().await;
    }
}

/// The daemon as the screen methods see it: open sessions' tabs, and their action logs.
struct DaemonScreen<'a>(&'a Daemon);

impl crate::screen::ScreenSessions for DaemonScreen<'_> {
    fn targets(&self, id: &SessionId) -> Result<Vec<String>, RpcError> {
        let slot = self.0.open_slot(id)?;
        if slot.closing.load(Ordering::SeqCst) {
            return Err(no_session(id));
        }
        Ok(self.0.sessions.info(id)?.targets)
    }

    fn log_input(&self, id: &SessionId, target: &str, inputs: Vec<crate::actionlog::HumanInput>) {
        if let Ok(slot) = self.0.open_slot(id) {
            crate::screen::write_inputs(slot.log.clone(), id, target, inputs);
        }
    }
}

/// What a person allowed for the rest of the session, beside its (fixed) policy.
fn with_grants(confirm: &ConfirmBroker, info: SessionInfo) -> SessionInfo {
    SessionInfo {
        allowed_for_session: confirm.granted(&info.id),
        ..info
    }
}

/// The first step of shutting down: new sessions and commands are refused, and no replay
/// link outlives the daemon.
fn stop_taking_requests(stopping: &AtomicBool, replay: Option<&ReplayServer>) {
    stopping.store(true, Ordering::SeqCst);
    if let Some(replay) = replay {
        replay.revoke_all();
    }
}

/// The retention rules, now; what was done goes to daemon.log.
/// Runs the retention rules; whether they changed anything.
fn prune_now(store: &RecordingStore) -> bool {
    match store.prune(time::OffsetDateTime::now_utc(), false) {
        Ok(done) => {
            let any = !done.is_empty();
            for action in done {
                eprintln!("pegboard: retention: {action:?}");
            }
            any
        }
        Err(e) => {
            eprintln!("pegboard: retention: {e}");
            false
        }
    }
}

#[async_trait::async_trait]
impl crate::api::Handler for Daemon {
    async fn handle(&self, req: Request) -> Response {
        Daemon::handle(self, req).await
    }

    fn request_stop(&self) {
        Daemon::request_stop(self)
    }

    fn confirm_subscription(
        &self,
        scope: crate::confirm::ConfirmScope,
    ) -> Result<ConfirmSubscription, RpcError> {
        self.confirm.subscribe_to(scope)
    }

    async fn delivery_failed(&self, req: &Request, resp: &Response) {
        if req.method == "session.create" {
            if let Some(info) = resp
                .result
                .clone()
                .and_then(|r| serde_json::from_value::<SessionInfo>(r).ok())
            {
                self.discard_undelivered(&info.id).await;
            }
        }
    }
}

/// `browser.status`: the browser, and this daemon's version.
fn status_of(
    browser: &Browser,
    chrome_version: &str,
    sessions: usize,
    stopping: bool,
) -> BrowserStatus {
    BrowserStatus {
        running: !browser.has_exited(),
        pid: Some(browser.pid),
        chrome_version: Some(chrome_version.to_string()),
        sessions,
        stopping,
        hosted: browser.is_hosted(),
        version: crate::version().to_string(),
    }
}

/// `sessions.*` of the page: one session id.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UiSessionParams {
    session_id: SessionId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UiFrameParams {
    recording_id: String,
    name: String,
    /// A relay's member ID for a remote recording's frame (phase 5 S11); absent or
    /// `local`: this machine's.
    #[serde(default)]
    browser: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UiPolicyParams {
    policy: crate::ui::policy::PolicyEdit,
    expected_version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UiSettingsParams {
    recording: crate::ui::settings::RecordingSettings,
    expected_version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UiNoParams {}

/// Each class's default verdict (`allow`, `ask`, `deny`), for the page's policy table.
fn class_defaults() -> Value {
    use crate::policy::{class_default, ClassDefault};
    let mut out = serde_json::Map::new();
    for class in pegboard_protocol::ActionClass::ALL {
        let word = match class_default(class) {
            ClassDefault::Allow => "allow",
            ClassDefault::Ask => "ask",
            ClassDefault::Deny => "deny",
        };
        out.insert(class.as_str().to_string(), json!(word));
    }
    Value::Object(out)
}

/// The page's params as `T` (unknown fields refused).
fn ui_params<T: DeserializeOwned>(p: Value) -> Result<T, UiError> {
    serde_json::from_value(p).map_err(|e| UiError::bad_params(format!("bad params: {e}")))
}

fn ui_json<T: Serialize>(v: T) -> Result<UiAnswer, UiError> {
    serde_json::to_value(v)
        .map(UiAnswer::Json)
        .map_err(|e| UiError::internal(e.to_string()))
}

/// A blocking job of the page's (the store, files), off the async threads.
async fn ui_blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, UiError> + Send + 'static,
) -> Result<T, UiError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| UiError::internal(e.to_string()))?
}

impl Daemon {
    /// Tells the built-in page's open tabs to read these again (fork only).
    fn changed(&self, topics: &[Topic]) {
        if topics.contains(&Topic::Recordings) {
            self.usage.forget();
        }
        if let Some(n) = &self.ui_notifier {
            for t in topics {
                n.notify(*t);
            }
        }
    }

    async fn ui_call(&self, method: &str, p: Value) -> Result<UiAnswer, UiError> {
        match method {
            "overview" => {
                let _: UiNoParams = ui_params(p)?;
                let store = self.store.clone();
                let usage = self.usage.clone();
                let (total, kept) = ui_blocking(move || {
                    usage
                        .get(Instant::now, || store.usage())
                        .map_err(|e| UiError::internal(e.to_string()))
                })
                .await?;
                let open = self.sessions.list().into_iter();
                let sessions = crate::ui::sessions_as_shown(
                    open.map(|s| with_grants(&self.confirm, s)).collect(),
                    |id| self.slots.lock().unwrap().get(id)?.last.get(),
                )?;
                // The cards say what the dialog says: the profile's directory (U20).
                let pending = crate::ui::pending_as_shown(self.confirm.pending());
                ui_json(json!({
                    "status": self.status(),
                    "sessions": sessions,
                    "pending": pending,
                    // Remote confirmations (phase 5 S13), each with `remote {relay, relayName}`.
                    "remotePending": self.remote_page.pending_cards(),
                    "storage": { "totalBytes": total, "keptBytes": kept },
                    "classDefaults": class_defaults(),
                    "connect": crate::ui::connect::connect(
                        self.exe.as_deref(),
                        &self.sessions.rules().for_new(),
                    ),
                }))
            }
            "recordings.list" => {
                let p: crate::ui::ListParams = ui_params(p)?;
                let store = self.store.clone();
                let list =
                    ui_blocking(move || store.list().map_err(|e| UiError::internal(e.to_string())))
                        .await?;
                crate::ui::recordings_page(list, &p).map(UiAnswer::Json)
            }
            "recordings.get" => {
                let p: RecordingParams = ui_params(p)?;
                let paths = self.paths.clone();
                ui_blocking(move || {
                    crate::recording::replay::model_json(&paths, &p.recording_id)
                        .map(UiAnswer::Json)
                        .map_err(|e| match e.kind() {
                            std::io::ErrorKind::NotFound
                            | std::io::ErrorKind::InvalidInput
                            | std::io::ErrorKind::InvalidData => {
                                UiError::not_found("no such recording")
                            }
                            _ => UiError::internal(e.to_string()),
                        })
                })
                .await
            }
            "recordings.frame" => {
                let p: UiFrameParams = ui_params(p)?;
                if let Some(browser) = p
                    .browser
                    .as_deref()
                    .filter(|b| *b != crate::ui::remote::LOCAL)
                {
                    // In memory only (S11): never this device's disk.
                    return self
                        .remote_page
                        .frame(browser, &p.recording_id, &p.name)
                        .await
                        .map(UiAnswer::Bytes);
                }
                let paths = self.paths.clone();
                ui_blocking(move || {
                    crate::ui::read_frame(&paths, &p.recording_id, &p.name).map(UiAnswer::Bytes)
                })
                .await
            }
            "recordings.keep" => {
                let p: KeepParams = ui_params(p)?;
                let summary = self
                    .store
                    .set_keep(&p.recording_id, p.keep)
                    .map_err(UiError::from_rpc)?;
                self.changed(&[Topic::Recordings]);
                ui_json(summary)
            }
            "recordings.delete" => {
                let p: DeleteParams = ui_params(p)?;
                let store = self.store.clone();
                ui_blocking(move || store.delete(&p.recording_id).map_err(UiError::from_rpc))
                    .await?;
                self.changed(&[Topic::Recordings]);
                ui_json(json!({}))
            }
            "confirmations.history" => {
                let _: UiNoParams = ui_params(p)?;
                let me = self.me().map_err(UiError::from_rpc)?;
                let mut decisions = ui_blocking(move || {
                    me.history
                        .list(&me.paths)
                        .map_err(|e| UiError::internal(e.to_string()))
                })
                .await?;
                for d in &mut decisions {
                    d.session_name = crate::ui::shown_name(&d.session_name);
                }
                ui_json(json!({ "decisions": decisions }))
            }
            "confirmations.respond" => crate::ui::respond(&self.confirm, p),
            "sessions.tabs" => {
                let p: UiSessionParams = ui_params(p)?;
                let id = checked_session(&p.session_id).map_err(UiError::from_rpc)?;
                let info = self.sessions.info(&id).map_err(UiError::from_rpc)?;
                ui_json(json!({ "targetIds": info.targets, "profile": info.profile }))
            }
            "sessions.close" => {
                let p: UiSessionParams = ui_params(p)?;
                let id = checked_session(&p.session_id).map_err(UiError::from_rpc)?;
                let slot = self.open_slot(&id).map_err(UiError::from_rpc)?;
                let info = self
                    .close_open_slot(id, slot, false)
                    .await
                    .map_err(UiError::from_rpc)?;
                ui_json(info)
            }
            "settings.get" => {
                let _: UiNoParams = ui_params(p)?;
                let paths = self.paths.clone();
                let (config, version) =
                    ui_blocking(move || crate::ui::settings::get(&paths)).await?;
                // In force: what the recorder and the store use now. It differs from the file
                // only after a hand edit (the file is read at start and when saved here).
                let in_force = self.recording.get();
                ui_json(json!({
                    "recording": crate::ui::settings::recording_json(&config),
                    "version": version,
                    "inForce": crate::ui::settings::recording_json(&in_force),
                    "fileMatches": *in_force == config,
                    "policyDefaults": pegboard_protocol::SessionPolicy::default(),
                    "classDefaults": class_defaults(),
                    "status": self.status(),
                }))
            }
            "settings.set" => {
                let p: UiSettingsParams = ui_params(p)?;
                let (config, version) = self
                    .save_settings(p.recording, Some(p.expected_version))
                    .await?;
                ui_json(json!({
                    "recording": crate::ui::settings::recording_json(&config),
                    "version": version,
                }))
            }
            "policy.local.get" => {
                let _: UiNoParams = ui_params(p)?;
                let paths = self.paths.clone();
                let (policy, version) = ui_blocking(move || crate::ui::policy::get(&paths)).await?;
                ui_json(json!({
                    "policy": crate::ui::policy::policy_json(&policy),
                    "version": version,
                    "classDefaults": class_defaults(),
                }))
            }
            "policy.local.set" => {
                let p: UiPolicyParams = ui_params(p)?;
                let (policy, version) = crate::ui::policy::save(
                    &self.settings_lock,
                    &self.paths,
                    p.policy,
                    p.expected_version,
                    || self.refresh_sync(None, true),
                )
                .await?;
                self.changed(&[Topic::Settings]);
                ui_json(json!({
                    "policy": crate::ui::policy::policy_json(&policy),
                    "version": version,
                }))
            }
            m if crate::ui::remote::handles(m) => self.remote_page.call(m, p).await,
            _ => Err(UiError::bad_params("unknown method")),
        }
    }

    /// The account role of this device (phase 5 S2), when it is in an account: the page's
    /// remote and account methods answer from now on, and remote confirmations are shown.
    pub fn set_remote_backend(&self, backend: Arc<dyn crate::ui::remote::RemoteBackend>) {
        self.remote_page.set_backend(backend);
    }

    /// Writes the recording settings (`settings.set`, one at a time).
    async fn save_settings(
        &self,
        new: crate::ui::settings::RecordingSettings,
        expected_version: Option<String>,
    ) -> Result<(RecordingConfig, String), UiError> {
        let saved = crate::ui::settings::save(
            &self.settings_lock,
            &self.paths,
            new,
            expected_version,
            |config| self.apply_settings(config),
        )
        .await?;
        self.changed(&[Topic::Settings]);
        Ok(saved)
    }

    /// Puts saved recording settings in force (3-3 design U19): the recorder closes what
    /// they close at once and opens what they open from the next navigation; shorter
    /// retention prunes now; a new per-recording limit counts from the next recording.
    fn apply_settings(&self, new: RecordingConfig) {
        self.refresh_sync(Some(new), true);
    }

    /// Reads the machine's rules again (`config.toml`'s `[policy]` and `[recording]`, and
    /// `synced.json`) when either file changed or `force`, and puts the tightened result in
    /// force. `local_recording`: the recording settings just saved (instead of the file's).
    /// A file that does not read keeps what is in force (and says so).
    fn refresh_sync(&self, local_recording: Option<RecordingConfig>, force: bool) {
        // Reading and putting in force under one lock: a slower caller cannot put older
        // rules over newer ones (security review I2).
        let mut memo = self.sync_memo.lock().unwrap();
        let in_force = (*self.recording.get()).clone();
        let open = !self.sessions.list().is_empty();
        // A loosening that waited for the open sessions: now that none is open.
        let force = force || (memo.loosening_waits && !open);
        let Some((rules, new)) = memo.read(&self.paths, local_recording, &in_force, force, open)
        else {
            return;
        };
        let forbid = (rules.forbid_clipboard, rules.require_allow_domain);
        if self.sessions.rules().set(rules) {
            self.changed(&[Topic::Settings]);
        }
        if forbid.0 || forbid.1 {
            self.end_sessions_the_rules_forbid();
        }
        // Still under the lock: the recording settings are put in force in reading order too.
        if *self.recording.get() == new {
            return;
        }
        // The recorder puts them in force (its LiveConfig is `self.recording`) under its
        // state lock: what they close closes at once (3-3 U19).
        let old = self.recorder.apply_settings(new.clone());
        if new.max_age_days < old.max_age_days || new.max_total_gb < old.max_total_gb {
            self.prune_soon();
        }
        drop(memo);
    }
}

#[async_trait::async_trait]
impl UiBackend for Daemon {
    async fn call(&self, method: &str, params: Value) -> Result<UiAnswer, UiError> {
        self.ui_call(method, params).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn browser_status_carries_the_daemon_version() {
        let home = tempfile::tempdir().unwrap();
        let paths = crate::paths::paths_in(home.path());
        let (link, mut fake) = crate::link::fake::FakeBrowser::start();
        let start = tokio::spawn(async move { Browser::hosted(&paths, link).await });
        for (method, result) in [
            ("Pegboard.claim", json!({})),
            ("Pegboard.getProfiles", json!({ "profiles": [] })),
            ("Target.getTargets", json!({ "targetInfos": [] })),
        ] {
            let m = fake.next().await;
            assert_eq!(m["method"], method, "{m}");
            fake.answer(&m, result);
        }
        let browser = start.await.unwrap().unwrap();
        let status = status_of(&browser, "156.0.8078.109", 2, false);
        assert_eq!(status.version, crate::version());
        assert!(status.hosted);
        assert_eq!(status.sessions, 2);
        let wire = serde_json::to_value(&status).unwrap();
        assert_eq!(wire["version"], crate::version());
        // A daemon older than 3c says nothing: the field is empty, not an error.
        let mut old = wire.clone();
        old.as_object_mut().unwrap().remove("version");
        let old: BrowserStatus = serde_json::from_value(old).unwrap();
        assert_eq!(old.version, "");
    }

    /// A daemon the browser launched does not stop on `browser.stop` (the browser would only
    /// start it again, F8): the refusal says how to end the browser instead. The status
    /// tells a client that the daemon is hosted.
    #[tokio::test]
    async fn hosted_daemon_refuses_browser_stop() {
        let home = tempfile::tempdir().unwrap();
        let paths = crate::paths::paths_in(home.path());
        let (link, mut fake) = crate::link::fake::FakeBrowser::start();
        let start = tokio::spawn(async move { Browser::hosted(&paths, link).await });
        for (method, result) in [
            ("Pegboard.claim", json!({})),
            ("Pegboard.getProfiles", json!({ "profiles": [] })),
            ("Target.getTargets", json!({ "targetInfos": [] })),
        ] {
            let m = fake.next().await;
            assert_eq!(m["method"], method, "{m}");
            fake.answer(&m, result);
        }
        let browser = start.await.unwrap().unwrap();
        assert!(browser.is_hosted());
        let e = stop_allowed(&browser).unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        assert!(
            e.message.contains("belongs to the Pegboard browser")
                && e.message.contains("pegboard browser stop"),
            "{}",
            e.message
        );
        // Nothing was asked of the browser.
        fake.quiet().await;
    }

    /// The daemon's stop path follows its link: when the physical connection ends (pipe EOF,
    /// websocket gone), `browser_ended` returns and the daemon is asked to stop, in every
    /// configuration, even when the browser process looks alive.
    #[tokio::test]
    async fn the_daemon_stops_when_its_link_ends() {
        let (link, mut fake) = crate::link::fake::FakeBrowser::start();
        let ended = tokio::spawn({
            let link = link.clone();
            async move { browser_ended(&link, || false).await }
        });
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(!ended.is_finished(), "ended while the link was up");
        fake.disconnect();
        tokio::time::timeout(Duration::from_secs(3), ended)
            .await
            .expect("the link's end was not seen")
            .unwrap();
        // The browser process ending is seen too, with the link up.
        let (link, _fake) = crate::link::fake::FakeBrowser::start();
        tokio::time::timeout(Duration::from_secs(3), browser_ended(&link, || true))
            .await
            .expect("the browser's exit was not seen");
    }

    #[test]
    fn misspelt_fields_of_create_and_close_are_invalid_params() {
        let e = params::<SessionCreateParams>(&json!({"policy": {"denny": ["eval"]}}))
            .err()
            .unwrap();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        let e = params::<SessionCreateParams>(&json!({"policy": {"allow_domains": ["a.test"]}}))
            .err()
            .unwrap();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        let e = params::<CloseParams>(&json!({"sessionId": "s_abcdefgh", "keepTab": true}))
            .err()
            .unwrap();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        assert!(
            params::<CloseParams>(&json!({"sessionId": "s_abcdefgh", "keepTabs": true})).is_ok()
        );
        // The operator methods take no token, and refuse one rather than ignore it.
        for bad in [
            json!({"sessionId": "s_abcdefgh", "keepTab": true}),
            json!({"sessionId": "s_abcdefgh", "token": "t"}),
        ] {
            let e = params::<CloseAnyParams>(&bad).err().unwrap();
            assert_eq!(e.code, codes::INVALID_PARAMS, "{bad}");
        }
        assert!(params::<CloseAnyParams>(&json!({"sessionId": "s_abcdefgh"})).is_ok());
        let e = params::<InfoAnyParams>(&json!({"sessionId": "s_abcdefgh", "token": "t"}))
            .err()
            .unwrap();
        assert_eq!(e.code, codes::INVALID_PARAMS);
    }

    /// The page's methods are answered only over the `Pegboard` domain (`ui_call`), never by
    /// the socket's dispatch, which falls back to `unknown_method` for them (the real
    /// daemon is asked in e2e_recording `socket_does_not_offer_ui_methods`).
    #[test]
    fn socket_does_not_offer_ui_methods() {
        let src = include_str!("service.rs");
        let start = src.find("    async fn dispatch(").unwrap();
        let end = start + src[start..].find("\n    fn status(").unwrap();
        let dispatch = &src[start..end];
        for (m, _) in crate::ui::methods::METHODS {
            assert!(
                !dispatch.contains(&format!("\"{m}\"")),
                "{m} in the socket's dispatch"
            );
        }
        // Of the page's code, only the settings save (the test hook) is reachable.
        let rest = dispatch.replace("crate::ui::settings::recording_json", "");
        let rest = rest.replace("save_settings(", "");
        for word in [
            "ui_call",
            "UiBackend",
            "ui::",
            "methods::",
            "lookup(",
            "UiError",
        ] {
            assert!(!rest.contains(word), "{word} in the socket's dispatch");
        }
        assert!(dispatch.contains("codes::UNKNOWN_METHOD"));
    }

    /// Phase 5 (S2, S38): what a viewing device does with remote browsers and the account
    /// is the page's alone; the socket's dispatch names none of it, and no remote or account
    /// code is reachable from it.
    #[test]
    fn socket_offers_no_viewer_methods() {
        let src = include_str!("service.rs");
        let start = src.find("    async fn dispatch(").unwrap();
        let end = start + src[start..].find("\n    fn status(").unwrap();
        let dispatch = &src[start..end];
        for prefix in [
            "\"remote.",
            "\"account.",
            "\"assist.viewer.",
            "\"settings.sync.",
            "\"policy.local.",
        ] {
            assert!(
                !dispatch.contains(prefix),
                "{prefix} in the socket's dispatch"
            );
        }
        for word in ["pegboard_remote", "acctkey", "KeyStore", "sync::publish"] {
            assert!(!dispatch.contains(word), "{word} in the socket's dispatch");
        }
    }

    #[test]
    fn oversized_argv_is_refused() {
        let words = |n: usize, len: usize| vec!["a".repeat(len); n];
        assert!(checked_argv_size(&words(1, MAX_ARGV_WORD_BYTES)).is_ok());
        assert!(checked_argv_size(&words(MAX_ARGV_WORDS, 1)).is_ok());
        assert!(checked_argv_size(&words(4, MAX_ARGV_TOTAL_BYTES / 4)).is_ok());
        for bad in [
            words(1, MAX_ARGV_WORD_BYTES + 1),
            words(MAX_ARGV_WORDS + 1, 1),
            // Each word fits, the whole does not.
            words(5, MAX_ARGV_TOTAL_BYTES / 4),
            words(4, MAX_ARGV_TOTAL_BYTES / 4 + 1),
        ] {
            let e = checked_argv_size(&bad).unwrap_err();
            assert_eq!(e.code, codes::LIMIT_EXCEEDED);
            assert!(
                e.message.len() < 200,
                "the message does not quote the words"
            );
        }
    }

    #[test]
    fn idle_period_comes_from_the_test_variable_or_is_an_hour() {
        assert_eq!(idle_period(None), Duration::from_secs(3600));
        assert_eq!(idle_period(Some("2")), Duration::from_secs(2));
        for bad in ["", "0", "-1", "soon"] {
            assert_eq!(idle_period(Some(bad)), Duration::from_secs(3600), "{bad}");
        }
    }

    #[test]
    fn a_session_with_a_command_in_flight_is_not_idle() {
        let tmp = tempfile::tempdir().unwrap();
        let slot = slot(tmp.path());
        let period = Duration::from_millis(50);
        assert!(!slot.idle_for(period), "just created");
        std::thread::sleep(Duration::from_millis(80));
        assert!(slot.idle_for(period));
        {
            let _active = Active::begin(&slot);
            std::thread::sleep(Duration::from_millis(80));
            assert!(!slot.idle_for(period), "a command is running");
        }
        // The idle time starts when the command ends.
        assert!(!slot.idle_for(period));
        std::thread::sleep(Duration::from_millis(80));
        assert!(slot.idle_for(period));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutting_down_ends_the_replay_links() {
        use crate::recording::replay::model::testkit::{command, plant};
        use std::io::{Read, Write};
        let tmp = tempfile::tempdir().unwrap();
        let paths = crate::paths::paths_in(tmp.path());
        plant(
            &paths,
            "r_aaaaaaaa",
            &[command(1, 1, "get", true, None)],
            &[],
        );
        let replay = ReplayServer::start(paths).await.unwrap();
        let (url, _) = replay.grant("r_aaaaaaaa");
        let port = replay.port();
        let path = url[url.find("/r/").unwrap()..].to_string();
        let status = |path: &str| {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(
                s,
                "GET {path}data HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
            )
            .unwrap();
            let mut all = String::new();
            s.read_to_string(&mut all).unwrap();
            all[9..12].to_string()
        };
        assert_eq!(status(&path), "200");
        let stopping = AtomicBool::new(false);
        stop_taking_requests(&stopping, Some(&replay));
        assert!(stopping.load(Ordering::SeqCst));
        assert_eq!(status(&path), "404");
    }

    #[tokio::test(start_paused = true)]
    async fn session_info_shows_what_a_person_allowed_beside_the_policy() {
        use crate::confirm::{ConfirmAsk, CONFIRM_TIMEOUT};
        use pegboard_protocol::{
            ActionClass, ConfirmAnswer, ConfirmBy, ConfirmRespondParams, SessionPolicy,
            SessionState,
        };
        let broker = ConfirmBroker::new(CONFIRM_TIMEOUT);
        let _sub = broker.subscribe().unwrap();
        let id = SessionId("s_abcdefgh".into());
        let info = SessionInfo {
            id: id.clone(),
            name: "demo".into(),
            profile: "default".into(),
            tab_group_id: 1,
            targets: Vec::new(),
            state: SessionState::Active,
            recording_id: "r_abcdefgh".into(),
            created_at: now(),
            last_activity_at: now(),
            token: None,
            policy: SessionPolicy::default(),
            allowed_for_session: Vec::new(),
            origin: None,
        };
        assert!(with_grants(&broker, info.clone())
            .allowed_for_session
            .is_empty());
        let asking = {
            let b = broker.clone();
            let id = id.clone();
            tokio::spawn(async move {
                b.ask(ConfirmAsk {
                    session_id: id,
                    session_name: "demo".into(),
                    profile: "default".into(),
                    class: ActionClass::State,
                    details: Vec::new(),
                    offer_allow_for_session: true,
                    place: None,
                })
                .await
            })
        };
        let confirm_id = loop {
            tokio::task::yield_now().await;
            if let Some(r) = broker.pending().pop() {
                break r.confirm_id;
            }
        };
        broker
            .respond(
                &ConfirmRespondParams {
                    confirm_id,
                    answer: ConfirmAnswer::AllowForSession,
                },
                ConfirmBy::Api,
            )
            .unwrap();
        asking.await.unwrap();
        let shown = with_grants(&broker, info);
        assert_eq!(shown.allowed_for_session, vec![ActionClass::State]);
        // The policy is what the session was created with.
        assert_eq!(shown.policy, SessionPolicy::default());
    }

    #[test]
    fn prune_period_comes_from_the_test_variable_or_is_an_hour() {
        assert_eq!(prune_period(None), PRUNE_EVERY);
        assert_eq!(PRUNE_EVERY, Duration::from_secs(3600));
        assert_eq!(prune_period(Some("2")), Duration::from_secs(2));
        for bad in ["", "0", "-1", "soon"] {
            assert_eq!(prune_period(Some(bad)), PRUNE_EVERY, "{bad}");
        }
    }

    #[test]
    fn owner_recording_methods_refuse_misspelt_fields() {
        assert!(params::<OpenParams>(&json!({"recordingId": "r_abcdefgh"})).is_ok());
        assert!(params::<OpenParams>(&json!({"recordingId": "r_abcdefgh", "agent": 1})).is_err());
        assert!(params::<KeepParams>(&json!({"recordingId": "r_abcdefgh", "keep": true})).is_ok());
        assert!(params::<KeepParams>(&json!({"recordingId": "r_abcdefgh"})).is_err());
        assert!(
            params::<DeleteParams>(&json!({"recordingId": "r_abcdefgh", "force": true})).is_err()
        );
        assert!(!params::<PruneParams>(&json!({})).unwrap().dry_run);
        assert!(
            params::<PruneParams>(&json!({"dryRun": true}))
                .unwrap()
                .dry_run
        );
        assert!(params::<PruneParams>(&json!({"dry_run": true})).is_err());
    }

    #[test]
    fn command_timeout_is_bounded() {
        assert!(checked_timeout(None).is_ok());
        assert!(checked_timeout(Some(1)).is_ok());
        assert!(checked_timeout(Some(600_000)).is_ok());
        for bad in [0, 600_001, u64::MAX] {
            let e = checked_timeout(Some(bad)).unwrap_err();
            assert_eq!(e.code, codes::INVALID_PARAMS, "{bad}");
        }
    }

    fn slot(dir: &std::path::Path) -> Slot {
        let paths = crate::paths::paths_in(dir);
        let manifest = Manifest::new(
            "r_abcdefgh",
            "s_abcdefgh",
            "demo",
            "default",
            "2026-01-01T00:00:00Z",
            "157",
            "0.42.0",
        );
        let log = ActionLog::open(&paths, manifest).unwrap();
        let last = log.last_command();
        Slot::new(Arc::new(AsyncMutex::new(log)), last, "t".into())
    }

    #[tokio::test]
    async fn no_command_starts_once_the_session_is_closing() {
        let tmp = tempfile::tempdir().unwrap();
        let slot = slot(tmp.path());
        let id = SessionId("s_abcdefgh".into());
        assert!(begin_command(&slot, &id).await.is_ok());
        slot.closing.store(true, Ordering::SeqCst);
        let e = begin_command(&slot, &id).await.err().expect("refused");
        assert_eq!(e.code, codes::SESSION_NOT_FOUND);
        // A command that waited for the log while the close began is refused too.
        slot.closing.store(false, Ordering::SeqCst);
        let held = slot.log.lock().await;
        let waiting = begin_command(&slot, &id);
        tokio::pin!(waiting);
        assert!(futures_util::poll!(waiting.as_mut()).is_pending());
        slot.closing.store(true, Ordering::SeqCst);
        drop(held);
        assert_eq!(
            waiting.await.err().expect("refused").code,
            codes::SESSION_NOT_FOUND
        );
    }
}
