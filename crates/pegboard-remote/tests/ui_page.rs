//! The account role as the Pegboard page's backend (phase 5 task 8): the page's methods on a
//! loopback server, a real relay and its fake daemon; the browser's dialog is a fake.

mod common;

use async_trait::async_trait;
use common::Rig;
use pegboard_core::confirm::ConfirmAsk;
use pegboard_core::ui::remote::{PersonAsker, Question, RemotePage};
use pegboard_core::ui::{Topic, UiAnswer, UiError};
use pegboard_protocol::{ActionClass, ConfirmAnswer, ConfirmBy, ConfirmOutcome, SessionId};
use pegboard_remote::account;
use pegboard_remote::agent::{AccountAgent, AgentOpts};
use pegboard_remote::keystore::FileStore;
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::log::Level;
use pegboard_tunnel::Kind;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// Shows nothing; answers each account question with `answer` (none: no answer).
#[derive(Default)]
struct Dialog {
    shown: Mutex<Vec<Question>>,
    answer: Mutex<Option<ConfirmAnswer>>,
    page: Mutex<Option<Weak<RemotePage>>>,
}

#[async_trait]
impl PersonAsker for Dialog {
    async fn show(&self, q: &Question) -> Result<(), UiError> {
        self.shown.lock().unwrap().push(q.clone());
        if let (Question::Account { confirm_id, .. }, Some(a)) = (q, *self.answer.lock().unwrap()) {
            let page = self.page.lock().unwrap().clone().unwrap();
            let id = confirm_id.clone();
            tokio::spawn(async move {
                if let Some(p) = page.upgrade() {
                    p.on_person_answer(&id, a);
                }
            });
        }
        Ok(())
    }
    async fn cancel(&self, _confirm_id: &str) {}
}

fn page_of(m: &common::Member) -> (Arc<RemotePage>, Arc<Dialog>) {
    page_timed(m, pegboard_core::ui::live::LiveTimings::default())
}

/// `page_of` with other live screen timings.
fn page_timed(
    m: &common::Member,
    live: pegboard_core::ui::live::LiveTimings,
) -> (Arc<RemotePage>, Arc<Dialog>) {
    page_with(m, live, |_| {})
}

/// `page_of` whose topics told to the open pages are kept.
fn page_told(m: &common::Member) -> (Arc<RemotePage>, Arc<Mutex<Vec<Topic>>>) {
    let told = Arc::new(Mutex::new(Vec::new()));
    let t = told.clone();
    let (page, _) = page_with(
        m,
        pegboard_core::ui::live::LiveTimings::default(),
        move |topic| t.lock().unwrap().push(topic),
    );
    (page, told)
}

fn page_with(
    m: &common::Member,
    live: pegboard_core::ui::live::LiveTimings,
    notify: impl Fn(Topic) + Send + Sync + 'static,
) -> (Arc<RemotePage>, Arc<Dialog>) {
    let agent = AccountAgent::start_with(
        m.home(),
        Box::new(FileStore::new(m.dir.path().join("keys"))),
        AgentOpts {
            period: Duration::from_millis(100),
            backoff_min: Duration::from_millis(100),
            backoff_max: Duration::from_millis(400),
        },
    )
    .expect("in an account");
    let dialog = Arc::new(Dialog::default());
    // The fake dialog answers at once: no wait before an answer counts.
    let page = Arc::new(
        RemotePage::with_timings(
            Some(dialog.clone() as Arc<dyn PersonAsker>),
            notify,
            Duration::from_secs(2),
            Duration::ZERO,
        )
        .with_live_timings(live),
    );
    *dialog.page.lock().unwrap() = Some(Arc::downgrade(&page));
    page.set_backend(Arc::new(agent));
    (page, dialog)
}

fn json_of(r: Result<UiAnswer, UiError>) -> Value {
    match r {
        Ok(UiAnswer::Json(v)) => v,
        other => panic!("{other:?}"),
    }
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{what} did not happen");
}

