//! chrome://pegboard, the built-in Pegboard page (phase 3-3), on the fork with the test as
//! the DevTools pipe's owner: the test claims the `Pegboard` domain as the daemon does, gets
//! the page's `Pegboard.uiRequest` events and answers them with `Pegboard.uiRespond`. It
//! opens and reads the page through its own browser sessions on the same pipe.
//!
//! Every test needs `PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>` and is skipped otherwise.
//! `cargo test -p pegboard-core --test e2e_webui -- --ignored --test-threads=1`.
mod common;

use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use pegboard_core::browser::{fork_executable, test_fork_binary, DevToolsPipes};
use pegboard_core::cdp::{page_targets, CdpConn, CdpEvent};
use pegboard_core::link::BrowserLink;
use serde_json::{json, Value};
use tokio::process::{Child, Command};
use tokio::sync::broadcast;

const PAGE: &str = "chrome://pegboard/";
const EVIL: &str = "<img src=x onerror=\"window.pwned=1\">";

/// A fork launched by the test with its DevTools pipe (as in e2e_domain).
struct Fork {
    link: BrowserLink,
    exe: PathBuf,
    udd: PathBuf,
    _child: Child,
    _env: common::Env,
}

impl Fork {
    async fn start() -> Option<Fork> {
        Fork::start_with(&[]).await
    }

    async fn start_with(extra: &[String]) -> Option<Fork> {
        std::env::set_var("PEGBOARD_TEST_HOOKS", "1");
        let Some(binary) = test_fork_binary() else {
            eprintln!("skipped: needs PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>");
            return None;
        };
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
            exe,
            udd,
            _child: child,
            _env: env,
        })
    }

    async fn session(&self) -> CdpConn {
        CdpConn::over(&self.link).await.unwrap()
    }

    /// A session that owns the domain (the daemon's part), and its events.
    async fn owner(&self) -> (CdpConn, broadcast::Receiver<CdpEvent>) {
        let c = self.session().await;
        let events = c.events();
        c.send("Pegboard.claim", json!({}), None).await.unwrap();
        (c, events)
    }

    /// The browser invoked again with `args` (a window of a mode the domain cannot open).
    async fn invoke(&self, args: &[&str]) {
        let status = tokio::time::timeout(
            Duration::from_secs(20),
            Command::new(&self.exe)
                .arg(format!("--user-data-dir={}", self.udd.display()))
                .arg("--no-first-run")
                .arg("--use-mock-keychain")
                .args(pegboard_core::browser::fork_test_args::<&str>(&[]))
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status(),
        )
        .await
        .expect("the second invocation did not end")
        .unwrap();
        assert!(status.success(), "{status}");
    }
}

fn code(r: &anyhow::Result<Value>) -> i64 {
    let e = format!("{:#}", r.as_ref().expect_err("the request succeeded"));
    let json = e.split_once("CDP error: ").unwrap().1;
    serde_json::from_str::<Value>(json).unwrap()["code"]
        .as_i64()
        .unwrap()
}

/// The browser context of the person's profile `Default`.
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

async fn agent_context(owner: &CdpConn) -> String {
    owner
        .send(
            "Pegboard.openProfileWindow",
            json!({ "profileDirectory": "PegboardAgent" }),
            None,
        )
        .await
        .unwrap()["browserContextId"]
        .as_str()
        .unwrap()
        .to_string()
}

/// A tab of the agent profile (its group's first tab, as the daemon makes one), on `url`,
/// and a session on it. (Target.createTarget does not know agent profiles' contexts.)
async fn agent_tab(owner: &CdpConn, c: &CdpConn, ctx: &str, url: &str) -> (String, String) {
    let r = owner
        .send(
            "Pegboard.createGroup",
            json!({ "browserContextId": ctx, "title": "t", "color": "blue" }),
            None,
        )
        .await
        .unwrap();
    let target = r["targetId"].as_str().unwrap().to_string();
    let session = c.attach(&target).await.unwrap();
    if url != "about:blank" {
        let _ = c.navigate(&session, url).await;
    }
    (target, session)
}

/// A new tab of `url` in context `ctx`, and a session on it.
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

/// `expr` once it is not null (10 s).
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

/// How long the browser refuses a change after the page loaded or came forward, and a
/// confirmation card's buttons stay off after it came or moved, with room to spare.
const SETTLE: Duration = Duration::from_millis(1300);

/// The page in a person's tab, once its script is up and it has settled (a change sooner
/// is refused: too_soon).
async fn open_page(c: &CdpConn, ctx: &str) -> (String, String) {
    let (target, session) = tab_in(c, ctx, PAGE).await;
    assert_eq!(
        until(
            c,
            &session,
            "document.body && document.body.dataset.ready || null"
        )
        .await,
        json!("true")
    );
    tokio::time::sleep(SETTLE).await;
    (target, session)
}

/// Evaluates `expr` (with a person's input when `gesture`), awaiting its promise.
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

/// The page's request `method` with `params` (JSON text) through cr.js: `{ok}` or `{err}`.
fn request_js(method: &str, params: &str) -> String {
    format!(
        "import('chrome://resources/js/cr.js').then(cr => cr.sendWithPromise('request', {}, {}))\
         .then(v => ({{ ok: v }}), e => ({{ err: e }}))",
        json!(method),
        json!(params)
    )
}

/// Starts the page's request in the background; its outcome when awaited.
fn ask(
    c: &CdpConn,
    session: &str,
    method: &str,
    params: &str,
    gesture: bool,
) -> tokio::task::JoinHandle<Value> {
    let (c, session, expr) = (c.clone(), session.to_string(), request_js(method, params));
    tokio::spawn(async move { eval(&c, &session, &expr, gesture).await })
}

/// The next `Pegboard.uiRequest` of the owner's own session within `secs`, if any.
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

/// The next request of method `method` (others are answered `{}`).
async fn expect_request(
    owner: &CdpConn,
    events: &mut broadcast::Receiver<CdpEvent>,
    method: &str,
) -> Value {
    loop {
        let r = next_request(events, 10)
            .await
            .unwrap_or_else(|| panic!("no uiRequest {method}"));
        if r["method"] == method {
            return r;
        }
        respond(owner, &r, json!({})).await;
    }
}

async fn respond(owner: &CdpConn, req: &Value, result: Value) {
    owner
        .send(
            "Pegboard.uiRespond",
            json!({ "requestId": req["requestId"], "result": result.to_string() }),
            None,
        )
        .await
        .unwrap();
}

/// The overview the page asks for first.
fn overview(name: &str) -> Value {
    json!({
        "status": { "running": true },
        "sessions": [{ "id": "s_aaaaaaaa", "name": name }],
        "pending": [],
        "storage": { "totalBytes": 0, "keptBytes": 0 },
    })
}

/// Answers the page's start: its overview, then (phase 5a) the now view's read of the remote
/// browsers, as a machine in no account. No session is open: with one the page reads the
/// overview again every two seconds, between the requests a test takes one by one.
async fn serve_start(owner: &CdpConn, events: &mut broadcast::Receiver<CdpEvent>) {
    let r = expect_request(owner, events, "overview").await;
    let mut none = overview("");
    none["sessions"] = json!([]);
    respond(owner, &r, none).await;
    let r = expect_request(owner, events, "remote.browsers").await;
    owner
        .send(
            "Pegboard.uiRespond",
            json!({ "requestId": r["requestId"], "error": "no_account", "message": "no account" }),
            None,
        )
        .await
        .unwrap();
}

#[tokio::test]
#[ignore]
async fn page_opens_in_a_person_profile() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    let r = expect_request(&owner, &mut events, "overview").await;
    respond(&owner, &r, overview("조사")).await;
    assert_eq!(
        until(&c, &s, "document.querySelector('[data-session]') ? document.querySelector('[data-session]').dataset.session : null").await,
        json!("s_aaaaaaaa")
    );
    assert_eq!(
        eval(&c, &s, "typeof chrome.send", false).await,
        json!("function")
    );
    assert_eq!(
        eval(&c, &s, "document.body.dataset.connected", false).await,
        json!("true")
    );
}

/// The page in a context where it must not exist: an error page, no `chrome.send`, and no
/// request reaches the owner.
async fn assert_no_webui(c: &CdpConn, session: &str, events: &mut broadcast::Receiver<CdpEvent>) {
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let got = eval(
        c,
        session,
        "({ send: typeof (window.chrome && chrome.send), ready: document.body ? (document.body.dataset.ready || '') : '', url: location.href })",
        false,
    )
    .await;
    assert_eq!(got["send"], "undefined", "{got}");
    assert_eq!(got["ready"], "", "{got}");
    assert!(next_request(events, 1).await.is_none());
}

#[tokio::test]
#[ignore]
async fn agent_profile_gets_no_webui() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = agent_context(&owner).await;
    let c = f.session().await;
    let (_, s) = agent_tab(&owner, &c, &ctx, PAGE).await;
    assert_no_webui(&c, &s, &mut events).await;
    // Navigating there from a page, and to a frame path, too.
    let (_, s2) = agent_tab(&owner, &c, &ctx, "about:blank").await;
    let _ = c
        .navigate(
            &s2,
            &format!("{PAGE}frame/r_aaaaaaaa/{}/000001.jpg", "A".repeat(32)),
        )
        .await;
    assert_no_webui(&c, &s2, &mut events).await;
}

#[tokio::test]
#[ignore]
async fn incognito_and_guest_get_no_webui() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let c = f.session().await;
    // An off-the-record context of its own.
    let ctx = c
        .send("Target.createBrowserContext", json!({}), None)
        .await
        .unwrap()["browserContextId"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, s) = tab_in(&c, &ctx, PAGE).await;
    assert_no_webui(&c, &s, &mut events).await;
    // The person's incognito window and a guest window, opened as a person would.
    let person = person_context(&owner).await;
    for mode in ["--incognito", "--guest"] {
        f.invoke(&[mode, PAGE]).await;
        let mut seen = None;
        for _ in 0..50 {
            seen = page_targets(&c).await.unwrap().into_iter().find(|t| {
                t.url.starts_with("chrome://pegboard")
                    && t.browser_context_id.as_deref() != Some(person.as_str())
                    && t.browser_context_id.as_deref() != Some(ctx.as_str())
            });
            if seen.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        match seen {
            Some(t) => {
                let s = c.attach(&t.target_id).await.unwrap();
                assert_no_webui(&c, &s, &mut events).await;
                let _ = c
                    .send(
                        "Target.closeTarget",
                        json!({ "targetId": t.target_id }),
                        None,
                    )
                    .await;
            }
            // Guest windows may not open in this configuration; then no page exists.
            None => eprintln!("{mode}: no window with the page opened"),
        }
    }
}

#[tokio::test]
#[ignore]
async fn request_reaches_the_owner_and_returns() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let asked = ask(&c, &s, "recordings.list", "{\"filter\":\"all\"}", false);
    let r = expect_request(&owner, &mut events, "recordings.list").await;
    assert_eq!(r["params"], "{\"filter\":\"all\"}");
    respond(&owner, &r, json!({ "recordings": [], "n": 7 })).await;
    let got = asked.await.unwrap();
    assert_eq!(got["ok"]["n"], 7, "{got}");
    // An error answer reaches the page as a rejection with its code.
    let asked = ask(
        &c,
        &s,
        "recordings.get",
        "{\"recordingId\":\"r_aaaaaaaa\"}",
        false,
    );
    let r = expect_request(&owner, &mut events, "recordings.get").await;
    owner
        .send(
            "Pegboard.uiRespond",
            json!({ "requestId": r["requestId"], "error": "not_found", "message": "gone" }),
            None,
        )
        .await
        .unwrap();
    let got = asked.await.unwrap();
    assert_eq!(got["err"]["code"], "not_found", "{got}");
}

#[tokio::test]
#[ignore]
async fn browser_refuses_methods_off_its_list() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    for method in [
        "session.create",
        "command.exec",
        "",
        "browser.stop",
        "overview ",
    ] {
        let got = ask(&c, &s, method, "{}", true).await.unwrap();
        assert_eq!(got["err"]["code"], "bad_params", "{method}: {got}");
    }
    // Messages the handler does not know, and malformed requests: nothing.
    eval(
        &c,
        &s,
        "chrome.send('request', [1]); chrome.send('request', ['x', 5, '{}']); true",
        true,
    )
    .await;
    assert!(next_request(&mut events, 2).await.is_none());
}

