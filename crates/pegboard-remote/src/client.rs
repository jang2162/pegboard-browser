//! One end-to-end stream from this device to a relay (design 6.6, 6.9): a WebSocket
//! through the server, Noise IK to the relay's key from the verified log, then core API
//! requests and answers sealed in records.

use crate::net::Ws;
use crate::server_api::ServerApi;
use futures_util::{SinkExt, StreamExt};
use pegboard_protocol::{codes, Request, Response, RpcError};
use pegboard_tunnel::channel::{self, AcceptPayload, Channel, OpenPayload, Session};
use pegboard_tunnel::frame::ClientFrame;
use pegboard_tunnel::log::{Head, State};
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

/// Whether a relay of version `theirs` can serve this client (design 6.9: the core API types
/// refuse unknown fields, so the major and minor versions must agree).
pub fn versions_agree(ours: &str, theirs: &str) -> bool {
    major_minor(ours) == major_minor(theirs)
}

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
            channel: Channel::Core,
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
        Ok(Stream {
            ws,
            session,
            accept,
            next_id: 1,
        })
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
