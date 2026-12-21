//! Wire types shared by the pegboard daemon, CLI and clients (JSON-RPC 2.0 over a unix socket).

use rand::Rng;
use serde::{Deserialize, Serialize};

pub const JSONRPC: &str = "2.0";

/// Error code values carried in `RpcError::code`.
pub mod codes {
    pub const NOT_RUNNING: &str = "not_running";
    pub const INVALID_PARAMS: &str = "invalid_params";
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    pub const SESSION_NOT_FOUND: &str = "session_not_found";
    pub const RECORDING_NOT_FOUND: &str = "recording_not_found";
    pub const PROFILE_NOT_FOUND: &str = "profile_not_found";
    pub const PROFILE_IN_USE: &str = "profile_in_use";
    pub const ARGV_REJECTED: &str = "argv_rejected";
    pub const TAB_GONE: &str = "tab_gone";
    pub const AGENT_BROWSER_MISSING: &str = "agent_browser_missing";
    pub const AGENT_BROWSER_VERSION: &str = "agent_browser_version";
    pub const BROWSER_FAILED: &str = "browser_failed";
    /// A command did not finish within its time limit (it was stopped).
    pub const TIMEOUT: &str = "timeout";
    /// The session's policy does not allow the command's action class.
    pub const POLICY_DENIED: &str = "policy_denied";
    /// A session asks for a profile-wide setting the profile is pinned to differently.
    pub const PROFILE_POLICY_CONFLICT: &str = "profile_policy_conflict";
    pub const LIMIT_EXCEEDED: &str = "limit_exceeded";
    /// The recording is still being written (its session is open).
    pub const RECORDING_RUNNING: &str = "recording_running";
    /// No confirmation with that id is waiting (it was answered, timed out or never was).
    pub const CONFIRM_NOT_FOUND: &str = "confirm_not_found";
    pub const INTERNAL: &str = "internal";
    /// A file asked for by name is not there, not a plain file, or too big.
    pub const FILE_NOT_FOUND: &str = "file_not_found";
    pub const FILE_TOO_LARGE: &str = "file_too_large";
    /// A person controls the session's tab from a remote screen (phase 5 S16): the agent's
    /// commands are refused until they hand it back.
    pub const HUMAN_CONTROL: &str = "human_control";
    /// Remote screen input while control is not on for the session.
    pub const CONTROL_OFF: &str = "control_off";
    // Remote control (phase 4).
    /// This device is not in an account (`pegboard login`).
    pub const NOT_LOGGED_IN: &str = "not_logged_in";
    /// No relay of that name or ID in the verified account log.
    pub const RELAY_UNKNOWN: &str = "relay_unknown";
    /// The relay is not connected to the server.
    pub const RELAY_OFFLINE: &str = "relay_offline";
    /// The relay refused the stream (no permission, or its checks failed).
    pub const RELAY_REFUSED: &str = "relay_refused";
    /// The stream broke before the answer came: the command may still have run.
    pub const RELAY_DISCONNECTED: &str = "relay_disconnected";
    /// The relay runs a pegboard version this one cannot talk to.
    pub const RELAY_VERSION: &str = "relay_version";
    /// The server's account log forks from the verified one.
    pub const LOG_FORK: &str = "log_fork";
    /// The server does not give the log head another member has seen.
    pub const LOG_WITHHELD: &str = "log_withheld";
    /// A member of the account runs an older Pegboard: a phase 5 entry waits for it.
    pub const MEMBER_OUTDATED: &str = "member_outdated";
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub jsonrpc: String,
    pub id: u64,
    pub result: Option<serde_json::Value>,
    pub error: Option<RpcError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: String,
    pub message: String,
    pub data: Option<serde_json::Value>,
}

impl RpcError {
    /// Why a command was denied (`data.reason` of `policy_denied`), if the error says. The
    /// reasons are snake case: `denied`, `timed_out`, `no_responder`, `cancelled`, `stale`
    /// (a confirmation's ending; the same endings are camelCase as `ConfirmOutcome`, in
    /// notices and the action log) and `unknown_origin` (where the command would write
    /// cannot be told or shown truthfully, so nobody was asked).
    pub fn reason(&self) -> Option<&str> {
        self.data.as_ref()?.get("reason")?.as_str()
    }
}

const ID_ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";
const ID_BODY_LEN: usize = 8;

