//! The account role's streams to relays (design S13, 6.2): one long-lived `confirm` stream
//! to each relay where this device holds `confirm` (broken: opened again after phase 4's
//! backoff), and the streams the built-in page asks for (`open`). All of them within this
//! device's limit: `MAX_AGENT_STREAMS` of the server's 16 a device, `screen` two at once,
//! `credential` one.
//!
//! Each stream opens as the CLI's do (`client::open_after_sync`): the log is read again
//! first, and a relay kept behind (`log_withheld`) is brought the entries it lacks inside the
//! end-to-end channel.

use super::AgentOpts;
use crate::client::{open_after_sync, Stream};
use crate::keystore::KeyStore;
use crate::state;
use pegboard_protocol::{codes, ConfirmAnswer, ConfirmOutcome, ConfirmRequired, RpcError};
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::log::State;
use pegboard_tunnel::{Kind, MemberId};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};

/// Streams the agent holds at once: the server lets a device have 16, and the CLI and the
/// MCP server keep some for themselves.
pub const MAX_AGENT_STREAMS: usize = 12;
/// `screen` streams at once (phase 5 design, "로컬 데몬의 계정 역할").
pub const MAX_SCREEN: usize = 2;
/// `credential` streams at once (one login help).
pub const MAX_CREDENTIAL: usize = 1;
/// Confirmation events kept for a slow reader.
const EVENTS: usize = 256;
/// Confirmations one relay's stream holds as pending; more are not told (the page denies
/// past its own, smaller, limit; a relay that never says they went cannot grow this).
pub const MAX_LINK_PENDING: usize = 32;

/// A confirmation of one of this device's remote sessions, from a relay's confirm stream.
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteConfirm {
    /// Waiting for a person: what the 3b window shows (`confirm.pending`).
    Pending {
        relay: MemberId,
        /// The relay's name in the verified log.
        relay_name: String,
        confirm: ConfirmRequired,
    },
    /// Not waiting any more: answered (here or elsewhere), timed out, or the stream broke
    /// (`outcome` none; it comes back as pending when the stream opens again).
    Gone {
        relay: MemberId,
        confirm_id: String,
        outcome: Option<ConfirmOutcome>,
    },
    /// The relay's name in the verified log changed.
    Renamed { relay: MemberId, relay_name: String },
}

/// What one relay's confirm stream has pending now (`AccountAgent::confirm_pending`).
#[derive(Clone, Debug, PartialEq)]
pub struct LinkPending {
    pub relay: MemberId,
    pub relay_name: String,
    pub pending: Vec<ConfirmRequired>,
}

type Pending = Mutex<HashMap<String, ConfirmRequired>>;

/// One relay's confirm stream, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmLink {
    pub relay: MemberId,
    pub connected: bool,
    /// Failed openings in a row.
    pub failures: u32,
}

#[derive(Default)]
struct Counts {
    total: usize,
    screen: usize,
    credential: usize,
}

/// A place among the agent's streams, given back when dropped.
struct Slot {
    counts: Arc<Mutex<Counts>>,
    ch: Channel,
}

