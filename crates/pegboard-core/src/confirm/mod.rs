//! The confirmation broker: a command that asks a person waits here for an answer
//! (phase 3b design, "확인 중개자").
//!
//! The broker holds the table of waiting confirmations, the clock and the race between
//! responders: API subscribers (`confirm.subscribe`, any configuration) and the browser
//! (the fork's `Pegboard` domain). A subscriber answers for every session, or, scoped to an
//! origin (`confirm.subscribe {origin: "d_…"}`, the relay for one device), only for the
//! sessions that device made through the relay (phase 5 design, item 3a-53). The first answer ends
//! a confirmation; a late one is `confirm_not_found`. A confirmation also ends when its time is up,
//! when its session closes or the daemon stops, and when nobody is left who could answer it.

pub mod details;
pub mod staging;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use async_trait::async_trait;
use pegboard_protocol::{
    codes, ActionClass, ApiConfirmRespondParams, ConfirmAnswer, ConfirmBy, ConfirmDetail,
    ConfirmOutcome, ConfirmRequired, ConfirmResolved, ConfirmRespondParams, RpcError, SessionId,
    SessionPolicy,
};
use rand::RngCore;
use tokio::sync::{broadcast, oneshot};
use tokio::time::Instant;

/// How long a person has to answer; then the command is denied.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(60);

/// How long closing the browser's window may hold up the end of a confirmation.
const CANCEL_LIMIT: Duration = Duration::from_secs(5);

/// Notices a subscriber may fall behind by before its connection is dropped.
const NOTICE_BACKLOG: usize = 256;

/// Subscribers for every session at once: they hold API connections, which are capped too.
pub const MAX_SUBSCRIBERS: usize = 8;

/// Subscribers scoped to one origin at once (a relay's stream and, for a moment, the one it
/// replaces), and scoped subscribers in all. Counted apart from `MAX_SUBSCRIBERS`, so no
/// device's streams take the places of the machine's own subscribers or of other devices'
/// (an account has at most 20 members, phase 5 design, item 3a-16).
pub const MAX_PER_ORIGIN: usize = 2;
pub const MAX_SCOPED_SUBSCRIBERS: usize = 40;

/// `PEGBOARD_TEST_CONFIRM_TIMEOUT_MS` (a test hook, with `PEGBOARD_TEST_HOOKS`), else
/// `CONFIRM_TIMEOUT`. The hook only shortens the wait, so a client that waits
/// `CONFIRM_TIMEOUT` for a command (`api::Client`) never gives up before the daemon.
pub fn confirm_timeout() -> Duration {
    timeout_with(
        crate::testenv::hooks(),
        crate::testenv::var("PEGBOARD_TEST_CONFIRM_TIMEOUT_MS").as_deref(),
    )
}

fn timeout_with(hooks: bool, value: Option<&str>) -> Duration {
    match value
        .filter(|_| hooks)
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        Some(ms) if ms > 0 => Duration::from_millis(ms).min(CONFIRM_TIMEOUT),
        _ => CONFIRM_TIMEOUT,
    }
}

/// 128 random bits from the OS generator as 32 lowercase hex characters.
fn new_confirm_id() -> String {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    data_encoding::HEXLOWER.encode(&bytes)
}

/// Where the browser shows a confirmation: the session's agent profile (its directory and
/// browser context) and its tabs, the one the command acts on first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmPlace {
    pub browser_context_id: String,
    pub profile_directory: String,
    pub target_ids: Vec<String>,
}

/// A question for a person about one command.
#[derive(Debug, Clone)]
pub struct ConfirmAsk {
    pub session_id: SessionId,
    pub session_name: String,
    pub profile: String,
    pub class: ActionClass,
    pub details: Vec<ConfirmDetail>,
    /// Whether "allow for the rest of the session" is offered. The broker narrows it: an
    /// upload grant needs the session's upload directory.
    pub offer_allow_for_session: bool,
    /// Where the browser can show it; `None`: the browser is no responder for it.
    pub place: Option<ConfirmPlace>,
}

/// How a question ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmDecision {
    pub confirm_id: String,
    pub outcome: ConfirmOutcome,
    pub by: Option<ConfirmBy>,
    pub waited: Duration,
}

