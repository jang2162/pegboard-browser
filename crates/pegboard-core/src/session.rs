//! Sessions: one tab group in an agent profile's window plus one proxy endpoint.
//!
//! The manager keeps, for every session tab, a CDP session of its own on the daemon's
//! browser connection with focus emulation on, so a hidden tab stays responsive (phase 0
//! finding A1). It also follows the browser's target events on that connection, because a
//! session's proxy scope only learns about destroyed tabs and popups through a connected
//! client.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use pegboard_protocol::{
    codes, ActionClass, ProfileInfo, ProfileKind, RpcError, SessionCloseParams,
    SessionCreateParams, SessionId, SessionInfo, SessionOrigin, SessionPolicy, SessionState,
};
use serde_json::{json, Value};
use tokio::sync::{broadcast, OnceCell};
use tokio::task::JoinHandle;

use crate::address::Verdict;
use crate::bridge::{GroupId, TabBridge};
use crate::browser::Browser;
use crate::cdp::{page_targets, CdpConn, CdpEvent};
use crate::confirm::ConfirmPlace;
use crate::downloads::{PolicyLost, Report, SessionView};
use crate::guard::{judge_request, Guard, Resolver};
use crate::paths::Paths;
use crate::policy::{self, PinGuard, PinTable};
use crate::profiles::{profile_dir, rpc_error, valid_profile_name, Profiles, DEFAULT_PROFILE};
use crate::proxy::filter::normalize_url;
use crate::proxy::server::{Endpoint, ProxyServer};
use crate::recording::recorder::{Recorder, WATCH_WAIT};
use crate::upload;

const GROUP_COLORS: &[&str] = &[
    "grey", "blue", "red", "yellow", "green", "pink", "purple", "cyan", "orange",
];
const MAX_TITLE_CHARS: usize = 60;
const LOAD_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the guard's reconnect waits for dropped client connections to end.
const CLIENT_DROP_LIMIT: Duration = Duration::from_secs(5);
/// How long a new tab may wait for the request guard before it is closed.
const GUARD_TIMEOUT: Duration = Duration::from_secs(5);

/// Tab group title: the name, or the session id when the name is missing or blank; at most
/// 60 characters (not bytes), cut with '…'. Names are not unique and never identify a session.
pub fn group_title(name: Option<&str>, id: &SessionId) -> String {
    let name = match name {
        Some(n) if !n.trim().is_empty() => n,
        _ => return id.0.clone(),
    };
    if name.chars().count() <= MAX_TITLE_CHARS {
        return name.to_string();
    }
    let mut title: String = name.chars().take(MAX_TITLE_CHARS - 1).collect();
    title.push('…');
    title
}

/// What a remote session's tab group title starts with (design K11), so that whoever sits at
/// this machine sees which tabs are driven from elsewhere.
pub const REMOTE_PREFIX: &str = "[원격] ";

/// The tab group title of a session: `group_title`, after `REMOTE_PREFIX` for a remote one,
/// the whole at most 60 characters.
pub fn session_title(name: Option<&str>, id: &SessionId, remote: bool) -> String {
    let title = group_title(name, id);
    if !remote {
        return title;
    }
    let room = MAX_TITLE_CHARS - REMOTE_PREFIX.chars().count();
    let cut = if title.chars().count() <= room {
        title
    } else {
        let mut t: String = title.chars().take(room - 1).collect();
        t.push('…');
        t
    };
    format!("{REMOTE_PREFIX}{cut}")
}

/// A remote session's origin as the daemon keeps it: the device is a member ID or `ssh`,
/// and the name is shown filtered (control, format and direction characters escaped, 60
/// characters), like other text from outside.
pub fn checked_origin(o: &SessionOrigin) -> Result<SessionOrigin, RpcError> {
    let device_ok = o.device == "ssh"
        || (o.device.starts_with("d_")
            && o.device.len() <= 40
            && o.device[2..]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
    if !device_ok {
        return Err(rpc_error(
            codes::INVALID_PARAMS,
            "origin.device is not a device",
        ));
    }
    Ok(SessionOrigin {
        via: o.via,
        device: o.device.clone(),
        device_name: crate::confirm::details::display_text(&o.device_name, MAX_TITLE_CHARS),
    })
}

/// Cycles grey, blue, red, yellow, green, pink, purple, cyan, orange.
pub fn group_color(index: usize) -> &'static str {
    GROUP_COLORS[index % GROUP_COLORS.len()]
}

/// An open agent profile: its browser context and the bridge that makes its tabs.
pub struct ProfileRuntime {
    pub context: String,
    pub bridge: Arc<dyn TabBridge>,
}

fn now() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

fn browser_failed(e: anyhow::Error) -> RpcError {
    rpc_error(codes::BROWSER_FAILED, format!("{e:#}"))
}

/// The answer for a command while the profile's old tabs are still being set up after the
/// guard (re)connected.
fn early_setup_gate(pending: bool) -> Result<(), RpcError> {
    if pending {
        Err(rpc_error(
            codes::BROWSER_FAILED,
            "pegboard is still setting up the profile's tabs after its request guard \
             reconnected; commands are refused until that is done",
        ))
    } else {
        Ok(())
    }
}

fn not_found(id: &SessionId) -> RpcError {
    rpc_error(codes::SESSION_NOT_FOUND, format!("no session {}", id.0))
}

fn checked_url(url: &str) -> Result<String, RpcError> {
    normalize_url(url).ok_or_else(|| {
        rpc_error(
            codes::INVALID_PARAMS,
            "only http(s) URLs with a host, data: URLs and about:blank can be opened",
        )
    })
}

struct SessionRecord {
    /// False while `create` is still running: hidden from callers, but followed by the
    /// event watcher already.
    ready: bool,
    seq: u64,
    /// `targets` is not kept here; the proxy scope is the source of truth.
    info: SessionInfo,
    context: String,
    group: GroupId,
    bridge: Arc<dyn TabBridge>,
    endpoint: Endpoint,
    /// The session's hold on its profile's pinned settings: dropping the record (however
    /// the session ends) releases it.
    _pin: PinGuard,
}

#[derive(Default)]
struct Table {
    records: HashMap<SessionId, SessionRecord>,
    /// Every id handed out by this manager, so an id (and its recording id) is never reused.
    issued: HashSet<SessionId>,
    /// Sessions being created that have no record yet, with their profile. Together with
    /// `records` this is what keeps a profile in use.
    creating: HashMap<SessionId, String>,
    next_seq: u64,
}

impl Table {
    fn profile_in_use(&self, name: &str) -> bool {
        self.records.values().any(|r| r.info.profile == name)
            || self.creating.values().any(|p| p == name)
    }
}

/// A session id reserved by `create` in a profile; the profile stays in use until the
/// reservation is dropped (by then the session has a record, or never will).
struct Reservation {
    inner: Arc<Inner>,
    id: SessionId,
    seq: u64,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.inner.table.lock().unwrap().creating.remove(&self.id);
    }
}

struct Inner {
    browser: Arc<Browser>,
    proxy: Arc<ProxyServer>,
    /// Held while the registry changes or `create` checks a profile and reserves a session
    /// in it, so a profile cannot be deleted while a session is being created in it.
    profiles: tokio::sync::Mutex<Profiles>,
    paths: Paths,
    /// Profile name -> its runtime. The async lock also keeps two callers from opening
    /// the same profile's window twice.
    runtimes: tokio::sync::Mutex<HashMap<String, Arc<ProfileRuntime>>>,
    table: Mutex<Table>,
    /// What each profile is pinned to by its open sessions' policies.
    pins: PinTable,
    /// Target -> the daemon's own CDP session holding focus emulation on it (`None` while
    /// it is being attached).
    focus: Mutex<HashMap<String, Option<String>>>,
    /// Target discovery on the daemon's browser connection, turned on once.
    discovery: OnceCell<()>,
    /// Judges every request of the agent profiles (`guard`).
    guard: Guard,
    resolver: Resolver,
    /// Browser context -> the profile it belongs to, for the guard's policy lookup.
    contexts: Arc<Mutex<HashMap<String, String>>>,
    /// Records the screen of the sessions' tabs; told whenever a target joins or leaves a
    /// session's scope.
    recorder: Arc<Recorder>,
    /// The machine's rules in force (local `[policy]` tightened by the synced settings):
    /// every open session is judged by its own policy narrowed by them (phase 5 S7).
    rules: SharedRules,
    /// pegboard's own ports besides the browser's and the proxy's (the replay server's).
    extra_own_ports: Arc<[u16]>,
}

