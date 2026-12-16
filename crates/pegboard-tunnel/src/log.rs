//! The account log (design 6.3, K3): a hash chain of signed entries that decides who is a
//! member and who may use which relay. The server keeps it but cannot write it: every entry
//! is signed by a device that was alive at that point, and every member replays the whole
//! log from the root key it pinned.
//!
//! Entries are kept as the exact bytes that were signed; nothing here re-serialises them to
//! verify a signature or a hash.

use crate::id::{AccountId, Kind, MemberId};
use crate::keys::{verify, MemberKeys, PublicKeys};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use time::OffsetDateTime;

/// The purpose every log signature is bound to.
pub const LOG_PURPOSE: &str = "pegboard-log-v1";
/// An entry's largest size in bytes.
pub const MAX_ENTRY: usize = 4096;
/// The most entries a log may have.
pub const MAX_ENTRIES: usize = 10_000;
/// A name's length in characters.
pub const MAX_NAME: usize = 40;
const MAX_REASON: usize = 200;
const MAX_OS: usize = 40;

/// A permission a device holds on a relay (design K4, phase 5 design S4). A member on an
/// older version does not know phase 5's levels and fails closed on an entry that names one
/// (phase 5 design S3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Level {
    #[serde(rename = "use")]
    Use,
    #[serde(rename = "manage")]
    Manage,
    #[serde(rename = "recording.read")]
    RecordingRead,
    #[serde(rename = "screen.view")]
    ScreenView,
    #[serde(rename = "screen.input")]
    ScreenInput,
    #[serde(rename = "confirm")]
    Confirm,
    #[serde(rename = "credential.provide")]
    CredentialProvide,
}

impl Level {
    pub const ALL: [Level; 7] = [
        Level::Use,
        Level::Manage,
        Level::RecordingRead,
        Level::ScreenView,
        Level::ScreenInput,
        Level::Confirm,
        Level::CredentialProvide,
    ];

    pub fn parse(s: &str) -> Result<Level, LogError> {
        Level::ALL
            .into_iter()
            .find(|l| l.as_str() == s)
            .ok_or_else(|| LogError::Malformed("unknown level".into()))
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Level::Use => "use",
            Level::Manage => "manage",
            Level::RecordingRead => "recording.read",
            Level::ScreenView => "screen.view",
            Level::ScreenInput => "screen.input",
            Level::Confirm => "confirm",
            Level::CredentialProvide => "credential.provide",
        }
    }

    /// Levels only phase 5 knows: a device signs an entry naming one only when every member
    /// runs phase 5 (design S3).
    pub fn is_phase5(self) -> bool {
        !matches!(self, Level::Use | Level::Manage)
    }
}

/// What the device that signs `relay.add` gets on that relay by the entry itself: the
/// phase 4 rule, unchanged, so that an old `relay.add` read again by phase 5 code gives
/// nothing new (review of task 2, I1).
pub const RELAY_ADD_LEVELS: [Level; 2] = [Level::Use, Level::Manage];

/// The levels a phase 5 client grants the approver right after `relay.add`, as its own
/// `grant` entry behind the version gate (phase 5 design S4). Screen input and providing
/// credentials are always granted on their own.
pub const PHASE5_RELAY_DEFAULTS: [Level; 3] =
    [Level::RecordingRead, Level::ScreenView, Level::Confirm];

/// The most alive members an account may have: a `key.epoch` wrapping all of them must fit
/// in one entry ([`MAX_ENTRY`]).
pub const MAX_MEMBERS: usize = 20;

/// The most bytes of a sealed settings blob (phase 5 design S5).
pub const MAX_SETTINGS: u32 = 64 * 1024;

/// An account key wrapped for one member (phase 5 design S6): the HPKE encapsulated key and
/// the sealed 32-byte key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wrap {
    pub member: MemberId,
    #[serde(with = "crate::keys::b64_32")]
    pub enc: [u8; 32],
    #[serde(with = "b64_vec")]
    pub ct: Vec<u8>,
}

/// The length of a wrapped key's ciphertext: 32 key bytes and a 16-byte tag.
pub const WRAP_CT: usize = 48;

/// What a `settings.set` entry binds: the blob the server keeps (phase 5 design S5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsRef {
    pub epoch: u32,
    pub version: u64,
    #[serde(with = "crate::keys::b64_32")]
    pub hash: [u8; 32],
    pub size: u32,
}

/// A member as an entry introduces it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewMember {
    pub id: MemberId,
    pub kind: Kind,
    pub name: String,
    pub os: String,
    #[serde(with = "crate::keys::b64_32")]
    pub ed25519: [u8; 32],
    #[serde(with = "crate::keys::b64_32")]
    pub x25519: [u8; 32],
}

impl NewMember {
    pub fn new(kind: Kind, name: &str, os: &str, keys: PublicKeys) -> NewMember {
        NewMember {
            id: MemberId::of(kind, &keys.ed25519),
            kind,
            name: name.to_owned(),
            os: os.to_owned(),
            ed25519: keys.ed25519,
            x25519: keys.x25519,
        }
    }

    pub fn keys(&self) -> PublicKeys {
        PublicKeys {
            ed25519: self.ed25519,
            x25519: self.x25519,
        }
    }
}

/// What an entry does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Root {
        member: NewMember,
    },
    DeviceAdd {
        member: NewMember,
    },
    RelayAdd {
        member: NewMember,
    },
    Grant {
        relay: MemberId,
        device: MemberId,
        levels: Vec<Level>,
    },
    Ungrant {
        relay: MemberId,
        device: MemberId,
        levels: Vec<Level>,
    },
    Remove {
        id: MemberId,
        reason: String,
    },
    Rename {
        id: MemberId,
        name: String,
    },
    /// A new account key epoch, wrapped for every alive member (phase 5 design S6).
    KeyEpoch {
        epoch: u32,
        wraps: Vec<Wrap>,
    },
    /// The current epoch's key, wrapped for one member that has none yet.
    KeyWrap {
        epoch: u32,
        wrap: Wrap,
    },
    /// The synced settings now in force: the sealed blob's hash (phase 5 design S5).
    SettingsSet {
        settings: SettingsRef,
    },
}

impl Op {
    pub fn name(&self) -> &'static str {
        match self {
            Op::Root { .. } => "root",
            Op::DeviceAdd { .. } => "device.add",
            Op::RelayAdd { .. } => "relay.add",
            Op::Grant { .. } => "grant",
            Op::Ungrant { .. } => "ungrant",
            Op::Remove { .. } => "remove",
            Op::Rename { .. } => "rename",
            Op::KeyEpoch { .. } => "key.epoch",
            Op::KeyWrap { .. } => "key.wrap",
            Op::SettingsSet { .. } => "settings.set",
        }
    }

    /// Whether only phase 5 members know this op or a level it names (design S3).
    pub fn is_phase5(&self) -> bool {
        match self {
            Op::KeyEpoch { .. } | Op::KeyWrap { .. } | Op::SettingsSet { .. } => true,
            Op::Grant { levels, .. } | Op::Ungrant { levels, .. } => {
                levels.iter().any(|l| l.is_phase5())
            }
            _ => false,
        }
    }
}

/// An entry's JSON as it is written and read. Every op's fields are optional here; `Entry`
/// checks that each op has exactly its own.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    v: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account: Option<AccountId>,
    seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prev: Option<String>,
    ts: String,
    by: MemberId,
    op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    member: Option<NewMember>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    relay: Option<MemberId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device: Option<MemberId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    levels: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<MemberId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    epoch: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wraps: Option<Vec<Wrap>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wrap: Option<Wrap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settings: Option<SettingsRef>,
}

/// A parsed entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub account: Option<AccountId>,
    pub seq: u64,
    pub prev: Option<[u8; 32]>,
    pub ts: OffsetDateTime,
    pub by: MemberId,
    pub op: Op,
}

fn malformed(s: &str) -> LogError {
    LogError::Malformed(s.to_owned())
}

