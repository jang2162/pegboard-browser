//! The built-in Pegboard page's channel (`chrome://pegboard`, Pegboard fork only).
//!
//! The page asks the browser, the browser asks the daemon over the control connection's
//! `Pegboard` domain: the event `Pegboard.uiRequest {requestId, method, params}` (only the
//! domain's owner, the daemon, gets it), answered once with `Pegboard.uiRespond`. The daemon
//! checks the method against its own list (`methods::METHODS`, the browser checks the same
//! list first), runs at most `MAX_RUNNING` at once and keeps to the size limits. It tells
//! open pages what to read again with `Pegboard.uiNotify {topics}` (no content).
//!
//! None of these methods is a method of the core API socket: they are answered here, by
//! the daemon's own functions (`UiBackend`), never through the socket's dispatch.

pub mod connect;
pub mod history;
pub mod last;
pub mod live;
pub mod methods;
pub mod policy;
pub mod remote;
pub mod remote_model;
pub mod settings;
pub mod usage;

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};
use std::time::Duration;

use async_trait::async_trait;
use pegboard_protocol::{codes, ConfirmBy, ConfirmRespondParams, RpcError};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, Semaphore};
use tokio::task::JoinHandle;

use crate::cdp::{CdpConn, CdpEvent};
use crate::confirm::ConfirmBroker;
use crate::link::BrowserLink;
use crate::paths::Paths;

pub const UI_REQUEST: &str = "Pegboard.uiRequest";
pub const UI_RESPOND: &str = "Pegboard.uiRespond";
pub const UI_NOTIFY: &str = "Pegboard.uiNotify";

/// Largest `params` of a request (a JSON object as text).
pub const MAX_PARAMS_BYTES: usize = 64 * 1024;
/// Largest `result` of an answer (JSON as text).
pub const MAX_RESULT_BYTES: usize = 32 * 1024 * 1024;
/// Largest `data` of an answer (a recording frame).
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// Requests answered at once; more wait.
pub const MAX_RUNNING: usize = 8;
/// Requests running or waiting; more are answered `busy` at once (the browser keeps at
/// most 64 waiting itself).
pub const MAX_QUEUED: usize = 64;
/// Changes within this long go out as one `uiNotify`.
pub const NOTIFY_BATCH: Duration = Duration::from_millis(250);

/// Why a request failed: a code the page turns into words (`bad_params`, `not_found`,
/// `recording_running`, `conflict`, `too_large`, `busy`, `internal`) and a short English message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiError {
    pub code: &'static str,
    pub message: String,
}

impl UiError {
    pub fn new(code: &'static str, message: impl Into<String>) -> UiError {
        UiError {
            code,
            message: message.into(),
        }
    }

    pub fn bad_params(message: impl Into<String>) -> UiError {
        UiError::new("bad_params", message)
    }

    pub fn not_found(message: impl Into<String>) -> UiError {
        UiError::new("not_found", message)
    }

    pub fn internal(message: impl Into<String>) -> UiError {
        UiError::new("internal", message)
    }

    /// The same failure of a core function.
    pub fn from_rpc(e: RpcError) -> UiError {
        let code = match e.code.as_str() {
            codes::INVALID_PARAMS => "bad_params",
            codes::RECORDING_NOT_FOUND | codes::SESSION_NOT_FOUND | codes::CONFIRM_NOT_FOUND => {
                "not_found"
            }
            codes::RECORDING_RUNNING => "recording_running",
            _ => "internal",
        };
        UiError::new(code, e.message)
    }
}

/// An answer: JSON, or the bytes of a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum UiAnswer {
    Json(Value),
    Bytes(Vec<u8>),
}

/// What answers the page's methods (the daemon). Only methods of `methods::METHODS` are
/// ever passed, with `params` a JSON object.
#[async_trait]
pub trait UiBackend: Send + Sync {
    async fn call(&self, method: &str, params: Value) -> Result<UiAnswer, UiError>;
}

/// A request of the page, as the browser sends it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    request_id: i64,
    method: String,
    params: String,
}

