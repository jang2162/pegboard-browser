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
//! - A remote confirmation (S13, 6.7) is shown as a card on the page and in the browser's
//!   confirmation dialog headed with the relay's name, one dialog a relay at a time (the
//!   next when it closes, at most `MAX_DIALOGS_PER_MINUTE` a relay); the first answer (dialog
//!   or page) wins and goes back through the relay's confirm stream. A relay has at most
//!   `MAX_REMOTE_PER_RELAY` waiting and all relays `MAX_REMOTE_CARDS` (more are denied at
//!   once), each for at most `MAX_REMOTE_WAIT`; a dialog's answer within `ANSWER_GUARD` of
//!   asking for it counts for nothing (an account question's is a "no").
//! - A remote recording's frames stay in memory (at most `MAX_FRAME_CACHE_BYTES`, least
//!   recently used first out), never on this device's disk (S11, failure condition 4).
//! - Every text from a remote machine reaches the page as a JSON string, its control,
//!   format and invisible characters escaped (`display_text`); the page writes it with
//!   `textContent` only (6.10).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant};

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
/// Remote confirmations waiting from one relay; more are not shown here (nothing answers
/// them for the person: the remote's own time limit and its screen do).
pub const MAX_REMOTE_PER_RELAY: usize = 8;
/// Remote confirmations waiting from all relays (the page's `remotePending`); more are not
/// shown here, as above.
pub const MAX_REMOTE_CARDS: usize = 32;
/// The longest a remote confirmation is shown, whatever its `expiresAt` says (the remote's
/// own time limit is 60 s).
pub const MAX_REMOTE_WAIT: Duration = Duration::from_secs(5 * 60);
/// The least a remote confirmation is shown, whatever its `expiresAt` says: the two
/// machines' clocks differ, and the remote's own time limit (and its notice that the
/// confirmation is gone) ends it there.
pub const MIN_REMOTE_WAIT: Duration = Duration::from_secs(60);
/// How long a remote confirmation answered here is remembered, so that a full list read
/// before the answer reached the remote (`Resync`) does not bring it back.
pub const ANSWERED_MEMORY: Duration = Duration::from_secs(2 * 60);
/// A frame kept in memory is served without reading the log again for this long after it
/// was last read; past it, the log is read first (the level may be gone).
pub const FRAME_RECHECK: Duration = Duration::from_secs(30);
/// Native dialogs one relay's confirmations may open in a minute; past it, cards only.
pub const MAX_DIALOGS_PER_MINUTE: usize = 6;
/// A dialog's answer this soon after it was asked for is no person's (the browser holds its
/// buttons for 1 s too, design S22): ignored (an account question's is a "no").
pub const ANSWER_GUARD: Duration = Duration::from_secs(1);
/// The most lines a confirmation dialog shows (the browser's limit).
pub const MAX_DETAILS: usize = 40;

/// Timings of remote confirmations and kept frames (other values for tests).
#[derive(Debug, Clone, Copy)]
pub struct RemoteTimings {
    /// `MIN_REMOTE_WAIT`.
    pub min_remote_wait: Duration,
    /// `FRAME_RECHECK`.
    pub frame_recheck: Duration,
}

impl Default for RemoteTimings {
    fn default() -> Self {
        RemoteTimings {
            min_remote_wait: MIN_REMOTE_WAIT,
            frame_recheck: FRAME_RECHECK,
        }
    }
}

/// The levels, in the log's order, and what the dialog calls each.
pub const LEVELS: [(&str, &str); 7] = [
    ("use", "세션 사용"),
    ("manage", "관리"),
    ("recording.read", "녹화 보기"),
    ("screen.view", "화면 보기"),
    ("screen.input", "화면 조작"),
    ("confirm", "요청에 답하기"),
    ("credential.provide", "로그인 정보 제공"),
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
    /// `recording.read` (`manage` widens what it shows): `recording.list`, `recording.model`,
    /// `recording.frame`.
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
    /// What waits now, all of it (after events were lost): a relay not named has none.
    Resync {
        relays: Vec<RelayPending>,
    },
    /// A relay's name in the verified log changed.
    Renamed {
        relay: String,
        relay_name: String,
    },
}

/// What one relay's confirm stream has waiting.
#[derive(Debug, Clone, PartialEq)]
pub struct RelayPending {
    pub relay: String,
    pub relay_name: String,
    pub pending: Vec<ConfirmRequired>,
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
    /// A `screen` stream to `relay` showing `session_id` (its tab `target_id`, or the one the
    /// remote picks), its `screen.open` answered (phase 5 task 10b). The stream's place is
    /// one of the account role's two `screen` streams; it closes when `ScreenLink::send` is
    /// dropped.
    async fn open_screen(
        &self,
        _relay: &str,
        _session_id: &str,
        _target_id: Option<&str>,
    ) -> Result<super::live::ScreenLink, RpcError> {
        Err(RpcError {
            code: codes::RELAY_REFUSED.into(),
            message: "no remote screen here".into(),
            data: None,
        })
    }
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

    fn has(&self, key: &FrameKey) -> bool {
        self.map.contains_key(key)
    }

    fn clear(&mut self) {
        *self = FrameCache::default();
    }

