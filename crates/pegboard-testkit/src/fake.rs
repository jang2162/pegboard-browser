//! A daemon for the tests: it keeps sessions in memory, answers like the real one for the
//! methods a relay passes, and remembers every request.

use async_trait::async_trait;
use pegboard_core::api::{serve_with, Handler, ServeOptions};
use pegboard_core::confirm::{confirm_method, ConfirmBroker, ConfirmScope, ConfirmSubscription};
use pegboard_core::paths::Paths;
use pegboard_protocol::{codes, Request, Response, RpcError};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A daemon that keeps sessions in memory and remembers every request.
pub struct Fake {
    /// When set, command.exec waits this long first.
    pub exec_delay: Mutex<Option<Duration>>,
    pub seen: Mutex<Vec<(String, Value)>>,
    pub sessions: Mutex<HashMap<String, Value>>,
    /// Recordings (`recording.list` summaries), one per session created and those added.
    pub recordings: Mutex<Vec<Value>>,
    /// A real confirmation broker: `confirm.subscribe`, `confirm.list`, `confirm.respond`.
    pub confirm: Arc<ConfirmBroker>,
    /// When set, `confirm.subscribe` is refused (`limit_exceeded`), as a daemon whose places
    /// are taken.
    pub refuse_confirm_subscribe: Mutex<bool>,
}

impl Default for Fake {
    fn default() -> Self {
        Fake {
            exec_delay: Mutex::new(None),
            seen: Mutex::new(Vec::new()),
            sessions: Mutex::new(HashMap::new()),
            recordings: Mutex::new(Vec::new()),
            confirm: ConfirmBroker::new(Duration::from_secs(60)),
            refuse_confirm_subscribe: Mutex::new(false),
        }
    }
}

/// A recording summary as `recording.list` gives it.
pub fn recording_summary(recording_id: &str, session_id: &str) -> Value {
    json!({
        "recordingId": recording_id, "sessionId": session_id, "sessionName": "x",
        "profile": "default", "startedAt": "2026-12-04T00:00:00Z", "endedAt": null,
        "running": false, "keep": false, "screen": "recorded", "screenBytes": 100,
        "totalBytes": 1000, "commands": 1, "failed": 0, "denied": 0, "human": 0,
    })
}

fn err(code: &str, m: String) -> Response {
    Response {
        jsonrpc: "2.0".into(),
        id: 0,
        result: None,
        error: Some(RpcError {
            code: code.into(),
            message: m,
            data: None,
        }),
    }
}

