//! What a remote client may ask of this machine's daemon (design K10, K11, 6.7): an
//! allow-list of methods, the caps on `session.create`, the origin stamped by the relay,
//! and each device seeing only its own remote sessions. Everything else answers exactly as
//! an unknown method does.

use super::audit::Audit;
use super::caps::{check_create, Caps};
use pegboard_core::paths::Paths;
use pegboard_protocol::{
    codes, OriginVia, Request, Response, RpcError, SessionCreateParams, SessionId, SessionInfo,
    SessionOrigin,
};
use pegboard_tunnel::log::Level;
use pegboard_tunnel::MemberId;
use serde_json::{json, Value};

/// The methods a remote client may use.
pub const ALLOWED: [&str; 11] = [
    "browser.status",
    "browser.start",
    "browser.stop",
    "profile.list",
    "session.create",
    "session.list",
    "session.info",
    "session.close",
    "command.exec",
    "files.list",
    "files.get",
];

/// The session methods: the session must be this device's.
const SESSION_METHODS: [&str; 5] = [
    "session.info",
    "session.close",
    "command.exec",
    "files.list",
    "files.get",
];

/// Who is asking: the device the end-to-end channel proved (or `ssh`), and its levels.
#[derive(Clone, Debug)]
pub struct Peer {
    pub via: OriginVia,
    /// The device's member ID, or `ssh`.
    pub device: String,
    pub name: String,
    pub levels: Vec<Level>,
}

impl Peer {
    pub fn relay(device: &MemberId, name: &str, levels: Vec<Level>) -> Peer {
        Peer {
            via: OriginVia::Relay,
            device: device.to_string(),
            name: name.to_owned(),
            levels,
        }
    }

    /// Whether `info` is a session this device made through this relay.
    pub fn owns(&self, info: &SessionInfo) -> bool {
        info.origin
            .as_ref()
            .is_some_and(|o| o.via == self.via && o.device == self.device)
    }
}

/// How the relay reaches this machine's daemon (a test puts a fake one behind it).
pub trait DaemonLink: Send + Sync {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError>;
    /// Starts the browser (and its daemon) unless it runs: true when this started it.
    fn browser_start(&self) -> Result<bool, RpcError>;
    /// Whether the browser is the Pegboard fork (stopping it quits the app).
    fn is_fork(&self) -> bool;
    /// `confirm.subscribe {origin: device}` on a connection of its own, its answer read: the
    /// daemon's notices of the sessions `device` made through the relay follow on it, one
    /// JSON line each, until it is dropped; the daemon counts it a responder for those only.
    fn confirm_subscribe(&self, _device: &str) -> Result<std::os::unix::net::UnixStream, RpcError> {
        Err(unknown_method("confirm.subscribe"))
    }
}

/// The daemon of this pegboard home: a new connection for every request (design K18).
pub struct LocalDaemon {
    pub paths: Paths,
}

impl DaemonLink for LocalDaemon {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        pegboard_core::api::Client::connect(&self.paths)?.call(method, params)
    }

    fn browser_start(&self) -> Result<bool, RpcError> {
        pegboard_core::launcher::browser_start(&self.paths)
    }

    fn is_fork(&self) -> bool {
        pegboard_core::settings::BrowserSettings::load(&self.paths)
            .is_ok_and(|s| s.kind == pegboard_core::settings::BrowserKind::Fork)
    }

    fn confirm_subscribe(&self, device: &str) -> Result<std::os::unix::net::UnixStream, RpcError> {
        use std::io::{Read, Write};
        let io = |e: std::io::Error| RpcError {
            code: codes::NOT_RUNNING.into(),
            message: format!("the daemon's confirmations cannot be read: {}", e.kind()),
            data: None,
        };
        let mut s = std::os::unix::net::UnixStream::connect(&self.paths.socket).map_err(io)?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .map_err(io)?;
        let mut req = serde_json::to_vec(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "confirm.subscribe",
            "params": { "origin": device },
        }))
        .expect("a request serialises");
        req.push(b'\n');
        s.write_all(&req).map_err(io)?;
        // The answer line, a byte at a time: the notices after it stay on the socket.
        let mut line = Vec::new();
        let mut b = [0u8; 1];
        while b[0] != b'\n' {
            if s.read(&mut b).map_err(io)? == 0 || line.len() > 64 * 1024 {
                return Err(io(std::io::ErrorKind::UnexpectedEof.into()));
            }
            line.push(b[0]);
        }
        let r: Response = serde_json::from_slice(&line)
            .map_err(|_| io(std::io::ErrorKind::InvalidData.into()))?;
        if let Some(e) = r.error {
            return Err(e);
        }
        s.set_read_timeout(None).map_err(io)?;
        Ok(s)
    }
}

/// The daemon's own answer to a method it does not know, to the letter.
pub fn unknown_method(method: &str) -> RpcError {
    RpcError {
        code: codes::UNKNOWN_METHOD.into(),
        message: format!("unknown method {method:?}"),
        data: None,
    }
}

