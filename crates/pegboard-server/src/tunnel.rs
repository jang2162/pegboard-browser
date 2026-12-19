//! The tunnel broker (phase 4 design, "터널", K15). A relay keeps one outbound WebSocket; each client
//! stream is its own WebSocket. The server joins them by a stream number, within one
//! account only, and moves Noise messages it cannot read.
//!
//! It checks what it can (the same account, both members alive, the relay connected, the
//! limits) so that bad requests fail early, but the relay checks again with keys: nothing
//! here is what keeps a stranger out of a browser.

use crate::auth::{authed, Authed};
use crate::http::{ApiError, Client};
use crate::App;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use pegboard_tunnel::frame::{ClientFrame, Notice, RelayFrame, MAX_FRAME};
use pegboard_tunnel::{Kind, MemberId};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::mpsc;

/// The subprotocol every Pegboard WebSocket uses.
pub const SUBPROTOCOL: &str = "pegboard.v1";
/// Streams at once: per relay, per device, per account.
pub const MAX_PER_RELAY: usize = 32;
pub const MAX_PER_DEVICE: usize = 16;
pub const MAX_PER_ACCOUNT: usize = 64;
/// A stream's buffer in each direction.
pub const MAX_BUFFERED: usize = 8 << 20;
/// What a client may send before the relay accepts.
pub const MAX_PENDING: usize = 1 << 20;

/// Ends a registered stream whose client socket never started.
struct StreamGuard {
    app: Arc<App>,
    relay: MemberId,
    /// The relay connection the stream is on (a reconnected relay reuses stream numbers).
    gen: u64,
    id: u32,
    ip: String,
    armed: bool,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        if self.armed {
            let ended = {
                let mut relays = self.app.hub.relays.lock().unwrap();
                relays
                    .get_mut(&self.relay)
                    .filter(|c| c.gen == self.gen)
                    .and_then(|c| Hub::end_stream(c, self.id, Some("client_closed"), None))
            };
            if let Some(e) = ended {
                audit_close(&self.app, &e, &self.ip, "no_upgrade");
            }
        }
    }
}

/// What goes out on a relay's WebSocket.
enum RelayOut {
    /// A frame, and the stream counter to take its payload's size off once it is sent.
    Frame(Vec<u8>, Option<(Arc<AtomicUsize>, usize)>),
    Close,
}

/// What goes out on a client's WebSocket.
enum ClientOut {
    Data(Vec<u8>),
    Pong,
    Close(String),
}

struct Stream {
    device: MemberId,
    pending: Option<(Vec<Vec<u8>>, usize)>,
    to_client: mpsc::UnboundedSender<ClientOut>,
    /// Bytes queued towards the client, and towards the relay.
    to_client_bytes: Arc<AtomicUsize>,
    to_relay_bytes: Arc<AtomicUsize>,
    up: Arc<AtomicU64>,
    down: Arc<AtomicU64>,
    opened: Instant,
}

struct RelayConn {
    last_pong: Mutex<Instant>,
    account: i64,
    gen: u64,
    out: mpsc::UnboundedSender<RelayOut>,
    streams: HashMap<u32, Stream>,
    next: u32,
}

#[derive(Default)]
pub struct Hub {
    relays: Mutex<HashMap<MemberId, RelayConn>>,
    gen: AtomicU64,
    /// Test-only: no `log.updated` notices (the `hostile-test` feature).
    #[cfg(feature = "hostile-test")]
    pub no_notices: Mutex<bool>,
}

/// A closed stream, for the audit.
struct Ended {
    account: i64,
    device: MemberId,
    up: u64,
    down: u64,
    ms: u128,
}

impl Hub {
    pub fn is_online(&self, account: i64, relay: &MemberId) -> bool {
        self.relays
            .lock()
            .unwrap()
            .get(relay)
            .is_some_and(|c| c.account == account)
    }