/// "s_" followed by 8 lowercase base32 characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionId(pub String);

impl SessionId {
    pub fn generate() -> Self {
        let mut rng = rand::thread_rng();
        let body: String = (0..ID_BODY_LEN)
            .map(|_| ID_ALPHABET[rng.gen_range(0..ID_ALPHABET.len())] as char)
            .collect();
        SessionId(format!("s_{body}"))
    }

    pub fn parse(s: &str) -> Option<Self> {
        let body = s.strip_prefix("s_")?;
        let valid = body.len() == ID_BODY_LEN && body.bytes().all(|b| ID_ALPHABET.contains(&b));
        valid.then(|| SessionId(s.to_string()))
    }
}

/// The kind of action a command is, which a session policy allows or denies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionClass {
    Navigate,
    Click,
    Fill,
    Snapshot,
    Scroll,
    Wait,
    Read,
    Get,
    Interact,
    Eval,
    Download,
    Upload,
    State,
    Clipboard,
}

impl ActionClass {
    pub const ALL: [ActionClass; 14] = [
        ActionClass::Navigate,
        ActionClass::Click,
        ActionClass::Fill,
        ActionClass::Snapshot,
        ActionClass::Scroll,
        ActionClass::Wait,
        ActionClass::Read,
        ActionClass::Get,
        ActionClass::Interact,
        ActionClass::Eval,
        ActionClass::Download,
        ActionClass::Upload,
        ActionClass::State,
        ActionClass::Clipboard,
    ];

    /// The lower-case name used on the wire and in options.
    pub fn as_str(self) -> &'static str {
        match self {
            ActionClass::Navigate => "navigate",
            ActionClass::Click => "click",
            ActionClass::Fill => "fill",
            ActionClass::Snapshot => "snapshot",
            ActionClass::Scroll => "scroll",
            ActionClass::Wait => "wait",
            ActionClass::Read => "read",
            ActionClass::Get => "get",
            ActionClass::Interact => "interact",
            ActionClass::Eval => "eval",
            ActionClass::Download => "download",
            ActionClass::Upload => "upload",
            ActionClass::State => "state",
            ActionClass::Clipboard => "clipboard",
        }
    }
}

impl std::str::FromStr for ActionClass {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        ActionClass::ALL
            .into_iter()
            .find(|c| c.as_str() == s)
            .ok_or_else(|| {
                let all: Vec<&str> = ActionClass::ALL.iter().map(|c| c.as_str()).collect();
                format!("{s:?} is not an action class (one of {})", all.join(", "))
            })
    }
}

/// What a recording keeps besides the actions, the navigation and the screen
/// (`--record network`, `--record console`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordExtra {
    Network,
    Console,
}

/// What a session may do. Fixed when the session is created.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SessionPolicy {
    /// `--allow`: allows an asking or denied class without asking.
    pub allow: Vec<ActionClass>,
    /// `--deny`: denies an allowed or asking class without asking.
    pub deny: Vec<ActionClass>,
    /// Empty means no allow-list.
    pub allow_domains: Vec<String>,
    pub allow_private_network: bool,
    pub no_localhost: bool,
    /// Absolute path, checked at `session.create`.
    pub upload_dir: Option<String>,
    pub no_expire: bool,
    /// What the session's recording keeps besides actions, navigation and screen. A
    /// session's own choice: not pinned to its profile.
    pub record: Vec<RecordExtra>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: SessionId,
    pub name: String,
    pub profile: String,
    pub tab_group_id: i64,
    pub targets: Vec<String>,
    pub state: SessionState,
    pub recording_id: String,
    /// RFC 3339, UTC.
    pub created_at: String,
    /// RFC 3339, UTC.
    pub last_activity_at: String,
    /// Secret that authorizes commands in the session. Only the result of `session.create`
    /// carries it, once; it is never in `session.list` or `session.info`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default)]
    pub policy: SessionPolicy,
    /// Classes a person allowed for the rest of the session, answering a confirmation. Not
    /// part of the policy, which stays as the session was created.
    #[serde(default)]
    pub allowed_for_session: Vec<ActionClass>,
    /// Where a remote session came from (none for a local one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<SessionOrigin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionState {
    Active,
    Closed,
}

