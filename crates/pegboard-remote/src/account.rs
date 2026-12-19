//! A member's account, from the client's side (phase 4 design, "짝짓기와 부트스트랩", "클라이언트"): logging in
//! (as the first device with a bootstrap code, or by pairing), approving newcomers, keeping the
//! verified log, and the log entries a person makes (remove, grant, rename).
//!
//! Every decision is made on the log this member verified from its pinned root. What the
//! server says besides (presence, the newcomer's address) is shown, never trusted.

use crate::error::RemoteError;
use crate::keystore::KeyStore;
use crate::net::{Origin, Ws};
use crate::server_api::{self, ServerApi};
use crate::state::{self, RemoteState};
use futures_util::{SinkExt, StreamExt};
use pegboard_tunnel::log::{self, Level, NewMember, Op, SignedEntry, State};
use pegboard_tunnel::pair::{Answer, Hello, PairCode, Pairing, Role, Welcome};
use pegboard_tunnel::{Kind, MemberId, MemberKeys};
use std::path::Path;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

/// How long a pairing waits for the other side (the server's channel lives 10 minutes).
pub const PAIR_WAIT: Duration = Duration::from_secs(600);

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_utc()
}

/// This machine's OS as members show it (`macos-arm64`).
pub fn this_os() -> String {
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        a => a,
    };
    format!("{os}-{arch}")
}

/// Text from another member, made safe to show (control, format and direction characters
/// escaped), at most `max` characters.
pub fn shown(s: &str, max: usize) -> String {
    pegboard_core::confirm::details::display_text(s, max)
}

/// A member's keys for a server: the ones kept, or new ones.
fn keys_for(store: &dyn KeyStore, kind: Kind, origin: &Origin) -> Result<MemberKeys, RemoteError> {
    let server = origin.url();
    if let Some(k) = store
        .load(kind, &server)
        .map_err(|e| RemoteError::io("reading the key", e))?
    {
        return Ok(k);
    }
    store
        .create(kind, &server)
        .map_err(|e| RemoteError::io("keeping a new key", e))
}

/// The API client of a member that is in an account.
pub fn api_for(
    home: &Path,
    store: &dyn KeyStore,
    st: &RemoteState,
) -> Result<ServerApi, RemoteError> {
    let origin = Origin::parse(&st.server)?;
    let keys = store
        .load(st.kind(), &origin.url())
        .map_err(|e| RemoteError::io("reading the key", e))?
        .ok_or_else(|| {
            RemoteError::Other("this member's key is gone from the key store; log in again".into())
        })?;
    if MemberId::of(st.kind(), &keys.public().ed25519) != st.me {
        return Err(RemoteError::Other(
            "the key in the key store is not this member's".into(),
        ));
    }
    let ca = st.ca_file.as_ref().map(|f| home.join(f));
    let cfg = server_api::tls_for(ca.as_deref())?;
    Ok(ServerApi::new(
        origin,
        cfg,
        keys,
        st.kind(),
        Some(state::token_path(home, st.kind())),
    ))
}

/// Keeps a copy of the CA file in the home (so it outlives wherever it came from).
fn keep_ca(home: &Path, kind: Kind, src: Option<&Path>) -> Result<Option<String>, RemoteError> {
    let Some(src) = src else { return Ok(None) };
    let pem = std::fs::read(src).map_err(|e| RemoteError::io("reading the CA file", e))?;
    crate::net::client_config(Some(&pem))?;
    let dst = state::ca_path(home, kind);
    state::write_private(&dst, &pem)?;
    Ok(dst.file_name().map(|n| n.to_string_lossy().into_owned()))
}

fn already(home: &Path, kind: Kind) -> Result<(), RemoteError> {
    if let Some(st) = state::load(home, kind)? {
        let what = match kind {
            Kind::Device => "this device is in an account on {} already; `pegboard logout` first",
            Kind::Relay => {
                "this machine is a relay of an account on {} already; `pegboard relay forget` first"
            }
        };
        return Err(RemoteError::Usage(what.replace("{}", &st.server)));
    }
    Ok(())
}