    /// Streams open now: on the relay, of the device, in the account.
    fn counts(
        relays: &HashMap<MemberId, RelayConn>,
        account: i64,
        relay: &MemberId,
        device: &MemberId,
    ) -> (usize, usize, usize) {
        let mut per_device = 0;
        let mut per_account = 0;
        for c in relays.values().filter(|c| c.account == account) {
            per_account += c.streams.len();
            per_device += c.streams.values().filter(|s| &s.device == device).count();
        }
        let per_relay = relays.get(relay).map(|c| c.streams.len()).unwrap_or(0);
        (per_relay, per_device, per_account)
    }

    fn end_stream(
        conn: &mut RelayConn,
        stream: u32,
        to_relay: Option<&str>,
        to_client: Option<&str>,
    ) -> Option<Ended> {
        let s = conn.streams.remove(&stream)?;
        if let Some(r) = to_relay {
            let _ = conn.out.send(RelayOut::Frame(
                RelayFrame::Close {
                    stream,
                    reason: r.into(),
                }
                .encode(),
                None,
            ));
        }
        if let Some(r) = to_client {
            let _ = s.to_client.send(ClientOut::Close(r.into()));
        }
        Some(Ended {
            account: conn.account,
            device: s.device,
            up: s.up.load(Ordering::Relaxed),
            down: s.down.load(Ordering::Relaxed),
            ms: s.opened.elapsed().as_millis(),
        })
    }

    /// Closes everything a removed member has open: a relay's connection, or a device's
    /// streams on every relay of the account.
    pub fn kick(&self, account: i64, member: &MemberId) {
        let mut relays = self.relays.lock().unwrap();
        if member.kind() == Kind::Relay {
            if let Some(mut c) = relays.remove(member).filter(|c| c.account == account) {
                let ids: Vec<u32> = c.streams.keys().copied().collect();
                for id in ids {
                    Self::end_stream(&mut c, id, None, Some("relay_removed"));
                }
                let _ = c.out.send(RelayOut::Frame(
                    RelayFrame::Notice(Notice::RelayRemoved).encode(),
                    None,
                ));
                let _ = c.out.send(RelayOut::Close);
            }
            return;
        }
        for c in relays.values_mut().filter(|c| c.account == account) {
            let ids: Vec<u32> = c
                .streams
                .iter()
                .filter(|(_, s)| &s.device == member)
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                Self::end_stream(c, id, Some("revoked"), Some("revoked"));
            }
        }
    }

    /// Tells an account's connected relays that its log has a new entry.
    pub fn log_updated(&self, account: i64, seq: u64) {
        #[cfg(feature = "hostile-test")]
        if *self.no_notices.lock().unwrap() {
            return;
        }
        let frame = RelayFrame::Notice(Notice::LogUpdated { seq }).encode();
        for c in self
            .relays
            .lock()
            .unwrap()
            .values()
            .filter(|c| c.account == account)
        {
            let _ = c.out.send(RelayOut::Frame(frame.clone(), None));
        }
    }

    pub fn streams_open(&self) -> usize {
        self.relays
            .lock()
            .unwrap()
            .values()
            .map(|c| c.streams.len())
            .sum()
    }
}

fn refuse_upgrade(headers: &HeaderMap) -> Result<(), ApiError> {
    if crate::pair::wants_subprotocol(headers) {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "the pegboard.v1 subprotocol is required",
        ))
    }
}

fn ws_limits(ws: WebSocketUpgrade) -> WebSocketUpgrade {
    ws.protocols([SUBPROTOCOL])
        .max_message_size(MAX_FRAME + 1024)
        .max_frame_size(MAX_FRAME + 1024)
}

/// `WSS /v1/tunnel/relay`: a relay's one connection.
pub async fn relay_socket(
    State(app): State<Arc<App>>,
    client: Client,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    refuse_upgrade(&headers)?;
    let who = authed(&app, &headers)?;
    if who.kind != Kind::Relay {
        return Err(ApiError::forbidden("only a relay connects here"));
    }
    Ok(ws_limits(ws).on_upgrade(move |socket| relay_run(app, who, client.ip, socket)))
}