impl Entry {
    /// Parses an entry's bytes strictly: unknown fields, missing or extra op fields, unknown
    /// ops and levels are errors.
    pub fn parse(bytes: &[u8]) -> Result<Entry, LogError> {
        if bytes.len() > MAX_ENTRY {
            return Err(LogError::TooBig);
        }
        let b: Body = serde_json::from_slice(bytes).map_err(|_| malformed("not an entry"))?;
        if b.v != 1 {
            return Err(malformed("unknown entry version"));
        }
        let ts = OffsetDateTime::parse(&b.ts, &time::format_description::well_known::Rfc3339)
            .map_err(|_| malformed("bad timestamp"))?;
        let prev = match &b.prev {
            None => None,
            Some(p) => Some(crate::unb64::<32>(p).ok_or_else(|| malformed("bad prev"))?),
        };
        let levels = |l: Option<Vec<String>>| -> Result<Vec<Level>, LogError> {
            let l = l.ok_or_else(|| malformed("missing levels"))?;
            if l.is_empty() || l.len() > 8 {
                return Err(malformed("bad levels"));
            }
            let mut out: Vec<Level> = l
                .iter()
                .map(|s| Level::parse(s))
                .collect::<Result<_, _>>()?;
            out.sort();
            out.dedup();
            Ok(out)
        };
        // Which optional fields each op carries: (member, relay+device+levels, id, reason, name,
        // epoch, wraps, wrap, settings).
        let has = (
            b.member.is_some(),
            b.relay.is_some() || b.device.is_some() || b.levels.is_some(),
            b.id.is_some(),
            b.reason.is_some(),
            b.name.is_some(),
            (b.epoch.is_some(), b.wraps.is_some(), b.wrap.is_some()),
            b.settings.is_some(),
        );
        const NO: (bool, bool, bool) = (false, false, false);
        let want = match b.op.as_str() {
            "root" | "device.add" | "relay.add" => (true, false, false, false, false, NO, false),
            "grant" | "ungrant" => (false, true, false, false, false, NO, false),
            "remove" => (false, false, true, true, false, NO, false),
            "rename" => (false, false, true, false, true, NO, false),
            "key.epoch" => (
                false,
                false,
                false,
                false,
                false,
                (true, true, false),
                false,
            ),
            "key.wrap" => (
                false,
                false,
                false,
                false,
                false,
                (true, false, true),
                false,
            ),
            "settings.set" => (false, false, false, false, false, NO, true),
            _ => return Err(malformed("unknown op")),
        };
        if has != want {
            return Err(malformed("fields do not match the op"));
        }
        let op = match b.op.as_str() {
            "root" => Op::Root {
                member: b.member.unwrap(),
            },
            "device.add" => Op::DeviceAdd {
                member: b.member.unwrap(),
            },
            "relay.add" => Op::RelayAdd {
                member: b.member.unwrap(),
            },
            "grant" | "ungrant" => {
                let relay = b.relay.ok_or_else(|| malformed("missing relay"))?;
                let device = b.device.ok_or_else(|| malformed("missing device"))?;
                let levels = levels(b.levels)?;
                if b.op == "grant" {
                    Op::Grant {
                        relay,
                        device,
                        levels,
                    }
                } else {
                    Op::Ungrant {
                        relay,
                        device,
                        levels,
                    }
                }
            }
            "remove" => Op::Remove {
                id: b.id.unwrap(),
                reason: b.reason.unwrap(),
            },
            "key.epoch" => Op::KeyEpoch {
                epoch: b.epoch.unwrap(),
                wraps: b.wraps.unwrap(),
            },
            "key.wrap" => Op::KeyWrap {
                epoch: b.epoch.unwrap(),
                wrap: b.wrap.unwrap(),
            },
            "settings.set" => Op::SettingsSet {
                settings: b.settings.unwrap(),
            },
            _ => Op::Rename {
                id: b.id.unwrap(),
                name: b.name.unwrap(),
            },
        };
        Ok(Entry {
            account: b.account,
            seq: b.seq,
            prev,
            ts,
            by: b.by,
            op,
        })
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut b = Body {
            v: 1,
            account: self.account.clone(),
            seq: self.seq,
            prev: self.prev.map(|p| crate::b64(&p)),
            ts: self
                .ts
                .format(&time::format_description::well_known::Rfc3339)
                .expect("a timestamp formats"),
            by: self.by.clone(),
            op: self.op.name().to_owned(),
            member: None,
            relay: None,
            device: None,
            levels: None,
            id: None,
            reason: None,
            name: None,
            epoch: None,
            wraps: None,
            wrap: None,
            settings: None,
        };
        match &self.op {
            Op::Root { member } | Op::DeviceAdd { member } | Op::RelayAdd { member } => {
                b.member = Some(member.clone())
            }
            Op::Grant {
                relay,
                device,
                levels,
            }
            | Op::Ungrant {
                relay,
                device,
                levels,
            } => {
                b.relay = Some(relay.clone());
                b.device = Some(device.clone());
                b.levels = Some(levels.iter().map(|l| l.as_str().to_owned()).collect());
            }
            Op::Remove { id, reason } => {
                b.id = Some(id.clone());
                b.reason = Some(reason.clone());
            }
            Op::Rename { id, name } => {
                b.id = Some(id.clone());
                b.name = Some(name.clone());
            }
            Op::KeyEpoch { epoch, wraps } => {
                b.epoch = Some(*epoch);
                b.wraps = Some(wraps.clone());
            }
            Op::KeyWrap { epoch, wrap } => {
                b.epoch = Some(*epoch);
                b.wrap = Some(wrap.clone());
            }
            Op::SettingsSet { settings } => b.settings = Some(*settings),
        }
        serde_json::to_vec(&b).expect("an entry serialises")
    }
}

/// An entry as it is kept and sent: the signed bytes and the signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedEntry {
    #[serde(with = "b64_vec")]
    pub entry: Vec<u8>,
    #[serde(with = "crate::keys::b64_64")]
    pub sig: [u8; 64],
}

impl SignedEntry {
    /// The hash the next entry's `prev` names.
    pub fn hash(&self) -> [u8; 32] {
        crate::sha256(&self.entry)
    }
}

mod b64_vec {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::b64(v))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        if s.len() > super::MAX_ENTRY * 2 {
            return Err(serde::de::Error::custom("entry too big"));
        }
        crate::unb64_vec(&s).ok_or_else(|| serde::de::Error::custom("not base64url"))
    }
}

/// The last entry of a log: its sequence number and hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Head {
    pub seq: u64,
    #[serde(with = "crate::keys::b64_32")]
    pub hash: [u8; 32],
}

/// A member as the log has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: MemberId,
    pub kind: Kind,
    pub name: String,
    pub os: String,
    pub keys: PublicKeys,
    pub alive: bool,
    /// Who added it (`None` for the root).
    pub added_by: Option<MemberId>,
    pub added_seq: u64,
}

/// What a log says once it has been verified.
#[derive(Clone, Debug)]
pub struct State {
    pub account: AccountId,
    pub head: Head,
    root: [u8; 32],
    members: BTreeMap<MemberId, Member>,
    grants: BTreeMap<(MemberId, MemberId), BTreeSet<Level>>,
    len: usize,
    /// The current account key epoch (0: none yet) and its wraps by member.
    epoch: u32,
    wraps: BTreeMap<MemberId, Wrap>,
    /// Every wrap the log ever gave, by epoch (a member reads an older epoch's settings
    /// with it; review of task 3, I1).
    history: BTreeMap<u32, BTreeMap<MemberId, Wrap>>,
    /// A member that held the current epoch's key was removed since: no `settings.set` until
    /// a new epoch (phase 5 design S6).
    epoch_stale: bool,
    settings: Option<SettingsRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LogError {
    #[error("the account log is malformed: {0}")]
    Malformed(String),
    #[error("an account log entry is too big")]
    TooBig,
    #[error("the account log is too long")]
    TooLong,
    #[error("the account log is empty")]
    Empty,
    #[error("entry {seq}: bad signature")]
    BadSignature { seq: u64 },
    #[error("the account log does not start from the pinned root key")]
    WrongRoot,
    #[error("entry {got}: expected sequence number {expected}")]
    Seq { expected: u64, got: u64 },
    #[error("entry {seq}: it does not follow the entry before it")]
    Prev { seq: u64 },
    #[error("entry {seq}: another account")]
    Account { seq: u64 },
    #[error("entry {seq}: not allowed: {why}")]
    NotAllowed { seq: u64, why: String },
    #[error("the server's account log forks from the one this member verified (entry {seq})")]
    Fork { seq: u64 },
    #[error(
        "the server's account log is older than the one this member verified ({got} < {known})"
    )]
    Rollback { known: u64, got: u64 },
}

fn not_allowed(seq: u64, why: &str) -> LogError {
    LogError::NotAllowed {
        seq,
        why: why.to_owned(),
    }
}

/// Whether `c` is a control, format, bidirectional or separator character.
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
            | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
            | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{0600}'..='\u{0605}' | '\u{06DD}'
            | '\u{070F}' | '\u{08E2}' | '\u{110BD}' | '\u{110CD}' | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}')
}

/// A member name: 1 to 40 characters, no hidden characters, no surrounding spaces, and not
/// something `--browser` reads otherwise (`local`, an ID, a URL, a list or a handle).
pub fn check_name(name: &str) -> Result<(), String> {
    let n = name.chars().count();
    if n == 0 || n > MAX_NAME {
        return Err(format!("a name has 1 to {MAX_NAME} characters"));
    }
    if name.chars().any(is_hidden) {
        return Err("a name has no control, format or direction characters".into());
    }
    if name.trim() != name {
        return Err("a name does not start or end with a space".into());
    }
    if name.eq_ignore_ascii_case("local")
        || MemberId::parse(name).is_some()
        || name.contains([',', '@', '/', ':'])
    {
        return Err("a name is not \"local\", an ID, and has no , @ / or :".into());
    }
    Ok(())
}

fn check_text(s: &str, max: usize) -> bool {
    !s.chars().any(is_hidden) && s.chars().count() <= max
}

impl State {
    /// A state that knows nobody (no member, no account log yet): everything it is asked
    /// says no. A relay holds it until its first verified log.
    pub fn nobody() -> State {
        State {
            account: AccountId::of_root(&[0; 32]),
            head: Head {
                seq: 0,
                hash: [0; 32],
            },
            root: [0; 32],
            members: BTreeMap::new(),
            grants: BTreeMap::new(),
            len: 0,
            epoch: 0,
            wraps: BTreeMap::new(),
            history: BTreeMap::new(),
            epoch_stale: false,
            settings: None,
        }
    }

    /// The current account key epoch (0 before the first `key.epoch`).
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// The current epoch's key wrapped for `member`, if it has one.
    pub fn wrap_for(&self, member: &MemberId) -> Option<&Wrap> {
        self.wraps.get(member)
    }

    /// The wrap of `epoch`'s key the log gave `member`, if any (also for past epochs).
    pub fn wrap_at(&self, epoch: u32, member: &MemberId) -> Option<&Wrap> {
        self.history.get(&epoch)?.get(member)
    }

    /// Whether a member removed since the current epoch began held its key.
    pub fn epoch_stale(&self) -> bool {
        self.epoch_stale
    }

    /// The synced settings now in force (the last `settings.set`).
    pub fn settings(&self) -> Option<&SettingsRef> {
        self.settings.as_ref()
    }

    /// The alive members (devices and relays) that have no wrap of the current epoch.
    pub fn unwrapped_members(&self) -> Vec<MemberId> {
        self.members
            .values()
            .filter(|m| m.alive && !self.wraps.contains_key(&m.id))
            .map(|m| m.id.clone())
            .collect()
    }

    pub fn member(&self, id: &MemberId) -> Option<&Member> {
        self.members.get(id)
    }

    pub fn alive(&self, id: &MemberId) -> bool {
        self.members.get(id).is_some_and(|m| m.alive)
    }

