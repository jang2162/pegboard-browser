//! The live remote screen on the daemon (phase 5 S12, S14-S16): `screen.next`, `screen.input`
//! and `screen.control`, a person's control that pauses the agent, and what the action log
//! keeps of a person's input. No browser: the screencast is a fake on the daemon's side,
//! and the session proxy runs against a stub browser connection.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::bail;
use async_trait::async_trait;
use pegboard_core::actionlog::{read, ActionLog, HumanInput, HumanInputKind, Manifest};
use pegboard_core::bridge::{GroupId, TabBridge};
use pegboard_core::cdp::CdpConn;
use pegboard_core::paths::paths_in;
use pegboard_core::proxy::server::{ProxyServer, Upstream, UpstreamConn};
use pegboard_core::screen::{
    screen_method, write_inputs, CastOpener, Caster, HumanControl, Opened, RawFrame, Screen,
    ScreenSessions, MAX_NUDGES,
};
use pegboard_protocol::{codes, RpcError, SessionId};
use serde_json::{json, Value};
use tokio::sync::mpsc;

const T1: &str = "0123456789ABCDEF0123456789ABCDEF";
const SID: &str = "s_aaaaaaaa";
const DEVICE: &str = "d_abcdefghijk23456";

fn sid() -> SessionId {
    SessionId(SID.into())
}

