//! chrome://pegboard's phase 5a views (remote recordings, remote confirmations, devices, synced
//! settings; docs/plans/phase5-notes/ui-protocol-5a.md) and the native dialog's remote and
//! account kinds, on the fork with the test as the DevTools pipe's owner (as e2e_webui): the
//! test claims the `Pegboard` domain as the daemon does and answers the page's
//! `Pegboard.uiRequest` events in the shapes of that document (the daemon's own side is
//! tested in ui_remote.rs; no relay is needed here).
//!
//! Every test needs `PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>` (a build with test hooks) and
//! is skipped otherwise:
//! `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<app> cargo test -p pegboard-core \
//!  --test e2e_remote_ui -- --ignored --test-threads=1`.
mod common;

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pegboard_core::browser::{fork_executable, test_fork_binary, DevToolsPipes};
use pegboard_core::cdp::{page_targets, CdpConn, CdpEvent};
use pegboard_core::link::BrowserLink;
use serde_json::{json, Value};
use tokio::process::{Child, Command};
use tokio::sync::broadcast;

const PAGE: &str = "chrome://pegboard/";
const EVIL: &str = "<img src=x onerror=\"window.pwned=1\">";
const JPEG: &[u8] = include_bytes!("shared/replay-frame.jpg");
/// Relays and devices of the fake account.
const OFFICE: &str = "r_cccccccccccccccc";
const HOME: &str = "r_dddddddddddddddd";
const ME: &str = "d_aaaaaaaaaaaaaaaa";
const LAPTOP: &str = "d_bbbbbbbbbbbbbbbb";
/// How long a card or button that just came stays dim (1 s), with room to spare.
const SETTLE: Duration = Duration::from_millis(1300);
/// The phase 5a changes (★): the browser sends none without a person's input.
const CHANGES: [&str; 7] = [
    "remote.confirm.respond",
    "account.grant",
    "account.ungrant",
    "account.rename",
    "account.remove",
    "settings.sync.set",
    "policy.local.set",
];

struct Fork {
    link: BrowserLink,
    _child: Child,
    _env: common::Env,
}

impl Fork {
    /// The fork with `extra` arguments; its dialog log when `log` is given (the answer hook
    /// `answer` pressing 1.7 s after a dialog shows).
    async fn start(extra: &[String], log: Option<(&common::DialogLog, &str)>) -> Option<Fork> {
        std::env::set_var("PEGBOARD_TEST_HOOKS", "1");
        let Some(binary) = test_fork_binary() else {
            eprintln!("skipped: needs PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>");
            return None;
        };
        // The browser keeps the environment it was started with.
        let _vars = log.map(|(l, answer)| {
            [
                common::EnvVar::set("PEGBOARD_TEST_DIALOG_LOG", l.path.to_str().unwrap()),
                common::EnvVar::set("PEGBOARD_TEST_DIALOG_ANSWER", answer),
            ]
        });
        let env = common::env();
        let exe = fork_executable(&binary);
        let udd = env.paths.chrome_udd.clone();
        let pipes = DevToolsPipes::new().unwrap();
        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--user-data-dir={}", udd.display()))
            .arg("--remote-debugging-pipe")
            .arg("--pegboard-no-daemon")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--use-mock-keychain")
            .args(pegboard_core::browser::fork_test_args(extra))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        // SAFETY: the closure only makes async-signal-safe system calls.
        unsafe { cmd.pre_exec(pipes.child_setup()) };
        let child = cmd.spawn().unwrap();
        let (read, write) = pipes.into_parent_ends();
        Some(Fork {
            link: BrowserLink::pipe(read, write).unwrap(),
            _child: child,
            _env: env,
        })
    }

    async fn session(&self) -> CdpConn {
        CdpConn::over(&self.link).await.unwrap()
    }

    async fn owner(&self) -> (CdpConn, broadcast::Receiver<CdpEvent>) {
        let c = self.session().await;
        let events = c.events();
        c.send("Pegboard.claim", json!({}), None).await.unwrap();
        (c, events)
    }
}

