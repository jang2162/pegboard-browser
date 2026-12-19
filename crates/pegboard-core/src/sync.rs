//! Pegboard settings sync that only tightens (phase 5 design, S7, "설정 동기화"): the synced settings'
//! shape, the machine's own `[policy]` table, and the one function that combines them.
//!
//! The effective rules of a machine are `tighten(local, synced)`: field by field the
//! narrower of the two (phase 5 design, "조이는 방향"). A request for more than the effective rules is
//! refused (`policy_denied`, `data.syncCap`), never narrowed quietly; the two exceptions are
//! the same as the relay caps': `deny` classes are added and `no_localhost` is forced.
//! Sizes on disk, paths, allowed domains and profile names are never synced.
//!
//! `<home>/synced.json` is what the remote side last verified and opened as a device, and
//! `<home>/synced-relay.json` the same as a relay (written 0600 by `pegboard-remote`; a
//! machine may be a device of one account and a relay of another, and each only tightens);
//! this module only reads them. A file that does not read is taken as
//! "synced settings exist but cannot be read": new sessions are refused until it does
//! (phase 5 design, item 3a-19).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pegboard_protocol::{codes, ActionClass, RecordExtra, RpcError, SessionPolicy};
use serde::{Deserialize, Serialize};

use crate::paths::Paths;
use crate::policy::{class_default, is_host, normalized_domains, ClassDefault};
use crate::recording::config::RecordingConfig;

/// The file the remote side writes as a device.
pub const SYNCED_FILE: &str = "synced.json";
/// The file the remote side writes as a relay.
pub const SYNCED_RELAY_FILE: &str = "synced-relay.json";
/// The only allowed domain of an open session that lacks one when the rules require it.
pub const NO_SITE: &str = "no-site.invalid";
/// Most entries in one list (domains, classes, profiles, relays).
pub const MAX_LIST: usize = 500;

pub fn synced_path(paths: &Paths) -> PathBuf {
    paths.home.join(SYNCED_FILE)
}

pub fn synced_relay_path(paths: &Paths) -> PathBuf {
    paths.home.join(SYNCED_RELAY_FILE)
}

/// The policy part, as both the synced settings and the local `[policy]` table say it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SyncPolicy {
    /// Classes every session denies.
    pub deny: Vec<ActionClass>,
    /// Classes `--allow` may not stop asking about (upload, state).
    pub never_skip_confirm: Vec<ActionClass>,
    pub force_no_localhost: bool,
    pub forbid_private_network: bool,
    pub forbid_clipboard: bool,
    pub require_allow_domain: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SyncRecording {
    pub max_age_days: Option<u32>,
    pub screen_off_domains: Vec<String>,
    pub forbid_record_extras: Vec<RecordExtra>,
}

/// What the synced settings say about one relay (`relay.toml`'s caps narrowed further).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SyncCaps {
    pub profiles: Option<Vec<String>>,
    pub deny: Vec<ActionClass>,
    pub max_sessions: Option<u32>,
}

/// The synced settings (phase 5 design, "꼴"). Unknown fields are refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SyncedSettings {
    pub v: u8,
    /// The `settings.set` version it was sealed as.
    pub version: u64,
    #[serde(default)]
    pub policy: SyncPolicy,
    #[serde(default)]
    pub recording: SyncRecording,
    /// By relay member id.
    #[serde(default)]
    pub relays: BTreeMap<String, SyncCaps>,
}

impl SyncedSettings {
    pub fn new(version: u64) -> SyncedSettings {
        SyncedSettings {
            v: 1,
            version,
            policy: SyncPolicy::default(),
            recording: SyncRecording::default(),
            relays: BTreeMap::new(),
        }
    }

    /// Reads opened settings; `version` is the one the log's `settings.set` names (the
    /// plaintext must say the same).
    pub fn parse(bytes: &[u8], version: u64) -> Result<SyncedSettings, String> {
        let s: SyncedSettings =
            serde_json::from_slice(bytes).map_err(|e| format!("synced settings: {e}"))?;
        if s.v != 1 {
            return Err(format!("synced settings: version {} is not known", s.v));
        }
        if s.version != version {
            return Err(format!(
                "synced settings say version {}, the log {version}",
                s.version
            ));
        }
        s.checked()
    }