#[tokio::test]
async fn the_page_grants_on_the_real_log_only_after_the_dialog() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    let phone = b.state(Kind::Device).unwrap().me.to_string();
    let relay = rig.relay_id.to_string();
    let (page, dialog) = page_of(&rig.a);
    let v = json_of(page.call("account.members", json!({})).await);
    assert_eq!(v["manages"], json!([relay]));
    let names: Vec<&str> = v["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"office-mac") && names.contains(&"phone"),
        "{v}"
    );
    let v = json_of(page.call("remote.browsers", json!({})).await);
    assert_eq!(v["browsers"][0]["browser"], relay.as_str());
    assert_eq!(v["browsers"][0]["online"], true);
    let grant = json!({ "relay": relay, "device": phone, "levels": ["screen.view"] });
    let levels = || async {
        rig.verified_entries(&rig.a)
            .await
            .0
            .levels(&rig.relay_id, &b.state(Kind::Device).unwrap().me)
    };
    // No: nothing in the log.
    *dialog.answer.lock().unwrap() = Some(ConfirmAnswer::Deny);
    let e = page.call("account.grant", grant.clone()).await.unwrap_err();
    assert_eq!(e.code, "denied");
    assert!(!levels().await.contains(&Level::ScreenView));
    // Yes: signed and logged.
    *dialog.answer.lock().unwrap() = Some(ConfirmAnswer::Approve);
    json_of(page.call("account.grant", grant).await);
    assert!(levels().await.contains(&Level::ScreenView));
    let asked = dialog.shown.lock().unwrap()[1].request_params();
    assert_eq!(asked["kind"], "account");
    assert_eq!(
        asked["summary"],
        "「phone」에 「office-mac」의 화면 보기 권한을 추가합니다"
    );
    // phone holds no manage: its page refuses, and nothing is asked.
    let (phone_page, phone_dialog) = page_of(&b);
    let mine = rig.a.state(Kind::Device).unwrap().me.to_string();
    let e = phone_page
        .call(
            "account.grant",
            json!({ "relay": relay, "device": mine, "levels": ["screen.input"] }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed");
    assert!(phone_dialog.shown.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_remote_confirmation_is_answered_from_the_page_dialog() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "phone",
        vec![Level::Confirm],
        true,
    )
    .await
    .unwrap();
    // A remote session of phone's.
    let mut st = b.state(Kind::Device).unwrap();
    let api = account::api_for(&b.home(), &b.store, &st).unwrap();
    let (mut c, _) = pegboard_remote::client::open_after_sync(
        &b.home(),
        &api,
        &mut st,
        &rig.relay_id,
        Channel::Core,
    )
    .await
    .unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x<b>", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    c.close().await;
    let sid = info["id"].as_str().unwrap().to_owned();
    let (page, dialog) = page_of(&b);
    let mut connected = false;
    for _ in 0..100 {
        let v = json_of(page.call("remote.browsers", json!({})).await);
        if v["browsers"][0]["confirm"] == "connected" {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(connected, "the confirm stream");
    let broker = rig.fake.confirm.clone();
    let asked = tokio::spawn(async move {
        broker
            .ask(ConfirmAsk {
                session_id: SessionId(sid),
                session_name: "x<b>".into(),
                profile: "default".into(),
                class: ActionClass::Upload,
                details: Vec::new(),
                offer_allow_for_session: false,
                place: None,
            })
            .await
    });
    until("the dialog", || !dialog.shown.lock().unwrap().is_empty()).await;
    let q = dialog.shown.lock().unwrap()[0].request_params();
    assert_eq!(q["remote"]["relayName"], "office-mac");
    assert_eq!(q["sessionName"], "x<b>");
    assert_eq!(q["profileDirectory"], "PegboardAgent");
    assert_eq!(page.pending_cards().len(), 1);
    assert!(page.on_person_answer(q["confirmId"].as_str().unwrap(), ConfirmAnswer::Deny));
    let d = tokio::time::timeout(Duration::from_secs(10), asked)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(d.outcome, ConfirmOutcome::Denied);
    assert_eq!(
        d.by,
        Some(ConfirmBy::Remote(
            b.state(Kind::Device).unwrap().me.to_string()
        ))
    );
    until("the card gone", || page.pending_cards().is_empty()).await;
}

// ---- the live remote screen (task 10b) ----

/// What a person typed on the remote screen: it must be in no file of either side.
const TYPED: &str = "Zq7#k9Lp";

/// A remote session `m` makes through the relay; its id.
async fn session_by(rig: &Rig, m: &common::Member) -> String {
    let mut st = m.state(Kind::Device).unwrap();
    let api = account::api_for(&m.home(), &m.store, &st).unwrap();
    let (mut c, _) = pegboard_remote::client::open_after_sync(
        &m.home(),
        &api,
        &mut st,
        &rig.relay_id,
        Channel::Core,
    )
    .await
    .unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    c.close().await;
    info["id"].as_str().unwrap().to_owned()
}

/// `remote.screen.frame` of the page while the fake remote browser draws.
async fn frame_of(rig: &Rig, page: &RemotePage, stream: &str, n: u64) -> Result<Vec<u8>, UiError> {
    let asking = page.call("remote.screen.frame", json!({ "stream": stream, "n": n }));
    let drawing = async {
        loop {
            rig.fake
                .casts
                .push(&pegboard_testkit::fake::tiny_jpeg(1280, 800), 640.0, 400.0);
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    };
    tokio::select! {
        r = asking => r.map(|a| match a {
            UiAnswer::Bytes(b) => b,
            other => panic!("{other:?}"),
        }),
        () = drawing => unreachable!(),
    }
}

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

/// The whole path without a browser: the page's methods on the viewing device, its account
/// role's `screen` stream, a real relay, the remote daemon (fake browser). Frames come as
/// JPEG bytes against credit; control pauses the remote session's agent; input reaches the
/// remote tab; release and close hand it back; nothing of the screen or the typing is
/// written on the viewing device.
#[tokio::test]
async fn the_page_views_and_controls_a_remote_screen_through_the_relay() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "phone",
        vec![Level::ScreenView, Level::ScreenInput],
        true,
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let sid = session_by(&rig, &b).await;
    let relay = rig.relay_id.to_string();
    // A device without screen.view: refused here, nothing asked of the relay's daemon.
    let tablet = rig.device("tablet", true).await;
    let (tablet_page, _) = page_of(&tablet);
    let open = json!({ "browser": relay, "sessionId": sid });
    let e = tablet_page
        .call("remote.screen.open", open.clone())
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed", "{e:?}");
    assert!(!rig.fake.methods().iter().any(|m| m.starts_with("screen.")));
    let (page, _) = page_of(&b);
    // Another device's session is no session of phone's.
    let theirs = session_by(&rig, &rig.a).await;
    let e = page
        .call(
            "remote.screen.open",
            json!({ "browser": relay, "sessionId": theirs }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_found", "{e:?}");
    let stream = json_of(page.call("remote.screen.open", open.clone()).await)["stream"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = frame_of(&rig, &page, &stream, 1).await.unwrap();
    assert_eq!(first, pegboard_testkit::fake::tiny_jpeg(1280, 800));
    frame_of(&rig, &page, &stream, 2).await.unwrap();
    // Control: the remote session's agent is paused.
    let id = SessionId(sid.clone());
    assert_eq!(
        json_of(
            page.call("remote.screen.control", json!({ "stream": stream }))
                .await
        ),
        json!({ "on": true })
    );
    assert!(rig.fake.screen.control.is_on(&id));
    assert!(rig.fake.screen.control.check_agent(&id).is_err());
    // The page shows image 2.
    let input = |events: Value| json!({ "stream": stream, "n": 2, "events": events });
    let r = json_of(
        page.call(
            "remote.screen.input",
            input(json!([{ "type": "down", "x": 640, "y": 400 },
                         { "type": "up", "x": 640, "y": 400 }])),
        )
        .await,
    );
    assert_eq!(r["logged"], 1, "{r}");
    assert_eq!(
        rig.fake.casts.sent_of("Input.dispatchMouseEvent").len(),
        2,
        "pressed and released on the remote tab"
    );
    json_of(
        page.call(
            "remote.screen.input",
            input(
                json!([{ "type": "keydown", "key": "a", "code": "KeyA", "text": TYPED },
                         { "type": "keyup", "key": "a", "code": "KeyA" }]),
            ),
        )
        .await,
    );
    assert!(!rig.fake.casts.sent_of("Input.dispatchKeyEvent").is_empty());
    // Off: the agent goes on; input is refused here again.
    assert_eq!(
        json_of(page.call("remote.screen.release", json!({})).await),
        json!({ "on": false })
    );
    assert!(!rig.fake.screen.control.is_on(&id));
    let e = page
        .call(
            "remote.screen.input",
            input(json!([{ "type": "move", "x": 1, "y": 1 }])),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "control_off");
    // On again, then the view closes: the relay turns control off with the stream.
    json_of(
        page.call("remote.screen.control", json!({ "stream": stream }))
            .await,
    );
    assert!(rig.fake.screen.control.is_on(&id));
    json_of(
        page.call("remote.screen.close", json!({ "stream": stream }))
            .await,
    );
    until("control off with the stream", || {
        !rig.fake.screen.control.is_on(&id)
    })
    .await;
    // Two screens at most on this device.
    let s1 = json_of(page.call("remote.screen.open", open.clone()).await);
    let s2 = json_of(page.call("remote.screen.open", open.clone()).await);
    assert_ne!(s1["stream"], s2["stream"]);
    let e = page
        .call("remote.screen.open", open.clone())
        .await
        .unwrap_err();
    assert_eq!(e.code, "busy");
    assert_eq!(page.live_screens(), 2);
    // Nothing of the screen or the typing on the viewing device's disk (failure condition 4),
    // and the typing nowhere on the relay's or in its audit.
    let jpeg = pegboard_testkit::fake::tiny_jpeg(1280, 800);
    assert!(files_holding(b.dir.path(), &jpeg).is_empty());
    for dir in [b.dir.path(), rig.relay.dir.path(), rig.a.dir.path()] {
        let found = files_holding(dir, TYPED.as_bytes());
        assert!(found.is_empty(), "{found:?}");
    }
    assert!(!rig.audit().contains(TYPED));
}

/// A still remote page sends no new frames, so the viewing side would send the relay nothing
/// while the view is open; the relay closes a silent `screen` stream (its idle limit). The
/// page's side sends an empty credit when nothing else went for a while: the stream stays
/// open as long as the view asks for images (design 3a-99).
#[tokio::test]
async fn a_still_remote_page_keeps_its_screen_open() {
    let rig = Rig::with(
        pegboard_remote::relay::run::Opts {
            check_binary: None,
            stream_idle: Duration::from_millis(1500),
            ..pegboard_remote::relay::run::Opts::default()
        },
        None,
    )
    .await;
    let b = rig.device("phone", true).await;
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "phone",
        vec![Level::ScreenView],
        true,
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let sid = session_by(&rig, &b).await;
    let (page, _) = page_timed(
        &b,
        pegboard_core::ui::live::LiveTimings {
            wait: Duration::from_millis(200),
            idle: Duration::from_secs(30),
            keep_alive: Duration::from_millis(400),
        },
    );
    let open = json!({ "browser": rig.relay_id.to_string(), "sessionId": sid });
    let stream = json_of(page.call("remote.screen.open", open).await)["stream"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = frame_of(&rig, &page, &stream, 1).await.unwrap();
    // Twice the relay's idle limit on a page that does not change.
    let started = std::time::Instant::now();
    let mut n = 1;
    while started.elapsed() < Duration::from_millis(3200) {
        n += 1;
        let got = page
            .call("remote.screen.frame", json!({ "stream": stream, "n": n }))
            .await;
        match got {
            Ok(UiAnswer::Bytes(b)) => assert_eq!(b, first),
            other => panic!("image {n} after {:?}: {other:?}", started.elapsed()),
        }
    }
    assert_eq!(page.live_screens(), 1);
}

/// The page's `remote.screen.state` of `stream`, once the pages were told a screen changed
/// and it says `want` (within `limit`); how long that took.
async fn state_becomes(
    page: &RemotePage,
    told: &Mutex<Vec<Topic>>,
    stream: &str,
    want: Value,
    limit: Duration,
) -> Duration {
    let started = std::time::Instant::now();
    loop {
        let heard = told.lock().unwrap().contains(&Topic::Screens);
        if heard {
            let got = json_of(
                page.call("remote.screen.state", json!({ "stream": stream }))
                    .await,
            );
            if got == want {
                return started.elapsed();
            }
        }
        assert!(
            started.elapsed() < limit,
            "the page did not learn {want} in {limit:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Control a person turned on from the page ends on the far side, and the page learns it in
/// seconds (design 3a-100; manual check 8a): turned off on the remote daemon (as a process
/// of that machine can, 3a-81), and this device losing `screen.input` (the relay turns it
/// off; the page then shows view only and control cannot come back). The agent goes on in
/// both cases.
#[tokio::test]
async fn control_that_ends_on_the_far_side_reaches_the_page() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "phone",
        vec![Level::ScreenView, Level::ScreenInput],
        true,
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let sid = session_by(&rig, &b).await;
    let id = SessionId(sid.clone());
    let (page, told) = page_told(&b);
    let open = json!({ "browser": rig.relay_id.to_string(), "sessionId": sid });
    let stream = json_of(page.call("remote.screen.open", open).await)["stream"]
        .as_str()
        .unwrap()
        .to_owned();
    frame_of(&rig, &page, &stream, 1).await.unwrap();
    let on = |page: Arc<RemotePage>, stream: String| async move {
        json_of(
            page.call("remote.screen.control", json!({ "stream": stream }))
                .await,
        )
    };
    on(page.clone(), stream.clone()).await;
    assert!(rig.fake.screen.control.check_agent(&id).is_err());
    assert_eq!(
        json_of(
            page.call("remote.screen.state", json!({ "stream": stream }))
                .await
        ),
        json!({ "control": true, "mayInput": true })
    );
    // Off on the remote daemon's socket.
    let offs = || {
        rig.fake
            .seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, p)| m == "screen.control" && p["on"] == false)
            .count()
    };
    let offs_before = offs();
    told.lock().unwrap().clear();
    rig.fake.screen.set_control(&id, false).await.unwrap();
    // At most two of the relay's 2 s asks: one asked before control went on does not count.
    let took = state_becomes(
        &page,
        &told,
        &stream,
        json!({ "control": false, "mayInput": true }),
        Duration::from_secs(8),
    )
    .await;
    eprintln!("off on the remote daemon reached the page in {took:?}");
    assert!(rig.fake.screen.control.check_agent(&id).is_ok());
    assert!(rig.audit().contains(r#""why":"daemon""#));
    // The viewing side's own off (it makes both sides agree, 3a-100) reached the remote
    // before control goes on again: it cannot end what comes next.
    until("the viewing side's off at the remote", || {
        offs() > offs_before
    })
    .await;
    // On again from the page; then this device loses screen.input.
    on(page.clone(), stream.clone()).await;
    assert!(rig.fake.screen.control.check_agent(&id).is_err());
    told.lock().unwrap().clear();
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "phone",
        vec![Level::ScreenInput],
        false,
    )
    .await
    .unwrap();
    let took = state_becomes(
        &page,
        &told,
        &stream,
        json!({ "control": false, "mayInput": false }),
        Duration::from_secs(10),
    )
    .await;
    eprintln!("losing screen.input reached the page in {took:?}");
    until("the agent goes on", || {
        rig.fake.screen.control.check_agent(&id).is_ok()
    })
    .await;
    let e = page
        .call("remote.screen.control", json!({ "stream": stream }))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed", "{e:?}");
    // The view goes on.
    frame_of(&rig, &page, &stream, 2).await.unwrap();
    assert!(!rig.fake.screen.control.is_on(&id));
}