    /// Forgets `relay`'s frames.
    fn forget(&mut self, relay: &str) {
        self.order.retain(|k| k.0 != relay);
        self.map.retain(|k, _| k.0 != relay);
        self.bytes = self.map.values().map(|b| b.len()).sum();
    }

    fn relays(&self) -> Vec<String> {
        let mut r: Vec<String> = self.map.keys().map(|k| k.0.clone()).collect();
        r.sort();
        r.dedup();
        r
    }
}

/// A remote confirmation shown here.
#[derive(Clone)]
struct Shown {
    relay: String,
    relay_name: String,
    remote_id: String,
    /// Escaped; its id is the relay's, its `expires_at` this daemon's deadline.
    confirm: ConfirmRequired,
    /// Arrival order.
    seq: u64,
    /// When its native dialog was asked for (`None`: never; then it may be shown).
    dialog_at: Option<Instant>,
    /// Its answer is on its way to the relay: not on the page meanwhile, and no other
    /// answer is taken.
    answering: bool,
    /// Its dialog was shown again once after an answer that did not count (too soon, or
    /// one not offered).
    shown_again: bool,
}

/// The remote confirmations shown here.
#[derive(Default)]
struct Remote {
    /// This daemon's id -> the remote confirmation it stands for.
    cards: HashMap<String, Shown>,
    /// Relay -> the id whose native dialog is up (one a relay).
    dialog: HashMap<String, String>,
    /// Relay -> when its last dialogs were asked for (the last minute's).
    recent: HashMap<String, VecDeque<Instant>>,
    /// (relay, the relay's id) answered here -> when (the last `ANSWERED_MEMORY`'s).
    answered: HashMap<(String, String), Instant>,
    seq: u64,
}

impl Remote {
    /// Takes card `id` off; whether its dialog was the one up.
    fn take(&mut self, id: &str) -> Option<(Shown, bool)> {
        let s = self.cards.remove(id)?;
        let up = self.dialog.get(&s.relay).is_some_and(|d| d == id);
        if up {
            self.dialog.remove(&s.relay);
        }
        Some((s, up))
    }

    /// Remembers that the relay's `remote_id` was answered here.
    fn answered(&mut self, relay: &str, remote_id: &str) {
        let now = Instant::now();
        self.answered
            .retain(|_, at| now.duration_since(*at) < ANSWERED_MEMORY);
        self.answered
            .insert((relay.to_string(), remote_id.to_string()), now);
    }

    /// Whether the relay's `remote_id` was answered here lately.
    fn was_answered(&self, relay: &str, remote_id: &str) -> bool {
        self.answered
            .get(&(relay.to_string(), remote_id.to_string()))
            .is_some_and(|at| at.elapsed() < ANSWERED_MEMORY)
    }
}

