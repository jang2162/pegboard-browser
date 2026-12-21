//! Per-session CDP endpoint: a WebSocket server that puts `filter` on the wire.
//!
//! An unmodified CDP client connects to `ws://127.0.0.1:<port>/s/<session id>` with
//! `Authorization: Bearer <token>` and believes it talks to the whole browser. Every
//! client connection gets its own upstream browser connection; every message in either
//! direction is parsed, judged by `filter` against the session's scope, and re-serialized.
//! The scope (targets and CDP sessions) is maintained here from what passes the filter.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use async_trait::async_trait;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use pegboard_protocol::SessionId;
use rand::RngCore;
use serde_json::{json, Value};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

use crate::bridge::{GroupId, TabBridge};
use crate::link::{BrowserLink, VirtualReceiver, VirtualSender};
use crate::proxy::filter::{self, BrowserDecision, ClientDecision, Scope};
use crate::screen::HumanControl;

/// CDP screenshots and snapshots can be large.
const MAX_MESSAGE: usize = 256 << 20;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_REQUEST_HEAD: usize = 16 * 1024;
/// Dropped target events kept while a tab creation is in flight (see `ClientConn::stash`).
const STASH_LIMIT: usize = 1024;
const STASH_MAX_AGE: Duration = Duration::from_secs(10);
/// Bytes queued for a client that is not reading before it is disconnected.
const MAX_QUEUED_TO_CLIENT: usize = 64 << 20;
/// Bounds of the connection shutdown (see `ClientConn::shutdown`).
const SHUTDOWN_STEP: Duration = Duration::from_millis(500);
const SHUTDOWN_DRAIN: Duration = Duration::from_millis(500);
const CLIENT_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// Closing a stray tab is verified: Chrome sometimes ignores a `Target.closeTarget` sent right
/// after the tab was created (it replies success and the tab stays), so the close is repeated
/// until the target is gone, for at most this long.
const STRAY_CLOSE_BUDGET: Duration = Duration::from_secs(2);
const STRAY_CLOSE_INTERVAL: Duration = Duration::from_millis(100);

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE))
}

/// Source of browser connections; one logical connection per client connection.
#[async_trait]
pub trait Upstream: Send + Sync {
    async fn open(&self) -> Result<Box<dyn UpstreamConn>>;
}

#[async_trait]
pub trait UpstreamConn: Send {
    async fn send(&mut self, text: String) -> Result<()>;
    /// The next text message; `None` once the connection is gone.
    async fn recv(&mut self) -> Option<String>;
}

/// A virtual connection of the daemon's browser link per client connection: to the browser,
/// a browser session of its own (`Target.attachToBrowserTarget`); to the proxy, a connection
/// of its own. Dropping it closes the virtual connection, which detaches its sessions.
pub struct LinkUpstream {
    pub link: BrowserLink,
}

struct LinkUpstreamConn {
    tx: VirtualSender,
    rx: VirtualReceiver,
}

#[async_trait]
impl Upstream for LinkUpstream {
    async fn open(&self) -> Result<Box<dyn UpstreamConn>> {
        let (tx, rx) = self
            .link
            .open()
            .await
            .context("connecting to the browser")?
            .split();
        Ok(Box::new(LinkUpstreamConn { tx, rx }))
    }
}

#[async_trait]
impl UpstreamConn for LinkUpstreamConn {
    async fn send(&mut self, text: String) -> Result<()> {
        self.tx.send(text)
    }

    async fn recv(&mut self) -> Option<String> {
        self.rx.recv().await
    }
}

#[derive(Debug, Clone)]
pub struct Endpoint {
    /// `ws://127.0.0.1:<port>/s/<session id>`
    pub url: String,
    pub token: String,
}

struct SessionEntry {
    id: SessionId,
    token: String,
    /// Chrome deletes a group with its last tab; the session can then move to a new one.
    group: Mutex<GroupId>,
    /// Title and colour a new group gets when the old one is gone (see `TabBridge::create_tab`).
    style: Mutex<(String, String)>,
    /// Bridge of the profile the session lives in; it creates the session's tabs.
    bridge: Arc<dyn TabBridge>,
    scope: Mutex<Scope>,
    /// Set to true when the session is unregistered; client connections then close.
    closed: watch::Sender<bool>,
    /// Bumped to drop the client connections open now; the client may connect again.
    kick: watch::Sender<u64>,
    /// Client connections of this session whose upstream is open.
    clients: Arc<AtomicUsize>,
}

impl SessionEntry {
    fn new(
        id: SessionId,
        token: String,
        context: &str,
        group: GroupId,
        bridge: Arc<dyn TabBridge>,
        targets: Vec<String>,
    ) -> SessionEntry {
        SessionEntry {
            id,
            token,
            group: Mutex::new(group),
            style: Mutex::new((String::new(), "grey".to_string())),
            bridge,
            scope: Mutex::new(Scope {
                context: context.to_string(),
                targets: targets.into_iter().collect(),
                cdp_sessions: HashSet::new(),
                session_targets: HashMap::new(),
                upload_dirs: Vec::new(),
                upload_window: None,
                page_scripts_allowed: false,
                upload_checks: filter::UploadChecks::default(),
            }),
            closed: watch::channel(false).0,
            kick: watch::channel(0).0,
            clients: Arc::new(AtomicUsize::new(0)),
        }
    }
}

type Sessions = Mutex<HashMap<String, Arc<SessionEntry>>>;

/// Called with the session and the target whenever a target enters a session scope.
pub type TargetAdded = Arc<dyn Fn(&SessionId, &str) + Send + Sync>;

/// Called with the session and its new tab group when the bridge had to start a new group
/// for a tab a client created.
pub type GroupChanged = Arc<dyn Fn(&SessionId, &GroupId) + Send + Sync>;

/// Called with a tab the bridge made for a client's `Target.createTarget`, before the tab
/// joins the scope; an error keeps it out (the tab is closed and the client gets the error).
pub type TabGate = Arc<
    dyn Fn(SessionId, String) -> futures_util::future::BoxFuture<'static, Result<()>> + Send + Sync,
>;

struct Shared {
    upstream: Arc<dyn Upstream>,
    sessions: Sessions,
    on_target_added: Mutex<Option<TargetAdded>>,
    on_group_changed: Mutex<Option<GroupChanged>>,
    tab_gate: Mutex<Option<TabGate>>,
    /// Client connections whose upstream is open.
    connections: Arc<AtomicUsize>,
    /// Test hook: delay before each bridge tab creation.
    tab_delay_ms: AtomicU64,
    /// Diagnostics: client requests the filter refused, counted per method. Never sent to
    /// a client.
    refused: Mutex<BTreeMap<String, u64>>,
    /// The sessions a person controls from a remote screen: their clients' requests are
    /// refused meanwhile.
    human_control: Mutex<Option<Arc<HumanControl>>>,
}

/// One loopback listener serving every session's CDP endpoint.
pub struct ProxyServer {
    port: u16,
    shared: Arc<Shared>,
    accept: tokio::task::JoinHandle<()>,
}