/// The browser as a responder: it shows a window for a confirmation and closes it again.
/// Its answers come back through `ConfirmBroker::respond` with `ConfirmBy::Browser`.
#[async_trait]
pub trait BrowserResponder: Send + Sync {
    /// Shows the window; an error means it cannot (the browser drops out of that
    /// confirmation).
    async fn show(&self, req: &ConfirmRequired, place: &ConfirmPlace) -> anyhow::Result<()>;
    /// Closes the window, if it is still open.
    async fn cancel(&self, confirm_id: &str);
}

/// What subscribers are told (`confirm.required`, `confirm.resolved`).
#[derive(Debug, Clone)]
pub enum ConfirmNotice {
    Required(ConfirmRequired),
    Resolved(ConfirmResolved),
}

/// The policy of an open session (the daemon's session manager); `None` for one it does
/// not know.
pub type PolicyLookup = Arc<dyn Fn(&SessionId) -> Option<SessionPolicy> + Send + Sync>;

/// The device that made an open session through a relay (its origin's member ID, `d_…`);
/// `None` for a local session, an ssh one, or one the daemon does not know.
pub type OriginLookup = Arc<dyn Fn(&SessionId) -> Option<String> + Send + Sync>;

/// The relay device that made a session of this origin (`OriginLookup`): a relay origin's
/// device; `None` for a local session or an ssh one.
pub fn relay_device(origin: Option<pegboard_protocol::SessionOrigin>) -> Option<String> {
    origin
        .filter(|o| o.via == pegboard_protocol::OriginVia::Relay)
        .map(|o| o.device)
}

/// Whose questions a subscriber answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmScope {
    /// Every session's (`confirm.subscribe` with no `origin`).
    All,
    /// Only those of sessions the device made through the relay
    /// (`confirm.subscribe {origin: "d_…"}`).
    Origin(String),
}

/// A notice with the origin of its session, for subscribers scoped to an origin.
type Tagged = (Option<String>, ConfirmNotice);

/// How a confirmation ended, as sent to its asker.
#[derive(Debug, Clone)]
struct Ending {
    outcome: ConfirmOutcome,
    by: Option<ConfirmBy>,
    /// The browser still had it (so its window is closed).
    in_browser: bool,
}

struct Entry {
    req: ConfirmRequired,
    seq: u64,
    tx: oneshot::Sender<Ending>,
    /// The browser is one of its responders.
    in_browser: bool,
    /// The relay device that made its session (`OriginLookup`), when one did.
    origin: Option<String>,
}

struct Table {
    pending: HashMap<String, Entry>,
    /// Classes a person allowed for the rest of a session.
    granted: HashMap<SessionId, Vec<ActionClass>>,
    /// Sessions being closed: a question of theirs is cancelled at once.
    closing: HashSet<SessionId>,
    browser: Option<Arc<dyn BrowserResponder>>,
    /// Subscribers for every session.
    subscribers: usize,
    /// Subscribers scoped to an origin, by origin.
    scoped: HashMap<String, usize>,
    /// The daemon is stopping: every question is cancelled.
    closed: bool,
    seq: u64,
    lookup: Option<PolicyLookup>,
    origins: Option<OriginLookup>,
    notices: broadcast::Sender<ConfirmNotice>,
    /// The same notices with their session's origin (scoped subscribers read these).
    tagged: broadcast::Sender<Tagged>,
}

impl Table {
    /// Ends a waiting confirmation and tells the subscribers, under the table's lock;
    /// `None` when it was not waiting any more.
    fn end(&mut self, id: &str, outcome: ConfirmOutcome, by: Option<ConfirmBy>) -> Option<Ending> {
        let entry = self.pending.remove(id)?;
        let ending = Ending {
            outcome,
            by: by.clone(),
            in_browser: entry.in_browser,
        };
        let _ = entry.tx.send(ending.clone());
        self.notify(
            entry.origin,
            ConfirmNotice::Resolved(ConfirmResolved {
                confirm_id: id.to_string(),
                outcome,
                by,
            }),
        );
        Some(ending)
    }

    /// Tells every subscriber and observer (scoped subscribers pick their origin's).
    fn notify(&self, origin: Option<String>, notice: ConfirmNotice) {
        let _ = self.notices.send(notice.clone());
        let _ = self.tagged.send((origin, notice));
    }

    /// Whether an API subscriber answers a question of a session with this origin: one for
    /// every session, or one scoped to that origin.
    fn subscribed_for(&self, origin: Option<&str>) -> bool {
        self.subscribers > 0 || origin.is_some_and(|o| self.scoped.get(o).is_some_and(|n| *n > 0))
    }