/// Unknown fields are refused: a misspelt policy field must not become a wider session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionCreateParams {
    pub name: Option<String>,
    pub url: Option<String>,
    pub profile: Option<String>,
    #[serde(default)]
    pub policy: SessionPolicy,
    /// Where a remote session came from. Only a relay (or `relay stdio`) sets it; the relay
    /// refuses it from its clients (design K11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<SessionOrigin>,
}

/// How a remote session reached this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OriginVia {
    Relay,
    Ssh,
}

/// Who made a remote session: stored by the daemon as given, shown filtered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionOrigin {
    pub via: OriginVia,
    /// The device's member ID (`d_…`), or `ssh`.
    pub device: String,
    pub device_name: String,
}

/// A session file's contents (`files.get`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileData {
    pub name: String,
    pub bytes: u64,
    /// Standard base64.
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCloseParams {
    pub session_id: SessionId,
    pub keep_tabs: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandExecParams {
    pub session_id: SessionId,
    pub argv: Vec<String>,
    pub timeout_ms: Option<u64>,
    /// The session's token (see `SessionInfo::token`).
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandExecResult {
    pub exit_code: i32,
    pub output: serde_json::Value,
    pub stderr: String,
}

/// A file in a session's files directory (`files.list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub name: String,
    pub bytes: u64,
    /// RFC 3339, UTC.
    pub modified_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileInfo {
    pub name: String,
    pub kind: ProfileKind,
    pub sessions: Vec<SessionId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileKind {
    Default,
    Named,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub chrome_version: Option<String>,
    pub sessions: usize,
    /// Shutdown has begun: the daemon still answers but is about to go away.
    #[serde(default)]
    pub stopping: bool,
    /// The browser launched this daemon (`pegboard daemon --cdp-pipe`): `browser.stop` is
    /// refused, and the browser is ended with `browser.quit`.
    #[serde(default)]
    pub hosted: bool,
    /// The daemon's version (`pegboard_core::version`); empty from a daemon older than 3c.
    #[serde(default)]
    pub version: String,
}

/// One recording as `recording.list` and `recording.keep` tell it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingSummary {
    pub recording_id: String,
    pub session_id: String,
    pub session_name: String,
    pub profile: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    /// Its session is open: it is being written.
    pub running: bool,
    /// Kept by a person: never deleted by the retention rules.
    pub keep: bool,
    /// "none" | "recorded" | "capped" | "pruned".
    pub screen: String,
    pub screen_bytes: u64,
    pub total_bytes: u64,
    /// Commands (not what a person did).
    pub commands: u64,
    /// Commands that failed, refusals not counted.
    pub failed: u64,
    /// Commands refused (`policy_denied`, `argv_rejected`).
    pub denied: u64,
    /// Marks of what a person may have done.
    pub human: u64,
}

/// The answer of `recording.list`: oldest first, with the bytes of all of them and of the
/// kept ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingList {
    pub recordings: Vec<RecordingSummary>,
    pub total_bytes: u64,
    pub kept_bytes: u64,
}

/// A person's answer to a confirmation (`confirm.respond`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfirmAnswer {
    Approve,
    Deny,
    /// Approve, and stop asking about this class for the rest of the session.
    AllowForSession,
}

/// How a confirmation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfirmOutcome {
    Approved,
    ApprovedForSession,
    Denied,
    TimedOut,
    /// Nobody could be asked (or everybody who could went away).
    NoResponder,
    /// The session closed or the daemon stopped.
    Cancelled,
    /// The page changed after a person approved.
    Stale,
}

/// Who answered a confirmation. On the wire a string: `browser`, `api`, `session`, `ui`, or
/// `remote:<device id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ConfirmBy {
    /// The confirmation window of the Pegboard browser.
    Browser,
    /// A client of the core API (`confirm.respond`).
    Api,
    /// An earlier "allow for the rest of the session".
    Session,
    /// The built-in Pegboard page (`chrome://pegboard`) in a person's window.
    Ui,
    /// A person on another device of the account, through this machine's relay (phase 5
    /// S13): that device's member ID (`d_` and 16 lowercase base32 characters), never
    /// anything else (`ConfirmBy::remote`). Written `remote:d_…`. It is what the relay
    /// says: any client of the local socket may send it too (design 11), so it reads as
    /// "remote, as the relay claims", never as proof of the device. It widens nothing: the
    /// socket already answers as `api`.
    Remote(String),
}

