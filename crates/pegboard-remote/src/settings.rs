//! Settings sync, the remote half (phase 5 design, S5, S6, "설정 동기화"): a device seals the synced
//! settings with the account key, logs their hash and puts the blob on the server; every
//! member fetches the blob the log names, checks it against its own verified log, opens it
//! and writes what it read for the daemon (`synced.json` on a device, `synced-relay.json` on
//! a relay, 0600). The daemon only tightens with them (`pegboard_core::sync`).
//!
//! What the server can do: hide a newer `settings.set` (as it can hide any tail, phase 4 design,
//! "남는 위험") or withhold the blob. Then a member keeps what it last read. It cannot make a member
//! read settings the log does not name, an older blob, or another account's.

use crate::account::{append_entries, sync_log, sync_log_entries};
use crate::error::RemoteError;
use crate::server_api::ServerApi;
use crate::state::{self, RemoteState};
use pegboard_core::sync::{Behind, SyncedFile, SyncedSettings, SYNCED_FILE, SYNCED_RELAY_FILE};
use pegboard_tunnel::acctkey::{self, AccountKey};
use pegboard_tunnel::log::{Op, State};
use pegboard_tunnel::{Kind, MemberId};
use serde_json::json;
use std::path::{Path, PathBuf};

/// The sealed blob this device logged last, kept until the server has it (ciphertext only).
const PENDING_FILE: &str = "settings-sealed";

/// The file the daemon reads for this kind of member.
pub fn synced_file(home: &Path, kind: Kind) -> PathBuf {
    home.join(match kind {
        Kind::Device => SYNCED_FILE,
        Kind::Relay => SYNCED_RELAY_FILE,
    })
}

/// What a member made of the log's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pulled {
    /// The account has no synced settings.
    None,
    /// Read and written (or already written).
    Known(SyncedSettings),
    /// The log names settings this member has no key for (yet): written as unreadable, so
    /// the daemon makes no new session until it can read them.
    NoKey { version: u64 },
    /// The blob could not be had or did not open: what was written before stays.
    Kept { version: u64, why: String },
}

fn read_file(path: &Path) -> Option<SyncedFile> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write_file(path: &Path, f: &SyncedFile) -> Result<(), RemoteError> {
    let bytes = serde_json::to_vec(f).expect("settings serialise");
    // Unchanged: not written again (the daemon rereads a file that changed).
    if std::fs::read(path).is_ok_and(|b| b == bytes) {
        return Ok(());
    }
    state::write_private(path, &bytes)
}

