//! The phase 5 channels on the relay (design 6.3, S10, S13, S19): each channel has its own
//! allow-list of messages and its own origin checks. `core` keeps phase 4's list
//! (`filter::ALLOWED`, unchanged); `confirm` is served by its own loop (`confirm.rs`). A
//! message outside a channel's list answers exactly as an unknown method does.
//!
//! The channel and the levels were judged when the stream opened, by the channel named inside
//! the end-to-end handshake (never the server's frame); each request is judged again here.

use super::audit::Audit;
use super::caps::Caps;
use super::filter::{unknown_method, DaemonLink, Peer};
use super::recording::Origins;
use pegboard_protocol::{codes, Request, Response, RpcError, SessionId, SessionInfo};
use pegboard_tunnel::channel::Channel;
use serde_json::{json, Value};
use std::sync::Arc;

/// `recording` (level `recording.read`): read only.
pub const RECORDING: [&str; 3] = ["recording.list", "recording.model", "recording.frame"];
/// `confirm` (level `confirm`): what the device asks; the relay also sends it
/// `confirm.pending` and `confirm.gone` notices.
pub const CONFIRM: [&str; 2] = ["confirm.list", "confirm.respond"];
/// `admin` (level `manage`).
pub const ADMIN: [&str; 2] = ["relay.audit.tail", "relay.status"];
/// `screen` (level `screen.view`; input also `screen.input`): checked, not served yet
/// (phase 5 task 10).
pub const SCREEN: [&str; 2] = ["screen.open", "screen.input"];
/// `credential` (levels `credential.provide` and `screen.view`): checked, not served yet
/// (phase 5 task 12).
pub const CREDENTIAL: [&str; 4] = [
    "assist.begin",
    "assist.fill",
    "assist.passkey.response",
    "assist.end",
];

/// Whether `method` is on `channel`'s list (`core`: phase 4's).
pub fn allowed(channel: Channel, method: &str) -> bool {
    let list: &[&str] = match channel {
        Channel::Core => &super::filter::ALLOWED,
        Channel::Recording => &RECORDING,
        Channel::Confirm => &CONFIRM,
        Channel::Admin => &ADMIN,
        Channel::Screen => &SCREEN,
        Channel::Credential => &CREDENTIAL,
    };
    list.contains(&method)
}

/// What a request on a phase 5 channel may use.
#[derive(Clone)]
pub struct Ctx {
    pub link: Arc<dyn DaemonLink>,
    pub peer: Peer,
    pub caps: Caps,
    pub audit: Arc<Audit>,
    pub origins: Arc<Origins>,
    /// `relay.status`'s answer, made when the request came.
    pub status: Value,
}

/// The daemon's own answer for a session it does not have, to the letter.
pub fn no_session(id: &str) -> RpcError {
    RpcError {
        code: codes::SESSION_NOT_FOUND.into(),
        message: format!("no session {id}"),
        data: None,
    }
}

pub fn invalid(m: &str) -> RpcError {
    RpcError {
        code: codes::INVALID_PARAMS.into(),
        message: m.into(),
        data: None,
    }
}

/// The `sessionId` of a session method, checked for its form.
pub fn session_param(p: &Value) -> Result<String, RpcError> {
    p.get("sessionId")
        .and_then(Value::as_str)
        .filter(|s| SessionId::parse(s).is_some())
        .map(str::to_owned)
        .ok_or_else(|| invalid("a session method needs its sessionId"))
}

/// Whether the open session `id` is the asking device's (made through this relay by it).
pub fn owns_session(link: &dyn DaemonLink, peer: &Peer, id: &str) -> bool {
    link.call("session.info_any", json!({ "sessionId": id }))
        .ok()
        .and_then(|v| serde_json::from_value::<SessionInfo>(v).ok())
        .is_some_and(|info| peer.owns(&info))
}

/// The session of a session method, the asking device's or `session_not_found`.
pub fn own_session(ctx: &Ctx, p: &Value) -> Result<String, RpcError> {
    let id = session_param(p)?;
    if !owns_session(&*ctx.link, &ctx.peer, &id) {
        return Err(no_session(&id));
    }
    Ok(id)
}

/// Answers one request on a request-and-answer phase 5 channel. Blocking.
pub fn handle(channel: Channel, ctx: &Ctx, req: &Request) -> Response {
    let m = req.method.as_str();
    let out = if !allowed(channel, m) || !channel.allowed(&ctx.peer.levels) {
        Err(unknown_method(m))
    } else {
        match channel {
            Channel::Recording => super::recording::decide(ctx, req),
            Channel::Admin => super::admin::decide(ctx, req),
            Channel::Screen => super::screen::decide(ctx, req),
            Channel::Credential => super::credential::decide(ctx, req),
            Channel::Core | Channel::Confirm => Err(unknown_method(m)),
        }
    };
    audit_call(&ctx.audit, channel, &ctx.peer, req, &out);
    reply(req.id, out)
}

/// One `call` event: who, the channel, the method, the session or recording, the outcome;
/// never arguments or contents.
pub fn audit_call(
    audit: &Audit,
    channel: Channel,
    peer: &Peer,
    req: &Request,
    out: &Result<Value, RpcError>,
) {
    let mut fields = json!({
        "via": peer.via, "device": peer.device, "deviceName": peer.name,
        "channel": channel.as_str(), "method": req.method,
        "outcome": match out { Ok(_) => "ok".to_owned(), Err(e) => e.code.clone() },
    });
    for key in ["sessionId", "recordingId", "confirmId"] {
        if let Some(s) = req.params.get(key).and_then(Value::as_str) {
            // Only an ID's own characters, never a long value.
            if s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                fields[key] = s.into();
            }
        }
    }
    audit.event("call", fields);
}

pub fn reply(id: u64, r: Result<Value, RpcError>) -> Response {
    let (result, error) = match r {
        Ok(v) => (Some(v), None),
        Err(e) => (None, Some(e)),
    };
    Response {
        jsonrpc: "2.0".into(),
        id,
        result,
        error,
    }
}