    /// The checks every way in makes; domains normalised.
    pub fn checked(mut self) -> Result<SyncedSettings, String> {
        let lists = [
            self.policy.deny.len(),
            self.policy.never_skip_confirm.len(),
            self.recording.screen_off_domains.len(),
            self.relays.len(),
        ];
        if lists.iter().any(|n| *n > MAX_LIST) {
            return Err("synced settings: a list is too long".into());
        }
        if self
            .policy
            .never_skip_confirm
            .iter()
            .any(|c| class_default(*c) != ClassDefault::Ask)
        {
            return Err(
                "synced settings: neverSkipConfirm takes only classes that ask (upload, state)"
                    .into(),
            );
        }
        if let Some(d) = self.recording.max_age_days {
            if !(1..=3650).contains(&d) {
                return Err(format!("synced settings: maxAgeDays {d} is not 1 to 3650"));
            }
        }
        if let Some(bad) = self
            .recording
            .screen_off_domains
            .iter()
            .find(|d| !is_host(d))
        {
            return Err(format!(
                "synced settings: {bad:?} is not a host name or IP address"
            ));
        }
        self.recording.screen_off_domains = normalized_domains(&self.recording.screen_off_domains);
        for (id, caps) in &self.relays {
            if id.len() > 100 || caps.profiles.as_ref().is_some_and(|p| p.len() > MAX_LIST) {
                return Err("synced settings: a relay entry is malformed".into());
            }
        }
        Ok(self)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("settings serialise")
    }
}

/// What the machine knows of the synced settings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Synced {
    /// The account has none (or this machine is in no account).
    #[default]
    None,
    Known(SyncedSettings),
    /// The log names settings this machine cannot read (yet): new sessions wait. `last` is
    /// what it read before, which keeps tightening meanwhile (a newer version it cannot
    /// read never loosens what it knew).
    Unreadable {
        last: Option<SyncedSettings>,
    },
}

/// The file's form. `hash` (hex SHA-256 of the blob the settings came from) lets the remote
/// side tell a blob it already opened from another of the same version.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase", deny_unknown_fields)]
pub enum SyncedFile {
    None,
    Known {
        settings: SyncedSettings,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hash: Option<String>,
        /// The log names a newer version this member could not have yet (the server
        /// withholds the blob, or it did not open): shown as a warning once it lasts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        behind: Option<Behind>,
    },
    Unreadable {
        version: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last: Option<SyncedSettings>,
    },
}

/// A newer version the log names, and since when (Unix seconds) it is not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Behind {
    pub version: u64,
    pub since: u64,
}

impl Synced {
    /// Reads both files (`combine`).
    pub fn load(paths: &Paths) -> Synced {
        Synced::combine(
            Synced::load_from(&synced_path(paths)),
            Synced::load_from(&synced_relay_path(paths)),
        )
    }

    /// This machine's settings as a device of one account and as a relay of another: each
    /// field the narrower of the two. Only the device's own settings being unreadable stops
    /// new sessions here: the relay's stop only remote sessions (the relay's caps), so one
    /// account cannot stop all of the machine (security review I-5). What either knows
    /// always tightens.
    pub fn combine(device: Synced, relay: Synced) -> Synced {
        let unreadable = device.is_unreadable();
        let known = match (device.into_tightening(), relay.into_tightening()) {
            (None, x) | (x, None) => x,
            (Some(a), Some(b)) => Some(merge_settings(a, b)),
        };
        match (unreadable, known) {
            (true, last) => Synced::Unreadable { last },
            (false, None) => Synced::None,
            (false, Some(s)) => Synced::Known(s),
        }
    }

    /// `self`, but marked unreadable (keeping what it knew as `last`).
    pub fn unreadable(self) -> Synced {
        Synced::Unreadable {
            last: self.into_tightening(),
        }
    }

    pub fn is_unreadable(&self) -> bool {
        matches!(self, Synced::Unreadable { .. })
    }

    pub fn load_from(path: &Path) -> Synced {
        Synced::from_read(std::fs::read(path).map_err(|e| e.kind()))
    }