    /// Ends every confirmation nobody can answer any more.
    fn end_unanswerable(&mut self) {
        let orphans: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, e)| !e.in_browser && !self.subscribed_for(e.origin.as_deref()))
            .map(|(id, _)| id.clone())
            .collect();
        for id in orphans {
            self.end(&id, ConfirmOutcome::NoResponder, None);
        }
    }
}

/// Whether a person may allow `class` for the rest of the session. An upload grant makes
/// every later upload of the session go unasked: only a session bound to an upload
/// directory may have one (phase 3b design, "업로드"), and one whose policy is unknown may not.
fn grantable(lookup: Option<&PolicyLookup>, session: &SessionId, class: ActionClass) -> bool {
    class != ActionClass::Upload
        || lookup
            .and_then(|f| f(session))
            .is_some_and(|p| p.upload_dir.is_some())
}

fn rfc3339_in(after: Duration) -> String {
    (time::OffsetDateTime::now_utc() + after)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

pub struct ConfirmBroker {
    timeout: Duration,
    table: Mutex<Table>,
    /// Woken when a session begins to close or the daemon stops (`until_closing`).
    closing_changed: tokio::sync::Notify,
    me: Weak<ConfirmBroker>,
    /// The copies uploads were asked about and sent (`staging`).
    copies: Arc<staging::CopyStore>,
}

/// Closes a browser window in the background (the caller holds no lock and does not wait).
fn cancel_in_background(browser: Arc<dyn BrowserResponder>, ids: Vec<String>) {
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    rt.spawn(async move {
        for id in ids {
            let _ = tokio::time::timeout(CANCEL_LIMIT, browser.cancel(&id)).await;
        }
    });
}

/// Notices for one subscriber. While it lives the broker counts it as a responder for
/// the sessions of its scope; dropping it ends the confirmations nobody else can answer.
pub struct ConfirmSubscription {
    rx: Notices,
    broker: Weak<ConfirmBroker>,
}

enum Notices {
    All(broadcast::Receiver<ConfirmNotice>),
    /// Only the notices of sessions with this origin.
    Origin(String, broadcast::Receiver<Tagged>),
}

impl ConfirmSubscription {
    /// The next notice of its scope. `Lagged` means notices were lost (the subscriber fell
    /// behind).
    pub async fn recv(&mut self) -> Result<ConfirmNotice, broadcast::error::RecvError> {
        match &mut self.rx {
            Notices::All(rx) => rx.recv().await,
            Notices::Origin(origin, rx) => loop {
                let (o, n) = rx.recv().await?;
                if o.as_deref() == Some(origin.as_str()) {
                    return Ok(n);
                }
            },
        }
    }

    pub fn try_recv(&mut self) -> Result<ConfirmNotice, broadcast::error::TryRecvError> {
        match &mut self.rx {
            Notices::All(rx) => rx.try_recv(),
            Notices::Origin(origin, rx) => loop {
                let (o, n) = rx.try_recv()?;
                if o.as_deref() == Some(origin.as_str()) {
                    return Ok(n);
                }
            },
        }
    }
}

impl Drop for ConfirmSubscription {
    fn drop(&mut self) {
        if let Some(broker) = self.broker.upgrade() {
            let mut t = broker.table.lock().unwrap();
            match &self.rx {
                Notices::All(_) => t.subscribers -= 1,
                Notices::Origin(origin, _) => {
                    if let Some(n) = t.scoped.get_mut(origin) {
                        *n -= 1;
                        if *n == 0 {
                            t.scoped.remove(origin);
                        }
                    }
                }
            }
            t.end_unanswerable();
        }
    }
}

/// Ends the confirmation if its asker goes away before it ended (the command's future was
/// dropped), so nothing waits for an answer nobody reads.
struct Abandon<'a> {
    broker: &'a ConfirmBroker,
    id: &'a str,
    browser: Option<Arc<dyn BrowserResponder>>,
    armed: bool,
}

impl Drop for Abandon<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let ending =
            self.broker
                .table
                .lock()
                .unwrap()
                .end(self.id, ConfirmOutcome::Cancelled, None);
        if let (
            Some(Ending {
                in_browser: true, ..
            }),
            Some(browser),
        ) = (ending, self.browser.clone())
        {
            cancel_in_background(browser, vec![self.id.to_string()]);
        }
    }
}

