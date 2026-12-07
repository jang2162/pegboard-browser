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
/// `("__silent__", _)` not at all, `("__after__", secs)` after that many seconds) and keeps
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
                        Ok(v) => json!({ "requestId": r["requestId"], "result": v.to_string() }),
                        Err((code, _)) if code == "__silent__" => continue,
                        Err((code, secs)) if code == "__after__" => {
                            let owner = owner.clone();
                            let id = r["requestId"].clone();
                            let secs: u64 = secs.parse().unwrap();
                            tokio::spawn(async move {
                                tokio::time::sleep(Duration::from_secs(secs)).await;
                                let _ = owner
                                    .send(
                                        "Pegboard.uiRespond",
                                        json!({ "requestId": id, "result": "{}" }),
                                        None,
                                    )
                                    .await;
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

async fn texts(c: &CdpConn, s: &str, selector: &str) -> Vec<String> {
    let js = format!(
        "[...document.querySelectorAll({})].map(e => e.textContent)",
        json!(selector)
    );
    serde_json::from_value(eval(c, s, &js, false).await).unwrap()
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

fn remote_pending(id: &str, name: &str, relay_name: &str) -> Value {
    json!({
        "confirmId": id, "sessionId": "s_abcdefgh", "sessionName": name,
        "profile": "PegboardAgent-work", "class": "upload",
        "details": [{ "label": "대상 페이지", "value": name }, { "label": "파일", "value": name }],
        "offerAllowForSession": false, "expiresAt": "2099-01-01T00:00:00Z",
        "remote": { "relay": HOME, "relayName": relay_name },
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
        "account.audit" => Ok(json!({ "events": [{ "ev": name }] })),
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
    "[...document.querySelectorAll('#nav a')].map(a => a.getAttribute('href')).join(' ')";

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
    wait_for(&c, &s, &format!("button[data-browser=\"{OFFICE}\"]")).await;
    // home-mac has no recording.read: not offered.
    assert!(texts(&c, &s, &format!("button[data-browser=\"{HOME}\"]"))
        .await
        .is_empty());
    click(&c, &s, &format!("button[data-browser=\"{OFFICE}\"]")).await;
    wait_for(&c, &s, "li.recording[data-browser]").await;
    assert_eq!(
        d.wait_asked("remote.recordings.list").await[0]["browser"],
        OFFICE
    );
    // The malformed id is listed as text but does not open.
    let bad = "li.recording[data-recording=\"../x\"]";
    wait_for(&c, &s, bad).await;
    click(&c, &s, bad).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        eval(&c, &s, "location.pathname", false).await,
        json!("/recordings")
    );
    click(&c, &s, "li.recording[data-recording=\"r_aaaaaaaa\"]").await;
    wait_for(&c, &s, "#actions li").await;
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

/// A remote confirmation: on the page a card under "원격: home-mac" answered by
/// remote.confirm.respond; as a native dialog on the person's window with the line
/// "원격: home-mac" first, the remote machine's profile directory, and the answer as
/// confirmationAnswered. An account change's dialog: its sentence, 승인 and 취소 (the default),
/// no allowForSession.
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
        ["원격: home-mac"]
    );
    let head = texts(&c, &s, &format!("{card} .card-head")).await;
    assert!(
        head[0].starts_with("세션 s_abcdefgh · 프로필 PegboardAgent-work"),
        "{head:?}"
    );
    // No allowForSession button when not offered.
    assert_eq!(
        texts(&c, &s, &format!("{card} button")).await,
        ["허용", "거부"]
    );
    click(&c, &s, &format!("{card} button")).await;
    assert_eq!(
        d.wait_asked("remote.confirm.respond").await,
        [json!({ "confirmId": "4a".repeat(16), "answer": "approve" })]
    );
    assert!(d.asked("confirmations.respond").is_empty());

    // The native dialog of a remote command.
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
    // On the person's window, not an agent's.
    assert_eq!(shown["profile"], "Default");
    let done = log.wait("confirm", &id, 10).await;
    let lines = common::DialogLog::lines(&done);
    assert_eq!(lines[1], "원격: home-mac", "{lines:?}");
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

    // The account kind.
    let id = "4c".repeat(16);
    let summary = "laptop-2에게 office-mac의 화면 조작 권한을 준다";
    owner
        .send(
            "Pegboard.requestConfirmation",
            json!({ "confirmId": id, "kind": "account", "summary": summary,
                    "details": [{ "label": "권한", "value": "screen.input" }],
                    "offerAllowForSession": false }),
            None,
        )
        .await
        .unwrap();
    let done = log.wait("confirm", &id, 10).await;
    let lines = common::DialogLog::lines(&done);
    assert_eq!(lines[0], "Pegboard 계정 바꾸기");
    assert_eq!(lines[1], summary);
    assert_eq!(done["buttons"], json!(["승인", "취소"]));
    assert_eq!(done["defaultButton"], "취소");
    assert_eq!(done["dialogKind"], "account");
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
    click(&c, &s, &format!("button[data-audit=\"{OFFICE}\"]")).await;
    let got = eval(
        &c,
        &s,
        &format!(
            "({{ pwned: typeof window.pwned, \
               links: [...document.querySelectorAll('a[href]')].filter(a => a.parentElement.id !== 'nav').length, \
               nav: {NAV}, \
               foreignImgs: [...document.querySelectorAll('img')].filter(i => i.id !== 'frame').length, \
               title: document.title }})"
        ),
        false,
    )
    .await;
    assert_eq!(
        got,
        json!({ "pwned": "undefined", "links": 0, "foreignImgs": 0, "title": "Pegboard",
                "nav": "/ /recordings /confirmations /settings /devices" })
    );
    // The text came through as text.
    visit(&c, &s, "/").await;
    wait_for(&c, &s, "[data-confirm] .remote-head").await;
    assert_eq!(
        texts(&c, &s, "[data-confirm] .remote-head").await,
        [format!("원격: {EVIL}")]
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
    wait_for(&c, &s, "table.members tr[data-member]").await;
    let names = texts(&c, &s, "table.members td.name").await;
    assert_eq!(
        names,
        ["this-mac (이 기기)", "laptop n", "office n", "home-mac"]
    );
    assert!(!names.iter().any(|n| n.contains("server-said")));
    let presence = texts(&c, &s, "section.presence").await;
    assert!(presence[0].contains("서버가 본 것"), "{presence:?}");
    assert!(presence[0].contains("server-said"), "{presence:?}");
    // Grant buttons on office (manage) only.
    let grants = texts(&c, &s, "td.levels button[data-change=\"grant\"]").await;
    assert_eq!(grants.len(), 2, "{grants:?}");
    assert!(texts(
        &c,
        &s,
        &format!("td.levels[data-relay=\"{HOME}\"] button[data-change=\"grant\"]")
    )
    .await
    .is_empty());
    // On home (no manage) only this machine's own levels can be given up.
    let own = format!(
        "td.levels[data-relay=\"{HOME}\"][data-device=\"{ME}\"] button[data-change=\"ungrant\"]"
    );
    assert_eq!(texts(&c, &s, &own).await.len(), 2);
    // This machine cannot remove itself here.
    assert!(texts(
        &c,
        &s,
        &format!("tr[data-member=\"{ME}\"] button[data-change=\"remove\"]")
    )
    .await
    .is_empty());
    assert_eq!(
        texts(&c, &s, "button[data-audit]").await,
        ["감사 보기: office n"]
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
    let Some((_f, c, s, d, _o)) = page_at("settings", account_daemon("n", Arc::default())).await
    else {
        return;
    };
    wait_for(&c, &s, "[data-scope=\"all\"] #save-sync").await;
    wait_for(&c, &s, "[data-scope=\"device\"] #save").await;
    wait_for(&c, &s, "[data-scope=\"device\"] #save-local-policy").await;
    let all = texts(&c, &s, "[data-scope=\"all\"]").await;
    assert!(all[0].contains("지금 3판"), "{all:?}");
    assert!(all[0].contains("새 판(4)"), "{all:?}");
    // Save all devices, once it holds still.
    wait_for(&c, &s, "section.sync[data-ready=\"true\"]").await;
    click(&c, &s, "#save-sync").await;
    let sent = d.wait_asked("settings.sync.set").await;
    assert_eq!(sent[0]["basedOn"], 3);
    assert_eq!(sent[0]["settings"]["policy"]["deny"], json!(["eval"]));
    assert_eq!(sent[0]["settings"]["relays"][OFFICE]["maxSessions"], 2);
    assert_eq!(sent[0]["settings"].get("version"), None);
    // This device's policy.
    wait_for(&c, &s, "section.local-policy[data-ready=\"true\"]").await;
    click(&c, &s, "#save-local-policy").await;
    let sent = d.wait_asked("policy.local.set").await;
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
        texts(&c, &s, "#nav a[data-view=\"devices\"]").await,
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
    wait_for(&c, &s, "#app .card.remote").await;
    assert_eq!(
        eval(&c, &s, "location.pathname", false).await,
        json!(format!("/remote/{OFFICE}/s_abcdefgh"))
    );
    assert_eq!(
        eval(
            &c,
            &s,
            "[...document.querySelectorAll('#nav [aria-current]')].map(e => e.dataset.view)",
            false
        )
        .await,
        json!(["now"])
    );
    click(&c, &s, "#nav a[data-view=\"devices\"]").await;
    assert_eq!(
        eval(
            &c,
            &s,
            "[...document.querySelectorAll('#nav [aria-current]')].map(e => e.dataset.view)",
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
    click(&c, &s, &format!("{card} button")).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("remote.confirm.respond").is_empty());
    wait_for(&c, &s, &format!("{card}[data-ready=\"true\"]")).await;
    click(&c, &s, &format!("{card} button")).await;
    d.wait_asked("remote.confirm.respond").await;
    // The devices view's buttons.
    click(&c, &s, "#nav a[data-view=\"devices\"]").await;
    let give = format!("td.levels[data-relay=\"{OFFICE}\"][data-device=\"{LAPTOP}\"] button[data-change=\"grant\"]");
    wait_for(&c, &s, &give).await;
    click(&c, &s, &give).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("account.grant").is_empty());
    wait_for(
        &c,
        &s,
        &format!(
            "td.levels[data-relay=\"{OFFICE}\"][data-device=\"{LAPTOP}\"][data-ready=\"true\"]"
        ),
    )
    .await;
    click(&c, &s, &give).await;
    let sent = d.wait_asked("account.grant").await;
    assert_eq!(sent[0]["relay"], OFFICE);
    assert_eq!(sent[0]["device"], LAPTOP);
}

/// An account change waits for the person's dialog: the browser gives it 90 s, not 15.
#[tokio::test]
#[ignore]
async fn account_changes_wait_past_fifteen_seconds() {
    let base = account_daemon("n", Arc::default());
    let answer: Arc<Answerer> = Arc::new(move |method: &str, p: &Value| {
        if method == "account.rename" || method == "remote.recordings.get" {
            return Err(("__after__".into(), "20".into()));
        }
        base(method, p)
    });
    let Some((_f, c, s, _d, _o)) = page_at("", answer).await else {
        return;
    };
    let r = eval(
        &c,
        &s,
        &request_js(
            "account.rename",
            &json!({ "member": LAPTOP, "name": "x" }).to_string(),
        ),
        true,
    )
    .await;
    assert!(r.get("ok").is_some(), "{r}");
    // remote.recordings.get has 30 s, as recordings.get.
    let r = eval(
        &c,
        &s,
        &request_js(
            "remote.recordings.get",
            &json!({ "browser": OFFICE, "recordingId": "r_aaaaaaaa" }).to_string(),
        ),
        false,
    )
    .await;
    assert!(r.get("ok").is_some(), "{r}");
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
    wait_for(&c, &a, "table.members").await;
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
        "document.getElementById('captured').hidden ? null : 1",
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
        "document.getElementById('captured').hidden && document.querySelector('table.members') ? 1 : null",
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