    /// The levels `device` holds on `relay` (none when either is gone).
    pub fn levels(&self, relay: &MemberId, device: &MemberId) -> Vec<Level> {
        if !self.alive(relay) || !self.alive(device) {
            return Vec::new();
        }
        self.grants
            .get(&(relay.clone(), device.clone()))
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default()
    }

    /// The alive member called `name` (case-insensitive).
    pub fn by_name(&self, name: &str) -> Option<&Member> {
        let key = name.to_lowercase();
        self.members
            .values()
            .find(|m| m.alive && m.name.to_lowercase() == key)
    }

    /// The members, alive or removed, in ID order.
    pub fn members(&self) -> impl Iterator<Item = &Member> {
        self.members.values()
    }

    /// The root key this log was verified from.
    pub fn root(&self) -> [u8; 32] {
        self.root
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn name_taken(&self, name: &str, except: Option<&MemberId>) -> bool {
        let key = name.to_lowercase();
        self.members
            .values()
            .any(|m| m.alive && Some(&m.id) != except && m.name.to_lowercase() == key)
    }

    fn check_new_member(&self, seq: u64, m: &NewMember, kind: Kind) -> Result<(), LogError> {
        if m.kind != kind || m.id != MemberId::of(kind, &m.ed25519) {
            return Err(LogError::Malformed(
                "member id does not match its key".into(),
            ));
        }
        check_name(&m.name).map_err(LogError::Malformed)?;
        if !crate::keys::keys_usable(&m.keys()) {
            return Err(malformed("a key of small order"));
        }
        if !check_text(&m.os, MAX_OS) {
            return Err(malformed("bad os"));
        }
        if self.members.contains_key(&m.id)
            || self
                .members
                .values()
                .any(|o| o.keys.ed25519 == m.ed25519 || o.keys.x25519 == m.x25519)
        {
            return Err(not_allowed(seq, "that key was a member before"));
        }
        if self.name_taken(&m.name, None) {
            return Err(not_allowed(seq, "the name is taken"));
        }
        Ok(())
    }

    fn insert(&mut self, m: &NewMember, by: Option<&MemberId>, seq: u64) {
        self.members.insert(
            m.id.clone(),
            Member {
                id: m.id.clone(),
                kind: m.kind,
                name: m.name.clone(),
                os: m.os.clone(),
                keys: m.keys(),
                alive: true,
                added_by: by.cloned(),
                added_seq: seq,
            },
        );
    }

    fn manages(&self, relay: &MemberId, device: &MemberId) -> bool {
        self.levels(relay, device).contains(&Level::Manage)
    }

    /// Verifies `e` as the next entry and applies it. On an error the state is unchanged.
    pub fn apply(&mut self, e: &SignedEntry) -> Result<(), LogError> {
        if self.len >= MAX_ENTRIES {
            return Err(LogError::TooLong);
        }
        let parsed = Entry::parse(&e.entry)?;
        let seq = self.head.seq + 1;
        if parsed.seq != seq {
            return Err(LogError::Seq {
                expected: seq,
                got: parsed.seq,
            });
        }
        if parsed.account.as_ref() != Some(&self.account) {
            return Err(LogError::Account { seq });
        }
        if parsed.prev != Some(self.head.hash) {
            return Err(LogError::Prev { seq });
        }
        // The signer: an alive device, and the signature is its own.
        let signer = self
            .members
            .get(&parsed.by)
            .ok_or_else(|| not_allowed(seq, "the signer is not a member"))?;
        if signer.kind != Kind::Device {
            return Err(not_allowed(seq, "a relay signs nothing"));
        }
        if !signer.alive {
            return Err(not_allowed(seq, "the signer was removed"));
        }
        if !verify(&signer.keys.ed25519, LOG_PURPOSE, &e.entry, &e.sig) {
            return Err(LogError::BadSignature { seq });
        }
        let by = parsed.by.clone();
        let mut next = self.clone();
        match &parsed.op {
            Op::Root { .. } => return Err(not_allowed(seq, "a second root")),
            Op::DeviceAdd { member } => {
                next.check_new_member(seq, member, Kind::Device)?;
                next.insert(member, Some(&by), seq);
            }
            Op::RelayAdd { member } => {
                next.check_new_member(seq, member, Kind::Relay)?;
                next.insert(member, Some(&by), seq);
                next.grants.insert(
                    (member.id.clone(), by.clone()),
                    RELAY_ADD_LEVELS.into_iter().collect(),
                );
            }
            Op::Grant {
                relay,
                device,
                levels,
            } => {
                next.check_pair(seq, relay, device)?;
                if !next.manages(relay, &by) {
                    return Err(not_allowed(seq, "granting needs manage on that relay"));
                }
                next.grants
                    .entry((relay.clone(), device.clone()))
                    .or_default()
                    .extend(levels.iter().copied());
            }
            Op::Ungrant {
                relay,
                device,
                levels,
            } => {
                next.check_pair(seq, relay, device)?;
                if !next.manages(relay, &by) && &by != device {
                    return Err(not_allowed(
                        seq,
                        "ungranting needs manage on that relay, or to be that device",
                    ));
                }
                if let Some(set) = next.grants.get_mut(&(relay.clone(), device.clone())) {
                    for l in levels {
                        set.remove(l);
                    }
                }
            }
            Op::Remove { id, reason } => {
                if !check_text(reason, MAX_REASON) {
                    return Err(malformed("bad reason"));
                }
                let m = next
                    .members
                    .get_mut(id)
                    .filter(|m| m.alive)
                    .ok_or_else(|| not_allowed(seq, "no such member"))?;
                m.alive = false;
                next.grants.retain(|(r, d), _| r != id && d != id);
                if next.wraps.remove(id).is_some() {
                    next.epoch_stale = true;
                }
            }
            Op::Rename { id, name } => {
                check_name(name).map_err(LogError::Malformed)?;
                if !next.alive(id) {
                    return Err(not_allowed(seq, "no such member"));
                }
                if next.name_taken(name, Some(id)) {
                    return Err(not_allowed(seq, "the name is taken"));
                }
                next.members.get_mut(id).expect("alive").name = name.clone();
            }
            Op::KeyEpoch { epoch, wraps } => {
                // An older log may have more members than phase 5 allows (the cap is only
                // checked on new entries); its epoch would not fit in an entry.
                if next.members.values().filter(|m| m.alive).count() > MAX_MEMBERS {
                    return Err(not_allowed(seq, "too many members for an account key"));
                }
                if *epoch != next.epoch + 1 {
                    return Err(not_allowed(seq, "a key epoch follows the current one"));
                }
                let mut seen = BTreeMap::new();
                for w in wraps {
                    next.check_wrap(seq, w)?;
                    if seen.insert(w.member.clone(), w.clone()).is_some() {
                        return Err(not_allowed(seq, "a member wrapped twice"));
                    }
                }
                let alive: BTreeSet<&MemberId> = next
                    .members
                    .values()
                    .filter(|m| m.alive)
                    .map(|m| &m.id)
                    .collect();
                if alive != seen.keys().collect::<BTreeSet<_>>() {
                    return Err(not_allowed(
                        seq,
                        "a key epoch wraps every alive member and no one else",
                    ));
                }
                next.epoch = *epoch;
                next.history.insert(*epoch, seen.clone());
                next.wraps = seen;
                next.epoch_stale = false;
            }
            Op::KeyWrap { epoch, wrap } => {
                if next.epoch == 0 || *epoch != next.epoch {
                    return Err(not_allowed(seq, "a key wrap is for the current epoch"));
                }
                // Only a holder of this epoch's key can give it (no one wraps a key of their
                // own making for a newcomer first).
                if !next.wraps.contains_key(&by) {
                    return Err(not_allowed(
                        seq,
                        "the signer does not hold this epoch's key",
                    ));
                }
                next.check_wrap(seq, wrap)?;
                if next.wraps.contains_key(&wrap.member) {
                    return Err(not_allowed(seq, "that member has this epoch's key"));
                }
                next.wraps.insert(wrap.member.clone(), wrap.clone());
                next.history
                    .entry(*epoch)
                    .or_default()
                    .insert(wrap.member.clone(), wrap.clone());
            }
            Op::SettingsSet { settings } => {
                if next.epoch == 0 || settings.epoch != next.epoch {
                    return Err(not_allowed(
                        seq,
                        "settings are sealed with the current epoch",
                    ));
                }
                if next.epoch_stale {
                    return Err(not_allowed(
                        seq,
                        "a removed member knows this epoch: start a new one first",
                    ));
                }
                if !next.wraps.contains_key(&by) {
                    return Err(not_allowed(
                        seq,
                        "the signer does not hold this epoch's key",
                    ));
                }
                let last = next.settings.map(|s| s.version).unwrap_or(0);
                if settings.version != last + 1 {
                    return Err(not_allowed(seq, "settings versions increase by one"));
                }
                if settings.size == 0 || settings.size > MAX_SETTINGS {
                    return Err(malformed("bad settings size"));
                }
                next.settings = Some(*settings);
            }
        }
        next.head = Head {
            seq,
            hash: e.hash(),
        };
        next.len += 1;
        *self = next;
        Ok(())
    }

    /// Rules only for an entry about to be added (by a client before it signs, by the server
    /// before it takes it), not for one read again: an older log stays readable. Now: at
    /// most [`MAX_MEMBERS`] alive members.
    pub fn check_new(&self, op: &Op) -> Result<(), LogError> {
        if matches!(op, Op::DeviceAdd { .. } | Op::RelayAdd { .. })
            && self.members.values().filter(|m| m.alive).count() >= MAX_MEMBERS
        {
            return Err(not_allowed(
                self.head.seq + 1,
                "the account has as many members as it may",
            ));
        }
        Ok(())
    }

    fn check_wrap(&self, seq: u64, w: &Wrap) -> Result<(), LogError> {
        if w.ct.len() != WRAP_CT {
            return Err(malformed("bad wrapped key"));
        }
        if !self.alive(&w.member) {
            return Err(not_allowed(
                seq,
                "a key is wrapped only for an alive member",
            ));
        }
        Ok(())
    }

    fn check_pair(&self, seq: u64, relay: &MemberId, device: &MemberId) -> Result<(), LogError> {
        let r = self
            .members
            .get(relay)
            .filter(|m| m.alive && m.kind == Kind::Relay);
        let d = self
            .members
            .get(device)
            .filter(|m| m.alive && m.kind == Kind::Device);
        if r.is_none() || d.is_none() {
            return Err(not_allowed(seq, "no such relay or device"));
        }
        Ok(())
    }

    fn from_root(root_ed25519: &[u8; 32], e: &SignedEntry) -> Result<State, LogError> {
        let parsed = Entry::parse(&e.entry)?;
        let Op::Root { member } = &parsed.op else {
            return Err(LogError::WrongRoot);
        };
        if parsed.seq != 0 {
            return Err(LogError::Seq {
                expected: 0,
                got: parsed.seq,
            });
        }
        if parsed.account.is_some() || parsed.prev.is_some() {
            return Err(malformed("a root has no account or prev"));
        }
        if &member.ed25519 != root_ed25519 || parsed.by != member.id {
            return Err(LogError::WrongRoot);
        }
        if !verify(root_ed25519, LOG_PURPOSE, &e.entry, &e.sig) {
            return Err(LogError::BadSignature { seq: 0 });
        }
        let hash = e.hash();
        let mut st = State {
            account: AccountId::of_root(&hash),
            head: Head { seq: 0, hash },
            root: *root_ed25519,
            members: BTreeMap::new(),
            grants: BTreeMap::new(),
            len: 1,
            epoch: 0,
            wraps: BTreeMap::new(),
            history: BTreeMap::new(),
            epoch_stale: false,
            settings: None,
        };
        st.check_new_member(0, member, Kind::Device)?;
        st.insert(member, None, 0);
        Ok(st)
    }
}

/// The log rules a member runs: 1 is phase 4, 2 adds phase 5's ops and levels (design S3).
/// A member reports it to the server (`/v1/features` `logFeatures`); a member that reports
/// nothing (or not for a week) is taken to be on 1.
pub const LOG_FEATURES: u32 = 2;

/// What a member last reported to the server about the log rules it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presence {
    pub member: MemberId,
    pub log_features: u32,
}

