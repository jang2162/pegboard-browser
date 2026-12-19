//! One end-to-end stream from this device to a relay (phase 4 design, "터널", "클라이언트"): a WebSocket
//! through the server, Noise IK to the relay's key from the verified log, then core API
//! requests and answers sealed in records.

#[allow(unused_imports)]
use crate::error::RemoteError;
use crate::net::Ws;
use crate::server_api::ServerApi;
use futures_util::{SinkExt, StreamExt};
use pegboard_protocol::{codes, Request, Response, RpcError};
use pegboard_tunnel::channel::{self, AcceptPayload, Channel, OpenPayload, Session};
use pegboard_tunnel::frame::ClientFrame;
use pegboard_tunnel::log::{Head, SignedEntry, State};
use pegboard_tunnel::{Kind, MemberId};
use serde_json::Value;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

/// How long the handshake may take.
const HANDSHAKE: Duration = Duration::from_secs(20);

/// The time a call may take: the daemon's limit for the method and 15 s for the way.
pub fn call_limit(method: &str, params: &Value) -> Duration {
    let base = match method {
        "command.exec" => {
            let ms = params["timeoutMs"].as_u64().unwrap_or(60_000);
            Duration::from_millis(ms) + Duration::from_secs(15) + Duration::from_secs(60)
        }
        "session.create" => Duration::from_secs(180),
        "browser.start" => Duration::from_secs(60),
        "browser.stop" | "browser.quit" => Duration::from_secs(300),
        _ => Duration::from_secs(60),
    };
    base + Duration::from_secs(15)
}

fn rpc(code: &str, message: impl Into<String>) -> RpcError {
    RpcError {
        code: code.into(),
        message: message.into(),
        data: None,
    }
}

/// The error for a stream that broke during a call.
pub fn disconnected() -> RpcError {
    rpc(
        codes::RELAY_DISCONNECTED,
        "the connection to the relay broke before its answer: the command may still have run on the relay",
    )
}

/// `major.minor` of a version string (`0.1.0-dev` → `0.1`, `156.0.8078.129-pb.9` → `156.0`).
fn major_minor(v: &str) -> String {
    v.split(['.', '-']).take(2).collect::<Vec<_>>().join(".")
}

/// Whether a relay of version `theirs` can serve this client (phase 4 design, "클라이언트": the core API
/// types refuse unknown fields, so the major and minor versions must agree).
pub fn versions_agree(ours: &str, theirs: &str) -> bool {
    major_minor(ours) == major_minor(theirs)
}

/// The method, inside the end-to-end channel, that brings a relay log entries.
pub const LOG_METHOD: &str = "relay.log";
/// Entries per `relay.log` call (a relay takes up to 1000).
const LOG_CHUNK: usize = 500;

pub struct Stream {
    ws: Ws,
    session: Session,
    pub accept: AcceptPayload,
    next_id: u64,
}

fn close_reason(reason: &str) -> RpcError {
    match reason {
        "log_withheld" => rpc(codes::LOG_WITHHELD, "the relay knows a newer account log than the server gives: the server may be hiding a change"),
        "log_fork" => rpc(codes::LOG_FORK, "the relay and this device verified different account logs: the server forked it"),
        "relay_disconnected" | "relay_removed" => rpc(codes::RELAY_DISCONNECTED, format!("the relay went away ({reason})")),
        "relay_timeout" => rpc(codes::RELAY_OFFLINE, "the relay did not answer"),
        "busy" | "overflow" => rpc(codes::RELAY_REFUSED, format!("the relay is busy ({reason})")),
        _ => rpc(codes::RELAY_REFUSED, "the relay refused this device (no permission, or its checks failed)"),
    }
}

impl Stream {
    /// Opens a stream to `relay`, whose key comes from `verified` (never from the server).
    pub async fn open(
        api: &ServerApi,
        verified: &State,
        head: Head,
        relay: &MemberId,
        version: &str,
    ) -> Result<Stream, RpcError> {
        Self::open_with(api, verified, head, None, relay, version).await
    }

