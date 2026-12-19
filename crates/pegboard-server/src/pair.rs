//! The pairing rendezvous (phase 4 design, "짝짓기와 부트스트랩"). The server picks a four-digit channel,
//! then carries opaque messages between the newcomer (no account yet) and one approving device. It
//! cannot read them, and it never learns the code's secret.
//!
//! A channel is used once: when either side leaves, it is gone. It lives 10 minutes and
//! carries 8 messages of at most 64 KiB. Opening one is limited per IP and in total.

use crate::http::{ApiError, Client};
use crate::App;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Json;
use futures_util::{SinkExt, StreamExt};
use pegboard_tunnel::pair::MAX_PAIR_MESSAGE;
use pegboard_tunnel::{Kind, MemberId};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, Notify};

/// Messages a channel carries, both ways together.
pub const MAX_MESSAGES: usize = 8;
/// Channels open at once on the whole server.
pub const MAX_CHANNELS: usize = 100;

type Queue = (mpsc::Sender<Vec<u8>>, Option<mpsc::Receiver<Vec<u8>>>);

struct Chan {
    expires: i64,
    /// The newcomer's ticket (its hash): only the one who opened the channel joins as the
    /// newcomer.
    ticket: [u8; 32],
    newcomer_ip: String,
    to_newcomer: Queue,
    to_approver: Queue,
    newcomer_in: bool,
    approver: Option<(i64, MemberId)>,
    count: usize,
    closed: Arc<Notify>,
}

#[derive(Default)]
pub struct Rendezvous {
    chans: Mutex<HashMap<u16, Chan>>,
}

impl Rendezvous {
    fn close(&self, channel: u16) {
        if let Some(c) = self.chans.lock().unwrap().remove(&channel) {
            c.closed.notify_waiters();
        }
    }

    /// Closes the channels a removed device approves.
    pub fn kick(&self, account: i64, member: &MemberId) {
        let mut m = self.chans.lock().unwrap();
        m.retain(|_, c| {
            let mine = c
                .approver
                .as_ref()
                .is_some_and(|(a, d)| *a == account && d == member);
            if mine {
                c.closed.notify_waiters();
            }
            !mine
        });
    }

    /// Drops channels past their 10 minutes.
    pub fn expire(&self, now: i64) {
        self.chans.lock().unwrap().retain(|_, c| {
            let live = c.expires > now;
            if !live {
                c.closed.notify_waiters();
            }
            live
        });
    }

    pub fn open_count(&self) -> usize {
        self.chans.lock().unwrap().len()
    }
}

