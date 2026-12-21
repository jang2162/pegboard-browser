//! `pegboard relay run` (design 6.7, K15, K18, K19): keeps one outbound WebSocket to the
//! server, verifies every stream's device with Noise and the verified log (never the
//! server's word), and answers it within the allow-list and caps.
//!
//! Exit codes: 0 when this relay was removed from its account (its key and state are gone:
//! launchd does not start it again), 1 when its executable changed (launchd starts the new
//! one) or on a fatal error, 2 when this machine is not enrolled.

use super::audit::Audit;
use super::caps::Caps;
use super::channels::{self, Ctx};
use super::claims::{Canon, Claims, Events, Status};
use super::confirm::{Confirms, Feed};
use super::filter::{self, DaemonLink, Peer};
use super::recording::Origins;
use super::screen::{Credit, ScreenStream};
use crate::account;
use crate::error::RemoteError;
use crate::keystore::KeyStore;
use crate::server_api::ServerApi;
use crate::state::{self, RemoteState};
use futures_util::{SinkExt, StreamExt};
use pegboard_protocol::Request;
use pegboard_tunnel::channel::{self, AcceptPayload, Channel, Opened, Session};
use pegboard_tunnel::frame::{Notice, RelayFrame};
use pegboard_tunnel::log::{self, Level, SignedEntry, State};
use pegboard_tunnel::{Kind, MemberId};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Notify};
use tokio_tungstenite::tungstenite::Message;

pub const EXIT_REMOVED: i32 = 0;
pub const EXIT_RESTART: i32 = 1;
pub const EXIT_NOT_ENROLLED: i32 = 2;
/// Streams at once (the server's per-relay limit).
const MAX_STREAMS: usize = 32;
/// Streams of one device at once (the server's per-device limit, phase 4), so no device
/// takes the relay's places from the others, even during its handshakes.
const MAX_DEVICE_STREAMS: usize = 16;
/// `screen` streams of one device at once (the account role opens two, design 3a-32), and
/// on the relay at once (design 3a-88).
pub const MAX_DEVICE_SCREENS: usize = 2;
pub const MAX_SCREENS: usize = 4;

#[derive(Clone, Debug)]
pub struct Opts {
    /// The longest wait between reconnections (1 s doubling to this, with jitter).
    pub backoff_max: Duration,
    /// Silence from the server after which the connection is dropped.
    pub dead: Duration,
    /// A stream with no request for this long is closed.
    pub stream_idle: Duration,
    /// How often the executable is compared with the one that started (`None`: never).
    pub check_binary: Option<Duration>,
    /// How long open streams may finish once the executable changed.
    pub drain: Duration,
    /// The file watched for a new version (default: this executable).
    pub exe: Option<PathBuf>,
    /// How often the log is fetched again without a notice.
    pub resync: Duration,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            backoff_max: Duration::from_secs(60),
            dead: Duration::from_secs(60),
            stream_idle: Duration::from_secs(600),
            check_binary: Some(Duration::from_secs(60)),
            drain: Duration::from_secs(30),
            exe: None,
            resync: Duration::from_secs(60),
        }
    }
}

#[derive(Clone)]
struct LogView {
    remote: RemoteState,
    state: State,
    entries: Vec<SignedEntry>,
}

struct StreamHandle {
    device: MemberId,
    /// The channel named inside the handshake, once it is read.
    channel: Option<Channel>,
    tx: mpsc::UnboundedSender<Vec<u8>>,
}

/// The method a device uses, inside the end-to-end channel, to bring the log entries this
/// relay lacks (design 11, tail hiding). The relay verifies and applies them itself.
pub use crate::client::LOG_METHOD;

struct Shared {
    home: PathBuf,
    api: ServerApi,
    caps: Caps,
    audit: Arc<Audit>,
    /// Which device made which remote session (the `recording` channel's origin check).
    origins: Arc<Origins>,
    /// Heads devices showed beyond the canonical log, and the entries they brought
    /// (`claims`), with a revision.
    claims: Mutex<(u64, Claims)>,
    /// Streams past their checks that serve requests (ended when the relay fails closed;
    /// streams in their handshake or bringing entries are checked on their own).
    serving: Mutex<HashSet<u32>>,
    link: Arc<dyn DaemonLink>,
    log: Mutex<Arc<LogView>>,
    /// Bumped whenever `log` changes.
    log_gen: AtomicU64,
    streams: Mutex<HashMap<u32, StreamHandle>>,
    /// Each device's confirm stream (one a device: a new one replaces it).
    confirm_streams: Mutex<HashMap<MemberId, u32>>,
    out: Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>>,
    draining: AtomicBool,
    version: String,
    opts: Opts,
}

enum Ended {
    Removed,
    Restart,
    Lost(String),
}

impl Shared {
    fn send(&self, f: RelayFrame) {
        if let Some(o) = self.out.lock().unwrap().as_ref() {
            let _ = o.send(f.encode());
        }
    }

    fn name_of(&self, id: &MemberId) -> String {
        self.log
            .lock()
            .unwrap()
            .state
            .member(id)
            .map(|m| account::shown(&m.name, 40))
            .unwrap_or_default()
    }