/// The machine's rules in force, read by every judge. New sessions are checked against the
/// rules as they are now (`for_new`); open sessions are judged by the strictest rules in
/// force since the oldest of them began (`get`): tightening reaches them at once,
/// loosening only from the next session (phase 5 design, "적용"). With no session open the two meet.
#[derive(Clone, Default)]
pub struct SharedRules(Arc<std::sync::RwLock<RulesInForce>>);

#[derive(Default)]
struct RulesInForce {
    now: Arc<crate::sync::Rules>,
    open: Arc<crate::sync::Rules>,
}

impl SharedRules {
    /// The rules open sessions are judged by.
    pub fn get(&self) -> Arc<crate::sync::Rules> {
        self.0.read().unwrap().open.clone()
    }

    /// The rules a new session is checked against.
    pub fn for_new(&self) -> Arc<crate::sync::Rules> {
        self.0.read().unwrap().now.clone()
    }

    /// Puts `new` in force; whether anything changed.
    pub fn set(&self, new: crate::sync::Rules) -> bool {
        let mut g = self.0.write().unwrap();
        // Unreadable settings stop new sessions only; open ones keep their rules.
        let mut open = crate::sync::tighten(&g.open, &new);
        open.unreadable = false;
        let changed = *g.now != new || *g.open != open;
        g.now = Arc::new(new);
        g.open = Arc::new(open);
        changed
    }

    /// No session is open: the rules for open sessions are the current ones again.
    fn settle(&self) {
        let mut g = self.0.write().unwrap();
        let mut open = (*g.now).clone();
        open.unreadable = false;
        g.open = Arc::new(open);
    }
}

pub struct SessionManager {
    inner: Arc<Inner>,
    watcher: JoinHandle<()>,
}

impl Drop for SessionManager {
    fn drop(&mut self) {
        self.watcher.abort();
    }
}

impl SessionManager {
    /// Must be called inside a tokio runtime (it starts the browser event watcher).
    /// `extra_own_ports`: pegboard's other loopback ports (the replay server's), which agent
    /// sessions never reach, like the browser's and the proxy's.
    pub fn new(
        browser: Arc<Browser>,
        proxy: Arc<ProxyServer>,
        profiles: Profiles,
        paths: Paths,
        recorder: Arc<Recorder>,
        extra_own_ports: Vec<u16>,
    ) -> Self {
        let extra_own_ports: Arc<[u16]> = extra_own_ports.into();
        let events = browser.conn.events();
        let pins = PinTable::default();
        let rules = SharedRules::default();
        let contexts: Arc<Mutex<HashMap<String, String>>> = Arc::default();
        let resolver = Resolver::from_env();
        // The manager, for the guard's reconnect hook (it starts before the manager exists).
        let late: Arc<std::sync::OnceLock<Weak<Inner>>> = Arc::default();
        let guard = {
            let (clip_pins, clip_contexts, clip_rules) =
                (pins.clone(), contexts.clone(), rules.clone());
            let clipboard_of = Arc::new(move |context: &str| {
                let profile = clip_contexts.lock().unwrap().get(context).cloned();
                let allowed = profile.and_then(|profile| clip_pins.clipboard(&profile));
                // Rules that forbid the clipboard shield every new target (the sessions
                // that allowed it are closed, `Daemon::end_sessions_the_rules_forbid`).
                match allowed {
                    Some(true) if clip_rules.get().forbid_clipboard => Some(false),
                    a => a,
                }
            });
            let (pins, contexts, rules) = (pins.clone(), contexts.clone(), rules.clone());
            let policy_of = Arc::new(move |context: &str| {
                let profile = contexts.lock().unwrap().get(context).cloned();
                let p = match profile {
                    Some(profile) => pins.address_policy(&profile),
                    // A context no session was opened in: the default rules.
                    None => SessionPolicy::default(),
                };
                crate::sync::tighten_open(&p, &rules.get())
            });
            let late = late.clone();
            let before_ready: crate::guard::BeforeReady = Arc::new(move || {
                let inner = late.get().and_then(Weak::upgrade);
                Box::pin(async move {
                    if let Some(inner) = inner {
                        inner.drop_clipboard_denied_clients().await;
                    }
                })
            });
            Guard::start(
                &browser.link,
                browser.agents.clone(),
                policy_of,
                clipboard_of,
                before_ready,
                own_ports_fn(&browser, &proxy, &extra_own_ports),
                resolver.clone(),
            )
        };
        let inner = Arc::new(Inner {
            browser,
            proxy,
            profiles: tokio::sync::Mutex::new(profiles),
            paths,
            runtimes: tokio::sync::Mutex::new(HashMap::new()),
            table: Mutex::new(Table::default()),
            pins,
            focus: Mutex::new(HashMap::new()),
            discovery: OnceCell::new(),
            guard,
            resolver,
            contexts,
            recorder,
            rules,
            extra_own_ports,
        });
        let _ = late.set(Arc::downgrade(&inner));
        let weak = Arc::downgrade(&inner);
        inner
            .browser
            .downloads
            .set_session_lookup(Arc::new(move |id: &SessionId| {
                let inner = weak.upgrade()?;
                let table = inner.table.lock().unwrap();
                let r = table.records.get(id)?;
                Some(SessionView {
                    allows_downloads: matches!(
                        policy::judge_action(
                            &crate::sync::tighten_open(&r.info.policy, &inner.rules.get()),
                            &[],
                            ActionClass::Download
                        ),
                        policy::Verdict::Allow
                    ),
                    context: r.context.clone(),
                })
            }));
        let weak = Arc::downgrade(&inner);
        inner.proxy.on_target_added(move |id, target_id| {
            if let Some(inner) = weak.upgrade() {
                inner.browser.downloads.own(target_id, id);
                let context = inner
                    .table
                    .lock()
                    .unwrap()
                    .records
                    .get(id)
                    .map(|r| r.context.clone());
                if let Some(context) = context {
                    inner.recorder.add_target(id, target_id, &context);
                }
                let target_id = target_id.to_string();
                tokio::spawn(async move {
                    let _ = inner.ensure_focus(&target_id).await;
                });
            }
        });
        let weak = Arc::downgrade(&inner);
        inner.proxy.on_group_changed(move |id, group| {
            if let Some(inner) = weak.upgrade() {
                inner.record_group(id, group);
            }
        });
        let weak = Arc::downgrade(&inner);
        inner
            .proxy
            .set_tab_gate(Arc::new(move |id: SessionId, target: String| {
                let weak = weak.clone();
                Box::pin(async move {
                    let inner = weak
                        .upgrade()
                        .ok_or_else(|| anyhow::anyhow!("the daemon is stopping"))?;
                    // Known as the session's at once: its first navigation may be a
                    // download, which closes the tab (spike F4) before it joins the scope.
                    inner.browser.downloads.own(&target, &id);
                    // Kept when the wait fails: a tab whose download closed it is gone, and its
                    // download is still the session's. (The proxy checks the profile after
                    // this; a human tab's download is never attributed, see `downloads`.)
                    inner.guard.wait_guarded(&target, GUARD_TIMEOUT).await
                })
            }));
        // A tab pegboard activates to put a profile's policy in place is no person's switch.
        let recorder = inner.recorder.clone();
        inner
            .browser
            .downloads
            .on_activating(Arc::new(move |target: &str| {
                recorder.expect_activation(target)
            }));
        // Nor is a reload the guard makes itself.
        let recorder = inner.recorder.clone();
        inner.guard.on_reloading(Arc::new(move |target: &str| {
            recorder.expect_navigation(target)
        }));
        let watcher = tokio::spawn(watch(Arc::downgrade(&inner), events));
        SessionManager { inner, watcher }
    }