struct Inner {
    backend: RwLock<Option<Arc<dyn RemoteBackend>>>,
    asker: Option<Arc<dyn PersonAsker>>,
    notify: Arc<dyn Fn(Topic) + Send + Sync>,
    ask_timeout: Duration,
    answer_guard: Duration,
    timings: RemoteTimings,
    /// When the log was last read (and the kept frames judged by it).
    observed_at: Mutex<Option<Instant>>,
    frames: Mutex<FrameCache>,
    remote: Mutex<Remote>,
    /// Account questions waiting for the person: when each was asked for, and where its
    /// answer goes.
    questions: Mutex<HashMap<String, (Instant, oneshot::Sender<ConfirmAnswer>)>>,
    /// One account change at a time.
    one_change: tokio::sync::Mutex<()>,
    forward: Mutex<Option<JoinHandle<()>>>,
    /// The live remote screens (task 10b).
    live: super::live::LiveScreens,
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

/// What tells the open pages that a live screen changed.
fn screens_changed(notify: &Arc<dyn Fn(Topic) + Send + Sync>) -> super::live::ScreensChanged {
    let notify = notify.clone();
    Arc::new(move || notify(Topic::Screens))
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ScreenOpenParams {
    browser: String,
    session_id: String,
    #[serde(default)]
    target_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScreenFrameParams {
    stream: String,
    n: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StreamParams {
    stream: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseParams {
    #[serde(default)]
    stream: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputParams {
    stream: String,
    /// The image the page shows (its events are in that image's pixels).
    n: u64,
    events: Value,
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

/// A line whose value is made of texts shown already (`shown_name`): not escaped again.
fn shown_detail(label: &str, shown: String) -> ConfirmDetail {
    ConfirmDetail {
        label: display_text(label, 40),
        value: shown.chars().take(DETAIL_VALUE_CHARS).collect(),
    }
}

/// A name of the log in a sentence: shown, and marked off from the words around it.
fn quoted(name: &str) -> String {
    format!("「{}」", shown_name(name))
}

/// A line warning that another alive member has the name of one in the sentence (`ids`,
/// each with the name it is called by there), so the person checks the IDs.
fn same_names(view: &AccountView, named: &[(&str, &str)]) -> Option<ConfirmDetail> {
    let mut twins: Vec<String> = named
        .iter()
        .filter(|(id, name)| {
            view.members
                .iter()
                .any(|m| m.alive && m.id != *id && m.name == *name)
        })
        .map(|(_, name)| quoted(name))
        .collect();
    twins.dedup();
    (!twins.is_empty()).then(|| {
        shown_detail(
            "주의",
            format!(
                "이름이 같은 기기나 릴레이가 있습니다: {}. ID를 확인하세요.",
                twins.join(", ")
            ),
        )
    })
}

/// A remote confirmation as this device shows it: every text escaped as the 3b dialog's
/// own, the profile named by its directory (3a-8); `None` for one the dialog would not take
/// (it is then not shown: the remote's own time limit denies it).
fn shown_confirm(c: ConfirmRequired) -> Option<ConfirmRequired> {
    if !is_confirm_id(&c.confirm_id)
        || SessionId::parse(&c.session_id.0).is_none()
        || !matches!(c.class, ActionClass::Upload | ActionClass::State)
        || c.details.len() > MAX_DETAILS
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
        expires_at: c.expires_at,
    })
}

fn rfc3339(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// How long a remote confirmation may wait here, from when it came: until its `expiresAt`
/// (RFC 3339, the remote's clock) by this clock, but at least `least` (the clocks differ:
/// one past here may not be there) and at most `MAX_REMOTE_WAIT`; `None` when it says no
/// time.
fn remaining(expires_at: &str, least: Duration) -> Option<Duration> {
    let at =
        time::OffsetDateTime::parse(expires_at, &time::format_description::well_known::Rfc3339)
            .ok()?;
    let left = Duration::try_from(at - time::OffsetDateTime::now_utc()).unwrap_or(Duration::ZERO);
    Some(left.clamp(least.min(MAX_REMOTE_WAIT), MAX_REMOTE_WAIT))
}

/// How the synced settings narrow a field (design 6.4.2).
#[derive(Clone, Copy, PartialEq)]
enum Narrowing {
    /// A list joined with the local one: taking a name out loosens.
    Union,
    /// A list met with the local one (`profiles`, none: no limit): adding one loosens.
    Intersect,
    /// A flag: turning it off loosens.
    Flag,
    /// A limit (none: no limit): raising it loosens.
    Min,
}

fn narrowing(path: &str) -> Narrowing {
    match path.rsplit('.').next().unwrap_or(path) {
        "profiles" => Narrowing::Intersect,
        "maxAgeDays" | "maxSessions" => Narrowing::Min,
        "deny" | "neverSkipConfirm" | "screenOffDomains" | "forbidRecordExtras" => Narrowing::Union,
        _ => Narrowing::Flag,
    }
}

/// One line of a synced settings change.
struct SyncLine {
    label: String,
    value: String,
    /// It loosens (widens) the settings.
    loosens: bool,
}

fn item(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

fn items(v: &[Value]) -> String {
    if v.is_empty() {
        "(없음)".to_string()
    } else {
        v.iter().map(item).collect::<Vec<_>>().join(", ")
    }
}

fn scalar(v: &Value) -> String {
    match v {
        Value::Null => "제한 없음".to_string(),
        Value::Bool(true) => "켜짐".to_string(),
        Value::Bool(false) => "꺼짐".to_string(),
        Value::Array(a) => items(a),
        v => item(v),
    }
}

/// The leaves of `a` and `b` that differ, as lines: a list's names added and taken out on
/// lines of their own (`+추가`, `−제거`), anything else `old → new`.
fn changed_lines(prefix: &str, a: &Value, b: &Value, out: &mut Vec<SyncLine>) {
    let mut push = |value: String, loosens: bool| {
        out.push(SyncLine {
            label: prefix.to_string(),
            value,
            loosens,
        })
    };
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
        (Value::Array(x), Value::Array(y)) => {
            let added: Vec<Value> = y.iter().filter(|v| !x.contains(v)).cloned().collect();
            let removed: Vec<Value> = x.iter().filter(|v| !y.contains(v)).cloned().collect();
            let intersect = narrowing(prefix) == Narrowing::Intersect;
            if !added.is_empty() {
                push(format!("+추가: {}", items(&added)), intersect);
            }
            if !removed.is_empty() {
                push(format!("−제거: {}", items(&removed)), !intersect);
            }
            if added.is_empty() && removed.is_empty() {
                // The same names in another order (or twice).
                push(format!("{} → {}", items(x), items(y)), false);
            }
        }
        _ => {
            let loosens = match narrowing(prefix) {
                Narrowing::Flag => *a == Value::Bool(true),
                Narrowing::Min => {
                    b.is_null() || a.as_u64().zip(b.as_u64()).is_some_and(|(a, b)| b > a)
                }
                Narrowing::Intersect => b.is_null(),
                Narrowing::Union => true,
            };
            push(format!("{} → {}", scalar(a), scalar(b)), loosens);
        }
    }
}

/// The synced settings as the dialog compares them: every relay named on either side, one
/// not named being the default (no limit).
fn sync_json(s: &SyncedSettings, relays: &[&String]) -> Value {
    let caps: serde_json::Map<String, Value> = relays
        .iter()
        .map(|r| {
            let c = s.relays.get(*r).cloned().unwrap_or_default();
            ((*r).clone(), serde_json::to_value(c).unwrap_or(Value::Null))
        })
        .collect();
    json!({ "policy": s.policy, "recording": s.recording, "relays": caps })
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
        RemotePage::with_timings(asker, notify, ask_timeout, ANSWER_GUARD)
    }

    /// `new` with other timings (tests): the time limit for the person's answer, and how
    /// soon after a dialog is asked for an answer counts (`ANSWER_GUARD`).
    pub fn with_timings(
        asker: Option<Arc<dyn PersonAsker>>,
        notify: impl Fn(Topic) + Send + Sync + 'static,
        ask_timeout: Duration,
        answer_guard: Duration,
    ) -> RemotePage {
        let notify: Arc<dyn Fn(Topic) + Send + Sync> = Arc::new(notify);
        let live = super::live::LiveScreens::default().with_changed(screens_changed(&notify));
        RemotePage {
            inner: Arc::new(Inner {
                backend: RwLock::new(None),
                asker,
                notify,
                ask_timeout,
                answer_guard,
                timings: RemoteTimings::default(),
                observed_at: Mutex::new(None),
                frames: Mutex::new(FrameCache::default()),
                remote: Mutex::new(Remote::default()),
                questions: Mutex::new(HashMap::new()),
                one_change: tokio::sync::Mutex::new(()),
                forward: Mutex::new(None),
                live,
            }),
        }
    }

    /// Other remote timings (tests). Before the page is shared or given its backend.
    pub fn with_remote_timings(mut self, timings: RemoteTimings) -> RemotePage {
        Arc::get_mut(&mut self.inner)
            .expect("timings are set before the page is shared")
            .timings = timings;
        self
    }

    /// Other live screen timings (tests). Before the page is shared or given its backend.
    pub fn with_live_timings(mut self, timings: super::live::LiveTimings) -> RemotePage {
        let inner =
            Arc::get_mut(&mut self.inner).expect("timings are set before the page is shared");
        inner.live =
            super::live::LiveScreens::new(timings).with_changed(screens_changed(&inner.notify));
        self
    }

    /// The live remote screens open now.
    pub fn live_screens(&self) -> usize {
        self.inner.live.open_count()
    }

    /// The account's work (this device is in an account): from now on the methods answer,
    /// and remote confirmations are shown.
    pub fn set_backend(&self, backend: Arc<dyn RemoteBackend>) {
        let events = backend.confirm_events();
        *self.inner.backend.write().unwrap() = Some(backend);
        self.inner.frames.lock().unwrap().clear();
        self.inner.live.close_all(None);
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

    /// A relay's failure as the page's code; what it says of this device's standing is
    /// believed for the frames kept: `no_account` forgets them all, `not_allowed` that
    /// relay's.
    fn failed(&self, relay: &str, e: RpcError) -> UiError {
        let e = from_remote(e);
        let mut frames = self.inner.frames.lock().unwrap();
        match e.code {
            "no_account" => frames.clear(),
            "not_allowed" => frames.forget(relay),
            _ => {}
        }
        e
    }

    /// The verified log read just now: the frames of a relay this device may not read the
    /// recordings of any more (no `recording.read`, or the relay is gone) are forgotten.
    /// `manage` alone does not open the recording channel (design S10).
    fn observe(&self, view: &AccountView) {
        *self.inner.observed_at.lock().unwrap() = Some(Instant::now());
        // A live screen of a relay this device may not view any more closes (the relay
        // closes it too, design 3a-26); one it may not control any more stops being
        // controllable (the relay turns control off too, 3a-81).
        for relay in self.inner.live.relays() {
            let alive = view
                .member(&relay)
                .is_some_and(|m| m.alive && m.kind == MemberKind::Relay);
            let levels = view.levels(&relay, &view.me);
            if !alive || !levels.iter().any(|l| l == "screen.view") {
                self.inner.live.close_all(Some(&relay));
            } else if !levels.iter().any(|l| l == "screen.input") {
                self.inner.live.lose_input(&relay);
            }
        }
        let mut frames = self.inner.frames.lock().unwrap();
        for relay in frames.relays() {
            let alive = view
                .member(&relay)
                .is_some_and(|m| m.kind == MemberKind::Relay);
            let reads = view
                .levels(&relay, &view.me)
                .iter()
                .any(|l| l == "recording.read");
            if !alive || !reads {
                frames.forget(&relay);
            }
        }
    }

    /// The verified log, read again now (and `observe`d).
    async fn account(&self, backend: &dyn RemoteBackend) -> Result<AccountView, UiError> {
        match backend.account().await {
            Ok(view) => {
                self.observe(&view);
                Ok(view)
            }
            Err(e) => {
                let e = from_remote(e);
                if e.code == "no_account" {
                    self.inner.frames.lock().unwrap().clear();
                    self.inner.live.close_all(None);
                }
                Err(e)
            }
        }
    }

    /// The remote confirmations waiting, as the page's cards show them: each one the
    /// 3b form with this daemon's `confirmId` and `remote {relay, relayName}`.
    pub fn pending_cards(&self) -> Vec<Value> {
        let shown = self.inner.remote.lock().unwrap();
        let mut cards: Vec<(u64, Value)> = shown
            .cards
            .iter()
            .filter(|(_, s)| !s.answering)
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
                (s.seq, v)
            })
            .collect();
        cards.sort_by_key(|c| c.0);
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
        // A kept frame is served while the log says it may be: read again when it was read
        // long enough ago (a failure to read it other than `no_account` leaves the frames as
        // the last reading judged them).
        let stale = self
            .inner
            .observed_at
            .lock()
            .unwrap()
            .is_none_or(|t| t.elapsed() >= self.inner.timings.frame_recheck);
        if stale && self.inner.frames.lock().unwrap().has(&key) {
            if let Err(e) = self.account(&*backend).await {
                if e.code == "no_account" {
                    return Err(e);
                }
            }
        }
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
            .map_err(|e| self.failed(&relay, e))?;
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
        // A recording's frames are JPEG (the page serves them as image/jpeg).
        if !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            return Err(UiError::new(
                "remote_failed",
                "the relay's frame is no JPEG",
            ));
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
                    .map_err(|e| self.failed(&relay, e))?;
                let mut recordings: RecordingList = serde_json::from_value(v).map_err(|_| {
                    UiError::new("remote_failed", "the relay's recordings are malformed")
                })?;
                // An entry the page could not name in a path is not shown.
                recordings
                    .recordings
                    .retain(|r| crate::actionlog::valid_recording_id(&r.recording_id));
                super::recordings_page(recordings, &list).map(UiAnswer::Json)
            }
            "remote.recordings.get" => {
                let p: RemoteRecordingParams = params(p)?;
                let relay = relay_param(&p.browser)?;
                if !crate::actionlog::valid_recording_id(&p.recording_id) {
                    return Err(UiError::not_found("no such recording"));
                }
                let v = backend
                    .call(
                        &relay,
                        RemoteChannel::Recording,
                        "recording.model",
                        json!({ "recordingId": p.recording_id }),
                    )
                    .await
                    .map_err(|e| self.failed(&relay, e))?;
                super::remote_model::remote_model(v, &p.recording_id).map(UiAnswer::Json)
            }
            "remote.confirm.respond" => {
                let p: RespondParams = params(p)?;
                self.respond(&*backend, &p.confirm_id, p.answer).await
            }
            "account.members" => {
                let _: NoParams = params(p)?;
                let view = self.account(&*backend).await?;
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
                let view = self.account(&*backend).await?;
                if !view.manages(&relay) {
                    return Err(not_allowed("the relay's audit needs manage on it"));
                }
                let v = backend
                    .call(
                        &relay,
                        RemoteChannel::Admin,
                        "relay.audit.tail",
                        json!({ "limit": limit }),
                    )
                    .await
                    .map_err(|e| self.failed(&relay, e))?;
                super::remote_model::remote_audit(v, limit as usize).map(UiAnswer::Json)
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
            "remote.screen.open" => {
                let p: ScreenOpenParams = params(p)?;
                self.open_screen(&*backend, p).await
            }
            "remote.screen.frame" => {
                let p: ScreenFrameParams = params(p)?;
                self.inner
                    .live
                    .frame(&p.stream, p.n)
                    .await
                    .map(UiAnswer::Bytes)
            }
            "remote.screen.control" => {
                let p: StreamParams = params(p)?;
                self.inner.live.control(&p.stream).await.map(UiAnswer::Json)
            }
            "remote.screen.release" => {
                let p: ReleaseParams = params(p)?;
                self.inner
                    .live
                    .release(p.stream.as_deref())
                    .await
                    .map(UiAnswer::Json)
            }
            "remote.screen.input" => {
                let p: InputParams = params(p)?;
                self.inner
                    .live
                    .input(&p.stream, p.n, p.events)
                    .await
                    .map(UiAnswer::Json)
            }
            "remote.screen.close" => {
                let p: StreamParams = params(p)?;
                self.inner.live.close(&p.stream).map(UiAnswer::Json)
            }
            "remote.screen.state" => {
                let p: StreamParams = params(p)?;
                self.inner.live.state(&p.stream).map(UiAnswer::Json)
            }
            _ => Err(UiError::bad_params("unknown method")),
        }
    }

    /// `remote.screen.open`: this device must hold `screen.view` on the relay in the
    /// verified log read now (the relay checks it again, and that the session is one this
    /// device made).
    async fn open_screen(
        &self,
        backend: &dyn RemoteBackend,
        p: ScreenOpenParams,
    ) -> Result<UiAnswer, UiError> {
        let relay = relay_param(&p.browser)?;
        if SessionId::parse(&p.session_id).is_none() {
            return Err(UiError::bad_params("not a session id"));
        }
        if p.target_id
            .as_deref()
            .is_some_and(|t| !crate::recording::screen::valid_target_id(t))
        {
            return Err(UiError::bad_params("not a tab id"));
        }
        let view = self.account(backend).await?;
        if !view
            .member(&relay)
            .is_some_and(|m| m.alive && m.kind == MemberKind::Relay)
        {
            return Err(UiError::not_found("no such relay"));
        }
        let levels = view.levels(&relay, &view.me);
        if !levels.iter().any(|l| l == "screen.view") {
            return Err(not_allowed(
                "viewing that screen needs screen.view on the relay",
            ));
        }
        let may_input = levels.iter().any(|l| l == "screen.input");
        self.inner
            .live
            .open(
                backend,
                &relay,
                &p.session_id,
                p.target_id.as_deref(),
                may_input,
            )
            .await
            .map(UiAnswer::Json)
    }

    async fn browsers(&self, backend: &dyn RemoteBackend) -> Result<UiAnswer, UiError> {
        let view = self.account(backend).await?;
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
        let view = self.account(backend).await?;
        let v = backend
            .call(relay, RemoteChannel::Core, "session.list", json!({}))
            .await
            .map_err(|e| self.failed(relay, e))?;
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
        let (relay, remote_id, was_up) = {
            let mut st = self.inner.remote.lock().unwrap();
            let st = &mut *st;
            let Some(s) = st.cards.get_mut(confirm_id).filter(|s| !s.answering) else {
                return Err(UiError::not_found("no such confirmation"));
            };
            if answer == ConfirmAnswer::AllowForSession && !s.confirm.offer_allow_for_session {
                return Err(UiError::bad_params("allowForSession is not offered"));
            }
            s.answering = true;
            let (relay, remote_id) = (s.relay.clone(), s.remote_id.clone());
            let up = st.dialog.get(&relay).is_some_and(|d| d == confirm_id);
            if up {
                st.dialog.remove(&relay);
            }
            (relay, remote_id, up)
        };
        if was_up {
            if let Some(a) = &self.inner.asker {
                a.cancel(confirm_id).await;
            }
        }
        self.notify(Topic::Confirmations);
        next_dialog(&self.inner, &relay);
        deliver(&self.inner, backend, confirm_id, &relay, &remote_id, answer)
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
        self.inner
            .questions
            .lock()
            .unwrap()
            .insert(id.clone(), (Instant::now(), tx));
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
        let view = self.account(backend).await?;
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
        let (rn, dn) = (quoted(&r.name), quoted(&d.name));
        let words = level_words(&levels);
        let summary = if give {
            format!("{dn}에 {rn}의 {words} 권한을 추가합니다")
        } else {
            format!("{dn}에서 {rn}의 {words} 권한을 제거합니다")
        };
        let mut details = vec![
            shown_detail("릴레이", format!("{rn} ({relay})")),
            shown_detail("기기", format!("{dn} ({})", p.device)),
            detail("권한", &levels.join(", ")),
        ];
        details.extend(same_names(&view, &[(&r.id, &r.name), (&d.id, &d.name)]));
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
        let view = self.account(backend).await?;
        let m = view
            .member(&p.member)
            .ok_or_else(|| UiError::not_found("no such member in the account"))?;
        let (old, new) = (quoted(&m.name), quoted(&name));
        let summary = format!("{} 이름을 변경합니다: {old} → {new}", kind_word(m.kind));
        let mut details = vec![
            shown_detail(kind_word(m.kind), format!("{old} ({})", m.id)),
            shown_detail("새 이름", new),
        ];
        details.extend(same_names(&view, &[(&m.id, &m.name), (&m.id, &name)]));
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
        let view = self.account(backend).await?;
        let m = view
            .member(&p.member)
            .ok_or_else(|| UiError::not_found("no such member in the account"))?;
        if m.id == view.me {
            return Err(UiError::bad_params(
                "this device leaves its account with `pegboard logout`",
            ));
        }
        let name = quoted(&m.name);
        let summary = format!(
            "{}를 계정에서 폐기합니다: {name}. 되돌릴 수 없습니다.",
            kind_word(m.kind)
        );
        let mut details = vec![shown_detail(
            kind_word(m.kind),
            format!("{name} ({})", m.id),
        )];
        details.extend(same_names(&view, &[(&m.id, &m.name)]));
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
        // A relay's limits that change must be for a relay of the account now: every
        // changed key, not the first of them.
        let view = self.account(backend).await?;
        let not_a_relay = new
            .relays
            .iter()
            .filter(|(k, c)| before.relays.get(*k) != Some(*c))
            .map(|(k, _)| k)
            .find(|k| !view.member(k).is_some_and(|m| m.kind == MemberKind::Relay));
        if let Some(k) = not_a_relay {
            return Err(UiError::bad_params(format!(
                "{k} is no relay of the account"
            )));
        }
        let mut relays: Vec<&String> = before.relays.keys().chain(new.relays.keys()).collect();
        relays.sort();
        relays.dedup();
        let mut lines = Vec::new();
        changed_lines(
            "",
            &sync_json(&before, &relays),
            &sync_json(&new, &relays),
            &mut lines,
        );
        if lines.is_empty() {
            return Err(UiError::bad_params("nothing changes"));
        }
        // The dialog shows every line whole, or the change is not asked.
        if lines.len() > MAX_DETAILS {
            return Err(UiError::bad_params(format!(
                "too many changes to show at once ({} lines, {MAX_DETAILS} at most): save fewer at a time",
                lines.len()
            )));
        }
        // Loosening first, marked.
        lines.sort_by_key(|l| !l.loosens);
        let loosening = lines.iter().filter(|l| l.loosens).count();
        let mut details = Vec::new();
        for l in lines {
            let value = if l.loosens {
                format!("제한 완화 · {}", l.value)
            } else {
                l.value
            };
            let d = ConfirmDetail {
                label: display_text(&l.label, usize::MAX),
                value: display_text(&value, usize::MAX),
            };
            if d.label.chars().count() > 40 || d.value.chars().count() > DETAIL_VALUE_CHARS {
                return Err(UiError::bad_params(format!(
                    "the change of {} is too long to show: save it in smaller steps",
                    display_text(&l.label, 40)
                )));
            }
            details.push(d);
        }
        let next = now_version.unwrap_or(0) + 1;
        let summary = if loosening > 0 {
            format!(
                "계정의 모든 기기에 동기화 설정(버전 {next})을 적용합니다. 그중 {loosening}개 항목은 제한을 완화합니다."
            )
        } else {
            format!("계정의 모든 기기에 동기화 설정(버전 {next})을 적용합니다.")
        };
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
    if let Some((at, tx)) = inner.questions.lock().unwrap().remove(confirm_id) {
        // Too soon to be a person's: a "no" (design S22; the browser holds its buttons too).
        let answer = if at.elapsed() < inner.answer_guard {
            ConfirmAnswer::Deny
        } else {
            answer
        };
        let _ = tx.send(answer);
        return true;
    }
    let (relay, taken, again) = {
        let mut st = inner.remote.lock().unwrap();
        let st = &mut *st;
        let Some(s) = st.cards.get_mut(confirm_id) else {
            return false;
        };
        let relay = s.relay.clone();
        // Only the dialog that is up answers (it closed with this answer).
        if st.dialog.get(&relay).is_none_or(|d| d != confirm_id) {
            return true;
        }
        st.dialog.remove(&relay);
        let early = s.dialog_at.is_none_or(|t| t.elapsed() < inner.answer_guard);
        let not_offered =
            answer == ConfirmAnswer::AllowForSession && !s.confirm.offer_allow_for_session;
        // Not a person's answer (or not one it takes): the card stays for one, and its
        // dialog is shown once more after the guard (so the person sees it was not taken).
        let taken = !(early || not_offered || s.answering);
        let again = !taken && !s.answering && !s.shown_again;
        if taken {
            s.answering = true;
        }
        if again {
            s.shown_again = true;
        }
        (relay, taken.then(|| s.remote_id.clone()), again)
    };
    (inner.notify)(Topic::Confirmations);
    if again {
        let weak = Arc::downgrade(inner);
        let (id, r) = (confirm_id.to_string(), relay.clone());
        let guard = inner.answer_guard;
        tokio::spawn(async move {
            tokio::time::sleep(guard).await;
            let Some(inner) = weak.upgrade() else { return };
            if let Some(s) = inner.remote.lock().unwrap().cards.get_mut(&id) {
                if !s.answering {
                    s.dialog_at = None;
                }
            }
            next_dialog(&inner, &r);
        });
    }
    next_dialog(inner, &relay);
    let Some(remote_id) = taken else {
        return true;
    };
    let backend = inner.backend.read().unwrap().clone();
    let inner = inner.clone();
    let id = confirm_id.to_string();
    tokio::spawn(async move {
        let Some(b) = backend else { return };
        if let Err(e) = deliver(&inner, &*b, &id, &relay, &remote_id, answer).await {
            eprintln!(
                "pegboard: a remote confirmation's answer did not go: {}",
                e.code
            );
        }
    });
    true
}

/// Sends an answer the person gave (card `id` marked `answering`): taken off once the relay
/// has it; back on the page when it did not go (the error is the caller's to tell).
async fn deliver(
    inner: &Arc<Inner>,
    backend: &dyn RemoteBackend,
    id: &str,
    relay: &str,
    remote_id: &str,
    answer: ConfirmAnswer,
) -> Result<(), RpcError> {
    let r = backend.respond_confirm(relay, remote_id, answer).await;
    {
        let mut st = inner.remote.lock().unwrap();
        match &r {
            Ok(()) => {
                st.take(id);
                st.answered(relay, remote_id);
            }
            Err(_) => {
                if let Some(s) = st.cards.get_mut(id) {
                    s.answering = false;
                }
            }
        }
    }
    (inner.notify)(Topic::Confirmations);
    if r.is_err() {
        next_dialog(inner, relay);
    }
    r
}

/// Shows the oldest card of `relay` never shown in a dialog, when no dialog of the relay's
/// is up and the relay has not had `MAX_DIALOGS_PER_MINUTE` in the last minute.
fn next_dialog(inner: &Arc<Inner>, relay: &str) {
    let Some(asker) = inner.asker.clone() else {
        return;
    };
    let q = {
        let mut st = inner.remote.lock().unwrap();
        let st = &mut *st;
        if st.dialog.contains_key(relay) {
            return;
        }
        let now = Instant::now();
        let recent = st.recent.entry(relay.to_string()).or_default();
        while recent
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
        {
            recent.pop_front();
        }
        if recent.len() >= MAX_DIALOGS_PER_MINUTE {
            return;
        }
        let Some((id, s)) = st
            .cards
            .iter_mut()
            .filter(|(_, s)| s.relay == relay && !s.answering && s.dialog_at.is_none())
            .min_by_key(|(_, s)| s.seq)
        else {
            return;
        };
        s.dialog_at = Some(now);
        recent.push_back(now);
        st.dialog.insert(relay.to_string(), id.clone());
        Question::Remote {
            confirm_id: id.clone(),
            relay: s.relay.clone(),
            relay_name: s.relay_name.clone(),
            confirm: s.confirm.clone(),
        }
    };
    let inner = Arc::downgrade(inner);
    let relay = relay.to_string();
    tokio::spawn(async move {
        if asker.show(&q).await.is_err() {
            // No dialog (no window of a person's): the card stays, without one.
            if let Some(inner) = inner.upgrade() {
                let mut st = inner.remote.lock().unwrap();
                if st.dialog.get(&relay).is_some_and(|d| d == q.confirm_id()) {
                    st.dialog.remove(&relay);
                }
            }
        }
    });
}

/// Takes these cards off (gone, over, ended elsewhere): their dialogs closed, the next ones
/// shown.
fn drop_cards(inner: &Arc<Inner>, ids: &[String]) {
    let mut closed = Vec::new();
    let mut relays = Vec::new();
    {
        let mut st = inner.remote.lock().unwrap();
        for id in ids {
            if let Some((s, up)) = st.take(id) {
                if up {
                    closed.push(id.clone());
                }
                relays.push(s.relay);
            }
        }
    }
    if relays.is_empty() {
        return;
    }
    (inner.notify)(Topic::Confirmations);
    if let Some(asker) = inner.asker.clone() {
        if !closed.is_empty() {
            tokio::spawn(async move {
                for id in closed {
                    asker.cancel(&id).await;
                }
            });
        }
    }
    relays.sort();
    relays.dedup();
    for r in relays {
        next_dialog(inner, &r);
    }
}

/// A remote confirmation come: a card (and its dialog when the relay has none up), unless
/// the dialog would not take it or it says no time, it was answered here lately, or the
/// relay or all relays have as many waiting as they may. Then it is not shown, and nothing
/// answers it here: the remote's own time limit and its screen do (an answer made here would
/// be taken there as a person's).
fn add_pending(inner: &Arc<Inner>, relay: String, relay_name: &str, confirm: ConfirmRequired) {
    let Some(mut confirm) = shown_confirm(confirm) else {
        return;
    };
    let Some(wait) = remaining(&confirm.expires_at, inner.timings.min_remote_wait) else {
        return;
    };
    confirm.expires_at = rfc3339(time::OffsetDateTime::now_utc() + wait);
    let remote_id = confirm.confirm_id.clone();
    let id = random_id();
    {
        let mut st = inner.remote.lock().unwrap();
        if st
            .cards
            .values()
            .any(|s| s.relay == relay && s.remote_id == remote_id)
            || st.was_answered(&relay, &remote_id)
        {
            return;
        }
        let of_relay = st.cards.values().filter(|s| s.relay == relay).count();
        if of_relay >= MAX_REMOTE_PER_RELAY || st.cards.len() >= MAX_REMOTE_CARDS {
            return;
        }
        st.seq += 1;
        let seq = st.seq;
        st.cards.insert(
            id.clone(),
            Shown {
                relay: relay.clone(),
                relay_name: shown_name(relay_name),
                remote_id,
                confirm,
                seq,
                dialog_at: None,
                answering: false,
                shown_again: false,
            },
        );
    }
    (inner.notify)(Topic::Confirmations);
    // Over here at its time (the remote's own limit answers the remote).
    let weak = Arc::downgrade(inner);
    let over = id.clone();
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        if let Some(inner) = weak.upgrade() {
            drop_cards(&inner, &[over]);
        }
    });
    next_dialog(inner, &relay);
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
            } => add_pending(&inner, relay, &relay_name, confirm),
            RemoteConfirmEvent::Gone { relay, confirm_id } => {
                let ids: Vec<String> = inner
                    .remote
                    .lock()
                    .unwrap()
                    .cards
                    .iter()
                    .filter(|(_, s)| s.relay == relay && s.remote_id == confirm_id)
                    .map(|(id, _)| id.clone())
                    .collect();
                drop_cards(&inner, &ids);
            }
            RemoteConfirmEvent::Resync { relays } => {
                let ids: Vec<String> = inner
                    .remote
                    .lock()
                    .unwrap()
                    .cards
                    .iter()
                    .filter(|(_, s)| {
                        !relays.iter().any(|r| {
                            r.relay == s.relay
                                && r.pending.iter().any(|c| c.confirm_id == s.remote_id)
                        })
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                drop_cards(&inner, &ids);
                for r in relays {
                    rename(&inner, &r.relay, &r.relay_name);
                    for c in r.pending {
                        add_pending(&inner, r.relay.clone(), &r.relay_name, c);
                    }
                }
            }
            RemoteConfirmEvent::Renamed { relay, relay_name } => {
                rename(&inner, &relay, &relay_name);
            }
        }
    }
}

/// The cards of `relay` named as the log names it now.
fn rename(inner: &Arc<Inner>, relay: &str, relay_name: &str) {
    let name = shown_name(relay_name);
    let mut changed = false;
    for s in inner.remote.lock().unwrap().cards.values_mut() {
        if s.relay == relay && s.relay_name != name {
            s.relay_name = name.clone();
            changed = true;
        }
    }
    if changed {
        (inner.notify)(Topic::Confirmations);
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