    /// [`Stream::open`]; with `entries` (this device's verified log), a relay behind this
    /// device's head is brought the entries it lacks, inside the end-to-end channel (the
    /// server may be keeping them from it).
    pub async fn open_with(
        api: &ServerApi,
        verified: &State,
        head: Head,
        entries: Option<&[SignedEntry]>,
        relay: &MemberId,
        version: &str,
    ) -> Result<Stream, RpcError> {
        Self::open_channel(api, verified, head, entries, relay, version, Channel::Core).await
    }

    /// [`Stream::open_with`] on `channel` (phase 5 design, "수준과 채널"): the relay judges the channel
    /// named inside the handshake by this device's levels in its verified log.
    pub async fn open_channel(
        api: &ServerApi,
        verified: &State,
        head: Head,
        entries: Option<&[SignedEntry]>,
        relay: &MemberId,
        version: &str,
        channel: Channel,
    ) -> Result<Stream, RpcError> {
        let member = verified
            .member(relay)
            .filter(|m| m.alive && m.kind == Kind::Relay)
            .ok_or_else(|| {
                rpc(
                    codes::RELAY_UNKNOWN,
                    format!("no relay {relay} in the account"),
                )
            })?;
        let x25519 = member.keys.x25519;
        let mut ws = api.tunnel_client(relay).await.map_err(RpcError::from)?;
        let open = OpenPayload {
            v: 1,
            channel,
            device: api.me.clone(),
            head,
            client: version.to_owned(),
        };
        let (init, m1) = channel::initiate(api.keys(), &x25519, &open);
        send(&mut ws, ClientFrame::Data(m1)).await?;
        let m2 = match tokio::time::timeout(HANDSHAKE, recv(&mut ws)).await {
            Err(_) => return Err(rpc(codes::RELAY_OFFLINE, "the relay did not answer")),
            Ok(Some(ClientFrame::Data(b))) => b,
            Ok(Some(ClientFrame::Close { reason })) => return Err(close_reason(&reason)),
            Ok(_) => return Err(rpc(codes::RELAY_REFUSED, "the relay closed the stream")),
        };
        let (session, accept) = init.finish(&m2).map_err(|_| {
            rpc(
                codes::RELAY_REFUSED,
                "the relay's end-to-end answer did not verify",
            )
        })?;
        if &accept.relay != relay {
            return Err(rpc(
                codes::RELAY_REFUSED,
                "the relay's answer names another relay",
            ));
        }
        if !versions_agree(version, &accept.version) {
            return Err(rpc(
                codes::RELAY_VERSION,
                format!(
                    "the relay runs pegboard {}, this is {version}; update one of them",
                    accept.version
                ),
            ));
        }
        let mut s = Stream {
            ws,
            session,
            accept,
            next_id: 1,
        };
        if let Some(entries) = entries {
            s.bring_log(head, entries).await?;
        }
        Ok(s)
    }

    /// Brings the relay the entries after its head, up to `head` (none when it is not
    /// behind).
    async fn bring_log(&mut self, head: Head, entries: &[SignedEntry]) -> Result<(), RpcError> {
        let theirs = self.accept.head;
        if theirs.seq >= head.seq {
            return Ok(());
        }
        let fork = || {
            rpc(
                codes::LOG_FORK,
                "the relay and this device verified different account logs: the server forked it",
            )
        };
        if entries.get(theirs.seq as usize).map(|e| e.hash()) != Some(theirs.hash)
            || entries.get(head.seq as usize).map(|e| e.hash()) != Some(head.hash)
        {
            return Err(fork());
        }
        let missing = &entries[theirs.seq as usize + 1..=head.seq as usize];
        for chunk in missing.chunks(LOG_CHUNK) {
            self.call(LOG_METHOD, serde_json::json!({ "entries": chunk }))
                .await?;
        }
        Ok(())
    }