/// The first device of an account: makes the root entry with the server admin's bootstrap
/// code, and pins its own key as the root.
pub async fn login_bootstrap(
    home: &Path,
    store: &dyn KeyStore,
    server: &str,
    ca: Option<&Path>,
    code: &str,
    name: &str,
) -> Result<RemoteState, RemoteError> {
    already(home, Kind::Device)?;
    let origin = Origin::parse(server)?;
    log::check_name(name).map_err(RemoteError::Usage)?;
    let ca_file = keep_ca(home, Kind::Device, ca)?;
    let cfg = server_api::tls_for(ca_file.as_ref().map(|f| home.join(f)).as_deref())?;
    let keys = keys_for(store, Kind::Device, &origin)?;
    let root = log::build(
        None,
        &keys,
        Op::Root {
            member: NewMember::new(Kind::Device, name, &this_os(), keys.public()),
        },
        now(),
    );
    let api = ServerApi::new(
        origin.clone(),
        cfg,
        keys,
        Kind::Device,
        Some(state::token_path(home, Kind::Device)),
    );
    let body = serde_json::json!({
        "code": code.trim(),
        "entry": pegboard_tunnel::b64(&root.entry),
        "sig": pegboard_tunnel::b64(&root.sig),
    });
    api.call_open("POST", "/v1/bootstrap", Some(body)).await?;
    let st = log::replay(&api.keys().public().ed25519, std::slice::from_ref(&root))?;
    let remote = RemoteState {
        v: 1,
        server: origin.url(),
        ca_file,
        account: st.account.clone(),
        me: api.me.clone(),
        root: api.keys().public().ed25519,
        head: st.head,
        ssh: Default::default(),
    };
    state::save(home, &remote)?;
    Ok(remote)
}

