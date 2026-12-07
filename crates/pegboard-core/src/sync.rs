//! Pegboard settings sync that only tightens (phase 5 design S7, 6.4): the synced settings'
//! shape, the machine's own `[policy]` table, and the one function that combines them.
//!
//! The effective rules of a machine are `tighten(local, synced)`: field by field the
//! narrower of the two (design 6.4.2). A request for more than the effective rules is
//! refused (`policy_denied`, `data.syncCap`), never narrowed quietly; the two exceptions are
//! the same as the relay caps': `deny` classes are added and `no_localhost` is forced.
//! Sizes on disk, paths, allowed domains and profile names are never synced.
//!
//! `<home>/synced.json` is what the remote side last verified and opened as a device, and
//! `<home>/synced-relay.json` the same as a relay (written 0600 by `pegboard-remote`; a
//! machine may be a device of one account and a relay of another, and each only tightens);
//! this module only reads them. A file that does not read is taken as
//! "synced settings exist but cannot be read": new sessions are refused until it does
//! (design 3a-19).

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

/// The synced settings (design 6.4.1). Unknown fields are refused.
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
    /// The log names settings this machine cannot read (yet): new sessions wait.
    Unreadable,
}

/// The file's form.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase", deny_unknown_fields)]
pub enum SyncedFile {
    None,
    Known { settings: SyncedSettings },
    Unreadable { version: u64 },
}

impl Synced {
    /// Reads both files and keeps the narrower of each field (`merge`). A file that does not
    /// read is `Unreadable`, which wins.
    pub fn load(paths: &Paths) -> Synced {
        Synced::load_from(&synced_path(paths)).merge(Synced::load_from(&synced_relay_path(paths)))
    }

    /// The two together, each field the narrower (design 6.4.2's directions).
    pub fn merge(self, other: Synced) -> Synced {
        match (self, other) {
            (Synced::Unreadable, _) | (_, Synced::Unreadable) => Synced::Unreadable,
            (Synced::None, x) | (x, Synced::None) => x,
            (Synced::Known(a), Synced::Known(b)) => Synced::Known(merge_settings(a, b)),
        }
    }

    pub fn load_from(path: &Path) -> Synced {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Synced::None,
            Err(_) => return Synced::Unreadable,
        };
        match serde_json::from_slice::<SyncedFile>(&bytes) {
            Ok(SyncedFile::None) => Synced::None,
            Ok(SyncedFile::Known { settings }) => match settings.clone().checked() {
                Ok(s) => Synced::Known(s),
                Err(_) => Synced::Unreadable,
            },
            Ok(SyncedFile::Unreadable { .. }) | Err(_) => Synced::Unreadable,
        }
    }

    fn settings(&self) -> Option<&SyncedSettings> {
        match self {
            Synced::Known(s) => Some(s),
            _ => None,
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

/// The rules the synced settings say on their own.
pub fn synced_rules(synced: &Synced) -> Rules {
    match synced {
        Synced::None => Rules::default(),
        Synced::Unreadable => Rules {
            unreadable: true,
            ..Rules::default()
        },
        Synced::Known(s) => Rules {
            deny: sorted(&s.policy.deny),
            never_skip_confirm: sorted(&s.policy.never_skip_confirm),
            force_no_localhost: s.policy.force_no_localhost,
            forbid_private_network: s.policy.forbid_private_network,
            forbid_clipboard: s.policy.forbid_clipboard,
            require_allow_domain: s.policy.require_allow_domain,
            forbid_record_extras: sorted(&s.recording.forbid_record_extras),
            unreadable: false,
        },
    }
}

/// The one tightening (design 6.4.2): each field the narrower of the two.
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
    if let Some(s) = synced.settings() {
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
    synced.settings()?.relays.get(relay)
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
    // What the recorder keeps of an open session was fixed when it started; the copy here
    // keeps `policy()` honest about what the rules allow from now on.
    p.record.retain(|x| !rules.forbid_record_extras.contains(x));
    p
}

#[cfg(test)]
mod tests;