    /// One core API call over the stream.
    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let limit = call_limit(method, &params);
        let id = self.next_id;
        self.next_id += 1;
        let req = Request {
            jsonrpc: "2.0".into(),
            id,
            method: method.into(),
            params,
        };
        let line =
            serde_json::to_vec(&req).map_err(|e| rpc(codes::INVALID_PARAMS, e.to_string()))?;
        let records = self
            .session
            .seal(&line)
            .map_err(|_| rpc(codes::INVALID_PARAMS, "the request is over 16 MiB"))?;
        for r in records {
            send(&mut self.ws, ClientFrame::Data(r))
                .await
                .map_err(|_| disconnected())?;
        }
        let answer = tokio::time::timeout(limit, async {
            loop {
                match recv(&mut self.ws).await {
                    Some(ClientFrame::Data(b)) => match self.session.open(&b) {
                        Ok(Some(msg)) => return Ok(msg),
                        Ok(None) => continue,
                        Err(_) => return Err(disconnected()),
                    },
                    Some(ClientFrame::Ping) => {
                        let _ = send(&mut self.ws, ClientFrame::Pong).await;
                    }
                    Some(ClientFrame::Pong) => {}
                    Some(ClientFrame::Close { reason })
                        if reason == "log_withheld" || reason == "log_fork" =>
                    {
                        return Err(close_reason(&reason))
                    }
                    Some(ClientFrame::Close { .. }) | None => return Err(disconnected()),
                }
            }
        })
        .await
        .map_err(|_| disconnected())??;
        let resp: Response = serde_json::from_slice(&answer).map_err(|_| disconnected())?;
        if resp.id != id {
            return Err(disconnected());
        }
        match (resp.result, resp.error) {
            (_, Some(e)) => Err(e),
            (Some(v), None) => Ok(v),
            (None, None) => Ok(Value::Null),
        }
    }

    /// The channel this stream was opened on.
    pub fn channel(&self) -> Channel {
        self.session.channel()
    }

    /// Sends a request without waiting for its answer (a channel whose relay also sends
    /// notices: read them with [`Stream::next_message`]). Its id.
    pub async fn send_request(&mut self, method: &str, params: Value) -> Result<u64, RpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let req = Request {
            jsonrpc: "2.0".into(),
            id,
            method: method.into(),
            params,
        };
        let line =
            serde_json::to_vec(&req).map_err(|e| rpc(codes::INVALID_PARAMS, e.to_string()))?;
        let records = self
            .session
            .seal(&line)
            .map_err(|_| rpc(codes::INVALID_PARAMS, "the request is over 16 MiB"))?;
        for r in records {
            send(&mut self.ws, ClientFrame::Data(r))
                .await
                .map_err(|_| disconnected())?;
        }
        Ok(id)
    }

    /// Sends flow-control credit (only on the `screen` channel).
    pub async fn send_credit(&mut self, n: u32) -> Result<(), RpcError> {
        let r = self
            .session
            .seal_credit(n)
            .map_err(|_| rpc(codes::INVALID_PARAMS, "no flow control on this channel"))?;
        send(&mut self.ws, ClientFrame::Data(r)).await
    }

    /// The next whole message from the relay (an answer or a notice), as JSON. Cancel-safe
    /// between records. A closed stream is `relay_disconnected` (or its reason's error).
    pub async fn next_message(&mut self) -> Result<Value, RpcError> {
        loop {
            match recv(&mut self.ws).await {
                Some(ClientFrame::Data(b)) => match self.session.open(&b) {
                    Ok(Some(msg)) => {
                        return serde_json::from_slice(&msg).map_err(|_| disconnected())
                    }
                    Ok(None) => continue,
                    Err(_) => return Err(disconnected()),
                },
                Some(ClientFrame::Ping) => {
                    let _ = send(&mut self.ws, ClientFrame::Pong).await;
                }
                Some(ClientFrame::Pong) => {}
                Some(ClientFrame::Close { reason })
                    if reason == "log_withheld" || reason == "log_fork" =>
                {
                    return Err(close_reason(&reason))
                }
                Some(ClientFrame::Close { .. }) | None => return Err(disconnected()),
            }
        }
    }

    pub async fn close(mut self) {
        let _ = send(
            &mut self.ws,
            ClientFrame::Close {
                reason: "client_closed".into(),
            },
        )
        .await;
        let _ = self.ws.close(None).await;
    }
}

