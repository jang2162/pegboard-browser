//! The Pegboard page's phase 5a methods (design S38, 6.5, 6.7, 6.8, 6.10): remote browsers,
//! their sessions and recordings, remote confirmations, the account's devices and the
//! account's synced settings.
//!
//! The work that needs the account (the device key, the verified log, the end-to-end
//! streams) is done by a `RemoteBackend` the daemon is given at start (the account role of
//! `pegboard-remote`, design S2); pegboard-core never depends on it. Without one (this
//! device is in no account) every method here answers `no_account` and the page hides what
//! is remote.
//!
//! What this module holds to, whatever the backend says:
//! - A change to the account's log (`account.grant/ungrant/rename/remove`,
//!   `settings.sync.set`) is signed only after a person approved it in the browser's own
//!   confirmation dialog (kind `account`, S8, 6.8), which says the change as a sentence with
//!   the names of the verified log. No dialog, no answer, a "no", or no answer in
//!   `ASK_TIMEOUT`: nothing is signed. One such question at a time.
//! - `account.grant` needs this device to hold `manage` on that relay (and `account.ungrant`
//!   that or to be the device), read again from the verified log before asking; the log's
//!   verifier checks it a third time.
//! - A remote confirmation (S13, 6.7) is shown in the browser's confirmation dialog headed
//!   with the relay's name, and as a card on the page; the first answer (dialog or page)
//!   wins and goes back through the relay's confirm stream.
//! - A remote recording's frames stay in memory (at most `MAX_FRAME_CACHE_BYTES`, least
//!   recently used first out), never on this device's disk (S11, failure condition 4).
//! - Every text from a remote machine reaches the page as a JSON string, its control,
//!   format and invisible characters escaped (`display_text`); the page writes it with
//!   `textContent` only (6.10).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::Duration;

use async_trait::async_trait;
use pegboard_protocol::{
    codes, ActionClass, ConfirmAnswer, ConfirmDetail, ConfirmRequired, FileData, RecordingList,
    RpcError, SessionId, SessionInfo,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use super::{shown_name, shown_profile, ListParams, RecordingFilter, Topic, UiAnswer, UiError};
use crate::cdp::CdpConn;
use crate::confirm::details::{display_text, DETAIL_VALUE_CHARS};
use crate::sync::{SyncCaps, SyncPolicy, SyncRecording, SyncedSettings};

/// The most of remote recordings' frames kept in memory (S11).
pub const MAX_FRAME_CACHE_BYTES: usize = 64 * 1024 * 1024;
/// The largest frame taken from a relay (as a local one, 3-3 U26).
pub const MAX_FRAME_BYTES: usize = super::MAX_FRAME_BYTES;
/// How long a person has to answer an account question (the dialog closes itself at 75 s).
pub const ASK_TIMEOUT: Duration = Duration::from_secs(60);
/// The most lines of the relay's audit asked for (S19).
pub const MAX_AUDIT: u64 = 500;
/// The browser value of this machine (`recordings.frame` without `browser` is the same).
pub const LOCAL: &str = "local";

/// The levels, in the log's order, and what the dialog calls each.
pub const LEVELS: [(&str, &str); 7] = [
    ("use", "원격 세션 사용"),
    ("manage", "관리"),
    ("recording.read", "녹화 보기"),
    ("screen.view", "화면 보기"),
    ("screen.input", "화면 조작"),
    ("confirm", "확인 답하기"),
    ("credential.provide", "로그인 정보 주기"),
];

/// Whether `method` is one of the methods answered here.
pub fn handles(method: &str) -> bool {
    method.starts_with("remote.")
        || method.starts_with("account.")
        || method.starts_with("settings.sync.")
}

// ---- what the backend gives ----

/// The end-to-end channel a call goes on (phase 5 design 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteChannel {
    /// `use`: the remote daemon's own methods (`session.list`).
    Core,
    /// `recording.read` (or `manage`): `recording.list`, `recording.model`, `recording.frame`.
    Recording,
    /// `manage`: `relay.audit.tail`, `relay.status`.
    Admin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberKind {
    Device,
    Relay,
}

/// A member as the verified log names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub id: String,
    pub kind: MemberKind,
    pub name: String,
    pub os: String,
    pub alive: bool,
    pub added_by: Option<String>,
    /// The log entry that added it.
    pub added_seq: u64,
}

/// The levels `device` holds on `relay` (only pairs that hold some).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GrantView {
    pub relay: String,
    pub device: String,
    pub levels: Vec<String>,
}

/// What the server says of a relay (its word only: shown as such).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceView {
    pub relay: String,
    pub online: bool,
    pub last_seen: String,
    pub version: String,
}

/// One relay's confirm stream (the account role keeps one where this device holds `confirm`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmLinkView {
    pub relay: String,
    pub connected: bool,
    pub failures: u32,
}

/// The account as this device's verified log has it, read just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountView {
    /// This device.
    pub me: String,
    pub members: Vec<MemberView>,
    pub grants: Vec<GrantView>,
    /// `None` when the server could not be asked.
    pub presence: Option<Vec<PresenceView>>,
}

impl AccountView {
    /// An alive member.
    pub fn member(&self, id: &str) -> Option<&MemberView> {
        self.members.iter().find(|m| m.id == id && m.alive)
    }

    pub fn levels(&self, relay: &str, device: &str) -> Vec<String> {
        self.grants
            .iter()
            .find(|g| g.relay == relay && g.device == device)
            .map(|g| g.levels.clone())
            .unwrap_or_default()
    }

    /// Whether this device holds `manage` on `relay`.
    pub fn manages(&self, relay: &str) -> bool {
        self.levels(relay, &self.me).iter().any(|l| l == "manage")
    }
}