    /// Fetches and verifies the log (fork and rollback refused), keeps the new head.
    async fn sync(&self) -> Result<(), RemoteError> {
        let (entries, _) = self.api.log().await?;
        let mut remote = self.log.lock().unwrap().remote.clone();
        log::compare(&remote.head, &entries)?;
        let verified = log::replay(&remote.root, &entries)?;
        if verified.account != remote.account {
            return Err(RemoteError::Other(
                "the server's log is of another account".into(),
            ));
        }
        if verified.head != remote.head {
            remote.head = verified.head;
            state::save(&self.home, &remote)?;
        }
        let seq = verified.head.seq;
        let for_settings = verified.clone();
        *self.log.lock().unwrap() = Arc::new(LogView {
            remote,
            state: verified,
            entries,
        });
        self.log_gen.fetch_add(1, Ordering::SeqCst);
        *self.api.known.lock().unwrap() = Some(seq);
        let me = self.me();
        let _ = self.update_claims(|c, canon| Ok(c.reconcile(canon, &me)));
        // The account's synced settings for this machine (design 6.4.4). A failure keeps
        // what was read before; the next sync tries again.
        // (Without a network round trip when the file already has the logged version.)
        match crate::settings::apply(&self.home, &self.api, &for_settings, &me).await {
            Ok(crate::settings::Pulled::Kept { why, .. }) => {
                self.audit
                    .event("settings.kept", serde_json::json!({ "why": why }));
            }
            Err(e) => {
                self.audit
                    .event("settings.kept", serde_json::json!({ "why": e.to_string() }));
            }
            Ok(_) => {}
        }
        Ok(())
    }

    /// Changes the claims with `f`, which runs (verifying signatures) without holding a lock;
    /// again if the log or the claims changed meanwhile. Saves them, audits what `f` found,
    /// and closes what must be closed.
    fn update_claims(
        &self,
        f: impl Fn(&mut Claims, &Canon) -> Result<Events, String>,
    ) -> Result<Events, String> {
        loop {
            let gen = self.log_gen.load(Ordering::SeqCst);
            let view = self.log.lock().unwrap().clone();
            let (rev, mut claims) = self.claims.lock().unwrap().clone();
            let canon = Canon {
                state: &view.state,
                entries: &view.entries,
            };
            let ev = f(&mut claims, &canon)?;
            let mut held = self.claims.lock().unwrap();
            if held.0 != rev || self.log_gen.load(Ordering::SeqCst) != gen {
                continue;
            }
            if claims.saved_part() != held.1.saved_part() {
                claims.save(&self.home);
            }
            *held = (rev + 1, claims);
            drop(held);
            for (name, v) in &ev {
                self.audit.event(name, v.clone());
            }
            self.enforce();
            return Ok(ev);
        }
    }

    /// Entries `who` brought: only its own claim is copied and changed (verifying outside
    /// the locks), then put back unless it or the log changed meanwhile.
    fn bring_entries(&self, who: &MemberId, entries: &[SignedEntry]) -> Result<Events, String> {
        loop {
            let gen = self.log_gen.load(Ordering::SeqCst);
            let view = self.log.lock().unwrap().clone();
            let Some(mut c) = self.claims.lock().unwrap().1.of(who).cloned() else {
                return Err("no claim".into());
            };
            let canon = Canon {
                state: &view.state,
                entries: &view.entries,
            };
            let rev = c.rev;
            let mut ev = c.extend(&canon, entries)?;
            let mut held = self.claims.lock().unwrap();
            if self.log_gen.load(Ordering::SeqCst) != gen
                || held.1.of(who).map(|x| x.rev) != Some(rev)
            {
                continue;
            }
            let before = held.1.saved_part();
            held.1.put(c, &mut ev);
            if held.1.saved_part() != before {
                held.1.save(&self.home);
            }
            held.0 += 1;
            drop(held);
            for (name, v) in &ev {
                self.audit.event(name, v.clone());
            }
            self.enforce();
            return Ok(ev);
        }
    }

    fn stale(&self) -> bool {
        self.claims.lock().unwrap().1.stale()
    }

    /// Fail closed while stale (every stream but those catching up ends), and close the
    /// streams of devices that lost `use`.
    fn enforce(&self) {
        if self.stale() {
            let others: Vec<u32> = self.serving.lock().unwrap().drain().collect();
            for s in others {
                if let Some(h) = self.streams.lock().unwrap().remove(&s) {
                    self.send(RelayFrame::Close {
                        stream: s,
                        reason: "log_withheld".into(),
                    });
                    self.audit.event(
                        "stream.close",
                        serde_json::json!({ "device": h.device, "reason": "fail_closed" }),
                    );
                }
            }
        }
        self.close_revoked();
    }

    fn me(&self) -> MemberId {
        self.api.me.clone()
    }

    /// Closes stream `id` now (its task ends when it next looks), telling the device why.
    fn close_stream(&self, id: u32, reason: &str) {
        self.serving.lock().unwrap().remove(&id);
        if let Some(h) = self.streams.lock().unwrap().remove(&id) {
            self.send(RelayFrame::Close {
                stream: id,
                reason: reason.into(),
            });
            self.audit.event(
                "stream.close",
                serde_json::json!({ "device": h.device, "reason": reason }),
            );
        }
    }

    fn alive_me(&self) -> bool {
        self.log.lock().unwrap().state.alive(&self.me())
    }

    /// The canonical log's levels, less what any brought chain took away.
    fn levels_of(&self, device: &MemberId) -> Vec<Level> {
        if device.kind() != Kind::Device {
            return Vec::new();
        }
        let view = self.log.lock().unwrap().clone();
        if !view.state.alive(device) {
            return Vec::new();
        }
        self.claims
            .lock()
            .unwrap()
            .1
            .levels(&view.state, &self.me(), device)
    }

    /// The canonical log's levels alone: who may make a claim (a brought chain cannot take
    /// that away, or a forged chain would silence the honest device).
    fn canonical_levels(&self, device: &MemberId) -> Vec<Level> {
        if device.kind() != Kind::Device {
            return Vec::new();
        }
        self.log.lock().unwrap().state.levels(&self.me(), device)
    }