    pub async fn create(&self, p: SessionCreateParams) -> Result<SessionInfo, RpcError> {
        let inner = &self.inner;
        policy::validate(&p.policy)?;
        policy::check_upload_dir_outside_home(&p.policy, &inner.paths.home)?;
        let session_policy = policy::normalized(&p.policy);
        let profile = p.profile.as_deref().unwrap_or(DEFAULT_PROFILE).to_string();
        let reservation = self.reserve(&profile).await?;
        // Held by the record from here on; until then (an early return) it just drops.
        let pin = inner
            .pins
            .acquire(&profile, policy::pins_of(&session_policy))?;
        let (id, seq) = (reservation.id.clone(), reservation.seq);
        let url = p.url.as_deref().map(checked_url).transpose()?;
        inner.ensure_discovery().await?;
        inner.require_guard().await?;
        if let Some(url) = &url {
            inner.judge_navigation(&session_policy, url).await?;
        }
        let runtime = inner.runtime(&profile).await?;
        // The clipboard is denied for the whole profile unless its sessions allow it (they
        // agree: the pin), before the session's first tab exists.
        inner
            .browser
            .downloads
            .apply_clipboard(
                &runtime.context,
                !session_policy.allow.contains(&ActionClass::Clipboard),
            )
            .await
            .map_err(browser_failed)?;

        let origin = p.origin.as_ref().map(checked_origin).transpose()?;
        let title = session_title(p.name.as_deref(), &id, origin.is_some());
        let color = group_color(usize::try_from(seq).unwrap_or(0));
        let (group, first) = runtime
            .bridge
            .create_group(&title, color)
            .await
            .map_err(browser_failed)?;
        // The id comes from the extension, not from the browser: it enters the scope only
        // once the browser confirms it is in the profile. If not, it is not touched; only
        // the group's members are closed (through the bridge, which refuses foreign tabs).
        let conn = &inner.browser.conn;
        let checked = async {
            require_context(conn, &first, &runtime.context).await?;
            inner
                .guard
                .wait_guarded(&first, GUARD_TIMEOUT)
                .await
                .map_err(browser_failed)
        };
        if let Err(e) = checked.await {
            if let Ok(members) = runtime.bridge.members(&group).await {
                let _ = close_tabs(conn, &*runtime.bridge, &members.into_iter().collect()).await;
            }
            return Err(e);
        }

        // From here on a failure must take back everything made so far.
        inner.browser.downloads.own(&first, &id);
        let endpoint = inner.proxy.register(
            &id,
            &runtime.context,
            group.clone(),
            runtime.bridge.clone(),
            vec![first.clone()],
        );
        inner.proxy.set_group_style(&id, &title, color);
        // Files for an upload may come from the person's directory and from the session's
        // own files; without `--allow upload` the proxy takes none (a session that asks
        // opens only an approved copy, while its command runs: `daemon`).
        inner.proxy.set_upload_dirs(
            &id,
            upload::standing_dirs(&session_policy, inner.paths.session_files(&id), false),
        );
        // Scripts that run before a page's own could disarm the clipboard shield (K3).
        inner
            .proxy
            .set_page_scripts_allowed(&id, session_policy.allow.contains(&ActionClass::Clipboard));
        let created_at = now();
        let info = SessionInfo {
            id: id.clone(),
            name: p.name.unwrap_or_default(),
            profile,
            tab_group_id: group.0,
            targets: Vec::new(),
            state: SessionState::Active,
            recording_id: format!("r_{}", &id.0[2..]),
            created_at: created_at.clone(),
            last_activity_at: created_at,
            token: None,
            policy: session_policy,
            allowed_for_session: Vec::new(),
            origin,
        };
        inner.table.lock().unwrap().records.insert(
            id.clone(),
            SessionRecord {
                ready: false,
                seq,
                info,
                context: runtime.context.clone(),
                group: group.clone(),
                bridge: runtime.bridge.clone(),
                endpoint,
                _pin: pin,
            },
        );
        // The first tab entered the scope with `register`, which tells no one. With a URL to
        // open, the recorder follows the tab before it is navigated: the start page may be a
        // screen-off page that moves on at once (e.g. a sign-in page's `location.replace`),
        // and the recording must know it passed there.
        if url.is_some() {
            inner
                .recorder
                .watch_first(&id, &first, &runtime.context, WATCH_WAIT)
                .await;
        } else {
            inner.recorder.add_target(&id, &first, &runtime.context);
        }
        let setup = async {
            inner.ensure_focus(&first).await.map_err(browser_failed)?;
            if let Some(url) = &url {
                open_url(&inner.browser.conn, &first, url).await?;
            }
            Ok::<(), RpcError>(())
        };
        if let Err(e) = setup.await {
            inner.discard(&id, &*runtime.bridge, &group, &first).await;
            return Err(e);
        }
        let mut table = inner.table.lock().unwrap();
        let record = table.records.get_mut(&id).ok_or_else(|| not_found(&id))?;
        record.ready = true;
        Ok(inner.info_of(record))
    }

    /// Checks the profile and reserves a new session id in it, in the critical section
    /// `delete_profile` uses.
    async fn reserve(&self, profile: &str) -> Result<Reservation, RpcError> {
        let profiles = self.inner.profiles.lock().await;
        check_profile(&profiles, profile)?;
        let mut table = self.inner.table.lock().unwrap();
        let id = loop {
            let id = SessionId::generate();
            if !table.issued.contains(&id) {
                break id;
            }
        };
        table.issued.insert(id.clone());
        table.creating.insert(id.clone(), profile.to_string());
        let seq = table.next_seq;
        table.next_seq += 1;
        Ok(Reservation {
            inner: self.inner.clone(),
            id,
            seq,
        })
    }

    /// Open sessions, oldest first.
    pub fn list(&self) -> Vec<SessionInfo> {
        let table = self.inner.table.lock().unwrap();
        let mut records: Vec<&SessionRecord> = table.records.values().filter(|r| r.ready).collect();
        records.sort_by_key(|r| r.seq);
        records.into_iter().map(|r| self.inner.info_of(r)).collect()
    }

    /// The screen recorder the sessions' tabs are recorded by (frames around commands).
    pub fn recorder(&self) -> &Arc<Recorder> {
        &self.inner.recorder
    }

    pub fn info(&self, id: &SessionId) -> Result<SessionInfo, RpcError> {
        let table = self.inner.table.lock().unwrap();
        let record = ready(&table, id)?;
        Ok(self.inner.info_of(record))
    }

    /// Closes the session's own tabs (the targets in its proxy scope) and the tabs in its
    /// group that no session owns (a tab the human opened inside it); with `keep_tabs` only
    /// takes those out of the group. A tab in the group that is in another session's scope
    /// is left alone, grouped where it is. Drops the endpoint.
    pub async fn close(&self, p: SessionCloseParams) -> Result<SessionInfo, RpcError> {
        let inner = &self.inner;
        let id = &p.session_id;
        // Taken out first, so nothing else can use the session while it closes.
        let record = {
            let mut table = inner.table.lock().unwrap();
            ready(&table, id)?;
            let record = table.records.remove(id).ok_or_else(|| not_found(id))?;
            if table.records.is_empty() {
                inner.rules.settle();
            }
            record
        };
        // Downloads still running for it are deleted when they end.
        inner.browser.downloads.forget_session(id);
        let mut targets: BTreeSet<String> = inner.proxy.targets(id).into_iter().collect();
        // Clients go first, so an agent cannot make new tabs while the old ones close.
        inner.proxy.unregister(id);
        if let Ok(members) = record.bridge.members(&record.group).await {
            let others: HashSet<String> = inner
                .scopes()
                .iter()
                .flat_map(|(other, _)| inner.proxy.targets(other))
                .collect();
            targets.extend(strays(members, &others));
        }
        let result = if p.keep_tabs {
            // The bridge refuses a whole call when one id is unknown (a tab the human closed).
            match page_targets(&inner.browser.conn).await {
                Ok(live) => {
                    let tabs: Vec<String> = live
                        .into_iter()
                        .map(|t| t.target_id)
                        .filter(|t| targets.contains(t))
                        .collect();
                    record.bridge.ungroup_targets(&tabs).await
                }
                Err(e) => Err(e),
            }
        } else {
            close_tabs(&inner.browser.conn, &*record.bridge, &targets).await
        };
        // Tabs that stay open (kept, or not closed after all) leave focus emulation.
        for t in &targets {
            inner.recorder.remove_target(id, t);
            inner.release_focus(t).await;
        }
        // Only now, with its tabs closed (or out of its group), does the session let go of
        // its profile's pin: until then the guard judges them by the session's allow-list.
        let SessionRecord {
            mut info,
            bridge,
            group,
            _pin: pin,
            ..
        } = record;
        inner.release_pin(id, pin, &*bridge, &group, &targets).await;
        result.map_err(|e| {
            rpc_error(
                codes::BROWSER_FAILED,
                format!("session {} closed, but its tabs may remain: {e:#}", id.0),
            )
        })?;
        info.targets = targets.into_iter().collect();
        info.state = SessionState::Closed;
        Ok(info)
    }

    /// The policy the session was created with.
    /// Sets the directories the proxy lets the session's `DOM.setFileInputFiles` take files
    /// from (`upload::standing_dirs`, or an approved copy's while its command runs).
    pub fn set_upload_dirs(&self, id: &SessionId, dirs: Vec<PathBuf>) {
        self.inner.proxy.set_upload_dirs(id, dirs);
    }

    /// Opens or closes an approved upload's window in the proxy
    /// (`proxy::filter::UploadWindow`).
    pub fn set_upload_window(
        &self,
        id: &SessionId,
        window: Option<crate::proxy::filter::UploadWindow>,
    ) {
        self.inner.proxy.set_upload_window(id, window);
    }