async fn relay_run(app: Arc<App>, who: Authed, ip: String, socket: WebSocket) {
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<RelayOut>();
    let gen = app.hub.gen.fetch_add(1, Ordering::Relaxed);
    let replaced = {
        let mut relays = app.hub.relays.lock().unwrap();
        let old = relays.insert(
            who.member.clone(),
            RelayConn {
                last_pong: Mutex::new(Instant::now() - std::time::Duration::from_secs(2)),
                account: who.account,
                gen,
                out: out_tx.clone(),
                streams: HashMap::new(),
                next: 1,
            },
        );
        old.map(|mut c| {
            let ids: Vec<u32> = c.streams.keys().copied().collect();
            for id in ids {
                Hub::end_stream(&mut c, id, None, Some("relay_disconnected"));
            }
            let _ = c.out.send(RelayOut::Close);
        })
    };
    if replaced.is_some() {
        app.audit(
            Some(who.account),
            Some(&who.member),
            &ip,
            "relay.duplicate",
            serde_json::json!({}),
        );
    }
    app.audit(
        Some(who.account),
        Some(&who.member),
        &ip,
        "tunnel.relay.connect",
        serde_json::json!({}),
    );
    let (mut sink, mut stream) = socket.split();
    let ping = app.cfg.timings.ping;
    let writer = tokio::spawn(async move {
        let mut tick = tokio::time::interval(ping);
        tick.tick().await;
        loop {
            tokio::select! {
                o = out_rx.recv() => match o {
                    Some(RelayOut::Frame(b, counter)) => {
                        let r = sink.send(Message::Binary(b.into())).await;
                        if let Some((c, n)) = counter {
                            c.fetch_sub(n, Ordering::Relaxed);
                        }
                        if r.is_err() { break; }
                    }
                    Some(RelayOut::Close) | None => break,
                },
                _ = tick.tick() => if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break },
            }
        }
        let _ = sink.send(Message::Close(None)).await;
    });
    let dead = app.cfg.timings.dead;
    let mut last_seen = Instant::now();
    loop {
        let msg = match tokio::time::timeout(dead, stream.next()).await {
            Ok(Some(Ok(m))) => m,
            _ => break,
        };
        if last_seen.elapsed() > ping {
            last_seen = Instant::now();
            let _ =
                app.store
                    .lock()
                    .unwrap()
                    .presence_seen(who.account, &who.member, app.clock.unix());
        }
        let b = match msg {
            Message::Binary(b) => b,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => break,
        };
        let Ok(frame) = RelayFrame::decode(&b) else {
            break;
        };
        if !relay_frame(&app, &who, gen, &ip, frame, &out_tx) {
            break;
        }
    }
    // Gone: forget the connection if it is still this one, and end its streams.
    let ended: Vec<Ended> = {
        let mut relays = app.hub.relays.lock().unwrap();
        match relays.get(&who.member) {
            Some(c) if c.gen == gen => {
                let mut c = relays.remove(&who.member).expect("present");
                let ids: Vec<u32> = c.streams.keys().copied().collect();
                ids.into_iter()
                    .filter_map(|id| Hub::end_stream(&mut c, id, None, Some("relay_disconnected")))
                    .collect()
            }
            _ => Vec::new(),
        }
    };
    for e in ended {
        audit_close(&app, &e, &ip, "relay_disconnected");
    }
    let _ = out_tx.send(RelayOut::Close);
    let _ = writer.await;
    let _ = app
        .store
        .lock()
        .unwrap()
        .presence_seen(who.account, &who.member, app.clock.unix());
    app.audit(
        Some(who.account),
        Some(&who.member),
        &ip,
        "tunnel.relay.close",
        serde_json::json!({}),
    );
}