    /// Closes the streams of devices that lost the levels of their stream's channel (or
    /// were removed): `use` for `core`, `confirm` for `confirm`, and so on.
    /// Streams being served are judged by the canonical log less what brought chains took
    /// away; the others (in their handshake, or bringing entries) by the canonical log, so a
    /// forged chain cannot cut off the device that comes to dispute it. A stream whose
    /// handshake was not read yet needs some level on this relay.
    fn close_revoked(&self) {
        let serving = self.serving.lock().unwrap().clone();
        let revoked: Vec<(u32, MemberId)> = self
            .streams
            .lock()
            .unwrap()
            .iter()
            .filter(|(id, h)| {
                let lv = if serving.contains(id) {
                    self.levels_of(&h.device)
                } else {
                    self.canonical_levels(&h.device)
                };
                match h.channel {
                    Some(ch) => !ch.allowed(&lv),
                    None => lv.is_empty(),
                }
            })
            .map(|(id, h)| (*id, h.device.clone()))
            .collect();
        for (id, dev) in revoked {
            self.streams.lock().unwrap().remove(&id);
            self.send(RelayFrame::Close {
                stream: id,
                reason: "revoked".into(),
            });
            self.audit.event(
                "stream.close",
                serde_json::json!({ "device": dev, "reason": "revoked" }),
            );
        }
    }
}

fn write_state(home: &Path, connected: Option<&str>, error: Option<&str>) {
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let mut v = std::fs::read(home.join("relay-state.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if connected.is_some() {
        v["lastConnected"] = now.clone().into();
        v["lastError"] = serde_json::Value::Null;
    }
    if let Some(e) = error {
        v["lastError"] = serde_json::json!({ "at": now, "error": e });
    }
    v["pid"] = std::process::id().into();
    let _ = state::write_private(&home.join("relay-state.json"), v.to_string().as_bytes());
}

impl Shared {
    /// Whether this relay is removed, on proof: the server's "removed" answer carries the
    /// log, and that log, verified from the pinned root and continuing the head this relay
    /// knows, must say so. The server's word alone never deletes the key.
    fn confirmed_removed(&self, e: &RemoteError) -> bool {
        let RemoteError::Removed { entries } = e else {
            return false;
        };
        // The entries after the canonical head, applied to the canonical state.
        let view = self.log.lock().unwrap().clone();
        if view.entries.is_empty() {
            return false;
        }
        let mut st = view.state.clone();
        for e in entries {
            let Ok(p) = log::Entry::parse(&e.entry) else {
                return false;
            };
            if p.seq <= st.head.seq {
                if view.entries.get(p.seq as usize).map(|k| k.hash()) != Some(e.hash()) {
                    return false;
                }
                continue;
            }
            if st.apply(e).is_err() {
                return false;
            }
        }
        st.account == view.remote.account && !st.alive(&self.me())
    }
}

/// The executable (or `exe`) as it is now: its modification time and size.
fn exe_stamp(exe: Option<&Path>) -> Option<(std::time::SystemTime, u64)> {
    let exe = match exe {
        Some(p) => p.to_owned(),
        None => pegboard_core::launcher::self_exe().ok()?,
    };
    let m = std::fs::metadata(exe).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Runs the relay until it is removed, its executable changes or it fails.
pub async fn run(
    paths: &pegboard_core::paths::Paths,
    store: &dyn KeyStore,
    link: Arc<dyn DaemonLink>,
    opts: Opts,
) -> i32 {
    let home = paths.home.clone();
    let remote = match state::load(&home, Kind::Relay) {
        Ok(Some(r)) => r,
        Ok(None) => {
            eprintln!("pegboard relay: this machine is not enrolled; run `pegboard relay enroll --server <URL>`");
            return EXIT_NOT_ENROLLED;
        }
        Err(e) => {
            eprintln!("pegboard relay: {e}");
            return EXIT_RESTART;
        }
    };
    let caps = match super::caps::load_caps(paths) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("pegboard relay: relay.toml cannot be used, not starting: {e}");
            write_state(&home, None, Some("relay.toml cannot be used"));
            return EXIT_RESTART;
        }
    };
    let api = match account::api_for(&home, store, &remote) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("pegboard relay: {e}");
            return EXIT_RESTART;
        }
    };
    let claims = Claims::load(&home, &api.me, &remote.account);
    let shared = Arc::new(Shared {
        home: home.clone(),
        api,
        caps,
        audit: Arc::new(Audit::new(&home)),
        origins: Arc::new(Origins::load(&home)),
        claims: Mutex::new((0, claims)),
        serving: Mutex::new(HashSet::new()),
        link,
        log: Mutex::new(Arc::new(LogView {
            state: empty_state(&remote),
            remote,
            entries: Vec::new(),
        })),
        log_gen: AtomicU64::new(0),
        streams: Mutex::new(HashMap::new()),
        confirm_streams: Mutex::new(HashMap::new()),
        out: Mutex::new(None),
        draining: AtomicBool::new(false),
        version: pegboard_core::version().to_owned(),
        opts: opts.clone(),
    });
    // The executable changed: stop taking streams, let the open ones finish, then exit 1.
    let restart = Arc::new(Notify::new());
    if let Some(every) = opts.check_binary {
        let (shared, restart) = (shared.clone(), restart.clone());
        let exe = opts.exe.clone();
        let first = exe_stamp(exe.as_deref());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                if exe_stamp(exe.as_deref()) != first {
                    shared.draining.store(true, Ordering::SeqCst);
                    shared.audit.event(
                        "relay.restart",
                        serde_json::json!({ "why": "the executable changed" }),
                    );
                    let until = Instant::now() + shared.opts.drain;
                    while !shared.streams.lock().unwrap().is_empty() && Instant::now() < until {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                    restart.notify_one();
                    return;
                }
            }
        });
    }
    let mut backoff = Duration::from_secs(1);
    loop {
        let ended = tokio::select! {
            e = serve_once(&shared) => e,
            _ = restart.notified() => Ended::Restart,
        };
        *shared.out.lock().unwrap() = None;
        shared.streams.lock().unwrap().clear();
        match ended {
            Ended::Removed => {
                let server = shared.log.lock().unwrap().remote.server.clone();
                let _ = store.delete(Kind::Relay, &server);
                state::forget(&home, Kind::Relay);
                let _ = std::fs::remove_file(home.join(super::claims::FILE));
                shared.audit.event("relay.removed", serde_json::json!({}));
                write_state(&home, None, Some("removed from the account"));
                eprintln!(
                    "pegboard relay: this relay was removed from its account; its key is forgotten"
                );
                return EXIT_REMOVED;
            }
            Ended::Restart => return EXIT_RESTART,
            Ended::Lost(why) => {
                write_state(&home, None, Some(&why));
                eprintln!("pegboard relay: disconnected: {why}");
                // 1 s doubling to the maximum, with up to half of it as jitter.
                let jitter = Duration::from_millis(
                    rand::random::<u64>() % (backoff.as_millis() as u64 / 2 + 1),
                );
                tokio::select! {
                    _ = tokio::time::sleep(backoff + jitter) => {}
                    _ = restart.notified() => return EXIT_RESTART,
                }
                backoff = (backoff * 2).min(opts.backoff_max);
            }
        }
        if shared.draining.load(Ordering::SeqCst) {
            return EXIT_RESTART;
        }
    }
}