impl ConfirmBroker {
    pub fn new(timeout: Duration) -> Arc<ConfirmBroker> {
        let (notices, _) = broadcast::channel(NOTICE_BACKLOG);
        let (tagged, _) = broadcast::channel(NOTICE_BACKLOG);
        Arc::new_cyclic(|me| ConfirmBroker {
            timeout,
            table: Mutex::new(Table {
                pending: HashMap::new(),
                granted: HashMap::new(),
                closing: HashSet::new(),
                browser: None,
                subscribers: 0,
                scoped: HashMap::new(),
                closed: false,
                seq: 0,
                lookup: None,
                origins: None,
                notices,
                tagged,
            }),
            closing_changed: tokio::sync::Notify::new(),
            me: me.clone(),
            copies: staging::CopyStore::new(),
        })
    }

    /// How long a person has to answer.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Ends once the session has begun to close (`cancel_session`) or the daemon stops
    /// (`cancel_all`); at once if that already happened. A command preparing a question
    /// races this, so a close never waits for the preparation.
    pub async fn until_closing(&self, id: &SessionId) {
        loop {
            let notified = self.closing_changed.notified();
            tokio::pin!(notified);
            // Registered before the check, so a wake between the two is not lost.
            notified.as_mut().enable();
            {
                let t = self.table.lock().unwrap();
                if t.closed || t.closing.contains(id) {
                    return;
                }
            }
            notified.await;
        }
    }

    /// Tells the broker the policies of the open sessions (what may be granted for a
    /// session). Without it no upload is ever granted for a session.
    pub fn set_policy_lookup(&self, lookup: PolicyLookup) {
        self.table.lock().unwrap().lookup = Some(lookup);
    }

    /// Tells the broker which relay device made each open session. Without it only
    /// subscribers for every session answer (a scoped one answers nothing).
    pub fn set_origin_lookup(&self, lookup: OriginLookup) {
        self.table.lock().unwrap().origins = Some(lookup);
    }

    /// The relay device that made the session, when one did (outside the table's lock: it
    /// reaches into the session manager).
    fn origin_of(&self, session: &SessionId) -> Option<String> {
        let lookup = self.table.lock().unwrap().origins.clone();
        lookup.and_then(|f| f(session))
    }

    /// Whether a question of `session` asked now would have a responder: a subscriber for
    /// every session or for the session's origin, or the browser when the question has a
    /// place to show it (`with_place`). A command that must do work before it asks (an
    /// upload copies its files) looks first, so with nobody to answer it is denied without
    /// touching a file. `ask` decides again.
    pub fn has_responder(&self, session: &SessionId, with_place: bool) -> bool {
        let origin = self.origin_of(session);
        let t = self.table.lock().unwrap();
        !t.closed && (t.subscribed_for(origin.as_deref()) || (with_place && t.browser.is_some()))
    }