fn audit_close(app: &App, e: &Ended, ip: &str, reason: &str) {
    app.audit(
        Some(e.account),
        Some(&e.device),
        ip,
        "stream.close",
        serde_json::json!({ "reason": reason, "up": e.up, "down": e.down, "ms": e.ms as u64 }),
    );
}

/// Handles one frame from a relay; false ends the connection.
fn relay_frame(
    app: &App,
    who: &Authed,
    gen: u64,
    ip: &str,
    frame: RelayFrame,
    out: &mpsc::UnboundedSender<RelayOut>,
) -> bool {
    let mut relays = app.hub.relays.lock().unwrap();
    let Some(conn) = relays.get_mut(&who.member).filter(|c| c.gen == gen) else {
        return false;
    };
    match frame {
        RelayFrame::Status { version, os } => {
            drop(relays);
            let _ = app.store.lock().unwrap().presence_set(
                who.account,
                &who.member,
                app.clock.unix(),
                &version,
                &os,
            );
        }
        RelayFrame::Accept { stream } => {
            if let Some(s) = conn.streams.get_mut(&stream) {
                if let Some((buf, _)) = s.pending.take() {
                    for b in buf {
                        let n = b.len();
                        s.to_relay_bytes.fetch_add(n, Ordering::Relaxed);
                        let f = RelayFrame::Data { stream, bytes: b }.encode();
                        let _ = conn
                            .out
                            .send(RelayOut::Frame(f, Some((s.to_relay_bytes.clone(), n))));
                    }
                    let device = s.device.clone();
                    drop(relays);
                    app.audit(
                        Some(who.account),
                        Some(&device),
                        ip,
                        "stream.open",
                        serde_json::json!({ "relay": who.member, "stream": stream }),
                    );
                }
            }
        }
        RelayFrame::Refuse { stream, reason } => {
            if let Some(e) = Hub::end_stream(conn, stream, None, Some("relay_refused")) {
                drop(relays);
                app.audit(
                    Some(e.account),
                    Some(&e.device),
                    ip,
                    "stream.refuse",
                    serde_json::json!({ "relay": who.member, "reason": reason }),
                );
            }
        }
        RelayFrame::Data { stream, bytes } => {
            let overflow = match conn.streams.get(&stream) {
                Some(s) if s.pending.is_none() => {
                    let n = bytes.len();
                    if s.to_client_bytes.fetch_add(n, Ordering::Relaxed) + n > MAX_BUFFERED {
                        true
                    } else {
                        s.down.fetch_add(n as u64, Ordering::Relaxed);
                        let _ = s.to_client.send(ClientOut::Data(bytes));
                        false
                    }
                }
                _ => false,
            };
            if overflow {
                if let Some(e) = Hub::end_stream(conn, stream, Some("overflow"), Some("overflow")) {
                    drop(relays);
                    audit_close(app, &e, ip, "overflow");
                }
            }
        }
        RelayFrame::Close { stream, reason } => {
            if let Some(e) = Hub::end_stream(conn, stream, None, Some(&reason)) {
                drop(relays);
                audit_close(app, &e, ip, &reason);
            }
        }
        RelayFrame::Ping => {
            // At most one answer a second.
            let mut last = conn.last_pong.lock().unwrap();
            if last.elapsed() >= std::time::Duration::from_secs(1) {
                *last = Instant::now();
                let _ = out.send(RelayOut::Frame(RelayFrame::Pong.encode(), None));
            }
        }
        RelayFrame::Pong => {}
        // A relay never sends these.
        RelayFrame::Open { .. } | RelayFrame::Notice(_) => return false,
    }
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientQuery {
    relay: String,
}

fn status(code: StatusCode, c: &'static str, m: &str) -> ApiError {
    ApiError::new(code, c, m)
}

/// `WSS /v1/tunnel/client?relay=r_…`: one stream from a device to a relay of its account.
pub async fn client_socket(
    State(app): State<Arc<App>>,
    client: Client,
    headers: HeaderMap,
    Query(q): Query<ClientQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    refuse_upgrade(&headers)?;
    let who = authed(&app, &headers)?;
    if who.kind != Kind::Device {
        return Err(ApiError::forbidden("only a device opens streams"));
    }
    let unknown = || {
        status(
            StatusCode::NOT_FOUND,
            "relay_unknown",
            "no such relay in this account",
        )
    };
    let relay = MemberId::parse(&q.relay)
        .filter(|r| r.kind() == Kind::Relay)
        .ok_or_else(unknown)?;
    // The same account, both alive.
    let st = app
        .state(who.account)
        .map_err(ApiError::internal)?
        .ok_or_else(unknown)?;
    if !st.alive(&relay) || !(st.alive(&who.member) || app.hides_removals()) {
        return Err(unknown());
    }
    let (to_client_tx, to_client_rx) = mpsc::unbounded_channel::<ClientOut>();
    let (stream_id, gen, to_relay_bytes, to_client_bytes, up) = {
        let mut relays = app.hub.relays.lock().unwrap();
        let (per_relay, per_device, per_account) =
            Hub::counts(&relays, who.account, &relay, &who.member);
        let Some(conn) = relays.get_mut(&relay).filter(|c| c.account == who.account) else {
            return Err(status(
                StatusCode::SERVICE_UNAVAILABLE,
                "relay_offline",
                "the relay is not connected",
            ));
        };
        if per_relay >= MAX_PER_RELAY
            || (per_device >= MAX_PER_DEVICE && app.limits_device_streams())
            || per_account >= MAX_PER_ACCOUNT
        {
            return Err(status(
                StatusCode::TOO_MANY_REQUESTS,
                "busy",
                "too many streams open",
            ));
        }
        let id = loop {
            let id = conn.next;
            conn.next = conn.next.checked_add(1).unwrap_or(1);
            if !conn.streams.contains_key(&id) {
                break id;
            }
        };
        let s = Stream {
            device: who.member.clone(),
            pending: Some((Vec::new(), 0)),
            to_client: to_client_tx,
            to_client_bytes: Arc::new(AtomicUsize::new(0)),
            to_relay_bytes: Arc::new(AtomicUsize::new(0)),
            up: Arc::new(AtomicU64::new(0)),
            down: Arc::new(AtomicU64::new(0)),
            opened: Instant::now(),
        };
        let handles = (
            id,
            conn.gen,
            s.to_relay_bytes.clone(),
            s.to_client_bytes.clone(),
            s.up.clone(),
        );
        conn.streams.insert(id, s);
        // The server's word, for the relay's early refusal only.
        #[allow(unused_mut)]
        let mut device = who.member.clone();
        #[cfg(feature = "hostile-test")]
        if let Some(d) = app.hostile.open_device.lock().unwrap().clone() {
            device = d;
        }
        let _ = conn.out.send(RelayOut::Frame(
            RelayFrame::Open {
                stream: id,
                device,
                channel: "core".into(),
            }
            .encode(),
            None,
        ));
        handles
    };
    // Registered before the upgrade (so that limits hold); a failed upgrade must not leave
    // the stream behind: the guard ends it unless the socket task takes over.
    let guard = StreamGuard {
        app: app.clone(),
        relay: relay.clone(),
        gen,
        id: stream_id,
        ip: client.ip.clone(),
        armed: true,
    };
    // A test stands in for an upgrade that never completes.
    #[cfg(feature = "hostile-test")]
    if *app.hostile.fail_upgrade.lock().unwrap() {
        drop(guard);
        return Err(ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "upgrade_failed",
            "the upgrade did not happen",
        ));
    }
    Ok(ws_limits(ws).on_upgrade(move |socket| {
        let mut guard = guard;
        guard.armed = false;
        client_run(
            app,
            who,
            relay,
            gen,
            stream_id,
            client.ip,
            socket,
            to_client_rx,
            to_client_bytes,
            to_relay_bytes,
            up,
        )
    }))
}