impl ProxyServer {
    pub async fn start(upstream: Arc<dyn Upstream>) -> Result<ProxyServer> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("binding the session endpoint listener")?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            upstream,
            sessions: Mutex::new(HashMap::new()),
            on_target_added: Mutex::new(None),
            on_group_changed: Mutex::new(None),
            tab_gate: Mutex::new(None),
            connections: Arc::new(AtomicUsize::new(0)),
            tab_delay_ms: AtomicU64::new(0),
            refused: Mutex::new(BTreeMap::new()),
            human_control: Mutex::new(None),
        });
        let accepting = shared.clone();
        let accept = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((sock, _)) => {
                        let shared = accepting.clone();
                        tokio::spawn(async move {
                            let _ = handle_socket(shared, sock).await;
                        });
                    }
                    // E.g. out of file descriptors; do not spin.
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        });
        Ok(ProxyServer {
            port,
            shared,
            accept,
        })
    }

    /// Registers a session scope; `bridge` (the bridge of the profile `context` belongs
    /// to) creates its tabs. Targets and CDP sessions are tracked inside the server from
    /// then on. Registering an id again replaces its scope and token and drops its old
    /// clients.
    pub fn register(
        &self,
        id: &SessionId,
        context: &str,
        group: GroupId,
        bridge: Arc<dyn TabBridge>,
        initial_targets: Vec<String>,
    ) -> Endpoint {
        let token = new_token();
        let entry = Arc::new(SessionEntry::new(
            id.clone(),
            token.clone(),
            context,
            group,
            bridge,
            initial_targets,
        ));
        let old = self
            .shared
            .sessions
            .lock()
            .unwrap()
            .insert(id.0.clone(), entry);
        if let Some(old) = old {
            old.closed.send_replace(true);
        }
        Endpoint {
            url: format!("ws://127.0.0.1:{}/s/{}", self.port, id.0),
            token,
        }
    }

    /// Sets the directories the session's `DOM.setFileInputFiles` may take files from
    /// (none until this is called).
    pub fn set_upload_dirs(&self, id: &SessionId, dirs: Vec<PathBuf>) {
        if let Some(entry) = self.shared.entry(id) {
            entry.scope.lock().unwrap().upload_dirs = dirs;
        }
    }

    /// Opens (or, with `None`, closes) an approved upload's window (`filter::UploadWindow`).
    pub fn set_upload_window(
        &self,
        id: &SessionId,
        window: Option<crate::proxy::filter::UploadWindow>,
    ) {
        if let Some(entry) = self.shared.entry(id) {
            let mut scope = entry.scope.lock().unwrap();
            scope.upload_window = window;
            // A check begun under the window before does not forward any more.
            scope.upload_checks.generation += 1;
        }
    }

    /// Forgets the session and drops its client connections.
    pub fn unregister(&self, id: &SessionId) {
        let entry = self.shared.sessions.lock().unwrap().remove(&id.0);
        if let Some(entry) = entry {
            entry.closed.send_replace(true);
        }
    }

    /// Lets the session's clients add scripts that run before the pages' own
    /// (`filter::PAGE_SCRIPT_METHODS`): for sessions whose policy allows the clipboard.
    pub fn set_page_scripts_allowed(&self, id: &SessionId, allowed: bool) {
        if let Some(entry) = self.shared.entry(id) {
            entry.scope.lock().unwrap().page_scripts_allowed = allowed;
        }
    }

    /// Drops the client connections the sessions have open now (each ends as a client
    /// disconnect does, so the browser detaches their CDP sessions) and waits up to `limit`
    /// until they are gone. The sessions stay registered: their clients can connect again.
    /// Returns whether every one was gone in time.
    pub async fn drop_clients(&self, ids: &[SessionId], limit: Duration) -> bool {
        let entries: Vec<Arc<SessionEntry>> = {
            let sessions = self.shared.sessions.lock().unwrap();
            ids.iter()
                .filter_map(|id| sessions.get(&id.0).cloned())
                .collect()
        };
        for entry in &entries {
            entry.kick.send_modify(|n| *n += 1);
        }
        let deadline = Instant::now() + limit;
        loop {
            if entries
                .iter()
                .all(|e| e.clients.load(Ordering::SeqCst) == 0)
            {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// The session's targets, sorted.
    pub fn targets(&self, id: &SessionId) -> Vec<String> {
        let entry = self.shared.sessions.lock().unwrap().get(&id.0).cloned();
        let mut targets: Vec<String> = entry
            .map(|e| e.scope.lock().unwrap().targets.iter().cloned().collect())
            .unwrap_or_default();
        targets.sort();
        targets
    }

    /// Puts a target into the session's scope (the caller checked that it belongs there).
    /// Returns false when the session is unknown. Calls the `on_target_added` callback
    /// when the target is new to the scope.
    pub fn add_target(&self, id: &SessionId, target_id: &str) -> bool {
        let Some(entry) = self.shared.entry(id) else {
            return false;
        };
        let added = entry
            .scope
            .lock()
            .unwrap()
            .targets
            .insert(target_id.to_string());
        if added {
            self.shared.target_added(&entry, target_id);
        }
        true
    }

    /// Takes a target out of the session's scope (e.g. it was destroyed).
    pub fn remove_target(&self, id: &SessionId, target_id: &str) {
        if let Some(entry) = self.shared.entry(id) {
            entry.scope.lock().unwrap().targets.remove(target_id);
        }
    }

    /// Moves the session to another tab group (its old group was deleted with its last tab).
    pub fn set_group(&self, id: &SessionId, group: GroupId) {
        if let Some(entry) = self.shared.entry(id) {
            *entry.group.lock().unwrap() = group;
        }
    }

    /// Title and colour for a group the bridge has to start in place of a deleted one.
    pub fn set_group_style(&self, id: &SessionId, title: &str, color: &str) {
        if let Some(entry) = self.shared.entry(id) {
            *entry.style.lock().unwrap() = (title.to_string(), color.to_string());
        }
    }

    /// Sets the callback run when a client's tab creation moved the session to a new group.
    /// It runs on the connection's task, so it must not block.
    pub fn on_group_changed(&self, f: impl Fn(&SessionId, &GroupId) + Send + Sync + 'static) {
        *self.shared.on_group_changed.lock().unwrap() = Some(Arc::new(f));
    }

    /// Sets the callback run whenever a target enters a session scope: a tab created
    /// through a client's `Target.createTarget`, an adopted popup, or `add_target`. It
    /// runs after the scope was updated and before the client hears of the target, on the
    /// connection's task, so it must not block.
    pub fn on_target_added(&self, f: impl Fn(&SessionId, &str) + Send + Sync + 'static) {
        *self.shared.on_target_added.lock().unwrap() = Some(Arc::new(f));
    }

    /// Who controls the sessions' tabs: while a person does (`screen.control`), every
    /// request of the session's clients but `refused_under_human_control`'s exception is
    /// refused (`human_control`).
    pub fn set_human_control(&self, control: Arc<HumanControl>) {
        *self.shared.human_control.lock().unwrap() = Some(control);
    }

    /// Sets the check every tab a client creates must pass before it joins the scope.
    pub fn set_tab_gate(&self, gate: TabGate) {
        *self.shared.tab_gate.lock().unwrap() = Some(gate);
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Client connections (of all sessions) whose browser connection is still open.
    pub fn open_connections(&self) -> usize {
        self.shared.connections.load(Ordering::SeqCst)
    }

    /// Test hook: wait this long before each bridge tab creation of connections opened
    /// from now on, to make the "tab creation in flight" window deterministic.
    #[doc(hidden)]
    pub fn set_tab_creation_delay(&self, delay: Duration) {
        let ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
        self.shared.tab_delay_ms.store(ms, Ordering::Relaxed);
    }

    /// Diagnostics: how often the filter refused each method (all sessions) since the
    /// server started. Only reachable from inside the daemon.
    #[doc(hidden)]
    pub fn refused_methods(&self) -> BTreeMap<String, u64> {
        self.shared.refused.lock().unwrap().clone()
    }
}

impl Shared {
    fn entry(&self, id: &SessionId) -> Option<Arc<SessionEntry>> {
        self.sessions.lock().unwrap().get(&id.0).cloned()
    }

    fn human_controlled(&self, id: &SessionId) -> bool {
        let control = self.human_control.lock().unwrap().clone();
        control.is_some_and(|c| c.is_on(id))
    }

    fn count_refused(&self, msg: &Value) {
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("<no method>");
        // Bounded: a client sending made-up method names cannot grow the map without limit.
        let mut refused = self.refused.lock().unwrap();
        if refused.len() < 1024 || refused.contains_key(method) {
            *refused.entry(method.to_string()).or_default() += 1;
        }
    }

    /// Must be called without the scope lock held.
    fn target_added(&self, entry: &SessionEntry, target_id: &str) {
        let callback = self.on_target_added.lock().unwrap().clone();
        if let Some(f) = callback {
            f(&entry.id, target_id);
        }
    }
}

impl Drop for ProxyServer {
    fn drop(&mut self) {
        self.accept.abort();
        let sessions: Vec<_> = self.shared.sessions.lock().unwrap().drain().collect();
        for (_, entry) in sessions {
            entry.closed.send_replace(true);
        }
    }
}

/// 32 bytes from the OS RNG, hex encoded.
fn new_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------
// Handshake

struct RequestHead {
    method: String,
    path: String,
    /// Lower-cased names.
    headers: Vec<(String, String)>,
}

impl RequestHead {
    /// The header's value when it occurs exactly once.
    fn single(&self, name: &str) -> Option<&str> {
        let mut found = self.headers.iter().filter(|(n, _)| n == name);
        let first = found.next()?;
        found.next().is_none().then_some(first.1.as_str())
    }

    fn has_token(&self, name: &str, token: &str) -> bool {
        self.headers
            .iter()
            .filter(|(n, _)| n == name)
            .flat_map(|(_, v)| v.split(','))
            .any(|t| t.trim().eq_ignore_ascii_case(token))
    }
}

/// Reads the request head; returns it and any bytes already read past it.
async fn read_head(sock: &mut TcpStream) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let n = sock.read(&mut chunk).await?;
        if n == 0 {
            bail!("connection closed before the request head ended");
        }
        let from = buf.len().saturating_sub(3);
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            let end = from + pos + 4;
            let rest = buf.split_off(end);
            return Ok((buf, rest));
        }
        if buf.len() > MAX_REQUEST_HEAD {
            bail!("request head too large");
        }
    }
}