async fn person_context(owner: &CdpConn) -> String {
    for _ in 0..100 {
        let r = owner
            .send("Pegboard.getProfiles", json!({}), None)
            .await
            .unwrap();
        if let Some(p) = r["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["profileDirectory"] == "Default")
        {
            return p["browserContextId"].as_str().unwrap().to_string();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("no Default profile");
}

async fn tab_in(c: &CdpConn, ctx: &str, url: &str) -> (String, String) {
    let r = c
        .send(
            "Target.createTarget",
            json!({ "url": url, "browserContextId": ctx }),
            None,
        )
        .await
        .unwrap();
    let target = r["targetId"].as_str().unwrap().to_string();
    let session = c.attach(&target).await.unwrap();
    (target, session)
}

async fn until(c: &CdpConn, session: &str, expr: &str) -> Value {
    for _ in 0..100 {
        if let Ok(v) = c.evaluate(session, expr).await {
            if !v.is_null() {
                return v;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{expr} stayed null");
}

/// The page at `path` in a person's tab, once its script is up and it has settled.
async fn open_page(c: &CdpConn, ctx: &str, path: &str) -> (String, String) {
    let (target, session) = tab_in(c, ctx, &format!("{PAGE}{path}")).await;
    until(
        c,
        &session,
        "document.body && document.body.dataset.ready || null",
    )
    .await;
    tokio::time::sleep(SETTLE).await;
    (target, session)
}

async fn eval(c: &CdpConn, session: &str, expr: &str, gesture: bool) -> Value {
    let r = c
        .send(
            "Runtime.evaluate",
            json!({ "expression": expr, "awaitPromise": true, "returnByValue": true,
                    "userGesture": gesture }),
            Some(session),
        )
        .await
        .unwrap();
    r["result"].get("value").cloned().unwrap_or(Value::Null)
}

fn request_js(method: &str, params: &str) -> String {
    format!(
        "import('chrome://resources/js/cr.js').then(cr => cr.sendWithPromise('request', {}, {}))\
         .then(v => ({{ ok: v }}), e => ({{ err: e }}))",
        json!(method),
        json!(params)
    )
}

async fn next_request(events: &mut broadcast::Receiver<CdpEvent>, secs: u64) -> Option<Value> {
    let wait = async {
        loop {
            match events.recv().await {
                Ok(e) if e.method == "Pegboard.uiRequest" && e.session_id.is_none() => {
                    return e.params;
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("connection closed"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(secs), wait)
        .await
        .ok()
}

type Answerer = dyn Fn(&str, &Value) -> Result<Value, (String, String)> + Send + Sync;

/// The test as the daemon: answers each request with `answer` (frames with the test JPEG;
/// `("__silent__", _)` not at all, `("__after__", secs)` after that many seconds, with
/// `"secs:code"` that error then; `{"__data__": base64, "__delay_ms__": n}` as bytes, after
/// that many milliseconds) and keeps
/// what was asked.
struct FakeDaemon {
    asked: Arc<Mutex<Vec<(String, Value)>>>,
    _task: tokio::task::JoinHandle<()>,
}

impl FakeDaemon {
    fn start(
        owner: CdpConn,
        mut events: broadcast::Receiver<CdpEvent>,
        answer: Arc<Answerer>,
    ) -> FakeDaemon {
        let asked: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let log = asked.clone();
        let task = tokio::spawn(async move {
            while let Some(r) = next_request(&mut events, 3600).await {
                let method = r["method"].as_str().unwrap_or("").to_string();
                let params: Value = serde_json::from_str(r["params"].as_str().unwrap_or("{}"))
                    .unwrap_or(Value::Null);
                log.lock().unwrap().push((method.clone(), params.clone()));
                let reply = if method == "recordings.frame" {
                    json!({ "requestId": r["requestId"], "data": data_encoding::BASE64.encode(JPEG) })
                } else {
                    match answer(&method, &params) {
                        Ok(v) if v.get("__data__").is_some() => {
                            let owner = owner.clone();
                            let reply =
                                json!({ "requestId": r["requestId"], "data": v["__data__"] });
                            let ms = v["__delay_ms__"].as_u64().unwrap_or(0);
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_millis(ms)).await;
                                let _ = owner.send("Pegboard.uiRespond", reply, None).await;
                            });
                            continue;
                        }
                        Ok(v) => json!({ "requestId": r["requestId"], "result": v.to_string() }),
                        Err((code, _)) if code == "__silent__" => continue,
                        Err((code, after)) if code == "__after__" => {
                            let owner = owner.clone();
                            let id = r["requestId"].clone();
                            let (secs, error) = match after.split_once(':') {
                                Some((secs, code)) => (secs.to_string(), Some(code.to_string())),
                                None => (after, None),
                            };
                            let secs: u64 = secs.parse().unwrap();
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_secs(secs)).await;
                                let reply = match error {
                                    Some(code) => json!({ "requestId": id, "error": code,
                                                          "message": "late" }),
                                    None => json!({ "requestId": id, "result": "{}" }),
                                };
                                let _ = owner.send("Pegboard.uiRespond", reply, None).await;
                            });
                            continue;
                        }
                        Err((code, message)) => json!({ "requestId": r["requestId"],
                                                        "error": code, "message": message }),
                    }
                };
                let _ = owner.send("Pegboard.uiRespond", reply, None).await;
            }
        });
        FakeDaemon { asked, _task: task }
    }

    fn asked(&self, method: &str) -> Vec<Value> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == method)
            .map(|(_, p)| p.clone())
            .collect()
    }

    async fn wait_asked(&self, method: &str) -> Vec<Value> {
        for _ in 0..50 {
            let got = self.asked(method);
            if !got.is_empty() {
                return got;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{method} was not asked");
    }
}

async fn click(c: &CdpConn, s: &str, selector: &str) {
    let js = format!(
        "(() => {{ const e = document.querySelector({}); if (!e) return false; e.click(); return true; }})()",
        json!(selector)
    );
    assert_eq!(eval(c, s, &js, true).await, json!(true), "{selector}");
}

/// The left links, whichever of index.html and the React shell draws them.
const LINKS: &str = "nav[aria-label=\"Pegboard\"]";

/// Clicks the button that says `name` in the first `scope` that has one. (Not by its place: the
/// two pages order the answers of a confirmation differently.)
async fn click_named(c: &CdpConn, s: &str, scope: &str, name: &str) {
    let js = format!(
        "(() => {{ const b = [...document.querySelectorAll({})].flatMap(e => [...e.querySelectorAll('button')])\
           .find(b => b.textContent === {}); if (!b) return false; b.click(); return true; }})()",
        json!(scope),
        json!(name)
    );
    assert_eq!(
        eval(c, s, &js, true).await,
        json!(true),
        "{name} in {scope}"
    );
}

/// Whether the recordings view offers the browser `id` (a button, or an option of a field).
async fn offers(c: &CdpConn, s: &str, id: &str) -> bool {
    let of = format!("button[data-browser=\"{id}\"], #app option[value=\"{id}\"]");
    !texts(c, s, &of).await.is_empty()
}

/// Waits until the recordings view offers the browser `id`.
async fn wait_offered(c: &CdpConn, s: &str, id: &str) {
    let of = format!("button[data-browser=\"{id}\"], #app option[value=\"{id}\"]");
    wait_for(c, s, &of).await;
}

/// Picks the browser `id` in the recordings view.
async fn pick_browser(c: &CdpConn, s: &str, id: &str) {
    let js = format!(
        "(() => {{ const b = document.querySelector('button[data-browser=\"{id}\"]'); \
           if (b) {{ b.click(); return true; }} \
           const o = document.querySelector('#app option[value=\"{id}\"]'); if (!o) return false; \
           const f = o.closest('select'); f.value = '{id}'; \
           f.dispatchEvent(new Event('change', {{ bubbles: true }})); return true; }})()"
    );
    assert_eq!(eval(c, s, &js, true).await, json!(true), "{id}");
}

async fn texts(c: &CdpConn, s: &str, selector: &str) -> Vec<String> {
    let js = format!(
        "[...document.querySelectorAll({})].map(e => e.textContent)",
        json!(selector)
    );
    serde_json::from_value(eval(c, s, &js, false).await).unwrap()
}

/// Whether the page is the React one (`pegboard_react_ui`): it has no `#nav`.
async fn is_react(c: &CdpConn, s: &str) -> bool {
    eval(c, s, "!document.getElementById('nav')", false).await == json!(true)
}

/// Shows the settings of `scope` ("device" or "all"): the React page has a tab for each.
async fn show_scope(c: &CdpConn, s: &str, scope: &str) {
    if !is_react(c, s).await {
        return;
    }
    let tab = format!("[role=\"tab\"][data-key=\"{scope}\"]");
    wait_for(c, s, &tab).await;
    click(c, s, &tab).await;
    wait_for(c, s, &format!("{tab}[aria-selected=\"true\"]")).await;
}

async fn wait_for(c: &CdpConn, s: &str, selector: &str) {
    until(
        c,
        s,
        &format!("document.querySelector({}) ? 1 : null", json!(selector)),
    )
    .await;
}

/// Goes to `path` in the page as its own links do.
async fn visit(c: &CdpConn, s: &str, path: &str) {
    eval(
        c,
        s,
        &format!(
            "history.pushState({{}}, '', {}); dispatchEvent(new PopStateEvent('popstate')); true",
            json!(path)
        ),
        false,
    )
    .await;
}

// ---- the fake account ----

fn remote_session(id: &str, name: &str, profile: &str, recording: &str) -> Value {
    json!({
        "id": id, "name": name, "profile": profile, "tabGroupId": 3,
        "targets": ["0123456789ABCDEF0123456789ABCDEF"], "state": "active",
        "recordingId": recording, "createdAt": "2026-12-07T01:00:00Z",
        "lastActivityAt": "2026-12-07T01:05:00Z",
        "policy": { "allow": [], "deny": [], "allowDomains": [name], "allowPrivateNetwork": false,
                    "noLocalhost": false, "uploadDir": null, "noExpire": false, "record": [] },
        "allowedForSession": [],
        "origin": { "via": "relay", "device": ME, "deviceName": name },
    })
}

/// A deadline as the daemon gives a remote card: its own, at most 5 minutes from now
/// (ui-protocol-5a.md `remotePending`).
fn deadline() -> String {
    (time::OffsetDateTime::now_utc() + time::Duration::minutes(4))
        .replace_nanosecond(0)
        .unwrap()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

fn remote_pending(id: &str, name: &str, relay_name: &str) -> Value {
    json!({
        "confirmId": id, "sessionId": "s_abcdefgh", "sessionName": name,
        "profile": "PegboardAgent-work", "class": "upload",
        "details": [{ "label": "대상 페이지", "value": name }, { "label": "파일", "value": name }],
        "offerAllowForSession": false, "expiresAt": deadline(),
        "remote": { "relay": HOME, "relayName": relay_name },
    })
}

/// One of this machine's waiting confirmations (overview `pending`, 3b `ConfirmRequired`).
fn local_pending(id: &str) -> Value {
    json!({
        "confirmId": id, "sessionId": "s_localabc", "sessionName": "local",
        "profile": "PegboardAgent", "class": "state",
        "details": [{ "label": "출처", "value": "https://a.test" }],
        "offerAllowForSession": false, "expiresAt": deadline(),
    })
}

fn rec_summary(id: &str, name: &str) -> Value {
    json!({
        "recordingId": id, "sessionId": "s_abcdefgh", "sessionName": name,
        "profile": "PegboardAgent-work", "startedAt": "2026-12-07T01:00:00Z",
        "endedAt": "2026-12-07T01:10:00Z", "running": false, "keep": false, "screen": "recorded",
        "screenBytes": 10, "totalBytes": 100, "commands": 3, "failed": 0, "denied": 0, "human": 0,
    })
}

/// A finished recording's replay model (as e2e_webui's), with `name` in its texts.
fn planted_model(name: &str, id: &str) -> Value {
    use pegboard_core::actionlog::{write_manifest_file, ActionEntry, Manifest, ScreenStatus};
    use pegboard_core::recording::format::{FrameKind, IndexLine};
    let tmp = tempfile::tempdir().unwrap();
    let paths = pegboard_core::paths::paths_in(tmp.path());
    let dir = paths.recordings.join(id);
    let t = "0123456789ABCDEF0123456789ABCDEF";
    std::fs::create_dir_all(dir.join("screen").join(t)).unwrap();
    let ts = |s: u32| format!("2026-12-07T01:00:{s:02}Z");
    let mut m = Manifest::new(
        id,
        "s_abcdefgh",
        name,
        "PegboardAgent-work",
        &ts(0),
        "c",
        "a",
    );
    m.ended_at = Some(ts(59));
    m.screen = ScreenStatus::Recorded;
    write_manifest_file(&dir, &m).unwrap();
    let a = ActionEntry {
        seq: 1,
        ts: ts(1),
        session_id: "s_abcdefgh".into(),
        target_id: Some(t.into()),
        url: Some(format!("https://example.test/{name}")),
        command: "click".into(),
        args: vec!["click".into(), name.into()],
        ok: false,
        error: Some(format!("timeout: {name}")),
        frame_before: Some(format!("{t}/{:06}.jpg", 1)),
        frame_after: Some(format!("{t}/{:06}.jpg", 2)),
        ..ActionEntry::default()
    };
    std::fs::write(
        dir.join("actions.jsonl"),
        serde_json::to_string(&a).unwrap() + "\n",
    )
    .unwrap();
    let frame = |s: u32, n: u32| IndexLine {
        ts: ts(s),
        file: Some(format!("{n:06}.jpg")),
        url: Some("https://example.test/".into()),
        width: Some(64),
        height: Some(40),
        kind: FrameKind::Change,
    };
    let index: String = [frame(0, 1), frame(2, 2)]
        .iter()
        .map(|l| serde_json::to_string(l).unwrap() + "\n")
        .collect();
    std::fs::write(dir.join("screen").join(t).join("index.jsonl"), index).unwrap();
    for n in [1, 2] {
        std::fs::write(dir.join("screen").join(t).join(format!("{n:06}.jpg")), JPEG).unwrap();
    }
    serde_json::to_value(pegboard_core::recording::replay::model::build(&paths, id).unwrap())
        .unwrap()
}

/// A daemon of a machine in an account: two relays (office: use, recording.read, manage;
/// home: use, confirm), one remote session and recording on office, `pending` remote
/// confirmations; every name chosen remotely is `name`.
fn account_daemon(name: &'static str, pending: Arc<Mutex<Vec<Value>>>) -> Arc<Answerer> {
    let model = planted_model(name, "r_aaaaaaaa");
    let sync_version = Arc::new(Mutex::new(Some(3u64)));
    Arc::new(move |method: &str, p: &Value| match method {
        "overview" => Ok(json!({
            "status": { "running": true, "version": "0.5.0", "sessions": 0 },
            "sessions": [], "pending": [],
            "remotePending": pending.lock().unwrap().clone(),
            "storage": { "totalBytes": 0, "keptBytes": 0 }, "classDefaults": {},
        })),
        "remote.browsers" => Ok(json!({
            "me": { "id": ME, "name": "this-mac" },
            "browsers": [
                { "browser": OFFICE, "name": format!("office {name}"), "os": "macos", "online": true,
                  "version": "0.5.0", "levels": ["use", "manage", "recording.read"], "confirm": "off" },
                { "browser": HOME, "name": "home-mac", "os": "macos", "online": null,
                  "version": null, "levels": ["use", "confirm"], "confirm": "connected" },
            ],
        })),
        "remote.sessions" if p["browser"] == OFFICE => Ok(json!({
            "sessions": [remote_session("s_abcdefgh", name, "PegboardAgent-work", "r_aaaaaaaa")] })),
        "remote.sessions" => Ok(json!({ "sessions": [] })),
        "remote.recordings.list" => Ok(json!({
            "recordings": [rec_summary("r_aaaaaaaa", name), rec_summary("../x", name)],
            "total": 2, "next": null, "totalBytes": 200, "keptBytes": 0 })),
        "remote.recordings.get" => Ok(model.clone()),
        "remote.confirm.respond"
        | "account.grant"
        | "account.ungrant"
        | "account.rename"
        | "account.remove" => Ok(json!({})),
        "account.members" => Ok(json!({
            "me": ME,
            "members": [
                { "id": ME, "kind": "device", "name": "this-mac", "os": "macos", "alive": true,
                  "addedBy": null, "addedSeq": 1 },
                { "id": LAPTOP, "kind": "device", "name": format!("laptop {name}"), "os": "macos",
                  "alive": true, "addedBy": ME, "addedSeq": 4 },
                { "id": OFFICE, "kind": "relay", "name": format!("office {name}"), "os": "macos",
                  "alive": true, "addedBy": ME, "addedSeq": 2 },
                { "id": HOME, "kind": "relay", "name": "home-mac", "os": "macos",
                  "alive": true, "addedBy": ME, "addedSeq": 3 },
            ],
            "grants": [
                { "relay": OFFICE, "device": ME, "levels": ["use", "manage", "recording.read"] },
                { "relay": OFFICE, "device": LAPTOP, "levels": ["use"] },
                { "relay": HOME, "device": ME, "levels": ["use", "confirm"] },
            ],
            // The server's word: a name it says is never shown as a member's.
            "presence": [
                { "relay": OFFICE, "online": true, "lastSeen": "2026-12-07T01:00:00Z",
                  "version": format!("0.5.0 server-said {name}") },
            ],
            "manages": [OFFICE],
        })),
        // The relay audit's own fields only (the daemon drops any other).
        "account.audit" => Ok(json!({ "events": [{
            "ts": "2026-12-07T00:00:00Z", "event": "call", "via": "relay", "device": LAPTOP,
            "deviceName": name, "channel": "core", "method": "session.list", "outcome": "ok" }] })),
        "settings.sync.get" => {
            let v = *sync_version.lock().unwrap();
            Ok(json!({
                "settings": { "v": 1, "version": v,
                    "policy": { "deny": ["eval"], "neverSkipConfirm": [], "forceNoLocalhost": false,
                                "forbidPrivateNetwork": false, "forbidClipboard": true,
                                "requireAllowDomain": false },
                    "recording": { "maxAgeDays": 14, "screenOffDomains": [name],
                                   "forbidRecordExtras": [] },
                    "relays": { OFFICE: { "profiles": null, "deny": [], "maxSessions": 2 } } },
                "version": v,
                "behind": { "version": 4, "since": "2026-12-07T00:00:00Z" },
            }))
        }
        "settings.sync.set" => {
            if p["basedOn"] != json!(*sync_version.lock().unwrap()) {
                return Err(("conflict".into(), "changed".into()));
            }
            *sync_version.lock().unwrap() = Some(4);
            Ok(json!({ "settings": p["settings"], "version": 4 }))
        }
        "policy.local.get" => Ok(json!({
            "policy": { "deny": [], "neverSkipConfirm": ["upload"], "forceNoLocalhost": false,
                        "forbidPrivateNetwork": true, "forbidClipboard": false,
                        "requireAllowDomain": false, "forbidRecordExtras": ["network"] },
            "version": "142-0123456789abcdef", "classDefaults": { "upload": "ask" } })),
        "policy.local.set" => Ok(json!({ "policy": p["policy"], "version": "143-0" })),
        "settings.get" => Ok(json!({
            "recording": { "maxAgeDays": 14, "maxTotalGb": 5.0, "maxPerRecordingGb": 1.0,
                           "screenOffDomains": [] },
            "version": "v1", "inForce": {}, "fileMatches": true, "policyDefaults": {},
            "classDefaults": { "upload": "ask" }, "status": { "version": "0.5.0" } })),
        _ => Ok(json!({})),
    })
}

/// The daemon of a machine in no account: every 5a method but policy.local.* says no_account.
fn no_account_daemon() -> Arc<Answerer> {
    let base = account_daemon("n", Arc::default());
    Arc::new(move |method: &str, p: &Value| {
        let five_a = method.starts_with("remote.")
            || method.starts_with("account.")
            || method.starts_with("settings.sync.");
        if five_a {
            return Err(("no_account".into(), "this machine is in no account".into()));
        }
        base(method, p)
    })
}

/// The fork, a person's page at `path` and a fake daemon.
async fn page_at(
    path: &str,
    answer: Arc<Answerer>,
) -> Option<(Fork, CdpConn, String, FakeDaemon, CdpConn)> {
    let f = Fork::start(&[], None).await?;
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let daemon = FakeDaemon::start(owner.clone(), events, answer);
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx, path).await;
    Some((f, c, s, daemon, owner))
}

const NAV: &str =
    "[...document.querySelectorAll('nav[aria-label=\"Pegboard\"] a')].map(a => a.getAttribute('href')).join(' ')";

// ---- the tests ----

/// The recordings view's "브라우저" picks a relay; its recording plays in the page, frames by
/// frame/<relay>/<recording>/<name> as recordings.frame with `browser`; no keep or delete. An
/// id of the remote list that is not a recording id never goes into an address.
#[tokio::test]
#[ignore]
async fn remote_recordings_play_in_the_page() {
    let Some((_f, c, s, d, _o)) = page_at("recordings", account_daemon("n", Arc::default())).await
    else {
        return;
    };
    wait_offered(&c, &s, OFFICE).await;
    // home-mac has no recording.read: not offered.
    assert!(!offers(&c, &s, HOME).await);
    pick_browser(&c, &s, OFFICE).await;
    wait_for(
        &c,
        &s,
        &format!("[data-recording][data-browser=\"{OFFICE}\"]"),
    )
    .await;
    assert_eq!(
        d.wait_asked("remote.recordings.list").await[0]["browser"],
        OFFICE
    );
    // The malformed id is listed as text but does not open.
    let bad = "[data-recording=\"../x\"]";
    wait_for(&c, &s, bad).await;
    click(&c, &s, bad).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        eval(&c, &s, "location.pathname", false).await,
        json!("/recordings")
    );
    click(&c, &s, "[data-recording=\"r_aaaaaaaa\"]").await;
    wait_for(&c, &s, "[aria-label=\"동작 목록\"] [data-seq]").await;
    assert_eq!(
        eval(&c, &s, "location.pathname", false).await,
        json!(format!("/recordings/{OFFICE}/r_aaaaaaaa"))
    );
    assert!(texts(&c, &s, "#keep, #delete").await.is_empty());
    until(
        &c,
        &s,
        "(() => { const i = document.getElementById('frame'); return i && i.naturalWidth > 0 ? 1 : null; })()",
    )
    .await;
    let frames = d.asked("recordings.frame");
    assert!(!frames.is_empty());
    assert!(frames.iter().all(|f| f["browser"] == OFFICE), "{frames:?}");
    assert_eq!(
        d.asked("remote.recordings.get")[0],
        json!({ "browser": OFFICE, "recordingId": "r_aaaaaaaa" })
    );
}

/// The recording channel needs recording.read; manage only widens what it shows (design
/// S10). A relay this device manages without recording.read is not offered in the recordings
/// view, and its session cards have no "녹화 보기" (5a manual check 12).
#[tokio::test]
#[ignore]
async fn manage_without_recording_read_offers_no_recordings() {
    let base = account_daemon("n", Arc::default());
    let answer: Arc<Answerer> = Arc::new(move |method: &str, p: &Value| {
        if method == "remote.browsers" {
            let mut v = base(method, p)?;
            v["browsers"][0]["levels"] = json!(["use", "manage"]);
            v["browsers"][1]["levels"] = json!(["use", "recording.read"]);
            return Ok(v);
        }
        base(method, p)
    });
    let Some((_f, c, s, _d, _o)) = page_at("", answer).await else {
        return;
    };
    let card = format!(".remote-group[data-remote=\"{OFFICE}\"] [data-session=\"s_abcdefgh\"]");
    wait_for(&c, &s, &card).await;
    let buttons = texts(&c, &s, &format!("{card} button")).await;
    assert!(!buttons.iter().any(|b| b == "녹화 보기"), "{buttons:?}");
    visit(&c, &s, "/recordings").await;
    wait_offered(&c, &s, HOME).await;
    assert!(!offers(&c, &s, OFFICE).await);
}

/// The view shown is the address's (5a manual check 8, 13): going to a view whose reads are
/// slow does not leave the last view up meanwhile, and a view left before its read failed
/// does not write its error over the one shown now.
#[tokio::test]
#[ignore]
async fn the_view_shown_is_the_addresses() {
    let mode = Arc::new(Mutex::new(""));
    let m = mode.clone();
    let base = account_daemon("n", Arc::default());
    let answer: Arc<Answerer> = Arc::new(move |method: &str, p: &Value| {
        if method == "account.members" {
            match *m.lock().unwrap() {
                "silent" => return Err(("__silent__".into(), String::new())),
                "late_error" => return Err(("__after__".into(), "1:remote_failed".into())),
                _ => {}
            }
        }
        base(method, p)
    });
    let Some((_f, c, s, _d, _o)) = page_at("confirmations", answer).await else {
        return;
    };
    let heads = "[...document.querySelectorAll('#app h2')].map(h => h.textContent).join('|')";
    until(
        &c,
        &s,
        &format!("({heads}).startsWith('대기 중인 요청') || null"),
    )
    .await;
    // Slow: the confirmations view is not left up under /devices.
    *mode.lock().unwrap() = "silent";
    visit(&c, &s, "/devices").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let shown = eval(&c, &s, heads, false).await;
    assert!(
        !shown.as_str().unwrap().contains("대기 중인 요청"),
        "{shown}"
    );
    // Late failure: left for /confirmations, its error does not come over it.
    *mode.lock().unwrap() = "late_error";
    visit(&c, &s, "/settings").await;
    visit(&c, &s, "/devices").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    visit(&c, &s, "/confirmations").await;
    until(
        &c,
        &s,
        &format!("({heads}).startsWith('대기 중인 요청') || null"),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(1800)).await;
    let got = eval(
        &c,
        &s,
        &format!("({{ heads: {heads}, errors: [...document.querySelectorAll('#app .error')].map(p => p.textContent) }})"),
        false,
    )
    .await;
    assert_eq!(got["errors"], json!([]), "{got}");
    assert!(
        got["heads"].as_str().unwrap().starts_with("대기 중인 요청"),
        "{got}"
    );
}

/// Frame paths: the local form stays; a relay field is "r_" and 16 of [a-z2-7]; anything else
/// is refused by the browser (no request reaches the owner).
#[tokio::test]
#[ignore]
async fn remote_frame_paths_are_checked() {
    let Some((_f, c, s, d, _o)) = page_at("", account_daemon("n", Arc::default())).await else {
        return;
    };
    let t = "0123456789ABCDEF0123456789ABCDEF";
    let load = |path: String| {
        format!(
            "new Promise(ok => {{ const i = new Image(); i.onload = () => ok('loaded'); \
               i.onerror = () => ok('error'); i.src = {}; }})",
            json!(path)
        )
    };
    let good = [
        format!("frame/r_aaaaaaaa/{t}/000001.jpg"),
        format!("frame/{OFFICE}/r_aaaaaaaa/{t}/000001.jpg"),
    ];
    for p in &good {
        assert_eq!(
            eval(&c, &s, &load(p.clone()), false).await,
            json!("loaded"),
            "{p}"
        );
    }
    let frames = d.asked("recordings.frame");
    assert_eq!(frames[0].get("browser"), None, "{frames:?}");
    assert_eq!(frames[1]["browser"], OFFICE, "{frames:?}");
    let bad = [
        format!("frame/r_cccccccccccccccC/r_aaaaaaaa/{t}/000001.jpg"),
        format!("frame/r_ccccccccccccccc/r_aaaaaaaa/{t}/000001.jpg"),
        format!("frame/r_ccccccccccccccccc/r_aaaaaaaa/{t}/000001.jpg"),
        format!("frame/d_cccccccccccccccc/r_aaaaaaaa/{t}/000001.jpg"),
        format!("frame/r_cccccccccccccc1c/r_aaaaaaaa/{t}/000001.jpg"),
        format!("frame/local/r_aaaaaaaa/{t}/000001.jpg"),
        format!("frame/{OFFICE}/{OFFICE}/r_aaaaaaaa/{t}/000001.jpg"),
        format!("frame/{OFFICE}/r_aaaaaaaa/{t}/000001.png"),
    ];
    for p in &bad {
        assert_eq!(
            eval(&c, &s, &load(p.clone()), false).await,
            json!("error"),
            "{p}"
        );
    }
    assert_eq!(d.asked("recordings.frame").len(), 2);
}

/// A remote confirmation: on the page a card under "원격: home-mac (<relay id>)" answered by
/// remote.confirm.respond; as a native dialog on the person's window with its own title, the
/// line "원격: home-mac (<relay id>)" first, the remote machine's profile directory, and the
/// answer as confirmationAnswered. An account change's dialog: its sentence (each 「」 name in
/// an isolate of its own), the "주의" line, 승인 and 취소 (the default), no allowForSession.
#[tokio::test]
#[ignore]
async fn remote_confirmation_shows_a_remote_header_and_answers() {
    let log = common::DialogLog::new();
    let Some(f) = Fork::start(&[], Some((&log, "*=approve"))).await else {
        return;
    };
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let mut answers = owner.events();
    let pending = Arc::new(Mutex::new(vec![remote_pending(
        &"4a".repeat(16),
        "shopping",
        "home-mac",
    )]));
    let d = FakeDaemon::start(owner.clone(), events, account_daemon("n", pending));
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx, "confirmations").await;
    let card = format!(
        "[data-confirm=\"{}\"][data-remote=\"{HOME}\"]",
        "4a".repeat(16)
    );
    wait_for(&c, &s, &format!("{card}[data-ready=\"true\"] button")).await;
    assert_eq!(
        texts(&c, &s, &format!("{card} .remote-head")).await,
        [format!("원격: home-mac ({HOME})")]
    );
    let head = texts(&c, &s, &format!("{card} .card-head")).await;
    assert!(
        head[0].starts_with("세션 s_abcdefgh · 프로필 PegboardAgent-work"),
        "{head:?}"
    );
    // No allowForSession button when not offered.
    let mut offered = texts(&c, &s, &format!("{card} button")).await;
    offered.sort();
    assert_eq!(offered, ["거부", "허용"]);
    click_named(&c, &s, &card, "허용").await;
    assert_eq!(
        d.wait_asked("remote.confirm.respond").await,
        [json!({ "confirmId": "4a".repeat(16), "answer": "approve" })]
    );
    assert!(d.asked("confirmations.respond").is_empty());

    // The native dialog of a remote command. An agent window of the profile it names is
    // open, and the most recent: the dialog still goes to the person's window.
    owner
        .send(
            "Pegboard.openProfileWindow",
            json!({ "profileDirectory": "PegboardAgent-work" }),
            None,
        )
        .await
        .unwrap();
    let id = "4b".repeat(16);
    owner
        .send(
            "Pegboard.requestConfirmation",
            json!({ "confirmId": id, "kind": "command",
                    "remote": { "relay": HOME, "relayName": "home-mac" },
                    "sessionId": "s_abcdefgh", "sessionName": "shopping",
                    "profileDirectory": "PegboardAgent-work", "actionClass": "upload",
                    "details": [{ "label": "파일", "value": "a.pdf" }],
                    "offerAllowForSession": false }),
            None,
        )
        .await
        .unwrap();
    let shown = log.wait("confirm_shown", &id, 5).await;
    assert_eq!(shown["dialogKind"], "remote");
    // 거부 is drawn as 허용 is (as a local dialog's), and Return never presses 허용.
    assert_eq!(shown["defaultButtonStyle"], "default", "{shown}");
    assert_eq!(shown["approveIsDefault"], false, "{shown}");
    // On the person's window, not an agent's.
    assert_eq!(shown["profile"], "Default");
    let done = log.wait("confirm", &id, 10).await;
    let lines = common::DialogLog::lines(&done);
    assert_eq!(
        lines[0], "원격 기기의 에이전트가 허용을 요청합니다",
        "{lines:?}"
    );
    assert_eq!(lines[1], format!("원격: home-mac ({HOME})"), "{lines:?}");
    assert!(
        lines[2].starts_with("세션 s_abcdefgh · 프로필 PegboardAgent-work"),
        "{lines:?}"
    );
    assert_eq!(done["buttons"], json!(["허용", "거부"]));
    assert_eq!(done["defaultButton"], "거부");
    assert_eq!(done["pressed"], "approve");
    let mut got = None;
    for _ in 0..50 {
        if let Ok(Ok(e)) = tokio::time::timeout(Duration::from_millis(100), answers.recv()).await {
            if e.method == "Pegboard.confirmationAnswered" && e.params["confirmId"] == id {
                got = Some(e.params);
                break;
            }
        }
    }
    assert_eq!(got.unwrap()["answer"], "approve");

    // The account kind, in the daemon's words (names in 「」, the warning when two members
    // share a name).
    let id = "4c".repeat(16);
    let summary = "「laptop-2」에 「office-mac」의 화면 조작 권한을 추가합니다";
    let twins = "이름이 같은 기기나 릴레이가 있습니다: 「laptop-2」. ID를 확인하세요.";
    owner
        .send(
            "Pegboard.requestConfirmation",
            json!({ "confirmId": id, "kind": "account", "summary": summary,
                    "details": [{ "label": "권한", "value": "screen.input" },
                                { "label": "주의", "value": twins }],
                    "offerAllowForSession": false }),
            None,
        )
        .await
        .unwrap();
    let done = log.wait("confirm", &id, 10).await;
    let lines = common::DialogLog::lines(&done);
    assert_eq!(lines[0], "Pegboard 계정 변경");
    assert_eq!(lines[1], summary);
    // Each quoted name is isolated from the sentence (a right-to-left name cannot reorder it).
    assert_eq!(
        done["lines"][1],
        "「\u{2068}laptop-2\u{2069}」에 「\u{2068}office-mac\u{2069}」의 화면 조작 권한을 추가합니다"
    );
    assert!(lines.contains(&twins.to_string()), "{lines:?}");
    assert!(
        done["lines"].as_array().unwrap().contains(&json!(
            "이름이 같은 기기나 릴레이가 있습니다: 「\u{2068}laptop-2\u{2069}」. ID를 확인하세요."
        )),
        "{done}"
    );
    assert_eq!(done["buttons"], json!(["승인", "취소"]));
    assert_eq!(done["defaultButton"], "취소");
    assert_eq!(done["dialogKind"], "account");
    // 취소 is drawn as 승인 is, and Return never presses 승인.
    let shown = log.wait("confirm_shown", &id, 5).await;
    assert_eq!(shown["defaultButtonStyle"], "default", "{shown}");
    assert_eq!(shown["approveIsDefault"], false, "{shown}");
}

/// A remote command's dialog whose window closes (the browser quitting, the person closing
/// the window) answers nothing: the remote's own time limit does, and a deny sent from here
/// would be taken there as a person's (5a manual check). It is logged closed, not pressed.
#[tokio::test]
#[ignore]
async fn remote_dialog_whose_window_closes_answers_nothing() {
    let log = common::DialogLog::new();
    let Some(f) = Fork::start(&[], Some((&log, "*=none"))).await else {
        return;
    };
    let (owner, _events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let mut answers = owner.events();
    tab_in(&owner, &ctx, "about:blank").await;
    let id = "4d".repeat(16);
    owner
        .send(
            "Pegboard.requestConfirmation",
            json!({ "confirmId": id, "kind": "command",
                    "remote": { "relay": HOME, "relayName": "home-mac" },
                    "sessionId": "s_abcdefgh", "sessionName": "shopping",
                    "profileDirectory": "PegboardAgent-work", "actionClass": "state",
                    "details": [{ "label": "쿠키", "value": "a" }],
                    "offerAllowForSession": false }),
            None,
        )
        .await
        .unwrap();
    log.wait("confirm_shown", &id, 5).await;
    // Every page of the person's profile: its windows close.
    let targets = owner
        .send("Target.getTargets", json!({}), None)
        .await
        .unwrap();
    let pages: Vec<Value> = targets["targetInfos"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["type"] == "page" && t["browserContextId"] == ctx.as_str())
        .map(|t| t["targetId"].clone())
        .collect();
    assert!(!pages.is_empty());
    for page in pages {
        owner
            .send("Target.closeTarget", json!({ "targetId": page }), None)
            .await
            .unwrap();
    }
    let done = log.wait("confirm", &id, 5).await;
    assert_eq!(
        (&done["pressed"], &done["closed"]),
        (&Value::Null, &json!("window_closed")),
        "{done}"
    );
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while let Ok(Ok(e)) = tokio::time::timeout_at(deadline, answers.recv()).await {
        assert!(
            !(e.method == "Pegboard.confirmationAnswered" && e.params["confirmId"] == id),
            "answered: {}",
            e.params
        );
    }
}

/// requestConfirmation's kinds and their fields (ui-protocol-5a.md section 4): every breach
/// is refused (-32000) and shows nothing; at most 8 remote or account dialogs (the rest kept
/// for local ones), one remote per relay.
#[tokio::test]
#[ignore]
async fn confirmation_kinds_are_checked() {
    let log = common::DialogLog::new();
    let Some(f) = Fork::start(&[], Some((&log, "*=none"))).await else {
        return;
    };
    let (owner, _events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let id = |n: u32| format!("{:032x}", 0xabc0_0000_u64 + u64::from(n));
    let remote = |n: u32, relay: &str| {
        json!({ "confirmId": id(n), "kind": "command",
                "remote": { "relay": relay, "relayName": "home-mac" },
                "sessionId": "s_abcdefgh", "sessionName": "n", "profileDirectory": "PegboardAgent",
                "actionClass": "state", "details": [], "offerAllowForSession": false })
    };
    let account = |n: u32| {
        json!({ "confirmId": id(n), "kind": "account", "summary": "s", "details": [],
                "offerAllowForSession": false })
    };
    let with = |mut p: Value, key: &str, v: Value| {
        if v.is_null() {
            p.as_object_mut().unwrap().remove(key);
        } else {
            p[key] = v;
        }
        p
    };
    let refused = [
        with(account(1), "kind", json!("other")),
        with(account(1), "kind", json!("")),
        with(account(1), "summary", Value::Null),
        with(account(1), "summary", json!("")),
        with(account(1), "summary", json!("가".repeat(301))),
        with(account(1), "sessionId", json!("s_abcdefgh")),
        with(account(1), "browserContextId", json!(ctx)),
        with(account(1), "offerAllowForSession", json!(true)),
        with(
            account(1),
            "remote",
            json!({ "relay": HOME, "relayName": "x" }),
        ),
        with(remote(1, HOME), "summary", json!("s")),
        with(remote(1, HOME), "browserContextId", json!(ctx)),
        with(remote(1, HOME), "targetIds", json!([])),
        with(remote(1, HOME), "sessionName", Value::Null),
        with(remote(1, HOME), "actionClass", json!("eval")),
        with(remote(1, HOME), "profileDirectory", json!("Default")),
        with(
            remote(1, HOME),
            "remote",
            json!({ "relay": "r_DDDDDDDDDDDDDDDD", "relayName": "x" }),
        ),
        with(
            remote(1, HOME),
            "remote",
            json!({ "relay": "r_ddd", "relayName": "x" }),
        ),
        with(
            remote(1, HOME),
            "remote",
            json!({ "relay": HOME, "relayName": "가".repeat(62) }),
        ),
        with(
            remote(1, HOME),
            "remote",
            json!({ "relay": HOME, "relayName": "" }),
        ),
        // A local command without its agent context is never moved to a person's window.
        with(
            with(remote(1, HOME), "remote", Value::Null),
            "kind",
            Value::Null,
        ),
    ];
    for p in &refused {
        let r = owner
            .send("Pegboard.requestConfirmation", p.clone(), None)
            .await;
        let e = format!("{:#}", r.expect_err(&format!("taken: {p}")));
        assert!(e.contains("-32000"), "{p}: {e}");
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(log.dialogs().is_empty(), "{:?}", log.entries());
    // One remote per relay.
    owner
        .send("Pegboard.requestConfirmation", remote(2, HOME), None)
        .await
        .unwrap();
    assert!(owner
        .send("Pegboard.requestConfirmation", remote(3, HOME), None)
        .await
        .is_err());
    owner
        .send("Pegboard.requestConfirmation", remote(4, OFFICE), None)
        .await
        .unwrap();
    // Eight on a person's window at most.
    for n in 5..11 {
        owner
            .send("Pegboard.requestConfirmation", account(n), None)
            .await
            .unwrap();
    }
    assert!(owner
        .send("Pegboard.requestConfirmation", account(11), None)
        .await
        .is_err());
}

/// Names, addresses and confirmation texts with HTML in every new view are text: no script
/// ran, no link but the left ones, no image but the replay's.
#[tokio::test]
#[ignore]
async fn remote_text_is_text_in_every_new_view() {
    let pending = Arc::new(Mutex::new(vec![remote_pending(
        &"5a".repeat(16),
        EVIL,
        EVIL,
    )]));
    let Some((_f, c, s, _d, _o)) = page_at("", account_daemon(EVIL, pending)).await else {
        return;
    };
    wait_for(
        &c,
        &s,
        &format!(".remote-group[data-remote=\"{OFFICE}\"] [data-session]"),
    )
    .await;
    for path in [
        "/recordings".to_string(),
        "/confirmations".into(),
        "/settings".into(),
        "/devices".into(),
        format!("/remote/{OFFICE}/s_abcdefgh"),
        format!("/recordings/{OFFICE}/r_aaaaaaaa"),
    ] {
        visit(&c, &s, &path).await;
        tokio::time::sleep(Duration::from_millis(1000)).await;
    }
    let got = eval(
        &c,
        &s,
        &format!(
            "({{ pwned: typeof window.pwned, \
               links: [...document.querySelectorAll('a[href]')].filter(a => !a.closest('nav')).length, \
               nav: {NAV}, \
               foreignImgs: [...document.querySelectorAll('img')].filter(i => i.id !== 'frame').length, \
               title: document.title }})"
        ),
        false,
    )
    .await;
    let title = if is_react(&c, &s).await {
        "(1) Pegboard"
    } else {
        "Pegboard"
    };
    assert_eq!(
        got,
        json!({ "pwned": "undefined", "links": 0, "foreignImgs": 0, "title": title,
                "nav": "/ /recordings /confirmations /settings /devices" })
    );
    // The text came through as text.
    visit(&c, &s, "/").await;
    wait_for(&c, &s, "[data-confirm] .remote-head").await;
    assert_eq!(
        texts(&c, &s, "[data-confirm] .remote-head").await,
        [format!("원격: {EVIL} ({HOME})")]
    );
    // The audit line is text too, in the relay audit's fields.
    visit(&c, &s, "/devices").await;
    wait_for(&c, &s, &format!("button[data-audit=\"{OFFICE}\"]")).await;
    tokio::time::sleep(SETTLE).await;
    click(&c, &s, &format!("button[data-audit=\"{OFFICE}\"]")).await;
    wait_for(&c, &s, ".audit-lines li").await;
    let audit = texts(&c, &s, ".audit-lines li").await;
    assert!(audit[0].contains(EVIL), "{audit:?}");
    assert!(audit[0].contains("session.list"), "{audit:?}");
    assert_eq!(
        eval(&c, &s, "typeof window.pwned", false).await,
        json!("undefined")
    );
}

/// The devices view shows the members of the verified log; what the server says is shown as
/// its word and never as a member's name; grant buttons only on the relay this machine
/// manages, ungrant also on its own column; approving a new member is a terminal command.
#[tokio::test]
#[ignore]
async fn devices_view_shows_the_verified_log_not_presence_names() {
    let Some((_f, c, s, _d, _o)) = page_at("devices", account_daemon("n", Arc::default())).await
    else {
        return;
    };
    wait_for(&c, &s, "[data-member]").await;
    let names = texts(&c, &s, "[data-member] .name").await;
    assert_eq!(
        names,
        ["this-mac (이 기기)", "laptop n", "office n", "home-mac"]
    );
    assert!(!names.iter().any(|n| n.contains("server-said")));
    // (In the relay's own row, or in a part of its own.)
    let presence = texts(
        &c,
        &s,
        &format!("[data-member=\"{OFFICE}\"] .pilot-state, section.presence"),
    )
    .await;
    assert!(presence[0].contains("서버가 알려 준 상태"), "{presence:?}");
    assert!(presence[0].contains("server-said"), "{presence:?}");
    // Grant buttons on office (manage) only.
    let grants = texts(&c, &s, "button[data-change=\"grant\"]").await;
    assert_eq!(grants.len(), 2, "{grants:?}");
    assert!(texts(
        &c,
        &s,
        &format!("[data-relay=\"{HOME}\"] button[data-change=\"grant\"]")
    )
    .await
    .is_empty());
    // On home (no manage) only this machine's own levels can be given up.
    let own =
        format!("[data-relay=\"{HOME}\"][data-device=\"{ME}\"] button[data-change=\"ungrant\"]");
    assert_eq!(texts(&c, &s, &own).await.len(), 2);
    // This machine cannot remove itself here.
    assert!(texts(
        &c,
        &s,
        &format!("[data-member=\"{ME}\"] button[data-change=\"remove\"]")
    )
    .await
    .is_empty());
    assert_eq!(
        texts(&c, &s, "button[data-audit]").await,
        ["감사 기록 보기: office n"]
    );
    let body = eval(&c, &s, "document.getElementById('app').textContent", false).await;
    assert!(
        body.as_str().unwrap().contains("pegboard approve <코드>"),
        "{body}"
    );
}

/// Settings: "이 기기" (the 3-3 recording settings and policy.local) and "모든 기기"
/// (settings.sync with its version, the warning when behind); a stale version is a conflict
/// that reads again. Without an account "모든 기기" is not there.
#[tokio::test]
#[ignore]
async fn settings_scopes_this_device_and_all_devices() {
    let base = account_daemon("n", Arc::default());
    // More changes than the dialog shows uncut: bad_params before any dialog (the daemon's).
    let answer: Arc<Answerer> = Arc::new(move |method: &str, p: &Value| {
        if method == "settings.sync.set" && p["settings"]["recording"]["maxAgeDays"] == 999 {
            return Err((
                "bad_params".into(),
                "too many changed lines to show; save fewer at a time".into(),
            ));
        }
        base(method, p)
    });
    let Some((_f, c, s, d, _o)) = page_at("settings", answer).await else {
        return;
    };
    wait_for(&c, &s, "[data-scope=\"all\"] #save-sync").await;
    wait_for(&c, &s, "[data-scope=\"device\"] #save").await;
    wait_for(&c, &s, "[data-scope=\"device\"] #save-local-policy").await;
    let all = texts(&c, &s, "[data-scope=\"all\"]").await;
    assert!(all[0].contains("현재 버전 3"), "{all:?}");
    assert!(all[0].contains("새 설정(버전 4)"), "{all:?}");
    // Save all devices, once it holds still.
    show_scope(&c, &s, "all").await;
    wait_for(&c, &s, "section.sync[data-ready=\"true\"]").await;
    click(&c, &s, "#save-sync").await;
    let sent = d.wait_asked("settings.sync.set").await;
    assert_eq!(sent[0]["basedOn"], 3);
    assert_eq!(sent[0]["settings"]["policy"]["deny"], json!(["eval"]));
    assert_eq!(sent[0]["settings"]["relays"][OFFICE]["maxSessions"], 2);
    assert_eq!(sent[0]["settings"].get("version"), None);
    // This device's policy. (The sync save draws the view again: a click on the part that was
    // there, or on a still dim button, sends nothing; click again once the new part is still.)
    show_scope(&c, &s, "device").await;
    let mut sent = Vec::new();
    for _ in 0..10 {
        wait_for(&c, &s, "section.local-policy[data-ready=\"true\"]").await;
        click(&c, &s, "#save-local-policy").await;
        for _ in 0..10 {
            sent = d.asked("policy.local.set");
            if !sent.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if !sent.is_empty() {
            break;
        }
    }
    assert!(!sent.is_empty(), "policy.local.set was not asked");
    assert_eq!(sent[0]["expectedVersion"], "142-0123456789abcdef");
    assert_eq!(sent[0]["policy"]["forbidPrivateNetwork"], true);
    assert_eq!(sent[0]["policy"]["forbidRecordExtras"], json!(["network"]));
    // A stale version: conflict, said, read again.
    let stale = eval(
        &c,
        &s,
        &request_js("settings.sync.set", r#"{"settings":{},"basedOn":1}"#),
        true,
    )
    .await;
    assert_eq!(stale["err"]["code"], "conflict", "{stale}");
    // Too much at once: the daemon's message and how to go on (save in parts).
    show_scope(&c, &s, "all").await;
    wait_for(&c, &s, "section.sync[data-ready=\"true\"]").await;
    eval(
        &c,
        &s,
        "(() => { const i = document.querySelector('section.sync input[type=number]'); \
           i.value = '999'; i.dispatchEvent(new Event('input', { bubbles: true })); return true; })()",
        false,
    )
    .await;
    click(&c, &s, "#save-sync").await;
    let said = until(
        &c,
        &s,
        "(() => { const n = document.querySelector('[role=status]'); \
           return n && n.textContent.includes('나눠') ? n.textContent : null; })()",
    )
    .await;
    assert!(
        said.as_str().unwrap().contains("save fewer at a time"),
        "{said}"
    );

    // No account: no "모든 기기".
    let Some((_f2, c2, s2, _d2, _o2)) = page_at("settings", no_account_daemon()).await else {
        return;
    };
    wait_for(&c2, &s2, "[data-scope=\"device\"] #save").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(texts(&c2, &s2, "[data-scope=\"all\"]").await.is_empty());
}

/// 3-3's refusals hold on the new paths: an agent's session neither sees nor opens
/// chrome://pegboard/devices (or a remote recording), and an extension cannot open the page.
#[tokio::test]
#[ignore]
async fn agent_profile_and_extensions_still_cannot_reach_the_page() {
    std::env::set_var("PEGBOARD_TEST_HOOKS", "1");
    if test_fork_binary().is_none() {
        eprintln!("skipped: needs PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>");
        return;
    }
    let fx = common::session_fixture().await;
    let client = common::client(&fx.endpoint).await;
    let tab = client.attach(&fx.first_target).await.unwrap();
    for path in [
        "devices".to_string(),
        format!("recordings/{OFFICE}/r_aaaaaaaa"),
        format!("frame/{OFFICE}/r_aaaaaaaa/0123456789ABCDEF0123456789ABCDEF/000001.jpg"),
    ] {
        let _ = client
            .send(
                "Page.navigate",
                json!({ "url": format!("{PAGE}{path}") }),
                Some(&tab),
            )
            .await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let send = client
            .evaluate(&tab, "typeof (window.chrome && chrome.send)")
            .await
            .unwrap_or(json!("undefined"));
        assert_eq!(send, json!("undefined"), "{path}");
    }
    // openUi takes none of the new paths (the daemon opens only its 3-3 ones).
    for path in [
        "devices",
        "remote",
        "recordings/r_cccccccccccccccc/r_aaaaaaaa",
    ] {
        assert!(
            fx.browser
                .conn
                .send("Pegboard.openUi", json!({ "path": path }), None)
                .await
                .is_err(),
            "{path}"
        );
    }
    fx.shutdown().await;

    // An extension (the 3-3 probe) cannot open the page.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ui-probe-extension");
    let Some(f) = Fork::start(
        &[
            format!("--load-extension={}", dir.display()),
            "--disable-features=DisableLoadExtensionCommandLineSwitch".to_string(),
        ],
        None,
    )
    .await
    else {
        return;
    };
    let (_owner, _events) = f.owner().await;
    let c = f.session().await;
    let mut worker = None;
    for _ in 0..100 {
        let r = c.send("Target.getTargets", json!({}), None).await.unwrap();
        worker = r["targetInfos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| {
                t["type"] == "service_worker"
                    && t["url"]
                        .as_str()
                        .is_some_and(|u| u.starts_with("chrome-extension://"))
            })
            .map(|t| t["targetId"].as_str().unwrap().to_string());
        if worker.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let w = c.attach(&worker.expect("no probe worker")).await.unwrap();
    until(&c, &w, "typeof self.probe === 'function' ? 1 : null").await;
    let out = c.evaluate(&w, "self.probe('open')").await.unwrap();
    for way in ["create", "update", "window"] {
        assert!(
            out[way].as_str().unwrap().contains("Cannot navigate to"),
            "{way}: {out}"
        );
    }
    assert!(!page_targets(&c)
        .await
        .unwrap()
        .iter()
        .any(|t| t.url.starts_with("chrome://pegboard")));
}

/// Five left links, the fifth /devices; a remote session's view is not a link and "지금" is
/// the current one there; the now view has each relay's "원격" group (use only).
#[tokio::test]
#[ignore]
async fn left_links_are_five_with_devices_and_remote_view_marks_now() {
    let Some((_f, c, s, _d, _o)) = page_at("", account_daemon("n", Arc::default())).await else {
        return;
    };
    assert_eq!(
        eval(&c, &s, NAV, false).await,
        json!("/ /recordings /confirmations /settings /devices")
    );
    assert_eq!(
        texts(&c, &s, &format!("{LINKS} a[data-view=\"devices\"]")).await,
        ["기기"]
    );
    wait_for(
        &c,
        &s,
        &format!(".remote-group[data-remote=\"{OFFICE}\"] [data-session=\"s_abcdefgh\"]"),
    )
    .await;
    assert_eq!(texts(&c, &s, ".remote-group").await.len(), 2);
    click(
        &c,
        &s,
        &format!("[data-remote=\"{OFFICE}\"] [data-session] button:last-child"),
    )
    .await;
    wait_for(&c, &s, "#app .session[data-remote]").await;
    assert_eq!(
        eval(&c, &s, "location.pathname", false).await,
        json!(format!("/remote/{OFFICE}/s_abcdefgh"))
    );
    assert_eq!(
        eval(
            &c,
            &s,
            "[...document.querySelectorAll('nav[aria-label=\"Pegboard\"] [aria-current=\"page\"]')].map(e => e.dataset.view)",
            false
        )
        .await,
        json!(["now"])
    );
    click(&c, &s, &format!("{LINKS} a[data-view=\"devices\"]")).await;
    assert_eq!(
        eval(
            &c,
            &s,
            "[...document.querySelectorAll('nav[aria-label=\"Pegboard\"] [aria-current=\"page\"]')].map(e => e.dataset.view)",
            false
        )
        .await,
        json!(["devices"])
    );
}

/// A remote card that just came and the devices view's buttons are dim for a second: a click
/// then sends nothing; once they held still a click goes. No phase 5a change leaves the
/// browser without a person's input (needs_click), whatever the page asks.
#[tokio::test]
#[ignore]
async fn remote_cards_and_device_buttons_are_dim_for_a_second() {
    let pending = Arc::new(Mutex::new(Vec::new()));
    let Some((_f, c, s, d, owner)) = page_at("", account_daemon("n", pending.clone())).await else {
        return;
    };
    for method in CHANGES {
        let r = eval(&c, &s, &request_js(method, "{}"), false).await;
        assert_eq!(r["err"]["code"], "needs_click", "{method}: {r}");
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    for method in CHANGES {
        assert!(d.asked(method).is_empty(), "{method} reached the daemon");
    }
    // A remote card comes: at once a click does nothing.
    *pending.lock().unwrap() = vec![remote_pending(&"6a".repeat(16), "n", "home-mac")];
    owner
        .send(
            "Pegboard.uiNotify",
            json!({ "topics": ["confirmations"] }),
            None,
        )
        .await
        .unwrap();
    let card = format!("[data-confirm=\"{}\"]", "6a".repeat(16));
    wait_for(&c, &s, &format!("{card} button")).await;
    click_named(&c, &s, &card, "허용").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("remote.confirm.respond").is_empty());
    wait_for(&c, &s, &format!("{card}[data-ready=\"true\"]")).await;
    click_named(&c, &s, &card, "허용").await;
    d.wait_asked("remote.confirm.respond").await;
    // The devices view's buttons.
    click(&c, &s, &format!("{LINKS} a[data-view=\"devices\"]")).await;
    let give = format!(
        "[data-relay=\"{OFFICE}\"][data-device=\"{LAPTOP}\"] button[data-change=\"grant\"]"
    );
    wait_for(&c, &s, &give).await;
    click(&c, &s, &give).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("account.grant").is_empty());
    wait_for(
        &c,
        &s,
        &format!("[data-relay=\"{OFFICE}\"][data-device=\"{LAPTOP}\"][data-ready=\"true\"]"),
    )
    .await;
    click(&c, &s, &give).await;
    let sent = d.wait_asked("account.grant").await;
    assert_eq!(sent[0]["relay"], OFFICE);
    assert_eq!(sent[0]["device"], LAPTOP);
}

/// An account change and a synced settings save wait for the person's dialog: the browser
/// gives each of the five 90 s, not 15 (all asked at once, each answered after 20 s).
#[tokio::test]
#[ignore]
async fn account_changes_wait_past_fifteen_seconds() {
    const SLOW: [&str; 6] = [
        "account.grant",
        "account.ungrant",
        "account.rename",
        "account.remove",
        "settings.sync.set",
        "remote.recordings.get",
    ];
    let base = account_daemon("n", Arc::default());
    let answer: Arc<Answerer> = Arc::new(move |method: &str, p: &Value| {
        if SLOW.contains(&method) {
            return Err(("__after__".into(), "20".into()));
        }
        base(method, p)
    });
    let Some((_f, c, s, d, _o)) = page_at("", answer).await else {
        return;
    };
    let ask = |n: u64, method: &'static str, params: Value| {
        let c = &c;
        let s = &s;
        async move {
            // Each with a person's input of its own (a change takes one), one after another
            // (two inputs at once may land as one activation), all waiting together.
            tokio::time::sleep(Duration::from_millis(500 * n)).await;
            let gesture = method != "remote.recordings.get";
            let r = eval(c, s, &request_js(method, &params.to_string()), gesture).await;
            (method, r)
        }
    };
    let levels = json!({ "relay": OFFICE, "device": LAPTOP, "levels": ["use"] });
    let got = tokio::join!(
        ask(0, "account.grant", levels.clone()),
        ask(1, "account.ungrant", levels),
        ask(
            2,
            "account.rename",
            json!({ "member": LAPTOP, "name": "x" })
        ),
        ask(3, "account.remove", json!({ "member": LAPTOP })),
        ask(
            4,
            "settings.sync.set",
            json!({ "settings": { "policy": { "deny": [] } }, "basedOn": 3 })
        ),
        // remote.recordings.get has 30 s, as recordings.get.
        ask(
            5,
            "remote.recordings.get",
            json!({ "browser": OFFICE, "recordingId": "r_aaaaaaaa" })
        ),
    );
    for (method, r) in [got.0, got.1, got.2, got.3, got.4, got.5] {
        assert!(r.get("ok").is_some(), "{method}: {r}");
    }
    for method in SLOW {
        assert_eq!(d.asked(method).len(), 1, "{method}");
    }
}

/// While the tab is captured the devices view shows the band only, its reads (remote.browsers,
/// account.members) are refused and a remote frame does not load; afterwards it reads again.
/// (The capture is a web page's getDisplayMedia in another tab, as e2e_webui's.)
#[tokio::test]
#[ignore]
async fn remote_views_hide_while_the_tab_is_captured() {
    let Some(f) = Fork::start(
        &["--auto-select-tab-capture-source-by-title=pb-captured".to_string()],
        None,
    )
    .await
    else {
        return;
    };
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let d = FakeDaemon::start(owner.clone(), events, account_daemon("n", Arc::default()));
    let fx = common::fixture().await;
    let c = f.session().await;
    let (a_target, a) = open_page(&c, &ctx, "devices").await;
    wait_for(&c, &a, "[data-member]").await;
    c.navigate(&a, &format!("{}/", fx.origin)).await.unwrap();
    until(&c, &a, "document.readyState === 'complete' ? 1 : null").await;
    eval(&c, &a, "document.title = 'pb-captured'; true", false).await;
    let (_, b) = tab_in(&c, &ctx, &format!("{}/", fx.origin)).await;
    until(&c, &b, "document.readyState === 'complete' ? 1 : null").await;
    let started = eval(
        &c,
        &b,
        "navigator.mediaDevices.getDisplayMedia({ video: true }).then(st => { window.st = st; \
           return 'live'; }, e => 'error: ' + e.name)",
        true,
    )
    .await;
    assert_eq!(started, json!("live"));
    c.send(
        "Target.activateTarget",
        json!({ "targetId": a_target }),
        None,
    )
    .await
    .unwrap();
    let h = c
        .send("Page.getNavigationHistory", json!({}), Some(&a))
        .await
        .unwrap();
    let back = h["entries"][h["currentIndex"].as_u64().unwrap() as usize - 1]["id"].clone();
    c.send(
        "Page.navigateToHistoryEntry",
        json!({ "entryId": back }),
        Some(&a),
    )
    .await
    .unwrap();
    until(
        &c,
        &a,
        "location.href.startsWith('chrome://pegboard') && document.body.dataset.ready || null",
    )
    .await;
    until(
        &c,
        &a,
        "(document.getElementById('captured')?.hidden ?? true) ? null : 1",
    )
    .await;
    assert_eq!(
        eval(&c, &a, "document.querySelectorAll('#app *').length", false).await,
        json!(0)
    );
    for method in ["remote.browsers", "account.members", "settings.sync.get"] {
        let r = eval(&c, &a, &request_js(method, "{}"), false).await;
        assert_eq!(r["err"]["code"], "being_captured", "{method}: {r}");
    }
    let frames = d.asked("recordings.frame").len();
    let img = eval(
        &c,
        &a,
        &format!(
            "new Promise(ok => {{ const i = new Image(); i.onload = () => ok('loaded'); \
               i.onerror = () => ok('error'); \
               i.src = 'frame/{OFFICE}/r_aaaaaaaa/0123456789ABCDEF0123456789ABCDEF/000001.jpg'; }})"
        ),
        false,
    )
    .await;
    assert_eq!(img, json!("error"));
    assert_eq!(d.asked("recordings.frame").len(), frames);
    eval(
        &c,
        &b,
        "window.st.getTracks().forEach(t => t.stop()); true",
        false,
    )
    .await;
    until(
        &c,
        &a,
        "(document.getElementById('captured')?.hidden ?? true) && document.querySelector('[data-member]') ? 1 : null",
    )
    .await;
}

/// A remote session and a remote confirmation name the remote machine's browser profile
/// directory (3a-8), never the relay's pegboard profile name or this window's profile.
#[tokio::test]
#[ignore]
async fn remote_profile_shows_the_directory_name() {
    let pending = Arc::new(Mutex::new(vec![remote_pending(
        &"7a".repeat(16),
        "n",
        "home-mac",
    )]));
    let Some((_f, c, s, _d, _o)) = page_at("", account_daemon("n", pending)).await else {
        return;
    };
    wait_for(
        &c,
        &s,
        &format!("[data-remote=\"{OFFICE}\"] [data-session] .meta"),
    )
    .await;
    let meta = texts(
        &c,
        &s,
        &format!("[data-remote=\"{OFFICE}\"] [data-session] .meta"),
    )
    .await;
    assert!(meta[0].contains("프로필 PegboardAgent-work"), "{meta:?}");
    assert!(!meta[0].contains("default"), "{meta:?}");
    let head = texts(&c, &s, "[data-confirm] .card-head .meta").await;
    assert!(
        head[0].starts_with(" · 프로필 PegboardAgent-work"),
        "{head:?}"
    );
}

// ---- the review of the browser side (local cards first, the 1 s lock everywhere, names) ----

/// `n` relays of the account where this machine holds `use` (ids "r_" and 16 of [a-z2-7]).
fn many_relays(n: usize) -> Vec<Value> {
    (0..n)
        .map(|i| {
            let c = (b'a' + i as u8) as char;
            json!({ "browser": format!("r_{}{c}", "e".repeat(15)), "name": format!("relay {c}"),
                    "os": "macos", "online": true, "version": "0.5.0", "levels": ["use"],
                    "confirm": "off" })
        })
        .collect()
}

/// The now view shows this machine's waiting confirmation as soon as the overview is read,
/// while the relays never answer: the remote reads wait their turn (at most 6 at once, the
/// rest of the page's 16 kept), so the overview read again on each notice is never `busy`,
/// the view never fails as a whole, and the local card is answered.
#[tokio::test]
#[ignore]
async fn local_cards_come_first_and_remote_reads_take_turns() {
    let local = "8a".repeat(16);
    let pending = local_pending(&local);
    let base = account_daemon("n", Arc::default());
    let relays = many_relays(20);
    let answer: Arc<Answerer> = Arc::new(move |method: &str, p: &Value| match method {
        "overview" => {
            let mut o = base(method, p)?;
            o["pending"] = json!([pending.clone()]);
            Ok(o)
        }
        "remote.browsers" => Ok(json!({ "me": { "id": ME, "name": "this-mac" },
                                         "browsers": relays.clone() })),
        // A relay that never answers (the browser's 15 s limit ends each).
        "remote.sessions" => Err(("__silent__".into(), String::new())),
        _ => base(method, p),
    });
    let Some(f) = Fork::start(&[], None).await else {
        return;
    };
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let d = FakeDaemon::start(owner.clone(), events, answer);
    let c = f.session().await;
    let (_, s) = tab_in(&c, &ctx, PAGE).await;
    let card = format!("[data-confirm=\"{local}\"]");
    // Within a few seconds, not after the relays' 15 s.
    let started = std::time::Instant::now();
    wait_for(&c, &s, &card).await;
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let asked = d.asked("remote.sessions").len();
    assert!((1..=6).contains(&asked), "{asked} remote reads at once");
    // Notices: each reads the overview again; none is busy, the view stays.
    for _ in 0..6 {
        owner
            .send(
                "Pegboard.uiNotify",
                json!({ "topics": ["confirmations", "sessions"] }),
                None,
            )
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(d.asked("overview").len() >= 4);
    assert_eq!(
        eval(
            &c,
            &s,
            "document.querySelector('#app > .error, #app > .pilot-view > .error') ? document.querySelector('#app > .error, #app > .pilot-view > .error').textContent : null",
            false
        )
        .await,
        Value::Null
    );
    assert!(d.asked("remote.sessions").len() <= 6);
    wait_for(&c, &s, &format!("{card}[data-ready=\"true\"]")).await;
    click_named(&c, &s, &card, "허용").await;
    assert_eq!(
        d.wait_asked("confirmations.respond").await,
        [json!({ "confirmId": local, "answer": "approve" })]
    );
}

/// With the 8 remote or account dialogs of a person's window all open, this machine's own
/// confirmations still show (the other 8 of the 16 are theirs), and the 17th is refused.
#[tokio::test]
#[ignore]
async fn person_dialogs_leave_room_for_local_ones() {
    let log = common::DialogLog::new();
    let Some(f) = Fork::start(&[], Some((&log, "*=none"))).await else {
        return;
    };
    let (owner, _events) = f.owner().await;
    let id = |n: u32| format!("{:032x}", 0xbee0_0000_u64 + u64::from(n));
    for n in 0..8 {
        owner
            .send(
                "Pegboard.requestConfirmation",
                json!({ "confirmId": id(n), "kind": "account", "summary": format!("s{n}"),
                        "details": [], "offerAllowForSession": false }),
                None,
            )
            .await
            .unwrap();
    }
    assert!(owner
        .send(
            "Pegboard.requestConfirmation",
            json!({ "confirmId": id(8), "kind": "account", "summary": "s8",
                    "details": [], "offerAllowForSession": false }),
            None,
        )
        .await
        .is_err());
    // An agent profile's window and tab, as the daemon's session has them.
    let dir = "PegboardAgent-room";
    let ctx = owner
        .send(
            "Pegboard.openProfileWindow",
            json!({ "profileDirectory": dir }),
            None,
        )
        .await
        .unwrap()["browserContextId"]
        .as_str()
        .unwrap()
        .to_string();
    let tab = owner
        .send(
            "Pegboard.createGroup",
            json!({ "browserContextId": ctx, "title": "t", "color": "blue" }),
            None,
        )
        .await
        .unwrap()["targetId"]
        .as_str()
        .unwrap()
        .to_string();
    let local = |n: u32| {
        json!({ "confirmId": id(n), "browserContextId": ctx, "targetIds": [tab],
                "sessionId": "s_0123abcd", "sessionName": "local", "profileDirectory": dir,
                "actionClass": "state", "details": [{ "label": "출처", "value": "https://a.test" }],
                "offerAllowForSession": false })
    };
    for n in 10..18 {
        owner
            .send("Pegboard.requestConfirmation", local(n), None)
            .await
            .unwrap_or_else(|e| panic!("local {n}: {e:#}"));
    }
    let shown = log.wait("confirm_shown", &id(10), 5).await;
    assert_eq!(shown["dialogKind"], "command");
    assert_eq!(shown["profile"], dir);
    // Sixteen open: the next is refused, whatever its kind.
    assert!(owner
        .send("Pegboard.requestConfirmation", local(18), None)
        .await
        .is_err());
}

/// `sel`'s element made again by a render (a notice of `topic`): the old one marked first,
/// then waited out.
async fn rendered_again(c: &CdpConn, s: &str, owner: &CdpConn, topic: &str, sel: &str) {
    eval(
        c,
        s,
        &format!(
            "window.__old = document.querySelector({}); true",
            json!(sel)
        ),
        false,
    )
    .await;
    owner
        .send("Pegboard.uiNotify", json!({ "topics": [topic] }), None)
        .await
        .unwrap();
    until(
        c,
        s,
        &format!(
            "(() => {{ const e = document.querySelector({}); return e && e !== window.__old ? 1 : null; }})()",
            json!(sel)
        ),
    )
    .await;
}

/// Every change button of the devices and settings views is dim for a second after a render
/// (빼기, 이름 바꾸기 and its 이름 저장, 폐기, both saves): a click then does nothing; once it
/// held still it goes. 폐기 armed says what it does and goes back after 5 s. The rename field
/// starts from the log's name, or empty for a name the daemon escaped; while it is open a
/// notice does not read the view again over it.
#[tokio::test]
#[ignore]
async fn every_change_button_is_dim_after_a_render() {
    // A name the daemon escaped (a right-to-left override, as `\u{202e}` text).
    let name: &'static str = "n\\u{202e}";
    let Some((_f, c, s, d, owner)) = page_at("devices", account_daemon(name, Arc::default())).await
    else {
        return;
    };
    let laptop = format!("[data-member=\"{LAPTOP}\"]");
    wait_for(&c, &s, &format!("{laptop}[data-ready=\"true\"]")).await;

    // 빼기 (ungrant).
    let take = format!(
        "[data-relay=\"{OFFICE}\"][data-device=\"{LAPTOP}\"] button[data-change=\"ungrant\"]"
    );
    rendered_again(&c, &s, &owner, "devices", &take).await;
    click(&c, &s, &take).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("account.ungrant").is_empty());
    wait_for(
        &c,
        &s,
        &format!("[data-relay=\"{OFFICE}\"][data-device=\"{LAPTOP}\"][data-ready=\"true\"]"),
    )
    .await;
    click(&c, &s, &take).await;
    d.wait_asked("account.ungrant").await;

    // 폐기: dim, then armed with what it does, back after 5 s, then two clicks remove.
    let remove = format!("{laptop} button[data-change=\"remove\"]");
    rendered_again(&c, &s, &owner, "devices", &remove).await;
    click(&c, &s, &remove).await;
    assert_eq!(
        eval(
            &c,
            &s,
            &format!("document.querySelector({}).dataset.armed", json!(remove)),
            false
        )
        .await,
        json!("false")
    );
    wait_for(&c, &s, &format!("{laptop}[data-ready=\"true\"]")).await;
    click(&c, &s, &remove).await;
    let warn = format!("{laptop} p.warn");
    assert_eq!(
        eval(
            &c,
            &s,
            &format!("document.querySelector({}).hidden", json!(warn)),
            false
        )
        .await,
        json!(false)
    );
    let said = texts(&c, &s, &warn).await;
    assert!(said[0].contains("계정에서 제거되고"), "{said:?}");
    assert!(said[0].contains("계정 키가 교체됩니다"), "{said:?}");
    assert!(said[0].contains("되돌릴 수 없습니다"), "{said:?}");
    tokio::time::sleep(Duration::from_millis(5600)).await;
    assert_eq!(
        eval(
            &c,
            &s,
            &format!("document.querySelector({}).dataset.armed", json!(remove)),
            false
        )
        .await,
        json!("false")
    );
    assert_eq!(texts(&c, &s, &remove).await, ["폐기"]);
    assert!(d.asked("account.remove").is_empty());
    wait_for(&c, &s, &format!("{laptop}[data-ready=\"true\"]")).await;
    click(&c, &s, &remove).await;
    // The armed button and its line moved the row: it holds still a second again (the
    // page measures it within 100 ms).
    tokio::time::sleep(Duration::from_millis(300)).await;
    wait_for(&c, &s, &format!("{laptop}[data-ready=\"true\"]")).await;
    click(&c, &s, &remove).await;
    assert_eq!(
        d.wait_asked("account.remove").await,
        [json!({ "member": LAPTOP })]
    );

    // 이름 바꾸기: dim after a render; open, the escaped name not in the field.
    let open = format!("{laptop} button[data-change=\"rename-open\"]");
    rendered_again(&c, &s, &owner, "devices", &open).await;
    click(&c, &s, &open).await;
    assert!(texts(&c, &s, &format!("{laptop} input")).await.is_empty());
    wait_for(&c, &s, &format!("{laptop}[data-ready=\"true\"]")).await;
    click(&c, &s, &open).await;
    let field = format!("{laptop} input");
    assert_eq!(
        eval(
            &c,
            &s,
            &format!("document.querySelector({}).value", json!(field)),
            false
        )
        .await,
        json!("")
    );
    let hint = eval(
        &c,
        &s,
        &format!("document.querySelector({}).placeholder", json!(field)),
        false,
    )
    .await;
    assert!(hint.as_str().unwrap().contains(name), "{hint}");
    // 이름 저장 just came: dim.
    eval(
        &c,
        &s,
        &format!(
            "document.querySelector({}).value = 'laptop-3'; true",
            json!(field)
        ),
        false,
    )
    .await;
    let save = format!("{laptop} button[data-change=\"rename\"]");
    click(&c, &s, &save).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("account.rename").is_empty());
    // A notice while the field is open does not read the view again over it.
    owner
        .send("Pegboard.uiNotify", json!({ "topics": ["devices"] }), None)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        eval(
            &c,
            &s,
            &format!("document.querySelector({}).value", json!(field)),
            false
        )
        .await,
        json!("laptop-3")
    );
    wait_for(&c, &s, &format!("{laptop}[data-ready=\"true\"]")).await;
    click(&c, &s, &save).await;
    assert_eq!(
        d.wait_asked("account.rename").await,
        [json!({ "member": LAPTOP, "name": "laptop-3" })]
    );
    // A name the daemon did not escape starts in the field as it is.
    let home = format!("[data-member=\"{HOME}\"]");
    wait_for(
        &c,
        &s,
        &format!("{home}[data-ready=\"true\"] button[data-change=\"rename-open\"]"),
    )
    .await;
    // (The rename just saved draws the view again: a click on the old or a still dim button
    // does nothing, so click until the field is there.)
    let mut value = Value::Null;
    for _ in 0..10 {
        wait_for(
            &c,
            &s,
            &format!("{home}[data-ready=\"true\"] button[data-change=\"rename-open\"]"),
        )
        .await;
        click(
            &c,
            &s,
            &format!("{home} button[data-change=\"rename-open\"]"),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        value = eval(
            &c,
            &s,
            &format!("document.querySelector('{home} input')?.value ?? null"),
            false,
        )
        .await;
        if !value.is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
    assert_eq!(value, json!("home-mac"));

    // The two saves of the settings view.
    visit(&c, &s, "/settings").await;
    for (scope, button, part, method) in [
        ("all", "#save-sync", "section.sync", "settings.sync.set"),
        (
            "device",
            "#save-local-policy",
            "section.local-policy",
            "policy.local.set",
        ),
    ] {
        wait_for(&c, &s, button).await;
        show_scope(&c, &s, scope).await;
        wait_for(&c, &s, &format!("{part}[data-ready=\"true\"] {button}")).await;
        rendered_again(&c, &s, &owner, "settings", button).await;
        click(&c, &s, button).await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(d.asked(method).is_empty(), "{method}");
        wait_for(&c, &s, &format!("{part}[data-ready=\"true\"]")).await;
        click(&c, &s, button).await;
        d.wait_asked(method).await;
    }
}

/// Picking a level that lets a device act as a person on the relay's machine says so and
/// draws the give button as a dangerous one; the levels are named plainly.
#[tokio::test]
#[ignore]
async fn dangerous_levels_say_what_they_give() {
    let Some((_f, c, s, _d, _o)) = page_at("devices", account_daemon("n", Arc::default())).await
    else {
        return;
    };
    let cell = format!("[data-relay=\"{OFFICE}\"][data-device=\"{LAPTOP}\"]");
    wait_for(&c, &s, &format!("{cell} select")).await;
    let words = texts(&c, &s, &format!("{cell} option")).await;
    assert!(words.contains(&"화면 조작".to_string()), "{words:?}");
    // Nothing uses credential.provide yet: it is not offered.
    assert!(
        !words.iter().any(|w| w.contains("로그인 정보")),
        "{words:?}"
    );
    let pick = |level: &str| {
        format!(
            "(() => {{ const p = document.querySelector('{cell} select'); p.value = {}; \
               p.dispatchEvent(new Event('change', {{ bubbles: true }})); \
               const g = document.querySelector('{cell} button[data-change=\"grant\"]'); \
               const w = document.querySelector('{cell} p.warn'); \
               return {{ danger: g.dataset.danger === 'true', warn: w.hidden ? null : w.textContent }}; }})()",
            json!(level)
        )
    };
    let got = eval(&c, &s, &pick("screen.input"), false).await;
    assert_eq!(got["danger"], true, "{got}");
    assert!(
        got["warn"]
            .as_str()
            .is_some_and(|w| w.contains("릴레이의 브라우저")),
        "{got}"
    );
    let got = eval(&c, &s, &pick("recording.read"), false).await;
    assert_eq!(got, json!({ "danger": false, "warn": null }));
}

/// A relay's name with the characters the card's and the dialog's own lines use (« · ( )) and
/// a direction override comes as text that cannot pose as those lines, its ID beside it.
#[tokio::test]
#[ignore]
async fn a_relay_name_cannot_pose_as_the_remote_head() {
    let relay_name = "a«b·c\u{202e}d (r_x)";
    let log = common::DialogLog::new();
    let Some(f) = Fork::start(&[], Some((&log, "*=none"))).await else {
        return;
    };
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let pending = Arc::new(Mutex::new(vec![remote_pending(
        &"9a".repeat(16),
        "n",
        relay_name,
    )]));
    let _d = FakeDaemon::start(owner.clone(), events, account_daemon("n", pending));
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx, "confirmations").await;
    wait_for(&c, &s, "[data-confirm] .remote-head").await;
    assert_eq!(
        texts(&c, &s, "[data-confirm] .remote-head").await,
        [format!(
            "원격: a\\u{{ab}}b\\u{{b7}}c\u{FFFD}d \\u{{28}}r_x\\u{{29}} ({HOME})"
        )]
    );
    let id = "9b".repeat(16);
    owner
        .send(
            "Pegboard.requestConfirmation",
            json!({ "confirmId": id, "kind": "command",
                    "remote": { "relay": HOME, "relayName": relay_name },
                    "sessionId": "s_abcdefgh", "sessionName": "n",
                    "profileDirectory": "PegboardAgent", "actionClass": "state",
                    "details": [], "offerAllowForSession": false }),
            None,
        )
        .await
        .unwrap();
    log.wait("confirm_shown", &id, 5).await;
    owner
        .send(
            "Pegboard.cancelConfirmation",
            json!({ "confirmId": id }),
            None,
        )
        .await
        .unwrap();
    let done = log.wait("confirm", &id, 5).await;
    let lines = common::DialogLog::lines(&done);
    assert_eq!(
        lines[1],
        format!("원격: a\\u{{ab}}b\\u{{b7}}c\\u{{202e}}d \\u{{28}}r_x\\u{{29}} ({HOME})"),
        "{lines:?}"
    );
}

/// A button that moves inside a part that stays where it is (a line came above it) waits its
/// second again: a click meant for what was there is not taken.
#[tokio::test]
#[ignore]
async fn a_button_that_moves_in_a_still_part_waits_again() {
    let Some((_f, c, s, d, _o)) = page_at("devices", account_daemon("n", Arc::default())).await
    else {
        return;
    };
    let cell = format!("[data-relay=\"{OFFICE}\"][data-device=\"{LAPTOP}\"]");
    let give = format!("{cell} button[data-change=\"grant\"]");
    wait_for(&c, &s, &give).await;
    // The cell keeps its size whatever comes into it.
    eval(
        &c,
        &s,
        &format!(
            "(() => {{ const t = document.querySelector('{cell}'); t.style.height = '400px'; \
               t.style.width = '400px'; t.style.display = 'block'; return true; }})()"
        ),
        false,
    )
    .await;
    tokio::time::sleep(SETTLE).await;
    wait_for(&c, &s, &format!("{cell}[data-ready=\"true\"]")).await;
    // A line comes above the button, and at once a click on where the button now is.
    let moved = eval(
        &c,
        &s,
        &format!(
            "(() => {{ const t = document.querySelector('{cell}'); \
               const r0 = t.getBoundingClientRect(); \
               const line = document.createElement('div'); line.style.height = '40px'; \
               t.prepend(line); \
               const r1 = t.getBoundingClientRect(); \
               return r0.top === r1.top && r0.height === r1.height; }})()"
        ),
        false,
    )
    .await;
    assert_eq!(moved, json!(true), "the cell itself moved");
    tokio::time::sleep(Duration::from_millis(250)).await;
    click(&c, &s, &give).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("account.grant").is_empty());
    wait_for(&c, &s, &format!("{cell}[data-ready=\"true\"]")).await;
    click(&c, &s, &give).await;
    d.wait_asked("account.grant").await;
}

// ---- task 10b: the live remote screen ----

/// The live screen's stream as the fake daemon names it.
const STREAM: &str = "v_0123456789abcdef";
/// A whole 1x1 PNG (it decodes as an image): no JPEG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// Every file under `dir` that holds `needle`.
fn files_holding(dir: &std::path::Path, needle: &[u8]) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if std::fs::read(&p).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle))
            {
                out.push(p);
            }
        }
    }
    out
}