impl ServerApi {
    /// The settings blob the server keeps; `None` when it has none.
    pub async fn settings_blob(&self) -> Result<Option<Vec<u8>>, RemoteError> {
        match self.call("GET", "/v1/blobs/settings", None).await {
            Ok(v) => v["blob"]
                .as_str()
                .and_then(pegboard_tunnel::unb64_vec)
                .map(Some)
                .ok_or_else(|| RemoteError::Other("the server's blob is malformed".into())),
            Err(RemoteError::Server { status: 404, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Puts the blob the log's last `settings.set` names.
    pub async fn put_settings_blob(&self, blob: &[u8]) -> Result<(), RemoteError> {
        self.call(
            "PUT",
            "/v1/blobs/settings",
            Some(json!({ "blob": pegboard_tunnel::b64(blob) })),
        )
        .await
        .map(|_| ())
    }
}

/// Brings the file the daemon reads in line with a verified log: fetches the blob the last
/// `settings.set` names, checks it, opens it and writes it.
pub async fn apply(
    home: &Path,
    api: &ServerApi,
    verified: &State,
    me: &MemberId,
) -> Result<Pulled, RemoteError> {
    let path = synced_file(home, me.kind());
    let Some(r) = verified.settings().copied() else {
        if !matches!(read_file(&path), Some(SyncedFile::None)) {
            write_file(&path, &SyncedFile::None)?;
        }
        return Ok(Pulled::None);
    };
    let before = read_file(&path);
    // A file that is there but does not parse is never overwritten with "unreadable": the
    // daemon keeps what it knew from it in memory, and that would forget it for good
    // (security review I-1). Settings read now replace it.
    let corrupt = before.is_none() && path.exists();
    let hash = pegboard_tunnel::b64(&r.hash);
    if let Some(SyncedFile::Known {
        settings, hash: h, ..
    }) = &before
    {
        if settings.version == r.version && h.as_deref() == Some(hash.as_str()) {
            return Ok(Pulled::Known(settings.clone()));
        }
        // Never back to an older version (a log whose tail is hidden; review m-5).
        if settings.version > r.version {
            return Ok(Pulled::Kept {
                version: r.version,
                why: "the log shows an older version than this member read".into(),
            });
        }
    }
    // What this member read before keeps tightening while the newer settings cannot be
    // read: a version it cannot open never loosens what it knew (security review C1).
    let last = match &before {
        Some(SyncedFile::Known { settings, .. }) => Some(settings.clone()),
        Some(SyncedFile::Unreadable { last, .. }) => last.clone(),
        _ => None,
    };
    let unreadable = SyncedFile::Unreadable {
        version: r.version,
        last,
    };
    let key = match acctkey::key_for(verified, r.epoch, me, api.keys()) {
        Ok(Some(k)) => k,
        Ok(None) | Err(_) => {
            if !corrupt {
                write_file(&path, &unreadable)?;
            }
            return Ok(Pulled::NoKey { version: r.version });
        }
    };
    let kept = |why: String| -> Result<Pulled, RemoteError> {
        match &before {
            // Settings read before stay in force; the file says since when a newer version
            // is not read (review m-4).
            Some(SyncedFile::Known {
                settings,
                hash,
                behind,
            }) => {
                if behind.as_ref().map(|b| b.version) != Some(r.version) {
                    let since = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    write_file(
                        &path,
                        &SyncedFile::Known {
                            settings: settings.clone(),
                            hash: hash.clone(),
                            behind: Some(Behind {
                                version: r.version,
                                since,
                            }),
                        },
                    )?;
                }
            }
            // Nothing read before (no file, or a file that says there are none while the
            // log names some) is unreadable: no new session.
            _ if !corrupt => write_file(&path, &unreadable)?,
            _ => {}
        }
        Ok(Pulled::Kept {
            version: r.version,
            why,
        })
    };
    // A server or network that fails is the same as a blob withheld (review I4).
    let mut blob = match api.settings_blob().await {
        Ok(b) => b,
        Err(e) => return kept(e.to_string()),
    };
    // This device logged it and the server lacks it: put it now (it checks the hash too).
    if me.kind() == Kind::Device
        && blob
            .as_ref()
            .is_none_or(|b| pegboard_tunnel::sha256(b) != r.hash)
    {
        if let Ok(pending) = std::fs::read(home.join(PENDING_FILE)) {
            if pegboard_tunnel::sha256(&pending) == r.hash
                && api.put_settings_blob(&pending).await.is_ok()
            {
                let _ = std::fs::remove_file(home.join(PENDING_FILE));
                blob = Some(pending);
            }
        }
    }
    let Some(blob) = blob else {
        return kept("the server does not have the settings yet".into());
    };
    let plain = match acctkey::open_settings(&key, &verified.account, &r, &blob) {
        Ok(p) => p,
        Err(e) => return kept(e.to_string()),
    };
    let settings = match SyncedSettings::parse(&plain, r.version) {
        Ok(s) => s,
        Err(e) => return kept(e),
    };
    write_file(
        &path,
        &SyncedFile::Known {
            settings: settings.clone(),
            hash: Some(hash),
            behind: None,
        },
    )?;
    Ok(Pulled::Known(settings))
}

/// A device's pull: syncs the log and applies its settings.
pub async fn pull(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
) -> Result<Pulled, RemoteError> {
    let (verified, _) = sync_log(home, api, st).await?;
    apply(home, api, &verified, &st.me).await
}

/// The settings as the log has them now (`None`: none yet), for an editor to start from.
pub async fn current(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
) -> Result<Option<SyncedSettings>, RemoteError> {
    match pull(home, api, st).await? {
        Pulled::None => Ok(None),
        Pulled::Known(s) => Ok(Some(s)),
        Pulled::NoKey { .. } => Err(RemoteError::Other(
            "this device has no account key yet; another device must open settings for it".into(),
        )),
        Pulled::Kept { why, .. } => Err(RemoteError::Other(format!(
            "the account's settings cannot be read now: {why}"
        ))),
    }
}

/// The key to seal with: the current epoch's, or a new epoch when there is none, when a
/// member holding the current one was removed, or when it does not open for this device.
/// Members that joined since get the current key (`key.wrap`).
async fn ensure_key(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
) -> Result<AccountKey, RemoteError> {
    let (verified, _) = sync_log(home, api, st).await?;
    let mine = if verified.epoch() == 0 || verified.epoch_stale() {
        None
    } else {
        acctkey::current_key(&verified, &st.me, api.keys())
            .ok()
            .flatten()
    };
    let key = match mine {
        Some(k) => k,
        None => {
            let key = AccountKey::generate(verified.epoch() + 1);
            let epoch = key.epoch();
            let k2 = &key;
            append_entries(home, api, st, |s| {
                if s.epoch() + 1 != epoch {
                    return Err(RemoteError::Other(
                        "another device changed the account key; try again".into(),
                    ));
                }
                Ok(Op::KeyEpoch {
                    epoch,
                    wraps: acctkey::wrap_all(k2, s).map_err(key_error)?,
                })
            })
            .await?;
            return Ok(key);
        }
    };
    wrap_newcomers(home, api, st, &key).await?;
    Ok(key)
}

fn key_error(e: acctkey::Error) -> RemoteError {
    RemoteError::Other(format!("account key: {e}"))
}

/// Gives the current key to every alive member that has none (after `device.add` or
/// `relay.add`). Needs the current key.
pub async fn wrap_newcomers(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
    key: &AccountKey,
) -> Result<(), RemoteError> {
    loop {
        let (verified, _) = sync_log(home, api, st).await?;
        if verified.epoch() != key.epoch() {
            return Ok(());
        }
        let Some(m) = verified.unwrapped_members().into_iter().next() else {
            return Ok(());
        };
        let epoch = key.epoch();
        let (k2, m) = (key, &m);
        append_entries(home, api, st, |s| {
            let keys = &s
                .member(m)
                .filter(|x| x.alive)
                .ok_or_else(|| RemoteError::Other("the member is gone".into()))?
                .keys;
            Ok(Op::KeyWrap {
                epoch,
                wrap: acctkey::wrap(k2, &s.account, m, keys).map_err(key_error)?,
            })
        })
        .await?;
    }
}

/// After `device.add`/`relay.add`: the newcomer gets the current key if this device has it,
/// once every alive member runs phase 5 rules (waiting up to `wait` for the newcomer to
/// report them). Failures leave it for the next settings change, which wraps newcomers too.
pub async fn wrap_after_add(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
    wait: std::time::Duration,
) {
    let until = tokio::time::Instant::now() + wait;
    loop {
        let Ok((verified, _)) = sync_log(home, api, st).await else {
            return;
        };
        if verified.epoch() == 0 || verified.epoch_stale() {
            return;
        }
        let Ok(Some(key)) = acctkey::current_key(&verified, &st.me, api.keys()) else {
            return;
        };
        let ready = match api.features().await {
            Ok(f) => pegboard_tunnel::log::can_sign_phase5(&verified, &f).is_ok(),
            Err(_) => false,
        };
        if ready {
            let _ = wrap_newcomers(home, api, st, &key).await;
            return;
        }
        if tokio::time::Instant::now() >= until {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

/// Seals `new` as the next version and logs it, then puts the blob. `based_on` is the
/// version the editor started from (`None`: none): when another device changed the settings
/// meanwhile the answer is a conflict, and the editor shows the newer ones.
pub async fn publish(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
    mut new: SyncedSettings,
    based_on: Option<u64>,
) -> Result<SyncedSettings, RemoteError> {
    if st.kind() != Kind::Device {
        return Err(RemoteError::Usage(
            "only a device changes the account's settings".into(),
        ));
    }
    let key = ensure_key(home, api, st).await?;
    let (verified, _, _) = sync_log_entries(home, api, st).await?;
    let now = verified.settings().map(|s| s.version);
    if now != based_on {
        return Err(RemoteError::Server {
            status: 409,
            code: "conflict".into(),
            message: "another device changed the settings; look at them again".into(),
        });
    }
    let version = now.unwrap_or(0) + 1;
    new.version = version;
    let new = new.checked().map_err(RemoteError::Usage)?;
    let blob = acctkey::seal_settings(&key, &verified.account, version, &new.to_bytes())
        .map_err(key_error)?;
    let r = acctkey::settings_ref(key.epoch(), version, &blob);
    // Kept until the server has it, so a failed put is tried again (`apply`).
    state::write_private(&home.join(PENDING_FILE), &blob)?;
    append_entries(home, api, st, move |s| {
        if s.settings().map(|x| x.version) != now || s.epoch() != r.epoch {
            return Err(RemoteError::Server {
                status: 409,
                code: "conflict".into(),
                message: "another device changed the settings; look at them again".into(),
            });
        }
        Ok(Op::SettingsSet { settings: r })
    })
    .await?;
    let _ = api.put_settings_blob(&blob).await;
    let (verified, _) = sync_log(home, api, st).await?;
    // The sealed copy stays until this device reads that version back from the server.
    if let Pulled::Known(s) = apply(home, api, &verified, &st.me).await? {
        if s.version == version {
            let _ = std::fs::remove_file(home.join(PENDING_FILE));
        }
    }
    Ok(new)
}

/// After a member is removed: a new key epoch, and the settings sealed again with it, so the
/// removed member cannot read what comes next (phase 5 design, "계정 키"). Nothing to do before the
/// account has settings.
pub async fn rotate_after_remove(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
) -> Result<(), RemoteError> {
    let (verified, _) = sync_log(home, api, st).await?;
    if verified.epoch() == 0 || !verified.epoch_stale() {
        return Ok(());
    }
    // The key first: the removed member must not read what comes next even when the
    // settings cannot be sealed again now (they are on the next change).
    let readable = match verified.settings() {
        None => None,
        Some(_) => current(home, api, st).await.ok().flatten(),
    };
    let _ = ensure_key(home, api, st).await?;
    if let Some(s) = readable {
        let v = s.version;
        publish(home, api, st, s, Some(v)).await?;
    }
    Ok(())
}

/// Settings still sealed with an older epoch than the log's (the device that changed the
/// key stopped before sealing them again): a member holding both keys seals them again, so
/// members that joined since can read them (security review m-6). Nothing to do otherwise.
pub async fn reseal_old_epoch(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
) -> Result<(), RemoteError> {
    let (verified, _) = sync_log(home, api, st).await?;
    let Some(r) = verified.settings().copied() else {
        return Ok(());
    };
    if st.kind() != Kind::Device
        || verified.epoch_stale()
        || r.epoch >= verified.epoch()
        || !matches!(
            acctkey::current_key(&verified, &st.me, api.keys()),
            Ok(Some(_))
        )
    {
        return Ok(());
    }
    if let Some(s) = current(home, api, st).await? {
        let v = s.version;
        publish(home, api, st, s, Some(v)).await?;
    }
    Ok(())
}
