//! Phase 5 gates G3, G5 and G7 (phase 5 design, "위험과 측정할 것", G3, G5
//! and G7): measurements, not checks. Each test prints one-line results starting with `GATE `
//! (`grep '^GATE '` collects them) and passes as long as it could measure; only a failed
//! measurement panics.
//!
//! Shared browser: every test uses the binary's one browser (stock Chrome, or the fork with
//! `PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>` and `PEGBOARD_TEST_HOOKS=1`) and closes the tabs
//! it opened. G3 leaves a cookie and a service worker in the human profile of that browser
//! (nothing else in this binary reads them).
//!
//! `cargo test -p pegboard-core --test e2e_gates5 -- --ignored --test-threads=1 --nocapture`
mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use pegboard_core::cdp::{page_targets, CdpConn, CdpEvent};
use pegboard_core::proxy::server::Endpoint;
use pegboard_protocol::{ActionClass, SessionInfo, SessionPolicy};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

fn gate(name: &str, what: &str, v: Value) {
    eprintln!("GATE {name} {what}: {v}");
}

fn nonce() -> String {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{n:x}")
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let i = ((p / 100.0) * (sorted.len() - 1) as f64).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

fn excerpt(v: &Value, max: usize) -> String {
    let s = v.to_string();
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...({} bytes)", &s[..end], s.len())
}

// ---- a loopback test server that counts every request it gets ----

/// The gates' own pages on `127.0.0.1:<port>`. Every request line is kept (`hits`), so a test
/// can tell whether a request reached the server.
struct Server {
    port: u16,
    hits: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    async fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(Mutex::new(Vec::new()));
        let seen = hits.clone();
        let task = tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                tokio::spawn(serve(sock, seen.clone()));
            }
        });
        Server { port, hits, task }
    }

    fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn count(&self) -> usize {
        self.hits.lock().unwrap().len()
    }

    fn since(&self, n: usize) -> Vec<String> {
        self.hits.lock().unwrap()[n..].to_vec()
    }
}

const SW_PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>sw-setup</title><p>sw setup</p><script>
navigator.serviceWorker.register('/sw/sw.js', { scope: '/sw/' })
  .then(() => navigator.serviceWorker.ready)
  .then(() => { document.title = 'sw-ready'; })
  .catch((e) => { document.title = 'sw-failed ' + e; });
</script>"#;

/// Answers every navigation under `/sw/target` itself.
const SW_SCRIPT: &str = r#"self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));
self.addEventListener('fetch', (e) => {
  if (new URL(e.request.url).pathname.startsWith('/sw/target')) {
    e.respondWith(new Response('<!doctype html><title>from-sw</title><p>SW-ANSWERED</p>',
      { headers: { 'content-type': 'text/html' } }));
  }
});"#;

fn long_page() -> String {
    let mut body = String::from(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>g7-long</title>\
         <style>body{font:16px/1.5 sans-serif;max-width:60em;margin:2em auto}\
         .box{height:40px;margin:8px 0}</style></head><body><h1>A long article</h1>",
    );
    for i in 0..400 {
        body.push_str(&format!(
            "<h2>Section {i}</h2><p>Paragraph {i}. The quick brown fox jumps over the lazy dog, \
             again and again, so that the page has enough plain text to scroll through for a \
             while. Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod \
             tempor incididunt ut labore et dolore magna aliqua.</p>\
             <div class=\"box\" style=\"background:hsl({},60%,80%)\"></div>",
            (i * 37) % 360
        ));
    }
    body.push_str("</body></html>");
    body
}

