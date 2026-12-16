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
    lookup_owner(link, peer, id).unwrap_or(false)
}

/// Whether the session `id` is the asking device's: `Some(false)` also for a session the
/// daemon does not have, `None` when the daemon could not tell (it did not answer, or not
/// as expected), which is no answer to keep.
pub fn lookup_owner(link: &dyn DaemonLink, peer: &Peer, id: &str) -> Option<bool> {
    match link.call("session.info_any", json!({ "sessionId": id })) {
        Ok(v) => serde_json::from_value::<SessionInfo>(v)
            .ok()
            .map(|info| peer.owns(&info)),
        Err(e) if e.code == codes::SESSION_NOT_FOUND => Some(false),
        Err(_) => None,
    }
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
    });
    for key in ["sessionId", "recordingId", "confirmId"] {
        if let Some(s) = req.params.get(key).and_then(Value::as_str) {
            // Only an ID's own characters, never a long value.
            if s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                fields[key] = s.into();
            }
        }
    }
    // An answer a person gave is always written; other calls of a device, channel and
    // method once a minute with a count (a device calling fast cannot push the audit out).
    if channel == Channel::Confirm && req.method == "confirm.respond" && out.is_ok() {
        return audit.event("call", fields);
    }
    let method = if allowed(channel, &req.method) {
        req.method.as_str()
    } else {
        "(other)"
    };
    // The outcome is part of the kind: refusals are not hidden in a count of calls that
    // went through. A code that is not a plain name is one kind (`error`).
    let outcome = match out {
        Ok(_) => "ok",
        Err(e)
            if e.code.len() <= 32
                && e.code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') =>
        {
            e.code.as_str()
        }
        Err(_) => "error",
    };
    fields["outcome"] = outcome.into();
    let key = format!("{} {} {method} {outcome}", peer.device, channel.as_str());
    audit.repeated(key, "call", fields);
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