#[tokio::test]
#[ignore]
async fn method_lists_match() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    use pegboard_core::ui::methods::{Change, METHODS};
    // Without a person's input (before any: an input stays usable for a few seconds): a
    // change stops in the browser, a read goes through. Live screen input (task 10b) stops
    // in the browser both times: no control was turned on in this page.
    let input = "remote.screen.input";
    for (method, change) in METHODS {
        let asked = ask(&c, &s, method, "{}", false);
        if *method == input {
            let got = asked.await.unwrap();
            assert_eq!(got["err"]["code"], "control_off", "{method}: {got}");
        } else if *change == Change::Change {
            let got = asked.await.unwrap();
            assert_eq!(got["err"]["code"], "needs_click", "{method}: {got}");
        } else {
            let r = expect_request(&owner, &mut events, method).await;
            respond(&owner, &r, json!({})).await;
            asked.await.unwrap();
        }
    }
    for (method, _) in METHODS {
        if *method == input {
            let got = ask(&c, &s, method, "{}", true).await.unwrap();
            assert_eq!(got["err"]["code"], "control_off", "{method}: {got}");
            continue;
        }
        // With it: every method of the daemon's list reaches the daemon.
        let asked = ask(&c, &s, method, "{}", true);
        let r = expect_request(&owner, &mut events, method).await;
        respond(&owner, &r, json!({})).await;
        assert!(asked.await.unwrap().get("ok").is_some(), "{method}");
    }
}

#[tokio::test]
#[ignore]
async fn changes_need_a_gesture() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let p = "{\"recordingId\":\"r_aaaaaaaa\",\"keep\":true}";
    let got = ask(&c, &s, "recordings.keep", p, false).await.unwrap();
    assert_eq!(got["err"]["code"], "needs_click", "{got}");
    assert!(next_request(&mut events, 1).await.is_none());
    let asked = ask(&c, &s, "recordings.keep", p, true);
    let r = expect_request(&owner, &mut events, "recordings.keep").await;
    respond(&owner, &r, json!({})).await;
    assert!(asked.await.unwrap().get("ok").is_some());
}

#[tokio::test]
#[ignore]
async fn one_gesture_sends_one_change() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let two = "import('chrome://resources/js/cr.js').then(cr => Promise.allSettled([\
        cr.sendWithPromise('request', 'recordings.delete', '{\"recordingId\":\"r_aaaaaaaa\"}'),\
        cr.sendWithPromise('request', 'recordings.delete', '{\"recordingId\":\"r_bbbbbbbb\"}')]))\
        .then(rs => rs.map(r => r.status === 'fulfilled' ? 'ok' : r.reason.code))";
    let asked = {
        let (c, s) = (c.clone(), s.clone());
        tokio::spawn(async move { eval(&c, &s, two, true).await })
    };
    let r = expect_request(&owner, &mut events, "recordings.delete").await;
    respond(&owner, &r, json!({})).await;
    assert_eq!(asked.await.unwrap(), json!(["ok", "needs_click"]));
    assert!(next_request(&mut events, 1).await.is_none());
}

#[tokio::test]
#[ignore]
async fn only_the_owner_may_answer_or_notify() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let asked = ask(&c, &s, "overview", "{}", false);
    let r = expect_request(&owner, &mut events, "overview").await;
    let other = f.session().await;
    for (method, params) in [
        (
            "Pegboard.uiRespond",
            json!({ "requestId": r["requestId"], "result": "{\"forged\":1}" }),
        ),
        ("Pegboard.uiNotify", json!({ "topics": ["sessions"] })),
        ("Pegboard.openUi", json!({ "path": "" })),
    ] {
        let got = other.send(method, params, None).await;
        assert_eq!(code(&got), -32601, "{method}");
    }
    respond(&owner, &r, json!({ "real": 1 })).await;
    assert_eq!(asked.await.unwrap()["ok"]["real"], 1);
    // The page heard nothing from the other session.
    assert_eq!(
        eval(&c, &s, "document.body.dataset.changed || ''", false).await,
        json!("")
    );
}

#[tokio::test]
#[ignore]
async fn late_unknown_and_oversized_answers_are_dropped() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    // Not answered within 15 s: timeout; the late answer changes nothing.
    let started = Instant::now();
    let asked = ask(&c, &s, "overview", "{}", false);
    let r = expect_request(&owner, &mut events, "overview").await;
    let got = asked.await.unwrap();
    assert_eq!(got["err"]["code"], "timeout", "{got}");
    assert!(started.elapsed() >= Duration::from_secs(14));
    respond(&owner, &r, json!({ "late": 1 })).await;
    // An id nobody asked: accepted and dropped.
    owner
        .send(
            "Pegboard.uiRespond",
            json!({ "requestId": 999_999, "result": "{}" }),
            None,
        )
        .await
        .unwrap();
    // Too large: the page gets too_large.
    let asked = ask(&c, &s, "recordings.get", "{}", false);
    let r = expect_request(&owner, &mut events, "recordings.get").await;
    let big = format!("\"{}\"", "a".repeat(32 * 1024 * 1024));
    owner
        .send(
            "Pegboard.uiRespond",
            json!({ "requestId": r["requestId"], "result": big }),
            None,
        )
        .await
        .unwrap();
    assert_eq!(asked.await.unwrap()["err"]["code"], "too_large");
    // The page still works.
    let asked = ask(&c, &s, "overview", "{}", false);
    let r = expect_request(&owner, &mut events, "overview").await;
    respond(&owner, &r, json!({ "fine": 1 })).await;
    assert_eq!(asked.await.unwrap()["ok"]["fine"], 1);
}

#[tokio::test]
#[ignore]
async fn oversized_params_never_leave_the_browser() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let big = format!("{{\"x\":\"{}\"}}", "a".repeat(64 * 1024));
    let got = ask(&c, &s, "overview", &big, false).await.unwrap();
    assert_eq!(got["err"]["code"], "too_large", "{got}");
    assert!(next_request(&mut events, 1).await.is_none());
}

#[tokio::test]
#[ignore]
async fn pending_requests_end_when_the_owner_goes() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let asked = ask(&c, &s, "overview", "{}", false);
    expect_request(&owner, &mut events, "overview").await;
    owner.close();
    let got = tokio::time::timeout(Duration::from_secs(5), asked)
        .await
        .expect("the request did not end")
        .unwrap();
    assert_eq!(got["err"]["code"], "daemon_unavailable", "{got}");
    assert_eq!(
        until(
            &c,
            &s,
            "document.body.dataset.connected === 'false' ? 'false' : null"
        )
        .await,
        json!("false")
    );
    // Without an owner, requests fail at once.
    let got = ask(&c, &s, "overview", "{}", false).await.unwrap();
    assert_eq!(got["err"]["code"], "daemon_unavailable", "{got}");
}

#[tokio::test]
#[ignore]
async fn a_new_owner_reconnects_the_page() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    owner.close();
    until(
        &c,
        &s,
        "document.body.dataset.connected === 'false' ? 1 : null",
    )
    .await;
    let mut claimed = None;
    for _ in 0..50 {
        let next = f.session().await;
        let ev = next.events();
        if next.send("Pegboard.claim", json!({}), None).await.is_ok() {
            claimed = Some((next, ev));
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (owner2, mut events2) = claimed.expect("the domain stayed claimed");
    // The page reads again from the new owner.
    let r = expect_request(&owner2, &mut events2, "overview").await;
    respond(&owner2, &r, overview("다시")).await;
    until(
        &c,
        &s,
        "document.body.dataset.connected === 'true' ? 1 : null",
    )
    .await;
}

#[tokio::test]
#[ignore]
async fn notify_passes_known_topics_only() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    owner
        .send(
            "Pegboard.uiNotify",
            json!({ "topics": ["sessions", "x", "<b>"] }),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        until(&c, &s, "document.body.dataset.changed || null").await,
        json!("sessions")
    );
    // Unknown topics only: nothing reaches the page.
    eval(&c, &s, "delete document.body.dataset.changed; true", false).await;
    serve_start(&owner, &mut events).await;
    owner
        .send("Pegboard.uiNotify", json!({ "topics": ["x"] }), None)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        eval(&c, &s, "document.body.dataset.changed || ''", false).await,
        json!("")
    );
}

const JPEG: &[u8] = include_bytes!("shared/replay-frame.jpg");

#[tokio::test]
#[ignore]
async fn frames_load_by_well_formed_names_only() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let t = "0123456789ABCDEF0123456789ABCDEF";
    let img = |src: &str| {
        format!(
            "new Promise(ok => {{ const i = document.createElement('img'); \
               i.onload = () => ok(i.naturalWidth); i.onerror = () => ok(-1); \
               i.src = {}; document.body.append(i); }})",
            json!(src)
        )
    };
    let loading = {
        let (c, s, e) = (
            c.clone(),
            s.clone(),
            img(&format!("frame/r_aaaaaaaa/{t}/000001.jpg")),
        );
        tokio::spawn(async move { eval(&c, &s, &e, false).await })
    };
    let r = expect_request(&owner, &mut events, "recordings.frame").await;
    let p: Value = serde_json::from_str(r["params"].as_str().unwrap()).unwrap();
    assert_eq!(
        p,
        json!({ "recordingId": "r_aaaaaaaa", "name": format!("{t}/000001.jpg") })
    );
    owner
        .send(
            "Pegboard.uiRespond",
            json!({ "requestId": r["requestId"], "data": data_encoding::BASE64.encode(JPEG) }),
            None,
        )
        .await
        .unwrap();
    assert!(loading.await.unwrap().as_i64().unwrap() > 0);
    // Names the writer never makes: no request, the image fails.
    for bad in [
        "frame/../x".to_string(),
        format!("frame/r_aaaaaaaa/{t}/1.jpg"),
        format!("frame/r_AAAAAAAA/{t}/000001.jpg"),
        format!("frame/r_aaaaaaaa/{}/000001.jpg", t.to_ascii_lowercase()),
        format!("frame/r_aaaaaaaa/{t}/000001.png"),
        format!("frame/r_aaaaaaaa/{t}/000001.jpg/x"),
        format!("frame/r_aaaaaaa1/{t}/000001.jpg"),
    ] {
        assert_eq!(eval(&c, &s, &img(&bad), false).await, json!(-1), "{bad}");
    }
    let late = next_request(&mut events, 1).await;
    assert!(late.is_none(), "{late:?}");
}

#[tokio::test]
#[ignore]
async fn every_response_has_the_csp_and_no_store() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = tab_in(&c, &ctx, "about:blank").await;
    let mut net = c.events();
    c.send("Network.enable", json!({}), Some(&s)).await.unwrap();
    c.navigate(&s, PAGE).await.unwrap();
    serve_start(&owner, &mut events).await;
    until(&c, &s, "document.body.dataset.ready || null").await;
    let mut seen = Vec::new();
    while let Ok(e) = net.try_recv() {
        if e.method == "Network.responseReceived" && e.session_id.as_deref() == Some(&s) {
            let url = e.params["response"]["url"]
                .as_str()
                .unwrap_or("")
                .to_string();
            if url.starts_with("chrome://pegboard") {
                seen.push((url, e.params["response"]["headers"].clone()));
            }
        }
    }
    assert!(seen.iter().any(|(u, _)| u.ends_with("/app.js")), "{seen:?}");
    for (url, headers) in &seen {
        let header = |name: &str| {
            headers
                .as_object()
                .unwrap()
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str().unwrap_or("").to_string())
                .unwrap_or_default()
        };
        let csp = header("content-security-policy");
        for part in [
            "require-trusted-types-for 'script'",
            "trusted-types;",
            "frame-ancestors 'none'",
            "connect-src 'none'",
            "default-src 'none'",
        ] {
            assert!(csp.contains(part), "{url}: {csp}");
        }
        // chrome:// responses never enter the HTTP cache (WebUIURLLoaderFactory); the data
        // source says no-cache (3-3: no-store needs an upstream line).
        assert_eq!(header("cache-control"), "no-cache", "{url}");
        assert_eq!(
            header("cross-origin-resource-policy"),
            "same-origin",
            "{url}"
        );
    }
}