    /// The session's policy as it is judged now: what it was created with, narrowed by the
    /// machine's rules in force.
    pub fn policy(&self, id: &SessionId) -> Result<SessionPolicy, RpcError> {
        let table = self.inner.table.lock().unwrap();
        let p = &ready(&table, id)?.info.policy;
        Ok(crate::sync::tighten_open(p, &self.inner.rules.get()))
    }

    /// The machine's rules in force (shared with the guard).
    pub fn rules(&self) -> &SharedRules {
        &self.inner.rules
    }

    pub fn endpoint(&self, id: &SessionId) -> Result<Endpoint, RpcError> {
        let table = self.inner.table.lock().unwrap();
        Ok(ready(&table, id)?.endpoint.clone())
    }

    /// Opens a new tab in the session group. When Chrome deleted the group together with its
    /// last tab, the bridge starts a new one and the session moves to it.
    pub async fn new_tab(&self, id: &SessionId, url: &str) -> Result<String, RpcError> {
        let inner = &self.inner;
        let (bridge, group, context, title, color) = {
            let table = inner.table.lock().unwrap();
            let r = ready(&table, id)?;
            let (title, color) = group_style(r);
            (
                r.bridge.clone(),
                r.group.clone(),
                r.context.clone(),
                title,
                color,
            )
        };
        let url = checked_url(url)?;
        inner.require_guard().await?;
        let policy = self.policy(id)?;
        inner.judge_navigation(&policy, &url).await?;
        let (target, moved) = bridge
            .create_tab(&group, &url, &title, color)
            .await
            .map_err(browser_failed)?;
        if let Some(group) = moved {
            inner.record_group(id, &group);
            inner.proxy.set_group(id, group);
        }
        // Known as the session's at once: its first navigation may be a download, which
        // closes the tab (spike F4) before it would join the scope.
        inner.browser.downloads.own(&target, id);
        let added = async {
            require_context(&inner.browser.conn, &target, &context).await?;
            inner
                .guard
                .wait_guarded(&target, GUARD_TIMEOUT)
                .await
                .map_err(browser_failed)?;
            inner.ensure_focus(&target).await.map_err(browser_failed)?;
            if !inner.proxy.add_target(id, &target) {
                return Err(not_found(id));
            }
            Ok(())
        };
        if let Err(e) = added.await {
            // Only a tab outside the profile stops being the session's; one that is gone
            // (its first navigation was a download, spike F4) keeps its download.
            if e.message == CONTEXT_MISMATCH {
                inner.browser.downloads.disown(&target);
            }
            inner.release_focus(&target).await;
            // Through the bridge, which refuses a tab outside its profile.
            let tabs = BTreeSet::from([target]);
            let _ = close_tabs(&inner.browser.conn, &*bridge, &tabs).await;
            return Err(e);
        }
        Ok(target)
    }

    /// Refuses (`browser_failed`) while pegboard's request guard is not running: Chrome
    /// lifts its interception when the guard's connection ends, so commands wait until it is
    /// back.
    pub fn require_guard(&self) -> Result<(), RpcError> {
        if self.inner.guard.is_ready() {
            Ok(())
        } else {
            Err(guard_down())
        }
    }

    /// Refuses (`browser_failed`) while the download policy of the session's profile is not
    /// in place: without it Chrome saves the profile's downloads into the user's
    /// `~/Downloads` (spike L5), so commands wait until it is set again.
    pub fn require_downloads(&self, id: &SessionId) -> Result<(), RpcError> {
        let context = {
            let table = self.inner.table.lock().unwrap();
            ready(&table, id)?.context.clone()
        };
        if self.inner.browser.downloads.is_ready(&context) {
            Ok(())
        } else {
            Err(rpc_error(
                codes::BROWSER_FAILED,
                "pegboard's download policy for the session's profile is not in place; \
                 commands are refused until it is back",
            ))
        }
    }

    /// Refuses (`browser_failed`) while the clipboard of the session's profile is not denied
    /// as its sessions' policies want: Chrome lifts the denial when the connection that set
    /// it closes (spike C2), so commands wait until it is set again.
    pub fn require_clipboard(&self, id: &SessionId) -> Result<(), RpcError> {
        let context = self.context_of(id)?;
        if self.inner.browser.downloads.clipboard_ready(&context) {
            Ok(())
        } else {
            Err(rpc_error(
                codes::BROWSER_FAILED,
                "pegboard's clipboard policy for the session's profile is not in place; \
                 commands are refused until it is back",
            ))
        }
    }

    /// Refuses (`browser_failed`) while the guard is still setting up the tabs of the
    /// session's profile that were there when it (re)connected (`Guard::early_pending`):
    /// `require_guard` does not wait past `EARLY_SETUP_LIMIT`, and until then such a tab may
    /// be neither shielded nor judged. Every session of the profile waits, whatever its
    /// policy.
    pub fn require_tabs_set_up(&self, id: &SessionId) -> Result<(), RpcError> {
        let context = self.context_of(id)?;
        early_setup_gate(self.inner.guard.early_pending(&context))
    }

    /// The browser context of the session's profile.
    pub fn context_of(&self, id: &SessionId) -> Result<String, RpcError> {
        let table = self.inner.table.lock().unwrap();
        Ok(ready(&table, id)?.context.clone())
    }

    /// Where the browser would show a question of the session (`domain::confirm_place`):
    /// its profile's context now and its tabs, `acted_on` first. `None` on stock Chrome (no
    /// dialog), and for a session or profile context that is not known.
    pub fn confirm_place(&self, id: &SessionId, acted_on: Option<&str>) -> Option<ConfirmPlace> {
        let browser = &self.inner.browser;
        if !browser.is_fork() {
            return None;
        }
        let info = self.info(id).ok()?;
        crate::bridge::domain::confirm_place(
            &browser.agents,
            &profile_dir(&info.profile),
            acted_on,
            &info.targets,
        )
    }

    /// The session's download reports since the last call (see `downloads::Report`).
    pub fn take_download_reports(&self, id: &SessionId) -> Vec<Report> {
        self.inner.browser.downloads.take_reports(id)
    }

    /// Reports taken but not delivered: they come first next time.
    pub fn put_back_download_reports(&self, id: &SessionId, reports: Vec<Report>) {
        self.inner.browser.downloads.put_back_reports(id, reports);
    }

    /// The open sessions in a browser context.
    pub fn sessions_in_context(&self, context: &str) -> Vec<SessionId> {
        let table = self.inner.table.lock().unwrap();
        table
            .records
            .iter()
            .filter(|(_, r)| r.context == context)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Called with a browser context whose download policy could not be set again in time:
    /// its sessions must be closed (`Daemon` does).
    pub fn on_download_policy_lost(&self, lost: PolicyLost) {
        self.inner.browser.downloads.on_policy_lost(lost);
    }

    /// Test hook, only when `PEGBOARD_TEST_HOOKS` is set: drops the download policy
    /// connection of the session's profile as a failure would and keeps it down for `hold`.
    /// Returns whether it did.
    #[doc(hidden)]
    pub fn drop_download_policy_for_test(&self, id: &SessionId, hold: Duration) -> bool {
        if !crate::testenv::hooks() {
            return false;
        }
        let context = {
            let table = self.inner.table.lock().unwrap();
            match ready(&table, id) {
                Ok(r) => r.context.clone(),
                Err(_) => return false,
            }
        };
        self.inner
            .browser
            .downloads
            .drop_connection_for_test(&context, hold)
    }

    /// Test hook, only when `PEGBOARD_TEST_HOOKS` is set: drops the clipboard denial
    /// connection of the session's profile as a failure would and keeps it down for `hold`.
    /// Returns whether it did.
    #[doc(hidden)]
    pub fn drop_clipboard_policy_for_test(&self, id: &SessionId, hold: Duration) -> bool {
        if !crate::testenv::hooks() {
            return false;
        }
        let context = {
            let table = self.inner.table.lock().unwrap();
            match ready(&table, id) {
                Ok(r) => r.context.clone(),
                Err(_) => return false,
            }
        };
        self.inner
            .browser
            .downloads
            .drop_clipboard_for_test(&context, hold)
    }

    /// Judges a URL the session wants to open by its address policy, before anything runs
    /// (`policy_denied` with the reason). The guard judges the request again in the browser.
    pub async fn judge_navigation(&self, id: &SessionId, url: &str) -> Result<(), RpcError> {
        let policy = self.policy(id)?;
        self.inner.judge_navigation(&policy, url).await
    }

    /// Requests the guard refused, per reason (diagnostics).
    #[doc(hidden)]
    pub fn guard_denied(&self) -> std::collections::BTreeMap<&'static str, u64> {
        self.inner.guard.denied()
    }

    /// Documents the guard has served again with the CSP (diagnostics).
    #[doc(hidden)]
    pub fn guard_served(&self) -> u64 {
        self.inner.guard.served()
    }