/// One line per log entry after the head this member knew: what changed and who did it
/// (design K16).
pub fn describe(st: &State, entries: &[SignedEntry], after: Option<u64>) -> Vec<String> {
    let name = |id: &MemberId| {
        st.member(id)
            .map(|m| shown(&m.name, 40))
            .unwrap_or_else(|| id.to_string())
    };
    entries
        .iter()
        .filter_map(|e| log::Entry::parse(&e.entry).ok())
        .filter(|e| after.is_none_or(|a| e.seq > a))
        .map(|e| {
            let by = name(&e.by);
            match &e.op {
                Op::Root { member } => {
                    format!("the account was made by {}", shown(&member.name, 40))
                }
                Op::DeviceAdd { member } => {
                    format!("device {} added by {by}", shown(&member.name, 40))
                }
                Op::RelayAdd { member } => {
                    format!("relay {} added by {by}", shown(&member.name, 40))
                }
                Op::Grant {
                    relay,
                    device,
                    levels,
                } => format!(
                    "{} may {} relay {} (granted by {by})",
                    name(device),
                    levels
                        .iter()
                        .map(|l| l.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    name(relay)
                ),
                Op::Ungrant {
                    relay,
                    device,
                    levels,
                } => format!(
                    "{} may no longer {} relay {} (by {by})",
                    name(device),
                    levels
                        .iter()
                        .map(|l| l.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    name(relay)
                ),
                Op::Remove { id, .. } => {
                    format!("{} {} removed by {by}", id.kind().as_str(), name(id))
                }
                Op::Rename { id, name: n } => format!(
                    "{} {} is now called {} (by {by})",
                    id.kind().as_str(),
                    id,
                    shown(n, 40)
                ),
                Op::KeyEpoch { epoch, .. } => {
                    format!("a new account key (epoch {epoch}) by {by}")
                }
                Op::KeyWrap { wrap, .. } => {
                    format!(
                        "the account key was given to {} by {by}",
                        name(&wrap.member)
                    )
                }
                Op::SettingsSet { settings } => {
                    format!("synced settings version {} by {by}", settings.version)
                }
            }
        })
        .collect()
}

/// Fetches the log, checks it against the head this member verified (no fork, no
/// rollback), verifies it from the pinned root, keeps the new head and returns the state
/// and the notices for what is new.
pub async fn sync_log(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
) -> Result<(State, Vec<String>), RemoteError> {
    let (v, notices, _) = sync_log_entries(home, api, st).await?;
    Ok((v, notices))
}

/// [`sync_log`], with the verified entries too (to bring to a relay the server keeps
/// behind).
pub async fn sync_log_entries(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
) -> Result<(State, Vec<String>, Vec<SignedEntry>), RemoteError> {
    let (entries, _) = api.log().await?;
    log::compare(&st.head, &entries)?;
    let verified = log::replay(&st.root, &entries)?;
    if verified.account != st.account {
        return Err(RemoteError::Other(
            "the server's log is of another account".into(),
        ));
    }
    let notices = describe(&verified, &entries, Some(st.head.seq));
    if verified.head != st.head {
        st.head = verified.head;
        state::save(home, st)?;
    }
    Ok((verified, notices, entries))
}

/// Builds, signs and posts the entry `op` makes from the current log, fetching again and
/// signing again when another entry got in first.
pub async fn append(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
    op: impl Fn(&State) -> Result<Op, RemoteError>,
) -> Result<State, RemoteError> {
    Ok(append_entries(home, api, st, op).await?.0)
}

/// [`append`], with the verified entries (the new one last).
pub async fn append_entries(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
    op: impl Fn(&State) -> Result<Op, RemoteError>,
) -> Result<(State, Vec<SignedEntry>), RemoteError> {
    for _ in 0..4 {
        let (mut verified, _, mut entries) = sync_log_entries(home, api, st).await?;
        let op = op(&verified)?;
        // The version gate (phase 5 design S3): a phase 5 entry only when every alive
        // member runs phase 5 rules.
        // Taking access back is never held up: a phase 4 member fails closed on it, which
        // is the safe side.
        if op.is_phase5() && !matches!(op, Op::Ungrant { .. }) {
            let features = api.features().await?;
            if let Err(log::StaleMember(m)) = log::can_sign_phase5(&verified, &features) {
                let name = verified
                    .member(&m)
                    .map(|x| shown(&x.name, 40))
                    .unwrap_or_else(|| m.to_string());
                return Err(RemoteError::OldMember(format!(
                    "{} {name} runs an older Pegboard; update it and try again",
                    m.kind().as_str()
                )));
            }
        }
        verified.check_new(&op)?;
        let e = log::build(Some(&verified), api.keys(), op, now());
        // Checked here first: a refusal says why, without a round trip.
        verified.clone().apply(&e)?;
        if api.append(&e).await?.is_some() {
            verified.apply(&e)?;
            entries.push(e);
            st.head = verified.head;
            state::save(home, st)?;
            return Ok((verified, entries));
        }
    }
    Err(RemoteError::Other(
        "the account log keeps changing; try again".into(),
    ))
}

// ---- pairing ----

async fn recv_bin(ws: &mut Ws, wait: Duration) -> Result<Vec<u8>, RemoteError> {
    let gone = || {
        RemoteError::Pair(
            "the pairing channel closed: the code was wrong, it expired, or the other side gave up"
                .into(),
        )
    };
    loop {
        match tokio::time::timeout(wait, ws.next()).await {
            Err(_) => {
                return Err(RemoteError::Pair(
                    "nobody answered the pairing in time".into(),
                ))
            }
            Ok(Some(Ok(Message::Binary(b)))) => return Ok(b.to_vec()),
            Ok(Some(Ok(
                Message::Ping(_) | Message::Pong(_) | Message::Text(_) | Message::Frame(_),
            ))) => continue,
            _ => return Err(gone()),
        }
    }
}

async fn send_bin(ws: &mut Ws, b: Vec<u8>) -> Result<(), RemoteError> {
    ws.send(Message::Binary(b.into()))
        .await
        .map_err(|_| RemoteError::Pair("the pairing channel closed".into()))
}

fn pair_failed(e: pegboard_tunnel::pair::PairError) -> RemoteError {
    RemoteError::Pair(format!("{e}"))
}

const TRIED_FILE: &str = "pair-tried";
/// Codes remembered as tried.
const TRIED_KEEP: usize = 64;

fn tried_codes(home: &Path) -> Vec<String> {
    std::fs::read_to_string(home.join(TRIED_FILE))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn remember_tried(home: &Path, code: &PairCode) -> Result<(), RemoteError> {
    let mut v = tried_codes(home);
    v.push(pegboard_tunnel::b64(&code.digest()));
    let start = v.len().saturating_sub(TRIED_KEEP);
    let text: String = v[start..].iter().map(|l| format!("{l}\n")).collect();
    state::write_private(&home.join(TRIED_FILE), text.as_bytes())
}

/// Runs the handshake to the end.
async fn handshake(ws: &mut Ws, p: &mut Pairing, wait: Duration) -> Result<(), RemoteError> {
    while !p.is_ready() {
        let m = recv_bin(ws, wait).await?;
        if let Some(out) = p.receive(&m).map_err(pair_failed)? {
            send_bin(ws, out).await?;
        }
    }
    Ok(())
}

/// Joins an account as a newcomer: a new device (`pegboard login` without a bootstrap code)
/// or a relay (`pegboard relay enroll`). `show_code` gets the code to show the person.
// What the two callers (`login`, `relay enroll`) choose; each value is used once.
#[allow(clippy::too_many_arguments)]
pub async fn join(
    home: &Path,
    store: &dyn KeyStore,
    kind: Kind,
    server: &str,
    ca: Option<&Path>,
    name: &str,
    version: &str,
    show_code: &mut (dyn FnMut(&str) + Send),
) -> Result<RemoteState, RemoteError> {
    already(home, kind)?;
    let origin = Origin::parse(server)?;
    log::check_name(name).map_err(RemoteError::Usage)?;
    let ca_file = keep_ca(home, kind, ca)?;
    let cfg = server_api::tls_for(ca_file.as_ref().map(|f| home.join(f)).as_deref())?;
    let keys = keys_for(store, kind, &origin)?;
    let (channel, _ticket, mut ws) = server_api::pair_open(&cfg, &origin).await?;
    let code = PairCode::new(channel);
    show_code(&code.display());
    let (mut p, m) = Pairing::start(Role::Newcomer, &origin.url(), &code);
    send_bin(&mut ws, m).await?;
    handshake(&mut ws, &mut p, PAIR_WAIT).await?;
    let hello = Hello {
        kind,
        name: name.to_owned(),
        os: this_os(),
        version: version.to_owned(),
        keys: keys.public(),
    };
    send_bin(
        &mut ws,
        p.send_sealed(&serde_json::to_vec(&hello).expect("json"))
            .map_err(pair_failed)?,
    )
    .await?;
    let answer = p
        .open_sealed(&recv_bin(&mut ws, PAIR_WAIT).await?)
        .map_err(pair_failed)?;
    let _ = ws.close(None).await;
    let w: Welcome = match serde_json::from_slice::<Answer>(&answer) {
        Ok(Answer::Welcome(w)) => w,
        Ok(Answer::Declined) => {
            return Err(RemoteError::Pair("the approving device said no".into()))
        }
        Err(_) => {
            return Err(RemoteError::Pair(
                "the approving device's answer is malformed".into(),
            ))
        }
    };
    // Verify from the root the approver gave (over the sealed channel, not the server).
    let api = ServerApi::new(
        origin.clone(),
        cfg,
        keys,
        kind,
        Some(state::token_path(home, kind)),
    );
    let (entries, _) = api.log().await?;
    log::compare(&w.head, &entries)?;
    let verified = log::replay(&w.root, &entries)?;
    if verified.account != w.account {
        return Err(RemoteError::Other(
            "the server's log is of another account than the approver's".into(),
        ));
    }
    let me = verified
        .member(&api.me)
        .filter(|m| m.alive && m.kind == kind && m.keys == api.keys().public())
        .ok_or_else(|| RemoteError::Other("the account log does not have this member".into()))?;
    let _ = me;
    let remote = RemoteState {
        v: 1,
        server: origin.url(),
        ca_file,
        account: verified.account.clone(),
        me: api.me.clone(),
        root: w.root,
        head: verified.head,
        ssh: Default::default(),
    };
    state::save(home, &remote)?;
    Ok(remote)
}

/// What the approving person is shown (phase 4 design, "위협과 대응", T8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApproveRequest {
    pub kind: Kind,
    pub name: String,
    pub os: String,
    pub version: String,
    pub fingerprint: String,
    /// The newcomer's address as the server saw it (the server's word).
    pub ip: String,
}

/// How `approve` asks the person.
pub trait ApproveUi: Send {
    /// Shows the request; true when the person says yes.
    fn confirm(&mut self, req: &ApproveRequest) -> bool;
    /// For a new device: give it `use` on this relay (which this device manages)?
    fn grant_use(&mut self, relay: &str) -> bool;
}

/// What `approve` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Approved {
    Added {
        kind: Kind,
        id: MemberId,
        name: String,
        granted: Vec<String>,
        /// For a relay: whether the approver got the phase 5 default levels on it
        /// (`PHASE5_RELAY_DEFAULTS`). False when a member still runs phase 4 rules or the
        /// relay did not report in time; `relay grant` gives them later.
        defaults: bool,
    },
    Declined,
}

/// Grants this device `PHASE5_RELAY_DEFAULTS` on `relay` once every alive member reports
/// phase 5 rules, waiting up to `wait` for them to.
pub async fn grant_phase5_defaults(
    home: &Path,
    api: &ServerApi,
    st: &mut RemoteState,
    relay: &MemberId,
    wait: Duration,
) -> Result<State, RemoteError> {
    let until = tokio::time::Instant::now() + wait;
    loop {
        let (verified, _, _) = sync_log_entries(home, api, st).await?;
        let ready = log::can_sign_phase5(&verified, &api.features().await?).is_ok();
        if ready || tokio::time::Instant::now() >= until {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let (me, r) = (api.me.clone(), relay.clone());
    append(home, api, st, |_| {
        Ok(Op::Grant {
            relay: r.clone(),
            device: me.clone(),
            levels: log::PHASE5_RELAY_DEFAULTS.to_vec(),
        })
    })
    .await
}

/// Approves a newcomer by the code its screen shows (design K22).
pub async fn approve(
    home: &Path,
    store: &dyn KeyStore,
    code: &str,
    ui: &mut dyn ApproveUi,
) -> Result<Approved, RemoteError> {
    let mut st = state::require(home, Kind::Device)?;
    let api = api_for(home, store, &st)?;
    let code = PairCode::parse(code)
        .ok_or_else(|| RemoteError::Usage("a pairing code looks like 4821-K7QM2X".into()))?;
    // A code gets one try from this device: whoever sits on the channel gets one guess.
    if tried_codes(home).contains(&pegboard_tunnel::b64(&code.digest())) {
        return Err(RemoteError::Pair(
            "this code was tried already; ask the newcomer for a new one".into(),
        ));
    }
    // The log is current before anything is asked.
    sync_log(home, &api, &mut st).await?;
    let mut ws = api
        .pair_approver(code.channel)
        .await
        .map_err(|e| match e.server_code() {
            Some(_) => RemoteError::Pair("no such pairing code (or it was used or expired)".into()),
            None => e,
        })?;
    // The server's note of where the newcomer connects from comes first.
    let ip = match tokio::time::timeout(Duration::from_secs(15), ws.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => serde_json::from_str::<serde_json::Value>(&t)
            .ok()
            .and_then(|v| v["newcomerIp"].as_str().map(|s| shown(s, 45)))
            .unwrap_or_default(),
        _ => return Err(RemoteError::Pair("the pairing channel closed".into())),
    };
    remember_tried(home, &code)?;
    let (mut p, m) = Pairing::start(Role::Approver, &api.origin.url(), &code);
    send_bin(&mut ws, m).await?;
    handshake(&mut ws, &mut p, PAIR_WAIT).await?;
    let hello: Hello = serde_json::from_slice(
        &p.open_sealed(&recv_bin(&mut ws, PAIR_WAIT).await?)
            .map_err(pair_failed)?,
    )
    .map_err(|_| RemoteError::Pair("the newcomer's introduction is malformed".into()))?;
    let req = ApproveRequest {
        kind: hello.kind,
        name: shown(&hello.name, 40),
        os: shown(&hello.os, 40),
        version: shown(&hello.version, 40),
        fingerprint: hello.keys.fingerprint(),
        ip,
    };
    let decline = |p: &mut Pairing| {
        p.send_sealed(&serde_json::to_vec(&Answer::Declined).expect("json"))
            .map_err(pair_failed)
    };
    if let Err(why) = log::check_name(&hello.name) {
        let d = decline(&mut p)?;
        send_bin(&mut ws, d).await?;
        return Err(RemoteError::Pair(format!(
            "the newcomer's name is not usable: {why}"
        )));
    }
    if !ui.confirm(&req) {
        let d = decline(&mut p)?;
        send_bin(&mut ws, d).await?;
        // Let the newcomer read it before the channel goes.
        let _ = tokio::time::timeout(Duration::from_secs(10), ws.next()).await;
        let _ = ws.close(None).await;
        return Ok(Approved::Declined);
    }
    let member = NewMember::new(hello.kind, &hello.name, &hello.os, hello.keys);
    let id = member.id.clone();
    let added = append(home, &api, &mut st, |_| {
        Ok(match hello.kind {
            Kind::Device => Op::DeviceAdd {
                member: member.clone(),
            },
            Kind::Relay => Op::RelayAdd {
                member: member.clone(),
            },
        })
    })
    .await;
    let mut verified = match added {
        Ok(v) => v,
        Err(e) => {
            if let Ok(d) = decline(&mut p) {
                let _ = send_bin(&mut ws, d).await;
            }
            return Err(e);
        }
    };
    // A new device: offer `use` on each relay this device manages (default no).
    let mut granted = Vec::new();
    if hello.kind == Kind::Device {
        let managed: Vec<(MemberId, String)> = verified
            .members()
            .filter(|m| {
                m.alive
                    && m.kind == Kind::Relay
                    && verified.levels(&m.id, &api.me).contains(&Level::Manage)
            })
            .map(|m| (m.id.clone(), m.name.clone()))
            .collect();
        for (relay, name) in managed {
            if ui.grant_use(&shown(&name, 40)) {
                let (r, d) = (relay.clone(), id.clone());
                verified = append(home, &api, &mut st, |_| {
                    Ok(Op::Grant {
                        relay: r.clone(),
                        device: d.clone(),
                        levels: vec![Level::Use],
                    })
                })
                .await?;
                granted.push(name);
            }
        }
    }
    let w = Answer::Welcome(Welcome {
        account: st.account.clone(),
        root: st.root,
        head: verified.head,
        approver: api.me.clone(),
    });
    send_bin(
        &mut ws,
        p.send_sealed(&serde_json::to_vec(&w).expect("json"))
            .map_err(pair_failed)?,
    )
    .await?;
    // Let the newcomer read it before the channel goes.
    let _ = tokio::time::timeout(Duration::from_secs(10), ws.next()).await;
    let _ = ws.close(None).await;
    // A new relay: the phase 5 defaults for the approver, as their own grant behind the
    // version gate (phase 5 design, S4). The relay reports its rules when it
    // first reads the log, right after joining.
    let defaults = hello.kind == Kind::Relay
        && grant_phase5_defaults(home, &api, &mut st, &id, Duration::from_secs(20))
            .await
            .is_ok();
    // The newcomer gets the account key, so it can read the synced settings (phase 5 design, "계정
    // 키").
    crate::settings::wrap_after_add(home, &api, &mut st, Duration::from_secs(20)).await;
    Ok(Approved::Added {
        kind: hello.kind,
        id,
        name: hello.name,
        granted,
        defaults,
    })
}

// ---- what a person changes ----

/// A member by name (case-insensitive, alive) or ID, from the verified log.
pub fn resolve(st: &State, what: &str, kind: Kind) -> Result<MemberId, RemoteError> {
    let id = match MemberId::parse(what) {
        Some(id) => id,
        None => st.by_name(what).map(|m| m.id.clone()).ok_or_else(|| {
            RemoteError::Usage(format!(
                "no {} called {what:?} in the account",
                kind.as_str()
            ))
        })?,
    };
    match st.member(&id) {
        Some(m) if m.alive && m.kind == kind => Ok(id),
        _ => Err(RemoteError::Usage(format!(
            "no {} {what:?} in the account",
            kind.as_str()
        ))),
    }
}

/// Removes a member (a device or a relay).
pub async fn remove(
    home: &Path,
    store: &dyn KeyStore,
    what: &str,
    kind: Kind,
    reason: &str,
) -> Result<MemberId, RemoteError> {
    let mut st = state::require(home, Kind::Device)?;
    let api = api_for(home, store, &st)?;
    let (verified, _) = sync_log(home, &api, &mut st).await?;
    let id = resolve(&verified, what, kind)?;
    let target = id.clone();
    let (after, entries) = append_entries(home, &api, &mut st, |_| {
        Ok(Op::Remove {
            id: target.clone(),
            reason: reason.to_owned(),
        })
    })
    .await?;
    tell_relays(&api, &st, &after, &entries).await;
    // A new key epoch and the settings sealed again (phase 5 design, "계정 키"). A failure is said,
    // and made good by the account role of a running daemon (or the next settings change): no
    // settings are logged on a stale epoch.
    if let Err(e) = crate::settings::rotate_after_remove(home, &api, &mut st).await {
        eprintln!(
            "pegboard: the account key could not be changed after the removal: {e}; \
             it is tried again while Pegboard runs (or run this again)"
        );
    }
    Ok(id)
}

/// After taking access away, this device opens a stream to each connected relay it may
/// use: the handshake carries its head, so a relay the server did not tell (phase 4 design, "남는
/// 위험", "tail hiding") fetches the log, and when the server keeps it from the relay, this device
/// brings the entries itself inside the end-to-end channel; the relay then closes what it
/// must. Failures change nothing.
pub async fn tell_relays(
    api: &ServerApi,
    st: &RemoteState,
    verified: &State,
    entries: &[SignedEntry],
) {
    let online: Vec<MemberId> = match api.presence().await {
        Ok(p) => p
            .into_iter()
            .filter(|p| p.online)
            .map(|p| p.relay)
            .collect(),
        Err(_) => return,
    };
    for m in verified
        .members()
        .filter(|m| m.alive && m.kind == Kind::Relay && online.contains(&m.id))
    {
        if !verified.levels(&m.id, &st.me).contains(&Level::Use) {
            continue;
        }
        let open = crate::client::Stream::open_with(
            api,
            verified,
            verified.head,
            Some(entries),
            &m.id,
            pegboard_core::version(),
        );
        if let Ok(Ok(s)) = tokio::time::timeout(Duration::from_secs(10), open).await {
            s.close().await;
        }
    }
}

/// Gives or takes levels on a relay.
pub async fn grant(
    home: &Path,
    store: &dyn KeyStore,
    relay: &str,
    device: &str,
    levels: Vec<Level>,
    give: bool,
) -> Result<(MemberId, MemberId), RemoteError> {
    let mut st = state::require(home, Kind::Device)?;
    let api = api_for(home, store, &st)?;
    let (verified, _) = sync_log(home, &api, &mut st).await?;
    let r = resolve(&verified, relay, Kind::Relay)?;
    let d = resolve(&verified, device, Kind::Device)?;
    let (r2, d2) = (r.clone(), d.clone());
    let (after, entries) = append_entries(home, &api, &mut st, |v| {
        Ok(if give {
            Op::Grant {
                relay: r2.clone(),
                device: d2.clone(),
                levels: levels.clone(),
            }
        } else {
            // Only the levels it holds, phase 4 ones first in an entry of their own: taking
            // back use or manage stays an entry a phase 4 member reads; the phase 5 ones
            // follow in a second entry (below).
            let held = v.levels(&r2, &d2);
            let take: Vec<Level> = levels
                .iter()
                .copied()
                .filter(|l| held.contains(l))
                .collect();
            let old: Vec<Level> = take.iter().copied().filter(|l| !l.is_phase5()).collect();
            let levels = if old.is_empty() { take } else { old };
            if levels.is_empty() {
                return Err(RemoteError::Usage(
                    "that device holds none of those levels on that relay".into(),
                ));
            }
            Op::Ungrant {
                relay: r2.clone(),
                device: d2.clone(),
                levels,
            }
        })
    })
    .await?;
    let (after, entries) = match after.levels(&r, &d) {
        held if !give && levels.iter().any(|l| l.is_phase5() && held.contains(l)) => {
            let take: Vec<Level> = levels
                .iter()
                .copied()
                .filter(|l| l.is_phase5() && held.contains(l))
                .collect();
            let (r2, d2) = (r.clone(), d.clone());
            append_entries(home, &api, &mut st, |_| {
                Ok(Op::Ungrant {
                    relay: r2.clone(),
                    device: d2.clone(),
                    levels: take.clone(),
                })
            })
            .await?
        }
        _ => (after, entries),
    };
    if !give {
        tell_relays(&api, &st, &after, &entries).await;
    }
    Ok((r, d))
}

/// Renames a member.
pub async fn rename(
    home: &Path,
    store: &dyn KeyStore,
    what: &str,
    kind: Kind,
    name: &str,
) -> Result<MemberId, RemoteError> {
    log::check_name(name).map_err(RemoteError::Usage)?;
    let mut st = state::require(home, Kind::Device)?;
    let api = api_for(home, store, &st)?;
    let (verified, _) = sync_log(home, &api, &mut st).await?;
    let id = resolve(&verified, what, kind)?;
    let target = id.clone();
    append(home, &api, &mut st, |_| {
        Ok(Op::Rename {
            id: target.clone(),
            name: name.to_owned(),
        })
    })
    .await?;
    Ok(id)
}

/// Takes this device out of its account, then forgets its key and state.
pub async fn logout(home: &Path, store: &dyn KeyStore) -> Result<(), RemoteError> {
    let mut st = state::require(home, Kind::Device)?;
    let api = api_for(home, store, &st)?;
    let me = st.me.clone();
    let r = append(home, &api, &mut st, |_| {
        Ok(Op::Remove {
            id: me.clone(),
            reason: "logout".into(),
        })
    })
    .await;
    match r {
        Ok(_) => {}
        // Removed already (by another device): forget all the same.
        Err(RemoteError::Removed { .. }) => {}
        Err(e) => return Err(e),
    }
    store
        .delete(Kind::Device, &st.server)
        .map_err(|e| RemoteError::io("forgetting the key", e))?;
    state::forget(home, Kind::Device);
    Ok(())
}