impl Slot {
    fn take(counts: &Arc<Mutex<Counts>>, ch: Channel) -> Result<Slot, RpcError> {
        let mut c = counts.lock().unwrap();
        let full = c.total >= MAX_AGENT_STREAMS
            || (ch == Channel::Screen && c.screen >= MAX_SCREEN)
            || (ch == Channel::Credential && c.credential >= MAX_CREDENTIAL);
        if full {
            return Err(RpcError {
                code: codes::RELAY_REFUSED.into(),
                message: format!(
                    "too many streams are open ({} at most, {MAX_SCREEN} screens, \
                     {MAX_CREDENTIAL} login help)",
                    MAX_AGENT_STREAMS
                ),
                data: None,
            });
        }
        c.total += 1;
        match ch {
            Channel::Screen => c.screen += 1,
            Channel::Credential => c.credential += 1,
            _ => {}
        }
        Ok(Slot {
            counts: counts.clone(),
            ch,
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut c = self.counts.lock().unwrap();
        c.total -= 1;
        match self.ch {
            Channel::Screen => c.screen -= 1,
            Channel::Credential => c.credential -= 1,
            _ => {}
        }
    }
}

/// A stream the agent opened; its place is given back when it is dropped or closed.
pub struct AgentStream {
    stream: Stream,
    _slot: Slot,
}

impl AgentStream {
    pub async fn close(self) {
        self.stream.close().await
    }
}

impl std::ops::Deref for AgentStream {
    type Target = Stream;
    fn deref(&self) -> &Stream {
        &self.stream
    }
}

impl std::ops::DerefMut for AgentStream {
    fn deref_mut(&mut self) -> &mut Stream {
        &mut self.stream
    }
}

enum Cmd {
    Respond {
        confirm_id: String,
        answer: ConfirmAnswer,
        reply: oneshot::Sender<Result<(), RpcError>>,
    },
}

struct Link {
    task: tokio::task::JoinHandle<()>,
    cmds: mpsc::UnboundedSender<Cmd>,
    connected: Arc<AtomicBool>,
    failures: Arc<AtomicU32>,
    /// Confirmations it told of as pending.
    pending: Arc<Pending>,
    /// The relay's name in the verified log.
    name: Arc<Mutex<String>>,
}

pub(super) struct Inner {
    pub(super) home: PathBuf,
    pub(super) store: Box<dyn KeyStore>,
    pub(super) opts: AgentOpts,
    pub(super) events: broadcast::Sender<RemoteConfirm>,
    links: Mutex<HashMap<MemberId, Link>>,
    counts: Arc<Mutex<Counts>>,
}

fn other(m: impl std::fmt::Display) -> RpcError {
    RpcError {
        code: codes::INTERNAL.into(),
        message: m.to_string(),
        data: None,
    }
}

fn disconnected() -> RpcError {
    crate::client::disconnected()
}

/// The wait before opening a broken confirm stream again: `min` doubling with each failure
/// up to `max`, and up to half of it again as jitter.
pub fn link_backoff(min: Duration, max: Duration, failures: u32) -> Duration {
    let base = min
        .saturating_mul(1u32 << failures.min(16))
        .min(max.max(min));
    let half = base.as_millis() as u64 / 2;
    base + Duration::from_millis(rand::random::<u64>() % (half + 1))
}

impl Inner {
    pub(super) fn new(home: PathBuf, store: Box<dyn KeyStore>, opts: AgentOpts) -> Arc<Inner> {
        Arc::new(Inner {
            home,
            store,
            opts,
            events: broadcast::channel(EVENTS).0,
            links: Mutex::new(HashMap::new()),
            counts: Arc::new(Mutex::new(Counts::default())),
        })
    }

    pub(super) fn streams_open(&self) -> usize {
        self.counts.lock().unwrap().total
    }

    pub(super) fn links(&self) -> Vec<ConfirmLink> {
        let mut v: Vec<ConfirmLink> = self
            .links
            .lock()
            .unwrap()
            .iter()
            .map(|(r, l)| ConfirmLink {
                relay: r.clone(),
                connected: l.connected.load(Ordering::SeqCst),
                failures: l.failures.load(Ordering::SeqCst),
            })
            .collect();
        v.sort_by(|a, b| a.relay.as_str().cmp(b.relay.as_str()));
        v
    }

    /// What every confirm stream has pending now.
    pub(super) fn pending(&self) -> Vec<LinkPending> {
        self.links
            .lock()
            .unwrap()
            .iter()
            .map(|(r, l)| LinkPending {
                relay: r.clone(),
                relay_name: l.name.lock().unwrap().clone(),
                pending: l.pending.lock().unwrap().values().cloned().collect(),
            })
            .collect()
    }

    fn gone_all(&self, relay: &MemberId, pending: &Pending) {
        for (id, _) in pending.lock().unwrap().drain() {
            let _ = self.events.send(RemoteConfirm::Gone {
                relay: relay.clone(),
                confirm_id: id,
                outcome: None,
            });
        }
    }

    pub(super) fn stop_links(&self) {
        for (relay, l) in self.links.lock().unwrap().drain() {
            l.task.abort();
            self.gone_all(&relay, &l.pending);
        }
    }

    /// One confirm stream to each alive relay where this device holds `confirm` in `verified`;
    /// the others' are stopped.
    pub(super) fn keep_links(self: &Arc<Self>, verified: &State) {
        let Ok(Some(st)) = state::load(&self.home, Kind::Device) else {
            return;
        };
        let want: HashMap<MemberId, String> = verified
            .members()
            .filter(|m| m.alive && m.kind == Kind::Relay)
            .filter(|m| Channel::Confirm.allowed(&verified.levels(&m.id, &st.me)))
            .map(|m| (m.id.clone(), m.name.clone()))
            .collect();
        let mut links = self.links.lock().unwrap();
        let stale: Vec<MemberId> = links
            .iter()
            .filter(|(r, l)| !want.contains_key(*r) || l.task.is_finished())
            .map(|(r, _)| r.clone())
            .collect();
        for r in stale {
            if let Some(l) = links.remove(&r) {
                l.task.abort();
                self.gone_all(&r, &l.pending);
            }
        }
        for (relay, name) in want {
            if let Some(l) = links.get(&relay) {
                let mut known = l.name.lock().unwrap();
                if *known != name {
                    known.clone_from(&name);
                    let _ = self.events.send(RemoteConfirm::Renamed {
                        relay: relay.clone(),
                        relay_name: name,
                    });
                }
                continue;
            }
            let (tx, rx) = mpsc::unbounded_channel();
            let connected = Arc::new(AtomicBool::new(false));
            let failures = Arc::new(AtomicU32::new(0));
            let pending = Arc::new(Mutex::new(HashMap::new()));
            let name = Arc::new(Mutex::new(name));
            let task = tokio::spawn(confirm_link(
                self.clone(),
                relay.clone(),
                rx,
                connected.clone(),
                failures.clone(),
                pending.clone(),
                name.clone(),
            ));
            links.insert(
                relay,
                Link {
                    task,
                    cmds: tx,
                    connected,
                    failures,
                    pending,
                    name,
                },
            );
        }
    }

    /// A stream to `relay` on `ch`, the log read again first; refused here when this device
    /// lacks the channel's levels in its verified log (the relay would refuse it too).
    async fn connect(&self, relay: &MemberId, ch: Channel) -> Result<(Stream, State), RpcError> {
        let mut st = state::require(&self.home, Kind::Device).map_err(RpcError::from)?;
        let api = crate::account::api_for(&self.home, &*self.store, &st).map_err(RpcError::from)?;
        let (s, verified) = open_after_sync(&self.home, &api, &mut st, relay, ch).await?;
        Ok((s, verified))
    }

    pub(super) async fn open(
        &self,
        relay: &MemberId,
        ch: Channel,
    ) -> Result<AgentStream, RpcError> {
        if ch == Channel::Confirm {
            return Err(RpcError {
                code: codes::INVALID_PARAMS.into(),
                message: "the confirm stream is kept by the account role itself".into(),
                data: None,
            });
        }
        let slot = Slot::take(&self.counts, ch)?;
        let (stream, _) = self.connect(relay, ch).await?;
        Ok(AgentStream {
            stream,
            _slot: slot,
        })
    }

    pub(super) async fn respond(
        &self,
        relay: &MemberId,
        confirm_id: &str,
        answer: ConfirmAnswer,
    ) -> Result<(), RpcError> {
        let cmds = self
            .links
            .lock()
            .unwrap()
            .get(relay)
            .filter(|l| l.connected.load(Ordering::SeqCst))
            .map(|l| l.cmds.clone())
            .ok_or_else(disconnected)?;
        let (reply, rx) = oneshot::channel();
        cmds.send(Cmd::Respond {
            confirm_id: confirm_id.to_owned(),
            answer,
            reply,
        })
        .map_err(|_| disconnected())?;
        rx.await.map_err(|_| disconnected())?
    }
}

/// One relay's confirm stream, opened again after a break until the agent stops it.
async fn confirm_link(
    inner: Arc<Inner>,
    relay: MemberId,
    mut cmds: mpsc::UnboundedReceiver<Cmd>,
    connected: Arc<AtomicBool>,
    failures: Arc<AtomicU32>,
    pending: Arc<Pending>,
    known_name: Arc<Mutex<String>>,
) {
    loop {
        let opened = match Slot::take(&inner.counts, Channel::Confirm) {
            Ok(slot) => inner
                .connect(&relay, Channel::Confirm)
                .await
                .map(|(s, v)| (s, v, slot)),
            Err(e) => Err(e),
        };
        match opened {
            Ok((stream, verified, _slot)) => {
                failures.store(0, Ordering::SeqCst);
                // As the log has it: the page escapes it, once.
                let name = verified
                    .member(&relay)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                known_name.lock().unwrap().clone_from(&name);
                let quit = serve_link(
                    &inner, &relay, &name, stream, &mut cmds, &pending, &connected,
                )
                .await;
                connected.store(false, Ordering::SeqCst);
                inner.gone_all(&relay, &pending);
                if quit {
                    return;
                }
            }
            Err(e) => {
                let n = failures.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 1 || n.is_power_of_two() {
                    eprintln!(
                        "pegboard: account: confirmations from {relay}: {}",
                        e.message
                    );
                }
            }
        }
        let wait = link_backoff(
            inner.opts.backoff_min,
            inner.opts.backoff_max,
            failures.load(Ordering::SeqCst),
        );
        // Answers asked for meanwhile fail at once.
        let sleep = tokio::time::sleep(wait);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => break,
                c = cmds.recv() => match c {
                    Some(Cmd::Respond { reply, .. }) => { let _ = reply.send(Err(disconnected())); }
                    None => return,
                },
            }
        }
    }
}