/// An alive member that would refuse a phase 5 entry.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("member {0} runs an older version of the log rules")]
pub struct StaleMember(pub MemberId);

/// Whether a device may sign a phase 5 entry now: every alive member reports
/// [`LOG_FEATURES`] or more (design S3). A convenience check only: what `/v1/features` says is
/// not trusted for safety, since a phase 4 member that gets a phase 5 entry anyway fails
/// closed on it.
pub fn can_sign_phase5(state: &State, presence: &[Presence]) -> Result<(), StaleMember> {
    for m in state.members().filter(|m| m.alive) {
        let f = presence
            .iter()
            .filter(|p| p.member == m.id)
            .map(|p| p.log_features)
            .max()
            .unwrap_or(1);
        if f < LOG_FEATURES {
            return Err(StaleMember(m.id.clone()));
        }
    }
    Ok(())
}

/// Verifies a whole log from the pinned root key.
pub fn replay(root_ed25519: &[u8; 32], entries: &[SignedEntry]) -> Result<State, LogError> {
    let (first, rest) = entries.split_first().ok_or(LogError::Empty)?;
    if entries.len() > MAX_ENTRIES {
        return Err(LogError::TooLong);
    }
    let mut st = State::from_root(root_ed25519, first)?;
    for e in rest {
        st.apply(e)?;
    }
    Ok(st)
}

/// Reads the root key a log claims (its first entry's member), for the server and for a
/// member that has just joined and will pin the root it was told in pairing.
pub fn claimed_root(first: &SignedEntry) -> Result<[u8; 32], LogError> {
    match Entry::parse(&first.entry)?.op {
        Op::Root { member } => Ok(member.ed25519),
        _ => Err(LogError::WrongRoot),
    }
}

/// Checks a fetched log against the head this member verified before: the same entry at
/// that sequence number (else `Fork`), and not shorter (else `Rollback`).
pub fn compare(known: &Head, fetched: &[SignedEntry]) -> Result<(), LogError> {
    let Some(e) = fetched.get(known.seq as usize) else {
        return Err(LogError::Rollback {
            known: known.seq,
            got: (fetched.len() as u64).saturating_sub(1),
        });
    };
    if e.hash() != known.hash {
        return Err(LogError::Fork { seq: known.seq });
    }
    Ok(())
}