    /// A file's form from what reading it gave. A file that is not there is `None`; one that
    /// does not read is `Unreadable` with nothing known from it.
    pub fn from_read(read: Result<Vec<u8>, std::io::ErrorKind>) -> Synced {
        let bytes = match read {
            Ok(b) => b,
            Err(std::io::ErrorKind::NotFound) => return Synced::None,
            Err(_) => return Synced::Unreadable { last: None },
        };
        match serde_json::from_slice::<SyncedFile>(&bytes) {
            Ok(SyncedFile::None) => Synced::None,
            Ok(SyncedFile::Known { settings, .. }) => match settings.checked() {
                Ok(s) => Synced::Known(s),
                Err(_) => Synced::Unreadable { last: None },
            },
            Ok(SyncedFile::Unreadable { last, .. }) => Synced::Unreadable {
                last: last.and_then(|s| s.checked().ok()),
            },
            Err(_) => Synced::Unreadable { last: None },
        }
    }

    /// The settings that tighten: the known ones, or the last known while unreadable.
    pub fn tightening(&self) -> Option<&SyncedSettings> {
        match self {
            Synced::Known(s) => Some(s),
            Synced::Unreadable { last } => last.as_ref(),
            Synced::None => None,
        }
    }

    fn into_tightening(self) -> Option<SyncedSettings> {
        match self {
            Synced::Known(s) => Some(s),
            Synced::Unreadable { last } => last,
            Synced::None => None,
        }
    }
}

fn merge_settings(a: SyncedSettings, b: SyncedSettings) -> SyncedSettings {
    let mut relays = a.relays.clone();
    for (id, cb) in b.relays {
        let merged = match relays.remove(&id) {
            None => cb,
            Some(ca) => SyncCaps {
                profiles: match (ca.profiles, cb.profiles) {
                    (None, x) | (x, None) => x,
                    (Some(x), Some(y)) => Some(x.into_iter().filter(|p| y.contains(p)).collect()),
                },
                deny: union(&ca.deny, &cb.deny),
                max_sessions: match (ca.max_sessions, cb.max_sessions) {
                    (None, x) | (x, None) => x,
                    (Some(x), Some(y)) => Some(x.min(y)),
                },
            },
        };
        relays.insert(id, merged);
    }
    let mut domains = a.recording.screen_off_domains.clone();
    domains.extend(b.recording.screen_off_domains);
    SyncedSettings {
        v: 1,
        version: a.version.max(b.version),
        policy: SyncPolicy {
            deny: union(&a.policy.deny, &b.policy.deny),
            never_skip_confirm: union(&a.policy.never_skip_confirm, &b.policy.never_skip_confirm),
            force_no_localhost: a.policy.force_no_localhost || b.policy.force_no_localhost,
            forbid_private_network: a.policy.forbid_private_network
                || b.policy.forbid_private_network,
            forbid_clipboard: a.policy.forbid_clipboard || b.policy.forbid_clipboard,
            require_allow_domain: a.policy.require_allow_domain || b.policy.require_allow_domain,
        },
        recording: SyncRecording {
            max_age_days: match (a.recording.max_age_days, b.recording.max_age_days) {
                (None, x) | (x, None) => x,
                (Some(x), Some(y)) => Some(x.min(y)),
            },
            screen_off_domains: normalized_domains(&domains),
            forbid_record_extras: union(
                &a.recording.forbid_record_extras,
                &b.recording.forbid_record_extras,
            ),
        },
        relays,
    }
}

/// The machine's own `[policy]` table of `config.toml` (the same fields, snake case).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalPolicy {
    pub deny: Vec<ActionClass>,
    pub never_skip_confirm: Vec<ActionClass>,
    pub force_no_localhost: bool,
    pub forbid_private_network: bool,
    pub forbid_clipboard: bool,
    pub require_allow_domain: bool,
    pub forbid_record_extras: Vec<RecordExtra>,
}

#[derive(Deserialize)]
struct ConfigFile {
    #[serde(default)]
    policy: LocalPolicy,
}