/// A state with no members, until the first sync.
fn empty_state(remote: &RemoteState) -> State {
    // A log of the root alone cannot be made without its entry; the first sync replaces this.
    // Nothing is allowed until then: a placeholder that knows nobody.
    let _ = remote;
    State::nobody()
}

async fn serve_once(shared: &Arc<Shared>) -> Ended {
    if let Err(e) = shared.sync().await {
        return if shared.confirmed_removed(&e) {
            Ended::Removed
        } else {
            Ended::Lost(e.to_string())
        };
    }
    if !shared.alive_me() {
        return Ended::Removed;
    }
    let ws = match shared.api.tunnel_relay().await {
        Ok(ws) => ws,
        Err(e) if shared.confirmed_removed(&e) => return Ended::Removed,
        Err(e) => return Ended::Lost(e.to_string()),
    };
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    *shared.out.lock().unwrap() = Some(tx);
    shared.send(RelayFrame::Status {
        version: shared.version.clone(),
        os: account::this_os(),
    });
    write_state(&shared.home, Some("connected"), None);
    shared.audit.event("relay.connect", serde_json::json!({}));
    let writer = tokio::spawn(async move {
        while let Some(b) = rx.recv().await {
            if sink.send(Message::Binary(b.into())).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });
    // The log is fetched again now and then, whatever the server says (design review M3).
    // (Its own timer: the silence limit counts from the last message, whatever resyncs.)
    let mut resync = tokio::time::interval(shared.opts.resync);
    resync.tick().await;
    let mut heard = tokio::time::Instant::now();
    let ended = loop {
        let next = tokio::select! {
            m = stream.next() => Some(m),
            _ = resync.tick() => None,
            _ = tokio::time::sleep_until(heard + shared.opts.dead) => {
                break Ended::Lost("the server went silent".into())
            }
        };
        let Some(next) = next else {
            match shared.sync().await {
                Ok(()) if !shared.alive_me() => break Ended::Removed,
                Ok(()) => shared.enforce(),
                Err(e) if shared.confirmed_removed(&e) => break Ended::Removed,
                Err(e) => shared
                    .audit
                    .event("log.error", serde_json::json!({ "error": e.to_string() })),
            }
            continue;
        };
        heard = tokio::time::Instant::now();
        let msg = match next {
            Some(Ok(m)) => m,
            _ => break Ended::Lost("the server closed the connection".into()),
        };
        let b = match msg {
            Message::Binary(b) => b,
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => continue,
            Message::Text(_) => continue,
            Message::Close(_) => break Ended::Lost("the server closed the connection".into()),
        };
        let Ok(frame) = RelayFrame::decode(&b) else {
            break Ended::Lost("a malformed frame from the server".into());
        };
        match frame {
            RelayFrame::Open {
                stream: id,
                device,
                channel,
            } => open_stream(shared, id, device, &channel),
            RelayFrame::Data { stream: id, bytes } => {
                if let Some(h) = shared.streams.lock().unwrap().get(&id) {
                    let _ = h.tx.send(bytes);
                }
            }
            RelayFrame::Close { stream: id, .. } => {
                shared.streams.lock().unwrap().remove(&id);
            }
            RelayFrame::Notice(Notice::LogUpdated { seq }) => {
                shared
                    .audit
                    .event("log.updated", serde_json::json!({ "seq": seq }));
                match shared.sync().await {
                    Ok(()) => {
                        if !shared.alive_me() {
                            break Ended::Removed;
                        }
                        shared.enforce();
                    }
                    Err(e) if shared.confirmed_removed(&e) => break Ended::Removed,
                    Err(e) => {
                        shared
                            .audit
                            .event("log.error", serde_json::json!({ "error": e.to_string() }));
                        break Ended::Lost(e.to_string());
                    }
                }
            }
            RelayFrame::Notice(Notice::RelayRemoved) => {
                // The server's word: believed only once the log says so.
                match shared.sync().await {
                    Ok(()) if !shared.alive_me() => break Ended::Removed,
                    Err(e) if shared.confirmed_removed(&e) => break Ended::Removed,
                    _ => {}
                }
            }
            RelayFrame::Ping => shared.send(RelayFrame::Pong),
            RelayFrame::Pong => {}
            // Frames a relay sends, not receives.
            RelayFrame::Accept { .. } | RelayFrame::Refuse { .. } | RelayFrame::Status { .. } => {}
        }
    };
    *shared.out.lock().unwrap() = None;
    shared.streams.lock().unwrap().clear();
    writer.abort();
    ended
}

/// The server says a device opens a stream: a quick refusal when the log already says no
/// (the real check comes with the handshake).
fn open_stream(shared: &Arc<Shared>, id: u32, device: MemberId, channel: &str) {
    let refuse = |reason: &str, why: &str| {
        shared.send(RelayFrame::Refuse {
            stream: id,
            reason: reason.into(),
        });
        shared.audit.event(
            "stream.refuse",
            serde_json::json!({ "device": device, "reason": why }),
        );
    };
    if shared.draining.load(Ordering::SeqCst) {
        return refuse("busy", "restarting");
    }
    // The quick check by the canonical log: a device a brought chain silenced may still
    // come to make its claim (the handshake's checks decide). The channel the server names
    // is not believed (the server may change it): the one inside the handshake is judged.
    let _ = channel;
    if shared.canonical_levels(&device).is_empty() {
        return refuse("not_allowed", "no level on this relay");
    }
    {
        let streams = shared.streams.lock().unwrap();
        if streams.len() >= MAX_STREAMS {
            drop(streams);
            return refuse("busy", "too many streams");
        }
        if streams.values().filter(|h| h.device == device).count() >= MAX_DEVICE_STREAMS {
            drop(streams);
            return refuse("busy", "too many streams of this device");
        }
    }
    let (tx, rx) = mpsc::unbounded_channel();
    shared.streams.lock().unwrap().insert(
        id,
        StreamHandle {
            device: device.clone(),
            channel: None,
            tx,
        },
    );
    shared.send(RelayFrame::Accept { stream: id });
    let shared = shared.clone();
    tokio::spawn(async move {
        let reason = stream_task(&shared, id, device.clone(), rx).await;
        shared.serving.lock().unwrap().remove(&id);
        let was_open = shared.streams.lock().unwrap().remove(&id).is_some();
        if was_open {
            shared.send(RelayFrame::Close {
                stream: id,
                reason: reason.clone(),
            });
        }
        shared.audit.event(
            "stream.close",
            serde_json::json!({ "device": device, "reason": reason }),
        );
    });
}

/// One stream: the handshake and its checks, then requests until it ends. The reason.
async fn stream_task(
    shared: &Arc<Shared>,
    id: u32,
    said: MemberId,
    mut rx: mpsc::UnboundedReceiver<Vec<u8>>,
) -> String {
    let refuse = |reason: &str, why: String| {
        shared.audit.event(
            "stream.refuse",
            serde_json::json!({ "device": said, "reason": why }),
        );
        reason.to_owned()
    };
    let Ok(Some(m1)) = tokio::time::timeout(Duration::from_secs(20), rx.recv()).await else {
        return "timeout".into();
    };
    let Ok((resp, peer, open)) = channel::respond(shared.api.keys(), &m1) else {
        return refuse("not_allowed", "the end-to-end handshake failed".into());
    };
    // The device is whoever holds the static key the handshake proved, as the log has it.
    let proven = {
        let l = shared.log.lock().unwrap();
        let found = l
            .state
            .members()
            .find(|m| m.alive && m.kind == Kind::Device && m.keys.x25519 == peer.0)
            .map(|m| m.id.clone());
        found
    };
    let Some(device) = proven else {
        return refuse(
            "not_allowed",
            "the device's key is not in the account".into(),
        );
    };
    if device != open.device || device != said {
        return refuse(
            "not_allowed",
            format!("the proven device {device} is not the one named"),
        );
    }
    // The channel is the one inside the end-to-end handshake, not the server's frame (which
    // the server could change; design 3a-13).
    let ch = open.channel;
    let screens = {
        let mut streams = shared.streams.lock().unwrap();
        if let Some(h) = streams.get_mut(&id) {
            h.channel = Some(ch);
        }
        let screen = |h: &&StreamHandle| h.channel == Some(Channel::Screen);
        (
            streams
                .values()
                .filter(screen)
                .filter(|h| h.device == said)
                .count(),
            streams.values().filter(screen).count(),
        )
    };
    // Each `screen` stream keeps one of the daemon's socket connections asking for frames:
    // a few devices may not take the places the machine's own CLI and agents need
    // (design 3a-88).
    if ch == Channel::Screen {
        if screens.0 > MAX_DEVICE_SCREENS {
            return refuse("busy", "too many screen streams of this device".into());
        }
        if screens.1 > MAX_SCREENS {
            return refuse("busy", "too many screen streams".into());
        }
    }
    // Heads (design 11). A head the relay knows (the canonical log's, or a complete brought
    // chain's) must have the same hash. One beyond: fetch; if the server does not give it, a
    // device that may use the relay makes a claim, and this stream may only bring the
    // entries for it; meanwhile the relay serves nothing (fail closed).
    let knows = |shared: &Shared| {
        let view = shared.log.lock().unwrap().clone();
        let canon = Canon {
            state: &view.state,
            entries: &view.entries,
        };
        shared.claims.lock().unwrap().1.knows(&canon, &open.head)
    };
    let mut known = knows(shared);
    if known.is_none() {
        let _ = shared.sync().await;
        known = knows(shared);
    }
    let mut catch_up = false;
    match known {
        Some(true) => {}
        Some(false) => {
            shared.audit.event(
                "log.fork",
                serde_json::json!({ "device": device, "seq": open.head.seq }),
            );
            return refuse(
                "log_fork",
                "the device's log forks from this relay's".into(),
            );
        }
        None => {
            shared.audit.event(
                "log.withheld",
                serde_json::json!({ "device": device, "theirs": open.head.seq }),
            );
            // Only a device that may use this relay (in the canonical log) can make it wait,
            // and only on a channel its levels open.
            let canon = shared.canonical_levels(&device);
            if !canon.contains(&Level::Use) || !ch.allowed(&canon) {
                return refuse("not_allowed", "no use on this relay".into());
            }
            let (d, h) = (device.clone(), open.head);
            let _ = shared.update_claims(move |c, canon| Ok(c.claim(canon, &d, h)));
            catch_up = true;
        }
    }
    // Whatever the head, nothing is served while the relay waits for one (review N2).
    if !catch_up && shared.stale() {
        return refuse("log_withheld", "waiting for a newer verified log".into());
    }
    // A stream that brings entries is judged by the canonical log; one that is served, also
    // by what brought chains took away.
    let levels = if catch_up {
        shared.canonical_levels(&device)
    } else {
        shared.levels_of(&device)
    };
    if !ch.allowed(&levels) {
        return refuse(
            "not_allowed",
            format!("no level for the {} channel on this relay", ch.as_str()),
        );
    }
    // This machine may turn login help off (relay.toml, design 9 question 5).
    if ch == Channel::Credential && !shared.caps.allow_login_help {
        return refuse("not_allowed", "login help is off on this relay".into());
    }
    let name = shared.name_of(&device);
    // The head this relay takes the device's to be: a device behind it brings the rest.
    let head = if catch_up {
        shared.log.lock().unwrap().state.head
    } else {
        open.head
    };
    let (mut session, m2) = resp.accept(&AcceptPayload {
        v: 1,
        relay: shared.me(),
        version: shared.version.clone(),
        levels: open.channel.accept_levels(&levels),
        head,
    });
    shared.send(RelayFrame::Data {
        stream: id,
        bytes: m2,
    });
    if !catch_up {
        shared.serving.lock().unwrap().insert(id);
    }
    let mut credit = Credit::default();
    // The stream that made a claim brings the entries for it first; nothing else is served
    // on it until the claim is complete (any channel: design 3a-1).
    while catch_up {
        let msg = match recv_message(
            &mut session,
            &mut rx,
            Some(shared.opts.stream_idle),
            &mut credit,
        )
        .await
        {
            Ok(m) => m,
            Err(why) => return why,
        };
        let Ok(req) = serde_json::from_slice::<Request>(&msg) else {
            return "bad_request".into();
        };
        if req.method != LOG_METHOD {
            // Before the claimed entries came: nothing served.
            return "log_withheld".into();
        }
        let Ok(entries) = serde_json::from_value::<Vec<SignedEntry>>(req.params["entries"].clone())
        else {
            return "bad_request".into();
        };
        if let Err(why) = shared.bring_entries(&device, &entries) {
            shared.audit.event(
                "log.reject",
                serde_json::json!({ "device": device, "why": why }),
            );
            return "log_withheld".into();
        }
        let (status, top) = match shared.claims.lock().unwrap().1.of(&device) {
            Some(c) => (c.status, c.top()),
            None => (Status::Complete, open.head.seq),
        };
        match status {
            Status::Disputed => return "log_fork".into(),
            Status::Complete => {
                catch_up = false;
                shared.serving.lock().unwrap().insert(id);
            }
            Status::Pending => {}
        }
        let resp = channels::reply(req.id, Ok(serde_json::json!({ "seq": top })));
        if let Err(why) = send_response(shared, id, &mut session, &resp) {
            return why;
        }
    }
    let first = match recv_message(
        &mut session,
        &mut rx,
        Some(shared.opts.stream_idle),
        &mut credit,
    )
    .await
    {
        Ok(m) => m,
        Err(why) => return why,
    };
    // Only now is the device known to hold the session's keys (a replayed first message
    // gets this far without them).
    shared.audit.event(
        "stream.open",
        serde_json::json!({ "device": device, "deviceName": name }),
    );
    shared.audit.event(
        "channel.open",
        serde_json::json!({ "device": device, "deviceName": name, "channel": ch.as_str() }),
    );
    let stream = Served {
        shared,
        id,
        device: &device,
        name: &name,
        ch,
    };
    if ch == Channel::Confirm {
        stream.confirm(session, rx, first).await
    } else if ch == Channel::Screen {
        stream.screen(session, rx, first, credit).await
    } else {
        stream.requests(session, rx, first, credit).await
    }
}

/// The next whole message of a stream; credit records (only the `screen` session takes
/// them) are added up. `Err`: why the stream ends.
async fn recv_message(
    session: &mut Session,
    rx: &mut mpsc::UnboundedReceiver<Vec<u8>>,
    idle: Option<Duration>,
    credit: &mut Credit,
) -> Result<Vec<u8>, String> {
    loop {
        match recv_record(session, rx, idle).await? {
            Record::Message(m) => return Ok(m),
            Record::Credit(n) => credit.add(n),
        }
    }
}

/// What came from the device: a whole message, or credit.
enum Record {
    Message(Vec<u8>),
    Credit(u32),
}

/// The next whole message or credit record of a stream. `Err`: why the stream ends.
async fn recv_record(
    session: &mut Session,
    rx: &mut mpsc::UnboundedReceiver<Vec<u8>>,
    idle: Option<Duration>,
) -> Result<Record, String> {
    loop {
        let rec = match idle {
            Some(t) => match tokio::time::timeout(t, rx.recv()).await {
                Err(_) => return Err("idle".into()),
                Ok(r) => r,
            },
            None => rx.recv().await,
        };
        let Some(rec) = rec else {
            return Err("closed".into());
        };
        match session.open_with_credit(&rec) {
            Ok(Opened::Message(m)) => return Ok(Record::Message(m)),
            Ok(Opened::Partial) => continue,
            Ok(Opened::Credit(n)) => return Ok(Record::Credit(n)),
            Err(_) => return Err("bad_record".into()),
        }
    }
}

/// Seals one message to the device.
fn send_json(
    shared: &Shared,
    id: u32,
    session: &mut Session,
    v: &impl serde::Serialize,
) -> Result<(), String> {
    let line = serde_json::to_vec(v).expect("a message serialises");
    let Ok(records) = session.seal(&line) else {
        return Err("too_big".into());
    };
    for r in records {
        shared.send(RelayFrame::Data {
            stream: id,
            bytes: r,
        });
    }
    Ok(())
}

fn send_response(
    shared: &Shared,
    id: u32,
    session: &mut Session,
    resp: &pegboard_protocol::Response,
) -> Result<(), String> {
    send_json(shared, id, session, resp)
}

/// A device's place for its one confirm stream, held while the stream is served.
struct ConfirmSlot<'a> {
    shared: &'a Shared,
    device: MemberId,
    id: u32,
}