fn parse_head(bytes: &[u8]) -> Option<RequestHead> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut headers);
    match req.parse(bytes) {
        Ok(httparse::Status::Complete(_)) => {}
        _ => return None,
    }
    let headers = req
        .headers
        .iter()
        .map(|h| {
            Some((
                h.name.to_ascii_lowercase(),
                std::str::from_utf8(h.value).ok()?.to_string(),
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(RequestHead {
        method: req.method?.to_string(),
        path: req.path?.to_string(),
        headers,
    })
}

async fn respond_status(sock: &mut TcpStream, status: &str) {
    let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let _ = sock.write_all(resp.as_bytes()).await;
    let _ = sock.shutdown().await;
}

/// What the handshake needs to know about a registered session.
trait Authorizable {
    fn token(&self) -> &str;
}

impl Authorizable for SessionEntry {
    fn token(&self) -> &str {
        &self.token
    }
}

/// The session the request may connect to, or the HTTP status to refuse it with.
fn authorize<E: Authorizable>(
    sessions: &Mutex<HashMap<String, Arc<E>>>,
    head: &RequestHead,
) -> Result<Arc<E>, &'static str> {
    if !head.has_token("upgrade", "websocket") {
        return Err("404 Not Found");
    }
    const UNAUTHORIZED: &str = "401 Unauthorized";
    let id = head.path.strip_prefix("/s/").ok_or(UNAUTHORIZED)?;
    let entry = sessions
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .ok_or(UNAUTHORIZED)?;
    let presented = head
        .single("authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(UNAUTHORIZED)?;
    if !bool::from(presented.as_bytes().ct_eq(entry.token().as_bytes())) {
        return Err(UNAUTHORIZED);
    }
    if head.method != "GET"
        || !head.has_token("connection", "upgrade")
        || head.single("sec-websocket-version") != Some("13")
        || head.single("sec-websocket-key").is_none()
    {
        return Err("400 Bad Request");
    }
    Ok(entry)
}

async fn handle_socket(shared: Arc<Shared>, mut sock: TcpStream) -> Result<()> {
    let (head, rest) = tokio::time::timeout(HANDSHAKE_TIMEOUT, read_head(&mut sock))
        .await
        .context("handshake timed out")??;
    let Some(head) = parse_head(&head) else {
        respond_status(&mut sock, "400 Bad Request").await;
        return Ok(());
    };
    let entry = match authorize(&shared.sessions, &head) {
        Ok(entry) => entry,
        Err(status) => {
            respond_status(&mut sock, status).await;
            return Ok(());
        }
    };
    let mut closed = entry.closed.subscribe();
    if *closed.borrow_and_update() {
        respond_status(&mut sock, "401 Unauthorized").await;
        return Ok(());
    }
    // Open the browser side before accepting, so a dead browser is a failed handshake.
    let up = match shared.upstream.open().await {
        Ok(up) => up,
        Err(_) => {
            respond_status(&mut sock, "502 Bad Gateway").await;
            return Ok(());
        }
    };
    let open = OpenConnection::new(shared.connections.clone());
    let session_open = OpenConnection::new(entry.clients.clone());
    let mut kick = entry.kick.subscribe();
    kick.borrow_and_update();
    let key = head.single("sec-websocket-key").unwrap_or_default();
    let accept = derive_accept_key(key.as_bytes());
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    sock.write_all(resp.as_bytes()).await?;
    let client =
        WebSocketStream::from_partially_read(sock, rest, Role::Server, Some(ws_config())).await;
    let (sink, client_rx) = client.split();
    let (client_tx, writer) = ClientSender::spawn(sink);
    let (tab_tx, tab_rx) = mpsc::unbounded_channel();
    let (stray_tx, stray_rx) = mpsc::unbounded_channel();
    let conn = ClientConn {
        tab_delay: Duration::from_millis(shared.tab_delay_ms.load(Ordering::Relaxed)),
        shared: shared.clone(),
        entry,
        client_rx,
        client_tx,
        up,
        open,
        pending: HashMap::new(),
        next_upstream_id: 1,
        tabs_in_flight: 0,
        stash: VecDeque::new(),
        auto_sessions: HashMap::new(),
        recovered: HashSet::new(),
        told: Mutex::new(filter::Told::default()),
        tab_tx,
        tab_rx,
        stray_tx,
        stray_rx,
        _session_open: session_open,
    };
    conn.run(closed, kick, writer).await;
    Ok(())
}

// ---------------------------------------------------------------------------
// One client connection

/// Counts a client connection from the moment its upstream is open until it is dropped.
struct OpenConnection(Arc<AtomicUsize>);

impl OpenConnection {
    fn new(count: Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        OpenConnection(count)
    }
}

impl Drop for OpenConnection {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Messages to the client go through a writer task, so a client that stops reading can
/// never stall the connection loop. The queue is bounded in bytes; a client that lets it
/// overflow is disconnected.
struct ClientSender {
    tx: mpsc::UnboundedSender<Message>,
    queued: Arc<AtomicUsize>,
}

impl ClientSender {
    fn spawn(
        mut sink: SplitSink<WebSocketStream<TcpStream>, Message>,
    ) -> (ClientSender, JoinHandle<()>) {
        let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
        let queued = Arc::new(AtomicUsize::new(0));
        let sent = queued.clone();
        let writer = tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                let len = msg.len();
                let ok = sink.send(msg).await.is_ok();
                sent.fetch_sub(len, Ordering::SeqCst);
                if !ok {
                    return;
                }
            }
            let _ = sink.close().await;
        });
        (ClientSender { tx, queued }, writer)
    }

    fn send(&self, v: &Value) -> Result<()> {
        let text = v.to_string();
        let len = text.len();
        let before = self.queued.fetch_add(len, Ordering::SeqCst);
        // A single message larger than the budget still goes out when the queue is empty.
        if before > 0 && before + len > MAX_QUEUED_TO_CLIENT {
            bail!("the client does not read its messages");
        }
        self.tx
            .send(Message::text(text))
            .map_err(|_| anyhow!("the client connection is closed"))
    }
}

/// What the client needs to recognize a reply: its own request id and session.
struct ClientRef {
    id: Value,
    session_id: Option<Value>,
}

enum Pending {
    /// A client request, forwarded under a proxy-assigned id. `target`: the target of a
    /// `Target.attachToTarget`.
    Client {
        client: ClientRef,
        method: String,
        target: Option<String>,
    },
    /// A step of checking the node of an approved upload's `DOM.setFileInputFiles`
    /// (`ClientDecision::CheckUploadNode`) before it is forwarded.
    UploadCheck {
        client: ClientRef,
        msg: Value,
        origin: String,
        step: UploadStep,
        check: UploadCheckRun,
    },
    /// Context check of a tab the bridge created for a client `Target.createTarget`.
    VerifyTab {
        client: ClientRef,
        target_id: String,
    },
    /// The proxy's own request whose reply nobody needs.
    Internal,
    /// Resume of a hidden auto-attached session (see `ClientConn::release_session`).
    Resume { target_id: Option<String> },
    /// Re-attach of a target whose hidden session was detached before it was resumed.
    Recover,
}

/// Where an upload node check is: the proxy's isolated world of the asked tab's top frame
/// was made (`World`), the node was described (`Describe`, with that world: it must be an
/// `<input type=file>`, read from the DOM, not from script), the node was resolved in that
/// world (`Resolve`), its document and origin were checked (`Verify`, with the node's
/// object there).
enum UploadStep {
    World,
    Describe { context: i64 },
    Resolve,
    Verify { object_id: String },
}

/// One node check under way: its world's random name (also the object group its node
/// object is in, released at the end), the upload window's generation it began under, and
/// its count in `UploadChecks::in_flight` (given back when the check ends or its connection
/// goes).
struct UploadCheckRun {
    world: String,
    generation: u64,
    _in_flight: InFlight,
}

struct InFlight(Arc<SessionEntry>);

impl InFlight {
    fn begin(entry: &Arc<SessionEntry>, scope: &mut Scope) -> InFlight {
        scope.upload_checks.in_flight += 1;
        InFlight(entry.clone())
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut scope = self.0.scope.lock().unwrap();
        scope.upload_checks.in_flight = scope.upload_checks.in_flight.saturating_sub(1);
    }
}

/// A new world name for one upload check: `filter::UPLOAD_WORLD_PREFIX` and 128 random bits.
fn upload_world_name() -> String {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    format!(
        "{}{}",
        filter::UPLOAD_WORLD_PREFIX,
        data_encoding::HEXLOWER.encode(&bytes)
    )
}

/// Whether a `DOM.describeNode` node is an `<input>` whose `type` attribute is `file`
/// (ASCII case-insensitive, as HTML reads it).
fn is_file_input(node: &Value) -> bool {
    let input = node["localName"].as_str() == Some("input") && node["nodeType"].as_i64() == Some(1);
    let attrs = node["attributes"].as_array();
    let file = attrs.is_some_and(|a| {
        a.chunks(2).any(|kv| {
            kv.len() == 2
                && kv[0].as_str() == Some("type")
                && kv[1]
                    .as_str()
                    .is_some_and(|v| v.eq_ignore_ascii_case("file"))
        })
    });
    input && file
}

/// Run in the proxy's isolated world of the asked tab's top frame, with the node as `this`:
/// a file input of that very document, at the origin the person was shown. The page cannot
/// change what these names mean there (its scripts run in another world).
const UPLOAD_NODE_CHECK: &str = "function (origin) { return this instanceof HTMLInputElement \
    && this.type === 'file' && this.ownerDocument === document && document.defaultView === \
    window && window === window.top && location.origin === origin; }";

/// Outcome of closing a tab that was created in another context.
struct StrayClosed {
    client: ClientRef,
    target_id: String,
    closed: bool,
}

/// One request on a dedicated browser connection; the reply with the same id, or `None` when
/// the connection ends.
async fn browser_request(
    conn: &mut dyn UpstreamConn,
    id: u64,
    method: &str,
    params: Value,
) -> Option<Value> {
    let msg = json!({ "id": id, "method": method, "params": params });
    conn.send(msg.to_string()).await.ok()?;
    loop {
        let text = conn.recv().await?;
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if v.get("id").and_then(Value::as_u64) == Some(id) {
                return Some(v);
            }
        }
    }
}

/// Closes `target_id` and verifies that it is gone, repeating the close every `interval`
/// until `budget` is used up. Runs on its own browser connection (so the client connection's
/// message loop is never blocked). True when the target no longer exists.
async fn close_and_verify(
    upstream: &dyn Upstream,
    target_id: &str,
    budget: Duration,
    interval: Duration,
) -> bool {
    let work = async {
        let mut conn = upstream.open().await.ok()?;
        let mut id = 0u64;
        loop {
            id += 1;
            // An error reply (for instance "no such target") is not a failure here: the
            // target list below decides.
            browser_request(
                conn.as_mut(),
                id,
                "Target.closeTarget",
                json!({ "targetId": target_id }),
            )
            .await?;
            tokio::time::sleep(interval).await;
            id += 1;
            let list = browser_request(conn.as_mut(), id, "Target.getTargets", json!({})).await?;
            let present = list
                .pointer("/result/targetInfos")
                .and_then(Value::as_array)?
                .iter()
                .any(|t| t["targetId"] == target_id);
            if !present {
                return Some(());
            }
        }
    };
    matches!(tokio::time::timeout(budget, work).await, Ok(Some(())))
}

struct TabCreated {
    client: ClientRef,
    result: Result<(String, Option<GroupId>)>,
}

struct ClientConn {
    tab_delay: Duration,
    shared: Arc<Shared>,
    entry: Arc<SessionEntry>,
    client_rx: SplitStream<WebSocketStream<TcpStream>>,
    client_tx: ClientSender,
    up: Box<dyn UpstreamConn>,
    open: OpenConnection,
    /// Upstream request id -> who asked. Every request upstream carries a proxy-assigned
    /// id, so client ids can neither collide with nor answer the proxy's own requests.
    pending: HashMap<u64, Pending>,
    next_upstream_id: u64,
    tabs_in_flight: usize,
    /// Top-level target events about the session's own browser context, dropped while a
    /// tab creation is in flight. Chrome can report the new tab before the bridge returns
    /// its id; once the tab is in scope these are judged again so the client still sees its
    /// own tab appear. Events about other contexts are never kept.
    stash: VecDeque<(Instant, Value)>,
    /// Sessions this upstream got from browser-level auto-attach and still holds (shown to
    /// the client or stashed), with their target. They are released before the upstream
    /// closes.
    auto_sessions: HashMap<String, Option<String>>,
    /// Targets already re-attached once to resume them; never retried, so a target whose
    /// resume keeps failing cannot loop.
    recovered: HashSet<String>,
    /// What this connection was told about, so the end of those targets and sessions still
    /// reaches it after the target left the session scope.
    told: Mutex<filter::Told>,
    tab_tx: mpsc::UnboundedSender<TabCreated>,
    tab_rx: mpsc::UnboundedReceiver<TabCreated>,
    stray_tx: mpsc::UnboundedSender<StrayClosed>,
    stray_rx: mpsc::UnboundedReceiver<StrayClosed>,
    /// Counts this connection in its session's `clients` until it is dropped (after the
    /// upstream is closed).
    _session_open: OpenConnection,
}