/// A daemon link for the channels' unit tests: answers by method as told, counts calls.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use pegboard_tunnel::log::Level;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Link {
        pub answers: Mutex<HashMap<String, Result<Value, RpcError>>>,
        pub calls: Mutex<Vec<String>>,
    }

    impl Link {
        pub fn answer(&self, method: &str, r: Result<Value, RpcError>) {
            self.answers.lock().unwrap().insert(method.into(), r);
        }
        pub fn calls_of(&self, method: &str) -> usize {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|m| *m == method)
                .count()
        }
    }

    impl DaemonLink for Link {
        fn call(&self, method: &str, _params: Value) -> Result<Value, RpcError> {
            self.calls.lock().unwrap().push(method.into());
            self.answers
                .lock()
                .unwrap()
                .get(method)
                .cloned()
                .unwrap_or_else(|| Err(unknown_method(method)))
        }
        fn browser_start(&self) -> Result<bool, RpcError> {
            Ok(false)
        }
        fn is_fork(&self) -> bool {
            false
        }
    }

    pub const D1: &str = "d_aaaaaaaaaaaaaaaa";
    pub const D2: &str = "d_bbbbbbbbbbbbbbbb";

    /// A context for device `device` with `levels`, in `home`.
    pub fn ctx(link: Arc<Link>, device: &str, levels: Vec<Level>, home: &std::path::Path) -> Ctx {
        Ctx {
            link,
            peer: Peer {
                via: pegboard_protocol::OriginVia::Relay,
                device: device.into(),
                name: "laptop".into(),
                levels,
            },
            caps: Caps::default(),
            audit: Arc::new(Audit::new(home)),
            origins: Arc::new(Origins::load(home)),
            status: json!({ "relay": "r_x" }),
        }
    }

    pub fn request(method: &str, params: Value) -> Request {
        Request {
            jsonrpc: "2.0".into(),
            id: 1,
            method: method.into(),
            params,
        }
    }

    /// A session as `session.info_any` and `session.list` give it.
    pub fn session(id: &str, origin: Option<&str>, created: &str) -> Value {
        let mut v = json!({
            "id": id, "name": "x", "profile": "default", "tabGroupId": 1, "targets": [],
            "state": "active", "recordingId": format!("r_{}", &id[2..]),
            "createdAt": created, "lastActivityAt": created,
            "policy": {}, "allowedForSession": [],
        });
        if let Some(d) = origin {
            v["origin"] = json!({ "via": "relay", "device": d, "deviceName": "x" });
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use pegboard_tunnel::log::Level;

    /// The inner checks of `admin` and `credential`, each on its own (the outer ones, at
    /// open and per request, answer first in the relay).
    #[test]
    fn admin_decide_needs_manage_by_itself() {
        let d = tempfile::tempdir().unwrap();
        let link = Arc::new(Link::default());
        let all_but_manage = vec![
            Level::Use,
            Level::RecordingRead,
            Level::Confirm,
            Level::ScreenView,
        ];
        let c = ctx(link.clone(), D1, all_but_manage, d.path());
        for m in ["relay.status", "relay.audit.tail"] {
            let e = super::super::admin::decide(&c, &request(m, json!({}))).unwrap_err();
            assert_eq!(e.code, codes::UNKNOWN_METHOD, "{m}");
        }
        let c = ctx(link, D1, vec![Level::Manage], d.path());
        let v = super::super::admin::decide(&c, &request("relay.status", json!({}))).unwrap();
        assert_eq!(v["relay"], "r_x");
    }

    #[test]
    fn credential_decide_refuses_when_login_help_is_off_by_itself() {
        let d = tempfile::tempdir().unwrap();
        let link = Arc::new(Link::default());
        link.answer("session.info_any", Ok(session("s_aaaaaaaa", Some(D1), "t")));
        let mut c = ctx(
            link.clone(),
            D1,
            vec![Level::CredentialProvide, Level::ScreenView],
            d.path(),
        );
        c.caps.allow_login_help = false;
        let req = request("assist.begin", json!({ "sessionId": "s_aaaaaaaa" }));
        let e = super::super::credential::decide(&c, &req).unwrap_err();
        assert_eq!(e.code, codes::UNKNOWN_METHOD);
        // Off: the daemon is not even asked about the session.
        assert_eq!(link.calls_of("session.info_any"), 0);
        // On: the session's origin is checked (another device's is no session).
        c.caps.allow_login_help = true;
        let other = ctx(
            link.clone(),
            D2,
            vec![Level::CredentialProvide, Level::ScreenView],
            d.path(),
        );
        let e = super::super::credential::decide(&other, &req).unwrap_err();
        assert_eq!(e.code, codes::SESSION_NOT_FOUND);
        assert_eq!(link.calls_of("session.info_any"), 1);
    }

    #[test]
    fn calls_are_audited_once_a_minute_a_kind_and_answers_always() {
        let d = tempfile::tempdir().unwrap();
        let c = ctx(Arc::new(Link::default()), D1, vec![], d.path());
        let lines = || {
            std::fs::read_to_string(c.audit.path())
                .unwrap_or_default()
                .lines()
                .count()
        };
        for n in 0..300 {
            let req = request(
                "recording.frame",
                json!({ "recordingId": format!("r_{n}") }),
            );
            audit_call(&c.audit, Channel::Recording, &c.peer, &req, &Ok(json!({})));
        }
        assert_eq!(lines(), 1);
        // Methods outside the list are one kind.
        for n in 0..50 {
            let req = request(&format!("x.{n}"), json!({}));
            audit_call(
                &c.audit,
                Channel::Recording,
                &c.peer,
                &req,
                &Err(unknown_method("x")),
            );
        }
        assert_eq!(lines(), 2);
        // Every answer a person gave is written.
        for _ in 0..3 {
            let req = request("confirm.respond", json!({ "confirmId": "c1" }));
            audit_call(&c.audit, Channel::Confirm, &c.peer, &req, &Ok(json!({})));
        }
        assert_eq!(lines(), 5);
    }

    /// A refused call is not counted into a kind that was written as `ok` (nor the other
    /// way): the outcome is part of the kind, and the count line says it.
    #[test]
    fn a_counted_call_keeps_its_outcome() {
        let d = tempfile::tempdir().unwrap();
        let mut c = ctx(Arc::new(Link::default()), D1, vec![], d.path());
        c.audit = Arc::new(Audit::with_window(
            d.path(),
            std::time::Duration::from_millis(100),
        ));
        let read = || -> Vec<Value> {
            std::fs::read_to_string(c.audit.path())
                .unwrap_or_default()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect()
        };
        let req = request("recording.model", json!({ "recordingId": "r_aaaaaaaa" }));
        audit_call(&c.audit, Channel::Recording, &c.peer, &req, &Ok(json!({})));
        for _ in 0..20 {
            audit_call(
                &c.audit,
                Channel::Recording,
                &c.peer,
                &req,
                &Err(no_session("s_aaaaaaaa")),
            );
        }
        audit_call(&c.audit, Channel::Recording, &c.peer, &req, &Ok(json!({})));
        let got = read();
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0]["outcome"], "ok");
        assert_eq!(got[1]["outcome"], codes::SESSION_NOT_FOUND);
        std::thread::sleep(std::time::Duration::from_millis(150));
        c.audit.event("stream.close", json!({}));
        let got = read();
        let count = |outcome: &str| {
            got.iter()
                .find(|l| l["event"] == "call.repeated" && l["outcome"] == outcome)
                .map(|l| l["count"].clone())
        };
        assert_eq!(count(codes::SESSION_NOT_FOUND), Some(json!(19)), "{got:?}");
        assert_eq!(count("ok"), Some(json!(1)), "{got:?}");
    }

    #[test]
    fn lookup_owner_tells_a_failure_from_another_devices_session() {
        let link = Link::default();
        let peer = Peer {
            via: pegboard_protocol::OriginVia::Relay,
            device: D1.into(),
            name: "x".into(),
            levels: vec![],
        };
        link.answer("session.info_any", Ok(session("s_aaaaaaaa", Some(D1), "t")));
        assert_eq!(lookup_owner(&link, &peer, "s_aaaaaaaa"), Some(true));
        link.answer("session.info_any", Ok(session("s_aaaaaaaa", Some(D2), "t")));
        assert_eq!(lookup_owner(&link, &peer, "s_aaaaaaaa"), Some(false));
        link.answer("session.info_any", Err(no_session("s_aaaaaaaa")));
        assert_eq!(lookup_owner(&link, &peer, "s_aaaaaaaa"), Some(false));
        link.answer(
            "session.info_any",
            Err(RpcError {
                code: codes::NOT_RUNNING.into(),
                message: "down".into(),
                data: None,
            }),
        );
        assert_eq!(lookup_owner(&link, &peer, "s_aaaaaaaa"), None);
    }
}