    /// What the guard did with its last attachments (diagnostics).
    #[doc(hidden)]
    pub fn guard_attach_log(&self) -> Vec<String> {
        self.inner.guard.attach_log()
    }

    /// Connections the guard has made (diagnostics: a reconnect shows as a jump).
    #[doc(hidden)]
    pub fn guard_connections(&self) -> u64 {
        self.inner.guard.connections()
    }

    /// Test hook, only when `PEGBOARD_TEST_HOOKS` is set: whether documents served again get
    /// the CSP header. Returns whether it did anything.
    #[doc(hidden)]
    pub fn set_guard_csp_header_for_test(&self, on: bool) -> bool {
        if !crate::testenv::hooks() {
            return false;
        }
        self.inner.guard.set_csp_header_for_test(on);
        true
    }

    /// Test hook, only when `PEGBOARD_TEST_HOOKS` is set: the guard's set-up of the targets
    /// there at its next reconnect waits `delay` first (a busy renderer). Returns whether it
    /// did.
    #[doc(hidden)]
    pub fn set_guard_early_delay_for_test(&self, delay: Duration) -> bool {
        if !crate::testenv::hooks() {
            return false;
        }
        self.inner.guard.set_early_delay_for_test(delay);
        true
    }

    /// Test hook, only when `PEGBOARD_TEST_HOOKS` is set: lets a session's clients add page
    /// scripts although its policy denies the clipboard, to test the shield's second layer
    /// (the guard's session is older). Returns whether it did.
    #[doc(hidden)]
    pub fn allow_page_scripts_for_test(&self, id: &SessionId) -> bool {
        if !crate::testenv::hooks() {
            return false;
        }
        self.inner.proxy.set_page_scripts_allowed(id, true);
        true
    }

    /// Test hook, only when `PEGBOARD_TEST_HOOKS` is set: the guard's shield goes in without
    /// its `open`/`write` wrappers (`on: false`). Returns whether it did.
    #[doc(hidden)]
    pub fn set_guard_shield_wrappers_for_test(&self, on: bool) -> bool {
        if !crate::testenv::hooks() {
            return false;
        }
        self.inner.guard.set_shield_wrappers_for_test(on);
        true
    }

    /// Test hook, only when `PEGBOARD_TEST_HOOKS` is set: the guard's shield of frames counts
    /// as failed. Returns whether it did.
    #[doc(hidden)]
    pub fn set_guard_fail_frame_shield_for_test(&self, on: bool) -> bool {
        if !crate::testenv::hooks() {
            return false;
        }
        self.inner.guard.set_fail_frame_shield_for_test(on);
        true
    }

    /// Test hook, only when `PEGBOARD_TEST_HOOKS` is set: drops the guard's connection as a
    /// failure would and keeps it down for `hold`. Returns whether it did.
    #[doc(hidden)]
    pub fn drop_guard_for_test(&self, hold: Duration) -> bool {
        if !crate::testenv::hooks() {
            return false;
        }
        self.inner.guard.drop_connection_for_test(hold);
        true
    }

    /// Test hook: the bridge of the session's profile lets go of its worker.
    #[doc(hidden)]
    pub async fn detach_bridge_for_test(&self, id: &SessionId) -> bool {
        let bridge = match self.inner.table.lock().unwrap().records.get(id) {
            Some(r) => r.bridge.clone(),
            None => return false,
        };
        bridge.detach_for_test().await
    }

    /// Opens a window of the profile (and its bridge) if it has none.
    pub async fn open_profile(&self, name: &str) -> Result<(), RpcError> {
        check_profile(&*self.inner.profiles.lock().await, name)?;
        self.inner.runtime(name).await.map(drop)
    }

    /// The session's targets as the proxy sees them, for `Runner::set_session_targets`. It
    /// holds the manager weakly, so it keeps nothing alive.
    pub fn targets_fn(&self) -> crate::runner::SessionTargets {
        let inner = Arc::downgrade(&self.inner);
        Arc::new(move |id| {
            inner
                .upgrade()
                .map(|inner| inner.proxy.targets(id))
                .unwrap_or_default()
        })
    }

    /// The address of the session's tab `target` (its top frame), as the browser reports it
    /// (`Target.getTargetInfo`: a page cannot change it without navigating). `None` for a
    /// tab not of the session or one that cannot be read.
    pub async fn target_url(&self, id: &SessionId, target: &str) -> Option<String> {
        if !self.inner.proxy.targets(id).iter().any(|t| t == target) {
            return None;
        }
        let r = self
            .inner
            .browser
            .conn
            .send("Target.getTargetInfo", json!({ "targetId": target }), None)
            .await
            .ok()?;
        r.pointer("/targetInfo/url")
            .and_then(Value::as_str)
            .map(String::from)
    }

    /// Evaluates `expression` in every tab of the session on the daemon's own CDP
    /// connection (the focus-emulation session of the tab, never the proxy). One entry per
    /// tab, with its evaluation result or the reason it failed. Fails when the session is
    /// unknown.
    pub async fn evaluate_in_targets(
        &self,
        id: &SessionId,
        expression: &str,
    ) -> Result<Vec<(String, anyhow::Result<Value>)>, RpcError> {
        {
            let table = self.inner.table.lock().unwrap();
            ready(&table, id)?;
        }
        let conn = &self.inner.browser.conn;
        let one = |target: String| async move {
            let kept = self
                .inner
                .focus
                .lock()
                .unwrap()
                .get(&target)
                .cloned()
                .flatten();
            let result = match kept {
                Some(session) => conn.evaluate(&session, expression).await,
                // No focus session yet (still attaching): a short-lived one of its own.
                None => match conn.attach(&target).await {
                    Ok(session) => {
                        let r = conn.evaluate(&session, expression).await;
                        detach(conn, &session).await;
                        r
                    }
                    Err(e) => Err(e),
                },
            };
            (target, result)
        };
        let targets = self.inner.proxy.targets(id);
        Ok(futures_util::future::join_all(targets.into_iter().map(one)).await)
    }

    /// Closes the session's tabs that sit at about:blank, except `keep`. agent-browser opens
    /// a blank tab of its own when it learns that the session's last tab is gone, and
    /// `tab new <url>` then adds the requested one; this removes the leftover.
    pub async fn close_blank_tabs_except(&self, id: &SessionId, keep: &str) {
        let inner = &self.inner;
        let bridge = {
            let table = inner.table.lock().unwrap();
            match ready(&table, id) {
                Ok(r) => r.bridge.clone(),
                Err(_) => return,
            }
        };
        let own: HashSet<String> = inner.proxy.targets(id).into_iter().collect();
        let Ok(pages) = page_targets(&inner.browser.conn).await else {
            return;
        };
        let blank = blank_to_close(&pages, &own, keep);
        if !blank.is_empty() {
            let _ = close_tabs(&inner.browser.conn, &*bridge, &blank).await;
        }
    }

    pub fn touch(&self, id: &SessionId) {
        let mut table = self.inner.table.lock().unwrap();
        if let Some(r) = table.records.get_mut(id).filter(|r| r.ready) {
            r.info.last_activity_at = now();
        }
    }

    /// Every profile with the ids of its open sessions (oldest first).
    pub async fn list_profiles(&self) -> Vec<ProfileInfo> {
        let names = self.inner.profiles.lock().await.list();
        let table = self.inner.table.lock().unwrap();
        let mut records: Vec<&SessionRecord> = table.records.values().filter(|r| r.ready).collect();
        records.sort_by_key(|r| r.seq);
        names
            .into_iter()
            .map(|name| ProfileInfo {
                sessions: records
                    .iter()
                    .filter(|r| r.info.profile == name)
                    .map(|r| r.info.id.clone())
                    .collect(),
                kind: profile_kind(&name),
                name,
            })
            .collect()
    }

    pub async fn create_profile(&self, name: &str) -> Result<ProfileInfo, RpcError> {
        self.inner.profiles.lock().await.create(name)?;
        Ok(ProfileInfo {
            name: name.to_string(),
            kind: profile_kind(name),
            sessions: Vec::new(),
        })
    }

    /// Refused with profile_in_use while a session uses the profile or is being created in it.
    pub async fn delete_profile(&self, name: &str) -> Result<(), RpcError> {
        let mut profiles = self.inner.profiles.lock().await;
        let in_use = self.inner.table.lock().unwrap().profile_in_use(name);
        profiles.delete(name, in_use)
    }

    /// Targets the daemon holds (or is attaching) a focus-emulation session on, sorted.
    #[doc(hidden)]
    pub fn focused_targets(&self) -> Vec<String> {
        let mut targets: Vec<String> = self.inner.focus.lock().unwrap().keys().cloned().collect();
        targets.sort();
        targets
    }
}