/// The prefix of `ConfirmBy::Remote` on the wire.
pub const REMOTE_BY_PREFIX: &str = "remote:";

/// A device's member ID as phase 4 makes it (`pegboard_tunnel::MemberId` of a device): `d_`
/// and 16 characters of lowercase base32 (`a`-`z`, `2`-`7`). A relay's ID (`r_`) is not one.
pub fn is_device_id(s: &str) -> bool {
    s.strip_prefix("d_").is_some_and(|rest| {
        rest.len() == 16
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
    })
}

impl ConfirmBy {
    /// A remote answer of device `device`, when that is a device's member ID.
    pub fn remote(device: &str) -> Option<ConfirmBy> {
        is_device_id(device).then(|| ConfirmBy::Remote(device.to_owned()))
    }

    /// Whether a person on another device gave the answer.
    pub fn is_remote(&self) -> bool {
        matches!(self, ConfirmBy::Remote(_))
    }
}

impl TryFrom<String> for ConfirmBy {
    type Error = String;
    fn try_from(s: String) -> Result<ConfirmBy, String> {
        match s.as_str() {
            "browser" => Ok(ConfirmBy::Browser),
            "api" => Ok(ConfirmBy::Api),
            "session" => Ok(ConfirmBy::Session),
            "ui" => Ok(ConfirmBy::Ui),
            other => other
                .strip_prefix(REMOTE_BY_PREFIX)
                .and_then(ConfirmBy::remote)
                .ok_or_else(|| {
                    "expected browser, api, session, ui or remote:<device id>".to_owned()
                }),
        }
    }
}

impl From<ConfirmBy> for String {
    fn from(by: ConfirmBy) -> String {
        match by {
            ConfirmBy::Browser => "browser".into(),
            ConfirmBy::Api => "api".into(),
            ConfirmBy::Session => "session".into(),
            ConfirmBy::Ui => "ui".into(),
            ConfirmBy::Remote(device) => format!("{REMOTE_BY_PREFIX}{device}"),
        }
    }
}

/// One line a confirmation shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmDetail {
    pub label: String,
    pub value: String,
}

/// A confirmation waiting for a person: the params of `confirm.required`, and an entry of
/// `confirm.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmRequired {
    /// 32 lowercase hex characters.
    pub confirm_id: String,
    pub session_id: SessionId,
    pub session_name: String,
    pub profile: String,
    pub class: ActionClass,
    pub details: Vec<ConfirmDetail>,
    /// Whether `allowForSession` is an answer this confirmation takes.
    pub offer_allow_for_session: bool,
    /// RFC 3339, UTC: when it is denied unanswered.
    pub expires_at: String,
}

/// The params of `confirm.resolved`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmResolved {
    pub confirm_id: String,
    pub outcome: ConfirmOutcome,
    pub by: Option<ConfirmBy>,
}

/// `confirm.respond`. An answer names one confirmation and nothing else: no session or
/// class rides along (unknown fields are refused).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfirmRespondParams {
    pub confirm_id: String,
    pub answer: ConfirmAnswer,
}

/// `confirm.respond` on the core API socket. `by` is absent when the socket's client
/// answers itself (`ConfirmBy::Api`), or `remote:<device id>` when it passes on the answer of
/// a person on another device (the relay, phase 5 S13). No other `by` is taken: the browser
/// and the built-in page answer through their own channels (`ConfirmRespondParams`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApiConfirmRespondParams {
    pub confirm_id: String,
    pub answer: ConfirmAnswer,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<ConfirmBy>,
}