fn reply(client: &ClientRef, body: Result<Value, (i64, String)>) -> Value {
    let mut v = match body {
        Ok(result) => json!({ "id": client.id, "result": result }),
        Err((code, message)) => {
            json!({ "id": client.id, "error": { "code": code, "message": message } })
        }
    };
    if let Some(s) = &client.session_id {
        v["sessionId"] = s.clone();
    }
    v
}

impl ClientConn {
    async fn run(
        mut self,
        mut closed: watch::Receiver<bool>,
        mut kick: watch::Receiver<u64>,
        writer: JoinHandle<()>,
    ) {
        loop {
            let stash_expiry = self.stash.front().map(|(at, _)| *at + STASH_MAX_AGE);
            let step = tokio::select! {
                _ = async { let _ = closed.wait_for(|c| *c).await; } => break,
                _ = kick.changed() => break,
                m = self.client_rx.next() => match m {
                    Some(Ok(Message::Text(t))) => self.on_client(t.as_str()).await,
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => Ok(()),
                },
                m = self.up.recv() => match m {
                    Some(t) => self.on_browser(&t).await,
                    None => break,
                },
                Some(done) = self.tab_rx.recv() => self.on_tab_created(done).await,
                Some(done) = self.stray_rx.recv() => self.on_stray_closed(done),
                _ = tokio::time::sleep_until(stash_expiry.unwrap_or_else(Instant::now)),
                    if stash_expiry.is_some() => self.expire_stash().await,
            };
            if step.is_err() {
                break;
            }
        }
        self.shutdown(writer).await;
    }

    /// Every exit path ends here. Closing the upstream acts as a detach without a resume,
    /// which leaves a held page frozen, and so does turning auto-attach off (Chrome then
    /// detaches every auto-attached session). So, in this order, each step bounded in time:
    /// release every auto-attached session this upstream holds; turn auto-attach off; read
    /// the upstream until the browser confirmed that and every release (including the
    /// re-attach of targets detached before their resume arrived) was answered.
    async fn shutdown(mut self, writer: JoinHandle<()>) {
        // Stashed auto-attach sessions are in `auto_sessions` too.
        self.stash.clear();
        let held: Vec<_> = self.auto_sessions.drain().collect();
        for (session_id, target_id) in held {
            let release = self.release_session(session_id, target_id);
            let _ = tokio::time::timeout(SHUTDOWN_STEP, release).await;
        }
        // Detach the client's sessions explicitly and wait for the browser to confirm, so that
        // when the connection is counted gone its sessions (and the new-document scripts
        // registered on them) are gone too (`drop_clients`; the guard relies on it after a
        // reconnect). Sessions of the entry that belong to another connection of the same
        // session are not this upstream's: the browser refuses those, which is an answer too.
        let sessions: Vec<String> = self
            .entry
            .scope
            .lock()
            .unwrap()
            .cdp_sessions
            .iter()
            .cloned()
            .collect();
        let mut detaches = HashSet::new();
        for session_id in sessions {
            let detach = json!({ "method": "Target.detachFromTarget",
                "params": { "sessionId": session_id } });
            if let Ok(Ok(id)) =
                tokio::time::timeout(SHUTDOWN_STEP, self.send_upstream(detach, Pending::Internal))
                    .await
            {
                detaches.insert(id);
            }
        }
        let off = json!({ "method": "Target.setAutoAttach",
            "params": { "autoAttach": false, "waitForDebuggerOnStart": false, "flatten": true } });
        let off_id =
            tokio::time::timeout(SHUTDOWN_STEP, self.send_upstream(off, Pending::Internal))
                .await
                .ok()
                .and_then(Result::ok);
        if let Some(off_id) = off_id {
            let deadline = Instant::now() + SHUTDOWN_DRAIN;
            let mut off_confirmed = false;
            while !off_confirmed || self.release_in_flight() || !detaches.is_empty() {
                // The timeout below fires only while nothing is queued: a virtual connection
                // whose queue is full (a client that stopped reading) is always ready, so
                // the deadline is checked before every message too.
                if Instant::now() >= deadline {
                    break;
                }
                let Ok(Some(text)) = tokio::time::timeout_at(deadline, self.up.recv()).await else {
                    break;
                };
                let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let answered = msg.get("id").and_then(Value::as_u64);
                off_confirmed |= answered == Some(off_id);
                if let Some(id) = answered {
                    detaches.remove(&id);
                }
                let _ =
                    tokio::time::timeout(SHUTDOWN_STEP, self.on_message_while_closing(msg)).await;
            }
        }
        let ClientConn {
            up,
            open,
            client_tx,
            client_rx,
            _session_open: session_open,
            ..
        } = self;
        drop(up);
        drop(open);
        drop(session_open);
        drop(client_tx);
        let abort = writer.abort_handle();
        if tokio::time::timeout(CLIENT_CLOSE_TIMEOUT, writer)
            .await
            .is_err()
        {
            // The writer is stuck on a client that does not read; aborting it drops the socket.
            abort.abort();
        }
        drop(client_rx);
    }

    fn send_client(&self, v: &Value) -> Result<()> {
        self.told.lock().unwrap().on_sent(v);
        self.client_tx.send(v)
    }

    fn release_in_flight(&self) -> bool {
        self.pending
            .values()
            .any(|p| matches!(p, Pending::Resume { .. } | Pending::Recover))
    }