fn profile_kind(name: &str) -> ProfileKind {
    if name == DEFAULT_PROFILE {
        ProfileKind::Default
    } else {
        ProfileKind::Named
    }
}

/// Profile names come from callers: they are checked before any use.
fn check_profile(profiles: &Profiles, name: &str) -> Result<(), RpcError> {
    if valid_profile_name(name) && profiles.exists(name) {
        Ok(())
    } else {
        Err(rpc_error(
            codes::PROFILE_NOT_FOUND,
            format!("no profile named {name:?}"),
        ))
    }
}

const CONTEXT_MISMATCH: &str = "the bridge reported a tab that is not in the session's profile";

/// The browser's word on which profile a tab is in; ids reported by the bridge are only
/// trusted after this.
async fn require_context(conn: &CdpConn, target: &str, context: &str) -> Result<(), RpcError> {
    let r = conn
        .send("Target.getTargetInfo", json!({ "targetId": target }), None)
        .await
        .map_err(browser_failed)?;
    if r.pointer("/targetInfo/browserContextId")
        .and_then(Value::as_str)
        == Some(context)
    {
        Ok(())
    } else {
        Err(rpc_error(codes::BROWSER_FAILED, CONTEXT_MISMATCH))
    }
}

/// Title and colour of the session's tab group.
fn group_style(r: &SessionRecord) -> (String, &'static str) {
    let color = group_color(usize::try_from(r.seq).unwrap_or(0));
    (group_title(Some(&r.info.name), &r.info.id), color)
}

fn ready<'a>(table: &'a Table, id: &SessionId) -> Result<&'a SessionRecord, RpcError> {
    table
        .records
        .get(id)
        .filter(|r| r.ready)
        .ok_or_else(|| not_found(id))
}

fn guard_down() -> RpcError {
    rpc_error(
        codes::BROWSER_FAILED,
        "pegboard's request guard is not running; commands are refused until it is back",
    )
}

/// pegboard's own ports, read when a request is judged: the browser's debugging port, the
/// session proxy's port and the `extra` ones (the replay server's).
fn own_ports_fn(
    browser: &Arc<Browser>,
    proxy: &Arc<ProxyServer>,
    extra: &Arc<[u16]>,
) -> crate::guard::OwnPorts {
    let (browser, proxy) = (Arc::downgrade(browser), Arc::downgrade(proxy));
    let extra = extra.clone();
    Arc::new(move || {
        let mut ports = extra.to_vec();
        if let Some(p) = browser.upgrade().and_then(|b| b.debugging_port()) {
            ports.push(p);
        }
        if let Some(p) = proxy.upgrade() {
            ports.push(p.port());
        }
        ports
    })
}

impl Inner {
    fn info_of(&self, record: &SessionRecord) -> SessionInfo {
        let mut info = record.info.clone();
        info.targets = self.proxy.targets(&info.id);
        info
    }

    async fn require_guard(&self) -> Result<(), RpcError> {
        self.guard
            .wait_ready(GUARD_TIMEOUT)
            .await
            .map_err(|_| guard_down())
    }

    async fn judge_navigation(&self, policy: &SessionPolicy, url: &str) -> Result<(), RpcError> {
        let own_ports = own_ports_fn(&self.browser, &self.proxy, &self.extra_own_ports)();
        match judge_request(url, policy, &own_ports, &self.resolver).await {
            Verdict::Allow => Ok(()),
            Verdict::Deny(reason) => Err(rpc_error(
                codes::POLICY_DENIED,
                format!(
                    "the session's address policy does not allow opening this address: {reason}"
                ),
            )),
        }
    }

    async fn ensure_discovery(&self) -> Result<(), RpcError> {
        self.discovery
            .get_or_try_init(|| async {
                self.browser
                    .conn
                    .send(
                        "Target.setDiscoverTargets",
                        json!({ "discover": true }),
                        None,
                    )
                    .await
                    .map(drop)
            })
            .await
            .map(drop)
            .map_err(browser_failed)
    }

    /// The profile's runtime, opening its window and attaching its bridge on first use.
    /// A runtime whose context is gone (e.g. every window of the profile was closed and
    /// Chrome unloaded it) is replaced.
    async fn runtime(&self, name: &str) -> Result<Arc<ProfileRuntime>, RpcError> {
        let mut runtimes = self.runtimes.lock().await;
        let context = self
            .browser
            .open_profile_window(&profile_dir(name))
            .await
            .map_err(browser_failed)?;
        self.contexts
            .lock()
            .unwrap()
            .insert(context.clone(), name.to_string());
        if let Some(rt) = runtimes.get(name) {
            if rt.context == context {
                return Ok(rt.clone());
            }
        }
        let bridge: Arc<dyn TabBridge> = self
            .browser
            .tab_bridge(&context)
            .await
            .map_err(browser_failed)?;
        // Tab switches in the profile, for the recordings (a person's possible intervention).
        let recorder = self.recorder.clone();
        bridge
            .clone()
            .follow_activity(Arc::new(move |context: &str, target: &str, at| {
                recorder.activated(context, target, at)
            }))
            .await;
        let rt = Arc::new(ProfileRuntime { context, bridge });
        runtimes.insert(name.to_string(), rt.clone());
        Ok(rt)
    }

    /// The guard reconnected: drops the client connections of the sessions that deny the
    /// clipboard (their CDP sessions on the tabs may be older than the guard's new ones,
    /// spike C12a), so their clients connect again after the guard. Waits until they are
    /// gone: each detaches its sessions and waits for the browser's answer first.
    async fn drop_clipboard_denied_clients(&self) {
        let ids: Vec<SessionId> = {
            let table = self.table.lock().unwrap();
            table
                .records
                .iter()
                .filter(|(_, r)| !r.info.policy.allow.contains(&ActionClass::Clipboard))
                .map(|(id, _)| id.clone())
                .collect()
        };
        if ids.is_empty() {
            return;
        }
        let gone = self.proxy.drop_clients(&ids, CLIENT_DROP_LIMIT).await;
        eprintln!(
            "pegboard: the request guard reconnected; dropped the agent connections of {} \
             clipboard-denied session(s) (all gone: {gone})",
            ids.len()
        );
    }

    /// Attaches the daemon's own CDP session to the target with focus emulation on and
    /// keeps it attached for the life of the target. Without it a hidden tab takes about
    /// 5 s per click and produces no screencast frames.
    async fn ensure_focus(&self, target: &str) -> anyhow::Result<()> {
        {
            let mut focus = self.focus.lock().unwrap();
            if focus.contains_key(target) {
                return Ok(());
            }
            focus.insert(target.to_string(), None);
        }
        let conn = &self.browser.conn;
        let attached = async {
            let session = conn.attach(target).await?;
            let emulate = async {
                conn.send(
                    "Emulation.setFocusEmulationEnabled",
                    json!({ "enabled": true }),
                    Some(&session),
                )
                .await?;
                conn.send(
                    "Page.setWebLifecycleState",
                    json!({ "state": "active" }),
                    Some(&session),
                )
                .await
            };
            if let Err(e) = emulate.await {
                detach(conn, &session).await;
                return Err(e);
            }
            anyhow::Ok(session)
        };
        match attached.await {
            Ok(session) => {
                let kept = {
                    let mut focus = self.focus.lock().unwrap();
                    match focus.get_mut(target) {
                        Some(slot) => {
                            *slot = Some(session.clone());
                            true
                        }
                        // The target left meanwhile.
                        None => false,
                    }
                };
                if !kept {
                    detach(conn, &session).await;
                }
                Ok(())
            }
            Err(e) => {
                self.focus.lock().unwrap().remove(target);
                Err(e)
            }
        }
    }

    /// The session lives in `group` from now on (its old group was deleted with its last
    /// tab): `session info` and closing the session use the new one.
    fn record_group(&self, id: &SessionId, group: &GroupId) {
        let mut table = self.table.lock().unwrap();
        if let Some(r) = table.records.get_mut(id) {
            r.group = group.clone();
            r.info.tab_group_id = group.0;
        }
    }

    /// Ends focus emulation on a tab that stays open but leaves the session.
    async fn release_focus(&self, target: &str) {
        let session = self.focus.lock().unwrap().remove(target).flatten();
        if let Some(session) = session {
            detach(&self.browser.conn, &session).await;
        }
    }

