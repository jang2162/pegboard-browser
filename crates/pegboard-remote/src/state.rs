//! What a member remembers about its account (design K17): `remote.json` for a client
//! device, `relay.json` for a relay. Both in the pegboard home, 0600, written atomically.

use crate::error::RemoteError;
use pegboard_tunnel::log::Head;
use pegboard_tunnel::{AccountId, Kind, MemberId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A member's account state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemoteState {
    pub v: u8,
    /// The server's public origin (`https://host[:port]`).
    pub server: String,
    /// A CA file kept in the home for a server with a private CA.
    #[serde(default)]
    pub ca_file: Option<String>,
    pub account: AccountId,
    /// This member's ID.
    pub me: MemberId,
    /// The root key the log is verified from (pinned when this member joined).
    #[serde(with = "pegboard_tunnel::keys::b64_32")]
    pub root: [u8; 32],
    /// The last head this member verified.
    pub head: Head,
    /// SSH aliases: `ssh-xxxxxxxx` → `ssh://…` (phase 4 design, "SSH 보조 전송").
    #[serde(default)]
    pub ssh: BTreeMap<String, String>,
}

impl RemoteState {
    pub fn kind(&self) -> Kind {
        self.me.kind()
    }
}

/// The state file of a kind of member.
pub fn state_path(home: &Path, kind: Kind) -> PathBuf {
    home.join(match kind {
        Kind::Device => "remote.json",
        Kind::Relay => "relay.json",
    })
}

/// The token cache of a kind of member.
pub fn token_path(home: &Path, kind: Kind) -> PathBuf {
    home.join(match kind {
        Kind::Device => "remote-token",
        Kind::Relay => "relay-token",
    })
}

/// Where a copied CA file is kept.
pub fn ca_path(home: &Path, kind: Kind) -> PathBuf {
    home.join(match kind {
        Kind::Device => "remote-ca.pem",
        Kind::Relay => "relay-ca.pem",
    })
}

pub fn load(home: &Path, kind: Kind) -> Result<Option<RemoteState>, RemoteError> {
    let p = state_path(home, kind);
    match std::fs::read(&p) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| RemoteError::Other(format!("{} is not readable: {e}", p.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(RemoteError::io("reading the account state", e)),
    }
}

/// The state, or `NotLoggedIn`.
pub fn require(home: &Path, kind: Kind) -> Result<RemoteState, RemoteError> {
    load(home, kind)?.ok_or(RemoteError::NotLoggedIn)
}

pub fn save(home: &Path, st: &RemoteState) -> Result<(), RemoteError> {
    // The daemon's account role and a CLI command share the file: a head older than the
    // one on disk (of the same account) is never written over it.
    if let Ok(Some(on_disk)) = load(home, st.kind()) {
        if on_disk.account == st.account && on_disk.head.seq > st.head.seq {
            let mut keep = st.clone();
            keep.head = on_disk.head;
            let bytes = serde_json::to_vec_pretty(&keep).expect("state serialises");
            return write_private(&state_path(home, st.kind()), &bytes);
        }
    }
    let bytes = serde_json::to_vec_pretty(st).expect("state serialises");
    write_private(&state_path(home, st.kind()), &bytes)
}

/// Writes `bytes` to `path` as a 0600 file, atomically (a temporary file, then rename).
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), RemoteError> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| RemoteError::io("creating the pegboard home", e))?;
    // Unique per write: two writers in one process (the daemon's account role and a
    // command) never share a temporary file.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = dir.join(format!(
        ".{}.{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("state"),
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&tmp)
        .map_err(|e| RemoteError::io("writing the account state", e))?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| RemoteError::io("writing the account state", e))?;
    std::fs::rename(&tmp, path).map_err(|e| RemoteError::io("writing the account state", e))
}

/// Forgets a member's state, token cache and CA copy.
pub fn forget(home: &Path, kind: Kind) {
    for p in [
        state_path(home, kind),
        token_path(home, kind),
        ca_path(home, kind),
    ] {
        let _ = std::fs::remove_file(p);
    }
    if kind == Kind::Relay {
        // A relay's claims are of that enrolment only.
        let _ = std::fs::remove_file(home.join(crate::relay::claims::FILE));
    }
}