async fn send(ws: &mut Ws, f: ClientFrame) -> Result<(), RpcError> {
    ws.send(Message::Binary(f.encode().into()))
        .await
        .map_err(|_| disconnected())
}

async fn recv(ws: &mut Ws) -> Option<ClientFrame> {
    loop {
        match ws.next().await? {
            Ok(Message::Binary(b)) => return ClientFrame::decode(&b).ok(),
            Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => continue,
            _ => return None,
        }
    }
}

// ---- the blocking face the CLI and MCP use ----

/// Where a command goes (phase 4 design, "클라이언트").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Local,
    /// A relay by name or `r_…` ID, as written (resolved from the verified log).
    Relay(String),
    /// `ssh://[user@]host[:port]`.
    Ssh(String),
}

/// Reads a `--browser` value. An empty value is `local`.
pub fn parse_browser(s: &str) -> Result<Target, String> {
    let s = s.trim();
    if s.is_empty() || s == "local" {
        return Ok(Target::Local);
    }
    if s.starts_with("ssh://") {
        return Ok(Target::Ssh(s.to_owned()));
    }
    if s.contains("://") {
        return Err(format!(
            "{s:?} is not a browser: local, a relay's name or r_… ID, or ssh://[user@]host[:port]"
        ));
    }
    if pegboard_tunnel::log::check_name(s).is_err() && MemberId::parse(s).is_none() {
        return Err(format!("{s:?} is not a relay name"));
    }
    Ok(Target::Relay(s.to_owned()))
}

/// A session handle: `<id>.<token>` and, for a remote session, `@r_…` or `@ssh-xxxxxxxx`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handle {
    pub id: pegboard_protocol::SessionId,
    pub token: String,
    /// `None` for a local session; else the part after `@`.
    pub at: Option<String>,
}

pub fn parse_handle(s: &str) -> Result<Handle, String> {
    let bad = || {
        "a session handle is <id>.<token>[@<relay>] (the first line printed by `pegboard session create`)".to_owned()
    };
    let (base, at) = match s.split_once('@') {
        Some((b, a)) => (b, Some(a)),
        None => (s, None),
    };
    let (id, token) = base.split_once('.').ok_or_else(bad)?;
    let id = pegboard_protocol::SessionId::parse(id).ok_or_else(bad)?;
    if token.is_empty() || token.contains(['.', '@']) {
        return Err(bad());
    }
    let at = match at {
        None => None,
        Some(a) if MemberId::parse(a).is_some_and(|m| m.kind() == Kind::Relay) => {
            Some(a.to_owned())
        }
        Some(a)
            if a.len() == 12
                && a.starts_with("ssh-")
                && a[4..]
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) =>
        {
            Some(a.to_owned())
        }
        Some(_) => return Err(bad()),
    };
    Ok(Handle {
        id,
        token: token.to_owned(),
        at,
    })
}

impl Handle {
    pub fn text(&self) -> String {
        match &self.at {
            Some(a) => format!("{}.{}@{a}", self.id.0, self.token),
            None => format!("{}.{}", self.id.0, self.token),
        }
    }
}

/// The core API, wherever it is: the CLI and the MCP server hold one per browser.
pub trait CoreLink: Send {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError>;
    /// What a session handle of this browser ends with (`@r_…`), none for local.
    fn suffix(&self) -> Option<String>;
}