async fn serve(mut sock: TcpStream, hits: Arc<Mutex<Vec<String>>>) {
    let mut buf = vec![0u8; 16384];
    let Ok(n) = sock.read(&mut buf).await else {
        return;
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let line = req.lines().next().unwrap_or("").to_string();
    let host = req
        .lines()
        .find_map(|l| {
            l.to_ascii_lowercase()
                .strip_prefix("host:")
                .map(|h| h.trim().to_string())
        })
        .unwrap_or_default();
    let has_cookie = req
        .lines()
        .any(|l| l.to_ascii_lowercase().starts_with("cookie:"));
    hits.lock()
        .unwrap()
        .push(format!("{line} host={host} cookie={has_cookie}"));
    let path = line
        .split(' ')
        .nth(1)
        .and_then(|p| p.split('?').next())
        .unwrap_or("/")
        .to_string();
    let (ctype, body) = match path.as_str() {
        "/sw/page" => ("text/html", SW_PAGE.to_string()),
        "/sw/sw.js" => ("application/javascript", SW_SCRIPT.to_string()),
        "/g7/long" => ("text/html", long_page()),
        _ => (
            "text/html",
            "<!doctype html><title>from-server</title><p>SERVER-ANSWERED</p>".to_string(),
        ),
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: {ctype}\r\ncache-control: no-store\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = sock.write_all(head.as_bytes()).await;
    let _ = sock.write_all(body.as_bytes()).await;
    let _ = sock.shutdown().await;
}

// ---- G3 ----

/// Opens an `about:blank` window in the human profile as the daemon would: first
/// `Target.createTarget` naming the human context (new window); when the browser refuses that
/// or puts it elsewhere, a `window.open` popup from the human tab. Returns the target and how it
/// was opened.
async fn open_human_blank(
    conn: &CdpConn,
    human_ctx: &str,
    human_session: &str,
) -> (String, &'static str) {
    let created = conn
        .send(
            "Target.createTarget",
            json!({ "url": "about:blank", "browserContextId": human_ctx, "newWindow": true }),
            None,
        )
        .await;
    match created {
        Ok(r) => {
            let id = r["targetId"].as_str().unwrap_or_default().to_string();
            if !id.is_empty() && common::context_of(conn, &id).await == human_ctx {
                return (id, "Target.createTarget(browserContextId, newWindow)");
            }
            let _ = conn
                .send("Target.closeTarget", json!({ "targetId": id }), None)
                .await;
        }
        Err(e) => eprintln!("G3: Target.createTarget in the human context failed: {e:#}"),
    }
    let before: Vec<String> = page_targets(conn)
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.target_id)
        .collect();
    conn.send(
        "Runtime.evaluate",
        json!({ "expression": "void window.open('about:blank', '_blank', 'popup,noopener')",
                "userGesture": true }),
        Some(human_session),
    )
    .await
    .expect("window.open in the human tab failed");
    let mut found = None;
    for _ in 0..50 {
        found = page_targets(conn).await.unwrap().into_iter().find(|t| {
            !before.contains(&t.target_id) && t.browser_context_id.as_deref() == Some(human_ctx)
        });
        if found.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let t = found.expect("G3: could not open a window in the human profile (measurement failed)");
    (t.target_id, "window.open popup from the human tab")
}

const FULFILLED: &str = "<!doctype html><meta charset=\"utf-8\"><title>pegboard-fulfilled</title>\
<p>FULFILLED</p><img src=\"/g3/sub.png\"><script src=\"/g3/sub.js\"></script>\
<link rel=\"stylesheet\" href=\"/g3/sub.css\">";

/// One interception run, as the daemon would do it: a fresh `about:blank` window in the human
/// profile, `Fetch.enable` (every URL, request stage), optionally the service-worker bypass,
/// the cache off, then the navigation. The first GET document is fulfilled with fixed bytes;
/// every other paused request is failed.
// The arguments are what differs between the runs; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
async fn intercept_run(
    conn: &CdpConn,
    q: &mut mpsc::UnboundedReceiver<CdpEvent>,
    server: &Server,
    human_ctx: &str,
    human_session: &str,
    label: &str,
    url: &str,
    bypass: bool,
) -> Value {
    let (target, opened_by) = open_human_blank(conn, human_ctx, human_session).await;
    let s = conn.attach(&target).await.expect("G3: attach failed");
    let mut setup = BTreeMap::new();
    for (method, params) in [
        ("Page.enable", json!({})),
        ("Network.enable", json!({})),
        (
            "Fetch.enable",
            json!({ "patterns": [{ "urlPattern": "*", "requestStage": "Request" }] }),
        ),
    ] {
        let r = conn.send(method, params, Some(&s)).await;
        setup.insert(
            method.to_string(),
            json!(r
                .map(|_| "ok".to_string())
                .unwrap_or_else(|e| format!("{e:#}"))),
        );
    }
    if bypass {
        let r = conn
            .send(
                "Network.setBypassServiceWorker",
                json!({ "bypass": true }),
                Some(&s),
            )
            .await;
        setup.insert(
            "Network.setBypassServiceWorker".into(),
            json!(r
                .map(|_| "ok".to_string())
                .unwrap_or_else(|e| format!("{e:#}"))),
        );
    }
    let r = conn
        .send(
            "Network.setCacheDisabled",
            json!({ "cacheDisabled": true }),
            Some(&s),
        )
        .await;
    setup.insert(
        "Network.setCacheDisabled".into(),
        json!(r
            .map(|_| "ok".to_string())
            .unwrap_or_else(|e| format!("{e:#}"))),
    );

    // Anything the server got from here on reached it past the interception.
    let hits_before = server.count();
    // `Page.navigate` answers only once the paused document request is settled: keep it in
    // the background and handle the events meanwhile.
    let nav = tokio::spawn(conn.send_now("Page.navigate", json!({ "url": url }), Some(&s)));
    let mut document: Option<Value> = None;
    let mut failed = Vec::new();
    let mut will_be_sent = 0u32;
    let mut extra_info_cookie = 0u32;
    let mut extra_info = 0u32;
    let mut loaded_at: Option<Instant> = None;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if loaded_at.is_some_and(|t| t.elapsed() > Duration::from_millis(2000)) {
            break;
        }
        let e = match tokio::time::timeout(Duration::from_millis(200), q.recv()).await {
            Ok(Some(e)) => e,
            Ok(None) => panic!("G3: the daemon-side connection closed (measurement failed)"),
            Err(_) => continue,
        };
        if e.session_id.as_deref() != Some(s.as_str()) {
            continue;
        }
        match e.method.as_str() {
            "Fetch.requestPaused" => {
                let p = &e.params;
                let id = p["requestId"].as_str().unwrap_or_default().to_string();
                let rtype = p["resourceType"].as_str().unwrap_or_default();
                let method = p["request"]["method"].as_str().unwrap_or_default();
                if document.is_none() && rtype == "Document" && method == "GET" {
                    let headers = p["request"]["headers"].clone();
                    let cookie = headers
                        .as_object()
                        .map(|h| h.keys().any(|k| k.eq_ignore_ascii_case("cookie")))
                        .unwrap_or(false);
                    document = Some(json!({
                        "url": p["request"]["url"],
                        "headerNames": headers.as_object().map(|h| h.keys().cloned().collect::<Vec<_>>()),
                        "cookieHeader": cookie,
                    }));
                    let body = data_encoding::BASE64.encode(FULFILLED.as_bytes());
                    tokio::spawn(conn.send_now(
                        "Fetch.fulfillRequest",
                        json!({ "requestId": id, "responseCode": 200,
                                "responseHeaders": [{ "name": "content-type", "value": "text/html; charset=utf-8" }],
                                "body": body }),
                        Some(&s),
                    ));
                } else {
                    failed.push(json!({ "url": p["request"]["url"], "type": rtype }));
                    tokio::spawn(conn.send_now(
                        "Fetch.failRequest",
                        json!({ "requestId": id, "errorReason": "BlockedByClient" }),
                        Some(&s),
                    ));
                }
            }
            "Network.requestWillBeSent" => will_be_sent += 1,
            "Network.requestWillBeSentExtraInfo" => {
                extra_info += 1;
                if e.params["headers"]
                    .as_object()
                    .is_some_and(|h| h.keys().any(|k| k.eq_ignore_ascii_case("cookie")))
                {
                    extra_info_cookie += 1;
                }
            }
            "Page.loadEventFired" => {
                loaded_at.get_or_insert_with(Instant::now);
            }
            _ => {}
        }
    }
    let nav = match tokio::time::timeout(Duration::from_secs(5), nav).await {
        Ok(Ok(Ok(v))) => v,
        Ok(Ok(Err(e))) => json!({ "error": format!("{e:#}") }),
        Ok(Err(e)) => json!({ "error": format!("{e}") }),
        Err(_) => json!({ "error": "Page.navigate did not answer" }),
    };
    let page = conn
        .evaluate(
            &s,
            "document.title + ' | ' + (document.body ? document.body.innerText.slice(0, 60) : '')",
        )
        .await
        .map(|v| v.as_str().unwrap_or_default().to_string())
        .unwrap_or_else(|e| format!("evaluate failed: {e:#}"));
    let reached = server.since(hits_before);
    json!({
        "run": label,
        "url": url,
        "openedBy": opened_by,
        "target": target,
        "setup": setup,
        "navigate": nav,
        "serverRequests": reached.len(),
        "serverRequestLines": reached,
        "pausedDocument": document,
        "pausedOtherFailed": failed,
        "requestWillBeSent": will_be_sent,
        "extraInfo": extra_info,
        "extraInfoWithCookie": extra_info_cookie,
        "page": page,
    })
}

/// Bytes of the human profile's history database files (`History`, its journal or WAL).
fn history_bytes(udd: &std::path::Path) -> Option<Vec<u8>> {
    let dir = udd.join("Default");
    let mut all = Vec::new();
    let mut any = false;
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name == "History" || name.starts_with("History-") {
            if let Ok(b) = std::fs::read(e.path()) {
                any = true;
                all.extend_from_slice(&b);
            }
        }
    }
    any.then_some(all)
}

