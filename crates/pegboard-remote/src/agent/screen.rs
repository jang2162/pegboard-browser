//! The account role's `screen` streams for the Pegboard page's live remote screen (phase 5
//! design 6.6, S14; task 10b). The page's rules (credit, what is handed out, control only
//! after a person's input) are `pegboard_core::ui::live`'s; here a stream is opened, its
//! `screen.open` answered, and then carried: the relay's notices to the page, the page's
//! credit and requests to the relay, until either side ends it.
//!
//! A `screen` stream counts against this device's two (`MAX_SCREEN`, design 3a-32) while it
//! is open. Its answers and notices are read with `Stream::next_message` (the relay sends
//! notices between answers on this channel, 10a's report).

use super::{AccountAgent, AgentStream};
use pegboard_core::ui::live::{ScreenLink, ScreenSend};
use pegboard_protocol::{codes, RpcError};
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::MemberId;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// How long `screen.open` may take to be answered.
const OPEN_LIMIT: Duration = Duration::from_secs(15);
/// Notices waiting for the page's side (frames are kept there, the latest only).
const NOTICES: usize = 8;

fn error_of(v: &Value) -> Option<RpcError> {
    v.get("error").filter(|e| !e.is_null()).map(|e| {
        serde_json::from_value::<RpcError>(e.clone()).unwrap_or_else(|_| RpcError {
            code: codes::INTERNAL.into(),
            message: "the relay's error is malformed".into(),
            data: None,
        })
    })
}

/// The answer `v` (to a request of ours): its result or its error.
fn answer_of(v: &Value) -> Result<Value, RpcError> {
    match error_of(v) {
        Some(e) => Err(e),
        None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
    }
}

impl AccountAgent {
    /// A `screen` stream to `relay` showing `session_id` (and `target_id` when given), its
    /// `screen.open` answered.
    pub(super) async fn open_screen(
        &self,
        relay: &MemberId,
        session_id: &str,
        target_id: Option<&str>,
    ) -> Result<ScreenLink, RpcError> {
        let mut s = self.open(relay, Channel::Screen).await?;
        let mut params = json!({ "sessionId": session_id });
        if let Some(t) = target_id {
            params["targetId"] = json!(t);
        }
        let opened = async {
            let id = s.send_request("screen.open", params).await?;
            loop {
                let v = s.next_message().await?;
                // Frames need credit, which comes after: nothing else comes first.
                if v.get("method").is_none() && v.get("id").and_then(Value::as_u64) == Some(id) {
                    return answer_of(&v);
                }
            }
        };
        match tokio::time::timeout(OPEN_LIMIT, opened).await {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                s.close().await;
                return Err(e);
            }
            Err(_) => {
                s.close().await;
                return Err(RpcError {
                    code: codes::RELAY_OFFLINE.into(),
                    message: "the relay did not open the screen".into(),
                    data: None,
                });
            }
        }
        let (notices, notices_rx) = mpsc::channel(NOTICES);
        let (send, send_rx) = mpsc::unbounded_channel();
        tokio::spawn(carry(s, notices, send_rx));
        Ok(ScreenLink {
            notices: notices_rx,
            send,
        })
    }
}

/// Carries an open `screen` stream until the relay ends it or the page's side lets it go
/// (its sender dropped); then closes it (the relay turns off any control it turned on).
async fn carry(
    mut s: AgentStream,
    notices: mpsc::Sender<(String, Value)>,
    mut from_page: mpsc::UnboundedReceiver<ScreenSend>,
) {
    let mut replies: HashMap<u64, oneshot::Sender<Result<Value, RpcError>>> = HashMap::new();
    loop {
        tokio::select! {
            m = s.next_message() => {
                let Ok(v) = m else { break };
                if let Some(method) = v.get("method").and_then(Value::as_str) {
                    let params = v.get("params").cloned().unwrap_or(Value::Null);
                    if notices.send((method.to_owned(), params)).await.is_err() {
                        break;
                    }
                } else if let Some(id) = v.get("id").and_then(Value::as_u64) {
                    if let Some(r) = replies.remove(&id) {
                        let _ = r.send(answer_of(&v));
                    }
                }
            }
            c = from_page.recv() => match c {
                None => break,
                Some(ScreenSend::Credit(n)) => {
                    if s.send_credit(n).await.is_err() {
                        break;
                    }
                }
                Some(ScreenSend::Call { method, params, reply }) => {
                    match s.send_request(method, params).await {
                        Ok(id) => {
                            replies.insert(id, reply);
                        }
                        Err(e) => {
                            let _ = reply.send(Err(e));
                            break;
                        }
                    }
                }
            },
        }
    }
    for (_, r) in replies.drain() {
        let _ = r.send(Err(crate::client::disconnected()));
    }
    s.close().await;
}