/// `account_daemon(name)` where this machine holds `levels` on office and the live screen
/// answers: frames (`jpeg` while it is true, else a PNG) after 100 ms, control, release,
/// input, close.
fn screen_daemon(
    name: &'static str,
    levels: &'static [&'static str],
    jpeg: Arc<std::sync::atomic::AtomicBool>,
) -> Arc<Answerer> {
    let base = account_daemon(name, Arc::default());
    Arc::new(move |method: &str, p: &Value| match method {
        "remote.browsers" => {
            let mut v = base(method, p)?;
            v["browsers"][0]["levels"] = json!(levels);
            Ok(v)
        }
        "remote.screen.open" => Ok(json!({ "stream": STREAM })),
        "remote.screen.frame" => {
            let bytes = if jpeg.load(std::sync::atomic::Ordering::SeqCst) {
                JPEG
            } else {
                PNG
            };
            Ok(json!({ "__data__": data_encoding::BASE64.encode(bytes), "__delay_ms__": 100 }))
        }
        "remote.screen.control" => Ok(json!({ "on": true })),
        "remote.screen.release" => Ok(json!({ "on": false })),
        "remote.screen.input" => Ok(json!({ "logged": 1 })),
        "remote.screen.close" => Ok(json!({})),
        _ => base(method, p),
    })
}