/// `confirm.subscribe` params. Without `origin` the subscriber answers for every session;
/// with one (a device's member ID, `d_…`) only for the sessions that device made through
/// the relay (their `SessionOrigin` is `{via: relay, device}`), and it is told of only
/// theirs. Absent params are `{}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfirmSubscribeParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session_info() -> SessionInfo {
        SessionInfo {
            id: SessionId::generate(),
            name: "demo".into(),
            profile: "default".into(),
            tab_group_id: 7,
            targets: vec!["T1".into()],
            state: SessionState::Active,
            recording_id: "r_1".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            last_activity_at: "2026-01-01T00:00:00Z".into(),
            token: None,
            policy: SessionPolicy::default(),
            allowed_for_session: Vec::new(),
            origin: None,
        }
    }

    #[test]
    fn allowed_for_session_is_camel_case_and_optional_on_the_wire() {
        let mut info = sample_session_info();
        info.allowed_for_session = vec![ActionClass::State];
        let v = serde_json::to_value(&info).unwrap();
        assert_eq!(v["allowedForSession"], serde_json::json!(["state"]));
        // An older daemon's answer has no such field: nothing was allowed.
        let mut old = v.clone();
        old.as_object_mut().unwrap().remove("allowedForSession");
        let back: SessionInfo = serde_json::from_value(old).unwrap();
        assert!(back.allowed_for_session.is_empty());
        assert_eq!(codes::CONFIRM_NOT_FOUND, "confirm_not_found");
    }

    #[test]
    fn confirmation_types_are_camel_case() {
        let r: ConfirmRespondParams = serde_json::from_str(
            r#"{"confirmId":"00112233445566778899aabbccddeeff","answer":"allowForSession"}"#,
        )
        .unwrap();
        assert_eq!(r.answer, ConfirmAnswer::AllowForSession);
        for bad in [
            r#"{"confirmId":"x","answer":"approve","sessionId":"s_abcdefgh"}"#,
            r#"{"confirmId":"x","answer":"approve","class":"upload"}"#,
            r#"{"confirmId":"x","answer":"allow_for_session"}"#,
        ] {
            assert!(
                serde_json::from_str::<ConfirmRespondParams>(bad).is_err(),
                "{bad}"
            );
        }
        let v = serde_json::to_value(ConfirmResolved {
            confirm_id: "x".into(),
            outcome: ConfirmOutcome::NoResponder,
            by: Some(ConfirmBy::Api),
        })
        .unwrap();
        assert_eq!(
            v,
            serde_json::json!({"confirmId": "x", "outcome": "noResponder", "by": "api"})
        );
        assert_eq!(serde_json::to_value(ConfirmBy::Ui).unwrap(), "ui");
        let remote = ConfirmBy::remote("d_abcdefghijk23456").unwrap();
        assert_eq!(
            serde_json::to_value(&remote).unwrap(),
            "remote:d_abcdefghijk23456"
        );
        assert_eq!(
            serde_json::from_value::<ConfirmBy>("remote:d_abcdefghijk23456".into()).unwrap(),
            remote
        );
        for bad in [
            "remote:",
            "remote:d_",
            "remote:r_abcdefghijk23456",
            "remote:d_ABCDEFGHIJK23456",
            "remote:d_abcdefghijk2345",
            "remote:d_abcdefghijk234567",
            "remote:d_abcdefghijk23451",
            "remote:d_abcdefghijk2345/",
            "Remote:d_abcdefghijk23456",
            "remote: d_abcdefghijk23456",
            "remote",
            "Api",
        ] {
            assert!(
                serde_json::from_value::<ConfirmBy>(bad.into()).is_err(),
                "{bad}"
            );
        }
        let v = serde_json::to_value(ConfirmRequired {
            confirm_id: "x".into(),
            session_id: SessionId("s_abcdefgh".into()),
            session_name: "n".into(),
            profile: "default".into(),
            class: ActionClass::State,
            details: vec![ConfirmDetail {
                label: "k".into(),
                value: "v".into(),
            }],
            offer_allow_for_session: true,
            expires_at: "2026-01-01T00:00:00Z".into(),
        })
        .unwrap();
        for key in [
            "confirmId",
            "sessionId",
            "sessionName",
            "offerAllowForSession",
            "expiresAt",
        ] {
            assert!(v.get(key).is_some(), "{key}: {v}");
        }
        assert_eq!(v["class"], "state");
    }

    #[test]
    fn record_extras_are_lower_case() {
        assert_eq!(
            serde_json::to_string(&[RecordExtra::Network, RecordExtra::Console]).unwrap(),
            r#"["network","console"]"#
        );
        assert!(serde_json::from_str::<RecordExtra>(r#""Network""#).is_err());
    }

    #[test]
    fn session_id_has_prefix_and_length() {
        let id = SessionId::generate();
        assert!(id.0.starts_with("s_"));
        assert_eq!(id.0.len(), 10);
        assert!(SessionId::parse(&id.0).is_some());
        assert!(SessionId::parse("../x").is_none());
        assert!(SessionId::parse("s_UPPER123").is_none());
    }

    #[test]
    fn token_is_left_out_unless_set() {
        let mut info = sample_session_info();
        assert!(serde_json::to_value(&info).unwrap().get("token").is_none());
        info.token = Some("t".into());
        assert_eq!(serde_json::to_value(&info).unwrap()["token"], "t");
    }

    #[test]
    fn session_info_uses_camel_case() {
        let json = serde_json::to_value(sample_session_info()).unwrap();
        assert!(json.get("tabGroupId").is_some());
        assert_eq!(json["state"], "active");
    }

    #[test]
    fn policy_defaults_and_names() {
        let p: SessionPolicy = serde_json::from_str("{}").unwrap();
        assert_eq!(p, SessionPolicy::default());
        let p: SessionPolicy =
            serde_json::from_str(r#"{"allow":["state"],"allowDomains":["a.test"]}"#).unwrap();
        assert_eq!(p.allow, vec![ActionClass::State]);
        for c in ActionClass::ALL {
            assert_eq!(c.as_str().parse::<ActionClass>(), Ok(c));
            assert_eq!(serde_json::to_value(c).unwrap(), c.as_str());
        }
        assert!("Eval".parse::<ActionClass>().is_err());
    }

    #[test]
    fn unknown_policy_fields_are_refused() {
        for raw in [
            r#"{"denny":["eval"]}"#,
            r#"{"allow_domains":["a.test"]}"#,
            r#"{"allowDomain":["a.test"]}"#,
        ] {
            assert!(serde_json::from_str::<SessionPolicy>(raw).is_err(), "{raw}");
        }
        for raw in [
            r#"{"policy":{"denny":["eval"]}}"#,
            r#"{"policy":{}, "polcy":{}}"#,
            r#"{"name":"x","profil":"p"}"#,
        ] {
            assert!(
                serde_json::from_str::<SessionCreateParams>(raw).is_err(),
                "{raw}"
            );
        }
        let ok: SessionCreateParams =
            serde_json::from_str(r#"{"policy":{"deny":["eval"]},"url":"http://a.test/"}"#).unwrap();
        assert_eq!(ok.policy.deny, vec![ActionClass::Eval]);
        assert!(serde_json::from_str::<SessionCreateParams>("{}").is_ok());
    }

    #[test]
    fn request_params_default_to_null() {
        let r: Request =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":1,"method":"browser.status"}"#).unwrap();
        assert!(r.params.is_null());
    }

    #[test]
    fn session_create_params_accept_origin_and_still_refuse_unknown_fields() {
        let p: SessionCreateParams = serde_json::from_value(serde_json::json!({
            "name": "x", "url": null, "profile": null,
            "origin": { "via": "relay", "device": "d_abc", "deviceName": "laptop" }
        }))
        .unwrap();
        let o = p.origin.unwrap();
        assert_eq!(
            (o.via, o.device.as_str(), o.device_name.as_str()),
            (OriginVia::Relay, "d_abc", "laptop")
        );
        let none: SessionCreateParams = serde_json::from_value(
            serde_json::json!({ "name": null, "url": null, "profile": null }),
        )
        .unwrap();
        assert_eq!(none.origin, None);
        for bad in [
            serde_json::json!({ "name": null, "url": null, "profile": null, "orign": {} }),
            serde_json::json!({ "name": null, "url": null, "profile": null,
                "origin": { "via": "relay", "device": "d", "deviceName": "x", "admin": true } }),
            serde_json::json!({ "name": null, "url": null, "profile": null,
                "origin": { "via": "server", "device": "d", "deviceName": "x" } }),
        ] {
            assert!(serde_json::from_value::<SessionCreateParams>(bad).is_err());
        }
        // Without an origin the params serialise as before.
        assert!(!serde_json::to_string(&none).unwrap().contains("origin"));
    }

    #[test]
    fn session_info_carries_origin_only_when_set() {
        let mut info = sample_session_info();
        assert!(!serde_json::to_string(&info).unwrap().contains("origin"));
        info.origin = Some(SessionOrigin {
            via: OriginVia::Ssh,
            device: "ssh".into(),
            device_name: String::new(),
        });
        let v = serde_json::to_value(&info).unwrap();
        assert_eq!(v["origin"]["via"], "ssh");
        let back: SessionInfo = serde_json::from_value(v).unwrap();
        assert_eq!(back.origin, info.origin);
    }
}