    /// While closing nothing reaches the client; only releases still matter.
    async fn on_message_while_closing(&mut self, msg: Value) -> Result<()> {
        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            if let Some(Pending::Resume { target_id }) = self.pending.remove(&id) {
                return self.on_resume_reply(&msg, target_id).await;
            }
            return Ok(());
        }
        match auto_attached_session(&msg) {
            Some((session_id, target_id)) => self.release_session(session_id, target_id).await,
            None => Ok(()),
        }
    }

    async fn send_upstream(&mut self, mut v: Value, pending: Pending) -> Result<u64> {
        let id = self.next_upstream_id;
        self.next_upstream_id += 1;
        v["id"] = json!(id);
        self.pending.insert(id, pending);
        self.up.send(v.to_string()).await?;
        Ok(id)
    }

    async fn on_client(&mut self, text: &str) -> Result<()> {
        let Ok(msg) = serde_json::from_str::<Value>(text) else {
            let err =
                json!({ "error": { "code": -32700, "message": "Message must be valid JSON" } });
            return self.send_client(&err);
        };
        let client = ClientRef {
            id: msg.get("id").cloned().unwrap_or(Value::Null),
            session_id: msg.get("sessionId").filter(|s| s.is_string()).cloned(),
        };
        if !(client.id.is_u64() || client.id.is_i64()) {
            let err = (
                -32600,
                "Message must have integer 'id' property".to_string(),
            );
            return self.send_client(&reply(&client, Err(err)));
        }
        // A person controls the session's tab: the agent waits (phase 5 S16).
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if filter::refused_under_human_control(method)
            && self.shared.human_controlled(&self.entry.id)
        {
            self.shared.count_refused(&msg);
            let err = (-32000, filter::HUMAN_CONTROL_REFUSED.to_string());
            return self.send_client(&reply(&client, Err(err)));
        }
        let (decision, check) = {
            let mut scope = self.entry.scope.lock().unwrap();
            let decision = filter::client_message(&msg, &scope);
            // An approved upload's window is used once, whatever the check finds. Counted
            // as under way from here, so no client call names a context until it is done.
            let check = matches!(decision, ClientDecision::CheckUploadNode { .. }).then(|| {
                scope.upload_window = None;
                UploadCheckRun {
                    world: upload_world_name(),
                    generation: scope.upload_checks.generation,
                    _in_flight: InFlight::begin(&self.entry, &mut scope),
                }
            });
            (decision, check)
        };
        // The browser receives the value the decision was made on, re-serialized; never the
        // client's original bytes.
        let forward = match decision {
            ClientDecision::Forward => msg,
            ClientDecision::ForwardRewritten(v) => v,
            ClientDecision::Reply(result) => return self.send_client(&reply(&client, Ok(result))),
            ClientDecision::CheckUploadNode {
                msg,
                target,
                origin,
            } => {
                let Some(check) = check else {
                    return Ok(());
                };
                let mut world = json!({ "method": "Page.createIsolatedWorld",
                    "params": { "frameId": target, "worldName": check.world } });
                world["sessionId"] = msg["sessionId"].clone();
                let pending = Pending::UploadCheck {
                    client,
                    msg,
                    origin,
                    step: UploadStep::World,
                    check,
                };
                return self.send_upstream(world, pending).await.map(drop);
            }
            ClientDecision::Error { code, message } => {
                self.shared.count_refused(&msg);
                return self.send_client(&reply(&client, Err((code, message))));
            }
            ClientDecision::CreateTab { url } => {
                self.tabs_in_flight += 1;
                let bridge = self.entry.bridge.clone();
                let group = self.entry.group.lock().unwrap().clone();
                let (title, color) = self.entry.style.lock().unwrap().clone();
                let tx = self.tab_tx.clone();
                let delay = self.tab_delay;
                let gate = self.shared.tab_gate.lock().unwrap().clone();
                let session = self.entry.id.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(delay).await;
                    let mut result = bridge.create_tab(&group, &url, &title, &color).await;
                    if let (Ok((target_id, _)), Some(gate)) = (&result, gate) {
                        if let Err(e) = gate(session, target_id.clone()).await {
                            let _ = bridge.close_targets(std::slice::from_ref(target_id)).await;
                            result = Err(e);
                        }
                    }
                    let _ = tx.send(TabCreated { client, result });
                });
                return Ok(());
            }
        };
        let method = forward["method"].as_str().unwrap_or_default().to_string();
        let target = (method == "Target.attachToTarget")
            .then(|| forward.pointer("/params/targetId").and_then(Value::as_str))
            .flatten()
            .map(String::from);
        self.send_upstream(
            forward,
            Pending::Client {
                client,
                method,
                target,
            },
        )
        .await
        .map(drop)
    }

    async fn on_browser(&mut self, text: &str) -> Result<()> {
        // Default-deny: what does not parse is not forwarded.
        let Ok(msg) = serde_json::from_str::<Value>(text) else {
            return Ok(());
        };
        let Some(id) = msg.get("id") else {
            return self.on_browser_event(msg, None).await;
        };
        // A reply to nobody's request is dropped.
        let Some(pending) = id.as_u64().and_then(|id| self.pending.remove(&id)) else {
            return Ok(());
        };
        match pending {
            Pending::Client {
                client,
                method,
                target,
            } => self.on_client_response(msg, client, &method, target),
            Pending::UploadCheck {
                client,
                msg: request,
                origin,
                step,
                check,
            } => {
                self.on_upload_check(&msg, client, request, origin, step, check)
                    .await
            }
            Pending::VerifyTab { client, target_id } => {
                self.finish_tab(&msg, client, target_id).await
            }
            Pending::Resume { target_id } => self.on_resume_reply(&msg, target_id).await,
            Pending::Internal | Pending::Recover => Ok(()),
        }
    }

    /// One step of an approved upload's node check (`UploadStep`); at the end the call is
    /// forwarded with the node as the proxy world's object, or refused.
    async fn on_upload_check(
        &mut self,
        reply_msg: &Value,
        client: ClientRef,
        request: Value,
        origin: String,
        step: UploadStep,
        check: UploadCheckRun,
    ) -> Result<()> {
        let refuse = |me: &Self, client: &ClientRef| {
            me.send_client(&reply(
                client,
                Err((
                    -32000,
                    "the file input is not in the page a person approved the upload for"
                        .to_string(),
                )),
            ))
        };
        let params = &request["params"];
        let session = request["sessionId"].clone();
        let call = |method: &str, p: Value| {
            let mut v = json!({ "method": method, "params": p });
            v["sessionId"] = session.clone();
            v
        };
        // From `Resolve` on, the node's object is in the check's group: it goes at the end,
        // after the call that uses it (the session handles its calls in order).
        let release = call(
            "Runtime.releaseObjectGroup",
            json!({ "objectGroup": check.world }),
        );
        if reply_msg.get("error").is_some() {
            if matches!(step, UploadStep::Verify { .. }) {
                self.send_upstream(release, Pending::Internal).await?;
            }
            return refuse(self, &client);
        }
        let result = &reply_msg["result"];
        let (next, step) = match step {
            UploadStep::World => {
                let Some(context) = result["executionContextId"].as_i64() else {
                    return refuse(self, &client);
                };
                // Its event may not have come (the client has no Runtime.enable) or come
                // already; either way it is known as the proxy's now.
                self.entry
                    .scope
                    .lock()
                    .unwrap()
                    .upload_checks
                    .remember(Some(context), None);
                let mut by = json!({});
                for k in ["nodeId", "backendNodeId", "objectId"] {
                    if let Some(v) = params.get(k) {
                        by[k] = v.clone();
                    }
                }
                if by.as_object().is_some_and(serde_json::Map::is_empty) {
                    return refuse(self, &client);
                }
                (
                    call("DOM.describeNode", by),
                    UploadStep::Describe { context },
                )
            }
            UploadStep::Describe { context } => {
                let node = &result["node"];
                let backend = &node["backendNodeId"];
                // Read from the DOM, whatever any script makes `type` or `instanceof` say.
                if !backend.is_u64() || !is_file_input(node) {
                    return refuse(self, &client);
                }
                (
                    call(
                        "DOM.resolveNode",
                        json!({ "backendNodeId": backend, "executionContextId": context,
                                "objectGroup": check.world }),
                    ),
                    UploadStep::Resolve,
                )
            }
            UploadStep::Resolve => {
                let Some(object_id) = result["object"]["objectId"].as_str() else {
                    return refuse(self, &client);
                };
                (
                    call(
                        "Runtime.callFunctionOn",
                        json!({ "objectId": object_id, "functionDeclaration": UPLOAD_NODE_CHECK,
                                "arguments": [{ "value": origin }], "returnByValue": true }),
                    ),
                    UploadStep::Verify {
                        object_id: object_id.to_string(),
                    },
                )
            }
            UploadStep::Verify { object_id } => {
                // The window it began under is still the one open (the command did not end
                // and no other window opened meanwhile).
                let current = self.entry.scope.lock().unwrap().upload_checks.generation;
                if result["result"]["value"] != json!(true)
                    || result.get("exceptionDetails").is_some()
                    || current != check.generation
                {
                    self.send_upstream(release, Pending::Internal).await?;
                    return refuse(self, &client);
                }
                // The node the check was made on, as an object of the proxy's world: the
                // client's own reference to it is not passed on.
                let mut forward = request;
                if let Some(p) = forward["params"].as_object_mut() {
                    p.remove("nodeId");
                    p.remove("backendNodeId");
                    p.insert("objectId".into(), json!(object_id));
                }
                let pending = Pending::Client {
                    client,
                    method: "DOM.setFileInputFiles".to_string(),
                    target: None,
                };
                self.send_upstream(forward, pending).await?;
                return self
                    .send_upstream(release, Pending::Internal)
                    .await
                    .map(drop);
            }
        };
        let pending = Pending::UploadCheck {
            client,
            msg: request,
            origin,
            step,
            check,
        };
        self.send_upstream(next, pending).await.map(drop)
    }

    fn on_client_response(
        &mut self,
        mut msg: Value,
        client: ClientRef,
        method: &str,
        target: Option<String>,
    ) -> Result<()> {
        msg["id"] = client.id.clone();
        let (decision, adopted) = {
            let mut scope = self.entry.scope.lock().unwrap();
            let adopted = adopt_listed_popups(&msg, &mut scope);
            let decision = filter::browser_message(msg, Some(method), &scope);
            if let BrowserDecision::Forward(v) = &decision {
                if method == "Target.attachToTarget" {
                    if let Some(s) = v.pointer("/result/sessionId").and_then(Value::as_str) {
                        scope.cdp_sessions.insert(s.to_string());
                        if let Some(t) = target {
                            scope.session_targets.insert(s.to_string(), t);
                        }
                    }
                }
            }
            (decision, adopted)
        };
        for target_id in &adopted {
            self.shared.target_added(&self.entry, target_id);
        }
        match decision {
            BrowserDecision::Forward(v) | BrowserDecision::Adopt { forward: v, .. } => {
                self.send_client(&v)
            }
            // The session left the scope while the request was in flight; still answer.
            BrowserDecision::Drop => {
                let err = (-32001, "Session with given id not found.".to_string());
                self.send_client(&reply(&client, Err(err)))
            }
        }
    }

    /// `stashed_at` is set when a stashed event is judged again; it keeps its original age.
    async fn on_browser_event(&mut self, msg: Value, stashed_at: Option<Instant>) -> Result<()> {
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let top_level = msg.get("sessionId").is_none();
        if top_level && method == "Target.detachedFromTarget" {
            if let Some(s) = msg.pointer("/params/sessionId").and_then(Value::as_str) {
                self.auto_sessions.remove(s);
            }
        }
        let is_target_event = top_level && filter::TARGET_EVENTS.contains(&method);
        let event_context = msg
            .pointer("/params/targetInfo/browserContextId")
            .and_then(Value::as_str)
            .map(String::from);
        let auto_attached = auto_attached_session(&msg);
        let copy = (self.tabs_in_flight > 0 && is_target_event && event_context.is_some())
            .then(|| msg.clone());
        let (decision, own_context, adopted) = {
            let mut scope = self.entry.scope.lock().unwrap();
            // The proxy's upload-check world is not the client's to know of.
            if filter::hides_upload_world(&msg, &mut scope.upload_checks) {
                return Ok(());
            }
            let own_context = event_context.as_deref() == Some(scope.context.as_str());
            let decision =
                filter::browser_message_told(msg, None, &scope, &self.told.lock().unwrap());
            let mut adopted = None;
            match &decision {
                BrowserDecision::Forward(v) => track_event(v, &mut scope),
                BrowserDecision::Adopt { target_id, forward } => {
                    if scope.targets.insert(target_id.clone()) {
                        adopted = Some(target_id.clone());
                    }
                    track_event(forward, &mut scope);
                }
                BrowserDecision::Drop => {}
            }
            (decision, own_context, adopted)
        };
        if let Some(target_id) = adopted {
            self.shared.target_added(&self.entry, &target_id);
        }
        match decision {
            BrowserDecision::Forward(v) | BrowserDecision::Adopt { forward: v, .. } => {
                if let Some((session_id, target_id)) = auto_attached {
                    self.auto_sessions.insert(session_id, target_id);
                }
                self.send_client(&v)
            }
            BrowserDecision::Drop => match copy {
                // Only an event about the session's own context can be adopted later.
                Some(copy) if own_context => {
                    if let Some((session_id, target_id)) = auto_attached {
                        self.auto_sessions.insert(session_id, target_id);
                    }
                    if self.stash.len() == STASH_LIMIT {
                        if let Some((_, oldest)) = self.stash.pop_front() {
                            self.release(&oldest).await?;
                        }
                    }
                    self.stash
                        .push_back((stashed_at.unwrap_or_else(Instant::now), copy));
                    Ok(())
                }
                _ => match auto_attached {
                    Some((session_id, target_id)) => {
                        self.release_session(session_id, target_id).await
                    }
                    None => Ok(()),
                },
            },
        }
    }

    /// Browser-level auto-attach attaches this connection to every new target, including
    /// the human's. Such a session is never shown to the client, so the proxy releases it
    /// itself: resume, then detach. Chrome 157 holds a human page that calls `window.open`
    /// until the popup's auto-attached session is resumed, even with
    /// `waitForDebuggerOnStart: false`; a detach without a resume (also the implicit one when
    /// auto-attach is turned off or the connection closes) leaves it held.
    async fn release_session(
        &mut self,
        session_id: String,
        target_id: Option<String>,
    ) -> Result<()> {
        self.auto_sessions.remove(&session_id);
        let resume =
            json!({ "method": "Runtime.runIfWaitingForDebugger", "sessionId": session_id });
        self.send_upstream(resume, Pending::Resume { target_id })
            .await?;
        let detach =
            json!({ "method": "Target.detachFromTarget", "params": { "sessionId": session_id } });
        self.send_upstream(detach, Pending::Internal)
            .await
            .map(drop)
    }

    /// A resume that failed means Chrome detached the session before the resume arrived
    /// (e.g. the client turned auto-attach off meanwhile), and the target may be held. A
    /// fresh attach is resumed and detached through its `Target.attachedToTarget` event
    /// like any hidden session; each target is re-attached at most once.
    async fn on_resume_reply(&mut self, reply: &Value, target_id: Option<String>) -> Result<()> {
        let Some(target_id) = target_id else {
            return Ok(());
        };
        if reply.get("error").is_none() || !self.recovered.insert(target_id.clone()) {
            return Ok(());
        }
        let attach = json!({ "method": "Target.attachToTarget", "params": { "targetId": target_id, "flatten": true } });
        self.send_upstream(attach, Pending::Recover).await.map(drop)
    }

    /// A stashed event that will not be shown after all.
    async fn release(&mut self, event: &Value) -> Result<()> {
        match auto_attached_session(event) {
            Some((session_id, target_id)) => self.release_session(session_id, target_id).await,
            None => Ok(()),
        }
    }

    async fn forget_stash_if_idle(&mut self) -> Result<()> {
        if self.tabs_in_flight == 0 {
            let stashed: Vec<_> = self.stash.drain(..).collect();
            for (_, event) in &stashed {
                self.release(event).await?;
            }
        }
        Ok(())
    }

    /// Stashed events wait at most `STASH_MAX_AGE`, so back-to-back tab creations cannot
    /// hold another session's auto-attached tab forever.
    async fn expire_stash(&mut self) -> Result<()> {
        let now = Instant::now();
        while let Some((at, _)) = self.stash.front() {
            if *at + STASH_MAX_AGE > now {
                break;
            }
            let (_, event) = self.stash.pop_front().unwrap();
            self.release(&event).await?;
        }
        Ok(())
    }

    async fn on_tab_created(&mut self, done: TabCreated) -> Result<()> {
        match done.result {
            Ok((target_id, moved)) => {
                if let Some(group) = moved {
                    *self.entry.group.lock().unwrap() = group.clone();
                    let callback = self.shared.on_group_changed.lock().unwrap().clone();
                    if let Some(f) = callback {
                        f(&self.entry.id, &group);
                    }
                }
                let check = json!({ "method": "Target.getTargetInfo", "params": { "targetId": target_id } });
                let pending = Pending::VerifyTab {
                    client: done.client,
                    target_id,
                };
                self.send_upstream(check, pending).await.map(drop)
            }
            Err(e) => {
                self.tabs_in_flight -= 1;
                self.forget_stash_if_idle().await?;
                let err = (-32000, format!("creating the tab failed: {e:#}"));
                self.send_client(&reply(&done.client, Err(err)))
            }
        }
    }

    fn on_stray_closed(&mut self, done: StrayClosed) -> Result<()> {
        let mut message = "the new tab was not created in the session's profile".to_string();
        if !done.closed {
            message
                .push_str(" and it could not be closed; a tab may remain open in another profile");
            eprintln!(
                "pegboard: a tab created outside the session's profile could not be closed: {}",
                done.target_id
            );
        }
        self.send_client(&reply(&done.client, Err((-32000, message))))
    }

    /// The bridge created `target_id`; it joins the scope only if it lives in the session's context.
    async fn finish_tab(
        &mut self,
        info: &Value,
        client: ClientRef,
        target_id: String,
    ) -> Result<()> {
        let context = info
            .pointer("/result/targetInfo/browserContextId")
            .and_then(Value::as_str);
        let (in_context, added) = {
            let mut scope = self.entry.scope.lock().unwrap();
            let ok = context == Some(scope.context.as_str());
            let added = ok && scope.targets.insert(target_id.clone());
            (ok, added)
        };
        if added {
            self.shared.target_added(&self.entry, &target_id);
        }
        self.tabs_in_flight -= 1;
        if !in_context {
            self.forget_stash_if_idle().await?;
            // The refusal is sent once the stray tab is verified closed.
            let upstream = self.shared.upstream.clone();
            let tx = self.stray_tx.clone();
            tokio::spawn(async move {
                let closed = close_and_verify(
                    upstream.as_ref(),
                    &target_id,
                    STRAY_CLOSE_BUDGET,
                    STRAY_CLOSE_INTERVAL,
                )
                .await;
                let _ = tx.send(StrayClosed {
                    client,
                    target_id,
                    closed,
                });
            });
            return Ok(());
        }
        // Judge the stashed events again now that the tab is in scope, in arrival order,
        // before the reply (the order Chrome itself uses). Events still dropped are stashed
        // again only while another tab creation is in flight (bounded by `STASH_MAX_AGE`).
        let stashed: Vec<_> = self.stash.drain(..).collect();
        for (at, event) in stashed {
            self.on_browser_event(event, Some(at)).await?;
        }
        self.send_client(&reply(&client, Ok(json!({ "targetId": target_id }))))
    }
}