#[tokio::test]
#[ignore]
async fn page_text_never_becomes_html() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    let r = expect_request(&owner, &mut events, "overview").await;
    respond(&owner, &r, overview(EVIL)).await;
    let text = until(
        &c,
        &s,
        "document.querySelector('[data-session]') ? document.body.innerText : null",
    )
    .await;
    assert!(text.as_str().unwrap().contains(EVIL), "{text}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        eval(&c, &s, "typeof window.pwned", false).await,
        json!("undefined")
    );
    assert_eq!(
        eval(&c, &s, "document.querySelectorAll('img').length", false).await,
        json!(0)
    );
    // Trusted Types are on: a string never becomes HTML, even from the page's own script.
    let refused = eval(
        &c,
        &s,
        "(() => { try { document.body.insertAdjacentHTML('beforeend', '<b>x</b>'); return 'html'; } catch (e) { return e.name; } })()",
        false,
    )
    .await;
    assert_eq!(refused, json!("TypeError"));
}

#[tokio::test]
#[ignore]
async fn title_is_always_pegboard() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (target, s) = open_page(&c, &ctx).await;
    let r = expect_request(&owner, &mut events, "overview").await;
    respond(&owner, &r, overview("비밀 작업 이름")).await;
    until(
        &c,
        &s,
        "document.querySelector('[data-session]') ? 1 : null",
    )
    .await;
    assert_eq!(
        eval(&c, &s, "document.title", false).await,
        json!("Pegboard")
    );
    let r = c
        .send("Target.getTargetInfo", json!({ "targetId": target }), None)
        .await
        .unwrap();
    assert_eq!(r["targetInfo"]["title"], "Pegboard", "{r}");
}

/// Pipe load (3-3 design 6.1): frames and large models through the control connection,
/// and how long another session's commands take meanwhile. Prints the numbers.
#[tokio::test]
#[ignore]
async fn measure_pipe_load() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    // Another session's commands, as an agent's would be.
    let agent = f.session().await;
    let (_, a) = tab_in(&agent, &ctx, "about:blank").await;
    let probe = |stop: Arc<AtomicBool>| {
        let (agent, a) = (agent.clone(), a.clone());
        tokio::spawn(async move {
            let mut times = Vec::new();
            while !stop.load(Ordering::SeqCst) {
                let t = Instant::now();
                agent.evaluate(&a, "1+1").await.unwrap();
                times.push(t.elapsed().as_secs_f64() * 1000.0);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            times
        })
    };
    let stats = |mut v: Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        format!(
            "median {:.1} ms, max {:.1} ms, n {}",
            v[v.len() / 2],
            v.last().unwrap(),
            v.len()
        )
    };
    let stop = Arc::new(AtomicBool::new(false));
    let idle = probe(stop.clone());
    tokio::time::sleep(Duration::from_secs(3)).await;
    stop.store(true, Ordering::SeqCst);
    eprintln!("idle: evaluate {}", stats(idle.await.unwrap()));
    // (a) 100 frames of 400 KB (not pictures: the image fails once its bytes came).
    let frame = data_encoding::BASE64.encode(&vec![0xA5u8; 400 * 1024]);
    let t = "0123456789ABCDEF0123456789ABCDEF";
    let stop = Arc::new(AtomicBool::new(false));
    let busy = probe(stop.clone());
    let started = Instant::now();
    for n in 0..100 {
        let load = format!(
            "new Promise(ok => {{ const i = new Image(); i.onload = i.onerror = () => ok(1); \
               i.src = 'frame/r_aaaaaaaa/{t}/{:06}.jpg'; }})",
            n + 1
        );
        let loading = {
            let (c, s) = (c.clone(), s.clone());
            tokio::spawn(async move { eval(&c, &s, &load, false).await })
        };
        let r = expect_request(&owner, &mut events, "recordings.frame").await;
        owner
            .send(
                "Pegboard.uiRespond",
                json!({ "requestId": r["requestId"], "data": frame }),
                None,
            )
            .await
            .unwrap();
        loading.await.unwrap();
    }
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "frames: 100 x 400 KB in {ms:.0} ms ({:.1} ms each)",
        ms / 100.0
    );
    // (b) models of 5 MB and 20 MB.
    for mb in [5usize, 20] {
        let model = json!({ "pad": "m".repeat(mb * 1024 * 1024) });
        let started = Instant::now();
        let asked = ask(&c, &s, "recordings.get", "{}", false);
        let r = expect_request(&owner, &mut events, "recordings.get").await;
        respond(&owner, &r, model).await;
        let got = asked.await.unwrap();
        assert!(got.get("ok").is_some());
        eprintln!(
            "model {mb} MB: {:.0} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
    stop.store(true, Ordering::SeqCst);
    eprintln!("during the load: evaluate {}", stats(busy.await.unwrap()));
}

// ---- 3-3 task 4: the ways to open the page, and who cannot reach it ----

/// The page targets (chrome://pegboard...) in context `ctx`.
async fn pages_of(c: &CdpConn, ctx: &str) -> Vec<(String, String)> {
    page_targets(c)
        .await
        .unwrap()
        .into_iter()
        .filter(|t| t.browser_context_id.as_deref() == Some(ctx))
        .map(|t| (t.target_id, t.url))
        .collect()
}

fn ui_pages(pages: &[(String, String)]) -> Vec<String> {
    pages
        .iter()
        .filter(|(_, u)| u.starts_with("chrome://pegboard"))
        .map(|(_, u)| u.clone())
        .collect()
}

#[tokio::test]
#[ignore]
async fn open_ui_opens_in_the_person_window() {
    let Some(f) = Fork::start().await else { return };
    let (owner, _events) = f.owner().await;
    let person = person_context(&owner).await;
    // An agent window in front.
    let agent = agent_context(&owner).await;
    let c = f.session().await;
    let (agent_target, _) = agent_tab(&owner, &c, &agent, "about:blank").await;
    c.send(
        "Target.activateTarget",
        json!({ "targetId": agent_target }),
        None,
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let agent_tabs = pages_of(&c, &agent).await.len();
    owner
        .send("Pegboard.openUi", json!({ "path": "" }), None)
        .await
        .unwrap();
    owner
        .send(
            "Pegboard.openUi",
            json!({ "path": "recordings/r_abcdefgh" }),
            None,
        )
        .await
        .unwrap();
    let mut opened = Vec::new();
    for _ in 0..50 {
        opened = ui_pages(&pages_of(&c, &person).await);
        if opened.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    opened.sort();
    assert_eq!(
        opened,
        [
            "chrome://pegboard/",
            "chrome://pegboard/recordings/r_abcdefgh"
        ]
    );
    assert_eq!(pages_of(&c, &agent).await.len(), agent_tabs);
    assert!(ui_pages(&pages_of(&c, &agent).await).is_empty());
}

#[tokio::test]
#[ignore]
async fn open_ui_accepts_only_its_paths() {
    let Some(f) = Fork::start().await else { return };
    let (owner, _events) = f.owner().await;
    let person = person_context(&owner).await;
    let c = f.session().await;
    for path in [
        "../x",
        "http://a",
        "recordings/x",
        "settings?x",
        "settings",
        "recordings/r_ABCDEFGH",
        "recordings/r_abcdefgh/x",
        "recordings/r_abcdefg1",
        "/",
        "frame/r_abcdefgh/x",
        "javascript:alert(1)",
    ] {
        let r = owner
            .send("Pegboard.openUi", json!({ "path": path }), None)
            .await;
        assert_eq!(code(&r), -32000, "{path}");
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(ui_pages(&pages_of(&c, &person).await).is_empty());
}

#[tokio::test]
#[ignore]
async fn open_ui_reuses_the_tab() {
    let Some(f) = Fork::start().await else { return };
    let (owner, _events) = f.owner().await;
    let person = person_context(&owner).await;
    let c = f.session().await;
    for _ in 0..3 {
        owner
            .send("Pegboard.openUi", json!({ "path": "" }), None)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert_eq!(
        ui_pages(&pages_of(&c, &person).await),
        ["chrome://pegboard/"]
    );
}

#[tokio::test]
#[ignore]
async fn web_page_cannot_open_frame_or_fetch_the_page() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let person = person_context(&owner).await;
    let fx = common::fixture().await;
    let c = f.session().await;
    let (_, s) = tab_in(&c, &person, &format!("{}/", fx.origin)).await;
    until(&c, &s, "document.readyState === 'complete' ? 1 : null").await;
    let frame = format!("{PAGE}frame/r_aaaaaaaa/{}/000001.jpg", "A".repeat(32));
    let tries = format!(
        "(async () => {{
           const out = {{}};
           const a = document.createElement('a'); a.href = {page}; document.body.append(a); a.click();
           try {{ window.open({page}); out.open = 'called'; }} catch (e) {{ out.open = e.name; }}
           const f = document.createElement('iframe'); f.src = {page}; document.body.append(f);
           try {{ await fetch({page}); out.fetch = 'read'; }} catch (e) {{ out.fetch = e.name; }}
           out.img = await new Promise(ok => {{ const i = new Image(); i.onload = () => ok('loaded'); i.onerror = () => ok('error'); i.src = {frame}; }});
           try {{ location.href = {page}; }} catch (e) {{}}
           return out;
         }})()",
        page = json!(PAGE),
        frame = json!(frame)
    );
    let got = eval(&c, &s, &tries, true).await;
    assert_eq!(got["fetch"], "TypeError", "{got}");
    assert_eq!(got["img"], "error", "{got}");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    // No tab or frame committed the page, and the daemon was never asked.
    assert!(ui_pages(&pages_of(&c, &person).await).is_empty());
    let frames = c.send("Target.getTargets", json!({}), None).await.unwrap();
    assert!(
        !frames.to_string().contains("chrome://pegboard"),
        "{frames}"
    );
    assert!(next_request(&mut events, 1).await.is_none());
}

#[tokio::test]
#[ignore]
async fn show_session_focuses_agent_tabs_only() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let person = person_context(&owner).await;
    let c = f.session().await;
    // The person's tabs first (Target.createTarget no longer finds the person's context once
    // an agent window is in front).
    let (person_tab, _) = tab_in(&c, &person, "about:blank").await;
    let (_, s) = open_page(&c, &person).await;
    serve_start(&owner, &mut events).await;
    let agent = agent_context(&owner).await;
    let (agent_tab, agent_s) = agent_tab(&owner, &c, &agent, "about:blank").await;
    let call = |gesture: bool| {
        let (c, s) = (c.clone(), s.clone());
        let js = "import('chrome://resources/js/cr.js').then(cr => cr.sendWithPromise('showSession', 's_aaaaaaaa'))\
             .then(v => ({ ok: v }), e => ({ err: e }))";
        tokio::spawn(async move { eval(&c, &s, js, gesture).await })
    };
    // Without a click: refused in the browser.
    assert_eq!(call(false).await.unwrap()["err"]["code"], "needs_click");
    // The daemon names a person's tab: nothing happens.
    let asked = call(true);
    let r = expect_request(&owner, &mut events, "sessions.tabs").await;
    respond(&owner, &r, json!({ "targetIds": [person_tab] })).await;
    assert_eq!(asked.await.unwrap()["ok"]["shown"], false);
    // The agent's tab: brought forward.
    let asked = call(true);
    let r = expect_request(&owner, &mut events, "sessions.tabs").await;
    respond(&owner, &r, json!({ "targetIds": [agent_tab] })).await;
    assert_eq!(asked.await.unwrap()["ok"]["shown"], true);
    assert_eq!(
        until(
            &c,
            &agent_s,
            "document.visibilityState === 'visible' ? 'visible' : null"
        )
        .await,
        json!("visible")
    );
}

#[tokio::test]
#[ignore]
async fn copy_needs_a_gesture_and_a_short_text() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let person = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &person).await;
    serve_start(&owner, &mut events).await;
    let copy = |text: String, gesture: bool| {
        let (c, s) = (c.clone(), s.clone());
        let js = format!(
            "import('chrome://resources/js/cr.js').then(cr => cr.sendWithPromise('copy', {}))\
             .then(v => ({{ ok: v }}), e => ({{ err: e }}))",
            json!(text)
        );
        tokio::spawn(async move { eval(&c, &s, &js, gesture).await })
    };
    assert_eq!(
        copy("https://a.test/".into(), false).await.unwrap()["err"]["code"],
        "needs_click"
    );
    assert_eq!(
        copy("x".repeat(4097), true).await.unwrap()["err"]["code"],
        "too_large"
    );
    assert!(copy("https://a.test/".into(), true)
        .await
        .unwrap()
        .get("ok")
        .is_some());
    // What is copied is what is shown: nothing hidden (3-3 review).
    for hidden in [
        "https://a.test/\u{202e}gpj",
        "https://a.test/\u{200b}",
        "a\nb",
    ] {
        assert_eq!(
            copy(hidden.into(), true).await.unwrap()["err"]["code"],
            "bad_params",
            "{hidden:?}"
        );
    }
}