impl LocalPolicy {
    /// `[policy]` of `paths.config`; a missing file or table is the defaults (no extra
    /// rule); a wrong one is an error naming the file.
    pub fn load(paths: &Paths) -> Result<LocalPolicy, String> {
        let file = paths.config.display();
        match std::fs::read_to_string(&paths.config) {
            Ok(text) => LocalPolicy::parse(&text).map_err(|e| format!("{file}: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(LocalPolicy::default()),
            Err(e) => Err(format!("{file}: {e}")),
        }
    }

    pub fn parse(text: &str) -> Result<LocalPolicy, String> {
        let f: ConfigFile = toml::from_str(text).map_err(|e| e.message().to_string())?;
        let p = f.policy;
        if p.never_skip_confirm
            .iter()
            .any(|c| class_default(*c) != ClassDefault::Ask)
        {
            return Err(
                "[policy] never_skip_confirm takes only classes that ask (upload, state)".into(),
            );
        }
        Ok(p)
    }

    pub fn rules(&self) -> Rules {
        Rules {
            deny: sorted(&self.deny),
            never_skip_confirm: sorted(&self.never_skip_confirm),
            force_no_localhost: self.force_no_localhost,
            forbid_private_network: self.forbid_private_network,
            forbid_clipboard: self.forbid_clipboard,
            require_allow_domain: self.require_allow_domain,
            forbid_record_extras: sorted(&self.forbid_record_extras),
            unreadable: false,
        }
    }
}

fn sorted<T: PartialEq + Copy>(v: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for x in v {
        if !out.contains(x) {
            out.push(*x);
        }
    }
    out
}

fn union<T: PartialEq + Copy>(a: &[T], b: &[T]) -> Vec<T> {
    let mut v = a.to_vec();
    v.extend_from_slice(b);
    sorted(&v)
}

/// The session rules in force on a machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    pub deny: Vec<ActionClass>,
    pub never_skip_confirm: Vec<ActionClass>,
    pub force_no_localhost: bool,
    pub forbid_private_network: bool,
    pub forbid_clipboard: bool,
    pub require_allow_domain: bool,
    pub forbid_record_extras: Vec<RecordExtra>,
    /// Synced settings exist that this machine cannot read: no new session.
    pub unreadable: bool,
}

impl Rules {
    /// Whether `self` allows nothing `other` does not (field by field).
    pub fn at_least_as_strict_as(&self, other: &Rules) -> bool {
        other.deny.iter().all(|c| self.deny.contains(c))
            && other
                .never_skip_confirm
                .iter()
                .all(|c| self.never_skip_confirm.contains(c))
            && (self.force_no_localhost || !other.force_no_localhost)
            && (self.forbid_private_network || !other.forbid_private_network)
            && (self.forbid_clipboard || !other.forbid_clipboard)
            && (self.require_allow_domain || !other.require_allow_domain)
            && other
                .forbid_record_extras
                .iter()
                .all(|c| self.forbid_record_extras.contains(c))
            && (self.unreadable || !other.unreadable)
    }
}

/// The rules the synced settings say on their own (while unreadable: the last known ones,
/// and no new session).
pub fn synced_rules(synced: &Synced) -> Rules {
    let mut r = match synced.tightening() {
        None => Rules::default(),
        Some(s) => Rules {
            deny: sorted(&s.policy.deny),
            never_skip_confirm: sorted(&s.policy.never_skip_confirm),
            force_no_localhost: s.policy.force_no_localhost,
            forbid_private_network: s.policy.forbid_private_network,
            forbid_clipboard: s.policy.forbid_clipboard,
            require_allow_domain: s.policy.require_allow_domain,
            forbid_record_extras: sorted(&s.recording.forbid_record_extras),
            unreadable: false,
        },
    };
    r.unreadable = synced.is_unreadable();
    r
}

/// The one tightening (phase 5 design, "조이는 방향"): each field the narrower of the two.
pub fn tighten(local: &Rules, synced: &Rules) -> Rules {
    Rules {
        deny: union(&local.deny, &synced.deny),
        never_skip_confirm: union(&local.never_skip_confirm, &synced.never_skip_confirm),
        force_no_localhost: local.force_no_localhost || synced.force_no_localhost,
        forbid_private_network: local.forbid_private_network || synced.forbid_private_network,
        forbid_clipboard: local.forbid_clipboard || synced.forbid_clipboard,
        require_allow_domain: local.require_allow_domain || synced.require_allow_domain,
        forbid_record_extras: union(&local.forbid_record_extras, &synced.forbid_record_extras),
        unreadable: local.unreadable || synced.unreadable,
    }
}

/// The recording settings in force: the local file's, with the shorter age and both
/// screen-off lists. Disk sizes stay the machine's own.
pub fn tighten_recording(local: &RecordingConfig, synced: &Synced) -> RecordingConfig {
    let mut out = local.clone();
    if let Some(s) = synced.tightening() {
        if let Some(d) = s.recording.max_age_days {
            out.max_age_days = out.max_age_days.min(d);
        }
        let mut domains = out.screen_off_domains.clone();
        domains.extend(s.recording.screen_off_domains.iter().cloned());
        out.screen_off_domains = normalized_domains(&domains);
    }
    out
}

/// The synced caps for one relay, if the settings name it.
pub fn caps_for<'a>(synced: &'a Synced, relay: &str) -> Option<&'a SyncCaps> {
    synced.tightening()?.relays.get(relay)
}

