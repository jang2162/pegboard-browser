//! The `confirm` channel (phase 5 design, S13, "원격 확인"): the relay subscribes to its daemon's
//! confirmations of the stream's device (`confirm.subscribe {origin: "d_…"}`, a socket
//! connection of its own, opened at the device's first message), so the daemon counts the
//! device as a responder for its own sessions only, and passes on only those of sessions the
//! device made through this relay (checked again here). A device has one confirm stream on
//! a relay: a new one replaces the old (phase 5 design, item 3a-53). The device answers with
//! `confirm.respond {confirmId, answer}`; the daemon gets it with `by: "remote:<device ID>"`, made
//! here.
//!
//! To the device: `confirm.pending` (a `ConfirmRequired`: what the 3b window shows, the
//! session, `expiresAt`) and `confirm.gone {confirmId, outcome}` notices, and the answers to
//! `confirm.list` (`{pending: [...]}`, its own sessions' only) and `confirm.respond`.

use super::channels::{allowed, audit_call, lookup_owner, reply, Ctx};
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
    /// Subscribes for the sessions `device` made through the relay (a blocking connect, off
    /// the async threads).
    pub async fn open(
        link: std::sync::Arc<dyn super::filter::DaemonLink>,
        device: String,
    ) -> Result<Feed, RpcError> {
        let s = tokio::task::spawn_blocking(move || link.confirm_subscribe(&device))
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
    /// Sessions looked up: whether each is this device's (only answers the daemon gave).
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
        let o = tokio::task::spawn_blocking(move || lookup_owner(&*link, &peer, &s))
            .await
            .ok()
            .flatten();
        // A lookup that failed is not kept: the next notice asks again.
        if let Some(o) = o {
            self.owners.insert(session.to_owned(), o);
        }
        o.unwrap_or(false)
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
                self.ctx.audit.event(
                    "confirm.pending",
                    json!({
                        "confirmId": r.confirm_id, "sessionId": r.session_id.0,
                        "device": self.ctx.peer.device,
                    }),
                );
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

#[cfg(test)]
mod tests {
    use super::super::channels::testing::*;
    use super::*;
    use pegboard_tunnel::log::Level;
    use std::sync::Arc;

    fn required(confirm: &str, session: &str) -> Value {
        json!({ "jsonrpc": "2.0", "method": "confirm.required", "params": {
            "confirmId": confirm, "sessionId": session, "sessionName": "x", "profile": "default",
            "class": "upload", "details": [], "offerAllowForSession": false,
            "expiresAt": "2026-12-07T00:00:00Z",
        }})
    }

    #[tokio::test]
    async fn a_failed_owner_lookup_is_not_kept() {
        let d = tempfile::tempdir().unwrap();
        let link = Arc::new(Link::default());
        link.answer(
            "session.info_any",
            Err(RpcError {
                code: codes::NOT_RUNNING.into(),
                message: "the daemon is restarting".into(),
                data: None,
            }),
        );
        let mut c = Confirms::new(ctx(link.clone(), D1, vec![Level::Confirm], d.path()));
        // The daemon did not answer: nothing passed on, and nothing kept.
        assert!(c.notice(&required("c1", "s_aaaaaaaa")).await.is_none());
        link.answer("session.info_any", Ok(session("s_aaaaaaaa", Some(D1), "t")));
        let out = c
            .notice(&required("c2", "s_aaaaaaaa"))
            .await
            .expect("asked again");
        assert_eq!(out["method"], "confirm.pending");
        assert_eq!(link.calls_of("session.info_any"), 2);
        // An answer is kept.
        assert!(c.notice(&required("c3", "s_aaaaaaaa")).await.is_some());
        assert_eq!(link.calls_of("session.info_any"), 2);
        // What was sent is in the audit: the confirmation, its session, the device.
        let audit = std::fs::read_to_string(c.ctx.audit.path()).unwrap();
        let sent: Vec<Value> = audit
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|l| l["event"] == "confirm.pending")
            .collect();
        assert_eq!(sent.len(), 2, "{audit}");
        assert_eq!(sent[0]["confirmId"], "c2");
        assert_eq!(sent[0]["sessionId"], "s_aaaaaaaa");
        assert_eq!(sent[0]["device"], D1);
    }
}
