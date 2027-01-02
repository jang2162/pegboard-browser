use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use pegboard_protocol::{ActionClass, ConfirmOutcome, SessionId};
use tokio::sync::Notify;

use super::*;
use crate::confirm::{ConfirmAsk, CONFIRM_TIMEOUT};
use crate::link::fake::FakeBrowser;
use crate::paths::paths_in;
use crate::recording::replay::model::testkit::{command, frame, plant, T1, T2};

/// Answers every method with what it was asked; counts the calls and those running; holds
/// each call until `release` when `gated`.
#[derive(Default)]
struct Echo {
    calls: AtomicUsize,
    running: AtomicUsize,
    most: AtomicUsize,
    gated: bool,
    release: Notify,
    reply: Mutex<Option<UiAnswer>>,
}

#[async_trait]
impl UiBackend for Echo {
    async fn call(&self, method: &str, params: Value) -> Result<UiAnswer, UiError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        if self.gated {
            self.release.notified().await;
        }
        self.running.fetch_sub(1, Ordering::SeqCst);
        if let Some(r) = self.reply.lock().unwrap().clone() {
            return Ok(r);
        }
        Ok(UiAnswer::Json(
            json!({ "method": method, "params": params }),
        ))
    }
}

async fn served(backend: &Arc<Echo>) -> (FakeBrowser, JoinHandle<()>) {
    let (link, fake) = FakeBrowser::start();
    let conn = CdpConn::over(&link).await.unwrap();
    let weak: Weak<dyn UiBackend> = Arc::downgrade(&(backend.clone() as Arc<dyn UiBackend>));
    let events = conn.events();
    let serving = serve_ui(conn, events, link, weak);
    (fake, serving)
}

fn request(id: i64, method: &str, params: &str) -> Value {
    json!({ "method": UI_REQUEST, "sessionId": "B1",
            "params": { "requestId": id, "method": method, "params": params } })
}

/// The next `uiRespond`, answered; its parameters.
async fn responded(fake: &mut FakeBrowser) -> Value {
    let m = fake.next().await;
    assert_eq!(m["method"], UI_RESPOND, "{m}");
    assert_eq!(m["sessionId"], "B1", "{m}");
    fake.answer(&m, json!({}));
    m["params"].clone()
}

#[tokio::test]
async fn each_request_gets_exactly_one_answer() {
    let backend = Arc::new(Echo::default());
    let (mut fake, _serving) = served(&backend).await;
    for id in [7, 8, 9] {
        fake.send(request(id, "overview", &format!("{{\"n\":{id}}}")));
    }
    let mut got = Vec::new();
    for _ in 0..3 {
        let p = responded(&mut fake).await;
        let result: Value = serde_json::from_str(p["result"].as_str().unwrap()).unwrap();
        assert_eq!(result["params"]["n"], p["requestId"], "{p}");
        assert_eq!(result["method"], "overview");
        got.push(p["requestId"].as_i64().unwrap());
    }
    got.sort();
    assert_eq!(got, [7, 8, 9]);
    fake.quiet().await;
    assert_eq!(backend.calls.load(Ordering::SeqCst), 3);
}

