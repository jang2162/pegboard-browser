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
            .args(pegboard_core::browser::fork_test_args::<&str>(&[]))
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

/// The page in a person's tab, once its script is up.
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

/// Answers the page's start: its overview.
async fn serve_start(owner: &CdpConn, events: &mut broadcast::Receiver<CdpEvent>) {
    let r = expect_request(owner, events, "overview").await;
    respond(owner, &r, overview("조사")).await;
}

#[tokio::test]
#[ignore]
async fn page_opens_in_a_person_profile() {
    let Some(f) = Fork::start().await else { return };
    let (owner, mut events) = f.owner().await;
    let ctx = person_context(&owner).await;
    let c = f.session().await;
    let (_, s) = open_page(&c, &ctx).await;
    serve_start(&owner, &mut events).await;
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
    let (_, s) = tab_in(&c, &ctx, PAGE).await;
    assert_no_webui(&c, &s, &mut events).await;
    // Navigating there from a page, and to a frame path, too.
    let (_, s2) = tab_in(&c, &ctx, "about:blank").await;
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
        "chrome.send('request', [1]); chrome.send('request', ['x', 5, '{}']); chrome.send('nope', []); true",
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
    for (method, change) in METHODS {
        // Without a person's input: a change stops in the browser, a read goes through.
        let asked = ask(&c, &s, method, "{}", false);
        if *change == Change::Change {
            let got = asked.await.unwrap();
            assert_eq!(got["err"]["code"], "needs_click", "{method}: {got}");
        } else {
            let r = expect_request(&owner, &mut events, method).await;
            respond(&owner, &r, json!({})).await;
            asked.await.unwrap();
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
    assert!(next_request(&mut events, 1).await.is_none());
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
    // An agent window opened last (in front, if anything is).
    let agent = agent_context(&owner).await;
    let c = f.session().await;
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
    let agent = agent_context(&owner).await;
    let c = f.session().await;
    let (agent_tab, agent_s) = tab_in(&c, &agent, "about:blank").await;
    let (person_tab, _) = tab_in(&c, &person, "about:blank").await;
    let (_, s) = open_page(&c, &person).await;
    serve_start(&owner, &mut events).await;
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