const VIEW: &str = "remote/r_cccccccccccccccc/s_abcdefgh";
const FRAMES_SHOWN: &str =
    "Number((document.querySelector('[data-live]') || {dataset: {}}).dataset.frames) > 1 ? 1 : null";

/// The fork, a person's page at the remote session's view with its live screen up (two
/// frames shown), the fake daemon, the owner and the page's target.
async fn live_page(
    answer: Arc<Answerer>,
) -> Option<(Fork, CdpConn, String, FakeDaemon, CdpConn, String, String)> {
    let f = Fork::start(&[], None).await?;
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let daemon = FakeDaemon::start(owner.clone(), events, answer);
    let c = f.session().await;
    let (target, s) = open_page(&c, &ctx, VIEW).await;
    until(&c, &s, FRAMES_SHOWN).await;
    Some((f, c, s, daemon, owner, target, ctx))
}

/// The center of the live picture, in the page's CSS pixels, and the picture's own size.
async fn picture_center(c: &CdpConn, s: &str) -> (f64, f64, f64, f64) {
    let v = eval(
        c,
        s,
        "(() => { const i = document.querySelector('img.live'); const r = i.getBoundingClientRect(); \
           return [r.left + r.width / 2, r.top + r.height / 2, i.naturalWidth, i.naturalHeight]; })()",
        false,
    )
    .await;
    let n = |i: usize| v[i].as_f64().unwrap();
    (n(0), n(1), n(2), n(3))
}