/// A change to the account's log the page asks for (after the person's approval).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountChange {
    Grant {
        relay: String,
        device: String,
        levels: Vec<String>,
    },
    Ungrant {
        relay: String,
        device: String,
        levels: Vec<String>,
    },
    Rename {
        member: String,
        name: String,
    },
    Remove {
        member: String,
    },
}

/// A remote confirmation coming or going (from a relay's confirm stream).
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteConfirmEvent {
    Pending {
        relay: String,
        /// The relay's name in the verified log.
        relay_name: String,
        confirm: ConfirmRequired,
    },
    Gone {
        relay: String,
        confirm_id: String,
    },
}

/// The account's work, done by the device's account role (`pegboard-remote`). Errors use
/// the core API's codes (`not_logged_in` when this device is in no account any more).
#[async_trait]
pub trait RemoteBackend: Send + Sync {
    /// The verified log, read again now.
    async fn account(&self) -> Result<AccountView, RpcError>;
    /// The confirm streams now.
    fn confirm_links(&self) -> Vec<ConfirmLinkView>;
    /// One request to `relay` on `channel` (a stream of this device's, within its limits).
    async fn call(
        &self,
        relay: &str,
        channel: RemoteChannel,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError>;
    /// Signs and logs `change` (the log's own rules checked again).
    async fn change(&self, change: &AccountChange) -> Result<(), RpcError>;
    /// The account's synced settings (`None`: none yet).
    async fn sync_get(&self) -> Result<Option<SyncedSettings>, RpcError>;
    /// Seals and logs `new` as the version after `based_on`; `conflict` when another device
    /// changed them since.
    async fn sync_set(
        &self,
        new: SyncedSettings,
        based_on: Option<u64>,
    ) -> Result<SyncedSettings, RpcError>;
    /// The remote confirmations as they come and go. Taken once.
    fn confirm_events(&self) -> mpsc::UnboundedReceiver<RemoteConfirmEvent>;
    /// Answers a remote confirmation through `relay`'s confirm stream.
    async fn respond_confirm(
        &self,
        relay: &str,
        confirm_id: &str,
        answer: ConfirmAnswer,
    ) -> Result<(), RpcError>;
}

// ---- the person's dialog ----

/// What the browser's confirmation dialog shows (`Pegboard.requestConfirmation`).
#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    /// A change of the account's log, said as a sentence.
    Account {
        confirm_id: String,
        summary: String,
        details: Vec<ConfirmDetail>,
    },
    /// A remote session's confirmation, under the relay's name.
    Remote {
        confirm_id: String,
        relay: String,
        relay_name: String,
        /// As shown (escaped), its `confirm_id` the relay's.
        confirm: ConfirmRequired,
    },
}

impl Question {
    /// The id the dialog and its answer carry (this daemon's own, never the relay's).
    pub fn confirm_id(&self) -> &str {
        match self {
            Question::Account { confirm_id, .. } | Question::Remote { confirm_id, .. } => {
                confirm_id
            }
        }
    }

    /// The params of `Pegboard.requestConfirmation` (docs/plans/phase5-notes/ui-protocol-5a.md).
    pub fn request_params(&self) -> Value {
        match self {
            Question::Account {
                confirm_id,
                summary,
                details,
            } => json!({
                "confirmId": confirm_id,
                "kind": "account",
                "summary": summary,
                "details": details,
                "offerAllowForSession": false,
            }),
            Question::Remote {
                confirm_id,
                relay,
                relay_name,
                confirm,
            } => json!({
                "confirmId": confirm_id,
                "kind": "command",
                "remote": { "relay": relay, "relayName": relay_name },
                "sessionId": confirm.session_id.0,
                "sessionName": confirm.session_name,
                "profileDirectory": confirm.profile,
                "actionClass": confirm.class.as_str(),
                "details": confirm.details,
                "offerAllowForSession": confirm.offer_allow_for_session,
            }),
        }
    }
}

/// Shows questions in the browser's own dialog. The answer comes back to
/// `RemotePage::on_person_answer`.
#[async_trait]
pub trait PersonAsker: Send + Sync {
    /// `Ok` once the dialog is up.
    async fn show(&self, q: &Question) -> Result<(), UiError>;
    /// Closes it without an answer (succeeds for one that is gone).
    async fn cancel(&self, confirm_id: &str);
}

/// The fork's dialog: `Pegboard.requestConfirmation` on the control connection, whose
/// answers come as `Pegboard.confirmationAnswered`.
pub struct DomainAsker {
    conn: CdpConn,
}

impl DomainAsker {
    pub fn new(control: CdpConn) -> DomainAsker {
        DomainAsker { conn: control }
    }
}

#[async_trait]
impl PersonAsker for DomainAsker {
    async fn show(&self, q: &Question) -> Result<(), UiError> {
        self.conn
            .send("Pegboard.requestConfirmation", q.request_params(), None)
            .await
            .map(|_| ())
            .map_err(|e| UiError::new("no_dialog", format!("the dialog did not open: {e}")))
    }

    async fn cancel(&self, confirm_id: &str) {
        let _ = self
            .conn
            .send(
                "Pegboard.cancelConfirmation",
                json!({ "confirmId": confirm_id }),
                None,
            )
            .await;
    }
}

// ---- the page's methods ----

type FrameKey = (String, String, String);

/// Remote frames in memory, least recently used first out.
#[derive(Default)]
struct FrameCache {
    order: VecDeque<FrameKey>,
    map: HashMap<FrameKey, Arc<Vec<u8>>>,
    bytes: usize,
}