/// A relay's core API from this device: each call goes over an end-to-end stream (a new one
/// per call, or one kept while it is used when `keep`).
pub struct RemoteCore {
    rt: Option<tokio::runtime::Runtime>,
    home: std::path::PathBuf,
    api: ServerApi,
    st: crate::state::RemoteState,
    verified: State,
    pub relay: MemberId,
    pub relay_name: String,
    stream: Option<(Stream, std::time::Instant)>,
    keep: bool,
}

impl Drop for RemoteCore {
    fn drop(&mut self) {
        // A runtime may not be dropped inside another's async context: off to a thread.
        if let Some(rt) = self.rt.take() {
            std::thread::spawn(move || drop(rt));
        }
    }
}

/// How long the MCP server keeps an idle stream.
pub const KEEP_IDLE: Duration = Duration::from_secs(600);

impl RemoteCore {
    /// Verifies the account log (telling what changed through `tell`) and finds the relay
    /// `spec` (a name or `r_…` ID) in it.
    pub fn connect(
        home: &std::path::Path,
        store: &dyn crate::keystore::KeyStore,
        spec: &str,
        keep: bool,
        tell: &mut dyn FnMut(&[String]),
    ) -> Result<RemoteCore, RpcError> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| rpc(codes::INTERNAL, e.to_string()))?;
        let mut st = crate::state::require(home, Kind::Device).map_err(RpcError::from)?;
        let api = crate::account::api_for(home, store, &st).map_err(RpcError::from)?;
        let (verified, notices) = rt
            .block_on(crate::account::sync_log(home, &api, &mut st))
            .map_err(RpcError::from)?;
        tell(&notices);
        let relay = resolve_relay(&verified, spec)?;
        let relay_name = verified
            .member(&relay)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        Ok(RemoteCore {
            rt: Some(rt),
            home: home.to_owned(),
            api,
            st,
            verified,
            relay,
            relay_name,
            stream: None,
            keep,
        })
    }

    pub fn verified(&self) -> &State {
        &self.verified
    }

    fn rt(&self) -> &tokio::runtime::Runtime {
        self.rt.as_ref().expect("a runtime until dropped")
    }
}

/// What the CLI, the MCP server and the daemon's account role do before each new stream:
/// the log again (access taken away since is seen), then the stream on `channel`, bringing a
/// relay kept behind the entries it lacks (`log_withheld`, phase 5 design, item 3a-1). The verified
/// log.
pub async fn open_after_sync(
    home: &std::path::Path,
    api: &ServerApi,
    st: &mut crate::state::RemoteState,
    relay: &MemberId,
    channel: Channel,
) -> Result<(Stream, State), RpcError> {
    let (verified, _, entries) = crate::account::sync_log_entries(home, api, st)
        .await
        .map_err(RpcError::from)?;
    let s = Stream::open_channel(
        api,
        &verified,
        st.head,
        Some(&entries),
        relay,
        pegboard_core::version(),
        channel,
    )
    .await?;
    Ok((s, verified))
}

/// A relay by name (case-insensitive) or ID, from the verified log only (never the
/// server's presence).
pub fn resolve_relay(verified: &State, spec: &str) -> Result<MemberId, RpcError> {
    let id = match MemberId::parse(spec) {
        Some(id) => Some(id),
        None => verified.by_name(spec).map(|m| m.id.clone()),
    };
    match id.and_then(|id| {
        verified
            .member(&id)
            .filter(|m| m.alive && m.kind == Kind::Relay)
            .map(|m| m.id.clone())
    }) {
        Some(id) => Ok(id),
        None => Err(rpc(
            codes::RELAY_UNKNOWN,
            format!("no relay {spec:?} in the account (pegboard browser list)"),
        )),
    }
}