/// A page asks as soon as the daemon claims the domain: a request that came before
/// `serve_ui` started (its events taken at the claim) is answered (3-3 manual check 13).
#[tokio::test]
async fn a_request_before_serving_starts_is_answered() {
    let backend = Arc::new(Echo::default());
    let (link, mut fake) = FakeBrowser::start();
    let conn = CdpConn::over(&link).await.unwrap();
    let events = conn.events();
    fake.send(request(5, "overview", "{}"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let weak: Weak<dyn UiBackend> = Arc::downgrade(&(backend.clone() as Arc<dyn UiBackend>));
    let _serving = serve_ui(conn, events, link, weak);
    let p = responded(&mut fake).await;
    assert_eq!(p["requestId"], 5, "{p}");
}

#[tokio::test]
async fn unknown_methods_are_refused() {
    let backend = Arc::new(Echo::default());
    let (mut fake, _serving) = served(&backend).await;
    for (id, method) in [
        (1, "session.create"),
        (2, "command.exec"),
        (3, ""),
        (4, "recording.get"),
        (5, "browser.stop"),
    ] {
        fake.send(request(id, method, "{}"));
        let p = responded(&mut fake).await;
        assert_eq!(p["requestId"], id);
        assert_eq!(p["error"], "bad_params", "{method}: {p}");
        assert!(p.get("result").is_none());
    }
    // Params that are not one JSON object; a request without its fields.
    for (id, params) in [(6, "[]"), (7, "1"), (8, "{"), (9, "")] {
        fake.send(request(id, "overview", params));
        assert_eq!(responded(&mut fake).await["error"], "bad_params");
    }
    fake.send(json!({ "method": UI_REQUEST, "sessionId": "B1",
                      "params": { "requestId": 10, "method": "overview" } }));
    assert_eq!(responded(&mut fake).await["error"], "bad_params");
    // Too large to be one.
    let big = format!("{{\"x\":\"{}\"}}", "a".repeat(MAX_PARAMS_BYTES));
    fake.send(request(11, "overview", &big));
    assert_eq!(responded(&mut fake).await["error"], "too_large");
    assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn requests_from_other_sessions_are_ignored() {
    let backend = Arc::new(Echo::default());
    let (mut fake, _serving) = served(&backend).await;
    // A target's session the control connection attached (its events reach the
    // connection with that session's id), a request without an id: never answered.
    fake.send(
        json!({ "method": "Target.attachedToTarget", "sessionId": "B1",
                      "params": { "sessionId": "S9", "waitingForDebugger": false,
                                  "targetInfo": { "targetId": "P1", "type": "page" } } }),
    );
    let mut other = request(1, "overview", "{}");
    other["sessionId"] = json!("S9");
    fake.send(other);
    fake.send(json!({ "method": UI_REQUEST, "sessionId": "B1",
                      "params": { "method": "overview", "params": "{}" } }));
    fake.send(
        json!({ "method": "Pegboard.somethingElse", "sessionId": "B1",
                      "params": { "requestId": 2, "method": "overview", "params": "{}" } }),
    );
    fake.quiet().await;
    assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    // The owner's own: answered.
    fake.send(request(3, "overview", "{}"));
    assert_eq!(responded(&mut fake).await["requestId"], 3);
}

#[tokio::test]
async fn at_most_eight_run_at_once() {
    let backend = Arc::new(Echo {
        gated: true,
        ..Echo::default()
    });
    let (mut fake, _serving) = served(&backend).await;
    for id in 0..20 {
        fake.send(request(id, "overview", "{}"));
    }
    for _ in 0..100 {
        if backend.running.load(Ordering::SeqCst) == MAX_RUNNING {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(backend.running.load(Ordering::SeqCst), MAX_RUNNING);
    let mut answered = 0;
    while answered < 20 {
        backend.release.notify_waiters();
        if let Ok(m) = tokio::time::timeout(Duration::from_millis(50), fake.next()).await {
            assert_eq!(m["method"], UI_RESPOND);
            fake.answer(&m, json!({}));
            answered += 1;
        }
    }
    assert_eq!(backend.most.load(Ordering::SeqCst), MAX_RUNNING);
    assert_eq!(backend.calls.load(Ordering::SeqCst), 20);
}

#[tokio::test]
async fn more_than_the_queue_holds_is_busy_at_once() {
    let backend = Arc::new(Echo {
        gated: true,
        ..Echo::default()
    });
    let (mut fake, _serving) = served(&backend).await;
    let extra = 10;
    for id in 0..(MAX_QUEUED + extra) as i64 {
        fake.send(request(id, "overview", "{}"));
    }
    // The ones over the queue are answered at once, the others wait.
    let mut busy = Vec::new();
    for _ in 0..extra {
        let p = responded(&mut fake).await;
        assert_eq!(p["error"], "busy", "{p}");
        busy.push(p["requestId"].as_i64().unwrap());
    }
    busy.sort();
    assert_eq!(
        busy,
        (MAX_QUEUED as i64..(MAX_QUEUED + extra) as i64).collect::<Vec<_>>()
    );
    fake.quiet().await;
    let mut answered = 0;
    while answered < MAX_QUEUED {
        backend.release.notify_waiters();
        if let Ok(m) = tokio::time::timeout(Duration::from_millis(50), fake.next()).await {
            assert!(m["params"].get("result").is_some(), "{m}");
            fake.answer(&m, json!({}));
            answered += 1;
        }
    }
    // Room again.
    fake.send(request(999, "overview", "{}"));
    loop {
        backend.release.notify_waiters();
        if let Ok(m) = tokio::time::timeout(Duration::from_millis(50), fake.next()).await {
            assert_eq!(m["params"]["requestId"], 999);
            assert!(m["params"].get("result").is_some(), "{m}");
            break;
        }
    }
}

#[tokio::test]
async fn answers_over_the_limit_are_errors() {
    let backend = Arc::new(Echo::default());
    let (mut fake, _serving) = served(&backend).await;
    *backend.reply.lock().unwrap() = Some(UiAnswer::Json(json!("a".repeat(MAX_RESULT_BYTES))));
    fake.send(request(1, "recordings.get", "{}"));
    let p = responded(&mut fake).await;
    assert_eq!(p["error"], "too_large", "{}", &p.to_string()[..200]);
    *backend.reply.lock().unwrap() = Some(UiAnswer::Bytes(vec![0; MAX_FRAME_BYTES + 1]));
    fake.send(request(2, "recordings.frame", "{}"));
    assert_eq!(responded(&mut fake).await["error"], "too_large");
    // At the limits: sent.
    *backend.reply.lock().unwrap() = Some(UiAnswer::Bytes(vec![0xFF; 3]));
    fake.send(request(3, "recordings.frame", "{}"));
    assert_eq!(responded(&mut fake).await["data"], "////");
}

#[tokio::test]
async fn a_gone_daemon_answers_internal_and_the_link_ends_the_service() {
    let backend = Arc::new(Echo::default());
    let (mut fake, serving) = served(&backend).await;
    drop(backend);
    fake.send(request(1, "overview", "{}"));
    assert_eq!(responded(&mut fake).await["error"], "internal");
    fake.disconnect();
    tokio::time::timeout(Duration::from_secs(3), serving)
        .await
        .expect("the service ends with the link")
        .unwrap();
}

#[tokio::test]
async fn notifications_are_batched() {
    let sent: Arc<Mutex<Vec<Vec<&'static str>>>> = Arc::default();
    let n = {
        let sent = sent.clone();
        UiNotifier::start_with(NOTIFY_BATCH, move |t| sent.lock().unwrap().push(t))
    };
    for topic in [
        Topic::Sessions,
        Topic::Recordings,
        Topic::Sessions,
        Topic::Confirmations,
        Topic::Recordings,
    ] {
        n.notify(topic);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(NOTIFY_BATCH + Duration::from_millis(100)).await;
    assert_eq!(
        *sent.lock().unwrap(),
        vec![vec!["sessions", "confirmations", "recordings"]]
    );
    // A later change is a batch of its own.
    n.notify(Topic::Settings);
    tokio::time::sleep(NOTIFY_BATCH + Duration::from_millis(100)).await;
    assert_eq!(sent.lock().unwrap().len(), 2);
    assert_eq!(sent.lock().unwrap()[1], vec!["settings"]);
}

#[tokio::test]
async fn the_notifier_sends_ui_notify_on_the_control_connection() {
    let (link, mut fake) = FakeBrowser::start();
    let conn = CdpConn::over(&link).await.unwrap();
    let n = UiNotifier::start(conn);
    n.notify(Topic::Settings);
    n.notify(Topic::Sessions);
    let m = fake.next().await;
    assert_eq!(m["method"], UI_NOTIFY);
    assert_eq!(m["sessionId"], "B1");
    assert_eq!(m["params"], json!({ "topics": ["sessions", "settings"] }));
}

#[test]
fn frame_names_are_checked() {
    let tmp = tempfile::tempdir().unwrap();
    let paths = paths_in(tmp.path());
    let dir = plant(
        &paths,
        "r_aaaaaaaa",
        &[command(1, 1, "get", true, None)],
        &[frame(1, 1), frame(2, 2)],
    );
    let good = format!("{T1}/000001.jpg");
    assert_eq!(
        read_frame(&paths, "r_aaaaaaaa", &good).unwrap(),
        b"jpeg r_aaaaaaaa 000001.jpg"
    );
    // A link in place of a frame, a target directory that is a link.
    std::os::unix::fs::symlink(
        dir.join("manifest.json"),
        dir.join("screen").join(T1).join("000003.jpg"),
    )
    .unwrap();
    std::os::unix::fs::symlink(dir.join("screen").join(T1), dir.join("screen").join(T2)).unwrap();
    for bad in [
        "../x".to_string(),
        format!("{T1}/1.png"),
        format!("{T1}/000001.png"),
        format!("{T1}/../manifest.json"),
        format!("{T1}/000003.jpg"),
        format!("{T2}/000001.jpg"),
        format!("{T1}/000009.jpg"),
        format!("{}/000001.jpg", T1.to_ascii_lowercase()),
        "manifest.json".to_string(),
        String::new(),
    ] {
        let e = read_frame(&paths, "r_aaaaaaaa", &bad).unwrap_err();
        assert_eq!(e.code, "not_found", "{bad}");
    }
    for bad_id in ["../r_aaaaaaaa", "r_zzzzzzzz", "", "r_aaaaaaaa/.."] {
        assert_eq!(
            read_frame(&paths, bad_id, &good).unwrap_err().code,
            "not_found",
            "{bad_id}"
        );
    }
    // Over the limit.
    std::fs::write(
        dir.join("screen").join(T1).join("000002.jpg"),
        vec![0u8; MAX_FRAME_BYTES + 1],
    )
    .unwrap();
    let e = read_frame(&paths, "r_aaaaaaaa", &format!("{T1}/000002.jpg")).unwrap_err();
    assert_eq!(e.code, "too_large");
}

#[tokio::test(start_paused = true)]
async fn respond_from_the_page_is_logged_by_ui() {
    let broker = ConfirmBroker::new(CONFIRM_TIMEOUT);
    let _api = broker.subscribe().unwrap();
    let asking = {
        let b = broker.clone();
        tokio::spawn(async move {
            b.ask(ConfirmAsk {
                session_id: SessionId("s_abcdefgh".into()),
                session_name: "demo".into(),
                profile: "default".into(),
                class: ActionClass::Upload,
                details: Vec::new(),
                offer_allow_for_session: false,
                place: None,
            })
            .await
        })
    };
    let confirm_id = loop {
        tokio::task::yield_now().await;
        if let Some(r) = broker.pending().pop() {
            break r.confirm_id;
        }
    };
    // Not offered: refused, the confirmation still waits.
    let e = respond(
        &broker,
        json!({ "confirmId": confirm_id, "answer": "allowForSession" }),
    )
    .unwrap_err();
    assert_eq!(e.code, "bad_params");
    assert_eq!(
        respond(
            &broker,
            json!({ "confirmId": confirm_id, "answer": "approve", "x": 1 })
        )
        .unwrap_err()
        .code,
        "bad_params"
    );
    respond(
        &broker,
        json!({ "confirmId": confirm_id, "answer": "approve" }),
    )
    .unwrap();
    let d = asking.await.unwrap();
    assert_eq!(d.outcome, ConfirmOutcome::Approved);
    assert_eq!(d.by, Some(ConfirmBy::Ui));
    // The log keeps who answered (`daemon::confirm_log`).
    let log = serde_json::to_value(crate::daemon::confirm_log(&d)).unwrap();
    assert_eq!(log["by"], "ui");
    // Answered already: a second answer finds nothing.
    let e = respond(
        &broker,
        json!({ "confirmId": confirm_id, "answer": "deny" }),
    )
    .unwrap_err();
    assert_eq!(e.code, "not_found");
}

fn summary(id: &str, failed: u64, keep: bool) -> pegboard_protocol::RecordingSummary {
    pegboard_protocol::RecordingSummary {
        recording_id: id.into(),
        session_id: "s_abcdefgh".into(),
        session_name: "n".into(),
        profile: "PegboardAgent".into(),
        started_at: id.into(),
        ended_at: None,
        running: false,
        keep,
        screen: "recorded".into(),
        screen_bytes: 0,
        total_bytes: 10,
        commands: 1,
        failed,
        denied: 0,
        human: 0,
    }
}

#[test]
fn recordings_are_listed_newest_first_by_page_and_filter() {
    let list = || pegboard_protocol::RecordingList {
        recordings: (0..5)
            .map(|n| summary(&format!("r_{n}"), n % 2, n == 4))
            .collect(),
        total_bytes: 50,
        kept_bytes: 10,
    };
    let page = |v: Value| recordings_page(list(), &serde_json::from_value(v).unwrap());
    let ids = |v: &Value| -> Vec<String> {
        v["recordings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["recordingId"].as_str().unwrap().to_string())
            .collect()
    };
    let first = page(json!({ "limit": 2 })).unwrap();
    assert_eq!(ids(&first), ["r_4", "r_3"]);
    assert_eq!(first["next"], "2");
    assert_eq!(first["total"], 5);
    let last = page(json!({ "limit": 2, "cursor": "4" })).unwrap();
    assert_eq!(ids(&last), ["r_0"]);
    assert_eq!(last["next"], Value::Null);
    assert_eq!(
        ids(&page(json!({ "filter": "failed" })).unwrap()),
        ["r_3", "r_1"]
    );
    assert_eq!(ids(&page(json!({ "filter": "kept" })).unwrap()), ["r_4"]);
    assert_eq!(
        ids(&page(json!({ "cursor": "99" })).unwrap()),
        Vec::<String>::new()
    );
    for bad in [
        json!({ "limit": 0 }),
        json!({ "limit": 101 }),
        json!({ "cursor": "x" }),
    ] {
        assert_eq!(page(bad).unwrap_err().code, "bad_params");
    }
    assert!(serde_json::from_value::<ListParams>(json!({ "filter": "everything" })).is_err());
    assert!(serde_json::from_value::<ListParams>(json!({ "sort": "old" })).is_err());
}

/// The list gives names as the confirmation dialog shows them: no direction or control
/// character reaches the page (3-3 review).
#[test]
fn recording_names_are_escaped_for_the_page() {
    let mut r = summary("r_0", 0, false);
    r.session_name = "a\u{202e}b\u{200b}c\nd".into();
    r.profile = "P\u{2066}".into();
    let list = pegboard_protocol::RecordingList {
        recordings: vec![r],
        total_bytes: 0,
        kept_bytes: 0,
    };
    let v = recordings_page(list, &serde_json::from_value(json!({})).unwrap()).unwrap();
    assert_eq!(
        v["recordings"][0]["sessionName"],
        "a\\u{202e}b\\u{200b}c\\u{a}d"
    );
    assert_eq!(v["recordings"][0]["profile"], "P\\u{2066}");
}

/// A confirmation card names the profile as the dialog does: its directory (3-3 manual
/// check 7, second round: the card said "default", the dialog "PegboardAgent").
#[test]
fn cards_name_the_profile_as_the_dialog_does() {
    assert_eq!(shown_profile("default"), "PegboardAgent");
    assert_eq!(shown_profile("work"), "PegboardAgent-work");
    // Not a profile name: as it is, escaped.
    assert_eq!(shown_profile("P\u{2066}"), "P\\u{2066}");
    let card = |profile: &str| pegboard_protocol::ConfirmRequired {
        confirm_id: "0".repeat(32),
        session_id: SessionId("s_aaaaaaaa".into()),
        session_name: "n".into(),
        profile: profile.into(),
        class: ActionClass::State,
        details: Vec::new(),
        offer_allow_for_session: false,
        expires_at: "2026-12-07T00:00:00Z".into(),
    };
    let shown = pending_as_shown(vec![card("default"), card("work")]);
    let names: Vec<&str> = shown.iter().map(|c| c.profile.as_str()).collect();
    assert_eq!(names, ["PegboardAgent", "PegboardAgent-work"]);
}

/// The page's session cards get what the agent did last; the socket's sessions do not.
#[test]
fn a_session_card_says_what_was_written_last() {
    use crate::actionlog::{logged_args, ActionEntry, WrittenCommand};
    let session = |id: &str| pegboard_protocol::SessionInfo {
        id: SessionId(id.into()),
        name: "가격\n조사".into(),
        profile: "default".into(),
        tab_group_id: 1,
        targets: Vec::new(),
        state: pegboard_protocol::SessionState::Active,
        recording_id: "r_aaaaaaaa".into(),
        created_at: "2026-12-22T00:00:00Z".into(),
        last_activity_at: "2026-12-22T00:00:00Z".into(),
        token: None,
        policy: Default::default(),
        allowed_for_session: Vec::new(),
        origin: None,
    };
    let argv: Vec<String> = ["fill", "#pw", "hunter2"].map(String::from).to_vec();
    let written = WrittenCommand {
        entry: ActionEntry {
            seq: 3,
            ts: "2026-12-22T01:00:00Z".into(),
            command: "fill".into(),
            args: logged_args(&argv, true),
            ..ActionEntry::default()
        },
        page: Some("https://a.test/login".into()),
    };
    let shown = sessions_as_shown(vec![session("s_aaaaaaaa"), session("s_bbbbbbbb")], |id| {
        (id.0 == "s_aaaaaaaa").then(|| written.clone())
    })
    .unwrap();
    assert_eq!(shown[0]["name"], "가격\\u{a}조사");
    assert_eq!(shown[0]["profile"], "PegboardAgent");
    assert_eq!(
        shown[0]["last"],
        json!({
            "seq": 3, "ts": "2026-12-22T01:00:00Z", "command": "fill #pw [redacted]",
            "url": "https://a.test/login",
        })
    );
    // No command yet: nothing is said of one.
    assert_eq!(shown[1].get("last"), None);
    assert!(!json!(shown).to_string().contains("hunter2"));
    let listed = serde_json::to_value(session("s_aaaaaaaa")).unwrap();
    assert_eq!(listed.get("last"), None);
}