/// The request a `Pegboard.uiRequest` of the control connection's own session carries:
/// `Some(Err(id))` for one whose fields are wrong (answered `bad_params`), `None` for any
/// other event (another session's, another method, no request id).
fn ui_request(e: &CdpEvent) -> Option<Result<Request, i64>> {
    if e.method != UI_REQUEST || e.session_id.is_some() {
        return None;
    }
    let id = e.params.get("requestId")?.as_i64()?;
    Some(serde_json::from_value::<Request>(e.params.clone()).map_err(|_| id))
}

/// Checks and answers one request.
async fn answer(
    backend: &Weak<dyn UiBackend>,
    method: &str,
    params: &str,
) -> Result<UiAnswer, UiError> {
    if params.len() > MAX_PARAMS_BYTES {
        return Err(UiError::new("too_large", "the request is too large"));
    }
    if methods::lookup(method).is_none() {
        return Err(UiError::bad_params("unknown method"));
    }
    let params: Value = serde_json::from_str(params)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| UiError::bad_params("params must be a JSON object"))?;
    let backend = backend
        .upgrade()
        .ok_or_else(|| UiError::internal("the daemon is stopping"))?;
    let answer = backend.call(method, params).await?;
    match &answer {
        UiAnswer::Bytes(b) if b.len() > MAX_FRAME_BYTES => {
            Err(UiError::new("too_large", "the frame is too large"))
        }
        _ => Ok(answer),
    }
}

/// The `uiRespond` parameters of an answer to request `id`.
fn respond_params(id: i64, answer: Result<UiAnswer, UiError>) -> Value {
    let error = |e: UiError| json!({ "requestId": id, "error": e.code, "message": e.message });
    match answer {
        Ok(UiAnswer::Json(v)) => match serde_json::to_string(&v) {
            Ok(text) if text.len() <= MAX_RESULT_BYTES => {
                json!({ "requestId": id, "result": text })
            }
            Ok(_) => error(UiError::new("too_large", "the answer is too large")),
            Err(e) => error(UiError::internal(e.to_string())),
        },
        Ok(UiAnswer::Bytes(b)) => json!({
            "requestId": id,
            "data": data_encoding::BASE64.encode(&b),
        }),
        Err(e) => error(e),
    }
}

/// Answers the page's requests on `control` while `link` lives (fork only). A request of
/// another session, and one lost because the event queue overflowed, is not answered (the
/// browser's time limit ends it).
/// `events` are the control connection's, taken before the domain was claimed (a page's
/// first request comes at once).
pub fn serve_ui(
    control: CdpConn,
    mut events: broadcast::Receiver<CdpEvent>,
    link: BrowserLink,
    backend: Weak<dyn UiBackend>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let slots = Arc::new(Semaphore::new(MAX_RUNNING));
        let queued = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        loop {
            let e = tokio::select! {
                () = link.closed() => break,
                e = events.recv() => e,
            };
            let req = match e {
                Ok(e) => ui_request(&e),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            };
            let (conn, backend, slots) = (control.clone(), backend.clone(), slots.clone());
            match req {
                None => continue,
                Some(Err(id)) => {
                    let params = respond_params(id, Err(UiError::bad_params("malformed request")));
                    tokio::spawn(async move {
                        let _ = conn.send(UI_RESPOND, params, None).await;
                    });
                }
                Some(Ok(req)) => {
                    use std::sync::atomic::Ordering;
                    if queued.fetch_add(1, Ordering::SeqCst) >= MAX_QUEUED {
                        queued.fetch_sub(1, Ordering::SeqCst);
                        let busy = UiError::new("busy", "too many requests at once");
                        let params = respond_params(req.request_id, Err(busy));
                        tokio::spawn(async move {
                            let _ = conn.send(UI_RESPOND, params, None).await;
                        });
                        continue;
                    }
                    let queued = queued.clone();
                    tokio::spawn(async move {
                        // Counted until answered (also when this task is cut short).
                        struct Leave(Arc<std::sync::atomic::AtomicUsize>);
                        impl Drop for Leave {
                            fn drop(&mut self) {
                                self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                            }
                        }
                        let _leave = Leave(queued);
                        let Ok(_slot) = slots.acquire_owned().await else {
                            return;
                        };
                        let answer = answer(&backend, &req.method, &req.params).await;
                        let params = respond_params(req.request_id, answer);
                        // A browser that no longer waits for it (or a link that ended)
                        // refuses it: nothing to do.
                        let _ = conn.send(UI_RESPOND, params, None).await;
                    });
                }
            }
        }
    })
}