// The state of one client stream, moved into its task: the queue and the byte counts are shared
// with the relay's side.
#[allow(clippy::too_many_arguments)]
async fn client_run(
    app: Arc<App>,
    who: Authed,
    relay: MemberId,
    gen: u64,
    stream_id: u32,
    ip: String,
    socket: WebSocket,
    mut rx: mpsc::UnboundedReceiver<ClientOut>,
    to_client_bytes: Arc<AtomicUsize>,
    to_relay_bytes: Arc<AtomicUsize>,
    up: Arc<AtomicU64>,
) {
    let (mut sink, mut stream) = socket.split();
    let ping = app.cfg.timings.ping;
    let writer = tokio::spawn(async move {
        let mut tick = tokio::time::interval(ping);
        tick.tick().await;
        loop {
            tokio::select! {
                o = rx.recv() => match o {
                    Some(ClientOut::Data(b)) => {
                        let n = b.len();
                        let r = sink.send(Message::Binary(ClientFrame::Data(b).encode().into())).await;
                        to_client_bytes.fetch_sub(n, Ordering::Relaxed);
                        if r.is_err() { break; }
                    }
                    Some(ClientOut::Pong) => {
                        if sink.send(Message::Binary(ClientFrame::Pong.encode().into())).await.is_err() { break; }
                    }
                    Some(ClientOut::Close(reason)) => {
                        let _ = sink.send(Message::Binary(ClientFrame::Close { reason }.encode().into())).await;
                        break;
                    }
                    None => break,
                },
                _ = tick.tick() => if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break },
            }
        }
        let _ = sink.send(Message::Close(None)).await;
    });
    // The relay must accept in time.
    {
        let app = app.clone();
        let relay = relay.clone();
        let accept = app.cfg.timings.accept;
        tokio::spawn(async move {
            tokio::time::sleep(accept).await;
            let mut relays = app.hub.relays.lock().unwrap();
            if let Some(c) = relays.get_mut(&relay).filter(|c| c.gen == gen) {
                if c.streams
                    .get(&stream_id)
                    .is_some_and(|s| s.pending.is_some())
                {
                    Hub::end_stream(c, stream_id, Some("timeout"), Some("relay_timeout"));
                }
            }
        });
    }
    let dead = app.cfg.timings.dead;
    let mut reason = "client_closed";
    let mut last_pong = Instant::now() - std::time::Duration::from_secs(2);
    loop {
        let msg = match tokio::time::timeout(dead, stream.next()).await {
            Ok(Some(Ok(m))) => m,
            Ok(_) => break,
            Err(_) => {
                reason = "timeout";
                break;
            }
        };
        let b = match msg {
            Message::Binary(b) => b,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => break,
        };
        let Ok(frame) = ClientFrame::decode(&b) else {
            break;
        };
        match frame {
            ClientFrame::Data(bytes) => {
                if bytes.len() > pegboard_tunnel::channel::MAX_RECORD {
                    break;
                }
                #[cfg(feature = "hostile-test")]
                let frames = app.hostile.client_data(bytes);
                #[cfg(not(feature = "hostile-test"))]
                let frames = vec![bytes];
                let mut ended = None;
                for bytes in frames {
                    ended = forward_client_data(
                        &app,
                        &relay,
                        gen,
                        stream_id,
                        bytes,
                        &up,
                        &to_relay_bytes,
                        &ip,
                    );
                    if ended.is_some() {
                        break;
                    }
                }
                if let Some(r) = ended {
                    reason = r;
                    break;
                }
            }
            ClientFrame::Close { .. } => break,
            ClientFrame::Ping => {
                // Answered through the stream's own queue, in order with its data; at most
                // one a second (a peer cannot fill the queue with answers).
                if last_pong.elapsed() >= std::time::Duration::from_secs(1) {
                    last_pong = Instant::now();
                    let relays = app.hub.relays.lock().unwrap();
                    if let Some(s) = relays
                        .get(&relay)
                        .filter(|c| c.gen == gen)
                        .and_then(|c| c.streams.get(&stream_id))
                    {
                        let _ = s.to_client.send(ClientOut::Pong);
                    }
                }
            }
            ClientFrame::Pong => {}
        }
    }
    let ended = {
        let mut relays = app.hub.relays.lock().unwrap();
        relays
            .get_mut(&relay)
            .filter(|c| c.gen == gen)
            .and_then(|c| Hub::end_stream(c, stream_id, Some(reason), None))
    };
    if let Some(e) = ended {
        audit_close(&app, &e, &ip, reason);
    }
    let _ = who;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), writer).await;
}