/// Session and target of a top-level `Target.attachedToTarget` (browser-level auto-attach,
/// or an attach of this connection).
fn auto_attached_session(msg: &Value) -> Option<(String, Option<String>)> {
    if msg.get("sessionId").is_some() || msg["method"] != "Target.attachedToTarget" {
        return None;
    }
    let s = |p: &str| msg.pointer(p).and_then(Value::as_str).map(String::from);
    Some((s("/params/sessionId")?, s("/params/targetInfo/targetId")))
}

/// Scope bookkeeping for an event that passed the filter.
fn track_event(msg: &Value, scope: &mut Scope) {
    let params = msg.get("params").unwrap_or(&Value::Null);
    let str_param = |k: &str| params.get(k).and_then(Value::as_str).map(String::from);
    match msg.get("method").and_then(Value::as_str) {
        Some("Target.attachedToTarget") => {
            if let Some(s) = str_param("sessionId") {
                if let Some(t) = params
                    .pointer("/targetInfo/targetId")
                    .and_then(Value::as_str)
                {
                    scope.session_targets.insert(s.clone(), t.to_string());
                }
                scope.cdp_sessions.insert(s);
            }
        }
        Some("Target.detachedFromTarget") => {
            if let Some(s) = str_param("sessionId") {
                scope.session_targets.remove(&s);
                scope.cdp_sessions.remove(&s);
            }
        }
        Some("Target.targetDestroyed") => {
            if let Some(t) = str_param("targetId") {
                scope.targets.remove(&t);
            }
        }
        _ => {}
    }
}