    /// Takes back what a failed `create` made.
    async fn discard(&self, id: &SessionId, bridge: &dyn TabBridge, group: &GroupId, first: &str) {
        let mut targets: BTreeSet<String> = self.proxy.targets(id).into_iter().collect();
        targets.insert(first.to_string());
        self.proxy.unregister(id);
        // Held (with its pin) until the tabs are closed.
        let record = {
            let mut table = self.table.lock().unwrap();
            let record = table.records.remove(id);
            if table.records.is_empty() {
                self.rules.settle();
            }
            record
        };
        self.browser.downloads.forget_session(id);
        if let Ok(members) = bridge.members(group).await {
            targets.extend(members);
        }
        let _ = close_tabs(&self.browser.conn, bridge, &targets).await;
        {
            let mut focus = self.focus.lock().unwrap();
            for t in &targets {
                focus.remove(t);
            }
        }
        for t in &targets {
            self.recorder.remove_target(id, t);
        }
        if let Some(record) = record {
            self.release_pin(id, record._pin, bridge, group, &targets)
                .await;
        }
    }

    /// Lets go of a closed session's hold on its profile's pin. With test hooks on, says on
    /// stderr how many of the session's tabs were still open and how many still in its group
    /// at that moment (tests read the order from it).
    async fn release_pin(
        &self,
        id: &SessionId,
        pin: PinGuard,
        bridge: &dyn TabBridge,
        group: &GroupId,
        targets: &BTreeSet<String>,
    ) {
        if crate::testenv::hooks() {
            let open = match page_targets(&self.browser.conn).await {
                Ok(live) => live
                    .iter()
                    .filter(|t| targets.contains(&t.target_id))
                    .count()
                    .to_string(),
                Err(_) => "?".into(),
            };
            let grouped = match bridge.members(group).await {
                Ok(members) => members
                    .iter()
                    .filter(|t| targets.contains(*t))
                    .count()
                    .to_string(),
                Err(_) => "?".into(),
            };
            eprintln!(
                "pegboard: session {} released its profile pin with {open} of its tabs open, \
                 {grouped} in its group",
                id.0
            );
        }
        drop(pin);
    }

    /// Sessions and their browser contexts, including ones still being created.
    fn scopes(&self) -> Vec<(SessionId, String)> {
        let table = self.table.lock().unwrap();
        table
            .records
            .iter()
            .map(|(id, r)| (id.clone(), r.context.clone()))
            .collect()
    }