/// Passes one DATA payload of a client to its relay (held until ACCEPT); the reason when
/// that ends the stream.
// Borrowed parts of `client_run`'s state.
#[allow(clippy::too_many_arguments)]
fn forward_client_data(
    app: &App,
    relay: &MemberId,
    gen: u64,
    stream_id: u32,
    bytes: Vec<u8>,
    up: &AtomicU64,
    to_relay_bytes: &Arc<AtomicUsize>,
    ip: &str,
) -> Option<&'static str> {
    let mut relays = app.hub.relays.lock().unwrap();
    let Some(conn) = relays.get_mut(relay).filter(|c| c.gen == gen) else {
        return Some("relay_disconnected");
    };
    let Some(s) = conn.streams.get_mut(&stream_id) else {
        return Some("closed");
    };
    let n = bytes.len();
    up.fetch_add(n as u64, Ordering::Relaxed);
    let overflow = if let Some((buf, size)) = &mut s.pending {
        *size += n;
        buf.push(bytes);
        *size > MAX_PENDING
    } else if to_relay_bytes.fetch_add(n, Ordering::Relaxed) + n > MAX_BUFFERED {
        true
    } else {
        let f = RelayFrame::Data {
            stream: stream_id,
            bytes,
        }
        .encode();
        let _ = conn
            .out
            .send(RelayOut::Frame(f, Some((to_relay_bytes.clone(), n))));
        false
    };
    if overflow {
        if let Some(e) = Hub::end_stream(conn, stream_id, Some("overflow"), Some("overflow")) {
            drop(relays);
            audit_close(app, &e, ip, "overflow");
        }
        return Some("overflow");
    }
    None
}