fn sync_denied(cap: &str, message: &str) -> RpcError {
    RpcError {
        code: codes::POLICY_DENIED.into(),
        message: format!("this machine's settings do not allow {message}"),
        data: Some(serde_json::json!({ "syncCap": cap })),
    }
}

/// Checks a new session's policy against the rules: refused when it asks for more; `deny`
/// classes added and `no_localhost` forced quietly.
pub fn check_session(rules: &Rules, policy: &SessionPolicy) -> Result<SessionPolicy, RpcError> {
    if rules.unreadable {
        return Err(sync_denied(
            "unreadable",
            "a new session until the account's synced settings can be read here",
        ));
    }
    for class in &policy.allow {
        if *class == ActionClass::Clipboard && rules.forbid_clipboard {
            return Err(sync_denied("forbidClipboard", "--allow clipboard"));
        }
        if rules.never_skip_confirm.contains(class) {
            return Err(sync_denied(
                "neverSkipConfirm",
                &format!("--allow {}", class.as_str()),
            ));
        }
        if rules.deny.contains(class) {
            return Err(sync_denied("deny", &format!("--allow {}", class.as_str())));
        }
    }
    if policy.allow_private_network && rules.forbid_private_network {
        return Err(sync_denied(
            "forbidPrivateNetwork",
            "--allow-private-network",
        ));
    }
    if rules.require_allow_domain && policy.allow_domains.is_empty() {
        return Err(sync_denied(
            "requireAllowDomain",
            "a session without --allow-domain",
        ));
    }
    if let Some(x) = policy
        .record
        .iter()
        .find(|x| rules.forbid_record_extras.contains(x))
    {
        return Err(sync_denied(
            "forbidRecordExtras",
            &format!("--record {}", record_name(*x)),
        ));
    }
    Ok(tighten_open(policy, rules))
}

fn record_name(x: RecordExtra) -> &'static str {
    match x {
        RecordExtra::Network => "network",
        RecordExtra::Console => "console",
    }
}

/// The policy an open session is judged by once the rules tightened: `deny` classes added,
/// `--allow` dropped for the classes that may not skip asking (and clipboard when it is
/// forbidden), localhost and private addresses closed when the rules say so. What a session
/// was created with never widens.
pub fn tighten_open(policy: &SessionPolicy, rules: &Rules) -> SessionPolicy {
    let mut p = policy.clone();
    for class in &rules.deny {
        if class_default(*class) != ClassDefault::Deny && !p.deny.contains(class) {
            p.deny.push(*class);
        }
    }
    p.allow.retain(|c| {
        !rules.never_skip_confirm.contains(c)
            && !rules.deny.contains(c)
            && !(*c == ActionClass::Clipboard && rules.forbid_clipboard)
    });
    if rules.force_no_localhost {
        p.no_localhost = true;
    }
    if rules.forbid_private_network {
        p.allow_private_network = false;
    }
    // A session without `--allow-domain` once the rules require one: no site at all until
    // it closes (the daemon closes it; review m-2). The name is reserved and never resolves.
    if rules.require_allow_domain && p.allow_domains.is_empty() {
        p.allow_domains = vec![NO_SITE.to_string()];
    }
    // What the recorder keeps of an open session was fixed when it started; the copy here
    // keeps `policy()` honest about what the rules allow from now on.
    p.record.retain(|x| !rules.forbid_record_extras.contains(x));
    p
}

/// A file's bytes (or none), to notice any change (the files are small: `config.toml` and
/// the synced files, 64 KiB or less).
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp(Result<Vec<u8>, std::io::ErrorKind>);

impl FileStamp {
    fn of(path: &Path) -> FileStamp {
        FileStamp(std::fs::read(path).map_err(|e| e.kind()))
    }
}