#[async_trait]
impl Handler for Fake {
    async fn handle(&self, req: Request) -> Response {
        self.seen
            .lock()
            .unwrap()
            .push((req.method.clone(), req.params.clone()));
        let p = &req.params;
        let sid = p["sessionId"].as_str().unwrap_or("").to_owned();
        let ok = |v: Value| Response {
            jsonrpc: "2.0".into(),
            id: req.id,
            result: Some(v),
            error: None,
        };
        if req.method == "command.exec" {
            let delay = *self.exec_delay.lock().unwrap();
            if let Some(d) = delay {
                tokio::time::sleep(d).await;
            }
        }
        let mut r = match req.method.as_str() {
            "browser.status" => ok(
                json!({ "running": true, "pid": 1, "chromeVersion": "156", "sessions": 0, "stopping": false, "hosted": false, "version": pegboard_core::version() }),
            ),
            "browser.stop" | "browser.quit" => ok(json!({})),
            "profile.list" => ok(
                json!([{ "name": "default", "kind": "default", "sessions": [] }, { "name": "work", "kind": "named", "sessions": [] }]),
            ),
            "session.create" => {
                let n = self.sessions.lock().unwrap().len();
                let id = format!("s_{:08}", n + 10_000_000)
                    .replace('1', "b")
                    .replace('0', "a");
                let id = format!("s_{}", &id[2..]);
                let mut info = json!({
                    "id": id, "name": p["name"].as_str().unwrap_or(""), "profile": p["profile"].as_str().unwrap_or("default"),
                    "tabGroupId": 1, "targets": [], "state": "active", "recordingId": format!("r_{}", &id[2..]),
                    "createdAt": "2026-12-04T00:00:00Z", "lastActivityAt": "2026-12-04T00:00:00Z",
                    "policy": p["policy"], "allowedForSession": [],
                });
                if !p["origin"].is_null() {
                    info["origin"] = p["origin"].clone();
                }
                let mut stored = info.clone();
                stored["token"] = json!(format!("tok{}", n));
                self.recordings
                    .lock()
                    .unwrap()
                    .push(recording_summary(&format!("r_{}", &id[2..]), &id));
                self.sessions
                    .lock()
                    .unwrap()
                    .insert(id.clone(), stored.clone());
                ok(stored)
            }
            "session.list" => ok(Value::Array(
                self.sessions
                    .lock()
                    .unwrap()
                    .values()
                    .map(|v| {
                        let mut v = v.clone();
                        v.as_object_mut().unwrap().remove("token");
                        v
                    })
                    .collect(),
            )),
            "session.info_any" => match self.sessions.lock().unwrap().get(&sid) {
                Some(v) => {
                    let mut v = v.clone();
                    v.as_object_mut().unwrap().remove("token");
                    ok(v)
                }
                None => err(codes::SESSION_NOT_FOUND, format!("no session {sid}")),
            },
            "session.info" | "session.close" | "command.exec" | "files.list" | "files.get" => {
                let s = self.sessions.lock().unwrap().get(&sid).cloned();
                match s {
                    Some(v) if v["token"] == p["token"] => match req.method.as_str() {
                        "command.exec" => {
                            ok(json!({ "exitCode": 0, "output": { "data": "ran" }, "stderr": "" }))
                        }
                        "files.get" => {
                            ok(json!({ "name": "shot.png", "bytes": 4, "data": "UE5HIQ==" }))
                        }
                        "files.list" => ok(json!([])),
                        "session.close" => {
                            self.sessions.lock().unwrap().remove(&sid);
                            let mut v = v.clone();
                            v.as_object_mut().unwrap().remove("token");
                            v["state"] = json!("closed");
                            ok(v)
                        }
                        _ => {
                            let mut v = v.clone();
                            v.as_object_mut().unwrap().remove("token");
                            ok(v)
                        }
                    },
                    _ => err(codes::SESSION_NOT_FOUND, format!("no session {sid}")),
                }
            }
            "recording.list" => {
                let list = self.recordings.lock().unwrap().clone();
                let total: u64 = list.iter().filter_map(|r| r["totalBytes"].as_u64()).sum();
                ok(json!({ "recordings": list, "totalBytes": total, "keptBytes": 0 }))
            }
            "recording.model" | "recording.frame" | "recording.get" | "recording.keep"
            | "recording.delete" => {
                let id = p["recordingId"].as_str().unwrap_or("");
                let known = self
                    .recordings
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|r| r["recordingId"] == id);
                match (known, req.method.as_str()) {
                    (false, "recording.frame") => {
                        err(codes::FILE_NOT_FOUND, "no such frame".into())
                    }
                    (false, _) => err(codes::RECORDING_NOT_FOUND, "no such recording".into()),
                    (true, "recording.frame") => {
                        ok(json!({ "name": p["name"], "bytes": 4, "data": "UE5HIQ==" }))
                    }
                    (true, "recording.model") => {
                        ok(json!({ "recordingId": id, "actions": [], "frames": [] }))
                    }
                    (true, _) => ok(json!({})),
                }
            }
            "confirm.list" | "confirm.respond" => {
                match confirm_method(&self.confirm, &req.method, p).unwrap() {
                    Ok(v) => ok(v),
                    Err(e) => Response {
                        jsonrpc: "2.0".into(),
                        id: 0,
                        result: None,
                        error: Some(e),
                    },
                }
            }
            other => err(codes::UNKNOWN_METHOD, format!("unknown method {other:?}")),
        };
        r.id = req.id;
        r
    }

    fn confirm_subscription(&self, scope: ConfirmScope) -> Result<ConfirmSubscription, RpcError> {
        let params = match &scope {
            ConfirmScope::All => json!({}),
            ConfirmScope::Origin(d) => json!({ "origin": d }),
        };
        self.seen
            .lock()
            .unwrap()
            .push(("confirm.subscribe".into(), params));
        if *self.refuse_confirm_subscribe.lock().unwrap() {
            return Err(RpcError {
                code: codes::LIMIT_EXCEEDED.into(),
                message: "no place".into(),
                data: None,
            });
        }
        self.confirm.subscribe_to(scope)
    }
}

impl Fake {
    pub fn methods(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect()
    }
    pub fn clear(&self) {
        self.seen.lock().unwrap().clear();
    }
}

/// Serves a `Fake` on `paths`' socket; returns once the socket is there.
pub async fn serve(paths: &Paths) -> (Arc<Fake>, tokio::task::JoinHandle<()>) {
    let fake = Arc::new(Fake::default());
    // Like the daemon: a session's relay origin, for the broker's scoped subscribers.
    let weak = Arc::downgrade(&fake);
    fake.confirm
        .set_origin_lookup(Arc::new(move |id: &pegboard_protocol::SessionId| {
            let fake = weak.upgrade()?;
            let sessions = fake.sessions.lock().unwrap();
            let o = &sessions.get(&id.0)?["origin"];
            (o["via"] == "relay")
                .then(|| o["device"].as_str().map(str::to_owned))
                .flatten()
        }));
    let _ = std::fs::create_dir_all(&paths.home);
    let daemon = {
        let (paths, fake) = (paths.clone(), fake.clone());
        tokio::spawn(async move {
            let _ = serve_with(&paths, fake, ServeOptions::default()).await;
        })
    };
    for _ in 0..200 {
        if paths.socket.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    (fake, daemon)
}