/// Test-only (the `hostile-test` feature): the server opens a stream to `relay` on its own,
/// naming `device`, and sends it `frames` (a recording of an earlier stream).
#[cfg(feature = "hostile-test")]
pub fn hostile_replay(
    app: &App,
    relay: &MemberId,
    device: &MemberId,
    frames: Vec<Vec<u8>>,
) -> bool {
    let mut relays = app.hub.relays.lock().unwrap();
    let Some(conn) = relays.get_mut(relay) else {
        return false;
    };
    let id = conn.next;
    conn.next += 1;
    let (tx, _rx) = mpsc::unbounded_channel();
    let size = frames.iter().map(Vec::len).sum();
    conn.streams.insert(
        id,
        Stream {
            device: device.clone(),
            pending: Some((frames, size)),
            to_client: tx,
            to_client_bytes: Arc::new(AtomicUsize::new(0)),
            to_relay_bytes: Arc::new(AtomicUsize::new(0)),
            up: Arc::new(AtomicU64::new(0)),
            down: Arc::new(AtomicU64::new(0)),
            opened: Instant::now(),
        },
    );
    let _ = conn.out.send(RelayOut::Frame(
        RelayFrame::Open {
            stream: id,
            device: device.clone(),
            channel: "core".into(),
        }
        .encode(),
        None,
    ));
    true
}