/// What an open page reads again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Topic {
    Sessions,
    Confirmations,
    Recordings,
    Settings,
    /// The account's members, their levels and the relays' state (phase 5 `/devices`).
    Devices,
    /// A live remote screen's state (`remote.screen.state`: control ended on the far side,
    /// the stream ended; design 3a-100).
    Screens,
}

impl Topic {
    /// Every topic (the browser keeps the same list, `kUiTopics`).
    pub const ALL: [Topic; 6] = [
        Topic::Sessions,
        Topic::Confirmations,
        Topic::Recordings,
        Topic::Settings,
        Topic::Devices,
        Topic::Screens,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Topic::Sessions => "sessions",
            Topic::Confirmations => "confirmations",
            Topic::Recordings => "recordings",
            Topic::Settings => "settings",
            Topic::Devices => "devices",
            Topic::Screens => "screens",
        }
    }
}

/// Tells the open pages what changed: the topics of `NOTIFY_BATCH` go out together.
#[derive(Clone)]
pub struct UiNotifier {
    tx: mpsc::UnboundedSender<Topic>,
}

impl UiNotifier {
    /// `Pegboard.uiNotify` on `control`.
    pub fn start(control: CdpConn) -> UiNotifier {
        UiNotifier::start_with(NOTIFY_BATCH, move |topics| {
            let conn = control.clone();
            tokio::spawn(async move {
                let _ = conn
                    .send(UI_NOTIFY, json!({ "topics": topics }), None)
                    .await;
            });
        })
    }

    /// Hands each batch (topic names, sorted) to `send`.
    pub fn start_with(
        batch: Duration,
        send: impl Fn(Vec<&'static str>) + Send + 'static,
    ) -> UiNotifier {
        let (tx, mut rx) = mpsc::unbounded_channel::<Topic>();
        tokio::spawn(async move {
            while let Some(first) = rx.recv().await {
                let mut topics = BTreeSet::from([first]);
                let until = tokio::time::Instant::now() + batch;
                let mut open = true;
                while open {
                    tokio::select! {
                        () = tokio::time::sleep_until(until) => break,
                        t = rx.recv() => match t {
                            Some(t) => {
                                topics.insert(t);
                            }
                            None => open = false,
                        },
                    }
                }
                send(topics.into_iter().map(Topic::name).collect());
                if !open {
                    return;
                }
            }
        });
        UiNotifier { tx }
    }

    pub fn notify(&self, topic: Topic) {
        let _ = self.tx.send(topic);
    }
}

// ---- the daemon's methods that need no daemon (tested here) ----

/// `recordings.frame {recordingId, name}`: the frame `<targetId>/<file>` of the recording,
/// as the replay page's frame route reads it (real directories, a regular file, never a
/// link). A name the writer does not make, or a missing frame: `not_found`; one over
/// `MAX_FRAME_BYTES`: `too_large`.
pub fn read_frame(paths: &Paths, recording_id: &str, name: &str) -> Result<Vec<u8>, UiError> {
    crate::recording::replay::read_named_frame(paths, recording_id, name, MAX_FRAME_BYTES as u64)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::FileTooLarge => UiError::new("too_large", "the frame is too large"),
            _ => UiError::not_found("no such frame"),
        })
}

/// `confirmations.respond {confirmId, answer}`: a person's answer on the page
/// (`ConfirmBy::Ui`; the first answer from anywhere wins).
pub fn respond(broker: &ConfirmBroker, params: Value) -> Result<UiAnswer, UiError> {
    let p: ConfirmRespondParams =
        serde_json::from_value(params).map_err(|e| UiError::bad_params(e.to_string()))?;
    broker
        .respond(&p, ConfirmBy::Ui)
        .map_err(UiError::from_rpc)?;
    Ok(UiAnswer::Json(json!({})))
}