/// A `targetInfos` listing can show a popup of an own tab before (or without) a
/// `Target.targetCreated` event on this connection, e.g. when the client never enabled
/// target discovery. Such popups are adopted by the same rule as the event: the opener is
/// in scope and the popup lives in the session's context. Returns the adopted targets.
fn adopt_listed_popups(msg: &Value, scope: &mut Scope) -> Vec<String> {
    let mut adopted = Vec::new();
    let Some(infos) = msg.pointer("/result/targetInfos").and_then(Value::as_array) else {
        return adopted;
    };
    loop {
        let mut added = false;
        for info in infos {
            let s = |k: &str| info.get(k).and_then(Value::as_str);
            if let (Some(id), Some(opener), Some(context)) =
                (s("targetId"), s("openerId"), s("browserContextId"))
            {
                if context == scope.context
                    && scope.targets.contains(opener)
                    && !scope.targets.contains(id)
                {
                    scope.targets.insert(id.to_string());
                    adopted.push(id.to_string());
                    added = true;
                }
            }
        }
        // A popup of a popup is adopted once its opener is.
        if !added {
            return adopted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A browser stub that ignores the first `ignore` closeTarget requests (replying success,
    /// like Chrome right after a tab was created) and then really removes the target.
    struct StubBrowser {
        ignore: usize,
        closes: Arc<AtomicUsize>,
        present: bool,
    }

    struct StubConn {
        state: Arc<Mutex<StubBrowser>>,
        replies: VecDeque<String>,
    }

    struct StubUpstream(Arc<Mutex<StubBrowser>>);

    #[async_trait]
    impl Upstream for StubUpstream {
        async fn open(&self) -> Result<Box<dyn UpstreamConn>> {
            Ok(Box::new(StubConn {
                state: self.0.clone(),
                replies: VecDeque::new(),
            }))
        }
    }

    #[async_trait]
    impl UpstreamConn for StubConn {
        async fn send(&mut self, text: String) -> Result<()> {
            let v: Value = serde_json::from_str(&text)?;
            let mut st = self.state.lock().unwrap();
            let reply = match v["method"].as_str().unwrap() {
                "Target.closeTarget" => {
                    let n = st.closes.fetch_add(1, Ordering::SeqCst);
                    if n >= st.ignore {
                        st.present = false;
                    }
                    json!({ "id": v["id"], "result": { "success": true } })
                }
                _ => {
                    let infos = if st.present {
                        json!([{ "targetId": "T1" }, { "targetId": "other" }])
                    } else {
                        json!([{ "targetId": "other" }])
                    };
                    json!({ "id": v["id"], "result": { "targetInfos": infos } })
                }
            };
            self.replies.push_back(reply.to_string());
            Ok(())
        }
        async fn recv(&mut self) -> Option<String> {
            self.replies.pop_front()
        }
    }

    fn stub(ignore: usize) -> (StubUpstream, Arc<AtomicUsize>) {
        let closes = Arc::new(AtomicUsize::new(0));
        let browser = StubBrowser {
            ignore,
            closes: closes.clone(),
            present: true,
        };
        (StubUpstream(Arc::new(Mutex::new(browser))), closes)
    }

    #[tokio::test]
    async fn stray_close_is_repeated_until_the_target_is_gone() {
        let (up, closes) = stub(3);
        let ms = Duration::from_millis(5);
        assert!(close_and_verify(&up, "T1", Duration::from_secs(2), ms).await);
        assert_eq!(
            closes.load(Ordering::SeqCst),
            4,
            "three ignored closes, then one that works"
        );
    }

    #[tokio::test]
    async fn stray_close_gives_up_after_the_budget() {
        let (up, closes) = stub(usize::MAX);
        let ms = Duration::from_millis(5);
        assert!(!close_and_verify(&up, "T1", Duration::from_millis(100), ms).await);
        assert!(closes.load(Ordering::SeqCst) >= 2, "it retried");
    }

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const ID: &str = "s_abcdefgh";

    struct TestEntry(String);

    impl Authorizable for TestEntry {
        fn token(&self) -> &str {
            &self.0
        }
    }

    fn sessions() -> Mutex<HashMap<String, Arc<TestEntry>>> {
        let entry = TestEntry(TOKEN.into());
        Mutex::new(HashMap::from([(ID.to_string(), Arc::new(entry))]))
    }

    fn head(path: &str, extra: &[&str]) -> RequestHead {
        let mut text = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
        );
        for h in extra {
            text.push_str(h);
            text.push_str("\r\n");
        }
        text.push_str("\r\n");
        parse_head(text.as_bytes()).expect("head parses")
    }

    fn status(path: &str, extra: &[&str]) -> Result<(), &'static str> {
        authorize(&sessions(), &head(path, extra)).map(drop)
    }

    fn bearer(token: &str) -> String {
        format!("Authorization: Bearer {token}")
    }

    #[test]
    fn parse_head_lowercases_names_and_rejects_garbage() {
        let h = head("/s/x", &["X-Custom: Value"]);
        assert_eq!(h.method, "GET");
        assert_eq!(h.path, "/s/x");
        assert_eq!(h.single("x-custom"), Some("Value"));
        assert!(parse_head(b"not http at all\r\n\r\n").is_none());
        assert!(
            parse_head(b"GET / HTTP/1.1\r\nHost: x\r\n").is_none(),
            "incomplete head"
        );
    }

    #[test]
    fn correct_token_is_accepted() {
        let path = format!("/s/{ID}");
        assert_eq!(status(&path, &[&bearer(TOKEN)]), Ok(()));
    }

    #[test]
    fn missing_authorization_is_401() {
        assert_eq!(status(&format!("/s/{ID}"), &[]), Err("401 Unauthorized"));
    }

    #[test]
    fn two_authorization_headers_are_401() {
        let path = format!("/s/{ID}");
        let good = bearer(TOKEN);
        assert_eq!(status(&path, &[&good, &good]), Err("401 Unauthorized"));
        assert_eq!(
            status(&path, &[&good, "Authorization: Bearer wrong"]),
            Err("401 Unauthorized")
        );
    }

    #[test]
    fn wrong_scheme_is_401() {
        let path = format!("/s/{ID}");
        for h in [
            format!("Authorization: Basic {TOKEN}"),
            format!("Authorization: bearer {TOKEN}"),
            format!("Authorization: {TOKEN}"),
            format!("Authorization: Bearer  {TOKEN}"),
        ] {
            assert_eq!(status(&path, &[&h]), Err("401 Unauthorized"), "{h}");
        }
    }

    #[test]
    fn wrong_token_of_same_or_other_length_is_401() {
        let path = format!("/s/{ID}");
        let mut same_len = TOKEN.to_string();
        same_len.replace_range(63.., "0");
        assert_eq!(same_len.len(), TOKEN.len());
        for t in [same_len.as_str(), &TOKEN[..63], &format!("{TOKEN}0"), ""] {
            assert_eq!(status(&path, &[&bearer(t)]), Err("401 Unauthorized"), "{t}");
        }
    }

    #[test]
    fn unknown_or_malformed_session_path_is_401() {
        let good = bearer(TOKEN);
        for path in [
            "/s/s_unknown00".to_string(),
            format!("/s/{ID}/"),
            format!("/s/{ID}/x"),
            format!("/s/{ID}?a=1"),
            format!("/s/{ID}#f"),
            format!("/x/{ID}"),
            format!("/s//{ID}"),
            "/".to_string(),
        ] {
            assert_eq!(status(&path, &[&good]), Err("401 Unauthorized"), "{path}");
        }
    }

    #[test]
    fn plain_http_is_404_whatever_the_token() {
        let text = format!(
            "GET /s/{ID} HTTP/1.1\r\nHost: x\r\n{}\r\n\r\n",
            bearer(TOKEN)
        );
        let h = parse_head(text.as_bytes()).unwrap();
        assert_eq!(authorize(&sessions(), &h).map(drop), Err("404 Not Found"));
    }

    #[test]
    fn malformed_upgrade_is_400_only_after_auth() {
        let text = format!(
            "GET /s/{ID} HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n{}\r\n\r\n",
            bearer(TOKEN)
        );
        let h = parse_head(text.as_bytes()).unwrap();
        assert_eq!(authorize(&sessions(), &h).map(drop), Err("400 Bad Request"));
        let text = format!("GET /s/{ID} HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\n\r\n");
        let h = parse_head(text.as_bytes()).unwrap();
        assert_eq!(
            authorize(&sessions(), &h).map(drop),
            Err("401 Unauthorized")
        );
    }

    /// A bridge for proxy tests that never make tabs.
    struct NoTabs;

    #[async_trait]
    impl TabBridge for NoTabs {
        async fn create_group(&self, _: &str, _: &str) -> Result<(GroupId, String)> {
            bail!("no tabs here")
        }
        async fn create_tab(
            &self,
            _: &GroupId,
            _: &str,
            _: &str,
            _: &str,
        ) -> Result<(String, Option<GroupId>)> {
            bail!("no tabs here")
        }
        async fn add_to_group(&self, _: &GroupId, _: &str) -> Result<()> {
            bail!("no tabs here")
        }
        async fn members(&self, _: &GroupId) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
        async fn close_targets(&self, _: &[String]) -> Result<()> {
            Ok(())
        }
        async fn ungroup_targets(&self, _: &[String]) -> Result<()> {
            Ok(())
        }
        async fn ungroup(&self, _: &GroupId) -> Result<()> {
            Ok(())
        }
        async fn follow_activity(self: Arc<Self>, _: crate::bridge::ActivityFn) {}
    }

    /// A browser connection whose queue is never empty once the proxy starts closing it (it
    /// turns auto-attach off): like a link virtual connection that queued what the browser
    /// sent without bound, `recv` is ready at once every time, and each message costs time to
    /// handle. It never answers.
    struct FloodUpstream {
        per_message: Duration,
        messages: usize,
    }

    struct FloodConn {
        per_message: Duration,
        messages: usize,
        left: usize,
    }

    #[async_trait]
    impl Upstream for FloodUpstream {
        async fn open(&self) -> Result<Box<dyn UpstreamConn>> {
            Ok(Box::new(FloodConn {
                per_message: self.per_message,
                messages: self.messages,
                left: 0,
            }))
        }
    }

    #[async_trait]
    impl UpstreamConn for FloodConn {
        async fn send(&mut self, text: String) -> Result<()> {
            let v: Value = serde_json::from_str(&text)?;
            if v["method"] == "Target.setAutoAttach" && v["params"]["autoAttach"] == false {
                self.left = self.messages;
            }
            Ok(())
        }

        async fn recv(&mut self) -> Option<String> {
            if self.left == 0 {
                return std::future::pending().await;
            }
            self.left -= 1;
            // Time spent handling the message, without giving the runtime a turn.
            std::thread::sleep(self.per_message);
            Some(json!({"method": "Runtime.consoleAPICalled", "params": {}}).to_string())
        }
    }

    /// Closing a client connection reads its upstream for a bounded time only, also when the
    /// upstream always has a message ready (a deadline that is checked only while `recv`
    /// waits would never be reached).
    #[tokio::test]
    async fn unregister_ends_the_upstream_while_its_queue_is_full() {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;

        // 3 s of messages, against a drain of 0.5 s.
        let upstream = FloodUpstream {
            per_message: Duration::from_millis(20),
            messages: 150,
        };
        let proxy = ProxyServer::start(Arc::new(upstream)).await.unwrap();
        let id = SessionId("s_queuefull".into());
        let endpoint = proxy.register(&id, "C1", GroupId(1), Arc::new(NoTabs), Vec::new());
        let mut req = endpoint.url.as_str().into_client_request().unwrap();
        let auth = format!("Bearer {}", endpoint.token);
        req.headers_mut()
            .insert("Authorization", auth.parse().unwrap());
        let (_ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        assert_eq!(proxy.open_connections(), 1);

        let at = Instant::now();
        proxy.unregister(&id);
        while proxy.open_connections() != 0 {
            assert!(at.elapsed() < Duration::from_secs(10), "never closed");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let took = at.elapsed();
        assert!(
            took < Duration::from_millis(1500),
            "the upstream was still open {took:?} after unregister"
        );
    }

    /// A browser connection the test plays: what the proxy sends comes out of `sent`, what
    /// the test puts in `inject` is what the browser says.
    struct ScriptedUpstream {
        conns: Mutex<
            Vec<(
                mpsc::UnboundedSender<Value>,
                mpsc::UnboundedReceiver<String>,
            )>,
        >,
    }

    struct ScriptedConn {
        sent: mpsc::UnboundedSender<Value>,
        inject: mpsc::UnboundedReceiver<String>,
    }

    #[async_trait]
    impl Upstream for ScriptedUpstream {
        async fn open(&self) -> Result<Box<dyn UpstreamConn>> {
            let (sent, inject) = self.conns.lock().unwrap().pop().expect("one connection");
            Ok(Box::new(ScriptedConn { sent, inject }))
        }
    }

    #[async_trait]
    impl UpstreamConn for ScriptedConn {
        async fn send(&mut self, text: String) -> Result<()> {
            let _ = self.sent.send(serde_json::from_str(&text)?);
            Ok(())
        }
        async fn recv(&mut self) -> Option<String> {
            self.inject.recv().await
        }
    }

    type Ws = WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

    struct CheckRig {
        proxy: ProxyServer,
        id: SessionId,
        ws: Ws,
        sent: mpsc::UnboundedReceiver<Value>,
        inject: mpsc::UnboundedSender<String>,
        file: PathBuf,
        _dir: tempfile::TempDir,
    }

    impl CheckRig {
        async fn start() -> CheckRig {
            use tokio_tungstenite::tungstenite::client::IntoClientRequest;
            let (sent_tx, sent) = mpsc::unbounded_channel();
            let (inject, inject_rx) = mpsc::unbounded_channel();
            let upstream = ScriptedUpstream {
                conns: Mutex::new(vec![(sent_tx, inject_rx)]),
            };
            let proxy = ProxyServer::start(Arc::new(upstream)).await.unwrap();
            let id = SessionId("s_uploadck".into());
            let endpoint =
                proxy.register(&id, "C1", GroupId(1), Arc::new(NoTabs), vec!["T1".into()]);
            let mut req = endpoint.url.as_str().into_client_request().unwrap();
            let auth = format!("Bearer {}", endpoint.token);
            req.headers_mut()
                .insert("Authorization", auth.parse().unwrap());
            let (ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().canonicalize().unwrap().join("ok.txt");
            std::fs::write(&file, "ok").unwrap();
            let mut rig = CheckRig {
                proxy,
                id,
                ws,
                sent,
                inject,
                file,
                _dir: dir,
            };
            // The client's own session on the tab.
            rig.client(json!({ "id": 1, "method": "Target.attachToTarget",
                               "params": { "targetId": "T1", "flatten": true } }))
                .await;
            let m = rig.browser_gets("Target.attachToTarget").await;
            rig.answer(&m, json!({ "sessionId": "S1" }));
            assert_eq!(rig.client_gets().await["result"]["sessionId"], "S1");
            rig
        }

        fn open_window(&self) {
            self.proxy.set_upload_window(
                &self.id,
                Some(filter::UploadWindow {
                    files: vec![self.file.clone()],
                    target: "T1".into(),
                    origin: "https://a.test".into(),
                }),
            );
        }

        async fn client(&mut self, v: Value) {
            self.ws.send(Message::text(v.to_string())).await.unwrap();
        }

        async fn client_gets(&mut self) -> Value {
            loop {
                let m = tokio::time::timeout(Duration::from_secs(3), self.ws.next())
                    .await
                    .expect("the client got nothing within 3 s")
                    .unwrap()
                    .unwrap();
                if let Message::Text(t) = m {
                    return serde_json::from_str(&t).unwrap();
                }
            }
        }

        /// Nothing reaches the client for a moment.
        async fn client_quiet(&mut self) {
            if let Ok(Some(Ok(Message::Text(t)))) =
                tokio::time::timeout(Duration::from_millis(200), self.ws.next()).await
            {
                panic!("the client got {t}");
            }
        }

        async fn browser_gets(&mut self, method: &str) -> Value {
            let m = tokio::time::timeout(Duration::from_secs(3), self.sent.recv())
                .await
                .expect("the browser got nothing within 3 s")
                .unwrap();
            assert_eq!(m["method"], method, "{m}");
            m
        }

        fn answer(&self, request: &Value, result: Value) {
            let mut r = json!({ "id": request["id"], "result": result });
            if let Some(s) = request.get("sessionId") {
                r["sessionId"] = s.clone();
            }
            self.inject.send(r.to_string()).unwrap();
        }

        fn event(&self, v: Value) {
            self.inject.send(v.to_string()).unwrap();
        }

        async fn set_files(&mut self, id: u64) {
            let file = self.file.display().to_string();
            self.client(
                json!({ "id": id, "method": "DOM.setFileInputFiles", "sessionId": "S1",
                                "params": { "nodeId": 5, "files": [file] } }),
            )
            .await;
        }

        /// Up to the node's description: the world (its creation event is not the
        /// client's), then `describeNode`. The world's name and the describe request.
        async fn until_describe(&mut self, context: i64) -> (String, Value) {
            let w = self.browser_gets("Page.createIsolatedWorld").await;
            let world = w["params"]["worldName"].as_str().unwrap().to_string();
            assert!(
                world.starts_with(filter::UPLOAD_WORLD_PREFIX)
                    && world.len() == filter::UPLOAD_WORLD_PREFIX.len() + 32,
                "{world}"
            );
            self.event(
                json!({ "method": "Runtime.executionContextCreated", "sessionId": "S1",
                "params": { "context": { "id": context, "uniqueId": "u-x", "name": world,
                                         "origin": "https://a.test" } } }),
            );
            self.answer(&w, json!({ "executionContextId": context }));
            let d = self.browser_gets("DOM.describeNode").await;
            assert_eq!(d["params"], json!({ "nodeId": 5 }));
            (world, d)
        }
    }

    fn file_input(kind: &str) -> Value {
        json!({ "node": { "nodeId": 5, "backendNodeId": 77, "nodeType": 1, "nodeName": "INPUT",
                          "localName": "input", "attributes": ["id", "f", "type", kind] } })
    }

    /// The proxy's upload check (security review of the upload window): a fresh world of a
    /// random name, whose context the client neither hears of nor reaches, before or after;
    /// the node must be an `<input type=file>` by the DOM; the node object's group is
    /// released after the call that uses it.
    #[tokio::test]
    async fn the_upload_check_world_is_hidden_and_out_of_reach() {
        let mut r = CheckRig::start().await;
        r.open_window();
        r.set_files(2).await;
        let (world, d) = r.until_describe(42).await;
        // While the check runs, no call naming a context or object goes through.
        r.client(
            json!({ "id": 3, "method": "Runtime.evaluate", "sessionId": "S1",
                         "params": { "expression": "1", "contextId": 42 } }),
        )
        .await;
        let e = r.client_gets().await;
        assert_eq!(e["id"], 3);
        assert!(
            e["error"]["message"]
                .as_str()
                .unwrap()
                .contains("pegboard's own"),
            "{e}"
        );
        r.answer(&d, file_input("File"));
        let resolve = r.browser_gets("DOM.resolveNode").await;
        assert_eq!(
            resolve["params"],
            json!({ "backendNodeId": 77, "executionContextId": 42, "objectGroup": world })
        );
        r.answer(&resolve, json!({ "object": { "objectId": "-9.42.1" } }));
        let check = r.browser_gets("Runtime.callFunctionOn").await;
        r.answer(
            &check,
            json!({ "result": { "type": "boolean", "value": true } }),
        );
        let set = r.browser_gets("DOM.setFileInputFiles").await;
        assert_eq!(set["params"]["objectId"], "-9.42.1");
        let release = r.browser_gets("Runtime.releaseObjectGroup").await;
        assert_eq!(release["params"], json!({ "objectGroup": world }));
        r.answer(&set, json!({}));
        let ok = r.client_gets().await;
        assert_eq!(
            (ok["id"].clone(), ok["result"].clone()),
            (json!(2), json!({}))
        );
        // Afterwards the world's context and objects stay the proxy's; its events are not
        // the client's.
        for (n, params) in [
            json!({ "expression": "1", "contextId": 42 }),
            json!({ "expression": "1", "uniqueContextId": "u-x" }),
        ]
        .into_iter()
        .enumerate()
        {
            let id = 10 + n as u64;
            r.client(
                json!({ "id": id, "method": "Runtime.evaluate", "sessionId": "S1",
                             "params": params }),
            )
            .await;
            let e = r.client_gets().await;
            assert!(
                e["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("pegboard's own"),
                "{e}"
            );
        }
        r.client(
            json!({ "id": 12, "method": "Runtime.callFunctionOn", "sessionId": "S1",
                         "params": { "functionDeclaration": "f", "objectId": "-9.42.3" } }),
        )
        .await;
        assert!(r.client_gets().await["error"].is_object());
        r.event(json!({ "method": "Runtime.executionContextDestroyed", "sessionId": "S1",
                        "params": { "executionContextId": 42, "executionContextUniqueId": "u-x" } }));
        r.client_quiet().await;
        // The main world's context is the client's.
        r.client(
            json!({ "id": 13, "method": "Runtime.evaluate", "sessionId": "S1",
                         "params": { "expression": "1", "contextId": 1 } }),
        )
        .await;
        r.browser_gets("Runtime.evaluate").await;
    }

    /// A node that is not an `<input type=file>` by the DOM is refused, whatever a script
    /// in any world would answer.
    #[tokio::test]
    async fn the_upload_check_reads_the_node_from_the_dom() {
        let mut r = CheckRig::start().await;
        r.open_window();
        r.set_files(2).await;
        let (_, d) = r.until_describe(42).await;
        r.answer(&d, file_input("text"));
        let e = r.client_gets().await;
        assert_eq!(e["id"], 2);
        assert!(
            e["error"]["message"]
                .as_str()
                .unwrap()
                .contains("not in the page"),
            "{e}"
        );
        // The check is over: the client's other calls go again.
        r.client(
            json!({ "id": 3, "method": "Runtime.evaluate", "sessionId": "S1",
                         "params": { "expression": "1", "contextId": 1 } }),
        )
        .await;
        r.browser_gets("Runtime.evaluate").await;
    }

    /// A check begun under a window does not forward once that window closed (the command
    /// ended): the window generation.
    #[tokio::test]
    async fn the_upload_check_does_not_outlive_its_window() {
        let mut r = CheckRig::start().await;
        r.open_window();
        r.set_files(2).await;
        let (world, d) = r.until_describe(42).await;
        r.answer(&d, file_input("file"));
        let resolve = r.browser_gets("DOM.resolveNode").await;
        r.answer(&resolve, json!({ "object": { "objectId": "-9.42.1" } }));
        let check = r.browser_gets("Runtime.callFunctionOn").await;
        // The command ends while the check runs.
        r.proxy.set_upload_window(&r.id, None);
        r.answer(
            &check,
            json!({ "result": { "type": "boolean", "value": true } }),
        );
        let release = r.browser_gets("Runtime.releaseObjectGroup").await;
        assert_eq!(release["params"], json!({ "objectGroup": world }));
        let e = r.client_gets().await;
        assert!(
            e["error"]["message"]
                .as_str()
                .unwrap()
                .contains("not in the page"),
            "{e}"
        );
        tokio::time::timeout(Duration::from_millis(200), r.sent.recv())
            .await
            .expect_err("nothing more reaches the browser");
    }
}