impl FrameCache {
    fn get(&mut self, key: &FrameKey) -> Option<Arc<Vec<u8>>> {
        let hit = self.map.get(key)?.clone();
        if let Some(i) = self.order.iter().position(|k| k == key) {
            let k = self.order.remove(i).expect("there");
            self.order.push_back(k);
        }
        Some(hit)
    }

    fn put(&mut self, key: FrameKey, bytes: Arc<Vec<u8>>) {
        if bytes.len() > MAX_FRAME_CACHE_BYTES || self.map.contains_key(&key) {
            return;
        }
        while self.bytes + bytes.len() > MAX_FRAME_CACHE_BYTES {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            if let Some(b) = self.map.remove(&old) {
                self.bytes -= b.len();
            }
        }
        self.bytes += bytes.len();
        self.order.push_back(key.clone());
        self.map.insert(key, bytes);
    }

    fn clear(&mut self) {
        *self = FrameCache::default();
    }
}

/// A remote confirmation shown here.
#[derive(Clone)]
struct Shown {
    relay: String,
    relay_name: String,
    remote_id: String,
    /// Escaped; its id is the relay's.
    confirm: ConfirmRequired,
}

struct Inner {
    backend: RwLock<Option<Arc<dyn RemoteBackend>>>,
    asker: Option<Arc<dyn PersonAsker>>,
    notify: Box<dyn Fn(Topic) + Send + Sync>,
    ask_timeout: Duration,
    frames: Mutex<FrameCache>,
    /// This daemon's id -> the remote confirmation it stands for.
    remote: Mutex<HashMap<String, Shown>>,
    /// Account questions waiting for the person.
    questions: Mutex<HashMap<String, oneshot::Sender<ConfirmAnswer>>>,
    /// One account change at a time.
    one_change: tokio::sync::Mutex<()>,
    forward: Mutex<Option<JoinHandle<()>>>,
}

/// The phase 5a methods of the Pegboard page.
pub struct RemotePage {
    inner: Arc<Inner>,
}

impl Drop for RemotePage {
    fn drop(&mut self) {
        if let Some(t) = self.inner.forward.lock().unwrap().take() {
            t.abort();
        }
    }
}

fn no_account() -> UiError {
    UiError::new(
        "no_account",
        "this device is in no account (pegboard login)",
    )
}

fn not_allowed(message: &str) -> UiError {
    UiError::new("not_allowed", message)
}

/// 32 lowercase hexadecimal digits, as the dialog takes them.
fn random_id() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut b);
    data_encoding::HEXLOWER.encode(&b)
}

fn is_confirm_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `r_` or `d_` and 16 of base32 (a member ID, pegboard-tunnel `MemberId`).
pub fn valid_member_id(s: &str, prefix: &str) -> bool {
    s.strip_prefix(prefix).is_some_and(|rest| {
        rest.len() == 16
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
    })
}

fn relay_param(s: &str) -> Result<String, UiError> {
    if valid_member_id(s, "r_") {
        Ok(s.to_string())
    } else {
        Err(UiError::bad_params("browser is not a relay id"))
    }
}

/// A remote failure as the page's code.
pub fn from_remote(e: RpcError) -> UiError {
    let code = match e.code.as_str() {
        codes::NOT_LOGGED_IN => "no_account",
        codes::RELAY_UNKNOWN
        | codes::RECORDING_NOT_FOUND
        | codes::SESSION_NOT_FOUND
        | codes::FILE_NOT_FOUND
        | codes::CONFIRM_NOT_FOUND => "not_found",
        codes::RELAY_OFFLINE | codes::RELAY_DISCONNECTED => "offline",
        codes::RELAY_REFUSED => "not_allowed",
        codes::RELAY_VERSION | codes::MEMBER_OUTDATED => "outdated",
        codes::INVALID_PARAMS => "bad_params",
        codes::LIMIT_EXCEEDED | codes::FILE_TOO_LARGE => "too_large",
        codes::TIMEOUT => "timeout",
        "conflict" => "conflict",
        _ => "remote_failed",
    };
    UiError::new(code, display_text(&e.message, 300))
}

fn json_answer(v: impl Serialize) -> Result<UiAnswer, UiError> {
    serde_json::to_value(v)
        .map(UiAnswer::Json)
        .map_err(|e| UiError::internal(e.to_string()))
}