/// A name an agent chose (a session name), or a profile, as the page gets it: control,
/// format and invisible characters escaped, at most `NAME_CHARS` characters (as the
/// confirmation dialog shows it).
pub fn shown_name(s: &str) -> String {
    crate::confirm::details::display_text(s, crate::confirm::details::NAME_CHARS)
}

/// A session's profile as the page shows it: its browser profile directory, as the
/// confirmation dialog and the recordings name it ("default" -> "PegboardAgent"). The
/// pegboard name "default" could be taken for the person's own "Default" profile; a name
/// that is no valid profile name is shown as it is.
pub fn shown_profile(name: &str) -> String {
    if crate::profiles::valid_profile_name(name) {
        shown_name(&crate::profiles::profile_dir(name))
    } else {
        shown_name(name)
    }
}

/// The open sessions as the page's cards show them, each with what its agent did last
/// (`last`, none before its first command). The socket's `session.list` has no such field.
pub fn sessions_as_shown(
    sessions: Vec<pegboard_protocol::SessionInfo>,
    last_of: impl Fn(&pegboard_protocol::SessionId) -> Option<crate::actionlog::WrittenCommand>,
) -> Result<Vec<Value>, UiError> {
    sessions
        .into_iter()
        .map(|mut s| {
            let last = last_of(&s.id).map(|w| last::shown(&w));
            s.name = shown_name(&s.name);
            s.profile = shown_profile(&s.profile);
            let mut v = serde_json::to_value(s).map_err(|e| UiError::internal(e.to_string()))?;
            if let Some(last) = last {
                v["last"] = json!(last);
            }
            Ok(v)
        })
        .collect()
}

/// The waiting confirmations as the page's cards show them: each profile as the dialog
/// names it (`shown_profile`).
pub fn pending_as_shown(
    pending: Vec<pegboard_protocol::ConfirmRequired>,
) -> Vec<pegboard_protocol::ConfirmRequired> {
    pending
        .into_iter()
        .map(|mut c| {
            c.profile = shown_profile(&c.profile);
            c
        })
        .collect()
}

/// Which recordings `recordings.list` shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecordingFilter {
    All,
    Failed,
    Kept,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListParams {
    #[serde(default = "all")]
    pub filter: RecordingFilter,
    /// Where the previous page ended (`next` of its answer).
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn all() -> RecordingFilter {
    RecordingFilter::All
}

fn default_limit() -> usize {
    50
}

/// Most recordings in one answer.
pub const MAX_LIST: usize = 100;

/// One page of `list`, newest first.
pub fn recordings_page(
    list: pegboard_protocol::RecordingList,
    p: &ListParams,
) -> Result<Value, UiError> {
    if p.limit == 0 || p.limit > MAX_LIST {
        return Err(UiError::bad_params(format!("limit is 1 to {MAX_LIST}")));
    }
    let start = match &p.cursor {
        None => 0,
        Some(c) => c
            .parse::<usize>()
            .map_err(|_| UiError::bad_params("bad cursor"))?,
    };
    let mut chosen: Vec<_> = list
        .recordings
        .into_iter()
        .rev()
        .filter(|r| match p.filter {
            RecordingFilter::All => true,
            RecordingFilter::Failed => r.failed + r.denied > 0,
            RecordingFilter::Kept => r.keep,
        })
        .collect();
    let total = chosen.len();
    let page: Vec<_> = chosen
        .drain(start.min(total)..(start + p.limit).min(total))
        .map(|mut r| {
            r.session_name = shown_name(&r.session_name);
            r.profile = shown_name(&r.profile);
            r
        })
        .collect();
    let next = (start + p.limit < total).then(|| (start + p.limit).to_string());
    Ok(json!({
        "recordings": page,
        "total": total,
        "next": next,
        "totalBytes": list.total_bytes,
        "keptBytes": list.kept_bytes,
    }))
}

#[cfg(test)]
mod tests;