/// Notes `c` as pending: true when it is to be told (not told before, and fewer than
/// `MAX_LINK_PENDING` are).
fn note_pending(pending: &Pending, c: &ConfirmRequired) -> bool {
    let mut p = pending.lock().unwrap();
    if p.contains_key(&c.confirm_id) || p.len() >= MAX_LINK_PENDING {
        return false;
    }
    p.insert(c.confirm_id.clone(), c.clone());
    true
}

/// Serves an open confirm stream until it breaks. True when the agent is gone.
async fn serve_link(
    inner: &Inner,
    relay: &MemberId,
    name: &str,
    mut stream: Stream,
    cmds: &mut mpsc::UnboundedReceiver<Cmd>,
    pending: &Pending,
    connected: &AtomicBool,
) -> bool {
    let tell_pending = |c: ConfirmRequired| {
        if !note_pending(pending, &c) {
            return;
        }
        let _ = inner.events.send(RemoteConfirm::Pending {
            relay: relay.clone(),
            relay_name: name.to_owned(),
            confirm: c,
        });
    };
    // The first request subscribes the relay to its daemon and lists what already waits.
    let Ok(list_id) = stream.send_request("confirm.list", json!({})).await else {
        return false;
    };
    let mut replies: HashMap<u64, oneshot::Sender<Result<(), RpcError>>> = HashMap::new();
    let quit = loop {
        tokio::select! {
            m = stream.next_message() => {
                let Ok(v) = m else { break false };
                match v.get("method").and_then(Value::as_str) {
                    Some("confirm.pending") => {
                        if let Ok(c) = serde_json::from_value::<ConfirmRequired>(v["params"].clone()) {
                            tell_pending(c);
                        }
                    }
                    Some("confirm.gone") => {
                        let id = v["params"]["confirmId"].as_str().unwrap_or("").to_owned();
                        if pending.lock().unwrap().remove(&id).is_some() {
                            let outcome = serde_json::from_value(v["params"]["outcome"].clone()).ok();
                            let _ = inner.events.send(RemoteConfirm::Gone {
                                relay: relay.clone(),
                                confirm_id: id,
                                outcome,
                            });
                        }
                    }
                    Some(_) => {}
                    None => {
                        let Some(id) = v.get("id").and_then(Value::as_u64) else { continue };
                        let err = v.get("error").filter(|e| !e.is_null()).map(|e| {
                            serde_json::from_value::<RpcError>(e.clone()).unwrap_or_else(other)
                        });
                        if id == list_id {
                            if err.is_some() {
                                break false;
                            }
                            let list: Vec<ConfirmRequired> =
                                serde_json::from_value(v["result"]["pending"].clone()).unwrap_or_default();
                            for c in list {
                                tell_pending(c);
                            }
                            // Connected once the relay listens to its daemon for us.
                            connected.store(true, Ordering::SeqCst);
                        } else if let Some(r) = replies.remove(&id) {
                            let _ = r.send(err.map_or(Ok(()), Err));
                        }
                    }
                }
            }
            c = cmds.recv() => match c {
                Some(Cmd::Respond { confirm_id, answer, reply }) => {
                    match stream
                        .send_request(
                            "confirm.respond",
                            json!({ "confirmId": confirm_id, "answer": answer }),
                        )
                        .await
                    {
                        Ok(id) => { replies.insert(id, reply); }
                        Err(e) => { let _ = reply.send(Err(e)); break false; }
                    }
                }
                None => break true,
            },
        }
    };
    for (_, r) in replies.drain() {
        let _ = r.send(Err(disconnected()));
    }
    stream.close().await;
    quit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_backoff_doubles_with_jitter_up_to_the_max() {
        let (min, max) = (Duration::from_secs(1), Duration::from_secs(60));
        for _ in 0..50 {
            let w = link_backoff(min, max, 0);
            assert!(w >= min && w <= min * 3 / 2, "{w:?}");
            let w = link_backoff(min, max, 3);
            assert!(w >= min * 8 && w <= min * 12, "{w:?}");
            let w = link_backoff(min, max, 40);
            assert!(w >= max && w <= max * 3 / 2, "{w:?}");
        }
    }

    #[test]
    fn a_link_holds_a_confirmation_once_and_so_many() {
        let pending: Pending = Mutex::new(HashMap::new());
        let c = |n: usize| ConfirmRequired {
            confirm_id: format!("{n:032x}"),
            session_id: pegboard_protocol::SessionId("s_abcdefgh".into()),
            session_name: "x".into(),
            profile: "default".into(),
            class: pegboard_protocol::ActionClass::Upload,
            details: Vec::new(),
            offer_allow_for_session: false,
            expires_at: "2026-12-07T00:00:00Z".into(),
        };
        assert!(note_pending(&pending, &c(0)));
        assert!(!note_pending(&pending, &c(0)), "told once");
        for n in 1..MAX_LINK_PENDING {
            assert!(note_pending(&pending, &c(n)));
        }
        assert!(!note_pending(&pending, &c(MAX_LINK_PENDING)), "no more");
        pending.lock().unwrap().remove(&c(3).confirm_id);
        assert!(note_pending(&pending, &c(MAX_LINK_PENDING)));
    }

    #[test]
    fn slots_keep_the_limits_and_come_back() {
        let counts = Arc::new(Mutex::new(Counts::default()));
        let a = Slot::take(&counts, Channel::Screen).unwrap();
        let _b = Slot::take(&counts, Channel::Screen).unwrap();
        assert!(Slot::take(&counts, Channel::Screen).is_err());
        drop(a);
        let _a = Slot::take(&counts, Channel::Screen).unwrap();
        let c = Slot::take(&counts, Channel::Credential).unwrap();
        assert!(Slot::take(&counts, Channel::Credential).is_err());
        drop(c);
        let mut held = Vec::new();
        while let Ok(s) = Slot::take(&counts, Channel::Recording) {
            held.push(s);
        }
        assert_eq!(counts.lock().unwrap().total, MAX_AGENT_STREAMS);
        drop(held);
        assert_eq!(counts.lock().unwrap().total, 2);
    }
}