/// `POST /v1/pair`: a new channel. No authentication.
pub async fn open(
    State(app): State<Arc<App>>,
    client: Client,
) -> Result<Json<serde_json::Value>, ApiError> {
    let now = app.clock.unix();
    app.pairs.expire(now);
    if !app.limits.pair_open.take(&client.key, app.clock.unix_f()) {
        return Err(ApiError::too_many());
    }
    let ticket = pegboard_tunnel::b64(&crate::random::<32>());
    let ttl = app.cfg.timings.pair_secs;
    let channel = {
        let mut m = app.pairs.chans.lock().unwrap();
        if m.len() >= MAX_CHANNELS {
            return Err(ApiError::too_many());
        }
        let channel = loop {
            let c = u16::from_be_bytes(crate::random::<2>()) % 10_000;
            if !m.contains_key(&c) {
                break c;
            }
        };
        let (tn, rn) = mpsc::channel(MAX_MESSAGES);
        let (ta, ra) = mpsc::channel(MAX_MESSAGES);
        m.insert(
            channel,
            Chan {
                expires: now + ttl,
                ticket: pegboard_tunnel::sha256(ticket.as_bytes()),
                newcomer_ip: client.ip.clone(),
                to_newcomer: (tn, Some(rn)),
                to_approver: (ta, Some(ra)),
                newcomer_in: false,
                approver: None,
                count: 0,
                closed: Arc::new(Notify::new()),
            },
        );
        channel
    };
    app.audit(
        None,
        None,
        &client.ip,
        "pair.open",
        serde_json::json!({ "channel": channel }),
    );
    Ok(Json(
        serde_json::json!({ "channel": channel, "ticket": ticket, "expiresIn": ttl }),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleQuery {
    role: String,
}

/// Whether the client asked for the `pegboard.v1` subprotocol.
pub fn wants_subprotocol(headers: &HeaderMap) -> bool {
    headers
        .get_all("sec-websocket-protocol")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|p| p.trim() == crate::tunnel::SUBPROTOCOL)
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

/// `WSS /v1/pair/{channel}?role=newcomer|approver`.
pub async fn socket(
    State(app): State<Arc<App>>,
    client: Client,
    Path(channel): Path<u16>,
    Query(q): Query<RoleQuery>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    if !wants_subprotocol(&headers) {
        return Err(ApiError::bad_request(
            "the pegboard.v1 subprotocol is required",
        ));
    }
    app.pairs.expire(app.clock.unix());
    let newcomer = match q.role.as_str() {
        "newcomer" => true,
        "approver" => false,
        _ => return Err(ApiError::bad_request("role is newcomer or approver")),
    };
    // Who is the approver (a device of an account).
    let approver = if newcomer {
        None
    } else {
        let who = crate::auth::authed(&app, &headers)?;
        if who.kind != Kind::Device {
            return Err(ApiError::forbidden("only a device approves"));
        }
        // A member may try only so many channels (they are four digits: no enumerating).
        if app
            .limits
            .auth_failures
            .blocked(&client.key, app.clock.unix())
            || !app.limits.pair_join.take(
                &format!("{}:{}", who.account, who.member),
                app.clock.unix_f(),
            )
        {
            return Err(ApiError::too_many());
        }
        Some(who)
    };
    // One answer for a missing, expired, taken or wrong channel, and it counts as a failure.
    let gone = || {
        app.limits.auth_failures.fail(&client.key, app.clock.unix());
        app.audit(
            approver.as_ref().map(|w| w.account),
            approver.as_ref().map(|w| &w.member),
            &client.ip,
            "pair.miss",
            serde_json::json!({ "channel": channel }),
        );
        ApiError::not_found()
    };
    let (rx, tx, closed, peer_ip) = {
        let mut m = app.pairs.chans.lock().unwrap();
        let Some(c) = m.get_mut(&channel) else {
            drop(m);
            return Err(gone());
        };
        if newcomer {
            let ticket = bearer(&headers).ok_or_else(ApiError::unauthorized)?;
            let ok: bool = subtle::ConstantTimeEq::ct_eq(
                &pegboard_tunnel::sha256(ticket.as_bytes())[..],
                &c.ticket[..],
            )
            .into();
            if !ok || c.newcomer_in {
                drop(m);
                return Err(gone());
            }
            c.newcomer_in = true;
            c.newcomer_ip = client.ip.clone();
            (
                c.to_newcomer.1.take(),
                c.to_approver.0.clone(),
                c.closed.clone(),
                None,
            )
        } else {
            let who = approver.as_ref().expect("checked");
            if c.approver.is_some() {
                drop(m);
                return Err(gone());
            }
            c.approver = Some((who.account, who.member.clone()));
            (
                c.to_approver.1.take(),
                c.to_newcomer.0.clone(),
                c.closed.clone(),
                Some(c.newcomer_ip.clone()),
            )
        }
    };
    let Some(rx) = rx else {
        return Err(ApiError::conflict("that side is taken"));
    };
    let (account, member) = match &approver {
        Some(w) => (Some(w.account), Some(w.member.clone())),
        None => (None, None),
    };
    app.audit(
        account,
        member.as_ref(),
        &client.ip,
        if newcomer { "pair.join" } else { "pair.claim" },
        serde_json::json!({ "channel": channel }),
    );
    let ws = ws
        .protocols([crate::tunnel::SUBPROTOCOL])
        .max_message_size(MAX_PAIR_MESSAGE + 1024)
        .max_frame_size(MAX_PAIR_MESSAGE + 1024);
    Ok(ws.on_upgrade(move |socket| async move {
        run(app.clone(), socket, channel, rx, tx, closed, peer_ip).await;
        app.pairs.close(channel);
        app.audit(
            account,
            member.as_ref(),
            &client.ip,
            "pair.close",
            serde_json::json!({ "channel": channel }),
        );
    }))
}

async fn run(
    app: Arc<App>,
    socket: WebSocket,
    channel: u16,
    mut rx: mpsc::Receiver<Vec<u8>>,
    tx: mpsc::Sender<Vec<u8>>,
    closed: Arc<Notify>,
    peer_ip: Option<String>,
) {
    let (mut sink, mut stream) = socket.split();
    // The approver hears where the newcomer connects from.
    if let Some(ip) = peer_ip {
        let info = serde_json::json!({ "newcomerIp": ip }).to_string();
        if sink.send(Message::Text(info.into())).await.is_err() {
            return;
        }
    }
    let dead = app.cfg.timings.dead;
    let closed_wait = closed.notified();
    tokio::pin!(closed_wait);
    loop {
        tokio::select! {
            biased;
            out = rx.recv() => match out {
                Some(b) => if sink.send(Message::Binary(b.into())).await.is_err() { break },
                None => break,
            },
            _ = &mut closed_wait => {
                // What the other side sent before it left is still delivered.
                while let Ok(b) = rx.try_recv() {
                    if sink.send(Message::Binary(b.into())).await.is_err() {
                        break;
                    }
                }
                break;
            }
            inp = tokio::time::timeout(dead, stream.next()) => match inp {
                Ok(Some(Ok(Message::Binary(b)))) => {
                    if b.len() > MAX_PAIR_MESSAGE || !count_one(&app, channel) {
                        break;
                    }
                    #[allow(unused_mut)]
                    let mut b = b.to_vec();
                    #[cfg(feature = "hostile-test")]
                    if *app.hostile.pair_tamper.lock().unwrap() {
                        if let Some(x) = b.get_mut(5) {
                            *x ^= 0x40;
                        }
                    }
                    if tx.try_send(b).is_err() {
                        break;
                    }
                }
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
                _ => break,
            },
        }
    }
    let _ = sink.send(Message::Close(None)).await;
}

/// Counts one message on the channel; false past the limit (or if the channel is gone).
fn count_one(app: &App, channel: u16) -> bool {
    let mut m = app.pairs.chans.lock().unwrap();
    match m.get_mut(&channel) {
        Some(c) if c.count < MAX_MESSAGES => {
            c.count += 1;
            true
        }
        _ => false,
    }
}