impl CoreLink for RemoteCore {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let fresh = |s: &Option<(Stream, std::time::Instant)>| {
            s.as_ref().is_some_and(|(_, at)| at.elapsed() < KEEP_IDLE)
        };
        if !fresh(&self.stream) {
            if let Some((old, _)) = self.stream.take() {
                self.rt().block_on(old.close());
            }
            // `self.relay` stays the ID resolved at connect: a relay given the same name
            // later is not this one (Stream::open refuses a relay no longer in the log).
            let rt = self.rt.as_ref().expect("a runtime until dropped");
            let (s, verified) = rt.block_on(open_after_sync(
                &self.home,
                &self.api,
                &mut self.st,
                &self.relay,
                Channel::Core,
            ))?;
            self.verified = verified;
            self.stream = Some((s, std::time::Instant::now()));
        }
        let (mut s, _) = self.stream.take().expect("opened above");
        let r = self.rt().block_on(s.call(method, params));
        let broken = matches!(&r, Err(e) if e.code == codes::RELAY_DISCONNECTED);
        if self.keep && !broken {
            self.stream = Some((s, std::time::Instant::now()));
        } else if !broken {
            self.rt().block_on(s.close());
        }
        r
    }

    fn suffix(&self) -> Option<String> {
        Some(self.relay.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_forms_parse_and_local_handles_are_unchanged() {
        let tok = "abcdefghijklmnopqrstuvwxyz";
        let local = parse_handle(&format!("s_abcdefgh.{tok}")).unwrap();
        assert_eq!(local.at, None);
        assert_eq!(local.text(), format!("s_abcdefgh.{tok}"));
        let r = MemberId::of(Kind::Relay, &[1; 32]);
        let remote = parse_handle(&format!("s_abcdefgh.{tok}@{r}")).unwrap();
        assert_eq!(remote.at.as_deref(), Some(r.as_str()));
        assert_eq!(remote.text(), format!("s_abcdefgh.{tok}@{r}"));
        let ssh = parse_handle(&format!("s_abcdefgh.{tok}@ssh-0123abcd")).unwrap();
        assert_eq!(ssh.at.as_deref(), Some("ssh-0123abcd"));
        let d = MemberId::of(Kind::Device, &[1; 32]);
        for bad in [
            "s_abcdefgh".to_string(),
            format!("s_abcdefgh.{tok}@"),
            format!("s_abcdefgh.{tok}@{d}"),
            format!("s_abcdefgh.{tok}@office-mac"),
            format!("s_abcdefgh.{tok}@ssh-0123ABCD"),
            format!("s_abcdefgh.{tok}@ssh-0123"),
            format!("../x.{tok}"),
            "s_abcdefgh.".into(),
            format!("s_abcdefgh.{tok}@{r}@{r}"),
        ] {
            assert!(parse_handle(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn browser_values() {
        assert_eq!(parse_browser("").unwrap(), Target::Local);
        assert_eq!(parse_browser("local").unwrap(), Target::Local);
        assert_eq!(
            parse_browser("office-mac").unwrap(),
            Target::Relay("office-mac".into())
        );
        assert_eq!(
            parse_browser("ssh://u@h:2222").unwrap(),
            Target::Ssh("ssh://u@h:2222".into())
        );
        for bad in ["https://x", "a,b", "a@b", "x\u{202e}"] {
            assert!(parse_browser(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn relay_version_mismatch_is_reported() {
        assert!(versions_agree("0.1.0-dev", "0.1.3"));
        assert!(versions_agree(
            "156.0.8078.129-pb.9",
            "156.0.8078.130-pb.10"
        ));
        assert!(!versions_agree("156.0.8078.129-pb.9", "157.0.1.1-pb.1"));
        assert!(!versions_agree("0.1.0-dev", "0.2.0-dev"));
        assert!(!versions_agree("0.1.0-dev", "156.0.8078.129-pb.9"));
    }
}