/// An agent's session (the session proxy) neither sees nor reaches the page.
#[tokio::test]
#[ignore]
async fn agent_session_cannot_see_or_open_the_page() {
    std::env::set_var("PEGBOARD_TEST_HOOKS", "1");
    if test_fork_binary().is_none() {
        eprintln!("skipped: needs PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>");
        return;
    }
    let fx = common::session_fixture().await;
    let daemon = &fx.browser.conn;
    // The page open in the person's window.
    daemon
        .send("Pegboard.openUi", json!({ "path": "" }), None)
        .await
        .unwrap();
    let mut page = None;
    for _ in 0..50 {
        page = page_targets(daemon)
            .await
            .unwrap()
            .into_iter()
            .find(|t| t.url.starts_with("chrome://pegboard"));
        if page.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let page = page.expect("the page did not open");
    let client = common::client(&fx.endpoint).await;
    // Not among its targets, not attachable.
    let all = client
        .send("Target.getTargets", json!({}), None)
        .await
        .unwrap();
    assert!(!all.to_string().contains("chrome://pegboard"), "{all}");
    assert!(client.attach(&page.target_id).await.is_err());
    // Its own tab navigated there: refused, or an error page without the WebUI.
    let tab = client.attach(&fx.first_target).await.unwrap();
    let _ = client
        .send("Page.navigate", json!({ "url": PAGE }), Some(&tab))
        .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let send = client
        .evaluate(&tab, "typeof (window.chrome && chrome.send)")
        .await
        .unwrap_or(json!("undefined"));
    assert_eq!(send, json!("undefined"));
    // The domain's page methods are refused on the proxy.
    for (method, params) in [
        (
            "Pegboard.uiRespond",
            json!({ "requestId": 1, "result": "{}" }),
        ),
        ("Pegboard.uiNotify", json!({ "topics": ["sessions"] })),
        ("Pegboard.openUi", json!({ "path": "" })),
    ] {
        let r = client.send(method, params, None).await;
        assert_eq!(code(&r), -32601, "{method}");
    }
    fx.shutdown().await;
}

// ---- 3-3 task 5: extensions (pegboard-ui.patch) ----

/// The fork with the probe extension (tests/fixtures/ui-probe-extension) in the person's
/// profile, and a session on its worker once `self.probe` is there.
async fn with_probe() -> Option<(Fork, CdpConn, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ui-probe-extension");
    let f = Fork::start_with(&[
        format!("--load-extension={}", dir.display()),
        "--disable-features=DisableLoadExtensionCommandLineSwitch".to_string(),
    ])
    .await?;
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
    let session = c.attach(&worker.expect("no probe worker")).await.unwrap();
    until(&c, &session, "typeof self.probe === 'function' ? 1 : null").await;
    Some((f, c, session))
}

async fn probe(c: &CdpConn, worker: &str, name: &str) -> Value {
    let out = c
        .evaluate(worker, &format!("self.probe({})", json!(name)))
        .await
        .unwrap();
    eprintln!("probe {name}: {out}");
    out
}

/// The page open and in front in the person's window.
async fn page_in_front(owner: &CdpConn, c: &CdpConn) {
    owner
        .send("Pegboard.openUi", json!({ "path": "" }), None)
        .await
        .unwrap();
    for _ in 0..50 {
        let targets = page_targets(c).await.unwrap();
        if let Some(t) = targets
            .iter()
            .find(|t| t.url.starts_with("chrome://pegboard"))
        {
            // The target has the address before the tab shows the page: an extension is then
            // refused for another reason.
            let page = c.attach(&t.target_id).await.unwrap();
            until(
                c,
                &page,
                "location.protocol === 'chrome:' && document.readyState === 'complete' ? 1 : null",
            )
            .await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the page did not open");
}

#[tokio::test]
#[ignore]
async fn extension_cannot_open_the_page() {
    let Some((f, c, worker)) = with_probe().await else {
        return;
    };
    let (_owner, _events) = f.owner().await;
    let out = probe(&c, &worker, "open").await;
    for way in ["create", "update", "window"] {
        let e = out[way].as_str().unwrap();
        assert!(e.contains("Cannot navigate to"), "{way}: {out}");
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !page_targets(&c)
            .await
            .unwrap()
            .iter()
            .any(|t| t.url.starts_with("chrome://pegboard")),
        "an extension opened the page"
    );
}

#[tokio::test]
#[ignore]
async fn extension_cannot_capture_the_page() {
    let Some((f, c, worker)) = with_probe().await else {
        return;
    };
    let (owner, _events) = f.owner().await;
    page_in_front(&owner, &c).await;
    let out = probe(&c, &worker, "capture").await;
    let e = out["capture"].as_str().unwrap();
    assert_ne!(e, "ok", "{out}");
    assert!(e.contains("Cannot access a chrome:// URL"), "{out}");
}

#[tokio::test]
#[ignore]
async fn extension_cannot_script_or_debug_the_page() {
    let Some((f, c, worker)) = with_probe().await else {
        return;
    };
    let (owner, _events) = f.owner().await;
    page_in_front(&owner, &c).await;
    let out = probe(&c, &worker, "script").await;
    assert_ne!(out["script"], "ok", "{out}");
    assert_ne!(out["debugger"], "ok", "{out}");
}

/// Ways an extension can make a tab that already shows the page show it again (reload,
/// duplicate): written down as they come out (3-3 design 6.2). The page reopened only reads;
/// no change reaches the daemon without a person's click.
#[tokio::test]
#[ignore]
async fn extension_reopen_paths_change_nothing() {
    let Some((f, c, worker)) = with_probe().await else {
        return;
    };
    let (owner, mut events) = f.owner().await;
    page_in_front(&owner, &c).await;
    let out = probe(&c, &worker, "reopen").await;
    eprintln!("reopen paths: {out}");
    // Whatever the pages ask, never a change.
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        if let Some(r) = next_request(&mut events, 1).await {
            let method = r["method"].as_str().unwrap();
            assert!(
                !pegboard_core::ui::methods::METHODS
                    .iter()
                    .any(|(m, k)| *m == method && *k == pegboard_core::ui::methods::Change::Change),
                "a change without a click: {r}"
            );
            respond(&owner, &r, json!({})).await;
        }
    }
}

// ---- 3-3 task 6: the page's screens ----

use std::sync::{Arc, Mutex};

type Answerer = dyn Fn(&str, &Value) -> Result<Value, (String, String)> + Send + Sync;

/// The test as the daemon: answers every request in the background with `answer` (frames
/// with the test JPEG), and keeps what was asked.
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
                        // ("__silent__", _): no answer at all (a lost request).
                        Err((code, _)) if code == "__silent__" => continue,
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
}

fn session_json(id: &str, name: &str, recording: &str) -> Value {
    json!({
        "id": id, "name": name, "profile": "PegboardAgent", "tabGroupId": 1,
        "targets": ["0123456789ABCDEF0123456789ABCDEF"], "state": "active",
        "recordingId": recording, "createdAt": "2026-12-04T01:00:00Z",
        "lastActivityAt": "2026-12-04T01:05:00Z",
        "policy": { "allow": ["eval"], "deny": [], "allowDomains": [], "allowPrivateNetwork": false,
                    "noLocalhost": false, "uploadDir": null, "noExpire": false, "record": [] },
        "allowedForSession": [],
    })
}

fn pending_json(id: &str, name: &str) -> Value {
    json!({
        "confirmId": id, "sessionId": "s_aaaaaaaa", "sessionName": name, "profile": "PegboardAgent",
        "class": "upload", "details": [{ "label": "host", "value": EVIL },
                                       { "label": "대상 페이지", "value": "https://upload.test" },
                                       { "label": "파일", "value": "a.pdf" }],
        "offerAllowForSession": true, "expiresAt": "2099-01-01T00:00:00Z",
    })
}

fn rec_summary(id: &str, name: &str, failed: u64, keep: bool) -> Value {
    json!({
        "recordingId": id, "sessionId": "s_aaaaaaaa", "sessionName": name, "profile": "PegboardAgent",
        "startedAt": "2026-12-04T01:00:00Z", "endedAt": "2026-12-04T01:10:00Z", "running": false,
        "keep": keep, "screen": "recorded", "screenBytes": 10, "totalBytes": 100, "commands": 3,
        "failed": failed, "denied": 0, "human": 1,
    })
}

/// A finished recording planted under a temporary home; its replay model as the daemon
/// gives it, with `name` as the session name.
fn planted_model(name: &str, id: &str) -> Value {
    use pegboard_core::actionlog::{write_manifest_file, ActionEntry, Manifest, ScreenStatus};
    use pegboard_core::recording::format::{FrameKind, IndexLine, NavEvent, NavLine};
    let tmp = tempfile::tempdir().unwrap();
    let paths = pegboard_core::paths::paths_in(tmp.path());
    let dir = paths.recordings.join(id);
    let t = "0123456789ABCDEF0123456789ABCDEF";
    std::fs::create_dir_all(dir.join("screen").join(t)).unwrap();
    let ts = |s: u32| format!("2026-12-04T01:00:{s:02}Z");
    let mut m = Manifest::new(id, "s_aaaaaaaa", name, "PegboardAgent", &ts(0), "c", "a");
    m.ended_at = Some(ts(59));
    m.screen = ScreenStatus::Recorded;
    write_manifest_file(&dir, &m).unwrap();
    let cmd = |seq: u64, s: u32, ok: bool, error: Option<&str>| ActionEntry {
        seq,
        ts: ts(s),
        session_id: "s_aaaaaaaa".into(),
        target_id: Some(t.into()),
        url: Some(format!("https://example.test/{EVIL}")),
        command: "click".into(),
        args: vec!["click".into(), EVIL.into()],
        ok,
        error: error.map(String::from),
        frame_before: Some(format!("{t}/{:06}.jpg", 1)),
        frame_after: Some(format!("{t}/{:06}.jpg", 2)),
        ..ActionEntry::default()
    };
    let actions = [
        cmd(1, 1, true, None),
        cmd(2, 3, false, Some(&format!("timeout: {EVIL}"))),
        cmd(3, 5, true, None),
    ];
    let lines: String = actions
        .iter()
        .map(|a| serde_json::to_string(a).unwrap() + "\n")
        .collect();
    std::fs::write(dir.join("actions.jsonl"), lines).unwrap();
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
    let nav = NavLine {
        ts: ts(2),
        target_id: t.into(),
        event: NavEvent::Navigated,
        url: Some(format!("https://visited.test/{EVIL}")),
        opener: None,
    };
    std::fs::write(
        dir.join("navigation.jsonl"),
        serde_json::to_string(&nav).unwrap() + "\n",
    )
    .unwrap();
    serde_json::to_value(pegboard_core::recording::replay::model::build(&paths, id).unwrap())
        .unwrap()
}

/// A daemon with one session, one waiting confirmation, two recordings (r_aaaaaaaa failed,
/// r_bbbbbbbb kept), past decisions, settings; every name is `name`.
fn standard_daemon(name: &'static str) -> Arc<Answerer> {
    let model = planted_model(name, "r_aaaaaaaa");
    let version = Arc::new(Mutex::new("v1".to_string()));
    Arc::new(move |method: &str, p: &Value| match method {
        "overview" => Ok(json!({
            "status": { "running": true, "version": "0.1.0", "sessions": 1 },
            "sessions": [session_json("s_aaaaaaaa", name, "r_aaaaaaaa")],
            "pending": [pending_json("c1", name)],
            "storage": { "totalBytes": 200, "keptBytes": 100 },
            "classDefaults": { "upload": "ask", "state": "ask", "clipboard": "deny", "eval": "allow" },
        })),
        "recordings.list" => {
            let all = vec![
                rec_summary("r_aaaaaaaa", name, 1, false),
                rec_summary("r_bbbbbbbb", "다른 세션", 0, true),
            ];
            let filtered: Vec<Value> = all
                .into_iter()
                .filter(|r| match p["filter"].as_str() {
                    Some("failed") => r["failed"].as_u64() > Some(0),
                    Some("kept") => r["keep"] == true,
                    _ => true,
                })
                .collect();
            Ok(json!({ "recordings": filtered, "total": 2, "next": null,
                       "totalBytes": 200, "keptBytes": 100 }))
        }
        "recordings.get" => Ok(model.clone()),
        "confirmations.history" => Ok(json!({ "decisions": [{
            "ts": "2026-12-04T01:00:03Z", "recordingId": "r_aaaaaaaa", "sessionId": "s_aaaaaaaa",
            "sessionName": name, "seq": 2, "command": "upload", "outcome": "denied", "by": "ui",
            "waitMs": 1000 }] })),
        "settings.get" => Ok(json!({
            "recording": { "maxAgeDays": 14, "maxTotalGb": 5.0, "maxPerRecordingGb": 1.0,
                           "screenOffDomains": ["bank.test"] },
            "version": version.lock().unwrap().clone(),
            "inForce": {}, "fileMatches": true, "policyDefaults": {},
            "classDefaults": { "upload": "ask" }, "status": { "version": "0.1.0" },
        })),
        "settings.set" => {
            if p["expectedVersion"] != *version.lock().unwrap() {
                return Err(("conflict".into(), "changed".into()));
            }
            *version.lock().unwrap() = "v2".into();
            Ok(json!({ "recording": p["recording"], "version": "v2" }))
        }
        _ => Ok(json!({})),
    })
}

/// The fork, its person's page and a fake daemon `answer`.
async fn page_with(answer: Arc<Answerer>) -> Option<(Fork, CdpConn, String, FakeDaemon, CdpConn)> {
    let f = Fork::start().await?;
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let daemon = FakeDaemon::start(owner.clone(), events, answer);
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    Some((f, c, s, daemon, owner))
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

/// Every element's text matching `selector`.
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

async fn wait_for(c: &CdpConn, s: &str, selector: &str) {
    until(
        c,
        s,
        &format!("document.querySelector({}) ? 1 : null", json!(selector)),
    )
    .await;
}

#[tokio::test]
#[ignore]
async fn now_lists_sessions_and_pending_confirmations() {
    let Some((_f, c, s, _d, _o)) = page_with(standard_daemon("가격 조사")).await else {
        return;
    };
    wait_for(&c, &s, "[data-session=\"s_aaaaaaaa\"]").await;
    wait_for(&c, &s, "[data-confirm=\"c1\"]").await;
    let card = texts(&c, &s, "[data-session] .card-head").await;
    assert!(card[0].starts_with("s_aaaaaaaa"), "{card:?}");
    let policy = texts(&c, &s, "[data-session] .policy").await;
    assert!(policy[0].contains("스크립트 실행 허용"), "{policy:?}");
    // (A badge beside the word where the links stand at the side.)
    let link = texts(&c, &s, &format!("{LINKS} a[data-view=\"confirmations\"]")).await;
    assert!(
        link[0].starts_with("요청") && link[0].contains('1'),
        "{link:?}"
    );
    // The card as the dialog: session and profile first, what is asked in a sentence, the
    // time left counting down; above the sessions.
    let head = texts(&c, &s, "[data-confirm] .card-head").await;
    assert!(
        head[0].starts_with("세션 s_aaaaaaaa · 프로필 PegboardAgent · "),
        "{head:?}"
    );
    assert_eq!(
        texts(&c, &s, "[data-confirm] .sentence").await,
        ["파일 1개를 https://upload.test에 업로드하려고 합니다"]
    );
    let left = || async {
        let t = texts(&c, &s, "[data-confirm] .left").await;
        t[0].trim_start_matches(" · ")
            .trim_end_matches("초 남음")
            .parse::<u64>()
            .unwrap()
    };
    let first = left().await;
    tokio::time::sleep(Duration::from_millis(2100)).await;
    assert!(left().await < first);
    assert_eq!(
        eval(
            &c,
            &s,
            "document.querySelector('[data-confirm]').compareDocumentPosition(\
             document.querySelector('[data-session]')) & Node.DOCUMENT_POSITION_FOLLOWING",
            false
        )
        .await,
        json!(4)
    );
}

#[tokio::test]
#[ignore]
async fn a_session_name_cannot_pose_as_the_header() {
    let Some((_f, c, s, _d, _o)) = page_with(standard_daemon(
        "» (s_bbbbbbbb) · 프로필 Default «\u{202e}\n가짜",
    ))
    .await
    else {
        return;
    };
    wait_for(&c, &s, "[data-session]").await;
    let head = texts(&c, &s, "[data-session] .card-head .id").await;
    assert_eq!(head, ["s_aaaaaaaa"]);
    let name = texts(&c, &s, "[data-session] .name").await;
    assert!(
        !name[0].contains('\u{202e}') && !name[0].contains('\n'),
        "{name:?}"
    );
    assert!(name[0].starts_with("에이전트가 붙인 이름: «"), "{name:?}");
}

#[tokio::test]
#[ignore]
async fn confirmation_buttons_answer_with_a_click() {
    let Some((_f, c, s, d, _o)) = page_with(standard_daemon("n")).await else {
        return;
    };
    wait_for(&c, &s, "[data-confirm=\"c1\"][data-ready=\"true\"] button").await;
    // Without a person's input the request stops in the browser.
    eval(
        &c,
        &s,
        "[...document.querySelectorAll('[data-confirm=\"c1\"] button')].find(b => b.textContent === '허용').click(); true",
        false,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(d.asked("confirmations.respond").is_empty());
    // The refusal's notice moved the card: it holds still again first.
    wait_for(&c, &s, "[data-confirm=\"c1\"][data-ready=\"true\"] button").await;
    click_named(&c, &s, "[data-confirm=\"c1\"]", "허용").await;
    for _ in 0..50 {
        if !d.asked("confirmations.respond").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        d.asked("confirmations.respond"),
        [json!({ "confirmId": "c1", "answer": "approve" })]
    );
}

#[tokio::test]
#[ignore]
async fn recordings_filter_and_open() {
    let Some((_f, c, s, d, _o)) = page_with(standard_daemon("n")).await else {
        return;
    };
    click(&c, &s, &format!("{LINKS} a[data-view=\"recordings\"]")).await;
    wait_for(&c, &s, "[data-recording=\"r_bbbbbbbb\"]").await;
    assert_eq!(
        eval(&c, &s, "location.pathname", false).await,
        json!("/recordings")
    );
    click_named(&c, &s, "#app", "실패").await;
    until(
        &c,
        &s,
        "document.querySelectorAll('[data-recording]').length === 1 ? 1 : null",
    )
    .await;
    assert!(d
        .asked("recordings.list")
        .iter()
        .any(|p| p["filter"] == "failed"));
    click_named(&c, &s, "#app", "전체").await;
    wait_for(&c, &s, "[data-recording=\"r_bbbbbbbb\"]").await;
    // The text filter.
    eval(
        &c,
        &s,
        "const i = document.querySelector('input[type=search]'); i.value = '다른'; i.dispatchEvent(new Event('input', { bubbles: true })); true",
        false,
    )
    .await;
    assert_eq!(
        eval(
            &c,
            &s,
            "[...document.querySelectorAll('[data-recording]')].map(e => e.dataset.recording)",
            false
        )
        .await,
        json!(["r_bbbbbbbb"])
    );
    click(&c, &s, "[data-recording=\"r_bbbbbbbb\"]").await;
    assert_eq!(
        until(
            &c,
            &s,
            "location.pathname.startsWith('/recordings/') ? location.pathname : null"
        )
        .await,
        json!("/recordings/r_bbbbbbbb")
    );
    // Back goes back to the list.
    eval(&c, &s, "history.back(); true", false).await;
    wait_for(&c, &s, "[data-recording]").await;
}

#[tokio::test]
#[ignore]
async fn recording_detail_starts_at_the_first_incident_and_holds_the_replay_fixes() {
    let Some((_f, c, s, _d, _o)) = page_with(standard_daemon("n")).await else {
        return;
    };
    eval(&c, &s, "history.pushState({}, '', '/recordings/r_aaaaaaaa'); dispatchEvent(new PopStateEvent('popstate')); true", false).await;
    let seq = until(
        &c,
        &s,
        "(document.querySelector('.replay-root') || {dataset: {}}).dataset.seq || null",
    )
    .await;
    assert_eq!(seq, json!("2"));
    // The frame loads through frame/<id>/<name>.
    until(&c, &s, "(() => { const i = document.getElementById('frame'); return i && !i.hidden && i.complete && i.naturalWidth > 0 ? 1 : null; })()").await;
    // One name per action (R-b), no tab id anywhere (R-a).
    let what = texts(&c, &s, "[aria-label=\"동작 목록\"] [data-seq] .what").await;
    assert!(
        what.iter().all(|w| !w.starts_with("click click")),
        "{what:?}"
    );
    let tabs = eval(
        &c,
        &s,
        "[...document.querySelectorAll('#tabs button')].map(b => b.textContent + '|' + (b.title || b.parentElement.title))",
        false,
    )
    .await;
    assert!(!tabs.to_string().contains("0123456789ABCDEF"), "{tabs}");
    // The title says nothing of the recording (React: how many requests wait, before the name).
    let title = if is_react(&c, &s).await {
        "(1) Pegboard"
    } else {
        "Pegboard"
    };
    assert_eq!(eval(&c, &s, "document.title", false).await, json!(title));
}

#[tokio::test]
#[ignore]
async fn visited_pages_are_text_with_copy() {
    let Some((_f, c, s, _d, _o)) = page_with(standard_daemon("n")).await else {
        return;
    };
    eval(&c, &s, "history.pushState({}, '', '/recordings/r_aaaaaaaa'); dispatchEvent(new PopStateEvent('popstate')); true", false).await;
    wait_for(&c, &s, ".visit").await;
    let got = eval(
        &c,
        &s,
        "({ links: [...document.querySelectorAll('a')].filter(a => !a.closest('nav')).length, \
            nav: [...document.querySelectorAll('nav[aria-label=\"Pegboard\"] a')].map(a => a.getAttribute('href')).join(' '), \
            url: document.querySelector('.visit .url').textContent })",
        false,
    )
    .await;
    // No link but the left tabs' five fixed paths (U15: an address is text, never a link).
    assert_eq!(got["links"], 0, "{got}");
    assert_eq!(
        got["nav"], "/ /recordings /confirmations /settings /devices",
        "{got}"
    );
    assert_eq!(got["url"], format!("https://visited.test/{EVIL}"), "{got}");
    let copied = {
        let (c, s) = (c.clone(), s.clone());
        tokio::spawn(async move {
            eval(&c, &s, "document.querySelector('.visits button.copy, .visits .copy button').click(); new Promise(ok => setTimeout(() => ok(document.querySelector('[role=status]').textContent), 500))", true).await
        })
    };
    assert_eq!(copied.await.unwrap(), json!("주소를 복사했습니다"));
}

#[tokio::test]
#[ignore]
async fn keep_and_delete_need_a_click() {
    let Some((_f, c, s, d, _o)) = page_with(standard_daemon("n")).await else {
        return;
    };
    eval(&c, &s, "history.pushState({}, '', '/recordings/r_aaaaaaaa'); dispatchEvent(new PopStateEvent('popstate')); true", false).await;
    wait_for(&c, &s, "#keep").await;
    eval(
        &c,
        &s,
        "document.getElementById('keep').click(); document.getElementById('delete').click(); true",
        false,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(d.asked("recordings.keep").is_empty() && d.asked("recordings.delete").is_empty());
    let react = is_react(&c, &s).await;
    const ASKS: &str = "[role=\"alertdialog\"]";
    if react {
        // That click opened the question; it is answered with no.
        wait_for(&c, &s, ASKS).await;
        click_named(&c, &s, ASKS, "취소").await;
        until(
            &c,
            &s,
            "document.querySelector('[role=\"alertdialog\"]') ? null : 1",
        )
        .await;
        assert!(d.asked("recordings.delete").is_empty());
    }
    click(&c, &s, "#keep").await;
    for _ in 0..50 {
        if !d.asked("recordings.keep").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        d.asked("recordings.keep"),
        [json!({ "recordingId": "r_aaaaaaaa", "keep": true })]
    );
    // Deleting takes two clicks (React: the button, then the question's), and a double click is
    // not two.
    click(&c, &s, "#delete").await;
    click(&c, &s, "#delete").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(d.asked("recordings.delete").is_empty());
    if react {
        let asks = texts(&c, &s, ASKS).await;
        assert!(asks[0].contains("되돌릴 수 없습니다"), "{asks:?}");
        click_named(&c, &s, ASKS, "삭제").await;
    } else {
        assert_eq!(
            eval(
                &c,
                &s,
                "document.getElementById('delete').dataset.armed",
                false
            )
            .await,
            json!("true")
        );
        click(&c, &s, "#delete").await;
    }
    for _ in 0..50 {
        if !d.asked("recordings.delete").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        d.asked("recordings.delete"),
        [json!({ "recordingId": "r_aaaaaaaa" })]
    );
}

#[tokio::test]
#[ignore]
async fn settings_round_trip_and_conflict() {
    let Some((_f, c, s, d, _o)) = page_with(standard_daemon("n")).await else {
        return;
    };
    click(&c, &s, &format!("{LINKS} a[data-view=\"settings\"]")).await;
    wait_for(&c, &s, "#save").await;
    eval(
        &c,
        &s,
        "const i = document.querySelector('input[aria-label=\"추가할 도메인\"]'); i.value = 'Mail.Test'; \
         [...document.querySelectorAll('button')].find(b => b.textContent === '추가').click(); true",
        false,
    )
    .await;
    click(&c, &s, "#save").await;
    until(
        &c,
        &s,
        "document.querySelector('[role=status]').textContent === '저장했습니다' ? 1 : null",
    )
    .await;
    let sent = d.asked("settings.set");
    assert_eq!(sent[0]["expectedVersion"], "v1", "{sent:?}");
    assert_eq!(
        sent[0]["recording"]["screenOffDomains"],
        json!(["bank.test", "mail.test"])
    );
    // A stale version: the daemon says conflict; the page says so and reads again.
    eval(
        &c,
        &s,
        "document.querySelector('[role=status]').hidden = true; true",
        false,
    )
    .await;
    wait_for(&c, &s, "#save").await;
    // The page read v2 after saving; make the daemon's file change behind it.
    let stale = {
        let (c, s) = (c.clone(), s.clone());
        tokio::spawn(async move {
            eval(
                &c,
                &s,
                "import('chrome://resources/js/cr.js').then(cr => cr.sendWithPromise('request', 'settings.set', JSON.stringify({ recording: {}, expectedVersion: 'v1' }))).then(() => 'saved', e => e.code)",
                true,
            )
            .await
        })
    };
    assert_eq!(stale.await.unwrap(), json!("conflict"));
}

#[tokio::test]
#[ignore]
async fn disconnected_banner_and_recovery() {
    let Some((f, c, s, _d, owner)) = page_with(standard_daemon("n")).await else {
        return;
    };
    wait_for(&c, &s, "[data-session]").await;
    owner.close();
    let banner = until(&c, &s, "(() => { const b = document.getElementById('banner'); return !b || b.hidden ? null : b.textContent; })()").await;
    assert!(
        banner.as_str().unwrap().contains("데몬이 꺼져 있습니다"),
        "{banner}"
    );
    let (owner2, events2) = loop {
        let next = f.session().await;
        let ev = next.events();
        if next.send("Pegboard.claim", json!({}), None).await.is_ok() {
            break (next, ev);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let _d2 = FakeDaemon::start(owner2, events2, standard_daemon("다시"));
    until(
        &c,
        &s,
        "(document.getElementById('banner')?.hidden ?? true) ? 1 : null",
    )
    .await;
    wait_for(&c, &s, "[data-session]").await;
}

#[tokio::test]
#[ignore]
async fn a_running_recording_refreshes_while_visible() {
    let running = {
        let mut m = planted_model("n", "r_aaaaaaaa");
        m["manifest"]["endedAt"] = Value::Null;
        m
    };
    let calls = Arc::new(Mutex::new(0u32));
    let counter = calls.clone();
    let answer: Arc<Answerer> = Arc::new(move |method: &str, _p: &Value| {
        if method == "recordings.get" {
            *counter.lock().unwrap() += 1;
            return Ok(running.clone());
        }
        Ok(json!({ "sessions": [], "pending": [] }))
    });
    let Some((_f, c, s, _d, _o)) = page_with(answer).await else {
        return;
    };
    eval(&c, &s, "history.pushState({}, '', '/recordings/r_aaaaaaaa'); dispatchEvent(new PopStateEvent('popstate')); true", false).await;
    wait_for(&c, &s, "[aria-label=\"동작 목록\"] [data-seq]").await;
    let before = *calls.lock().unwrap();
    tokio::time::sleep(Duration::from_millis(4500)).await;
    let after = *calls.lock().unwrap();
    assert!(after >= before + 2, "{before} -> {after}");
}

#[tokio::test]
#[ignore]
async fn no_link_or_html_from_daemon_text_anywhere() {
    let Some((_f, c, s, _d, _o)) = page_with(standard_daemon(EVIL)).await else {
        return;
    };
    for view in ["now", "recordings", "confirmations", "settings"] {
        click(&c, &s, &format!("{LINKS} a[data-view=\"{view}\"]")).await;
        tokio::time::sleep(Duration::from_millis(800)).await;
    }
    eval(&c, &s, "history.pushState({}, '', '/recordings/r_aaaaaaaa'); dispatchEvent(new PopStateEvent('popstate')); true", false).await;
    wait_for(&c, &s, ".visit").await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let got = eval(
        &c,
        &s,
        "({ pwned: typeof window.pwned, \
           links: [...document.querySelectorAll('a[href]')].filter(a => !a.closest('nav')).length, \
           nav: [...document.querySelectorAll('nav[aria-label=\"Pegboard\"] a')].map(a => a.getAttribute('href')).join(' '), \
           foreignImgs: [...document.querySelectorAll('img')].filter(i => i.id !== 'frame').length })",
        false,
    )
    .await;
    assert_eq!(
        got,
        json!({ "pwned": "undefined", "links": 0, "foreignImgs": 0,
                "nav": "/ /recordings /confirmations /settings /devices" })
    );
}

// ---- 3-3 review: input protection, capture, frames per page ----

/// A click that comes right after the tab came forward again changes nothing (the browser
/// says too_soon); a second later the same click goes through (review I-1).
#[tokio::test]
#[ignore]
async fn a_click_right_after_the_tab_comes_back_changes_nothing() {
    let Some(f) = Fork::start().await else { return };
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let d = FakeDaemon::start(owner.clone(), events, standard_daemon("n"));
    let c = f.session().await;
    let (page, s) = open_page(&c, &ctx).await;
    let change = request_js(
        "confirmations.respond",
        r#"{"confirmId":"c1","answer":"approve"}"#,
    );
    // Another tab in front, then the page again: at once a change is refused.
    let (_, _other) = tab_in(&c, &ctx, "about:blank").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    c.send("Target.activateTarget", json!({ "targetId": page }), None)
        .await
        .unwrap();
    let soon = eval(&c, &s, &change, true).await;
    assert_eq!(soon["err"]["code"], "too_soon", "{soon}");
    assert!(d.asked("confirmations.respond").is_empty());
    // A read is not held back.
    assert!(eval(&c, &s, &request_js("overview", "{}"), false)
        .await
        .get("ok")
        .is_some());
    tokio::time::sleep(SETTLE).await;
    let later = eval(&c, &s, &change, true).await;
    assert!(later.get("ok").is_some(), "{later}");
    assert_eq!(d.asked("confirmations.respond").len(), 1);
}

/// A daemon whose waiting confirmations the test sets.
fn daemon_with_pending(pending: Arc<Mutex<Vec<Value>>>) -> Arc<Answerer> {
    let base = standard_daemon("n");
    Arc::new(move |method: &str, p: &Value| {
        let mut v = base(method, p)?;
        if method == "overview" {
            v["pending"] = Value::Array(pending.lock().unwrap().clone());
        }
        Ok(v)
    })
}

async fn notify(owner: &CdpConn, topic: &str) {
    owner
        .send("Pegboard.uiNotify", json!({ "topics": [topic] }), None)
        .await
        .unwrap();
}

/// A confirmation card that takes the place of another under the pointer is not answered
/// by the click meant for the first; a list that did not change is not built again (the
/// card and its working buttons stay) (review I-1).
#[tokio::test]
#[ignore]
async fn a_card_that_comes_under_the_pointer_is_not_answered() {
    let pending = Arc::new(Mutex::new(vec![pending_json("c1", "n")]));
    let Some((_f, c, s, d, owner)) = page_with(daemon_with_pending(pending.clone())).await else {
        return;
    };
    wait_for(&c, &s, "[data-confirm=\"c1\"][data-ready=\"true\"]").await;
    eval(
        &c,
        &s,
        "document.querySelector('[data-confirm=\"c1\"]').mark = 1; true",
        false,
    )
    .await;
    // The same list again: the same card, still ready.
    let asked = d.asked("overview").len();
    notify(&owner, "confirmations").await;
    for _ in 0..50 {
        if d.asked("overview").len() > asked {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        eval(
            &c,
            &s,
            "(() => { const e = document.querySelector('[data-confirm=\"c1\"]'); \
               return [e.mark, e.dataset.ready, e.querySelector('button').disabled]; })()",
            false
        )
        .await,
        json!([1, "true", false])
    );
    // c2 takes c1's place: a click at once does nothing.
    *pending.lock().unwrap() = vec![pending_json("c2", "n")];
    notify(&owner, "confirmations").await;
    wait_for(&c, &s, "[data-confirm=\"c2\"] button").await;
    click_named(&c, &s, "[data-confirm=\"c2\"]", "허용").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(
        d.asked("confirmations.respond").is_empty(),
        "{:?}",
        d.asked("confirmations.respond")
    );
    // Once it has held still, it answers.
    wait_for(&c, &s, "[data-confirm=\"c2\"][data-ready=\"true\"]").await;
    click_named(&c, &s, "[data-confirm=\"c2\"]", "허용").await;
    for _ in 0..50 {
        if !d.asked("confirmations.respond").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        d.asked("confirmations.respond"),
        [json!({ "confirmId": "c2", "answer": "approve" })]
    );
}

/// A real pointer or key event of the page's target (`Input.*`), as a person's.
async fn input(c: &CdpConn, s: &str, method: &str, params: Value) {
    c.send(&format!("Input.{method}"), params, Some(s))
        .await
        .unwrap();
}

/// Enter, pressed and let go, where the focus is.
async fn press_enter(c: &CdpConn, s: &str) {
    for kind in ["keyDown", "keyUp"] {
        let text = if kind == "keyDown" { "\r" } else { "" };
        input(
            c,
            s,
            "dispatchKeyEvent",
            json!({ "type": kind, "key": "Enter", "code": "Enter",
                    "windowsVirtualKeyCode": 13, "text": text }),
        )
        .await;
    }
}

/// The middle of the button named `name` in the card of `confirm`.
async fn middle_of(c: &CdpConn, s: &str, confirm: &str, name: &str) -> (f64, f64) {
    let js = format!(
        "(() => {{ const b = [...document.querySelectorAll('[data-confirm=\"{confirm}\"] button')]\
           .find(b => b.textContent === '{name}'); const r = b.getBoundingClientRect(); \
           return [r.left + r.width / 2, r.top + r.height / 2]; }})()"
    );
    let v = eval(c, s, &js, false).await;
    (v[0].as_f64().unwrap(), v[1].as_f64().unwrap())
}

#[tokio::test]
#[ignore]
async fn a_press_that_began_before_the_card_was_ready_answers_nothing() {
    let pending = Arc::new(Mutex::new(vec![pending_json("c1", "n")]));
    let Some((_f, c, s, d, owner)) = page_with(daemon_with_pending(pending.clone())).await else {
        return;
    };
    let mouse = |kind: &'static str, pointer: &'static str, (x, y): (f64, f64)| {
        json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1,
                "pointerType": pointer })
    };
    let key = |kind: &'static str, repeat: bool| {
        json!({ "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13,
                "text": if kind == "keyDown" { "\r" } else { "" }, "autoRepeat": repeat })
    };
    // Down while the card is locked, up once it is ready: for each button, mouse and pen.
    for (i, (name, pointer)) in [("허용", "mouse"), ("거부", "mouse"), ("허용", "pen")]
        .into_iter()
        .enumerate()
    {
        let id = format!("press{i}");
        *pending.lock().unwrap() = vec![pending_json(&id, "n")];
        notify(&owner, "confirmations").await;
        wait_for(
            &c,
            &s,
            &format!("[data-confirm=\"{id}\"][data-ready=\"false\"]"),
        )
        .await;
        let at = middle_of(&c, &s, &id, name).await;
        input(
            &c,
            &s,
            "dispatchMouseEvent",
            mouse("mousePressed", pointer, at),
        )
        .await;
        wait_for(
            &c,
            &s,
            &format!("[data-confirm=\"{id}\"][data-ready=\"true\"]"),
        )
        .await;
        input(
            &c,
            &s,
            "dispatchMouseEvent",
            mouse("mouseReleased", pointer, at),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(
            d.asked("confirmations.respond").is_empty(),
            "{name} by {pointer}: {:?}",
            d.asked("confirmations.respond")
        );
    }
    // Enter held since before the button was ready: its repeats answer nothing.
    *pending.lock().unwrap() = vec![pending_json("held", "n")];
    notify(&owner, "confirmations").await;
    wait_for(&c, &s, "[data-confirm=\"held\"][data-ready=\"false\"]").await;
    input(&c, &s, "dispatchKeyEvent", key("keyDown", false)).await;
    wait_for(&c, &s, "[data-confirm=\"held\"][data-ready=\"true\"]").await;
    eval(
        &c,
        &s,
        "[...document.querySelectorAll('[data-confirm=\"held\"] button')].find(b => b.textContent === '허용').focus(); true",
        false,
    )
    .await;
    for _ in 0..3 {
        input(&c, &s, "dispatchKeyEvent", key("keyDown", true)).await;
    }
    input(&c, &s, "dispatchKeyEvent", key("keyUp", false)).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("confirmations.respond").is_empty());
    // Held since before this page had the keyboard: only repeats come, and answer nothing.
    for _ in 0..3 {
        input(&c, &s, "dispatchKeyEvent", key("keyDown", true)).await;
    }
    input(&c, &s, "dispatchKeyEvent", key("keyUp", false)).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("confirmations.respond").is_empty());
    // A press that begins now answers.
    let at = middle_of(&c, &s, "held", "거부").await;
    for kind in ["mousePressed", "mouseReleased"] {
        input(&c, &s, "dispatchMouseEvent", mouse(kind, "mouse", at)).await;
    }
    for _ in 0..50 {
        if !d.asked("confirmations.respond").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        d.asked("confirmations.respond"),
        [json!({ "confirmId": "held", "answer": "deny" })]
    );
}

/// Frames count against the page that shows them: one page that asks for many does not stop
/// another page's frames (review, minor).
#[tokio::test]
#[ignore]
async fn frames_count_against_their_own_page() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, a) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let t = "0123456789ABCDEF0123456789ABCDEF";
    let many = format!(
        "for (let n = 1; n <= 20; n++) {{ const i = document.createElement('img'); \
           i.src = 'frame/r_aaaaaaaa/{t}/' + String(n).padStart(6, '0') + '.jpg'; \
           document.body.append(i); }} true"
    );
    eval(&c, &a, &many, false).await;
    // Unanswered: at most the page's 16 reach the owner.
    let mut first = 0;
    while let Some(r) = next_request(&mut events, 2).await {
        if r["method"] == "recordings.frame" {
            first += 1;
        }
    }
    assert_eq!(first, 16);
    // Another page's frame still goes.
    let (_, b) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
    let one = format!(
        "new Promise(ok => {{ const i = document.createElement('img'); i.onload = () => ok(i.naturalWidth); \
           i.onerror = () => ok(-1); i.src = 'frame/r_aaaaaaaa/{t}/000099.jpg'; document.body.append(i); }})"
    );
    let loading = {
        let (c, b) = (c.clone(), b.clone());
        tokio::spawn(async move { eval(&c, &b, &one, false).await })
    };
    let r = expect_request(&owner, &mut events, "recordings.frame").await;
    owner
        .send(
            "Pegboard.uiRespond",
            json!({ "requestId": r["requestId"], "data": data_encoding::BASE64.encode(JPEG) }),
            None,
        )
        .await
        .unwrap();
    assert!(loading.await.unwrap().as_i64().unwrap() > 0);
}

/// A tab capture that began on a web page goes on when the tab goes back to chrome://pegboard
/// (observed); the page then shows "화면 공유 중" and nothing else, the browser refuses its
/// reads and frames, and when the capture ends the page reads again (review I-2). The capture
/// is a web page's getDisplayMedia in another tab, the source picked by the tab's title.
#[tokio::test]
#[ignore]
async fn a_captured_tab_shows_no_data() {
    let Some(f) =
        Fork::start_with(&["--auto-select-tab-capture-source-by-title=pb-captured".to_string()])
            .await
    else {
        return;
    };
    let (owner, events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let d = FakeDaemon::start(owner.clone(), events, standard_daemon("n"));
    let fx = common::fixture().await;
    let c = f.session().await;
    // Tab A: the page, then a web page (A's history goes back to the page).
    let (a_target, a) = open_page(&c, &ctx).await;
    wait_for(&c, &a, "[data-session]").await;
    c.navigate(&a, &format!("{}/", fx.origin)).await.unwrap();
    until(&c, &a, "document.readyState === 'complete' ? 1 : null").await;
    eval(&c, &a, "document.title = 'pb-captured'; true", false).await;
    // Tab B captures tab A.
    let (_, b) = tab_in(&c, &ctx, &format!("{}/", fx.origin)).await;
    until(&c, &b, "document.readyState === 'complete' ? 1 : null").await;
    let started = eval(
        &c,
        &b,
        "navigator.mediaDevices.getDisplayMedia({ video: true }).then(st => { window.st = st; \
           return st.getVideoTracks()[0].label || 'live'; }, e => 'error: ' + e.name)",
        true,
    )
    .await;
    assert!(!started.as_str().unwrap().starts_with("error"), "{started}");
    // A goes back to the page.
    c.send(
        "Target.activateTarget",
        json!({ "targetId": a_target }),
        None,
    )
    .await
    .unwrap();
    // Back (as the back button, or an extension's tabs.goBack).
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
    let live = eval(&c, &b, "window.st.getVideoTracks()[0].readyState", false).await;
    eprintln!("OBSERVED capture after going back to chrome://pegboard: {live}");
    assert_eq!(live, json!("live"), "the capture ended on going back");
    let banner = until(
        &c,
        &a,
        "(() => { const b = document.getElementById('captured'); return !b || b.hidden ? null : b.textContent; })()",
    )
    .await;
    assert!(
        banner.as_str().unwrap().contains("화면 공유 중"),
        "{banner}"
    );
    assert_eq!(
        eval(&c, &a, "document.querySelectorAll('#app *').length", false).await,
        json!(0)
    );
    let read = eval(&c, &a, &request_js("overview", "{}"), false).await;
    assert_eq!(read["err"]["code"], "being_captured", "{read}");
    let frames_before = d.asked("recordings.frame").len();
    let t = "0123456789ABCDEF0123456789ABCDEF";
    let img = eval(
        &c,
        &a,
        &format!(
            "new Promise(ok => {{ const i = new Image(); i.onload = () => ok('loaded'); \
               i.onerror = () => ok('error'); i.src = 'frame/r_aaaaaaaa/{t}/000001.jpg'; }})"
        ),
        false,
    )
    .await;
    assert_eq!(img, json!("error"));
    assert_eq!(d.asked("recordings.frame").len(), frames_before);
    // The capture ends: the page reads again.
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
        "(document.getElementById('captured')?.hidden ?? true) && document.querySelector('[data-session]') ? 1 : null",
    )
    .await;
}

// ---- 3-3 manual check: asking again, accessibility ----

/// A view whose request got no answer (the browser's 15 s limit: timeout) asks again by
/// itself (3-3 manual check 13).
#[tokio::test]
#[ignore]
async fn a_view_that_got_no_answer_asks_again() {
    let base = standard_daemon("n");
    let overviews = Arc::new(Mutex::new(0u32));
    let count = overviews.clone();
    let answer: Arc<Answerer> = Arc::new(move |method: &str, p: &Value| {
        if method == "overview" {
            let mut n = count.lock().unwrap();
            *n += 1;
            if *n == 1 {
                return Err(("__silent__".into(), String::new()));
            }
        }
        base(method, p)
    });
    let Some((_f, c, s, _d, _o)) = page_with(answer).await else {
        return;
    };
    // The first answer never comes: timeout after 15 s, then 2 s, then the view is read.
    let start = Instant::now();
    loop {
        let shown = eval(
            &c,
            &s,
            "!!document.querySelector('[data-session]') && document.body.dataset.connected === 'true' && (s => !s || s.textContent.startsWith('데몬 연결됨'))(document.getElementById('status'))",
            false,
        )
        .await;
        if shown == json!(true) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the view was not read again"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert!(*overviews.lock().unwrap() >= 2);
}

/// What a screen reader and the keyboard need (3-3 manual check 5): the replay's actions and
/// the visited pages are in the Tab order and Enter chooses them; the timeline's marks have
/// words, not only a sign; what ← → chose is said (aria-live); a session card is named by
/// its session; after Enter on a recording the focus is on the new view's heading.
#[tokio::test]
#[ignore]
async fn keyboard_and_screen_reader_find_their_way() {
    let Some((_f, c, s, _d, _o)) = page_with(standard_daemon("가격 조사")).await else {
        return;
    };
    wait_for(&c, &s, "[data-session]").await;
    let label = eval(
        &c,
        &s,
        "document.querySelector('[data-session]').getAttribute('aria-label')",
        false,
    )
    .await;
    assert_eq!(
        label,
        json!("세션 s_aaaaaaaa, 에이전트가 붙인 이름 가격 조사"),
        "{label}"
    );
    // Enter on a recording: the replay opens and the focus is on its heading.
    click(&c, &s, &format!("{LINKS} a[data-view=\"recordings\"]")).await;
    wait_for(&c, &s, "[data-recording=\"r_aaaaaaaa\"]").await;
    // The left tabs are links and the one shown is the current page (said by a screen
    // reader; it did not say it on buttons, 3-3 manual check 5).
    assert_eq!(
        eval(
            &c,
            &s,
            "[...document.querySelectorAll('nav[aria-label=\"Pegboard\"] [aria-current=\"page\"]')].map(e => e.tagName + ' ' + \
               e.dataset.view + ' ' + e.getAttribute('aria-current') + ' ' + e.getAttribute('href'))",
            false,
        )
        .await,
        json!(["A recordings page /recordings"])
    );
    eval(
        &c,
        &s,
        "document.querySelector('[data-recording=\"r_aaaaaaaa\"]').focus(); true",
        false,
    )
    .await;
    press_enter(&c, &s).await;
    wait_for(&c, &s, "[aria-label=\"동작 목록\"] [data-seq]").await;
    assert_eq!(
        until(
            &c,
            &s,
            "document.activeElement && document.activeElement !== document.body ? document.activeElement.tagName : null",
        )
        .await,
        json!("H1")
    );
    let got = eval(
        &c,
        &s,
        "({ actions: [...document.querySelectorAll('[aria-label=\"동작 목록\"] [data-seq]')].every(li => li.tabIndex === 0), \
            visits: [...document.querySelectorAll('.visit')].every(li => li.tabIndex === 0), \
            marks: [...document.querySelectorAll('#timeline .mark')].map(m => m.getAttribute('aria-label')) })",
        false,
    )
    .await;
    assert_eq!(got["actions"], true, "{got}");
    assert_eq!(got["visits"], true, "{got}");
    let marks = got["marks"].as_array().unwrap();
    assert!(!marks.is_empty(), "{got}");
    for m in marks {
        let m = m.as_str().unwrap_or("");
        assert!(m.chars().count() > 3, "a mark without words: {got}");
    }
    assert!(
        marks.iter().any(|m| m.as_str().unwrap().contains("실패")),
        "{got}"
    );
    // Enter on an action chooses it; ← → is said.
    eval(
        &c,
        &s,
        "document.querySelector('[aria-label=\"동작 목록\"] [data-seq]').focus(); true",
        false,
    )
    .await;
    press_enter(&c, &s).await;
    assert_eq!(
        until(
            &c,
            &s,
            "document.querySelector('.replay-root').dataset.seq === '1' ? 1 : null"
        )
        .await,
        json!(1)
    );
    let said = eval(
        &c,
        &s,
        "document.getElementById('replay-live').textContent",
        false,
    )
    .await;
    eval(
        &c,
        &s,
        "document.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight' })); true",
        false,
    )
    .await;
    let live = eval(
        &c,
        &s,
        "({ text: document.getElementById('replay-live').textContent, \
            polite: document.getElementById('replay-live').getAttribute('aria-live') })",
        false,
    )
    .await;
    assert_eq!(live["polite"], "polite");
    assert_ne!(live["text"], said, "{live}");
    assert!(
        live["text"].as_str().unwrap().starts_with("동작 전"),
        "{live}"
    );
}

/// No past decisions: the table says so in a row of its own, not a bare header (3-3 manual
/// check, minor).
#[tokio::test]
#[ignore]
async fn an_empty_history_says_so() {
    let base = standard_daemon("n");
    let answer: Arc<Answerer> = Arc::new(move |method: &str, p: &Value| {
        if method == "confirmations.history" {
            return Ok(json!({ "decisions": [] }));
        }
        base(method, p)
    });
    let Some((_f, c, s, _d, _o)) = page_with(answer).await else {
        return;
    };
    click(&c, &s, &format!("{LINKS} a[data-view=\"confirmations\"]")).await;
    let empty = until(
        &c,
        &s,
        "(() => { const h = document.querySelector('.history'); \
           if (!h || !h.textContent.includes('지난 요청이 없습니다')) return null; \
           const row = h.querySelector('tr.empty td'); \
           const table = h.querySelector('table') || h.closest('table'); \
           return { span: table ? (row ? row.colSpan : null) : 6, \
                    wide: h.getBoundingClientRect().width >= h.parentElement.clientWidth - 1 }; })()",
    )
    .await;
    // As wide as the view, not as its header row.
    assert_eq!(empty, json!({ "span": 6, "wide": true }));
}

// ---- the screen review's views (the React page only) ----

/// `base` with `method` answered by `v`.
fn with_answer(base: Arc<Answerer>, method: &'static str, v: Value) -> Arc<Answerer> {
    Arc::new(move |m: &str, p: &Value| {
        if m == method {
            return Ok(v.clone());
        }
        base(m, p)
    })
}

/// A session's card says its last command, and its closing takes two presses: the second one is
/// taken only after the button held still for a second again.
#[tokio::test]
#[ignore]
async fn a_session_closes_at_the_second_press() {
    let mut session = session_json("s_aaaaaaaa", "n", "r_aaaaaaaa");
    session["last"] = json!({ "seq": 3, "ts": "2026-12-04T01:05:00Z", "command": EVIL,
                              "url": "https://shop.test/list" });
    let overview = json!({
        "status": { "running": true }, "sessions": [session], "pending": [],
        "storage": { "totalBytes": 200, "keptBytes": 0 }, "classDefaults": {},
    });
    let answer = with_answer(standard_daemon("n"), "overview", overview);
    let Some((_f, c, s, d, _o)) = page_with(answer).await else {
        return;
    };
    const CARD: &str = "[data-session=\"s_aaaaaaaa\"]";
    const READY: &str = "[data-session=\"s_aaaaaaaa\"][data-ready=\"true\"]";
    wait_for(&c, &s, READY).await;
    if !is_react(&c, &s).await {
        return;
    }
    assert_eq!(
        texts(&c, &s, &format!("{CARD} .doing")).await,
        [format!("명령: «{EVIL}» · 페이지: https://shop.test/list")]
    );
    click_named(&c, &s, CARD, "세션 닫기").await;
    // At once again: a double click is not two presses.
    click(&c, &s, &format!("{CARD} button[data-armed]")).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(d.asked("sessions.close").is_empty());
    let warn = texts(&c, &s, &format!("{CARD} .warn")).await;
    assert!(warn[0].contains("받은 파일이 있으면 삭제"), "{warn:?}");
    wait_for(&c, &s, READY).await;
    click_named(&c, &s, CARD, "한 번 더 눌러 닫기").await;
    for _ in 0..50 {
        if !d.asked("sessions.close").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        d.asked("sessions.close"),
        [json!({ "sessionId": "s_aaaaaaaa" })]
    );
}

/// A request's card brings the agent's window forward, which is no answer; back at the page the
/// answers wait their second again.
#[tokio::test]
#[ignore]
async fn the_agents_window_comes_from_a_card_and_is_no_answer() {
    let tab = Arc::new(Mutex::new(String::new()));
    let named = tab.clone();
    let base = standard_daemon("n");
    let answer: Arc<Answerer> = Arc::new(move |m: &str, p: &Value| {
        if m == "sessions.tabs" {
            return Ok(json!({ "targetIds": [named.lock().unwrap().clone()] }));
        }
        base(m, p)
    });
    let Some((_f, c, s, d, owner)) = page_with(answer).await else {
        return;
    };
    const CARD: &str = "[data-confirm=\"c1\"]";
    const READY: &str = "[data-confirm=\"c1\"][data-ready=\"true\"]";
    wait_for(&c, &s, CARD).await;
    if !is_react(&c, &s).await {
        return;
    }
    let page = c
        .send("Target.getTargetInfo", json!({}), Some(&s))
        .await
        .unwrap()["targetInfo"]["targetId"]
        .clone();
    let front = || async {
        c.send("Target.activateTarget", json!({ "targetId": page }), None)
            .await
            .unwrap();
    };
    let agent = agent_context(&owner).await;
    *tab.lock().unwrap() = agent_tab(&owner, &c, &agent, "about:blank").await.0;
    front().await;
    tokio::time::sleep(SETTLE).await;
    wait_for(&c, &s, READY).await;
    eval(
        &c,
        &s,
        "window.__locks = 0; new MutationObserver(ms => ms.forEach(m => { \
           window.__locks += m.target.dataset.ready === 'false'; })) \
           .observe(document.querySelector('[data-confirm=\"c1\"]'), \
             { attributes: true, attributeFilter: ['data-ready'] }); true",
        false,
    )
    .await;
    click_named(&c, &s, CARD, "에이전트 창 보기").await;
    for _ in 0..50 {
        if !d.asked("sessions.tabs").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        d.asked("sessions.tabs"),
        [json!({ "sessionId": "s_aaaaaaaa" })]
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    // (「에이전트 창을 찾지 못했습니다」 otherwise.)
    assert_eq!(texts(&c, &s, "[role=status]").await.join(""), "");
    assert!(d.asked("confirmations.respond").is_empty());
    front().await;
    until(&c, &s, "window.__locks > 0 ? 1 : null").await;
    tokio::time::sleep(SETTLE).await;
    wait_for(&c, &s, READY).await;
    click_named(&c, &s, CARD, "거부").await;
    for _ in 0..50 {
        if !d.asked("confirmations.respond").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(
        d.asked("confirmations.respond"),
        [json!({ "confirmId": "c1", "answer": "deny" })]
    );
}

/// The MCP setting passes the browser's own rule on what is copied (one line, nothing hidden,
/// 4,096 bytes), with the domain typed. (It goes to the test machine's clipboard.)
#[tokio::test]
#[ignore]
async fn the_setting_that_connects_an_agent_is_copied() {
    let overview = json!({
        "status": { "running": true }, "sessions": [], "pending": [],
        "storage": { "totalBytes": 0, "keptBytes": 0 }, "classDefaults": {},
        "connect": { "command": "/Applications/Pegboard.app/Contents/Helpers/pegboard",
                     "moveFirst": false, "requireAllowDomain": false, "forceNoLocalhost": false },
    });
    let answer = with_answer(standard_daemon("n"), "overview", overview);
    let Some((_f, c, s, _d, _o)) = page_with(answer).await else {
        return;
    };
    wait_for(&c, &s, "#app h2").await;
    if !is_react(&c, &s).await {
        return;
    }
    eval(
        &c,
        &s,
        "document.querySelector('.pilot-connect input').focus(); true",
        false,
    )
    .await;
    input(
        &c,
        &s,
        "insertText",
        json!({ "text": "docs.example.com, example.org" }),
    )
    .await;
    let setting = until(
        &c,
        &s,
        "(() => { const t = document.querySelector('.pilot-connect code')?.textContent; \
           return t && t.includes('example.org') ? JSON.parse(t).mcpServers.pegboard : null; })()",
    )
    .await;
    assert_eq!(
        setting["args"],
        json!(["mcp", "--allow-domain", "docs.example.com,example.org"])
    );
    tokio::time::sleep(SETTLE).await;
    click_named(&c, &s, ".pilot-connect", "설정 복사").await;
    until(
        &c,
        &s,
        "[...document.querySelectorAll('.pilot-connect button')].some(b => b.textContent === '복사됨') ? 1 : null",
    )
    .await;
}

/// A past request opens its recording at the request, by an address that a reload opens too.
#[tokio::test]
#[ignore]
async fn a_past_request_opens_its_recording_at_that_moment() {
    let history = json!({ "decisions": [{
        "ts": "2026-12-04T01:00:05Z", "recordingId": "r_aaaaaaaa", "sessionId": "s_aaaaaaaa",
        "sessionName": "n", "seq": 3, "command": "upload", "outcome": "approved", "by": "ui",
        "waitMs": 1000 }] });
    let answer = with_answer(standard_daemon("n"), "confirmations.history", history);
    let Some((_f, c, s, _d, _o)) = page_with(answer).await else {
        return;
    };
    click(&c, &s, &format!("{LINKS} a[data-view=\"confirmations\"]")).await;
    wait_for(&c, &s, ".history button").await;
    if !is_react(&c, &s).await {
        return;
    }
    click_named(&c, &s, ".history", "녹화 보기").await;
    // (Without the moment it opens at action 2, the first incident.)
    const SHOWN: &str = "document.querySelector('.replay-root')?.dataset.seq === '3' \
                         ? location.pathname + location.search : null";
    let path = json!("/recordings/r_aaaaaaaa?at=3");
    assert_eq!(until(&c, &s, SHOWN).await, path);
    eval(&c, &s, "window.__old = true", false).await;
    c.send("Page.reload", json!({}), Some(&s)).await.unwrap();
    until(&c, &s, "window.__old ? null : 1").await;
    assert_eq!(until(&c, &s, SHOWN).await, path);
}

/// A tab whose settings were changed and not saved asks before it closes, and staying keeps the
/// change. (`Page.close` runs the page's own question as the tab's close button does.)
#[tokio::test]
#[ignore]
async fn settings_that_are_not_saved_ask_before_the_tab_closes() {
    let Some((_f, c, s, _d, _o)) = page_with(standard_daemon("n")).await else {
        return;
    };
    click(&c, &s, &format!("{LINKS} a[data-view=\"settings\"]")).await;
    wait_for(&c, &s, "#save").await;
    if !is_react(&c, &s).await {
        return;
    }
    // Typed with a key: the browser asks only for a page that the person used.
    eval(
        &c,
        &s,
        "document.querySelector('[data-part=\"device\"] input[type=number]').focus(); true",
        false,
    )
    .await;
    for kind in ["keyDown", "keyUp"] {
        let text = if kind == "keyDown" { "1" } else { "" };
        input(
            &c,
            &s,
            "dispatchKeyEvent",
            json!({ "type": kind, "key": "1", "code": "Digit1", "windowsVirtualKeyCode": 49,
                    "text": text }),
        )
        .await;
    }
    wait_for(&c, &s, "[data-dirty=\"true\"]").await;
    c.send("Page.enable", json!({}), Some(&s)).await.unwrap();
    let mut events = c.events();
    let closing = {
        let (c, s) = (c.clone(), s.clone());
        tokio::spawn(async move { c.send("Page.close", json!({}), Some(&s)).await.is_ok() })
    };
    let asked = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match events.recv().await {
                Ok(e) if e.method == "Page.javascriptDialogOpening" => return e.params,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("connection closed"),
            }
        }
    })
    .await
    .expect("the tab closed, or did not ask");
    assert_eq!(asked["type"], "beforeunload", "{asked}");
    c.send(
        "Page.handleJavaScriptDialog",
        json!({ "accept": false }),
        Some(&s),
    )
    .await
    .unwrap();
    let _ = closing.await;
    assert_eq!(
        eval(
            &c,
            &s,
            "document.querySelectorAll('[data-dirty=\"true\"]').length",
            false
        )
        .await,
        json!(1)
    );
}