    /// Asks the responders and waits for the first answer, the time limit, a cancel, or
    /// the last responder leaving. With no responder it returns `NoResponder` at once.
    pub async fn ask(&self, ask: ConfirmAsk) -> ConfirmDecision {
        let started = Instant::now();
        let confirm_id = new_confirm_id();
        let decided = |outcome, by| ConfirmDecision {
            confirm_id: confirm_id.clone(),
            outcome,
            by,
            waited: started.elapsed(),
        };
        // Called outside the table's lock: it reaches into the session manager.
        let lookup = self.table.lock().unwrap().lookup.clone();
        let offer =
            ask.offer_allow_for_session && grantable(lookup.as_ref(), &ask.session_id, ask.class);
        let origin = self.origin_of(&ask.session_id);
        let (tx, mut rx) = oneshot::channel();
        let (browser, req) = {
            let mut t = self.table.lock().unwrap();
            // The daemon is stopping, or the session closing (its close cancelled what
            // was waiting; nothing of it may be approved after that).
            if t.closed || t.closing.contains(&ask.session_id) {
                return decided(ConfirmOutcome::Cancelled, None);
            }
            let browser = t.browser.clone().filter(|_| ask.place.is_some());
            if browser.is_none() && !t.subscribed_for(origin.as_deref()) {
                return decided(ConfirmOutcome::NoResponder, None);
            }
            let req = ConfirmRequired {
                confirm_id: confirm_id.clone(),
                session_id: ask.session_id.clone(),
                session_name: ask.session_name.clone(),
                profile: ask.profile.clone(),
                class: ask.class,
                details: ask.details.clone(),
                offer_allow_for_session: offer,
                expires_at: rfc3339_in(self.timeout),
            };
            t.seq += 1;
            let seq = t.seq;
            t.pending.insert(
                confirm_id.clone(),
                Entry {
                    req: req.clone(),
                    seq,
                    tx,
                    in_browser: browser.is_some(),
                    origin: origin.clone(),
                },
            );
            // Under the lock, so a subscriber either is counted and told, or is neither
            // (and finds it with `confirm.list`).
            t.notify(origin, ConfirmNotice::Required(req.clone()));
            (browser, req)
        };
        let mut abandon = Abandon {
            broker: self,
            id: &confirm_id,
            browser: browser.clone(),
            armed: true,
        };
        let show = async {
            match (&browser, &ask.place) {
                (Some(b), Some(place)) => b.show(&req, place).await,
                _ => Ok(()),
            }
        };
        tokio::pin!(show);
        let mut showing = browser.is_some();
        let deadline = tokio::time::sleep_until(started + self.timeout);
        tokio::pin!(deadline);
        let mut timing = true;
        // Every ending goes through the table, so the first one wins; this loop only
        // reads what it was.
        let ending = loop {
            tokio::select! {
                ending = &mut rx => break ending.unwrap_or(Ending {
                    outcome: ConfirmOutcome::Cancelled,
                    by: None,
                    in_browser: false,
                }),
                shown = &mut show, if showing => {
                    showing = false;
                    if let Err(e) = shown {
                        eprintln!("pegboard: the browser cannot show confirmation {confirm_id}: {e:#}");
                        self.browser_dropped_out(&confirm_id);
                        // It may have shown a window all the same.
                        if let Some(b) = &browser {
                            cancel_in_background(b.clone(), vec![confirm_id.clone()]);
                        }
                    }
                }
                _ = &mut deadline, if timing => {
                    timing = false;
                    self.table.lock().unwrap().end(&confirm_id, ConfirmOutcome::TimedOut, None);
                }
            }
        };
        abandon.armed = false;
        // The subscribers were told when it ended; the window closes after.
        if ending.in_browser {
            if let Some(b) = &browser {
                let _ = tokio::time::timeout(CANCEL_LIMIT, b.cancel(&confirm_id)).await;
            }
        }
        decided(ending.outcome, ending.by)
    }

    /// The browser could not show the confirmation: it is no responder for it.
    fn browser_dropped_out(&self, id: &str) {
        let mut t = self.table.lock().unwrap();
        let Some(entry) = t.pending.get_mut(id) else {
            return;
        };
        entry.in_browser = false;
        let origin = entry.origin.clone();
        if !t.subscribed_for(origin.as_deref()) {
            t.end(id, ConfirmOutcome::NoResponder, None);
        }
    }

    /// An answer. It ends the one confirmation it names; "allow for the session" adds that
    /// confirmation's class to that confirmation's session, nothing else.
    pub fn respond(&self, p: &ConfirmRespondParams, by: ConfirmBy) -> Result<(), RpcError> {
        let not_found = || RpcError {
            code: codes::CONFIRM_NOT_FOUND.to_string(),
            message: "no confirmation with that id is waiting (it was answered, timed out \
                      or never was)"
                .to_string(),
            data: None,
        };
        let invalid = |message: &str| RpcError {
            code: codes::INVALID_PARAMS.to_string(),
            message: message.to_string(),
            data: None,
        };
        let (session, class, offered, lookup) = {
            let t = self.table.lock().unwrap();
            let entry = t.pending.get(&p.confirm_id).ok_or_else(not_found)?;
            // The browser answers only what it was asked (and still shows).
            if by == ConfirmBy::Browser && !entry.in_browser {
                return Err(not_found());
            }
            (
                entry.req.session_id.clone(),
                entry.req.class,
                entry.req.offer_allow_for_session,
                t.lookup.clone(),
            )
        };
        let outcome = match p.answer {
            ConfirmAnswer::Approve => ConfirmOutcome::Approved,
            ConfirmAnswer::Deny => ConfirmOutcome::Denied,
            ConfirmAnswer::AllowForSession => {
                if !offered {
                    return Err(invalid(
                        "this confirmation does not offer allowForSession; answer approve or deny",
                    ));
                }
                // Checked again here, against the session's policy, not only by what was
                // offered when asking.
                if !grantable(lookup.as_ref(), &session, class) {
                    return Err(invalid(
                        "uploads can be allowed for the rest of a session only when it has \
                         --upload-dir; answer approve or deny",
                    ));
                }
                ConfirmOutcome::ApprovedForSession
            }
        };
        let mut t = self.table.lock().unwrap();
        match t.pending.get(&p.confirm_id) {
            Some(e) if by != ConfirmBy::Browser || e.in_browser => {}
            _ => return Err(not_found()),
        }
        if outcome == ConfirmOutcome::ApprovedForSession {
            let granted = t.granted.entry(session).or_default();
            if !granted.contains(&class) {
                granted.push(class);
            }
        }
        t.end(&p.confirm_id, outcome, Some(by));
        Ok(())
    }

