//! The `confirm` channel (design S13, 6.7): the relay subscribes to its daemon's
//! confirmations (`confirm.subscribe`, a socket connection of its own per stream, opened at
//! the device's first message) and passes on only those of sessions the stream's device made
//! through this relay. The device answers with `confirm.respond {confirmId, answer}`; the
//! daemon gets it with `by: "remote:<device ID>"`, made here.
//!
//! To the device: `confirm.pending` (a `ConfirmRequired`: what the 3b window shows, the
//! session, `expiresAt`) and `confirm.gone {confirmId, outcome}` notices, and the answers to
//! `confirm.list` (`{pending: [...]}`, its own sessions' only) and `confirm.respond`.

use super::channels::{allowed, audit_call, owns_session, reply, Ctx};
use super::filter::unknown_method;
use pegboard_protocol::{
    codes, ConfirmRequired, ConfirmResolved, ConfirmRespondParams, Request, Response, RpcError,
};
use pegboard_tunnel::channel::Channel;
use serde_json::{json, Value};
use std::collections::HashMap;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

/// The longest notice line read from the daemon.
const MAX_NOTICE: u64 = 1 << 20;

fn internal(m: impl Into<String>) -> RpcError {
    RpcError {
        code: codes::INTERNAL.into(),
        message: m.into(),
        data: None,
    }
}

/// The daemon's confirmation notices, one JSON line each.
pub struct Feed {
    r: BufReader<tokio::net::UnixStream>,
}

impl Feed {
    /// Subscribes (a blocking connect, off the async threads).
    pub async fn open(
        link: std::sync::Arc<dyn super::filter::DaemonLink>,
    ) -> Result<Feed, RpcError> {
        let s = tokio::task::spawn_blocking(move || link.confirm_subscribe())
            .await
            .map_err(|e| internal(e.to_string()))??;
        s.set_nonblocking(true)
            .map_err(|e| internal(e.to_string()))?;
        let s = tokio::net::UnixStream::from_std(s).map_err(|e| internal(e.to_string()))?;
        Ok(Feed {
            r: BufReader::new(s),
        })
    }

    /// The next notice; `None` when the subscription ended (or sent a line that is not one).
    pub async fn next(&mut self) -> Option<Value> {
        let mut line = Vec::new();
        let n = (&mut self.r)
            .take(MAX_NOTICE + 1)
            .read_until(b'\n', &mut line)
            .await
            .ok()?;
        if n == 0 || line.len() as u64 > MAX_NOTICE {
            return None;
        }
        serde_json::from_slice(&line).ok()
    }
}

fn notice(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// What one confirm stream passed on.
pub struct Confirms {
    pub ctx: Ctx,
    /// Confirmations sent to this device, and their sessions.
    sent: HashMap<String, String>,
    /// Sessions looked up: whether each is this device's.
    owners: HashMap<String, bool>,
}

impl Confirms {
    pub fn new(ctx: Ctx) -> Confirms {
        Confirms {
            ctx,
            sent: HashMap::new(),
            owners: HashMap::new(),
        }
    }

    async fn owns(&mut self, session: &str) -> bool {
        if let Some(o) = self.owners.get(session) {
            return *o;
        }
        let (link, peer, s) = (
            self.ctx.link.clone(),
            self.ctx.peer.clone(),
            session.to_owned(),
        );
        let o = tokio::task::spawn_blocking(move || owns_session(&*link, &peer, &s))
            .await
            .unwrap_or(false);
        self.owners.insert(session.to_owned(), o);
        o
    }

    /// A notice from the daemon: what to send the device, if anything.
    pub async fn notice(&mut self, v: &Value) -> Option<Value> {
        match v.get("method").and_then(Value::as_str)? {
            "confirm.required" => {
                let r: ConfirmRequired = serde_json::from_value(v["params"].clone()).ok()?;
                if !self.owns(&r.session_id.0).await {
                    return None;
                }
                self.sent
                    .insert(r.confirm_id.clone(), r.session_id.0.clone());
                Some(notice("confirm.pending", serde_json::to_value(&r).ok()?))
            }
            "confirm.resolved" => {
                let r: ConfirmResolved = serde_json::from_value(v["params"].clone()).ok()?;
                self.sent.remove(&r.confirm_id)?;
                Some(notice(
                    "confirm.gone",
                    json!({ "confirmId": r.confirm_id, "outcome": r.outcome }),
                ))
            }
            _ => None,
        }
    }

    /// A request from the device.
    pub async fn request(&mut self, req: &Request) -> Response {
        let out = self.decide(req).await;
        audit_call(&self.ctx.audit, Channel::Confirm, &self.ctx.peer, req, &out);
        reply(req.id, out)
    }

    async fn call(&self, method: &'static str, params: Value) -> Result<Value, RpcError> {
        let link = self.ctx.link.clone();
        tokio::task::spawn_blocking(move || link.call(method, params))
            .await
            .map_err(|e| internal(e.to_string()))?
    }

    async fn decide(&mut self, req: &Request) -> Result<Value, RpcError> {
        let m = req.method.as_str();
        if !allowed(Channel::Confirm, m) || !Channel::Confirm.allowed(&self.ctx.peer.levels) {
            return Err(unknown_method(m));
        }
        match m {
            "confirm.list" => {
                let v = self.call("confirm.list", json!({})).await?;
                let all: Vec<ConfirmRequired> =
                    serde_json::from_value(v["pending"].clone()).unwrap_or_default();
                let mut mine = Vec::new();
                for r in all {
                    if self.owns(&r.session_id.0).await {
                        self.sent
                            .insert(r.confirm_id.clone(), r.session_id.0.clone());
                        mine.push(r);
                    }
                }
                Ok(json!({ "pending": mine }))
            }
            "confirm.respond" => {
                let p: ConfirmRespondParams = serde_json::from_value(req.params.clone())
                    .map_err(|e| super::channels::invalid(&format!("bad params: {e}")))?;
                if !self.sent.contains_key(&p.confirm_id) {
                    // The daemon's own answer, to the letter.
                    return Err(RpcError {
                        code: codes::CONFIRM_NOT_FOUND.to_string(),
                        message: "no confirmation with that id is waiting (it was answered, \
                                  timed out or never was)"
                            .to_string(),
                        data: None,
                    });
                }
                let by = format!(
                    "{}{}",
                    pegboard_protocol::REMOTE_BY_PREFIX,
                    self.ctx.peer.device
                );
                self.call(
                    "confirm.respond",
                    json!({ "confirmId": p.confirm_id, "answer": p.answer, "by": by }),
                )
                .await
            }
            _ => Err(unknown_method(m)),
        }
    }
}