/// A JPEG header of `w`×`h`: enough for the screen's checks.
fn jpeg(w: u16, h: u16) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
    b.extend(h.to_be_bytes());
    b.extend(w.to_be_bytes());
    b.extend([0x03, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    b.extend([0xFF, 0xD9]);
    b
}

// ---- a screencast the test feeds ----

#[derive(Default)]
struct Casts {
    open: Mutex<Vec<mpsc::UnboundedSender<RawFrame>>>,
    sent: Arc<Mutex<Vec<(String, Value)>>>,
    n: AtomicU64,
}

struct FakeCaster(Arc<Mutex<Vec<(String, Value)>>>);

#[async_trait]
impl Caster for FakeCaster {
    async fn send(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.0.lock().unwrap().push((method.into(), params));
        Ok(json!({}))
    }
}

#[async_trait]
impl CastOpener for Casts {
    async fn open(&self, _target: &str) -> Result<Opened, RpcError> {
        let (tx, frames) = mpsc::unbounded_channel();
        self.open.lock().unwrap().push(tx);
        Ok(Opened {
            caster: Arc::new(FakeCaster(self.sent.clone())),
            frames,
        })
    }
}

impl Casts {
    /// A 1280×800 frame of a 640×400 page.
    fn push(&self) -> usize {
        let n = self.n.fetch_add(1, Ordering::SeqCst);
        let mut open = self.open.lock().unwrap();
        open.retain(|tx| {
            tx.send(RawFrame {
                data: data_encoding::BASE64.encode(&jpeg(1280, 800)),
                ack: json!(n),
                device_width: 640.0,
                device_height: 400.0,
                offset_top: 0.0,
            })
            .is_ok()
        });
        open.len()
    }

    fn sent_of(&self, method: &str) -> Vec<Value> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == method)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

/// One open session (`SID`, its tabs `T1` at first) and what the screen logged for it.
struct Sessions {
    tabs: Mutex<Vec<String>>,
    logged: Mutex<Vec<HumanInput>>,
}

impl Default for Sessions {
    fn default() -> Self {
        Sessions {
            tabs: Mutex::new(vec![T1.into()]),
            logged: Mutex::new(Vec::new()),
        }
    }
}

impl ScreenSessions for Sessions {
    fn targets(&self, id: &SessionId) -> Result<Vec<String>, RpcError> {
        if id.0 == SID {
            Ok(self.tabs.lock().unwrap().clone())
        } else {
            Err(RpcError {
                code: codes::SESSION_NOT_FOUND.into(),
                message: format!("no session {}", id.0),
                data: None,
            })
        }
    }
    fn log_input(&self, _id: &SessionId, _target: &str, inputs: Vec<HumanInput>) {
        self.logged.lock().unwrap().extend(inputs);
    }
}

struct Rig {
    screen: Screen,
    casts: Arc<Casts>,
    sessions: Sessions,
}

impl Rig {
    fn new(control: Arc<HumanControl>) -> Rig {
        let casts = Arc::new(Casts::default());
        Rig {
            screen: Screen::new(control, casts.clone()),
            casts,
            sessions: Sessions::default(),
        }
    }

    async fn call(&self, method: &str, p: Value) -> Result<Value, RpcError> {
        screen_method(&self.screen, &self.sessions, method, &p)
            .await
            .expect("a screen method")
    }

    /// The screen of `SID` shows a frame (the screencast started, one frame came).
    async fn shown(&self) -> Value {
        let asking = self.call(
            "screen.next",
            json!({ "sessionId": SID, "after": 0, "maxWaitMs": 2000 }),
        );
        let feeding = async {
            for _ in 0..100 {
                if self.casts.push() > 0 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("no screencast started");
        };
        let (v, ()) = tokio::join!(asking, feeding);
        let v = v.unwrap();
        assert!(v["jpeg"].is_string(), "{v}");
        v
    }
}

// ---- the session proxy against a stub browser ----

/// A browser connection that answers every request with an empty result and keeps what
/// it was sent.
struct Stub {
    seen: Arc<Mutex<Vec<String>>>,
}

struct StubConn {
    seen: Arc<Mutex<Vec<String>>>,
    replies: mpsc::UnboundedSender<String>,
    rx: mpsc::UnboundedReceiver<String>,
}

#[async_trait]
impl Upstream for Stub {
    async fn open(&self) -> anyhow::Result<Box<dyn UpstreamConn>> {
        let (replies, rx) = mpsc::unbounded_channel();
        Ok(Box::new(StubConn {
            seen: self.seen.clone(),
            replies,
            rx,
        }))
    }
}

#[async_trait]
impl UpstreamConn for StubConn {
    async fn send(&mut self, text: String) -> anyhow::Result<()> {
        let v: Value = serde_json::from_str(&text)?;
        self.seen
            .lock()
            .unwrap()
            .push(v["method"].as_str().unwrap_or_default().to_string());
        let mut r = json!({ "id": v["id"], "result": {} });
        if let Some(s) = v.get("sessionId") {
            r["sessionId"] = s.clone();
        }
        let _ = self.replies.send(r.to_string());
        Ok(())
    }
    async fn recv(&mut self) -> Option<String> {
        self.rx.recv().await
    }
}

struct NoTabs;

#[async_trait]
impl TabBridge for NoTabs {
    async fn create_group(&self, _: &str, _: &str) -> anyhow::Result<(GroupId, String)> {
        bail!("no tabs here")
    }
    async fn create_tab(
        &self,
        _: &GroupId,
        _: &str,
        _: &str,
        _: &str,
    ) -> anyhow::Result<(String, Option<GroupId>)> {
        bail!("no tabs here")
    }
    async fn add_to_group(&self, _: &GroupId, _: &str) -> anyhow::Result<()> {
        bail!("no tabs here")
    }
    async fn members(&self, _: &GroupId) -> anyhow::Result<Vec<String>> {
        Ok(Vec::new())
    }
    async fn close_targets(&self, _: &[String]) -> anyhow::Result<()> {
        Ok(())
    }
    async fn ungroup_targets(&self, _: &[String]) -> anyhow::Result<()> {
        Ok(())
    }
    async fn ungroup(&self, _: &GroupId) -> anyhow::Result<()> {
        Ok(())
    }
    async fn follow_activity(self: Arc<Self>, _: pegboard_core::bridge::ActivityFn) {}
}

/// The proxy with the session `SID` registered, an agent's client connected to it, and what
/// the stub browser was sent.
async fn proxy(control: Arc<HumanControl>) -> (ProxyServer, CdpConn, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let proxy = ProxyServer::start(Arc::new(Stub { seen: seen.clone() }))
        .await
        .unwrap();
    proxy.set_human_control(control);
    let ep = proxy.register(
        &sid(),
        "ctx1",
        GroupId(1),
        Arc::new(NoTabs),
        vec![T1.into()],
    );
    let auth = format!("Bearer {}", ep.token);
    let agent = CdpConn::connect_with_headers(&ep.url, &[("Authorization", &auth)])
        .await
        .unwrap();
    (proxy, agent, seen)
}

fn count(seen: &Mutex<Vec<String>>, method: &str) -> usize {
    seen.lock().unwrap().iter().filter(|m| *m == method).count()
}

/// While a person controls the session's tab, the agent's requests on its endpoint are
/// refused with `human_control` (and `command.exec` gets the same code from the daemon);
/// off, or when the viewer's lease runs out, they go through again at once.
#[tokio::test(flavor = "multi_thread")]
async fn agent_commands_get_human_control_while_input_is_on() {
    let control = Arc::new(HumanControl::with_lease(Duration::from_millis(600)));
    let (_proxy, agent, seen) = proxy(control.clone()).await;
    let rig = Rig::new(control.clone());
    agent
        .send("Browser.getVersion", json!({}), None)
        .await
        .expect("before control the agent's request goes through");
    assert_eq!(count(&seen, "Browser.getVersion"), 1);

    // Control needs the screen to be open.
    let e = rig
        .call("screen.control", json!({ "sessionId": SID, "on": true }))
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    rig.shown().await;
    rig.call("screen.control", json!({ "sessionId": SID, "on": true }))
        .await
        .unwrap();
    assert!(control.is_on(&sid()));
    for m in [
        "Browser.getVersion",
        "Runtime.evaluate",
        "Input.dispatchMouseEvent",
    ] {
        let e = agent.send(m, json!({}), None).await.unwrap_err();
        assert!(format!("{e:#}").contains("human_control"), "{m}: {e:#}");
    }
    assert_eq!(
        count(&seen, "Browser.getVersion"),
        1,
        "nothing reached the browser"
    );
    assert_eq!(count(&seen, "Input.dispatchMouseEvent"), 0);
    // A new tab waiting for its debugger may still start.
    let r = agent
        .send("Runtime.runIfWaitingForDebugger", json!({}), None)
        .await;
    if let Err(e) = r {
        assert!(!format!("{e:#}").contains("human_control"), "{e:#}");
    }
    // The gate `command.exec` asks (`Daemon::exec`, before and after its turn).
    assert_eq!(
        control.check_agent(&sid()).unwrap_err().code,
        codes::HUMAN_CONTROL
    );
    // Another session is not paused.
    assert!(!control.is_on(&SessionId("s_bbbbbbbb".into())));

    // Off: at once.
    let off = rig
        .call("screen.control", json!({ "sessionId": SID, "on": false }))
        .await
        .unwrap();
    assert_eq!(off["was"], true);
    assert!(control.check_agent(&sid()).is_ok());
    agent
        .send("Browser.getVersion", json!({}), None)
        .await
        .expect("after control the agent goes on");
    assert_eq!(count(&seen, "Browser.getVersion"), 2);

    // On again, and the viewer goes away (no more `screen.next`): the lease ends by itself.
    rig.call("screen.control", json!({ "sessionId": SID, "on": true }))
        .await
        .unwrap();
    assert!(agent
        .send("Browser.getVersion", json!({}), None)
        .await
        .is_err());
    // A viewer that keeps asking keeps it on.
    for _ in 0..3 {
        rig.call(
            "screen.next",
            json!({ "sessionId": SID, "after": 1_000_000, "maxWaitMs": 300 }),
        )
        .await
        .unwrap();
    }
    assert!(control.is_on(&sid()), "renewed by the viewer's asking");
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(!control.is_on(&sid()));
    agent
        .send("Browser.getVersion", json!({}), None)
        .await
        .expect("the lease ended with the viewer");
    // A session that ends takes its control along.
    rig.call("screen.control", json!({ "sessionId": SID, "on": true }))
        .await
        .unwrap();
    rig.screen.end_session(&sid()).await;
    assert!(!control.is_on(&sid()));
}

/// The agent still cannot start, stop or acknowledge a screencast through its endpoint,
/// also while the daemon's own screencast of the tab runs; the daemon's runs on its own
/// connection with the design's settings, after bringing the tab to the front.
#[tokio::test(flavor = "multi_thread")]
async fn agent_still_cannot_screencast() {
    let control = Arc::new(HumanControl::default());
    let (_proxy, agent, seen) = proxy(control.clone()).await;
    let rig = Rig::new(control);
    rig.shown().await;
    for m in [
        "Page.startScreencast",
        "Page.stopScreencast",
        "Page.screencastFrameAck",
    ] {
        let e = agent
            .send(m, json!({ "format": "jpeg", "sessionId": 1 }), None)
            .await
            .unwrap_err();
        assert!(!format!("{e:#}").contains("human_control"), "{e:#}");
        assert_eq!(count(&seen, m), 0, "{m} reached the browser");
    }
    let started = rig.casts.sent_of("Page.startScreencast");
    assert_eq!(
        started,
        vec![json!({ "format": "jpeg", "quality": 60, "maxWidth": 1280, "everyNthFrame": 1 })]
    );
    let order: Vec<String> = rig
        .casts
        .sent
        .lock()
        .unwrap()
        .iter()
        .map(|(m, _)| m.clone())
        .take(2)
        .collect();
    assert_eq!(order, ["Page.bringToFront", "Page.startScreencast"]);
}

/// What a person typed is logged as a count; clicks with their place in CSS pixels. The key
/// text is in no log line, error or answer.
#[tokio::test(flavor = "multi_thread")]
async fn human_input_is_logged_without_key_text() {
    let secret = "tr0ub4dor&3";
    let rig = Rig::new(Arc::new(HumanControl::default()));
    rig.shown().await;
    let mut events = vec![json!({ "type": "click", "x": 640, "y": 400 })];
    for (i, c) in secret.chars().enumerate() {
        events.push(json!({ "type": "keydown", "key": c.to_string(), "code": format!("Key{i}"), "text": c.to_string() }));
        events.push(json!({ "type": "keyup", "key": c.to_string(), "code": format!("Key{i}") }));
    }
    events.push(json!({ "type": "wheel", "x": 10, "y": 10, "deltaY": 120 }));
    // Off: refused, nothing sent.
    let e = rig
        .call(
            "screen.input",
            json!({ "sessionId": SID, "device": DEVICE, "events": events }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::CONTROL_OFF);
    assert!(rig.casts.sent_of("Input.dispatchKeyEvent").is_empty());

    rig.call("screen.control", json!({ "sessionId": SID, "on": true }))
        .await
        .unwrap();
    let answer = rig
        .call(
            "screen.input",
            json!({ "sessionId": SID, "device": DEVICE, "events": events }),
        )
        .await
        .unwrap();
    assert!(!answer.to_string().contains(secret));
    // The keys reached the tab (the person typed them) ...
    let typed: String = rig
        .casts
        .sent_of("Input.dispatchKeyEvent")
        .iter()
        .filter_map(|p| p["text"].as_str().map(String::from))
        .collect();
    assert_eq!(typed, secret);
    let clicks = rig.casts.sent_of("Input.dispatchMouseEvent");
    assert_eq!(
        (clicks[0]["x"].clone(), clicks[0]["y"].clone()),
        (json!(320.0), json!(200.0))
    );
    // ... and the log keeps a count.
    let logged = rig.sessions.logged.lock().unwrap().clone();
    assert_eq!(logged.len(), 3, "{logged:?}");
    assert_eq!(
        (logged[0].kind, logged[0].x, logged[0].y),
        (HumanInputKind::Click, Some(320), Some(200))
    );
    assert_eq!(logged[0].device, DEVICE);
    assert_eq!(logged[0].via, "remote");
    assert_eq!(
        (logged[1].kind, logged[1].count),
        (HumanInputKind::Scroll, Some(1))
    );
    assert_eq!(
        (logged[2].kind, logged[2].count),
        (HumanInputKind::Keys, Some(secret.chars().count() as u32))
    );

    // Written to the session's action log as the daemon does: human entries, no text.
    let home = tempfile::tempdir().unwrap();
    let paths = paths_in(home.path());
    pegboard_core::paths::ensure(&paths).unwrap();
    let manifest = Manifest::new(
        "r_aaaaaaaa",
        SID,
        "n",
        "default",
        "2026-12-17T00:00:00Z",
        "c",
        "a",
    );
    let log = Arc::new(tokio::sync::Mutex::new(
        ActionLog::open(&paths, manifest).unwrap(),
    ));
    write_inputs(log.clone(), &sid(), T1, logged).await.unwrap();
    let text = std::fs::read_to_string(log.lock().await.dir().join("actions.jsonl")).unwrap();
    assert!(!text.contains(secret), "{text}");
    assert!(!text.contains("\"text\""), "{text}");
    for c in ["Key0", "Key5", "tr0", "dor"] {
        assert!(!text.contains(c), "{c} in {text}");
    }
    let (_, entries) = read(&paths, "r_aaaaaaaa").unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries
        .iter()
        .all(|e| e.command == "human" && e.certain == Some(true)));
    assert_eq!(entries[2].input.as_ref().unwrap().count, Some(11));
    assert_eq!(entries[0].target_id.as_deref(), Some(T1));

    // A bad event is refused without quoting it (or anything near it).
    for bad in [
        json!({ "type": "keydown", "key": "a", "code": "KeyA", "text": "correct-horse-battery" }),
        json!({ "type": "keydown", "key": "correct-horse-battery-staple-xyzzy", "code": "KeyA" }),
        json!({ "type": "correct-horse-battery" }),
        json!({ "type": "click", "x": "correct-horse-battery", "y": 1 }),
        json!({ "type": "click", "x": 1, "y": 1, "correct-horse-battery": 1 }),
    ] {
        let e = rig
            .call(
                "screen.input",
                json!({ "sessionId": SID, "device": DEVICE, "events": [bad] }),
            )
            .await
            .unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        assert!(!format!("{e:?}").contains("horse"), "{e:?}");
    }
}

/// `screen.input` keeps to 60 events a call and a second, and needs control on its session.
#[tokio::test(flavor = "multi_thread")]
async fn input_is_limited_and_needs_control() {
    let rig = Rig::new(Arc::new(HumanControl::default()));
    rig.shown().await;
    rig.call("screen.control", json!({ "sessionId": SID, "on": true }))
        .await
        .unwrap();
    let moves = |n: usize| -> Value {
        (0..n)
            .map(|i| json!({ "type": "move", "x": i, "y": 1 }))
            .collect()
    };
    let e = rig
        .call(
            "screen.input",
            json!({ "sessionId": SID, "device": DEVICE, "events": moves(61) }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::LIMIT_EXCEEDED);
    rig.call(
        "screen.input",
        json!({ "sessionId": SID, "device": DEVICE, "events": moves(60) }),
    )
    .await
    .unwrap();
    let e = rig
        .call(
            "screen.input",
            json!({ "sessionId": SID, "device": DEVICE, "events": moves(30) }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::LIMIT_EXCEEDED, "over 60 a second");
    assert_eq!(rig.casts.sent_of("Input.dispatchMouseEvent").len(), 60);
    // Another session (or none) is not this one's control.
    let e = rig
        .call(
            "screen.input",
            json!({ "sessionId": "s_bbbbbbbb", "device": DEVICE, "events": [] }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::SESSION_NOT_FOUND);
    // A device is named as the relay names one.
    let e = rig
        .call(
            "screen.input",
            json!({ "sessionId": SID, "device": "laptop", "events": [] }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
}

/// Frames come at most 10 a second (each acknowledged no sooner than 100 ms after the one
/// before), and `screen.next` gives the latest after the number asked for, or none in time.
#[tokio::test(flavor = "multi_thread")]
async fn the_screencast_is_paced_and_keeps_the_latest() {
    let rig = Rig::new(Arc::new(HumanControl::default()));
    let first = rig.shown().await;
    assert_eq!(
        (first["w"].clone(), first["h"].clone()),
        (json!(1280), json!(800))
    );
    assert_eq!(first["targetId"], T1);
    assert_eq!(first["targets"], json!([T1]));
    let seq = first["seq"].as_u64().unwrap();
    // Nothing new: no picture after the wait.
    let none = rig
        .call(
            "screen.next",
            json!({ "sessionId": SID, "after": seq, "maxWaitMs": 200 }),
        )
        .await
        .unwrap();
    assert!(none.get("jpeg").is_none(), "{none}");
    for _ in 0..40 {
        rig.casts.push();
    }
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let acks = rig.casts.sent_of("Page.screencastFrameAck").len();
    assert!(acks <= 12, "{acks} frames acknowledged in a second");
    let later = rig
        .call(
            "screen.next",
            json!({ "sessionId": SID, "after": seq, "maxWaitMs": 200 }),
        )
        .await
        .unwrap();
    assert!(later["seq"].as_u64().unwrap() > seq + 1, "{later}");
    // Waits are 2 s at most.
    let e = rig
        .call(
            "screen.next",
            json!({ "sessionId": SID, "after": 0, "maxWaitMs": 2001 }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    // A tab that is not the session's is not shown.
    let e = rig
        .call(
            "screen.next",
            json!({ "sessionId": SID, "targetId": "FEDCBA9876543210FEDCBA9876543210" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::TAB_GONE);
}

/// A tab that leaves the session (moved to another group, closed) gets no more input and
/// none of its pictures is handed out, also one that came while `screen.next` waited.
#[tokio::test(flavor = "multi_thread")]
async fn a_tab_that_left_the_session_gets_no_input_and_shows_nothing() {
    let rig = Rig::new(Arc::new(HumanControl::default()));
    let first = rig.shown().await;
    let seq = first["seq"].as_u64().unwrap();
    rig.call("screen.control", json!({ "sessionId": SID, "on": true }))
        .await
        .unwrap();
    let click = json!([{ "type": "click", "x": 10, "y": 10 }]);
    // The tab leaves the session.
    *rig.sessions.tabs.lock().unwrap() = vec!["FEDCBA9876543210FEDCBA9876543210".into()];
    let e = rig
        .call(
            "screen.input",
            json!({ "sessionId": SID, "device": DEVICE, "events": click }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::TAB_GONE);
    assert!(rig.casts.sent_of("Input.dispatchMouseEvent").is_empty());
    assert!(rig.sessions.logged.lock().unwrap().is_empty());

    // A frame that comes while `screen.next` waits, after its tab left: not handed out.
    let rig = Rig::new(Arc::new(HumanControl::default()));
    let first = rig.shown().await;
    let seq2 = first["seq"].as_u64().unwrap();
    assert!(seq2 > 0 && seq > 0);
    let waiting = rig.call(
        "screen.next",
        json!({ "sessionId": SID, "after": seq2, "maxWaitMs": 2000 }),
    );
    let moving = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        *rig.sessions.tabs.lock().unwrap() = vec!["FEDCBA9876543210FEDCBA9876543210".into()];
        rig.casts.push();
    };
    let (r, ()) = tokio::join!(waiting, moving);
    let e = r.unwrap_err();
    assert_eq!(e.code, codes::TAB_GONE, "{e:?}");
}

/// A session that ends while its screencast is being opened is not held up by the open,
/// and the open does not leave a screencast behind.
#[tokio::test(flavor = "multi_thread")]
async fn ending_a_session_does_not_wait_for_an_open() {
    struct Slow(Casts);
    #[async_trait]
    impl CastOpener for Slow {
        async fn open(&self, target: &str) -> Result<Opened, RpcError> {
            tokio::time::sleep(Duration::from_millis(800)).await;
            self.0.open(target).await
        }
    }
    let control = Arc::new(HumanControl::default());
    let slow = Arc::new(Slow(Casts::default()));
    let screen = Arc::new(Screen::new(control, slow.clone()));
    let sessions = Arc::new(Sessions::default());
    let asking = {
        let (screen, sessions) = (screen.clone(), sessions.clone());
        tokio::spawn(async move {
            screen_method(
                &screen,
                &*sessions,
                "screen.next",
                &json!({ "sessionId": SID, "maxWaitMs": 100 }),
            )
            .await
            .unwrap()
        })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let t0 = std::time::Instant::now();
    screen.end_session(&sid()).await;
    assert!(
        t0.elapsed() < Duration::from_millis(200),
        "{:?}",
        t0.elapsed()
    );
    let r = asking.await.unwrap();
    assert_eq!(r.unwrap_err().code, codes::SESSION_NOT_FOUND);
    // Nothing was left: control cannot go on (no screen is open).
    let e = screen_method(
        &screen,
        &*sessions,
        "screen.control",
        &json!({ "sessionId": SID, "on": true }),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
}

/// A page that drew before the screencast began and stays still sends no frame (the
/// browser sends one only when the page draws): the daemon has the tab redrawn until the
/// first frame comes, a few times at most, and never once frames come.
#[tokio::test(flavor = "multi_thread")]
async fn a_still_page_is_redrawn_until_its_first_frame() {
    let shots = |rig: &Rig| rig.casts.sent_of("Page.captureScreenshot").len();
    // The fake draws only when asked to redraw, as a still page.
    let rig = Rig::new(Arc::new(HumanControl::default()));
    let asking = rig.call(
        "screen.next",
        json!({ "sessionId": SID, "after": 0, "maxWaitMs": 2000 }),
    );
    let drawing = async {
        for _ in 0..150 {
            if shots(&rig) > 0 {
                rig.casts.push();
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the tab was never redrawn");
    };
    let (v, ()) = tokio::join!(asking, drawing);
    let v = v.unwrap();
    assert!(v["jpeg"].is_string(), "{v}");
    // Once a frame came: no more redraws, though the page stays still.
    let n = shots(&rig);
    assert_eq!(n, 1);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(shots(&rig), n, "redrawn after the first frame");

    // A page that draws at once is never redrawn.
    let rig = Rig::new(Arc::new(HumanControl::default()));
    rig.shown().await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(shots(&rig), 0);

    // A tab that never draws: a few redraws, then the daemon stops asking.
    let rig = Rig::new(Arc::new(HumanControl::default()));
    let v = rig
        .call(
            "screen.next",
            json!({ "sessionId": SID, "after": 0, "maxWaitMs": 2000 }),
        )
        .await
        .unwrap();
    assert!(v.get("jpeg").is_none(), "{v}");
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(shots(&rig), MAX_NUDGES as usize);
}

/// Two views of one session on different tabs: the screencast follows the one that asked
/// last, and input that names the tab its frame showed is refused once the screen shows
/// another, so what a person types never lands in a tab they do not see (design 3a-98).
#[tokio::test(flavor = "multi_thread")]
async fn input_for_a_tab_the_screen_no_longer_shows_is_refused() {
    const T2: &str = "FEDCBA9876543210FEDCBA9876543210";
    let rig = Rig::new(Arc::new(HumanControl::default()));
    rig.sessions.tabs.lock().unwrap().push(T2.into());
    // View A shows T1.
    let asking = rig.call(
        "screen.next",
        json!({ "sessionId": SID, "targetId": T1, "after": 0, "maxWaitMs": 2000 }),
    );
    let feeding = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        rig.casts.push();
    };
    let (a, ()) = tokio::join!(asking, feeding);
    assert_eq!(a.unwrap()["targetId"], T1);
    rig.call("screen.control", json!({ "sessionId": SID, "on": true }))
        .await
        .unwrap();
    let typing = |target: &str| {
        json!({ "sessionId": SID, "device": DEVICE, "targetId": target,
                "events": [{ "type": "keydown", "key": "a", "code": "KeyA", "text": "a" }] })
    };
    assert_eq!(
        rig.call("screen.input", typing(T1)).await.unwrap()["logged"],
        1
    );
    let keys = || rig.casts.sent_of("Input.dispatchKeyEvent").len();
    let before = keys();
    assert_eq!(before, 1);

    // View B asks for T2: the screencast moves there.
    let asking = rig.call(
        "screen.next",
        json!({ "sessionId": SID, "targetId": T2, "after": 0, "maxWaitMs": 2000 }),
    );
    let feeding = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        rig.casts.push();
    };
    let (b, ()) = tokio::join!(asking, feeding);
    assert_eq!(b.unwrap()["targetId"], T2);

    // A's person, still seeing T1, types: refused, nothing reaches the browser or the log.
    let logged = rig.sessions.logged.lock().unwrap().len();
    let e = rig.call("screen.input", typing(T1)).await.unwrap_err();
    assert_eq!(e.code, codes::TAB_GONE);
    assert_eq!(keys(), before);
    assert_eq!(rig.sessions.logged.lock().unwrap().len(), logged);
    // B's input names T2 and goes; input without a tab goes to the tab shown, as before.
    rig.call("screen.input", typing(T2)).await.unwrap();
    let mut plain = typing(T2);
    plain.as_object_mut().unwrap().remove("targetId");
    rig.call("screen.input", plain).await.unwrap();
    assert_eq!(keys(), before + 2);
    // A tab's id that is not a string is refused.
    let mut odd = typing(T2);
    odd["targetId"] = json!(7);
    let e = rig.call("screen.input", odd).await.unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
}