impl<'a> ConfirmSlot<'a> {
    /// Takes the device's place; the stream that had it is closed (`replaced`).
    fn take(shared: &'a Shared, device: &MemberId, id: u32) -> ConfirmSlot<'a> {
        let old = shared
            .confirm_streams
            .lock()
            .unwrap()
            .insert(device.clone(), id);
        if let Some(old) = old.filter(|o| *o != id) {
            shared.close_stream(old, "replaced");
        }
        ConfirmSlot {
            shared,
            device: device.clone(),
            id,
        }
    }
}

impl Drop for ConfirmSlot<'_> {
    fn drop(&mut self) {
        let mut held = self.shared.confirm_streams.lock().unwrap();
        if held.get(&self.device) == Some(&self.id) {
            held.remove(&self.device);
        }
    }
}

/// A stream past its checks, being served on its channel.
struct Served<'a> {
    shared: &'a Arc<Shared>,
    id: u32,
    device: &'a MemberId,
    name: &'a str,
    ch: Channel,
}

impl Served<'_> {
    /// Before anything is served: the relay is not waiting for a claim, and the device still
    /// holds the channel's levels. Its levels, or why the stream ends.
    fn still_allowed(&self) -> Result<Vec<Level>, String> {
        if self.shared.stale() {
            // While any claim waits: nothing served.
            return Err("log_withheld".into());
        }
        let levels = self.shared.levels_of(self.device);
        if !self.ch.allowed(&levels) {
            return Err("revoked".into());
        }
        Ok(levels)
    }

    fn ctx(&self, levels: Vec<Level>) -> Ctx {
        let shared = self.shared;
        let me = shared.me();
        let caps = super::caps::effective(&shared.caps, &shared.home, me.as_str());
        let status = if self.ch == Channel::Admin {
            serde_json::json!({
                "relay": me,
                "name": shared.name_of(&me),
                "version": shared.version,
                "head": shared.log.lock().unwrap().state.head.seq,
                "waitingForLog": shared.stale(),
                "streams": shared.streams.lock().unwrap().len(),
                "allowLoginHelp": caps.allow_login_help,
                "confirmOnRelayScreen": caps.confirm_on_relay_screen,
            })
        } else {
            serde_json::Value::Null
        };
        Ctx {
            link: shared.link.clone(),
            peer: Peer::relay(self.device, self.name, levels),
            caps,
            audit: shared.audit.clone(),
            origins: shared.origins.clone(),
            status,
        }
    }

    /// A request-and-answer channel: `core` (phase 4's filter), `recording`, `admin`,
    /// `credential`.
    async fn requests(
        &self,
        mut session: Session,
        mut rx: mpsc::UnboundedReceiver<Vec<u8>>,
        first: Vec<u8>,
        mut credit: Credit,
    ) -> String {
        let mut msg = first;
        loop {
            let Ok(req) = serde_json::from_slice::<Request>(&msg) else {
                return "bad_request".into();
            };
            if req.method == LOG_METHOD {
                // Only on the stream that made the claim (review N1).
                return "bad_request".into();
            }
            let levels = match self.still_allowed() {
                Ok(l) => l,
                Err(why) => return why,
            };
            let ctx = self.ctx(levels);
            let ch = self.ch;
            let resp = match tokio::task::spawn_blocking(move || {
                let r = if ch == Channel::Core {
                    filter::handle(&*ctx.link, &ctx.peer, &ctx.caps, &ctx.audit, &req)
                } else {
                    channels::handle(ch, &ctx, &req)
                };
                // The relay stamped this device as the session's origin: kept, for the
                // `recording` channel's check after the session is gone (its recording, by
                // ID and the session's creation time).
                if ch == Channel::Core && req.method == "session.create" {
                    if let Some(v) = r.result.as_ref() {
                        if let (Some(rid), Some(at)) =
                            (v["recordingId"].as_str(), v["createdAt"].as_str())
                        {
                            ctx.origins.record(rid, at, &ctx.peer.device);
                        }
                    }
                }
                r
            })
            .await
            {
                Ok(r) => r,
                Err(_) => return "internal".into(),
            };
            if let Err(why) = send_response(self.shared, self.id, &mut session, &resp) {
                return why;
            }
            msg = match recv_message(
                &mut session,
                &mut rx,
                Some(self.shared.opts.stream_idle),
                &mut credit,
            )
            .await
            {
                Ok(m) => m,
                Err(why) => return why,
            };
        }
    }

    /// The `screen` channel: the device's requests answered, the daemon's frames passed on
    /// against the device's credit (the latest kept meanwhile). Control the stream turned on
    /// ends with it; control that ends while it lives is told to the device. Idle is counted from the device's last record (a request or credit),
    /// not from the daemon's answers, which come every 2 s at most: a device gone silent
    /// does not keep control.
    async fn screen(
        &self,
        mut session: Session,
        mut rx: mpsc::UnboundedReceiver<Vec<u8>>,
        first: Vec<u8>,
        mut credit: Credit,
    ) -> String {
        let levels = match self.still_allowed() {
            Ok(l) => l,
            Err(why) => return why,
        };
        let mut screen = ScreenStream::new(self.ctx(levels));
        let mut next = Some(first);
        let idle = self.shared.opts.stream_idle;
        let mut heard = tokio::time::Instant::now();
        let why = loop {
            if let Some(msg) = next.take() {
                let Ok(req) = serde_json::from_slice::<Request>(&msg) else {
                    break "bad_request".to_string();
                };
                if req.method == LOG_METHOD {
                    break "bad_request".to_string();
                }
                let told = match self.still_allowed() {
                    Ok(l) => screen.levels(l).await,
                    Err(why) => break why,
                };
                if let Some(out) = told {
                    if let Err(why) = send_json(self.shared, self.id, &mut session, &out) {
                        break why;
                    }
                }
                let resp = screen.request(req).await;
                if let Err(why) = send_response(self.shared, self.id, &mut session, &resp) {
                    break why;
                }
            }
            if let Some(frame) = screen.ready(&mut credit) {
                if let Err(why) = send_json(self.shared, self.id, &mut session, &frame) {
                    break why;
                }
            }
            tokio::select! {
                r = recv_record(&mut session, &mut rx, None) => {
                    heard = tokio::time::Instant::now();
                    match r {
                        Ok(Record::Message(m)) => next = Some(m),
                        Ok(Record::Credit(n)) => credit.add(n),
                        Err(why) => break why,
                    }
                }
                _ = tokio::time::sleep_until(heard + idle) => break "idle".to_string(),
                p = screen.polled() => {
                    let mut out: Vec<serde_json::Value> = match self.still_allowed() {
                        Ok(l) => screen.levels(l).await.into_iter().collect(),
                        Err(why) => break why,
                    };
                    out.extend(screen.on_polled(p).await);
                    if let Some(why) = out
                        .iter()
                        .find_map(|o| send_json(self.shared, self.id, &mut session, o).err())
                    {
                        break why;
                    }
                }
            }
        };
        screen.end(&why).await;
        why
    }

    /// The `confirm` channel: long-lived (no idle limit), the daemon's notices passed on as
    /// they come, the device's requests answered.
    async fn confirm(
        &self,
        mut session: Session,
        mut rx: mpsc::UnboundedReceiver<Vec<u8>>,
        first: Vec<u8>,
    ) -> String {
        let levels = match self.still_allowed() {
            Ok(l) => l,
            Err(why) => return why,
        };
        let mut confirms = Confirms::new(self.ctx(levels));
        // Subscribed before the first request is answered, so a `confirm.list` misses none.
        // Subscribed first: a stream that cannot subscribe takes nobody's place, and the
        // device's stream before it is left served.
        let mut feed = match Feed::open(self.shared.link.clone(), self.device.to_string()).await {
            Ok(f) => f,
            Err(_) => return "busy".into(),
        };
        // One confirm stream a device: this one replaces any before it, so a device that
        // opens many holds one subscription of the daemon (design 3a-53; the daemon's two
        // places an origin cover the moment both are open).
        let _mine = ConfirmSlot::take(self.shared, self.device, self.id);
        let mut credit = Credit::default();
        let mut next = Some(first);
        loop {
            if let Some(msg) = next.take() {
                let Ok(req) = serde_json::from_slice::<Request>(&msg) else {
                    return "bad_request".into();
                };
                if req.method == LOG_METHOD {
                    return "bad_request".into();
                }
                match self.still_allowed() {
                    Ok(l) => confirms.ctx.peer.levels = l,
                    Err(why) => return why,
                }
                let resp = confirms.request(&req).await;
                if let Err(why) = send_response(self.shared, self.id, &mut session, &resp) {
                    return why;
                }
            }
            tokio::select! {
                m = recv_message(&mut session, &mut rx, None, &mut credit) => match m {
                    Ok(m) => next = Some(m),
                    Err(why) => return why,
                },
                n = feed.next() => {
                    let Some(n) = n else { return "daemon_gone".into() };
                    match self.still_allowed() {
                        Ok(l) => confirms.ctx.peer.levels = l,
                        Err(why) => return why,
                    }
                    if let Some(out) = confirms.notice(&n).await {
                        if let Err(why) = send_json(self.shared, self.id, &mut session, &out) {
                            return why;
                        }
                    }
                }
            }
        }
    }
}