    fn on_event(self: &Arc<Self>, e: &CdpEvent) {
        if e.session_id.is_some() {
            return;
        }
        let str_at = |p: &str| e.params.pointer(p).and_then(Value::as_str);
        match e.method.as_str() {
            "Target.targetDestroyed" => {
                let Some(target) = str_at("/targetId") else {
                    return;
                };
                for (id, _) in self.scopes() {
                    self.proxy.remove_target(&id, target);
                    self.recorder.remove_target(&id, target);
                }
                self.focus.lock().unwrap().remove(target);
            }
            "Target.targetCreated" | "Target.targetInfoChanged" => {
                if str_at("/targetInfo/type") != Some("page") {
                    return;
                }
                let (Some(target), Some(opener), Some(context)) = (
                    str_at("/targetInfo/targetId"),
                    str_at("/targetInfo/openerId"),
                    str_at("/targetInfo/browserContextId"),
                ) else {
                    return;
                };
                self.browser.downloads.opened(target, opener);
                self.adopt(target, opener, context);
            }
            "Target.detachedFromTarget" => {
                // One of the daemon's focus sessions went away while its target may live on.
                let Some(session) = str_at("/sessionId") else {
                    return;
                };
                let target = {
                    let mut focus = self.focus.lock().unwrap();
                    let target = focus
                        .iter()
                        .find(|(_, s)| s.as_deref() == Some(session))
                        .map(|(t, _)| t.clone());
                    if let Some(t) = &target {
                        focus.remove(t);
                    }
                    target
                };
                if let Some(target) = target {
                    let in_scope = self
                        .scopes()
                        .iter()
                        .any(|(id, _)| self.proxy.targets(id).contains(&target));
                    if in_scope {
                        let inner = self.clone();
                        tokio::spawn(async move {
                            let _ = inner.ensure_focus(&target).await;
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// A popup of a session tab in the session's context joins that session (the same
    /// rule the proxy applies for a connected client).
    fn adopt(&self, target: &str, opener: &str, context: &str) {
        for (id, scope_context) in self.scopes() {
            if scope_context == context && self.proxy.targets(&id).iter().any(|t| t == opener) {
                // Calls `on_target_added`, which starts focus emulation.
                self.proxy.add_target(&id, target);
            }
        }
    }

    /// Re-reads the browser's targets after events were missed.
    async fn reconcile(self: &Arc<Self>) {
        let Ok(pages) = page_targets(&self.browser.conn).await else {
            return;
        };
        let live: HashSet<&str> = pages.iter().map(|t| t.target_id.as_str()).collect();
        for (id, _) in self.scopes() {
            for t in self.proxy.targets(&id) {
                if !live.contains(t.as_str()) {
                    self.proxy.remove_target(&id, &t);
                    self.recorder.remove_target(&id, &t);
                    self.focus.lock().unwrap().remove(&t);
                }
            }
        }
        // Popups of popups are adopted once their opener is.
        loop {
            let before: usize = self
                .scopes()
                .iter()
                .map(|(id, _)| self.proxy.targets(id).len())
                .sum();
            for t in &pages {
                if let (Some(opener), Some(context)) = (&t.opener_id, &t.browser_context_id) {
                    self.adopt(&t.target_id, opener, context);
                }
            }
            let after: usize = self
                .scopes()
                .iter()
                .map(|(id, _)| self.proxy.targets(id).len())
                .sum();
            if after == before {
                break;
            }
        }
        // A session tab whose focus emulation is missing (e.g. its attach failed) gets it.
        for (id, _) in self.scopes() {
            for t in self.proxy.targets(&id) {
                if !self.focus.lock().unwrap().contains_key(&t) {
                    let inner = self.clone();
                    tokio::spawn(async move {
                        let _ = inner.ensure_focus(&t).await;
                    });
                }
            }
        }
    }
}

/// Follows the daemon's browser connection for as long as the manager lives.
async fn watch(inner: Weak<Inner>, mut events: broadcast::Receiver<CdpEvent>) {
    loop {
        let event = events.recv().await;
        let Some(inner) = inner.upgrade() else {
            return;
        };
        match event {
            Ok(e) => inner.on_event(&e),
            Err(broadcast::error::RecvError::Lagged(_)) => inner.reconcile().await,
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

async fn detach(conn: &CdpConn, session: &str) {
    let _ = conn
        .send(
            "Target.detachFromTarget",
            json!({ "sessionId": session }),
            None,
        )
        .await;
}

/// Navigates the tab on a CDP session of its own (so the focus session keeps its state)
/// and waits for the load event. A page that loads slowly is not an error; a navigation
/// that fails is.
async fn open_url(conn: &CdpConn, target: &str, url: &str) -> Result<(), RpcError> {
    let session = conn.attach(target).await.map_err(browser_failed)?;
    let navigate = async {
        let mut events = conn.events();
        conn.send("Page.enable", json!({}), Some(&session))
            .await
            .map_err(browser_failed)?;
        let r = conn
            .send("Page.navigate", json!({ "url": url }), Some(&session))
            .await
            .map_err(browser_failed)?;
        if let Some(err) = r.get("errorText").and_then(Value::as_str) {
            return Err(rpc_error(
                codes::INVALID_PARAMS,
                format!("opening {url} failed: {err}"),
            ));
        }
        let loaded = async {
            loop {
                match events.recv().await {
                    Ok(e)
                        if e.method == "Page.loadEventFired"
                            && e.session_id.as_deref() == Some(session.as_str()) =>
                    {
                        return;
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                    _ => {}
                }
            }
        };
        let _ = tokio::time::timeout(LOAD_TIMEOUT, loaded).await;
        Ok(())
    };
    let r = navigate.await;
    detach(conn, &session).await;
    r
}

/// The tabs of a session's group that no other session owns: what closing the session takes
/// besides its own tabs.
fn strays(members: Vec<String>, others: &HashSet<String>) -> Vec<String> {
    members
        .into_iter()
        .filter(|m| !others.contains(m))
        .collect()
}

/// Which of the session's tabs `close_blank_tabs_except` closes: nothing unless `keep` is a
/// live tab of the session; otherwise its blank tabs that no page opened (a popup still
/// loading about:blank has an opener and stays).
fn blank_to_close(
    pages: &[crate::cdp::TargetInfo],
    own: &HashSet<String>,
    keep: &str,
) -> BTreeSet<String> {
    let keep_alive = own.contains(keep) && pages.iter().any(|t| t.target_id == keep);
    if !keep_alive {
        return BTreeSet::new();
    }
    pages
        .iter()
        .filter(|t| own.contains(&t.target_id) && t.target_id != keep)
        .filter(|t| t.url == "about:blank" && t.opener_id.is_none())
        .map(|t| t.target_id.clone())
        .collect()
}

const CLOSE_BUDGET: Duration = Duration::from_secs(2);
const CLOSE_INTERVAL: Duration = Duration::from_millis(100);

/// Runs `attempt` until it succeeds, pausing `interval` between tries, for at most `budget`.
/// The last error is returned when the budget is used up (`attempt` runs at least once).
async fn retry_within<F, Fut>(
    budget: Duration,
    interval: Duration,
    mut attempt: F,
) -> anyhow::Result<()>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<()>>,
{
    let deadline = tokio::time::Instant::now() + budget;
    loop {
        match attempt().await {
            Ok(()) => return Ok(()),
            Err(e) if tokio::time::Instant::now() + interval >= deadline => return Err(e),
            Err(_) => tokio::time::sleep(interval).await,
        }
    }
}

/// Closes the tabs that still exist. The bridge refuses a whole call when one id is
/// unknown, and a tab can disappear at any moment (or be too new for the bridge's target
/// list), so the live set is read before every try and the call is retried for up to
/// `CLOSE_BUDGET`. A tab that still cannot be closed is named (id only) on stderr.
async fn close_tabs(
    conn: &CdpConn,
    bridge: &dyn TabBridge,
    targets: &BTreeSet<String>,
) -> anyhow::Result<()> {
    let result = retry_within(CLOSE_BUDGET, CLOSE_INTERVAL, || async {
        let live: HashSet<String> = page_targets(conn)
            .await?
            .into_iter()
            .map(|t| t.target_id)
            .collect();
        let open: Vec<String> = targets
            .iter()
            .filter(|t| live.contains(*t))
            .cloned()
            .collect();
        if open.is_empty() {
            return Ok(());
        }
        bridge.close_targets(&open).await
    })
    .await;
    if result.is_err() {
        let left: HashSet<String> = page_targets(conn)
            .await
            .map(|p| p.into_iter().map(|t| t.target_id).collect())
            .unwrap_or_else(|_| targets.iter().cloned().collect());
        for t in targets.iter().filter(|t| left.contains(*t)) {
            eprintln!("pegboard: could not close tab {t}");
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use pegboard_protocol::SessionId;

    #[test]
    fn commands_wait_while_old_tabs_are_set_up() {
        assert!(early_setup_gate(false).is_ok());
        let e = early_setup_gate(true).unwrap_err();
        assert_eq!(e.code, codes::BROWSER_FAILED);
        assert!(e.message.contains("still setting up"), "{e:?}");
    }

    #[test]
    fn remote_sessions_are_marked_in_their_title() {
        let id = SessionId("s_abcdefgh".into());
        assert_eq!(session_title(Some("가격"), &id, false), "가격");
        assert_eq!(session_title(Some("가격"), &id, true), "[원격] 가격");
        assert_eq!(session_title(None, &id, true), "[원격] s_abcdefgh");
        let long = session_title(Some(&"a".repeat(200)), &id, true);
        assert_eq!(long.chars().count(), 60);
        assert!(long.starts_with("[원격] ") && long.ends_with('…'));
        let exact = session_title(Some(&"a".repeat(55)), &id, true);
        assert_eq!(exact, format!("[원격] {}", "a".repeat(55)));
    }

    #[test]
    fn origin_is_checked_and_its_name_filtered() {
        use pegboard_protocol::OriginVia;
        let o = |device: &str, name: &str| SessionOrigin {
            via: OriginVia::Relay,
            device: device.into(),
            device_name: name.into(),
        };
        let got = checked_origin(&o("d_abcdefgh23456712", "lap\u{202e}top\n")).unwrap();
        assert_eq!(got.device, "d_abcdefgh23456712");
        let got = checked_origin(&o("d_abc", "evil\u{202E}gnp.exe\nx")).unwrap();
        assert!(!got.device_name.contains('\u{202E}'));
        assert!(!got.device_name.contains('\n'));
        assert!(got.device_name.contains("\\u{202e}"));
        assert!(checked_origin(&o(&"x".repeat(3), "a")).is_err());
        assert!(checked_origin(&o("d_ABC", "a")).is_err());
        assert!(checked_origin(&o("r_abc", "a")).is_err());
        assert!(checked_origin(&o("ssh", "203.0.113.4")).is_ok());
        let long = checked_origin(&o("ssh", &"n".repeat(100))).unwrap();
        assert!(long.device_name.chars().count() <= 61);
    }

    #[test]
    fn group_title_handles_odd_names() {
        let id = SessionId("s_abcdefgh".into());
        assert_eq!(group_title(None, &id), "s_abcdefgh");
        assert_eq!(group_title(Some("   "), &id), "s_abcdefgh");
        assert_eq!(group_title(Some("가격 조사 🔎"), &id), "가격 조사 🔎");
        let long = group_title(Some(&"가".repeat(200)), &id);
        assert_eq!(long.chars().count(), 60);
        assert!(long.ends_with('…'));
        assert_eq!(group_title(Some(&"a".repeat(60)), &id), "a".repeat(60));
    }

    #[tokio::test]
    async fn retry_within_retries_until_success_and_gives_up_after_the_budget() {
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let r = retry_within(
            Duration::from_secs(2),
            Duration::from_millis(10),
            || async {
                if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2 {
                    anyhow::bail!("unknown target")
                }
                Ok(())
            },
        )
        .await;
        assert!(r.is_ok());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);

        let started = std::time::Instant::now();
        let r = retry_within(
            Duration::from_millis(100),
            Duration::from_millis(20),
            || async { anyhow::bail!("still unknown") },
        )
        .await;
        assert!(r.unwrap_err().to_string().contains("still unknown"));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    fn page(id: &str, url: &str, opener: Option<&str>) -> crate::cdp::TargetInfo {
        crate::cdp::TargetInfo {
            target_id: id.into(),
            kind: "page".into(),
            url: url.into(),
            browser_context_id: None,
            opener_id: opener.map(String::from),
        }
    }

    #[test]
    fn blank_cleanup_keeps_the_bound_tab_popups_and_foreign_tabs() {
        let pages = vec![
            page("keep", "http://a.test/", None),
            page("blank", "about:blank", None),
            page("popup", "about:blank", Some("keep")),
            page("page", "http://b.test/", None),
            page("foreign", "about:blank", None),
        ];
        let own: HashSet<String> = ["keep", "blank", "popup", "page"].map(String::from).into();
        assert_eq!(
            blank_to_close(&pages, &own, "keep"),
            BTreeSet::from(["blank".to_string()])
        );
        // The bound tab is not in the session, or not alive: nothing is closed.
        assert!(blank_to_close(&pages, &own, "foreign").is_empty());
        assert!(blank_to_close(&pages, &own, "gone").is_empty());
        let own_gone: HashSet<String> = ["gone", "blank"].map(String::from).into();
        assert!(blank_to_close(&pages, &own_gone, "gone").is_empty());
    }

    #[test]
    fn closing_leaves_the_group_tabs_of_other_sessions() {
        let others: HashSet<String> = ["theirs".to_string()].into();
        let members = vec![
            "mine".to_string(),
            "theirs".to_string(),
            "human".to_string(),
        ];
        assert_eq!(strays(members, &others), vec!["mine", "human"]);
    }

    #[test]
    fn group_colors_cycle() {
        assert_eq!(group_color(0), "grey");
        assert_eq!(group_color(8), "orange");
        assert_eq!(group_color(9), "grey");
        assert_eq!(group_color(10), "blue");
    }
}

#[cfg(test)]
mod shared_rules_tests {
    use super::SharedRules;
    use crate::sync::Rules;
    use pegboard_protocol::ActionClass;

    /// Phase 5 design, "적용": tightening reaches open sessions at once, loosening waits until no
    /// session is open (security review, minor); new sessions are checked against the
    /// rules as they are now, and unreadable settings stop only new sessions.
    #[test]
    fn open_sessions_tighten_at_once_and_loosen_only_after() {
        let r = SharedRules::default();
        let strict = Rules {
            deny: vec![ActionClass::Eval],
            forbid_clipboard: true,
            ..Rules::default()
        };
        assert!(r.set(strict.clone()));
        assert_eq!(*r.get(), strict);
        assert!(r.set(Rules::default()));
        assert_eq!(*r.for_new(), Rules::default());
        assert_eq!(*r.get(), strict, "open sessions keep the tighter rules");
        r.settle();
        assert_eq!(*r.get(), Rules::default());
        r.set(Rules {
            unreadable: true,
            ..strict.clone()
        });
        assert!(r.for_new().unreadable);
        assert!(!r.get().unreadable);
        assert_eq!(r.get().deny, strict.deny);
    }
}