/// What the daemon last read of the machine's rules (`config.toml`'s `[policy]` and
/// `[recording]`, the synced files), so that a file that stops reading keeps what it said:
/// a broken `config.toml` keeps the last `[policy]` that read, and new synced settings
/// still tighten it (security review I1); each synced file that stops reading keeps
/// tightening with what was known from it (C1, I-1).
#[derive(Default)]
pub struct RulesReader {
    seen: Option<(FileStamp, FileStamp, FileStamp)>,
    local: Option<LocalPolicy>,
    local_recording: Option<RecordingConfig>,
    device: Synced,
    relay: Synced,
    /// The strictest synced settings seen while sessions were open (their recording part
    /// tightens what is recorded): loosening waits until none is open (review m-1).
    open_synced: Option<SyncedSettings>,
    /// A loosening of the synced recording settings waits for the open sessions to end.
    pub loosening_waits: bool,
}

/// A synced file read again: when it does not read at all, what was known from it before.
fn keep_known(now: Synced, before: &mut Synced) -> Synced {
    let now = match now {
        Synced::Unreadable { last: None } => std::mem::take(before).unreadable(),
        x => x,
    };
    *before = now.clone();
    now
}

impl RulesReader {
    /// The rules and recording settings to put in force, or `None` when no file changed
    /// (and not `force`, and no `saved` recording settings). `saved`: recording settings
    /// just saved (instead of the file's); `in_force`: those in force now (the base when
    /// `[recording]` never read).
    /// `sessions_open`: whether any session is open now.
    pub fn read(
        &mut self,
        paths: &Paths,
        saved: Option<RecordingConfig>,
        in_force: &RecordingConfig,
        force: bool,
        sessions_open: bool,
    ) -> Option<(Rules, RecordingConfig)> {
        let stamps = (
            FileStamp::of(&paths.config),
            FileStamp::of(&synced_path(paths)),
            FileStamp::of(&synced_relay_path(paths)),
        );
        if !force && saved.is_none() && self.seen.as_ref() == Some(&stamps) {
            return None;
        }
        let device = keep_known(Synced::from_read(stamps.1 .0.clone()), &mut self.device);
        let relay = keep_known(Synced::from_read(stamps.2 .0.clone()), &mut self.relay);
        let synced = Synced::combine(device, relay);
        let file = paths.config.display();
        // The bytes just read, once (review m-3).
        let text = match &stamps.0 .0 {
            Ok(b) => Ok(Some(String::from_utf8_lossy(b).into_owned())),
            Err(std::io::ErrorKind::NotFound) => Ok(None),
            Err(e) => Err(format!("{file}: {e}")),
        };
        let local = match &text {
            Ok(Some(t)) => LocalPolicy::parse(t).map_err(|e| format!("{file}: {e}")),
            Ok(None) => Ok(LocalPolicy::default()),
            Err(e) => Err(e.clone()),
        };
        match local {
            Ok(local) => self.local = Some(local),
            Err(e) => eprintln!("pegboard: {e}; the last [policy] that read stays"),
        }
        let rules = match &self.local {
            Some(local) => tighten(&local.rules(), &synced_rules(&synced)),
            // Never read: no new session until it does.
            None => Rules {
                unreadable: true,
                ..synced_rules(&synced)
            },
        };
        let recording = match (saved, &text) {
            (Some(r), _) => Ok(r),
            (None, Ok(Some(t))) => RecordingConfig::parse(t).map_err(|e| format!("{file}: {e}")),
            (None, Ok(None)) => Ok(RecordingConfig::default()),
            (None, Err(e)) => Err(e.clone()),
        };
        match recording {
            Ok(r) => self.local_recording = Some(r),
            Err(e) => eprintln!("pegboard: {e}; the last recording settings that read stay"),
        }
        self.seen = Some(stamps);
        let now = synced.tightening().cloned();
        let recorded = match (sessions_open, self.open_synced.take(), now.clone()) {
            (true, Some(a), Some(b)) => Some(merge_settings(a, b)),
            (true, Some(a), None) => Some(a),
            (_, _, x) => x,
        };
        self.loosening_waits = recorded != now;
        self.open_synced = recorded.clone();
        let local = self.local_recording.as_ref().unwrap_or(in_force);
        let recording = match recorded {
            Some(s) => tighten_recording(local, &Synced::Known(s)),
            None => local.clone(),
        };
        Some((rules, recording))
    }
}

#[cfg(test)]
mod tests;