fn contains(hay: &[u8], needle: &str) -> bool {
    let n = needle.as_bytes();
    hay.windows(n.len()).any(|w| w == n)
}

#[test]
#[ignore]
fn g3_interception_gaps() {
    common::run(async {
        let sh = common::shared();
        let b = &sh.browser;
        let human_ctx = common::human_context(b).await;
        let scope = common::PageScope::begin(&b.conn).await;
        let server = Server::start().await;
        let token = nonce();
        // The daemon's own connection to the browser.
        let (conn, mut q) = CdpConn::over_queued(&b.link)
            .await
            .expect("G3: no daemon-side connection");

        // A human tab on an http page, the opener of the fallback popup.
        let human_target = page_targets(&conn)
            .await
            .unwrap()
            .into_iter()
            .find(|t| t.browser_context_id.as_deref() == Some(human_ctx.as_str()))
            .expect("G3: no human page (measurement failed)")
            .target_id;
        let human_session = conn.attach(&human_target).await.unwrap();
        conn.navigate(&human_session, &format!("{}/opener", sh.fixture.origin))
            .await
            .expect("G3: the human tab did not load");

        // Named origin: a reserved `.test` name the shared browser maps to loopback
        // (`PEGBOARD_TEST_BROWSER_HOST_RULES`, `test_host_rules`), on this server's port.
        let named = format!("http://{}:{}", common::PUBLIC_NAME, server.port);
        // A cookie in the human profile for that origin, planted without a request.
        let planted = conn
            .send(
                "Network.setCookie",
                json!({ "name": "g3", "value": "planted", "url": format!("{named}/") }),
                Some(&human_session),
            )
            .await
            .map(|r| r["success"].clone())
            .unwrap_or_else(|e| json!(format!("{e:#}")));
        // Control: a request the browser sends normally carries it.
        let hits = server.count();
        conn.navigate(&human_session, &format!("{named}/g3/control-{token}"))
            .await
            .expect("G3: the control page did not load");
        let control_lines = server.since(hits);
        gate(
            "G3",
            "cookie-control",
            json!({ "planted": planted, "normalRequestLines": control_lines }),
        );

        let named_run = intercept_run(
            &conn,
            &mut q,
            &server,
            &human_ctx,
            &human_session,
            "named-origin, bypass on",
            &format!("{named}/g3/intercepted-{token}"),
            true,
        )
        .await;
        gate("G3", "intercept", named_run);

        // Service worker on the loopback origin (an http name mapped to loopback is not a
        // secure context, 127.0.0.1 is), registered by a normal visit.
        let origin = server.origin();
        let (setup_target, _) = open_human_blank(&conn, &human_ctx, &human_session).await;
        let setup = conn.attach(&setup_target).await.unwrap();
        conn.navigate(&setup, &format!("{origin}/sw/page?h=ctl-{token}"))
            .await
            .expect("G3: the service worker page did not load");
        let mut sw_ready = false;
        for _ in 0..50 {
            let t = conn.evaluate(&setup, "document.title").await;
            if t.as_ref().ok().and_then(Value::as_str) == Some("sw-ready") {
                sw_ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let hits = server.count();
        let _ = conn
            .navigate(&setup, &format!("{origin}/sw/target-check-{token}"))
            .await;
        let sw_title = conn
            .evaluate(&setup, "document.title")
            .await
            .unwrap_or(Value::Null);
        let sw_answers = sw_title == json!("from-sw");
        gate(
            "G3",
            "sw-setup",
            json!({ "registered": sw_ready, "workerAnswersNavigation": sw_answers,
                    "title": sw_title, "serverRequestLines": server.since(hits) }),
        );
        if !sw_answers {
            gate(
                "G3",
                "sw",
                json!({ "measured": false,
                        "reason": "the service worker did not take over navigations on the loopback origin; the bypass cannot be measured" }),
            );
        } else {
            for (label, bypass) in [
                ("sw-origin, bypass on", true),
                ("sw-origin, bypass off (control)", false),
            ] {
                let mut run = intercept_run(
                    &conn,
                    &mut q,
                    &server,
                    &human_ctx,
                    &human_session,
                    label,
                    &format!(
                        "{origin}/sw/target-{}-{token}",
                        if bypass { "on" } else { "off" }
                    ),
                    bypass,
                )
                .await;
                let page = run["page"].as_str().unwrap_or_default().to_string();
                run["answeredBy"] = json!(if page.starts_with("pegboard-fulfilled") {
                    "interception (fulfilled)"
                } else if page.starts_with("from-sw") {
                    "service worker"
                } else if page.starts_with("from-server") {
                    "server"
                } else {
                    "unknown"
                });
                gate("G3", "sw", run);
            }
        }

        // History: the profile's history database, read as bytes (CDP has no history domain).
        // The control is the service-worker page, visited normally; Chrome writes the database
        // some seconds after a visit.
        let udd = &sh.env.paths.chrome_udd;
        let control = format!("ctl-{token}");
        let mut seen = None;
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(30) {
            if let Some(bytes) = history_bytes(udd) {
                if contains(&bytes, &control) {
                    seen = Some(bytes);
                    break;
                }
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        match seen {
            Some(bytes) => gate(
                "G3",
                "history",
                json!({
                    "measured": true,
                    "method": "bytes of <profile>/History* after the control visit appeared",
                    "controlVisitAfterSecs": started.elapsed().as_secs(),
                    "interceptedNamedInHistory": contains(&bytes, &format!("intercepted-{token}")),
                    "interceptedSwBypassInHistory": contains(&bytes, &format!("target-on-{token}")),
                    "swControlInHistory": contains(&bytes, &format!("target-off-{token}")),
                }),
            ),
            None => gate(
                "G3",
                "history",
                json!({ "measured": false,
                        "reason": "not measurable: the normal control visit did not appear in the profile's History files within 30 s (CDP has no history domain)" }),
            ),
        }
        gate(
            "G3",
            "not-measured",
            json!({
                "historyDelete": "no CDP method deletes history entries; needs the fork's own hook or chrome://history by a person",
                "sessionRestore": "needs the shared browser closed and started again with the same profile, which would end every other test of this binary; measure by hand on the test machine",
                "https": "no test CA or https loopback server exists in this crate's tests; the named origin is plain http mapped to loopback by host rules, so TLS, HSTS and certificate-related request headers are not covered",
            }),
        );

        conn.close();
        scope.finish(&b.conn).await;
        if let Ok(s) = b.conn.attach(&human_target).await {
            let _ = b.conn.navigate(&s, "about:blank").await;
        }
    });
}

// ---- G5: a recording tap between agent-browser and the session proxy ----

const INJECT_BASE: i64 = 900_000_000;

fn is_registration(method: &str) -> bool {
    matches!(
        method,
        "Page.addScriptToEvaluateOnNewDocument"
            | "Page.addScriptToEvaluateOnLoad"
            | "Runtime.addBinding"
    )
}

#[derive(Default)]
struct TapState {
    /// Every method agent-browser sent, with how often.
    methods: BTreeMap<String, u64>,
    /// The registrations it sent, each with the answer it got.
    registrations: Vec<Value>,
    connections: u64,
}

struct TapShared {
    upstream: Endpoint,
    /// Answer registrations here with a made-up success instead of passing them on: the
    /// browser never has them (as if removed), and agent-browser believes they are in place.
    swallow: bool,
    state: Mutex<TapState>,
    inject: Mutex<Option<mpsc::UnboundedSender<Message>>>,
    injected: Mutex<HashMap<i64, oneshot::Sender<Value>>>,
    next: AtomicU64,
}

/// A websocket relay on loopback that agent-browser connects to in place of the proxy
/// endpoint. It keeps what agent-browser sends and can send requests of its own on the
/// agent's connection (as the proxy itself would).
struct Tap {
    shared: Arc<TapShared>,
    endpoint: Endpoint,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Tap {
    async fn start(upstream: &Endpoint, swallow: bool) -> Tap {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let path = upstream
            .url
            .split_once("/s/")
            .map(|(_, p)| format!("/s/{p}"))
            .unwrap_or_else(|| "/".into());
        let shared = Arc::new(TapShared {
            upstream: upstream.clone(),
            swallow,
            state: Mutex::new(TapState::default()),
            inject: Mutex::new(None),
            injected: Mutex::new(HashMap::new()),
            next: AtomicU64::new(0),
        });
        let sh = shared.clone();
        let task = tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                tokio::spawn(tap_conn(sock, sh.clone()));
            }
        });
        Tap {
            shared,
            endpoint: Endpoint {
                url: format!("ws://127.0.0.1:{port}{path}"),
                token: upstream.token.clone(),
            },
            task,
        }
    }

    /// Sends a request of the tap's own on agent-browser's latest connection and waits for
    /// its answer (not passed to agent-browser).
    async fn inject(&self, method: &str, params: Value, session: Option<&str>) -> Value {
        let id = INJECT_BASE + self.shared.next.fetch_add(1, Ordering::SeqCst) as i64;
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        let (tx, rx) = oneshot::channel();
        self.shared.injected.lock().unwrap().insert(id, tx);
        let sender = self.shared.inject.lock().unwrap().clone();
        let Some(sender) = sender else {
            return json!({ "error": "no agent connection" });
        };
        if sender.send(Message::text(msg.to_string())).is_err() {
            return json!({ "error": "agent connection closed" });
        }
        match tokio::time::timeout(Duration::from_secs(5), rx).await {
            Ok(Ok(v)) => v,
            _ => json!({ "error": "no answer in 5 s" }),
        }
    }

    fn report(&self) -> (BTreeMap<String, u64>, Vec<Value>, u64) {
        let st = self.shared.state.lock().unwrap();
        (st.methods.clone(), st.registrations.clone(), st.connections)
    }
}

/// Registration requests waiting for their answer: (session, id) -> index in registrations.
type Pending = Arc<Mutex<HashMap<(Option<String>, i64), usize>>>;

async fn tap_conn(sock: TcpStream, sh: Arc<TapShared>) {
    let Ok(client) = tokio_tungstenite::accept_async(sock).await else {
        return;
    };
    let mut req = sh.upstream.url.as_str().into_client_request().unwrap();
    req.headers_mut().insert(
        "Authorization",
        format!("Bearer {}", sh.upstream.token).parse().unwrap(),
    );
    let Ok((up, _)) = tokio_tungstenite::connect_async(req).await else {
        return;
    };
    sh.state.lock().unwrap().connections += 1;
    let (mut c_tx, mut c_rx) = client.split();
    let (mut u_tx, mut u_rx) = up.split();
    let (to_up, mut to_up_rx) = mpsc::unbounded_channel::<Message>();
    let (to_client, mut to_client_rx) = mpsc::unbounded_channel::<Message>();
    *sh.inject.lock().unwrap() = Some(to_up.clone());
    let w1 = tokio::spawn(async move {
        while let Some(m) = to_up_rx.recv().await {
            if u_tx.send(m).await.is_err() {
                break;
            }
        }
    });
    let w2 = tokio::spawn(async move {
        while let Some(m) = to_client_rx.recv().await {
            if c_tx.send(m).await.is_err() {
                break;
            }
        }
    });
    let pending: Pending = Default::default();

    let sh_c = sh.clone();
    let pending_c = pending.clone();
    let to_client_c = to_client.clone();
    let from_client = async move {
        while let Some(Ok(m)) = c_rx.next().await {
            let Message::Text(t) = &m else {
                if matches!(m, Message::Close(_)) {
                    let _ = to_up.send(m);
                    break;
                }
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else {
                let _ = to_up.send(m);
                continue;
            };
            let method = v["method"].as_str().unwrap_or_default().to_string();
            let session = v["sessionId"].as_str().map(String::from);
            let id = v["id"].as_i64().unwrap_or(-1);
            let mut swallowed = None;
            {
                let mut st = sh_c.state.lock().unwrap();
                *st.methods.entry(method.clone()).or_default() += 1;
                if is_registration(&method) {
                    let n = st.registrations.len();
                    let mut entry = json!({
                        "method": method,
                        "sessionId": session,
                        "params": excerpt(&v["params"], 400),
                        "paramsFull": v["params"],
                    });
                    if sh_c.swallow {
                        let result = if method == "Runtime.addBinding" {
                            json!({})
                        } else {
                            json!({ "identifier": format!("g5-swallowed-{n}") })
                        };
                        let mut reply = json!({ "id": id, "result": result });
                        if let Some(s) = &session {
                            reply["sessionId"] = json!(s);
                        }
                        entry["answer"] = json!({ "swallowedByTap": reply["result"] });
                        swallowed = Some(reply);
                    } else {
                        pending_c.lock().unwrap().insert((session.clone(), id), n);
                    }
                    st.registrations.push(entry);
                }
            }
            match swallowed {
                Some(reply) => {
                    let _ = to_client_c.send(Message::text(reply.to_string()));
                }
                None => {
                    let _ = to_up.send(m);
                }
            }
        }
    };
    let sh_u = sh.clone();
    let from_up = async move {
        while let Some(Ok(m)) = u_rx.next().await {
            let Message::Text(t) = &m else {
                if matches!(m, Message::Close(_)) {
                    let _ = to_client.send(m);
                    break;
                }
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else {
                let _ = to_client.send(m);
                continue;
            };
            if let Some(id) = v["id"].as_i64() {
                if id >= INJECT_BASE {
                    if let Some(tx) = sh_u.injected.lock().unwrap().remove(&id) {
                        let _ = tx.send(v);
                    }
                    continue;
                }
                let session = v["sessionId"].as_str().map(String::from);
                if let Some(n) = pending.lock().unwrap().remove(&(session, id)) {
                    let answer = if v.get("error").is_some() {
                        json!({ "error": v["error"] })
                    } else {
                        json!({ "result": v["result"] })
                    };
                    sh_u.state.lock().unwrap().registrations[n]["answer"] = answer;
                }
            }
            let _ = to_client.send(m);
        }
    };
    tokio::select! {
        _ = from_client => {}
        _ = from_up => {}
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    w1.abort();
    w2.abort();
}

/// An expression evaluated in the session's tab after a command, and the value it must give.
type Check = Option<(&'static str, &'static str)>;

/// Runs the G5 commands in the session and says how each went.
async fn g5_commands(h: &common::Harness, info: &SessionInfo, ep: &Endpoint) -> Vec<Value> {
    let target = || async {
        h.manager
            .info(&info.id)
            .ok()
            .and_then(|i| i.targets.first().cloned())
    };
    let mut rows = Vec::new();
    let steps: Vec<(Vec<String>, Check)> = vec![
        (common::s(&["open", &h.sh.url("/counter")]), None),
        (common::s(&["snapshot"]), None),
        (
            common::s(&["click", "#btn"]),
            Some(("document.getElementById('clicks').textContent", "1")),
        ),
        (common::s(&["open", &h.sh.url("/form")]), None),
        (
            common::s(&["fill", "#name", "g5"]),
            Some(("document.getElementById('name').value", "g5")),
        ),
        (common::s(&["vitals"]), None),
    ];
    for (argv, check) in steps {
        let started = Instant::now();
        let r = h.runner.exec(&info.id, ep, &argv, 30_000).await;
        let took = started.elapsed().as_millis() as u64;
        let (ok, detail) = match &r {
            Ok(r) if common::ok(r) => (true, excerpt(&r.output["data"], 200)),
            Ok(r) => (false, excerpt(&r.output["error"], 300)),
            Err(e) => (false, format!("{}: {}", e.code, e.message)),
        };
        let mut effect = Value::Null;
        if let (true, Some((expr, want))) = (ok, check) {
            if let Some(t) = target().await {
                let got = h.eval(&t, expr).await;
                effect = json!({ "got": got, "want": want, "ok": got == json!(want) });
            }
        }
        let shown = argv.join(" ").replace(&h.sh.fixture.origin, "");
        rows.push(
            json!({ "argv": shown, "ok": ok, "ms": took, "effect": effect, "detail": detail }),
        );
    }
    rows
}

fn clipboard_open() -> SessionPolicy {
    SessionPolicy {
        allow: vec![ActionClass::Clipboard],
        ..SessionPolicy::default()
    }
}

/// One G5 variant: a session of its own, agent-browser attached through a tap, the commands,
/// and (when `remove`) the registrations removed on the agent's connection and the commands
/// again.
async fn g5_variant(
    h: &common::Harness,
    label: &str,
    policy: SessionPolicy,
    swallow: bool,
    remove: bool,
) {
    let (info, ep) = h.sh.session_with_policy("/counter", policy).await;
    h.sessions.lock().unwrap().push(info.id.clone());
    let tap = Tap::start(&ep, swallow).await;
    h.attach(&info.id, &tap.endpoint).await;
    let first = g5_commands(h, &info, &tap.endpoint).await;
    let (methods, registrations, connections) = tap.report();
    let shown: Vec<Value> = registrations
        .iter()
        .map(|r| {
            let mut r = r.clone();
            if let Some(o) = r.as_object_mut() {
                o.remove("paramsFull");
            }
            r
        })
        .collect();
    gate(
        "G5",
        "registrations",
        json!({ "variant": label, "agentConnections": connections,
                "registrations": shown, "methods": methods }),
    );
    gate(
        "G5",
        "commands",
        json!({ "variant": label, "phase": "as registered", "steps": first }),
    );
    if !remove {
        // The next variant's policy differs; the profile is pinned by an open session.
        h.sh.close_session(&info.id).await;
        return;
    }
    let mut removals = Vec::new();
    for r in &registrations {
        let session = r["sessionId"].as_str();
        let (method, params) = match r["method"].as_str().unwrap_or_default() {
            "Runtime.addBinding" if r["answer"].get("result").is_some() => (
                "Runtime.removeBinding",
                json!({ "name": r["paramsFull"]["name"] }),
            ),
            "Page.addScriptToEvaluateOnNewDocument" => {
                match r["answer"]["result"]["identifier"].as_str() {
                    Some(id) => (
                        "Page.removeScriptToEvaluateOnNewDocument",
                        json!({ "identifier": id }),
                    ),
                    None => continue,
                }
            }
            _ => continue,
        };
        let answer = tap.inject(method, params.clone(), session).await;
        removals.push(
            json!({ "method": method, "params": params, "sessionId": session,
                              "answer": excerpt(&answer, 300) }),
        );
    }
    gate(
        "G5",
        "removal",
        json!({ "variant": label, "note": "sent by the tap on agent-browser's own connection, through the session proxy",
                "removals": removals }),
    );
    let second = g5_commands(h, &info, &tap.endpoint).await;
    gate(
        "G5",
        "commands",
        json!({ "variant": label, "phase": "after removal", "steps": second }),
    );
    h.sh.close_session(&info.id).await;
}

#[test]
#[ignore]
fn g5_agent_init_scripts() {
    common::run(async {
        let h = common::Harness::start();
        // The default policy (clipboard closed): the proxy refuses the registrations.
        g5_variant(
            &h,
            "clipboard closed (proxy refuses)",
            SessionPolicy::default(),
            false,
            false,
        )
        .await;
        // Clipboard open: the registrations reach the browser; then they are removed on the
        // agent's connection.
        g5_variant(
            &h,
            "clipboard open, then removed",
            clipboard_open(),
            false,
            true,
        )
        .await;
        // Clipboard open, the registrations never reach the browser while agent-browser is told
        // they succeeded: what removing them behind its back leaves it with.
        g5_variant(
            &h,
            "clipboard open, swallowed by the tap",
            clipboard_open(),
            true,
            false,
        )
        .await;
        h.finish().await;
    });
}

// ---- G7 ----

#[test]
#[ignore]
fn g7_screencast_stream() {
    common::run(async {
        let a = common::AgentScope::start().await;
        let sh = a.sh;
        let server = Server::start().await;
        let (g, _) = a
            .bridge
            .create_group("g7", "blue")
            .await
            .expect("G7: no agent group (measurement failed)");
        let (target, _) = a
            .bridge
            .create_tab(&g, &format!("{}/g7/long", server.origin()), "g7", "blue")
            .await
            .expect("G7: no agent tab (measurement failed)");
        // The daemon's own connection to the browser.
        let (conn, mut q) = CdpConn::over_queued(&sh.browser.link)
            .await
            .expect("G7: no daemon-side connection");
        let s = conn.attach(&target).await.expect("G7: attach failed");
        conn.send("Page.enable", json!({}), Some(&s)).await.unwrap();
        let mut ready = false;
        for _ in 0..100 {
            if conn.evaluate(&s, "document.readyState").await.ok() == Some(json!("complete")) {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(ready, "G7: the test page did not load (measurement failed)");
        // A background tab is hidden and draws nothing: bring it to the front first (the
        // remote screen view would do the same for the tab a person watches).
        let front = conn.send("Page.bringToFront", json!({}), Some(&s)).await;
        for _ in 0..30 {
            if conn.evaluate(&s, "document.visibilityState").await.ok() == Some(json!("visible")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        eprintln!("G7: bringToFront: {:?}", front.as_ref().map(|_| "ok"));
        let viewport = conn
            .evaluate(
                &s,
                "({ w: innerWidth, h: innerHeight, dpr: devicePixelRatio, visibility: document.visibilityState, height: document.body.scrollHeight })",
            )
            .await
            .unwrap_or(Value::Null);
        // Keeps scrolling down and up for as long as the page lives.
        conn.evaluate(
            &s,
            r#"(() => { let d = 6; const step = () => {
                 window.scrollBy(0, d);
                 if (innerHeight + scrollY >= document.body.scrollHeight - 2) d = -6;
                 if (scrollY <= 0) d = 6;
               };
               setInterval(step, 16); return true; })()"#,
        )
        .await
        .expect("G7: could not start scrolling");
        let max_height = 1280 * 2;
        conn.send(
            "Page.startScreencast",
            json!({ "format": "jpeg", "quality": 60, "maxWidth": 1280, "maxHeight": max_height, "everyNthFrame": 1 }),
            Some(&s),
        )
        .await
        .expect("G7: Page.startScreencast failed (measurement failed)");
        let window = Duration::from_secs(10);
        let started = Instant::now();
        let mut sizes: Vec<f64> = Vec::new();
        let mut lags: Vec<f64> = Vec::new();
        let mut first_dims = Value::Null;
        while started.elapsed() < window {
            let left = window.saturating_sub(started.elapsed());
            let e = match tokio::time::timeout(left.min(Duration::from_millis(200)), q.recv()).await
            {
                Ok(Some(e)) => e,
                Ok(None) => panic!("G7: the daemon-side connection closed (measurement failed)"),
                Err(_) => continue,
            };
            if e.method != "Page.screencastFrame" || e.session_id.as_deref() != Some(s.as_str()) {
                continue;
            }
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs_f64();
            let p = &e.params;
            tokio::spawn(conn.send_now(
                "Page.screencastFrameAck",
                json!({ "sessionId": p["sessionId"] }),
                Some(&s),
            ));
            let data = p["data"].as_str().unwrap_or_default();
            let bytes = data_encoding::BASE64
                .decode(data.as_bytes())
                .map(|b| b.len())
                .unwrap_or(data.len() * 3 / 4);
            sizes.push(bytes as f64);
            if let Some(ts) = p["metadata"]["timestamp"].as_f64() {
                lags.push((now - ts) * 1000.0);
            }
            if first_dims.is_null() {
                first_dims = json!({ "deviceWidth": p["metadata"]["deviceWidth"],
                                     "deviceHeight": p["metadata"]["deviceHeight"],
                                     "pageScaleFactor": p["metadata"]["pageScaleFactor"] });
            }
        }
        let secs = started.elapsed().as_secs_f64();
        let _ = conn.send("Page.stopScreencast", json!({}), Some(&s)).await;
        conn.close();
        let total: f64 = sizes.iter().sum();
        let n = sizes.len();
        sizes.sort_by(|a, b| a.total_cmp(b));
        lags.sort_by(|a, b| a.total_cmp(b));
        let round = |x: f64| (x * 10.0).round() / 10.0;
        gate(
            "G7",
            "screencast",
            json!({
                "params": { "format": "jpeg", "quality": 60, "maxWidth": 1280, "maxHeight": max_height },
                "seconds": round(secs),
                "frames": n,
                "fps": round(n as f64 / secs),
                "frameBytesAvg": if n > 0 { (total / n as f64).round() } else { 0.0 },
                "frameBytesP95": percentile(&sizes, 95.0).round(),
                "bytesPerSec": (total / secs).round(),
                "latencyMsP50": round(percentile(&lags, 50.0)),
                "latencyMsP95": round(percentile(&lags, 95.0)),
                "latencySamples": lags.len(),
                "frameMetadata": first_dims,
                "page": viewport,
                "note": "same machine: metadata.timestamp to receipt on the daemon's own connection, no server hop; latency through the relay server is not measured (no deployment)",
            }),
        );
        a.finish().await;
    });
}