    /// The session is closing: its waiting confirmations end (`Cancelled`), and so does
    /// any question of it until `forget_session` (closed) or `reopen_session` (the close
    /// failed). Other sessions wait on.
    pub fn cancel_session(&self, id: &SessionId) {
        let mut t = self.table.lock().unwrap();
        t.closing.insert(id.clone());
        let ids: Vec<String> = t
            .pending
            .iter()
            .filter(|(_, e)| &e.req.session_id == id)
            .map(|(cid, _)| cid.clone())
            .collect();
        for cid in ids {
            t.end(&cid, ConfirmOutcome::Cancelled, None);
        }
        drop(t);
        self.closing_changed.notify_waiters();
    }

    /// The daemon is stopping: every waiting confirmation is cancelled, and so is every
    /// later question.
    pub fn cancel_all(&self) {
        let mut t = self.table.lock().unwrap();
        t.closed = true;
        let ids: Vec<String> = t.pending.keys().cloned().collect();
        for cid in ids {
            t.end(&cid, ConfirmOutcome::Cancelled, None);
        }
        drop(t);
        self.closing_changed.notify_waiters();
    }

    /// The session has closed: what a person allowed for it, its closing mark and the
    /// copies of its uploads go.
    pub fn forget_session(&self, id: &SessionId) {
        {
            let mut t = self.table.lock().unwrap();
            t.granted.remove(id);
            t.closing.remove(id);
        }
        self.copies.forget(id);
    }

    /// The copies uploads were asked about and sent, with their budgets.
    pub fn copies(&self) -> Arc<staging::CopyStore> {
        self.copies.clone()
    }

    /// The session's close failed and it stays open: it may be asked again (its grants
    /// are kept).
    pub fn reopen_session(&self, id: &SessionId) {
        self.table.lock().unwrap().closing.remove(id);
    }