/// Makes and signs the next entry: the root when `state` is `None`.
pub fn build(state: Option<&State>, by: &MemberKeys, op: Op, ts: OffsetDateTime) -> SignedEntry {
    let me = MemberId::of(Kind::Device, &by.public().ed25519);
    // Whole seconds: the timestamp is RFC 3339 and reads back the same.
    let ts = ts.replace_nanosecond(0).expect("0 is a nanosecond");
    let entry = match state {
        None => Entry {
            account: None,
            seq: 0,
            prev: None,
            ts,
            by: me,
            op,
        },
        Some(st) => Entry {
            account: Some(st.account.clone()),
            seq: st.head.seq + 1,
            prev: Some(st.head.hash),
            ts,
            by: me,
            op,
        },
    };
    let bytes = entry.to_bytes();
    let sig = by.sign(LOG_PURPOSE, &bytes);
    SignedEntry { entry: bytes, sig }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
    }

    fn member(kind: Kind, name: &str, k: &MemberKeys) -> NewMember {
        NewMember::new(kind, name, "macos-arm64", k.public())
    }

    fn id(kind: Kind, k: &MemberKeys) -> MemberId {
        MemberId::of(kind, &k.public().ed25519)
    }

    /// A log: root device `d1`, a second device `d2`, a relay `r1` added by `d1`.
    struct Fixture {
        d1: MemberKeys,
        d2: MemberKeys,
        r1: MemberKeys,
        log: Vec<SignedEntry>,
        st: State,
    }

    impl Fixture {
        fn new() -> Fixture {
            let d1 = MemberKeys::generate();
            let d2 = MemberKeys::generate();
            let r1 = MemberKeys::generate();
            let root = build(
                None,
                &d1,
                Op::Root {
                    member: member(Kind::Device, "laptop", &d1),
                },
                now(),
            );
            let mut st = replay(&d1.public().ed25519, std::slice::from_ref(&root)).unwrap();
            let mut log = vec![root];
            for (signer, op) in [
                (
                    &d1,
                    Op::DeviceAdd {
                        member: member(Kind::Device, "laptop-2", &d2),
                    },
                ),
                (
                    &d1,
                    Op::RelayAdd {
                        member: member(Kind::Relay, "office-mac", &r1),
                    },
                ),
            ] {
                let e = build(Some(&st), signer, op, now());
                st.apply(&e).unwrap();
                log.push(e);
            }
            Fixture {
                d1,
                d2,
                r1,
                log,
                st,
            }
        }

        fn add(&mut self, by: &MemberKeys, op: Op) -> Result<(), LogError> {
            self.st.check_new(&op)?;
            let e = build(Some(&self.st), by, op, now());
            self.try_append(e)
        }

        fn try_append(&mut self, e: SignedEntry) -> Result<(), LogError> {
            let mut log = self.log.clone();
            log.push(e.clone());
            let st = replay(&self.d1.public().ed25519, &log)?;
            self.st.apply(&e).expect("replay and apply agree");
            assert_eq!(st.head, self.st.head);
            self.log = log;
            Ok(())
        }

        fn ids(&self) -> (MemberId, MemberId, MemberId) {
            (
                id(Kind::Device, &self.d1),
                id(Kind::Device, &self.d2),
                id(Kind::Relay, &self.r1),
            )
        }
    }

    #[test]
    fn root_only_log_replays() {
        let d1 = MemberKeys::generate();
        let root = build(
            None,
            &d1,
            Op::Root {
                member: member(Kind::Device, "laptop", &d1),
            },
            now(),
        );
        let st = replay(&d1.public().ed25519, std::slice::from_ref(&root)).unwrap();
        assert_eq!(st.head.seq, 0);
        assert_eq!(st.head.hash, root.hash());
        assert_eq!(st.account, AccountId::of_root(&root.hash()));
        assert!(st.alive(&id(Kind::Device, &d1)));
        assert_eq!(st.by_name("LAPTOP").unwrap().id, id(Kind::Device, &d1));
        assert_eq!(claimed_root(&root).unwrap(), d1.public().ed25519);
        assert_eq!(
            replay(&d1.public().ed25519, &[]).unwrap_err(),
            LogError::Empty
        );
    }

    #[test]
    fn root_must_be_signed_by_the_pinned_key() {
        let d1 = MemberKeys::generate();
        let other = MemberKeys::generate();
        let root = build(
            None,
            &d1,
            Op::Root {
                member: member(Kind::Device, "laptop", &d1),
            },
            now(),
        );
        assert_eq!(
            replay(&other.public().ed25519, &[root]).unwrap_err(),
            LogError::WrongRoot
        );
        // A root naming d1 but signed by another key.
        let forged = build(
            None,
            &other,
            Op::Root {
                member: member(Kind::Device, "laptop", &d1),
            },
            now(),
        );
        assert!(replay(&d1.public().ed25519, &[forged]).is_err());
        // A relay as the root.
        let r = build(
            None,
            &d1,
            Op::Root {
                member: member(Kind::Relay, "office", &d1),
            },
            now(),
        );
        assert!(replay(&d1.public().ed25519, &[r]).is_err());
        // The first entry is not a root.
        let f = Fixture::new();
        assert!(replay(&f.d1.public().ed25519, &f.log[1..]).is_err());
    }

    #[test]
    fn device_add_by_a_device_is_accepted() {
        let mut f = Fixture::new();
        let (d1, d2, r1) = f.ids();
        assert!(f.st.alive(&d2));
        assert_eq!(f.st.member(&d2).unwrap().added_by, Some(d1.clone()));
        let d3 = MemberKeys::generate();
        f.add(
            &f.d2.seed().pipe(),
            Op::DeviceAdd {
                member: member(Kind::Device, "phone", &d3),
            },
        )
        .unwrap();
        assert!(f.st.alive(&id(Kind::Device, &d3)));
        assert_eq!(f.st.member(&r1).unwrap().kind, Kind::Relay);
        assert_eq!(f.st.len(), 4);
    }

    trait Pipe {
        fn pipe(&self) -> MemberKeys;
    }
    impl Pipe for [u8; 64] {
        fn pipe(&self) -> MemberKeys {
            MemberKeys::from_seed(self)
        }
    }

    #[test]
    fn relay_cannot_sign_anything() {
        let mut f = Fixture::new();
        let (_, d2, r1) = f.ids();
        let x = MemberKeys::generate();
        let r1k = MemberKeys::from_seed(&f.r1.seed());
        // Signed by the relay's key, naming the relay as the signer.
        let e = build(
            Some(&f.st),
            &r1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "evil", &x),
            },
            now(),
        );
        let mut body: serde_json::Value = serde_json::from_slice(&e.entry).unwrap();
        body["by"] = serde_json::json!(r1.as_str());
        let bytes = serde_json::to_vec(&body).unwrap();
        let sig = r1k.sign(LOG_PURPOSE, &bytes);
        let err = f.try_append(SignedEntry { entry: bytes, sig }).unwrap_err();
        assert!(matches!(err, LogError::NotAllowed { .. }), "{err:?}");
        // Nor an ungrant of itself.
        let e = build(
            Some(&f.st),
            &r1k,
            Op::Ungrant {
                relay: r1.clone(),
                device: d2,
                levels: vec![Level::Use],
            },
            now(),
        );
        let mut body: serde_json::Value = serde_json::from_slice(&e.entry).unwrap();
        body["by"] = serde_json::json!(r1.as_str());
        let bytes = serde_json::to_vec(&body).unwrap();
        let sig = r1k.sign(LOG_PURPOSE, &bytes);
        assert!(f.try_append(SignedEntry { entry: bytes, sig }).is_err());
    }

    #[test]
    fn removed_member_cannot_sign_later() {
        let mut f = Fixture::new();
        let (d1, d2, _) = f.ids();
        let d2k = MemberKeys::from_seed(&f.d2.seed());
        f.add(
            &MemberKeys::from_seed(&f.d1.seed()),
            Op::Remove {
                id: d2.clone(),
                reason: "lost".into(),
            },
        )
        .unwrap();
        assert!(!f.st.alive(&d2));
        let err = f
            .add(
                &d2k,
                Op::Rename {
                    id: d1,
                    name: "mine".into(),
                },
            )
            .unwrap_err();
        assert_eq!(err, not_allowed(4, "the signer was removed"));
    }

    #[test]
    fn removed_member_cannot_come_back() {
        let mut f = Fixture::new();
        let (_, d2, r1) = f.ids();
        let d1k = MemberKeys::from_seed(&f.d1.seed());
        f.add(
            &d1k,
            Op::Remove {
                id: d2.clone(),
                reason: String::new(),
            },
        )
        .unwrap();
        let err = f.add(
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "back", &f.d2.seed().pipe()),
            },
        );
        assert!(matches!(err, Err(LogError::NotAllowed { .. })), "{err:?}");
        f.add(
            &d1k,
            Op::Remove {
                id: r1.clone(),
                reason: String::new(),
            },
        )
        .unwrap();
        let err = f.add(
            &d1k,
            Op::RelayAdd {
                member: member(Kind::Relay, "back", &f.r1.seed().pipe()),
            },
        );
        assert!(err.is_err());
        // A second removal of the same member is refused too.
        assert!(f
            .add(
                &d1k,
                Op::Remove {
                    id: d2,
                    reason: String::new()
                }
            )
            .is_err());
        // And a new key for the same name is fine.
        let new = MemberKeys::generate();
        f.add(
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "laptop-2", &new),
            },
        )
        .unwrap();
    }

    #[test]
    fn grant_needs_manage_on_that_relay() {
        let mut f = Fixture::new();
        let (d1, d2, r1) = f.ids();
        let d2k = f.d2.seed().pipe();
        let d1k = f.d1.seed().pipe();
        // d2 has nothing on r1: it cannot grant itself.
        let err = f.add(
            &d2k,
            Op::Grant {
                relay: r1.clone(),
                device: d2.clone(),
                levels: vec![Level::Use],
            },
        );
        assert!(matches!(err, Err(LogError::NotAllowed { .. })), "{err:?}");
        // d1 grants d2 use only; d2 still cannot grant manage to itself or use to d1.
        f.add(
            &d1k,
            Op::Grant {
                relay: r1.clone(),
                device: d2.clone(),
                levels: vec![Level::Use],
            },
        )
        .unwrap();
        assert_eq!(f.st.levels(&r1, &d2), vec![Level::Use]);
        assert!(f
            .add(
                &d2k,
                Op::Grant {
                    relay: r1.clone(),
                    device: d2.clone(),
                    levels: vec![Level::Manage]
                }
            )
            .is_err());
        assert!(f
            .add(
                &d2k,
                Op::Grant {
                    relay: r1.clone(),
                    device: d1.clone(),
                    levels: vec![Level::Use]
                }
            )
            .is_err());
        // A grant on a device, or to a relay, is not a grant.
        assert!(f
            .add(
                &d1k,
                Op::Grant {
                    relay: d2.clone(),
                    device: d1.clone(),
                    levels: vec![Level::Use]
                }
            )
            .is_err());
        assert!(f
            .add(
                &d1k,
                Op::Grant {
                    relay: r1.clone(),
                    device: r1.clone(),
                    levels: vec![Level::Use]
                }
            )
            .is_err());
        // With manage, d2 may grant.
        f.add(
            &d1k,
            Op::Grant {
                relay: r1.clone(),
                device: d2.clone(),
                levels: vec![Level::Manage],
            },
        )
        .unwrap();
        let d3 = MemberKeys::generate();
        f.add(
            &d2k,
            Op::DeviceAdd {
                member: member(Kind::Device, "phone", &d3),
            },
        )
        .unwrap();
        f.add(
            &d2k,
            Op::Grant {
                relay: r1.clone(),
                device: id(Kind::Device, &d3),
                levels: vec![Level::Use],
            },
        )
        .unwrap();
    }

    #[test]
    fn relay_add_gives_its_signer_only_use_and_manage() {
        let f = Fixture::new();
        let (d1, d2, r1) = f.ids();
        assert_eq!(f.st.levels(&r1, &d1), vec![Level::Use, Level::Manage]);
        assert!(f.st.levels(&r1, &d2).is_empty());
    }

    /// Review I1: a phase 4 log where the approver's use and manage were taken back, read
    /// again by phase 5 rules, gives it nothing.
    #[test]
    fn a_phase4_relay_add_read_again_gives_no_new_levels() {
        let mut f = Fixture::new();
        let (d1, _, r1) = f.ids();
        let d1k = f.d1.seed().pipe();
        f.add(
            &d1k,
            Op::Ungrant {
                relay: r1.clone(),
                device: d1.clone(),
                levels: vec![Level::Use, Level::Manage],
            },
        )
        .unwrap();
        let st = replay(&f.d1.public().ed25519, &f.log).unwrap();
        assert!(st.levels(&r1, &d1).is_empty(), "{:?}", st.levels(&r1, &d1));
        for c in crate::channel::Channel::ALL {
            assert!(!c.allowed(&st.levels(&r1, &d1)), "{c:?}");
        }
    }

    #[test]
    fn phase5_defaults_come_from_their_own_grant() {
        let mut f = Fixture::new();
        let (d1, _, r1) = f.ids();
        let d1k = f.d1.seed().pipe();
        let g = Op::Grant {
            relay: r1.clone(),
            device: d1.clone(),
            levels: PHASE5_RELAY_DEFAULTS.to_vec(),
        };
        assert!(g.is_phase5());
        f.add(&d1k, g).unwrap();
        assert_eq!(
            f.st.levels(&r1, &d1),
            vec![
                Level::Use,
                Level::Manage,
                Level::RecordingRead,
                Level::ScreenView,
                Level::Confirm
            ]
        );
    }

    #[test]
    fn ungrant_by_the_device_itself_is_allowed() {
        let mut f = Fixture::new();
        let (d1, d2, r1) = f.ids();
        let d1k = f.d1.seed().pipe();
        let d2k = f.d2.seed().pipe();
        f.add(
            &d1k,
            Op::Grant {
                relay: r1.clone(),
                device: d2.clone(),
                levels: vec![Level::Use],
            },
        )
        .unwrap();
        // d2 may not take d1's levels away, but may drop its own.
        assert!(f
            .add(
                &d2k,
                Op::Ungrant {
                    relay: r1.clone(),
                    device: d1.clone(),
                    levels: vec![Level::Use]
                }
            )
            .is_err());
        f.add(
            &d2k,
            Op::Ungrant {
                relay: r1.clone(),
                device: d2.clone(),
                levels: vec![Level::Use],
            },
        )
        .unwrap();
        assert!(f.st.levels(&r1, &d2).is_empty());
        // A manager may take levels away from another device.
        f.add(
            &d1k,
            Op::Ungrant {
                relay: r1.clone(),
                device: d1.clone(),
                levels: vec![Level::Use],
            },
        )
        .unwrap();
        assert_eq!(f.st.levels(&r1, &d1), vec![Level::Manage]);
    }

    #[test]
    fn seq_gap_or_repeat_is_rejected() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        let x = MemberKeys::generate();
        let good = build(
            Some(&f.st),
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "x", &x),
            },
            now(),
        );
        // Rewrite seq to skip one and to repeat one, resigning so only the seq is wrong.
        for bad_seq in [f.st.head.seq + 2, f.st.head.seq, 0] {
            let mut body: serde_json::Value = serde_json::from_slice(&good.entry).unwrap();
            body["seq"] = serde_json::json!(bad_seq);
            let bytes = serde_json::to_vec(&body).unwrap();
            let sig = d1k.sign(LOG_PURPOSE, &bytes);
            let err = f.try_append(SignedEntry { entry: bytes, sig }).unwrap_err();
            assert!(matches!(err, LogError::Seq { .. }), "{err:?}");
        }
        // The same entry twice.
        f.try_append(good.clone()).unwrap();
        assert!(f.try_append(good).is_err());
    }

    #[test]
    fn prev_hash_mismatch_is_rejected() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        let x = MemberKeys::generate();
        let good = build(
            Some(&f.st),
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "x", &x),
            },
            now(),
        );
        let mut body: serde_json::Value = serde_json::from_slice(&good.entry).unwrap();
        body["prev"] = serde_json::json!(crate::b64(&f.log[0].hash()));
        let bytes = serde_json::to_vec(&body).unwrap();
        let sig = d1k.sign(LOG_PURPOSE, &bytes);
        assert_eq!(
            f.try_append(SignedEntry { entry: bytes, sig }).unwrap_err(),
            LogError::Prev { seq: 3 }
        );
        // Another account's ID.
        let mut body: serde_json::Value = serde_json::from_slice(&good.entry).unwrap();
        body["account"] = serde_json::json!(AccountId::of_root(&[9; 32]).as_str());
        let bytes = serde_json::to_vec(&body).unwrap();
        let sig = d1k.sign(LOG_PURPOSE, &bytes);
        assert_eq!(
            f.try_append(SignedEntry { entry: bytes, sig }).unwrap_err(),
            LogError::Account { seq: 3 }
        );
    }

    #[test]
    fn second_root_is_rejected() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        let x = MemberKeys::generate();
        let err = f
            .add(
                &d1k,
                Op::Root {
                    member: member(Kind::Device, "x", &x),
                },
            )
            .unwrap_err();
        assert!(matches!(err, LogError::NotAllowed { .. }), "{err:?}");
    }

    #[test]
    fn unknown_op_and_reserved_levels_are_rejected() {
        let mut f = Fixture::new();
        let (_, d2, r1) = f.ids();
        let d1k = f.d1.seed().pipe();
        let good = build(
            Some(&f.st),
            &d1k,
            Op::Grant {
                relay: r1.clone(),
                device: d2.clone(),
                levels: vec![Level::Use],
            },
            now(),
        );
        let resign = |edit: &dyn Fn(&mut serde_json::Value)| {
            let mut body: serde_json::Value = serde_json::from_slice(&good.entry).unwrap();
            edit(&mut body);
            let bytes = serde_json::to_vec(&body).unwrap();
            let sig = d1k.sign(LOG_PURPOSE, &bytes);
            SignedEntry { entry: bytes, sig }
        };
        type Edit = Box<dyn Fn(&mut serde_json::Value)>;
        let cases: Vec<Edit> = vec![
            Box::new(|b| b["op"] = serde_json::json!("policy.set")),
            Box::new(|b| b["op"] = serde_json::json!("Grant")),
            Box::new(|b| b["levels"] = serde_json::json!(["admin"])),
            Box::new(|b| b["levels"] = serde_json::json!(["Use"])),
            Box::new(|b| b["levels"] = serde_json::json!(["use", "recording"])),
            Box::new(|b| b["levels"] = serde_json::json!(["screen"])),
            Box::new(|b| b["op"] = serde_json::json!("key.rotate")),
            Box::new(|b| b["epoch"] = serde_json::json!(1)),
            Box::new(|b| b["levels"] = serde_json::json!([])),
            Box::new(|b| b["extra"] = serde_json::json!(1)),
            Box::new(|b| b["name"] = serde_json::json!("x")),
            Box::new(|b| b["v"] = serde_json::json!(2)),
            Box::new(|b| {
                b.as_object_mut().unwrap().remove("device");
            }),
        ];
        for edit in cases {
            let err = f.try_append(resign(&*edit)).unwrap_err();
            assert!(matches!(err, LogError::Malformed(_)), "{err:?}");
        }
        for l in Level::ALL {
            assert_eq!(Level::parse(l.as_str()), Ok(l));
            assert_eq!(
                serde_json::to_value(l).unwrap(),
                serde_json::json!(l.as_str())
            );
        }
        f.try_append(good).unwrap();
    }

    #[test]
    fn duplicate_names_are_rejected_case_insensitively() {
        let mut f = Fixture::new();
        let (_, d2, _) = f.ids();
        let d1k = f.d1.seed().pipe();
        let x = MemberKeys::generate();
        for name in ["laptop", "LAPTOP", "Office-Mac"] {
            let err = f
                .add(
                    &d1k,
                    Op::DeviceAdd {
                        member: member(Kind::Device, name, &x),
                    },
                )
                .unwrap_err();
            assert!(
                matches!(err, LogError::NotAllowed { .. }),
                "{name}: {err:?}"
            );
        }
        assert!(f
            .add(
                &d1k,
                Op::Rename {
                    id: d2.clone(),
                    name: "Laptop".into()
                }
            )
            .is_err());
        // Renaming to its own name in another case is fine.
        f.add(
            &d1k,
            Op::Rename {
                id: d2.clone(),
                name: "Laptop-2".into(),
            },
        )
        .unwrap();
        assert_eq!(f.st.member(&d2).unwrap().name, "Laptop-2");
        // A removed member's name is free again.
        f.add(
            &d1k,
            Op::Remove {
                id: d2,
                reason: String::new(),
            },
        )
        .unwrap();
        f.add(
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "laptop-2", &x),
            },
        )
        .unwrap();
    }

    #[test]
    fn names_with_control_or_bidi_chars_are_rejected() {
        for bad in [
            "",
            "a\u{0}b",
            "a\nb",
            "\u{202E}evil",
            "a\u{200B}b",
            "a\u{2066}b",
            "a\u{FEFF}",
            " lead",
            "trail ",
            "local",
            "LOCAL",
            "a,b",
            "a@b",
            "ssh://x",
            "a:b",
            &"x".repeat(41),
        ] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        let id = MemberId::of(Kind::Relay, &[1; 32]);
        assert!(check_name(id.as_str()).is_err());
        for good in ["office-mac", "집 맥", "Laptop 2", &"x".repeat(40)] {
            assert!(check_name(good).is_ok(), "{good:?}");
        }
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        let x = MemberKeys::generate();
        let err = f
            .add(
                &d1k,
                Op::DeviceAdd {
                    member: member(Kind::Device, "a\u{202E}b", &x),
                },
            )
            .unwrap_err();
        assert!(matches!(err, LogError::Malformed(_)));
    }

    #[test]
    fn entry_over_4_kib_is_rejected() {
        let mut f = Fixture::new();
        let (_, d2, _) = f.ids();
        let d1k = f.d1.seed().pipe();
        let e = build(
            Some(&f.st),
            &d1k,
            Op::Remove {
                id: d2.clone(),
                reason: "r".into(),
            },
            now(),
        );
        let mut body: serde_json::Value = serde_json::from_slice(&e.entry).unwrap();
        body["reason"] = serde_json::json!("r");
        let mut bytes = serde_json::to_vec(&body).unwrap();
        // Pad with JSON whitespace past 4 KiB: still valid JSON, still signed.
        bytes.extend(std::iter::repeat_n(b' ', MAX_ENTRY));
        let sig = d1k.sign(LOG_PURPOSE, &bytes);
        assert_eq!(
            f.try_append(SignedEntry { entry: bytes, sig }).unwrap_err(),
            LogError::TooBig
        );
        // A long reason is refused as well.
        assert!(f
            .add(
                &d1k,
                Op::Remove {
                    id: d2,
                    reason: "r".repeat(201)
                }
            )
            .is_err());
    }

    #[test]
    fn signature_over_reserialized_bytes_does_not_verify() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        let x = MemberKeys::generate();
        let e = build(
            Some(&f.st),
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "x", &x),
            },
            now(),
        );
        let value: serde_json::Value = serde_json::from_slice(&e.entry).unwrap();
        let pretty = serde_json::to_vec_pretty(&value).unwrap();
        assert_ne!(pretty, e.entry);
        let err = f
            .try_append(SignedEntry {
                entry: pretty,
                sig: e.sig,
            })
            .unwrap_err();
        assert_eq!(err, LogError::BadSignature { seq: 3 });
        f.try_append(e).unwrap();
    }

    #[test]
    fn compare_detects_fork_and_rollback() {
        let mut f = Fixture::new();
        let known = f.st.head;
        assert_eq!(compare(&known, &f.log), Ok(()));
        // The server hides the last entry.
        assert!(matches!(
            compare(&known, &f.log[..2]),
            Err(LogError::Rollback { known: 2, got: 1 })
        ));
        // A longer log that keeps the prefix is fine.
        let d1k = f.d1.seed().pipe();
        let x = MemberKeys::generate();
        f.add(
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "x", &x),
            },
        )
        .unwrap();
        assert_eq!(compare(&known, &f.log), Ok(()));
        // Another entry at the same sequence number.
        let mut forked = f.log[..2].to_vec();
        let st = replay(&f.d1.public().ed25519, &forked).unwrap();
        let y = MemberKeys::generate();
        forked.push(build(
            Some(&st),
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "y", &y),
            },
            now(),
        ));
        assert_eq!(compare(&known, &forked), Err(LogError::Fork { seq: 2 }));
    }

    #[test]
    fn any_device_may_remove_any_member() {
        let mut f = Fixture::new();
        let (d1, _, r1) = f.ids();
        let d2k = f.d2.seed().pipe();
        f.add(
            &d2k,
            Op::Remove {
                id: r1.clone(),
                reason: "stolen".into(),
            },
        )
        .unwrap();
        assert!(!f.st.alive(&r1));
        assert!(f.st.levels(&r1, &d1).is_empty());
        f.add(
            &d2k,
            Op::Remove {
                id: d1.clone(),
                reason: String::new(),
            },
        )
        .unwrap();
        assert!(!f.st.alive(&d1));
        // And itself.
        let d2 = id(Kind::Device, &d2k);
        f.add(
            &d2k,
            Op::Remove {
                id: d2.clone(),
                reason: String::new(),
            },
        )
        .unwrap();
        assert!(!f.st.alive(&d2));
        // Nobody is left to sign.
        let x = MemberKeys::generate();
        assert!(f
            .add(
                &d2k,
                Op::DeviceAdd {
                    member: member(Kind::Device, "x", &x)
                }
            )
            .is_err());
    }

    #[test]
    fn a_member_key_cannot_be_reused_by_another_member() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        // A relay whose X25519 key is d2's: refused.
        let mut m = member(Kind::Relay, "r2", &MemberKeys::generate());
        m.x25519 = f.d2.public().x25519;
        assert!(f.add(&d1k, Op::RelayAdd { member: m }).is_err());
        // A relay whose X25519 key is of low order (zero): refused.
        let mut m = member(Kind::Relay, "r3", &MemberKeys::generate());
        m.x25519 = [0; 32];
        assert!(f.add(&d1k, Op::RelayAdd { member: m }).is_err());
        let ok = member(Kind::Relay, "r4", &MemberKeys::generate());
        assert!(f.add(&d1k, Op::RelayAdd { member: ok }).is_ok());
        // An ID that does not match its key.
        let mut m = member(Kind::Device, "d3", &MemberKeys::generate());
        m.id = MemberId::of(Kind::Device, &[3; 32]);
        assert!(f.add(&d1k, Op::DeviceAdd { member: m }).is_err());
        // A device added as a relay.
        let k = MemberKeys::generate();
        assert!(f
            .add(
                &d1k,
                Op::RelayAdd {
                    member: member(Kind::Device, "d4", &k)
                }
            )
            .is_err());
    }

    mod prop {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(256))]
            #[test]
            fn bit_flip_anywhere_fails(which in 0usize..3, in_sig in any::<bool>(), pos in any::<usize>(), bit in 0u8..8) {
                let f = Fixture::new();
                let mut log = f.log.clone();
                let e = &mut log[which];
                if in_sig {
                    let p = pos % 64;
                    e.sig[p] ^= 1 << bit;
                } else {
                    let p = pos % e.entry.len();
                    e.entry[p] ^= 1 << bit;
                }
                prop_assert!(replay(&f.d1.public().ed25519, &log).is_err());
            }
        }
    }

    fn wrap(m: &MemberId, b: u8) -> Wrap {
        Wrap {
            member: m.clone(),
            enc: [b; 32],
            ct: vec![b; WRAP_CT],
        }
    }

    fn epoch_for(st: &State, epoch: u32) -> Op {
        Op::KeyEpoch {
            epoch,
            wraps: st
                .members()
                .filter(|m| m.alive)
                .map(|m| wrap(&m.id, epoch as u8))
                .collect(),
        }
    }

    fn settings(epoch: u32, version: u64) -> Op {
        Op::SettingsSet {
            settings: SettingsRef {
                epoch,
                version,
                hash: [7; 32],
                size: 100,
            },
        }
    }

    #[test]
    fn input_and_credential_levels_need_an_explicit_grant() {
        let mut f = Fixture::new();
        let (d1, d2, r1) = f.ids();
        let lv = f.st.levels(&r1, &d1);
        assert!(!lv.contains(&Level::ScreenInput));
        assert!(!lv.contains(&Level::CredentialProvide));
        let d1k = f.d1.seed().pipe();
        f.add(
            &d1k,
            Op::Grant {
                relay: r1.clone(),
                device: d2.clone(),
                levels: vec![Level::ScreenView, Level::CredentialProvide],
            },
        )
        .unwrap();
        assert_eq!(
            f.st.levels(&r1, &d2),
            vec![Level::ScreenView, Level::CredentialProvide]
        );
        // Granting a phase 5 level still needs manage.
        let d2k = f.d2.seed().pipe();
        assert!(matches!(
            f.add(
                &d2k,
                Op::Grant {
                    relay: r1.clone(),
                    device: d2.clone(),
                    levels: vec![Level::ScreenInput],
                },
            ),
            Err(LogError::NotAllowed { .. })
        ));
    }

    #[test]
    fn relay_cannot_sign_settings_or_key_entries() {
        let mut f = Fixture::new();
        let r1k = f.r1.seed().pipe();
        let st = f.st.clone();
        for op in [epoch_for(&st, 1), settings(1, 1)] {
            // Signed by the relay's key, claiming to be a device of that key or the relay.
            let e = build(Some(&f.st), &r1k, op.clone(), now());
            assert!(matches!(f.try_append(e), Err(LogError::NotAllowed { .. })));
            let mut body: serde_json::Value =
                serde_json::from_slice(&build(Some(&f.st), &r1k, op, now()).entry).unwrap();
            body["by"] = serde_json::json!(f.ids().2.to_string());
            let bytes = serde_json::to_vec(&body).unwrap();
            let sig = r1k.sign(LOG_PURPOSE, &bytes);
            assert!(matches!(
                f.try_append(SignedEntry { entry: bytes, sig }),
                Err(LogError::NotAllowed { .. })
            ));
        }
    }

    #[test]
    fn key_epoch_numbers_increase_by_one() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        let st = f.st.clone();
        assert!(f.add(&d1k, epoch_for(&st, 2)).is_err());
        assert!(f.add(&d1k, epoch_for(&st, 0)).is_err());
        f.add(&d1k, epoch_for(&st, 1)).unwrap();
        assert_eq!(f.st.epoch(), 1);
        let st = f.st.clone();
        assert!(f.add(&d1k, epoch_for(&st, 1)).is_err());
        f.add(&d1k, epoch_for(&st, 2)).unwrap();
        assert_eq!(f.st.epoch(), 2);
    }

    #[test]
    fn key_epoch_must_wrap_every_live_member_and_no_removed_one() {
        let mut f = Fixture::new();
        let (d1, d2, r1) = f.ids();
        let d1k = f.d1.seed().pipe();
        let all = vec![wrap(&d1, 1), wrap(&d2, 1), wrap(&r1, 1)];
        // Missing one, twice one, a stranger, a short ciphertext.
        let stranger = MemberId::of(Kind::Device, &MemberKeys::generate().public().ed25519);
        let mut short = all.clone();
        short[2].ct.pop();
        for wraps in [
            all[..2].to_vec(),
            [all.clone(), vec![wrap(&d1, 2)]].concat(),
            [all.clone(), vec![wrap(&stranger, 1)]].concat(),
            short,
        ] {
            assert!(f.add(&d1k, Op::KeyEpoch { epoch: 1, wraps }).is_err());
        }
        f.add(
            &d1k,
            Op::KeyEpoch {
                epoch: 1,
                wraps: all.clone(),
            },
        )
        .unwrap();
        assert_eq!(f.st.wrap_for(&r1), Some(&all[2]));
        // After removing d2, a new epoch that still wraps d2 is refused.
        f.add(
            &d1k,
            Op::Remove {
                id: d2.clone(),
                reason: "lost".into(),
            },
        )
        .unwrap();
        assert!(f.st.epoch_stale());
        assert!(f
            .add(
                &d1k,
                Op::KeyEpoch {
                    epoch: 2,
                    wraps: all.clone()
                }
            )
            .is_err());
        f.add(
            &d1k,
            Op::KeyEpoch {
                epoch: 2,
                wraps: vec![wrap(&d1, 2), wrap(&r1, 2)],
            },
        )
        .unwrap();
        assert!(!f.st.epoch_stale());
        assert_eq!(f.st.wrap_for(&d2), None);
    }

    #[test]
    fn key_wrap_gives_the_current_epoch_to_a_newcomer_once() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 1)).unwrap();
        let d3 = MemberKeys::generate();
        f.add(
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "laptop-3", &d3),
            },
        )
        .unwrap();
        let d3id = id(Kind::Device, &d3);
        assert_eq!(f.st.unwrapped_members(), vec![d3id.clone()]);
        assert!(f
            .add(
                &d1k,
                Op::KeyWrap {
                    epoch: 2,
                    wrap: wrap(&d3id, 1)
                }
            )
            .is_err());
        f.add(
            &d1k,
            Op::KeyWrap {
                epoch: 1,
                wrap: wrap(&d3id, 1),
            },
        )
        .unwrap();
        assert!(f.st.unwrapped_members().is_empty());
        assert!(f
            .add(
                &d1k,
                Op::KeyWrap {
                    epoch: 1,
                    wrap: wrap(&d3id, 9)
                }
            )
            .is_err());
    }

    #[test]
    fn settings_set_must_name_the_latest_epoch_and_the_next_version() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        // No epoch yet.
        assert!(f.add(&d1k, settings(0, 1)).is_err());
        assert!(f.add(&d1k, settings(1, 1)).is_err());
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 1)).unwrap();
        assert!(f.add(&d1k, settings(1, 2)).is_err());
        f.add(&d1k, settings(1, 1)).unwrap();
        assert_eq!(f.st.settings().map(|s| s.version), Some(1));
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 2)).unwrap();
        assert!(f.add(&d1k, settings(1, 2)).is_err());
        assert!(f.add(&d1k, settings(2, 1)).is_err());
        f.add(&d1k, settings(2, 2)).unwrap();
        // Size bounds.
        let mut big = settings(2, 3);
        if let Op::SettingsSet { settings } = &mut big {
            settings.size = MAX_SETTINGS + 1;
        }
        assert!(f.add(&d1k, big).is_err());
    }

    #[test]
    fn settings_need_a_new_epoch_after_a_removal() {
        let mut f = Fixture::new();
        let (_, d2, _) = f.ids();
        let d1k = f.d1.seed().pipe();
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 1)).unwrap();
        f.add(
            &d1k,
            Op::Remove {
                id: d2,
                reason: "lost".into(),
            },
        )
        .unwrap();
        assert!(matches!(
            f.add(&d1k, settings(1, 1)),
            Err(LogError::NotAllowed { .. })
        ));
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 2)).unwrap();
        f.add(&d1k, settings(2, 1)).unwrap();
    }

    #[test]
    fn removed_device_cannot_sign_settings_later() {
        let mut f = Fixture::new();
        let (_, d2, _) = f.ids();
        let d1k = f.d1.seed().pipe();
        let d2k = f.d2.seed().pipe();
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 1)).unwrap();
        // While alive and holding the key, d2 may set settings.
        f.add(&d2k, settings(1, 1)).unwrap();
        f.add(
            &d1k,
            Op::Remove {
                id: d2,
                reason: "lost".into(),
            },
        )
        .unwrap();
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 2)).unwrap();
        let st = f.st.clone();
        for op in [settings(2, 2), epoch_for(&st, 3)] {
            assert!(matches!(f.add(&d2k, op), Err(LogError::NotAllowed { .. })));
        }
    }

    #[test]
    fn only_a_holder_of_the_epoch_key_signs_settings_or_wraps_it() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 1)).unwrap();
        // d3 joins after the epoch: it holds no wrap yet.
        let d3 = MemberKeys::generate();
        f.add(
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "laptop-3", &d3),
            },
        )
        .unwrap();
        let d3id = id(Kind::Device, &d3);
        let d4 = MemberKeys::generate();
        f.add(
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "laptop-4", &d4),
            },
        )
        .unwrap();
        let d4id = id(Kind::Device, &d4);
        for op in [
            settings(1, 1),
            Op::KeyWrap {
                epoch: 1,
                wrap: wrap(&d4id, 1),
            },
            Op::KeyWrap {
                epoch: 1,
                wrap: wrap(&d3id, 1),
            },
        ] {
            assert!(
                matches!(f.add(&d3, op), Err(LogError::NotAllowed { .. })),
                "a device without the key"
            );
        }
        f.add(
            &d1k,
            Op::KeyWrap {
                epoch: 1,
                wrap: wrap(&d3id, 1),
            },
        )
        .unwrap();
        f.add(&d3, settings(1, 1)).unwrap();
    }

    /// Review of 6329eae, 3: a phase 4 log with more than the cap stays readable (and a
    /// member can still be removed); only a key epoch is refused until it is back under.
    #[test]
    fn an_older_log_over_the_member_cap_still_reads() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        for i in 3..=MAX_MEMBERS {
            // As a phase 4 member would: without the new-entry check.
            let op = Op::RelayAdd {
                member: member(Kind::Relay, &format!("relay-{i}"), &MemberKeys::generate()),
            };
            let e = build(Some(&f.st), &d1k, op, now());
            f.try_append(e).unwrap();
        }
        assert_eq!(f.st.members().filter(|m| m.alive).count(), MAX_MEMBERS + 1);
        replay(&f.d1.public().ed25519, &f.log).unwrap();
        let st = f.st.clone();
        let wraps: Vec<Wrap> = st
            .members()
            .filter(|m| m.alive)
            .map(|m| wrap(&m.id, 1))
            .collect();
        let e = build(Some(&st), &d1k, Op::KeyEpoch { epoch: 1, wraps }, now());
        assert!(matches!(f.try_append(e), Err(LogError::NotAllowed { .. })));
        let (_, d2, _) = f.ids();
        f.add(
            &d1k,
            Op::Remove {
                id: d2,
                reason: "gone".into(),
            },
        )
        .unwrap();
        let st = f.st.clone();
        f.add(&d1k, epoch_for(&st, 1)).unwrap();
    }

    #[test]
    fn members_are_capped_so_a_key_epoch_fits_in_an_entry() {
        let mut f = Fixture::new();
        let d1k = f.d1.seed().pipe();
        // The fixture has three alive members; fill to the cap with relays (longer entries).
        for i in 3..MAX_MEMBERS {
            f.add(
                &d1k,
                Op::RelayAdd {
                    member: member(Kind::Relay, &format!("relay-{i}"), &MemberKeys::generate()),
                },
            )
            .unwrap();
        }
        assert!(matches!(
            f.add(
                &d1k,
                Op::DeviceAdd {
                    member: member(Kind::Device, "one-more", &MemberKeys::generate()),
                },
            ),
            Err(LogError::NotAllowed { .. })
        ));
        // A real epoch for all of them signs and applies (fits in MAX_ENTRY).
        let st = f.st.clone();
        let key = crate::acctkey::AccountKey::generate(1);
        let wraps = crate::acctkey::wrap_all(&key, &st).unwrap();
        assert_eq!(wraps.len(), MAX_MEMBERS);
        let e = build(Some(&st), &d1k, Op::KeyEpoch { epoch: 1, wraps }, now());
        assert!(e.entry.len() <= MAX_ENTRY, "{}", e.entry.len());
        f.try_append(e).unwrap();
        // After a removal there is room again.
        let (_, d2, _) = f.ids();
        f.add(
            &d1k,
            Op::Remove {
                id: d2,
                reason: "gone".into(),
            },
        )
        .unwrap();
        f.add(
            &d1k,
            Op::DeviceAdd {
                member: member(Kind::Device, "one-more", &MemberKeys::generate()),
            },
        )
        .unwrap();
    }

    #[test]
    fn phase5_ops_and_levels_are_marked_for_the_version_gate() {
        let (d, r) = (
            MemberId::of(Kind::Device, &[1; 32]),
            MemberId::of(Kind::Relay, &[2; 32]),
        );
        let grant = |levels: Vec<Level>| Op::Grant {
            relay: r.clone(),
            device: d.clone(),
            levels,
        };
        assert!(!grant(vec![Level::Use, Level::Manage]).is_phase5());
        assert!(grant(vec![Level::Use, Level::ScreenView]).is_phase5());
        assert!(settings(1, 1).is_phase5());
        assert!(Op::KeyWrap {
            epoch: 1,
            wrap: wrap(&d, 1)
        }
        .is_phase5());
        assert!(!Op::Rename {
            id: d.clone(),
            name: "x".into()
        }
        .is_phase5());
        // relay.add itself stays a phase 4 op: a phase 4 member reads it, and only reads the
        // levels it implies (use, manage); the phase 5 ones it does not know it cannot use.
        assert!(!Op::RelayAdd {
            member: NewMember::new(Kind::Relay, "r", "macos", MemberKeys::generate().public())
        }
        .is_phase5());
    }

    #[test]
    fn a_full_epoch_for_twenty_members_fits_in_an_entry() {
        let d1 = MemberKeys::generate();
        let root = build(
            None,
            &d1,
            Op::Root {
                member: member(Kind::Device, "laptop", &d1),
            },
            now(),
        );
        let st = replay(&d1.public().ed25519, std::slice::from_ref(&root)).unwrap();
        let wraps: Vec<Wrap> = (0..20u8)
            .map(|i| wrap(&MemberId::of(Kind::Device, &[i; 32]), i))
            .collect();
        let e = build(Some(&st), &d1, Op::KeyEpoch { epoch: 1, wraps }, now());
        assert!(e.entry.len() <= MAX_ENTRY, "{}", e.entry.len());
    }

    #[test]
    fn device_refuses_to_sign_while_a_member_is_on_phase4() {
        let f = Fixture::new();
        let (d1, d2, r1) = f.ids();
        let p = |m: &MemberId, f: u32| Presence {
            member: m.clone(),
            log_features: f,
        };
        assert_eq!(
            can_sign_phase5(&f.st, &[p(&d1, 2), p(&d2, 2), p(&r1, 2)]),
            Ok(())
        );
        assert_eq!(
            can_sign_phase5(&f.st, &[p(&d1, 2), p(&d2, 2), p(&r1, 1)]),
            Err(StaleMember(r1.clone()))
        );
        // A member that reports nothing counts as phase 4.
        assert_eq!(
            can_sign_phase5(&f.st, &[p(&d1, 2), p(&r1, 2)]),
            Err(StaleMember(d2.clone()))
        );
        // A removed member does not hold the account back.
        let mut f = f;
        let d1k = f.d1.seed().pipe();
        f.add(
            &d1k,
            Op::Remove {
                id: d2.clone(),
                reason: "old".into(),
            },
        )
        .unwrap();
        assert_eq!(can_sign_phase5(&f.st, &[p(&d1, 2), p(&r1, 3)]), Ok(()));
    }

    /// The phase 4 verifier's rule, kept as data: the ops and levels it knew. A phase 5 entry
    /// names something outside them, so a phase 4 member fails closed on it (design S3).
    #[test]
    fn phase4_verifier_fails_closed_on_phase5_entries() {
        const PHASE4_OPS: [&str; 7] = [
            "root",
            "device.add",
            "relay.add",
            "grant",
            "ungrant",
            "remove",
            "rename",
        ];
        const PHASE4_LEVELS: [&str; 2] = ["use", "manage"];
        let f = Fixture::new();
        let (d1, d2, r1) = f.ids();
        let d1k = f.d1.seed().pipe();
        let ops = [
            epoch_for(&f.st, 1),
            Op::KeyWrap {
                epoch: 1,
                wrap: wrap(&d1, 1),
            },
            settings(1, 1),
            Op::Grant {
                relay: r1.clone(),
                device: d2.clone(),
                levels: vec![Level::Use, Level::Confirm],
            },
        ];
        for op in ops {
            assert!(op.is_phase5());
            let e = build(Some(&f.st), &d1k, op, now());
            let body: serde_json::Value = serde_json::from_slice(&e.entry).unwrap();
            let op_known = PHASE4_OPS.contains(&body["op"].as_str().unwrap());
            let levels_known = body["levels"].as_array().is_none_or(|ls| {
                ls.iter()
                    .all(|l| PHASE4_LEVELS.contains(&l.as_str().unwrap()))
            });
            assert!(!(op_known && levels_known), "{body}");
        }
        // Every op phase 4 did not know is marked phase 5.
        for l in Level::ALL {
            assert_eq!(l.is_phase5(), !PHASE4_LEVELS.contains(&l.as_str()), "{l:?}");
        }
    }
}