fn params<T: serde::de::DeserializeOwned>(p: Value) -> Result<T, UiError> {
    serde_json::from_value(p).map_err(|e| UiError::bad_params(e.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoParams {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserParams {
    browser: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RemoteListParams {
    browser: String,
    #[serde(default)]
    filter: Option<RecordingFilter>,
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RemoteRecordingParams {
    browser: String,
    recording_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RespondParams {
    confirm_id: String,
    answer: ConfirmAnswer,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantParams {
    relay: String,
    device: String,
    levels: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameParams {
    member: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MemberParams {
    member: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuditParams {
    browser: String,
    #[serde(default)]
    limit: Option<u64>,
}

/// What the page edits of the synced settings (their `v` and `version` are the daemon's).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncEdit {
    #[serde(default)]
    policy: SyncPolicy,
    #[serde(default)]
    recording: SyncRecording,
    #[serde(default)]
    relays: std::collections::BTreeMap<String, SyncCaps>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SyncSetParams {
    settings: SyncEdit,
    /// The version the page read (`null`: none yet).
    based_on: Option<u64>,
}

/// The levels named, known, in the log's order, at least one.
fn checked_levels(levels: &[String]) -> Result<Vec<String>, UiError> {
    if levels.is_empty() {
        return Err(UiError::bad_params("no level"));
    }
    if let Some(bad) = levels.iter().find(|l| !LEVELS.iter().any(|(n, _)| n == l)) {
        return Err(UiError::bad_params(format!(
            "unknown level {:?}",
            display_text(bad, 40)
        )));
    }
    Ok(LEVELS
        .iter()
        .map(|(n, _)| n.to_string())
        .filter(|n| levels.contains(n))
        .collect())
}

fn level_words(levels: &[String]) -> String {
    levels
        .iter()
        .map(|l| {
            LEVELS
                .iter()
                .find(|(n, _)| n == l)
                .map_or(l.as_str(), |(_, w)| w)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn kind_word(k: MemberKind) -> &'static str {
    match k {
        MemberKind::Device => "기기",
        MemberKind::Relay => "릴레이",
    }
}

fn detail(label: &str, value: &str) -> ConfirmDetail {
    ConfirmDetail {
        label: display_text(label, 40),
        value: display_text(value, DETAIL_VALUE_CHARS),
    }
}

/// A remote confirmation as this device shows it: every text escaped as the 3b dialog's
/// own, the profile named by its directory (3a-8); `None` for one the dialog would not take
/// (it is then not shown: the remote's own time limit denies it).
fn shown_confirm(c: ConfirmRequired) -> Option<ConfirmRequired> {
    if !is_confirm_id(&c.confirm_id)
        || SessionId::parse(&c.session_id.0).is_none()
        || !matches!(c.class, ActionClass::Upload | ActionClass::State)
        || c.details.len() > 40
    {
        return None;
    }
    Some(ConfirmRequired {
        confirm_id: c.confirm_id,
        session_id: c.session_id,
        session_name: shown_name(&c.session_name),
        profile: shown_profile(&c.profile),
        class: c.class,
        details: c
            .details
            .iter()
            .map(|d| detail(&d.label, &d.value))
            .collect(),
        offer_allow_for_session: c.offer_allow_for_session,
        expires_at: display_text(&c.expires_at, 40),
    })
}

/// The leaves of `a` and `b` that differ, as `path: new value` lines.
fn changed_lines(prefix: &str, a: &Value, b: &Value, out: &mut Vec<ConfirmDetail>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for k in keys {
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                changed_lines(
                    &path,
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    out,
                );
            }
        }
        _ if a == b => {}
        (_, Value::Object(_)) => {
            changed_lines(prefix, &Value::Object(Default::default()), b, out);
        }
        _ => out.push(detail(prefix, &b.to_string())),
    }
}

impl RemotePage {
    /// The page's phase 5a methods; `asker`: the browser's dialog (`None`: stock Chrome,
    /// which has none: every change is refused). `notify`: tells the open pages a topic
    /// changed.
    pub fn new(
        asker: Option<Arc<dyn PersonAsker>>,
        notify: impl Fn(Topic) + Send + Sync + 'static,
    ) -> RemotePage {
        RemotePage::with_ask_timeout(asker, notify, ASK_TIMEOUT)
    }

    /// `new` with another time limit for the person's answer (tests).
    pub fn with_ask_timeout(
        asker: Option<Arc<dyn PersonAsker>>,
        notify: impl Fn(Topic) + Send + Sync + 'static,
        ask_timeout: Duration,
    ) -> RemotePage {
        RemotePage {
            inner: Arc::new(Inner {
                backend: RwLock::new(None),
                asker,
                notify: Box::new(notify),
                ask_timeout,
                frames: Mutex::new(FrameCache::default()),
                remote: Mutex::new(HashMap::new()),
                questions: Mutex::new(HashMap::new()),
                one_change: tokio::sync::Mutex::new(()),
                forward: Mutex::new(None),
            }),
        }
    }

    /// The account's work (this device is in an account): from now on the methods answer,
    /// and remote confirmations are shown.
    pub fn set_backend(&self, backend: Arc<dyn RemoteBackend>) {
        let events = backend.confirm_events();
        *self.inner.backend.write().unwrap() = Some(backend);
        self.inner.frames.lock().unwrap().clear();
        let task = tokio::spawn(forward(Arc::downgrade(&self.inner), events));
        if let Some(old) = self.inner.forward.lock().unwrap().replace(task) {
            old.abort();
        }
    }

    fn backend(&self) -> Result<Arc<dyn RemoteBackend>, UiError> {
        self.inner
            .backend
            .read()
            .unwrap()
            .clone()
            .ok_or_else(no_account)
    }

    fn notify(&self, t: Topic) {
        (self.inner.notify)(t);
    }

    /// The bytes of remote frames kept in memory now.
    pub fn cached_frame_bytes(&self) -> usize {
        self.inner.frames.lock().unwrap().bytes
    }

    /// The remote confirmations waiting, as the page's cards show them: each one the
    /// 3b form with this daemon's `confirmId` and `remote {relay, relayName}`.
    pub fn pending_cards(&self) -> Vec<Value> {
        let shown = self.inner.remote.lock().unwrap();
        let mut cards: Vec<(String, Value)> = shown
            .iter()
            .map(|(id, s)| {
                let mut c = s.confirm.clone();
                c.confirm_id = id.clone();
                let mut v = serde_json::to_value(&c).unwrap_or(Value::Null);
                if let Value::Object(o) = &mut v {
                    o.insert(
                        "remote".into(),
                        json!({ "relay": s.relay, "relayName": s.relay_name }),
                    );
                }
                (c.expires_at.clone(), v)
            })
            .collect();
        cards.sort_by(|a, b| a.0.cmp(&b.0));
        cards.into_iter().map(|(_, v)| v).collect()
    }

    /// A person's answer in the browser's dialog (`Pegboard.confirmationAnswered`) to a
    /// question of this page; `false` for an id that is not one (the confirmation broker's,
    /// or one answered already).
    pub fn on_person_answer(&self, confirm_id: &str, answer: ConfirmAnswer) -> bool {
        on_answer(&self.inner, confirm_id, answer)
    }

    /// `recordings.frame` of a remote browser: from memory, or from the relay (kept in
    /// memory only).
    pub async fn frame(
        &self,
        browser: &str,
        recording_id: &str,
        name: &str,
    ) -> Result<Vec<u8>, UiError> {
        let relay = relay_param(browser)?;
        if !crate::actionlog::valid_recording_id(recording_id)
            || !crate::recording::screen::valid_frame_name(name)
        {
            return Err(UiError::not_found("no such frame"));
        }
        let backend = self.backend()?;
        let key = (relay.clone(), recording_id.to_string(), name.to_string());
        if let Some(hit) = self.inner.frames.lock().unwrap().get(&key) {
            return Ok(hit.as_ref().clone());
        }
        let v = backend
            .call(
                &relay,
                RemoteChannel::Recording,
                "recording.frame",
                json!({ "recordingId": recording_id, "name": name }),
            )
            .await
            .map_err(from_remote)?;
        let file: FileData = serde_json::from_value(v)
            .map_err(|_| UiError::new("remote_failed", "the relay's frame is malformed"))?;
        if file.data.len() > MAX_FRAME_BYTES / 3 * 4 + 4 {
            return Err(UiError::new("too_large", "the frame is too large"));
        }
        let bytes = data_encoding::BASE64
            .decode(file.data.as_bytes())
            .map_err(|_| UiError::new("remote_failed", "the relay's frame is malformed"))?;
        if bytes.len() > MAX_FRAME_BYTES {
            return Err(UiError::new("too_large", "the frame is too large"));
        }
        let bytes = Arc::new(bytes);
        self.inner.frames.lock().unwrap().put(key, bytes.clone());
        Ok(bytes.as_ref().clone())
    }

    /// One of the methods `handles` names.
    pub async fn call(&self, method: &str, p: Value) -> Result<UiAnswer, UiError> {
        let backend = self.backend()?;
        match method {
            "remote.browsers" => {
                let _: NoParams = params(p)?;
                self.browsers(&*backend).await
            }
            "remote.sessions" => {
                let p: BrowserParams = params(p)?;
                self.sessions(&*backend, &relay_param(&p.browser)?).await
            }
            "remote.recordings.list" => {
                let p: RemoteListParams = params(p)?;
                let relay = relay_param(&p.browser)?;
                let list = ListParams {
                    filter: p.filter.unwrap_or(RecordingFilter::All),
                    cursor: p.cursor,
                    limit: p.limit.unwrap_or(50),
                };
                let v = backend
                    .call(
                        &relay,
                        RemoteChannel::Recording,
                        "recording.list",
                        json!({}),
                    )
                    .await
                    .map_err(from_remote)?;
                let recordings: RecordingList = serde_json::from_value(v).map_err(|_| {
                    UiError::new("remote_failed", "the relay's recordings are malformed")
                })?;
                super::recordings_page(recordings, &list).map(UiAnswer::Json)
            }
            "remote.recordings.get" => {
                let p: RemoteRecordingParams = params(p)?;
                let relay = relay_param(&p.browser)?;
                if !crate::actionlog::valid_recording_id(&p.recording_id) {
                    return Err(UiError::not_found("no such recording"));
                }
                backend
                    .call(
                        &relay,
                        RemoteChannel::Recording,
                        "recording.model",
                        json!({ "recordingId": p.recording_id }),
                    )
                    .await
                    .map(UiAnswer::Json)
                    .map_err(from_remote)
            }
            "remote.confirm.respond" => {
                let p: RespondParams = params(p)?;
                self.respond(&*backend, &p.confirm_id, p.answer).await
            }
            "account.members" => {
                let _: NoParams = params(p)?;
                let view = backend.account().await.map_err(from_remote)?;
                json_answer(members_json(&view))
            }
            "account.grant" | "account.ungrant" => {
                let p: GrantParams = params(p)?;
                self.grant(&*backend, p, method == "account.grant").await
            }
            "account.rename" => {
                let p: RenameParams = params(p)?;
                self.rename(&*backend, p).await
            }
            "account.remove" => {
                let p: MemberParams = params(p)?;
                self.remove(&*backend, p).await
            }
            "account.audit" => {
                let p: AuditParams = params(p)?;
                let relay = relay_param(&p.browser)?;
                let limit = p.limit.unwrap_or(100);
                if !(1..=MAX_AUDIT).contains(&limit) {
                    return Err(UiError::bad_params(format!("limit is 1 to {MAX_AUDIT}")));
                }
                let view = backend.account().await.map_err(from_remote)?;
                if !view.manages(&relay) {
                    return Err(not_allowed("the relay's audit needs manage on it"));
                }
                backend
                    .call(
                        &relay,
                        RemoteChannel::Admin,
                        "relay.audit.tail",
                        json!({ "limit": limit }),
                    )
                    .await
                    .map(UiAnswer::Json)
                    .map_err(from_remote)
            }
            "settings.sync.get" => {
                let _: NoParams = params(p)?;
                let s = backend.sync_get().await.map_err(from_remote)?;
                json_answer(json!({
                    "settings": s,
                    "version": s.as_ref().map(|s| s.version),
                }))
            }
            "settings.sync.set" => {
                let p: SyncSetParams = params(p)?;
                self.sync_set(&*backend, p).await
            }
            _ => Err(UiError::bad_params("unknown method")),
        }
    }

    async fn browsers(&self, backend: &dyn RemoteBackend) -> Result<UiAnswer, UiError> {
        let view = backend.account().await.map_err(from_remote)?;
        let links = backend.confirm_links();
        let me = view
            .member(&view.me)
            .map(|m| shown_name(&m.name))
            .unwrap_or_default();
        let browsers: Vec<Value> = view
            .members
            .iter()
            .filter(|m| m.alive && m.kind == MemberKind::Relay)
            .map(|m| {
                let presence = view
                    .presence
                    .as_ref()
                    .and_then(|p| p.iter().find(|p| p.relay == m.id));
                let confirm = match links.iter().find(|l| l.relay == m.id) {
                    Some(l) if l.connected => "connected",
                    Some(_) => "connecting",
                    None => "off",
                };
                json!({
                    "browser": m.id,
                    "name": shown_name(&m.name),
                    "os": shown_name(&m.os),
                    "online": presence.map(|p| p.online),
                    "version": presence.map(|p| shown_name(&p.version)),
                    "levels": view.levels(&m.id, &view.me),
                    "confirm": confirm,
                })
            })
            .collect();
        json_answer(json!({
            "me": { "id": view.me, "name": me },
            "browsers": browsers,
        }))
    }

    async fn sessions(
        &self,
        backend: &dyn RemoteBackend,
        relay: &str,
    ) -> Result<UiAnswer, UiError> {
        let view = backend.account().await.map_err(from_remote)?;
        let v = backend
            .call(relay, RemoteChannel::Core, "session.list", json!({}))
            .await
            .map_err(from_remote)?;
        let list: Vec<SessionInfo> = serde_json::from_value(v)
            .map_err(|_| UiError::new("remote_failed", "the relay's sessions are malformed"))?;
        // The relay sends this device's sessions only; one that says otherwise is not shown.
        let sessions: Vec<SessionInfo> = list
            .into_iter()
            .filter(|s| s.origin.as_ref().is_some_and(|o| o.device == view.me))
            .map(|mut s| {
                s.name = shown_name(&s.name);
                s.profile = shown_profile(&s.profile);
                s.token = None;
                if let Some(o) = &mut s.origin {
                    o.device_name = shown_name(&o.device_name);
                }
                s
            })
            .collect();
        json_answer(json!({ "sessions": sessions }))
    }

    async fn respond(
        &self,
        backend: &dyn RemoteBackend,
        confirm_id: &str,
        answer: ConfirmAnswer,
    ) -> Result<UiAnswer, UiError> {
        let taken = {
            let mut shown = self.inner.remote.lock().unwrap();
            match shown.get(confirm_id) {
                None => return Err(UiError::not_found("no such confirmation")),
                Some(s)
                    if answer == ConfirmAnswer::AllowForSession
                        && !s.confirm.offer_allow_for_session =>
                {
                    return Err(UiError::bad_params("allowForSession is not offered"));
                }
                Some(_) => shown.remove(confirm_id).expect("there"),
            }
        };
        if let Some(a) = &self.inner.asker {
            a.cancel(confirm_id).await;
        }
        self.notify(Topic::Confirmations);
        backend
            .respond_confirm(&taken.relay, &taken.remote_id, answer)
            .await
            .map_err(from_remote)?;
        json_answer(json!({}))
    }

    /// Asks the person in the browser's dialog; `Ok` only for "approve".
    async fn ask(&self, summary: String, details: Vec<ConfirmDetail>) -> Result<(), UiError> {
        let asker = self.inner.asker.clone().ok_or_else(|| {
            UiError::new("no_dialog", "this browser has no Pegboard dialog to ask in")
        })?;
        let id = random_id();
        let (tx, rx) = oneshot::channel();
        self.inner.questions.lock().unwrap().insert(id.clone(), tx);
        let q = Question::Account {
            confirm_id: id.clone(),
            summary,
            details,
        };
        if let Err(e) = asker.show(&q).await {
            self.inner.questions.lock().unwrap().remove(&id);
            return Err(e);
        }
        let answer = tokio::time::timeout(self.inner.ask_timeout, rx).await;
        self.inner.questions.lock().unwrap().remove(&id);
        match answer {
            Ok(Ok(ConfirmAnswer::Approve)) => Ok(()),
            Ok(_) => Err(UiError::new("denied", "the person did not approve it")),
            Err(_) => {
                asker.cancel(&id).await;
                Err(UiError::new("timeout", "the person did not answer in time"))
            }
        }
    }

    fn one_change(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, UiError> {
        self.inner
            .one_change
            .try_lock()
            .map_err(|_| UiError::new("busy", "another account change waits for an answer"))
    }

    async fn grant(
        &self,
        backend: &dyn RemoteBackend,
        p: GrantParams,
        give: bool,
    ) -> Result<UiAnswer, UiError> {
        let relay = relay_param(&p.relay)?;
        if !valid_member_id(&p.device, "d_") {
            return Err(UiError::bad_params("device is not a device id"));
        }
        let levels = checked_levels(&p.levels)?;
        let _one = self.one_change()?;
        let view = backend.account().await.map_err(from_remote)?;
        let (Some(r), Some(d)) = (view.member(&relay), view.member(&p.device)) else {
            return Err(UiError::not_found("no such relay or device in the account"));
        };
        if r.kind != MemberKind::Relay || d.kind != MemberKind::Device {
            return Err(UiError::not_found("no such relay or device in the account"));
        }
        // Read again from the verified log, as the log's verifier will (S18, 6.8).
        let allowed = if give {
            view.manages(&relay)
        } else {
            view.manages(&relay) || p.device == view.me
        };
        if !allowed {
            return Err(not_allowed("changing levels needs manage on that relay"));
        }
        let (rn, dn) = (shown_name(&r.name), shown_name(&d.name));
        let words = level_words(&levels);
        let summary = if give {
            format!("{dn}에게 {rn}의 {words} 권한을 준다")
        } else {
            format!("{dn}에게서 {rn}의 {words} 권한을 뺀다")
        };
        let details = vec![
            detail("릴레이", &format!("{rn} ({relay})")),
            detail("기기", &format!("{dn} ({})", p.device)),
            detail("권한", &levels.join(", ")),
        ];
        self.ask(summary, details).await?;
        let change = if give {
            AccountChange::Grant {
                relay,
                device: p.device,
                levels,
            }
        } else {
            AccountChange::Ungrant {
                relay,
                device: p.device,
                levels,
            }
        };
        let done = backend.change(&change).await.map_err(from_remote);
        self.notify(Topic::Devices);
        done?;
        json_answer(json!({}))
    }

    async fn rename(
        &self,
        backend: &dyn RemoteBackend,
        p: RenameParams,
    ) -> Result<UiAnswer, UiError> {
        let name = p.name.trim().to_string();
        if name.is_empty()
            || name.chars().count() > 64
            || !name.chars().all(crate::confirm::details::shows_plainly)
        {
            return Err(UiError::bad_params("a name is 1 to 64 plain characters"));
        }
        let _one = self.one_change()?;
        let view = backend.account().await.map_err(from_remote)?;
        let m = view
            .member(&p.member)
            .ok_or_else(|| UiError::not_found("no such member in the account"))?;
        let old = shown_name(&m.name);
        let new = shown_name(&name);
        let summary = format!("{} {old}의 이름을 {new}(으)로 바꾼다", kind_word(m.kind));
        let details = vec![
            detail(kind_word(m.kind), &format!("{old} ({})", m.id)),
            detail("새 이름", &new),
        ];
        let member = m.id.clone();
        self.ask(summary, details).await?;
        let done = backend
            .change(&AccountChange::Rename { member, name })
            .await
            .map_err(from_remote);
        self.notify(Topic::Devices);
        done?;
        json_answer(json!({}))
    }

    async fn remove(
        &self,
        backend: &dyn RemoteBackend,
        p: MemberParams,
    ) -> Result<UiAnswer, UiError> {
        let _one = self.one_change()?;
        let view = backend.account().await.map_err(from_remote)?;
        let m = view
            .member(&p.member)
            .ok_or_else(|| UiError::not_found("no such member in the account"))?;
        if m.id == view.me {
            return Err(UiError::bad_params(
                "this device leaves its account with `pegboard logout`",
            ));
        }
        let name = shown_name(&m.name);
        let summary = format!(
            "{} {name}을(를) 계정에서 폐기한다. 되돌릴 수 없다",
            kind_word(m.kind)
        );
        let details = vec![detail(kind_word(m.kind), &format!("{name} ({})", m.id))];
        let member = m.id.clone();
        self.ask(summary, details).await?;
        let done = backend
            .change(&AccountChange::Remove { member })
            .await
            .map_err(from_remote);
        self.notify(Topic::Devices);
        done?;
        json_answer(json!({}))
    }

    async fn sync_set(
        &self,
        backend: &dyn RemoteBackend,
        p: SyncSetParams,
    ) -> Result<UiAnswer, UiError> {
        let new = SyncedSettings {
            v: 1,
            version: 0,
            policy: p.settings.policy,
            recording: p.settings.recording,
            relays: p.settings.relays,
        }
        .checked()
        .map_err(UiError::bad_params)?;
        if let Some(bad) = new.relays.keys().find(|k| !valid_member_id(k, "r_")) {
            return Err(UiError::bad_params(format!(
                "{:?} is not a relay id",
                display_text(bad, 40)
            )));
        }
        let _one = self.one_change()?;
        let now = backend.sync_get().await.map_err(from_remote)?;
        let now_version = now.as_ref().map(|s| s.version);
        if now_version != p.based_on {
            return Err(UiError::new(
                "conflict",
                "another device changed the settings; look at them again",
            ));
        }
        let before = now.unwrap_or_else(|| SyncedSettings::new(0));
        let strip = |s: &SyncedSettings| json!({ "policy": s.policy, "recording": s.recording, "relays": s.relays });
        let mut details = Vec::new();
        changed_lines("", &strip(&before), &strip(&new), &mut details);
        if details.is_empty() {
            return Err(UiError::bad_params("nothing changes"));
        }
        details.truncate(40);
        let next = now_version.unwrap_or(0) + 1;
        let summary = format!("계정의 모든 기기에 동기화 설정 {next}판을 적용한다");
        self.ask(summary, details).await?;
        let done = backend.sync_set(new, p.based_on).await.map_err(from_remote);
        self.notify(Topic::Settings);
        let saved = done?;
        json_answer(json!({ "settings": saved, "version": saved.version }))
    }
}

fn members_json(view: &AccountView) -> Value {
    let members: Vec<MemberView> = view
        .members
        .iter()
        .map(|m| MemberView {
            name: shown_name(&m.name),
            os: shown_name(&m.os),
            ..m.clone()
        })
        .collect();
    let presence: Option<Vec<PresenceView>> = view.presence.as_ref().map(|p| {
        p.iter()
            .map(|p| PresenceView {
                version: shown_name(&p.version),
                last_seen: shown_name(&p.last_seen),
                ..p.clone()
            })
            .collect()
    });
    let manages: Vec<&str> = view
        .members
        .iter()
        .filter(|m| m.alive && m.kind == MemberKind::Relay && view.manages(&m.id))
        .map(|m| m.id.as_str())
        .collect();
    json!({
        "me": view.me,
        "members": members,
        "grants": view.grants,
        "presence": presence,
        "manages": manages,
    })
}

fn on_answer(inner: &Arc<Inner>, confirm_id: &str, answer: ConfirmAnswer) -> bool {
    if let Some(tx) = inner.questions.lock().unwrap().remove(confirm_id) {
        let _ = tx.send(answer);
        return true;
    }
    let Some(taken) = inner.remote.lock().unwrap().remove(confirm_id) else {
        return false;
    };
    (inner.notify)(Topic::Confirmations);
    let backend = inner.backend.read().unwrap().clone();
    if let Some(b) = backend {
        tokio::spawn(async move {
            if let Err(e) = b
                .respond_confirm(&taken.relay, &taken.remote_id, answer)
                .await
            {
                eprintln!(
                    "pegboard: a remote confirmation's answer did not go: {}",
                    e.code
                );
            }
        });
    }
    true
}

/// Shows the remote confirmations as they come and closes them as they go.
async fn forward(inner: Weak<Inner>, mut events: mpsc::UnboundedReceiver<RemoteConfirmEvent>) {
    while let Some(e) = events.recv().await {
        let Some(inner) = inner.upgrade() else { return };
        match e {
            RemoteConfirmEvent::Pending {
                relay,
                relay_name,
                confirm,
            } => {
                let Some(confirm) = shown_confirm(confirm) else {
                    continue;
                };
                let id = random_id();
                let shown = Shown {
                    relay,
                    relay_name: shown_name(&relay_name),
                    remote_id: confirm.confirm_id.clone(),
                    confirm,
                };
                {
                    let mut all = inner.remote.lock().unwrap();
                    if all
                        .values()
                        .any(|s| s.relay == shown.relay && s.remote_id == shown.remote_id)
                    {
                        continue;
                    }
                    all.insert(id.clone(), shown.clone());
                }
                (inner.notify)(Topic::Confirmations);
                if let Some(asker) = inner.asker.clone() {
                    let q = Question::Remote {
                        confirm_id: id,
                        relay: shown.relay,
                        relay_name: shown.relay_name,
                        confirm: shown.confirm,
                    };
                    // The card stays when the dialog cannot open (no window of a person's).
                    tokio::spawn(async move {
                        let _ = asker.show(&q).await;
                    });
                }
            }
            RemoteConfirmEvent::Gone { relay, confirm_id } => {
                let gone: Vec<String> = {
                    let mut all = inner.remote.lock().unwrap();
                    let ids: Vec<String> = all
                        .iter()
                        .filter(|(_, s)| s.relay == relay && s.remote_id == confirm_id)
                        .map(|(id, _)| id.clone())
                        .collect();
                    for id in &ids {
                        all.remove(id);
                    }
                    ids
                };
                if gone.is_empty() {
                    continue;
                }
                (inner.notify)(Topic::Confirmations);
                if let Some(asker) = inner.asker.clone() {
                    tokio::spawn(async move {
                        for id in gone {
                            asker.cancel(&id).await;
                        }
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::fake::FakeBrowser;

    /// The fork's dialog is asked on the control connection's own session, with the
    /// account question's form; a refusal of the browser is `no_dialog`.
    #[tokio::test]
    async fn the_domain_asker_shows_and_closes_on_the_control_session() {
        let (link, mut fake) = FakeBrowser::start();
        let conn = CdpConn::over(&link).await.unwrap();
        let asker = Arc::new(DomainAsker::new(conn));
        let q = Question::Account {
            confirm_id: "0123456789abcdef0123456789abcdef".into(),
            summary: "s".into(),
            details: vec![detail("릴레이", "office-mac")],
        };
        let a = asker.clone();
        let q2 = q.clone();
        let shown = tokio::spawn(async move { a.show(&q2).await });
        let m = fake.next().await;
        assert_eq!(m["method"], "Pegboard.requestConfirmation");
        assert_eq!(m["sessionId"], "B1");
        assert_eq!(m["params"], q.request_params());
        fake.answer(&m, json!({}));
        shown.await.unwrap().unwrap();
        let a = asker.clone();
        let refused = tokio::spawn(async move { a.show(&q).await });
        let m = fake.next().await;
        fake.send(json!({ "id": m["id"], "sessionId": "B1",
                          "error": { "code": -32000, "message": "no window" } }));
        assert_eq!(refused.await.unwrap().unwrap_err().code, "no_dialog");
        let a = asker.clone();
        let cancel =
            tokio::spawn(async move { a.cancel("0123456789abcdef0123456789abcdef").await });
        let m = fake.next().await;
        assert_eq!(m["method"], "Pegboard.cancelConfirmation");
        assert_eq!(
            m["params"],
            json!({ "confirmId": "0123456789abcdef0123456789abcdef" })
        );
        fake.answer(&m, json!({}));
        cancel.await.unwrap();
    }

    #[test]
    fn the_frame_cache_keeps_the_most_recent_64_mib() {
        let mut c = FrameCache::default();
        let mb = 1024 * 1024;
        let key = |n: u32| ("r".to_string(), "x".to_string(), n.to_string());
        for n in 0..20 {
            c.put(key(n), Arc::new(vec![0; 5 * mb]));
        }
        assert_eq!(c.bytes, 12 * 5 * mb);
        assert!(c.get(&key(7)).is_none());
        assert!(c.get(&key(8)).is_some());
        // Used just now: kept over older ones.
        c.put(key(20), Arc::new(vec![0; 5 * mb]));
        assert!(c.get(&key(8)).is_some());
        assert!(c.get(&key(9)).is_none());
        assert!(c.bytes <= MAX_FRAME_CACHE_BYTES);
    }
}