    /// The classes a person allowed for the rest of the session.
    pub fn granted(&self, id: &SessionId) -> Vec<ActionClass> {
        self.table
            .lock()
            .unwrap()
            .granted
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    /// The waiting confirmations, oldest first.
    pub fn pending(&self) -> Vec<ConfirmRequired> {
        let t = self.table.lock().unwrap();
        let mut list: Vec<&Entry> = t.pending.values().collect();
        list.sort_by_key(|e| e.seq);
        list.into_iter().map(|e| e.req.clone()).collect()
    }

    /// A new subscriber for every session: a responder from now on, told of every
    /// confirmation asked and ended after this call. At most `MAX_SUBSCRIBERS` at once
    /// (`limit_exceeded`).
    pub fn subscribe(&self) -> Result<ConfirmSubscription, RpcError> {
        self.subscribe_to(ConfirmScope::All)
    }

    /// A new subscriber of `scope`: a responder from now on for the sessions of its scope
    /// only, told of their confirmations asked and ended after this call. A scope of an
    /// origin has its own limits (`MAX_PER_ORIGIN`, `MAX_SCOPED_SUBSCRIBERS`).
    pub fn subscribe_to(&self, scope: ConfirmScope) -> Result<ConfirmSubscription, RpcError> {
        let busy = |message: String| RpcError {
            code: codes::LIMIT_EXCEEDED.to_string(),
            message,
            data: None,
        };
        let mut t = self.table.lock().unwrap();
        let rx = match scope {
            ConfirmScope::All => {
                if t.subscribers >= MAX_SUBSCRIBERS {
                    return Err(busy(format!(
                        "at most {MAX_SUBSCRIBERS} confirmation subscribers at once"
                    )));
                }
                t.subscribers += 1;
                Notices::All(t.notices.subscribe())
            }
            ConfirmScope::Origin(origin) => {
                let all: usize = t.scoped.values().sum();
                let mine = t.scoped.get(&origin).copied().unwrap_or(0);
                if mine >= MAX_PER_ORIGIN || all >= MAX_SCOPED_SUBSCRIBERS {
                    return Err(busy(format!(
                        "at most {MAX_PER_ORIGIN} confirmation subscribers for one origin \
                         and {MAX_SCOPED_SUBSCRIBERS} for origins at once"
                    )));
                }
                *t.scoped.entry(origin.clone()).or_insert(0) += 1;
                Notices::Origin(origin, t.tagged.subscribe())
            }
        };
        Ok(ConfirmSubscription {
            rx,
            broker: self.me.clone(),
        })
    }

    /// Every notice from now on, for something that only shows them (the Pegboard page's
    /// change notices). Unlike `subscribe` it is no responder: it never keeps a question
    /// open that nobody can answer.
    pub fn observe(&self) -> broadcast::Receiver<ConfirmNotice> {
        self.table.lock().unwrap().notices.subscribe()
    }

    /// Sets or clears the browser responder. The waiting confirmations lose the browser
    /// they had (its link is gone); those nobody else can answer end as `NoResponder`.
    /// The old browser's windows are closed (in the background; a link that is gone just
    /// fails).
    pub fn set_browser(&self, responder: Option<Arc<dyn BrowserResponder>>) {
        let (old, shown) = {
            let mut t = self.table.lock().unwrap();
            let old = std::mem::replace(&mut t.browser, responder);
            let mut shown = Vec::new();
            for (id, entry) in t.pending.iter_mut() {
                if std::mem::take(&mut entry.in_browser) {
                    shown.push(id.clone());
                }
            }
            t.end_unanswerable();
            (old, shown)
        };
        if let (Some(old), false) = (old, shown.is_empty()) {
            cancel_in_background(old, shown);
        }
    }
}

/// The confirmation methods a client calls on an ordinary connection: `confirm.list` and
/// `confirm.respond` (by `ConfirmBy::Api`). `None` for any other method. `confirm.subscribe`
/// turns its connection into a notice channel, so the API server handles it
/// (`api::Handler::confirm_subscription`).
pub fn confirm_method(
    broker: &ConfirmBroker,
    method: &str,
    params: &serde_json::Value,
) -> Option<Result<serde_json::Value, RpcError>> {
    match method {
        "confirm.list" => Some(Ok(serde_json::json!({ "pending": broker.pending() }))),
        "confirm.respond" => Some(
            serde_json::from_value::<ApiConfirmRespondParams>(params.clone())
                .map_err(|e| RpcError {
                    code: codes::INVALID_PARAMS.to_string(),
                    message: format!("bad params: {e}"),
                    data: None,
                })
                .and_then(|p| {
                    let by = api_answer_by(p.by)?;
                    let answer = ConfirmRespondParams {
                        confirm_id: p.confirm_id,
                        answer: p.answer,
                    };
                    broker.respond(&answer, by)
                })
                .map(|()| serde_json::json!({})),
        ),
        _ => None,
    }
}

/// Who answered through the socket: its client itself (`Api`), or a person on another
/// device whose answer the relay passes on (`remote:<device id>`, phase 5 S13; a `by` that
/// is not a device's ID never parses). A client never answers as the browser, the page or a
/// session grant. The socket cannot tell the relay from another local client, so `remote:`
/// is what the caller claims (phase 5 design, "남는 위험"): it widens nothing (any local client already
/// answers as `api`), and the log and screens show it as the relay's word.
fn api_answer_by(by: Option<ConfirmBy>) -> Result<ConfirmBy, RpcError> {
    match by {
        None => Ok(ConfirmBy::Api),
        Some(by @ ConfirmBy::Remote(_)) => Ok(by),
        Some(_) => Err(bad_by()),
    }
}

fn bad_by() -> RpcError {
    RpcError {
        code: codes::INVALID_PARAMS.to_string(),
        message: "bad params: by is \"remote:<device id>\" or absent".to_string(),
        data: None,
    }
}

#[cfg(test)]
mod tests;