/// The daemon's own answer for a session it does not have, to the letter.
fn no_session(id: &str) -> RpcError {
    RpcError {
        code: codes::SESSION_NOT_FOUND.into(),
        message: format!("no session {id}"),
        data: None,
    }
}

fn invalid(m: &str) -> RpcError {
    RpcError {
        code: codes::INVALID_PARAMS.into(),
        message: m.into(),
        data: None,
    }
}

fn reply(id: u64, r: Result<Value, RpcError>) -> Response {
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

/// Answers one request from a remote client. Blocking (the daemon calls are).
pub fn handle(
    link: &dyn DaemonLink,
    peer: &Peer,
    caps: &Caps,
    audit: &Audit,
    req: &Request,
) -> Response {
    let out = decide(link, peer, caps, req);
    let session = req
        .params
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut fields = json!({
        "via": peer.via, "device": peer.device, "deviceName": peer.name, "method": req.method,
        "outcome": match &out { Ok(_) => "ok".to_owned(), Err(e) => e.code.clone() },
    });
    if let Some(s) = session {
        fields["sessionId"] = s.into();
    }
    if req.method == "command.exec" {
        if let Some(a0) = req.params["argv"].get(0).and_then(Value::as_str) {
            fields["argv0"] = a0.chars().take(40).collect::<String>().into();
        }
    }
    if let (Ok(v), "session.create") = (&out, req.method.as_str()) {
        fields["sessionId"] = v["id"].clone();
        fields["profile"] = v["profile"].clone();
    }
    audit.event(
        if req.method == "session.create" {
            "session.create"
        } else {
            "call"
        },
        fields,
    );
    reply(req.id, out)
}

fn decide(
    link: &dyn DaemonLink,
    peer: &Peer,
    caps: &Caps,
    req: &Request,
) -> Result<Value, RpcError> {
    let m = req.method.as_str();
    if !ALLOWED.contains(&m) || !peer.levels.contains(&Level::Use) {
        return Err(unknown_method(m));
    }
    let p = &req.params;
    match m {
        "browser.status" => link.call(m, p.clone()),
        "browser.start" => link
            .browser_start()
            .map(|started| json!({ "started": started })),
        "browser.stop" => {
            if !peer.levels.contains(&Level::Manage) {
                return Err(super::caps::denied(
                    "manage",
                    "browser stop without manage on this relay",
                ));
            }
            if !caps.allow_quit {
                return Err(super::caps::denied("allow_quit", "stopping the browser"));
            }
            link.call(
                if link.is_fork() {
                    "browser.quit"
                } else {
                    "browser.stop"
                },
                json!({}),
            )
        }
        "profile.list" => {
            let mut v = link.call(m, json!({}))?;
            if let Some(a) = v.as_array_mut() {
                a.retain(|x| {
                    x["name"]
                        .as_str()
                        .is_some_and(|n| caps.profiles.iter().any(|c| c == n))
                });
            }
            Ok(v)
        }
        "session.list" => {
            let mut v = link.call(m, json!({}))?;
            if let Some(a) = v.as_array_mut() {
                a.retain(|x| {
                    serde_json::from_value::<SessionInfo>(x.clone()).is_ok_and(|s| peer.owns(&s))
                });
            }
            Ok(v)
        }
        "session.create" => {
            let asked: SessionCreateParams = serde_json::from_value(p.clone())
                .map_err(|e| invalid(&format!("invalid params: {e}")))?;
            let open: Vec<SessionInfo> =
                serde_json::from_value(link.call("session.list", json!({}))?).unwrap_or_default();
            let remote = open.iter().filter(|s| s.origin.is_some()).count();
            let mut checked = check_create(caps, &asked, remote)?;
            checked.origin = Some(SessionOrigin {
                via: peer.via,
                device: peer.device.clone(),
                device_name: peer.name.clone(),
            });
            link.call(m, serde_json::to_value(&checked).expect("params serialise"))
        }
        _ if SESSION_METHODS.contains(&m) => {
            let id = p
                .get("sessionId")
                .and_then(Value::as_str)
                .filter(|s| SessionId::parse(s).is_some())
                .ok_or_else(|| invalid("a session method needs its sessionId"))?;
            // Whose session it is: asked of the daemon without the token (a relay-only call).
            let info: SessionInfo = link
                .call("session.info_any", json!({ "sessionId": id }))
                .ok()
                .and_then(|v| serde_json::from_value(v).ok())
                .ok_or_else(|| no_session(id))?;
            if !peer.owns(&info) {
                return Err(no_session(id));
            }
            if m == "session.close" && p.get("keepTabs").and_then(Value::as_bool) == Some(true) {
                return Err(invalid("keepTabs is not offered remotely: the tabs would be left outside the relay's limits"));
            }
            link.call(m, p.clone())
        }
        _ => Err(unknown_method(m)),
    }
}