async fn mouse(c: &CdpConn, s: &str, kind: &str, x: f64, y: f64) {
    c.send(
        "Input.dispatchMouseEvent",
        json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 }),
        Some(s),
    )
    .await
    .unwrap();
}

/// Control of a live remote screen starts only from a person's input (the "조작" button's
/// click; a script's click and the method without one stop in the browser, failure
/// condition 10); input goes only while it is on, only from a person's events on the picture
/// (a script's events go nowhere) in the picture's pixels, and a press only with a person's
/// input. When another tab comes to the front the browser lets go itself (a release without
/// a stream) and input stops in the browser.
#[tokio::test]
#[ignore]
async fn input_mode_needs_activation_and_ends_on_blur() {
    let jpeg = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let Some((_f, c, s, d, _o, target, ctx)) = live_page(screen_daemon(
        "n",
        &["use", "screen.view", "screen.input"],
        jpeg,
    ))
    .await
    else {
        return;
    };
    tokio::time::sleep(SETTLE).await;
    let input = |events: Value, stream: &str| {
        request_js(
            "remote.screen.input",
            &json!({ "stream": stream, "events": events }).to_string(),
        )
    };
    let control = request_js(
        "remote.screen.control",
        &json!({ "stream": STREAM }).to_string(),
    );
    // No person's input: no control.
    eval(
        &c,
        &s,
        "document.querySelector('.live button.control').click(); true",
        false,
    )
    .await;
    let r = eval(&c, &s, &control, false).await;
    assert_eq!(r["err"]["code"], "needs_click", "{r}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(d.asked("remote.screen.control").is_empty());
    assert_eq!(
        eval(
            &c,
            &s,
            "document.querySelector('[data-live]').dataset.control",
            false
        )
        .await,
        json!("off")
    );
    // Before control, input stops in the browser, a person's input or not.
    let a_move = json!([{ "type": "move", "x": 1, "y": 1 }]);
    for gesture in [false, true] {
        let r = eval(&c, &s, &input(a_move.clone(), STREAM), gesture).await;
        assert_eq!(r["err"]["code"], "control_off", "{r}");
    }
    assert!(d.asked("remote.screen.input").is_empty());
    // A person's click on "조작" turns it on.
    click(&c, &s, ".live button.control").await;
    until(
        &c,
        &s,
        "document.querySelector('[data-live]').dataset.control === 'on' ? 1 : null",
    )
    .await;
    assert_eq!(
        d.wait_asked("remote.screen.control").await[0],
        json!({ "stream": STREAM })
    );
    // What control lets the remote see is said (only the agent's commands stop).
    let said = texts(&c, &s, ".live .live-state").await.join("");
    assert!(said.contains("에이전트의 명령은 멈추지만"), "{said}");
    assert!(said.contains("볼 수 있습니다"), "{said}");
    // A script's events on the picture and its frame are no person's: nothing goes.
    eval(
        &c,
        &s,
        "(() => { const i = document.querySelector('img.live'); const r = i.getBoundingClientRect(); \
           const at = { bubbles: true, clientX: r.left + 5, clientY: r.top + 5, button: 0 }; \
           i.dispatchEvent(new PointerEvent('pointerdown', at)); \
           i.dispatchEvent(new PointerEvent('pointerup', at)); \
           i.dispatchEvent(new WheelEvent('wheel', { ...at, deltaY: 100 })); \
           document.querySelector('.live-frame').dispatchEvent( \
             new KeyboardEvent('keydown', { bubbles: true, key: 'a', code: 'KeyA' })); \
           return true; })()",
        false,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(d.asked("remote.screen.input").is_empty());
    // A person's click on the picture goes, in the picture's pixels.
    let (x, y, w, h) = picture_center(&c, &s).await;
    mouse(&c, &s, "mousePressed", x, y).await;
    mouse(&c, &s, "mouseReleased", x, y).await;
    let sent = d.wait_asked("remote.screen.input").await;
    let down = &sent[0]["events"][0];
    assert_eq!(sent[0]["stream"], STREAM);
    assert!(
        sent[0]["n"].as_u64().is_some_and(|n| n >= 2),
        "the image shown: {sent:?}"
    );
    assert_eq!(down["type"], "down", "{sent:?}");
    assert!(
        (down["x"].as_f64().unwrap() - w / 2.0).abs() <= 1.0,
        "{down}"
    );
    assert!(
        (down["y"].as_f64().unwrap() - h / 2.0).abs() <= 1.0,
        "{down}"
    );
    // Once a person's input has run out (5 s), a press stops in the browser; a move does not.
    tokio::time::sleep(Duration::from_millis(5500)).await;
    let a_press = json!([{ "type": "down", "x": 1, "y": 1 }]);
    let r = eval(&c, &s, &input(a_press, STREAM), false).await;
    assert_eq!(r["err"]["code"], "needs_click", "{r}");
    let asked = d.asked("remote.screen.input").len();
    let r = eval(&c, &s, &input(a_move.clone(), STREAM), false).await;
    assert!(r.get("ok").is_some(), "{r}");
    assert_eq!(d.asked("remote.screen.input").len(), asked + 1);
    // Another tab comes to the front. The page's own script lets go on blur and when hidden;
    // here what it sends is dropped (as a page whose script failed), so that what is seen is
    // the browser letting go of every live screen's control by itself (no stream named: the
    // page's own release always names one). A release the page sent would end the browser's
    // grant first, and the browser would have nothing to let go of.
    eval(
        &c,
        &s,
        "(() => { const send = chrome.send; \
           chrome.send = (name, args) => { \
             if (name === 'request' && Array.isArray(args) && \
                 (args[1] === 'remote.screen.release' || args[1] === 'remote.screen.close')) return; \
             return send(name, args); }; \
           return true; })()",
        false,
    )
    .await;
    let released = d.asked("remote.screen.release").len();
    let (other, _) = tab_in(&c, &ctx, "about:blank").await;
    c.send("Target.activateTarget", json!({ "targetId": other }), None)
        .await
        .unwrap();
    for _ in 0..50 {
        if d.asked("remote.screen.release")
            .iter()
            .any(|p| p.get("stream").is_none())
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let after = d.asked("remote.screen.release");
    assert!(
        after[released..].iter().all(|p| p.get("stream").is_none())
            && after[released..].iter().any(|p| p.get("stream").is_none()),
        "{after:?}"
    );
    // The page heard it from the browser (pegboard-control).
    until(
        &c,
        &s,
        "document.querySelector('[data-live]').dataset.control === 'off' ? 1 : null",
    )
    .await;
    // Back in front: input stops in the browser until a person turns control on again.
    c.send("Target.activateTarget", json!({ "targetId": target }), None)
        .await
        .unwrap();
    tokio::time::sleep(SETTLE).await;
    let asked = d.asked("remote.screen.input").len();
    let r = eval(&c, &s, &input(a_move, STREAM), true).await;
    assert_eq!(r["err"]["code"], "control_off", "{r}");
    assert_eq!(d.asked("remote.screen.input").len(), asked);
    assert_eq!(
        eval(
            &c,
            &s,
            "document.querySelector('[data-live]').dataset.control",
            false
        )
        .await,
        json!("off")
    );
}

/// The live screen is images only: chrome://pegboard/live/<stream>/<n> as `img` (nothing else
/// in its frame, no canvas, video, frame or field), served as image/jpeg with the page's CSP
/// and never cached (no-cache; chrome:// responses do not enter the HTTP cache: no-store
/// would need an upstream line, design 3a). What the daemon gives that is not a JPEG, and a
/// path of any other form, is no image.
#[tokio::test]
#[ignore]
async fn live_frames_are_images_only_and_never_cached() {
    let Some(f) = Fork::start(&[], None).await else {
        return;
    };
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let jpeg = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let d = FakeDaemon::start(
        owner.clone(),
        events,
        screen_daemon("n", &["use", "screen.view"], jpeg.clone()),
    );
    let c = f.session().await;
    let (_, s) = tab_in(&c, &ctx, "about:blank").await;
    let mut net = c.events();
    c.send("Network.enable", json!({}), Some(&s)).await.unwrap();
    c.navigate(&s, &format!("{PAGE}{VIEW}")).await.unwrap();
    until(&c, &s, FRAMES_SHOWN).await;
    let mut live = Vec::new();
    while let Ok(e) = net.try_recv() {
        if e.method == "Network.responseReceived" && e.session_id.as_deref() == Some(&s) {
            let url = e.params["response"]["url"]
                .as_str()
                .unwrap_or("")
                .to_string();
            if url.starts_with(&format!("{PAGE}live/")) {
                live.push(e.params["response"].clone());
            }
        }
    }
    assert!(!live.is_empty());
    for r in &live {
        let header = |name: &str| {
            r["headers"]
                .as_object()
                .unwrap()
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str().unwrap_or("").to_string())
                .unwrap_or_default()
        };
        assert_eq!(header("content-type"), "image/jpeg", "{r}");
        assert_eq!(header("cache-control"), "no-cache", "{r}");
        assert!(
            header("content-security-policy").contains("default-src 'none'"),
            "{r}"
        );
        assert_eq!(r["fromDiskCache"], json!(false), "{r}");
        assert!(
            r["url"]
                .as_str()
                .unwrap()
                .starts_with(&format!("{PAGE}live/{STREAM}/")),
            "{r}"
        );
    }
    // Images only, in a frame of their own.
    let shape = eval(
        &c,
        &s,
        "(() => { const l = document.querySelector('[data-live]'); \
           return { kids: [...l.querySelector('.live-frame').children].map(e => e.tagName), \
                    other: l.querySelectorAll('canvas, video, iframe, object, embed, input, textarea').length, \
                    src: l.querySelector('img.live').src }; })()",
        false,
    )
    .await;
    assert_eq!(shape["kids"], json!(["IMG"]), "{shape}");
    assert_eq!(shape["other"], json!(0), "{shape}");
    assert!(shape["src"]
        .as_str()
        .unwrap()
        .starts_with(&format!("{PAGE}live/{STREAM}/")));
    // The view goes (to the overview, still the Pegboard page): its own image loop stops, so
    // what the daemon is asked from here on is only what the test loads.
    c.navigate(&s, PAGE).await.unwrap();
    until(
        &c,
        &s,
        "document.body && document.body.dataset.ready || null",
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let load = |path: &str| {
        format!(
            "new Promise(ok => {{ const i = new Image(); i.onload = () => ok('loaded'); \
               i.onerror = () => ok('error'); i.src = {}; }})",
            json!(path)
        )
    };
    // What the daemon was asked for since `before`.
    let asked_since = |before: usize| d.asked("remote.screen.frame")[before..].to_vec();
    // Not a JPEG from the daemon (a whole PNG, which would show as an image): no image.
    jpeg.store(false, std::sync::atomic::Ordering::SeqCst);
    let before = d.asked("remote.screen.frame").len();
    assert_eq!(
        eval(&c, &s, &load(&format!("/live/{STREAM}/999999990")), false).await,
        json!("error")
    );
    assert_eq!(
        asked_since(before),
        [json!({ "stream": STREAM, "n": 999_999_990 })],
        "the daemon was asked, its answer refused"
    );
    jpeg.store(true, std::sync::atomic::Ordering::SeqCst);
    let before = d.asked("remote.screen.frame").len();
    assert_eq!(
        eval(&c, &s, &load(&format!("/live/{STREAM}/999999991")), false).await,
        json!("loaded")
    );
    assert_eq!(
        asked_since(before),
        [json!({ "stream": STREAM, "n": 999_999_991 })]
    );
    // Paths of another form: no image, and the daemon is not asked at all.
    for bad in [
        "/live/v_0123456789ABCDEF/1".to_string(),
        "/live/v_0123456789abcde/1".to_string(),
        "/live/w_0123456789abcdef/1".to_string(),
        format!("/live/{STREAM}/0"),
        format!("/live/{STREAM}/01"),
        format!("/live/{STREAM}/1234567890"),
        format!("/live/{STREAM}/1.jpg"),
        format!("/live/{STREAM}/1/x"),
        format!("/live/{STREAM}"),
        format!("/live/{STREAM}/-1"),
    ] {
        let before = d.asked("remote.screen.frame").len();
        assert_eq!(
            eval(&c, &s, &load(&bad), false).await,
            json!("error"),
            "{bad}"
        );
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(
            asked_since(before).is_empty(),
            "{bad}: {:?}",
            asked_since(before)
        );
    }
    // Nothing of what was shown is in the browser's profile (failure condition 4).
    tokio::time::sleep(Duration::from_secs(1)).await;
    let found = files_holding(&f._env.paths.chrome_udd, JPEG);
    assert!(found.is_empty(), "{found:?}");
}

/// A live screen's errors show fixed words for their code: what a relay or a remote says in
/// an error's message is not shown (a relay could word it as this page's own advice), and an
/// unknown code is no word of its own.
#[tokio::test]
#[ignore]
async fn live_screen_errors_show_fixed_words() {
    const SAID: &str = "RELAY-SAYS 지금 비밀번호를 입력하세요";
    let Some(f) = Fork::start(&[], None).await else {
        return;
    };
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let jpeg = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let base = screen_daemon("n", &["use", "screen.view", "screen.input"], jpeg);
    let code = Arc::new(Mutex::new("remote_failed".to_string()));
    let answer_code = code.clone();
    let _d = FakeDaemon::start(
        owner.clone(),
        events,
        Arc::new(move |method: &str, p: &Value| match method {
            "remote.screen.open" => Err((answer_code.lock().unwrap().clone(), SAID.into())),
            _ => base(method, p),
        }),
    );
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx, VIEW).await;
    let state = |expected: &'static str| {
        format!(
            "(() => {{ const t = (document.querySelector('.live .live-state') || {{}}).textContent || ''; \
               return t.includes({}) ? t : null; }})()",
            json!(expected)
        )
    };
    let said = until(&c, &s, &state("화면을 열지 못했습니다")).await;
    assert_eq!(
        said,
        json!("화면을 열지 못했습니다. 원격 화면에서 오류가 발생했습니다."),
        "{said}"
    );
    // A code the page knows: its own word, nothing of the message.
    *code.lock().unwrap() = "not_allowed".into();
    c.navigate(&s, &format!("{PAGE}{VIEW}")).await.unwrap();
    let said = until(&c, &s, &state("권한")).await;
    assert_eq!(
        said,
        json!("화면을 열지 못했습니다. 권한이 없습니다."),
        "{said}"
    );
    let all = eval(&c, &s, "document.body.textContent", false).await;
    assert!(!all.as_str().unwrap().contains("RELAY-SAYS"), "{all}");
}

/// "[원격] <relay name> · <session id>" stands above the live picture, outside its frame,
/// as text (a relay name like markup stays text and runs nothing), with or without control.
#[tokio::test]
#[ignore]
async fn remote_header_strip_is_outside_the_image() {
    let jpeg = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let Some((_f, c, s, _d, _o, _t, _ctx)) = live_page(screen_daemon(
        EVIL,
        &["use", "screen.view", "screen.input"],
        jpeg,
    ))
    .await
    else {
        return;
    };
    tokio::time::sleep(SETTLE).await;
    let look = "(() => { const l = document.querySelector('[data-live]'); \
                  const strip = l.querySelector('.live-strip'); const f = l.querySelector('.live-frame'); \
                  const a = strip.getBoundingClientRect(); const b = f.getBoundingClientRect(); \
                  return { text: strip.textContent, kids: strip.children.length, \
                           inFrame: f.contains(strip), above: a.bottom <= b.top, \
                           visible: a.height > 0 && getComputedStyle(strip).visibility === 'visible', \
                           overlap: !(a.bottom <= b.top || a.top >= b.bottom || a.right <= b.left || a.left >= b.right), \
                           pwned: window.pwned === 1 }; })()";
    let expected = format!("[원격] office {EVIL} · s_abcdefgh");
    for on in [false, true] {
        if on {
            click(&c, &s, ".live button.control").await;
            until(
                &c,
                &s,
                "document.querySelector('[data-live]').dataset.control === 'on' ? 1 : null",
            )
            .await;
        }
        let v = eval(&c, &s, look, false).await;
        assert_eq!(v["text"], json!(expected), "{v}");
        assert_eq!(v["kids"], json!(0), "text only: {v}");
        assert_eq!(v["inFrame"], json!(false), "{v}");
        assert_eq!(v["above"], json!(true), "{v}");
        assert_eq!(v["overlap"], json!(false), "{v}");
        assert_eq!(v["visible"], json!(true), "{v}");
        assert_eq!(v["pwned"], json!(false), "{v}");
    }
}

// ---- manual check 5b fixes: what the page says when control ends (design 3a-100) ----

/// What the live screen's fake daemon answers can be changed while the page runs.
#[derive(Clone)]
struct LiveKnobs {
    /// This machine's levels on office.
    levels: Arc<Mutex<Vec<&'static str>>>,
    /// `remote.screen.state`'s answer.
    state: Arc<Mutex<Value>>,
    /// Frames are the test JPEG while true (else a PNG: no image).
    jpeg: Arc<std::sync::atomic::AtomicBool>,
    /// `remote.screen.open` is `not_allowed` while true.
    refuse_open: Arc<std::sync::atomic::AtomicBool>,
}

impl LiveKnobs {
    fn new(levels: &[&'static str]) -> LiveKnobs {
        LiveKnobs {
            levels: Arc::new(Mutex::new(levels.to_vec())),
            state: Arc::new(Mutex::new(json!({ "control": false, "mayInput": true }))),
            jpeg: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            refuse_open: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    fn daemon(&self) -> Arc<Answerer> {
        let base = screen_daemon("n", &[], self.jpeg.clone());
        let k = self.clone();
        Arc::new(move |method: &str, p: &Value| match method {
            "remote.browsers" => {
                let mut v = base(method, p)?;
                v["browsers"][0]["levels"] = json!(*k.levels.lock().unwrap());
                Ok(v)
            }
            "remote.screen.open" if k.refuse_open.load(std::sync::atomic::Ordering::SeqCst) => {
                Err(("not_allowed".into(), "no screen.view".into()))
            }
            "remote.screen.state" => Ok(k.state.lock().unwrap().clone()),
            _ => base(method, p),
        })
    }
}

const CONTROL_STATE: &str = "document.querySelector('[data-live]').dataset.control";

async fn control_on(c: &CdpConn, s: &str) {
    click(c, s, ".live button.control").await;
    until(
        c,
        s,
        "document.querySelector('[data-live]').dataset.control === 'on' ? 1 : null",
    )
    .await;
}

/// Control that ends because the tab went to the background (another tab in front, then
/// back) says "조작이 꺼졌습니다" under the picture once the tab is back, and the button is
/// "조작" again (manual check 4a, 4b). The same after "조작 끝".
#[tokio::test]
#[ignore]
async fn ended_control_says_so_when_the_tab_comes_back() {
    let k = LiveKnobs::new(&["use", "screen.view", "screen.input"]);
    let Some((_f, c, s, d, _o, target, ctx)) = live_page(k.daemon()).await else {
        return;
    };
    tokio::time::sleep(SETTLE).await;
    control_on(&c, &s).await;
    let opened = d.asked("remote.screen.open").len();
    let (other, _) = tab_in(&c, &ctx, "about:blank").await;
    c.send("Target.activateTarget", json!({ "targetId": other }), None)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    c.send("Target.activateTarget", json!({ "targetId": target }), None)
        .await
        .unwrap();
    // Back in front: the stream opened again (hidden, it was closed) and a frame came.
    for _ in 0..100 {
        if d.asked("remote.screen.open").len() > opened {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(d.asked("remote.screen.open").len() > opened, "opened again");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(eval(&c, &s, CONTROL_STATE, false).await, json!("off"));
    assert_eq!(
        texts(&c, &s, ".live button.control").await,
        ["조작"],
        "the button"
    );
    assert_eq!(
        texts(&c, &s, ".live .live-state").await,
        ["조작을 종료했습니다"]
    );
    // "조작 종료" says the same.
    tokio::time::sleep(SETTLE).await;
    control_on(&c, &s).await;
    click(&c, &s, ".live button.control").await;
    until(
        &c,
        &s,
        "document.querySelector('[data-live]').dataset.control === 'off' ? 1 : null",
    )
    .await;
    assert_eq!(
        texts(&c, &s, ".live .live-state").await,
        ["조작을 종료했습니다"]
    );
}

/// Control that ends on the far side reaches the page when the daemon names "screens": the
/// page reads remote.screen.state and turns control off (the relay turned it off, the remote
/// did, the lease ran out; manual check 8a). Without screen.input any more the view is view
/// only and cannot turn control on. A state that says "on" never turns control on.
#[tokio::test]
#[ignore]
async fn control_ended_on_the_far_side_reaches_the_page() {
    let k = LiveKnobs::new(&["use", "screen.view", "screen.input"]);
    let Some((_f, c, s, d, owner, _t, _ctx)) = live_page(k.daemon()).await else {
        return;
    };
    let screens = || async {
        owner
            .send("Pegboard.uiNotify", json!({ "topics": ["screens"] }), None)
            .await
            .unwrap();
    };
    tokio::time::sleep(SETTLE).await;
    // A state saying "on" while control is off: nothing turns on.
    *k.state.lock().unwrap() = json!({ "control": true, "mayInput": true });
    screens().await;
    d.wait_asked("remote.screen.state").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(eval(&c, &s, CONTROL_STATE, false).await, json!("off"));
    assert!(d.asked("remote.screen.control").is_empty());
    // On; then the far side ends it.
    control_on(&c, &s).await;
    *k.state.lock().unwrap() = json!({ "control": false, "mayInput": true });
    screens().await;
    until(
        &c,
        &s,
        "document.querySelector('[data-live]').dataset.control === 'off' ? 1 : null",
    )
    .await;
    assert_eq!(
        d.asked("remote.screen.state").last().unwrap(),
        &json!({ "stream": STREAM })
    );
    assert_eq!(texts(&c, &s, ".live button.control").await, ["조작"]);
    assert_eq!(
        texts(&c, &s, ".live .live-state").await,
        ["조작을 종료했습니다"]
    );
    // On again; then this device loses screen.input.
    tokio::time::sleep(SETTLE).await;
    control_on(&c, &s).await;
    *k.state.lock().unwrap() = json!({ "control": false, "mayInput": false });
    screens().await;
    until(
        &c,
        &s,
        "document.querySelector('.live button.control') ? null : 1",
    )
    .await;
    assert_eq!(eval(&c, &s, CONTROL_STATE, false).await, json!("off"));
    let bar = texts(&c, &s, ".live .live-bar").await.join("");
    assert!(bar.contains("보기 전용"), "{bar}");
    assert_eq!(
        texts(&c, &s, ".live .live-state").await,
        ["조작을 종료했습니다"]
    );
}

/// A live screen whose screen.view went (it opens again and is refused) has its view drawn
/// again: no live screen, and the session's card offers "상세 보기", not "화면 보기" (manual
/// check 8b); the React card has neither, the view being its own.
#[tokio::test]
#[ignore]
async fn a_lost_screen_view_redraws_the_session_card() {
    let k = LiveKnobs::new(&["use", "screen.view", "recording.read"]);
    let Some((_f, c, s, _d, _o, _t, _ctx)) = live_page(k.daemon()).await else {
        return;
    };
    let card = ".session[data-remote] button";
    let react = is_react(&c, &s).await;
    assert_eq!(
        texts(&c, &s, card).await.contains(&"화면 보기".to_string()),
        !react
    );
    *k.levels.lock().unwrap() = vec!["use", "recording.read"];
    k.refuse_open
        .store(true, std::sync::atomic::Ordering::SeqCst);
    // The stream ends (no image twice), opens again in 2 s and is refused.
    k.jpeg.store(false, std::sync::atomic::Ordering::SeqCst);
    until(&c, &s, "document.querySelector('[data-live]') ? null : 1").await;
    let buttons = texts(&c, &s, card).await;
    assert_eq!(
        buttons.contains(&"상세 보기".to_string()),
        !react,
        "{buttons:?}"
    );
    assert!(!buttons.contains(&"화면 보기".to_string()), "{buttons:?}");
}
