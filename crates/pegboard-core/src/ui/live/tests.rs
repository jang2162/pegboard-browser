//! The live remote screen of the page without a relay: a fake account role whose `screen`
//! streams are channels the test holds.

use super::*;
use crate::sync::SyncedSettings;
use crate::ui::remote::{
    AccountChange, AccountView, ConfirmLinkView, RemoteChannel, RemoteConfirmEvent,
};
use async_trait::async_trait;
use pegboard_protocol::ConfirmAnswer;

const RELAY: &str = "r_cccccccccccccccc";
const SID: &str = "s_abcdefgh";
const TARGET: &str = "0123456789ABCDEF0123456789ABCDEF";
/// What a person typed: it must appear nowhere (errors, Debug).
const TYPED: &str = "Zq7#k9Lp";

/// The test's end of one stream: what the relay would send, and what the page sent.
struct Far {
    notices: mpsc::Sender<(String, Value)>,
    sent: mpsc::UnboundedReceiver<ScreenSend>,
}

#[derive(Default)]
struct Backend {
    opened: Mutex<Vec<(String, String, Option<String>)>>,
    fars: Mutex<Vec<Far>>,
}

#[async_trait]
impl RemoteBackend for Backend {
    async fn account(&self) -> Result<AccountView, RpcError> {
        unimplemented!()
    }
    fn confirm_links(&self) -> Vec<ConfirmLinkView> {
        Vec::new()
    }
    async fn call(
        &self,
        _relay: &str,
        _channel: RemoteChannel,
        _method: &str,
        _params: Value,
    ) -> Result<Value, RpcError> {
        unimplemented!()
    }
    async fn change(&self, _change: &AccountChange) -> Result<(), RpcError> {
        unimplemented!()
    }
    async fn sync_get(&self) -> Result<Option<SyncedSettings>, RpcError> {
        unimplemented!()
    }
    async fn sync_set(
        &self,
        _new: SyncedSettings,
        _based_on: Option<u64>,
    ) -> Result<SyncedSettings, RpcError> {
        unimplemented!()
    }
    fn confirm_events(&self) -> mpsc::UnboundedReceiver<RemoteConfirmEvent> {
        mpsc::unbounded_channel().1
    }
    async fn respond_confirm(
        &self,
        _relay: &str,
        _confirm_id: &str,
        _answer: ConfirmAnswer,
    ) -> Result<(), RpcError> {
        unimplemented!()
    }
    async fn open_screen(
        &self,
        relay: &str,
        session_id: &str,
        target_id: Option<&str>,
    ) -> Result<ScreenLink, RpcError> {
        self.opened.lock().unwrap().push((
            relay.into(),
            session_id.into(),
            target_id.map(str::to_string),
        ));
        let (ntx, nrx) = mpsc::channel(8);
        let (stx, srx) = mpsc::unbounded_channel();
        self.fars.lock().unwrap().push(Far {
            notices: ntx,
            sent: srx,
        });
        Ok(ScreenLink {
            notices: nrx,
            send: stx,
        })
    }
}

impl Backend {
    fn far(&self) -> Far {
        self.fars.lock().unwrap().remove(0)
    }
}

/// A JPEG's start with its size (what `jpeg_size` reads).
fn jpeg(w: u16, h: u16) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
    b.extend(h.to_be_bytes());
    b.extend(w.to_be_bytes());
    b.extend([0x03, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    b.extend([0xFF, 0xD9]);
    b
}

fn frame_notice(seq: u64, bytes: &[u8], w: u32, h: u32) -> (String, Value) {
    frame_of_tab(seq, bytes, w, h, TARGET)
}

fn frame_of_tab(seq: u64, bytes: &[u8], w: u32, h: u32, target: &str) -> (String, Value) {
    (
        "screen.frame".into(),
        json!({ "seq": seq, "w": w, "h": h, "jpeg": data_encoding::BASE64.encode(bytes),
                "targetId": target }),
    )
}

fn quick() -> LiveTimings {
    LiveTimings {
        wait: Duration::from_millis(300),
        idle: Duration::from_secs(30),
        keep_alive: Duration::from_secs(60),
    }
}

async fn opened(live: &LiveScreens, b: &Backend, may_input: bool) -> (String, Far) {
    let v = live.open(b, RELAY, SID, None, may_input).await.unwrap();
    let id = v["stream"].as_str().unwrap().to_string();
    assert!(valid_stream_id(&id), "{id}");
    (id, b.far())
}

/// What the page sent so far: credits, and the calls (answered with `answer`).
fn drain(far: &mut Far, answer: impl Fn(&str, &Value) -> Result<Value, RpcError>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(s) = far.sent.try_recv() {
        match s {
            ScreenSend::Credit(n) => out.push(format!("credit {n}")),
            ScreenSend::Call {
                method,
                params,
                reply,
            } => {
                out.push(format!("{method} {params}"));
                let _ = reply.send(answer(method, &params));
            }
        }
    }
    out
}

/// Answers the page's calls with `answer` while `f` runs.
async fn answering<T>(
    far: &mut Far,
    answer: impl Fn(&str, &Value) -> Result<Value, RpcError>,
    f: impl std::future::Future<Output = T>,
) -> (T, Vec<String>) {
    let mut seen = Vec::new();
    tokio::pin!(f);
    loop {
        tokio::select! {
            r = &mut f => {
                seen.extend(drain(far, &answer));
                return (r, seen);
            }
            s = far.sent.recv() => match s {
                Some(ScreenSend::Credit(n)) => seen.push(format!("credit {n}")),
                Some(ScreenSend::Call { method, params, reply }) => {
                    seen.push(format!("{method} {params}"));
                    let _ = reply.send(answer(method, &params));
                }
                None => {}
            },
        }
    }
}

fn ok(_: &str, _: &Value) -> Result<Value, RpcError> {
    Ok(json!({ "on": true, "logged": 1 }))
}

fn err(code: &str) -> RpcError {
    RpcError {
        code: code.into(),
        message: "no".into(),
        data: None,
    }
}

/// Shows one frame to the page (what control and input need).
async fn show_one(live: &LiveScreens, id: &str, far: &mut Far, n: u64) -> Vec<u8> {
    far.notices
        .send(frame_notice(n, &jpeg(1280, 800), 1280, 800))
        .await
        .unwrap();
    live.frame(id, n).await.unwrap()
}

#[tokio::test]
async fn credit_is_two_then_one_for_each_frame_handed_out() {
    let b = Backend::default();
    let live = LiveScreens::new(quick());
    let (id, mut far) = opened(&live, &b, false).await;
    assert_eq!(drain(&mut far, ok), ["credit 2"]);
    // Three frames come; the page has had none: no credit, only the newest is kept.
    for seq in 1..=3u64 {
        far.notices
            .send(frame_notice(
                seq,
                &jpeg(100 + seq as u16, 50),
                100 + seq as u32,
                50,
            ))
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(drain(&mut far, ok).is_empty());
    assert_eq!(live.frame(&id, 1).await.unwrap(), jpeg(103, 50));
    assert_eq!(drain(&mut far, ok), ["credit 1"]);
    // An image number is answered once; without a new frame the next one waits, then gets
    // the same picture again, and the relay no credit.
    assert_eq!(live.frame(&id, 1).await.unwrap_err().code, "not_found");
    let started = Instant::now();
    assert_eq!(live.frame(&id, 2).await.unwrap(), jpeg(103, 50));
    assert!(started.elapsed() >= Duration::from_millis(250), "it waited");
    assert!(
        drain(&mut far, ok).is_empty(),
        "no credit without a new frame"
    );
    // A frame that comes while one waits is handed out at once.
    let waiting = live.frame(&id, 3);
    let feeding = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        far.notices
            .send(frame_notice(9, &jpeg(640, 400), 640, 400))
            .await
            .unwrap();
    };
    let (got, ()) = tokio::join!(waiting, feeding);
    assert_eq!(got.unwrap(), jpeg(640, 400));
    assert_eq!(drain(&mut far, ok), ["credit 1"]);
    assert_eq!(
        b.opened.lock().unwrap()[0],
        (RELAY.into(), SID.into(), None)
    );
}

#[tokio::test]
async fn frames_that_are_no_jpeg_of_their_size_are_dropped() {
    let b = Backend::default();
    let live = LiveScreens::new(quick());
    let (id, mut far) = opened(&live, &b, false).await;
    let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut unknown = frame_notice(5, &jpeg(10, 10), 10, 10);
    unknown.1["html"] = json!("<b>x</b>");
    let mut bad_target = frame_notice(6, &jpeg(10, 10), 10, 10);
    bad_target.1["targetId"] = json!("../x");
    let huge = vec![0xFF; MAX_LIVE_FRAME_BYTES + 1];
    for n in [
        frame_notice(1, &png, 10, 10),
        frame_notice(2, &jpeg(10, 10), 11, 10),
        frame_notice(3, &[0xFF, 0xD8, 0xFF], 10, 10),
        frame_notice(4, &huge, 10, 10),
        unknown,
        bad_target,
        frame_notice(7, &jpeg(9000, 10), 9000, 10),
        frame_notice(8, &jpeg(4097, 10), 4097, 10),
        frame_notice(9, &jpeg(10, 4097), 10, 4097),
        ("screen.frame".into(), json!("not an object")),
    ] {
        far.notices.send(n).await.unwrap();
    }
    assert_eq!(
        live.frame(&id, 1).await.unwrap_err().code,
        "not_found",
        "no frame yet"
    );
    // A good one is taken (4096 is the largest side); one numbered before it then is not.
    far.notices
        .send(frame_notice(10, &jpeg(4096, 10), 4096, 10))
        .await
        .unwrap();
    assert_eq!(live.frame(&id, 2).await.unwrap(), jpeg(4096, 10));
    far.notices
        .send(frame_notice(20, &jpeg(10, 10), 10, 10))
        .await
        .unwrap();
    assert_eq!(live.frame(&id, 4).await.unwrap(), jpeg(10, 10));
    far.notices
        .send(frame_notice(19, &jpeg(12, 12), 12, 12))
        .await
        .unwrap();
    assert_eq!(
        live.frame(&id, 5).await.unwrap(),
        jpeg(10, 10),
        "the last one again"
    );
    assert_eq!(drain(&mut far, ok), ["credit 2", "credit 1", "credit 1"]);
}

#[tokio::test]
async fn input_needs_control_on_and_events_the_remote_takes() {
    let b = Backend::default();
    let live = LiveScreens::new(quick());
    let (id, mut far) = opened(&live, &b, true).await;
    let click = json!([{ "type": "down", "x": 10, "y": 10 }]);
    // Control off: nothing leaves.
    let e = live.input(&id, 1, click.clone()).await.unwrap_err();
    assert_eq!(e.code, "control_off");
    // Control before any frame was shown: refused here.
    let e = live.control(&id).await.unwrap_err();
    assert_eq!(e.code, "bad_params");
    assert_eq!(drain(&mut far, ok), ["credit 2"]);
    show_one(&live, &id, &mut far, 1).await;
    let (r, seen) = answering(&mut far, ok, live.control(&id)).await;
    assert_eq!(r.unwrap(), json!({ "on": true }));
    assert_eq!(seen, ["credit 1", r#"screen.control {"on":true}"#]);
    // Events the remote would refuse do not leave this device.
    for bad in [
        json!([{ "type": "down", "x": 1281, "y": 10 }]),
        json!([{ "type": "eval", "x": 1, "y": 1 }]),
        json!([{ "type": "keydown", "key": "a", "code": "KeyA", "text": "abcdefghi" }]),
        json!([]),
        json!({ "type": "down" }),
    ] {
        let e = live.input(&id, 1, bad.clone()).await.unwrap_err();
        assert_eq!(e.code, "bad_params", "{bad}");
    }
    let many = Value::Array(vec![json!({ "type": "move", "x": 1, "y": 1 }); 61]);
    assert_eq!(live.input(&id, 1, many).await.unwrap_err().code, "busy");
    assert!(drain(&mut far, ok).is_empty(), "nothing went to the relay");
    let (r, seen) = answering(&mut far, ok, live.input(&id, 1, click.clone())).await;
    assert_eq!(r.unwrap(), json!({ "logged": 1 }));
    assert_eq!(
        seen,
        [format!(
            r#"screen.input {{"events":[{{"type":"down","x":10,"y":10}}],"targetId":"{TARGET}"}}"#
        )]
    );
    // The remote says control is off (its lease ended): off here too.
    let (r, _) = answering(
        &mut far,
        |_, _| Err(err(codes::CONTROL_OFF)),
        live.input(&id, 1, click.clone()),
    )
    .await;
    assert_eq!(r.unwrap_err().code, "control_off");
    assert_eq!(
        live.input(&id, 1, click).await.unwrap_err().code,
        "control_off"
    );
    assert!(drain(&mut far, ok).is_empty());
}

#[tokio::test]
async fn control_needs_screen_input_and_release_lets_go() {
    let b = Backend::default();
    let live = LiveScreens::new(quick());
    let (id, mut far) = opened(&live, &b, false).await;
    show_one(&live, &id, &mut far, 1).await;
    assert_eq!(live.control(&id).await.unwrap_err().code, "not_allowed");
    assert_eq!(drain(&mut far, ok), ["credit 2", "credit 1"]);
    live.close(&id).unwrap();
    // Another stream that may: on, then off (every stream when none is named).
    let (id2, mut far2) = opened(&live, &b, true).await;
    show_one(&live, &id2, &mut far2, 1).await;
    let (r, _) = answering(&mut far2, ok, live.control(&id2)).await;
    r.unwrap();
    let (r, seen) = answering(&mut far2, ok, live.release(None)).await;
    assert_eq!(r.unwrap(), json!({ "on": false }));
    assert_eq!(seen, [r#"screen.control {"on":false}"#]);
    let e = live
        .input(&id2, 1, json!([{ "type": "move", "x": 1, "y": 1 }]))
        .await
        .unwrap_err();
    assert_eq!(e.code, "control_off");
    // A relay that does not confirm the release: the stream is closed (the relay turns
    // control off when it ends).
    let (r, _) = answering(&mut far2, ok, live.control(&id2)).await;
    r.unwrap();
    let (r, _) = answering(
        &mut far2,
        |_, _| Err(err(codes::RELAY_DISCONNECTED)),
        live.release(Some(&id2)),
    )
    .await;
    assert_eq!(r.unwrap(), json!({ "on": false }));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(far2.sent.recv().await.is_none(), "the stream closed");
    assert_eq!(live.frame(&id2, 9).await.unwrap_err().code, "not_found");
}

#[tokio::test]
async fn two_screens_at_most_and_an_idle_one_closes() {
    let b = Backend::default();
    let live = LiveScreens::new(LiveTimings {
        wait: Duration::from_millis(300),
        idle: Duration::from_millis(400),
        keep_alive: Duration::from_secs(60),
    });
    let (a, mut far_a) = opened(&live, &b, false).await;
    let (_b2, mut far_b) = opened(&live, &b, false).await;
    let e = live.open(&b, RELAY, SID, None, false).await.unwrap_err();
    assert_eq!(e.code, "busy");
    assert_eq!(
        b.opened.lock().unwrap().len(),
        2,
        "the third was not opened"
    );
    // `a` is asked for frames; `b` is not: it closes, its place is free again.
    let keep = async {
        for n in 1..=8 {
            let _ = live.frame(&a, n).await;
        }
    };
    let watch_b = async { while far_b.sent.recv().await.is_some() {} };
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(keep, watch_b)
    })
    .await
    .expect("the idle stream closed");
    assert_eq!(live.open_count(), 1);
    live.open(&b, RELAY, SID, Some(TARGET), false)
        .await
        .unwrap();
    assert_eq!(
        b.opened.lock().unwrap()[2].2.as_deref(),
        Some(TARGET),
        "the tab asked for"
    );
    // Closing ends it at once, and a closed stream answers nothing.
    live.close(&a).unwrap();
    assert!(far_a.sent.recv().await.is_some(), "its credit came first");
    while far_a.sent.recv().await.is_some() {}
    assert_eq!(live.frame(&a, 99).await.unwrap_err().code, "not_found");
    assert_eq!(live.close(&a).unwrap(), json!({}));
    assert_eq!(live.close("../x").unwrap_err().code, "bad_params");
}

#[tokio::test]
async fn gone_or_ended_streams_answer_no_frame() {
    let b = Backend::default();
    let live = LiveScreens::new(quick());
    let (id, far) = opened(&live, &b, false).await;
    far.notices
        .send(("screen.gone".into(), json!({ "code": "tab_gone" })))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    let started = Instant::now();
    assert_eq!(live.frame(&id, 1).await.unwrap_err().code, "not_found");
    assert!(started.elapsed() < Duration::from_millis(200), "at once");
    // The relay's side ends: the stream is gone here too.
    drop(far);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(live.open_count(), 0);
    assert_eq!(live.frame(&id, 2).await.unwrap_err().code, "not_found");
}

/// What a person typed is in no error and no Debug output on this side.
#[tokio::test]
async fn typed_text_is_in_no_error_or_debug() {
    let b = Backend::default();
    let live = LiveScreens::new(quick());
    let (id, mut far) = opened(&live, &b, true).await;
    let key = |extra: Value| {
        let mut e = json!({ "type": "keydown", "key": TYPED, "code": "KeyZ", "text": TYPED });
        if let (Value::Object(o), Value::Object(x)) = (&mut e, extra) {
            o.extend(x);
        }
        json!([e])
    };
    let mut messages = Vec::new();
    messages.push(live.input(&id, 1, key(json!({}))).await.unwrap_err());
    show_one(&live, &id, &mut far, 1).await;
    let (r, _) = answering(&mut far, ok, live.control(&id)).await;
    r.unwrap();
    messages.push(
        live.input(&id, 1, key(json!({ "x": 1 })))
            .await
            .unwrap_err(),
    );
    messages.push(
        live.input(&id, 1, key(json!({ "keyCode": 999 })))
            .await
            .unwrap_err(),
    );
    let (r, seen) = answering(
        &mut far,
        |_, _| Err(err(codes::INVALID_PARAMS)),
        live.input(&id, 1, key(json!({}))),
    )
    .await;
    messages.push(r.unwrap_err());
    assert_eq!(seen.len(), 1, "the good one left: {}", seen.len());
    for e in &messages {
        assert!(!format!("{e:?}").contains(TYPED), "{e:?}");
    }
    let sent = ScreenSend::Call {
        method: "screen.input",
        params: key(json!({})),
        reply: oneshot::channel().0,
    };
    assert!(!format!("{sent:?}").contains(TYPED));
}

/// Input names the image the page shows: it is checked against that image's size and goes
/// with the tab that image showed (the remote refuses it when its picture moved to another
/// tab); an image not among the last handed out sends nothing.
#[tokio::test]
async fn input_names_the_image_it_is_for_and_its_tab() {
    const OTHER: &str = "FEDCBA9876543210FEDCBA9876543210";
    let b = Backend::default();
    let live = LiveScreens::new(quick());
    let (id, mut far) = opened(&live, &b, true).await;
    show_one(&live, &id, &mut far, 1).await;
    let (r, _) = answering(&mut far, ok, live.control(&id)).await;
    r.unwrap();
    // Image 2 shows another tab, smaller.
    far.notices
        .send(frame_of_tab(2, &jpeg(640, 400), 640, 400, OTHER))
        .await
        .unwrap();
    assert_eq!(live.frame(&id, 2).await.unwrap(), jpeg(640, 400));
    drain(&mut far, ok);
    let at = |x: u32| json!([{ "type": "down", "x": x, "y": 10 }]);
    // Image 1 is still what the page shows: its size and its tab.
    let (r, seen) = answering(&mut far, ok, live.input(&id, 1, at(1000))).await;
    r.unwrap();
    assert!(
        seen[0].contains(&format!(r#""targetId":"{TARGET}""#)),
        "{seen:?}"
    );
    let (r, seen) = answering(&mut far, ok, live.input(&id, 2, at(600))).await;
    r.unwrap();
    assert!(
        seen[0].contains(&format!(r#""targetId":"{OTHER}""#)),
        "{seen:?}"
    );
    assert_eq!(
        live.input(&id, 2, at(1000)).await.unwrap_err().code,
        "bad_params",
        "outside image 2"
    );
    // The remote's picture moved on: it refuses, nothing is pressed.
    let (r, _) = answering(
        &mut far,
        |_, _| Err(err(codes::TAB_GONE)),
        live.input(&id, 1, at(10)),
    )
    .await;
    assert_eq!(r.unwrap_err().code, "not_found");
    // An image never handed out, or one too old: nothing leaves.
    assert_eq!(
        live.input(&id, 3, at(10)).await.unwrap_err().code,
        "not_found"
    );
    for n in 3..=(2 + HANDED_KEPT as u64) {
        live.frame(&id, n).await.unwrap();
    }
    assert_eq!(
        live.input(&id, 2, at(10)).await.unwrap_err().code,
        "not_found"
    );
    assert!(drain(&mut far, ok).is_empty());
    let last = 2 + HANDED_KEPT as u64;
    let (r, seen) = answering(&mut far, ok, live.input(&id, last, at(10))).await;
    r.unwrap();
    assert!(seen[0].contains(OTHER), "the same picture again: {seen:?}");
}

/// A release goes only to the streams control was asked for on (a view-only stream has no
/// `screen.control` at the relay), to all of them at once: one relay that does not answer
/// holds back no other's.
#[tokio::test]
async fn release_goes_only_where_control_was_asked_and_at_once() {
    let b = Backend::default();
    let live = LiveScreens::new(quick());
    let (view, mut far_view) = opened(&live, &b, true).await;
    show_one(&live, &view, &mut far_view, 1).await;
    let (id, mut far) = opened(&live, &b, true).await;
    show_one(&live, &id, &mut far, 1).await;
    // Only `id` had control.
    let (r, _) = answering(&mut far, ok, live.control(&id)).await;
    r.unwrap();
    drain(&mut far_view, ok);
    drain(&mut far, ok);
    let (r, seen) = answering(&mut far, ok, live.release(None)).await;
    assert_eq!(r.unwrap(), json!({ "on": false }));
    assert_eq!(seen, [r#"screen.control {"on":false}"#]);
    assert!(drain(&mut far_view, ok).is_empty(), "the view-only stream");
    assert_eq!(live.open_count(), 2);
    // Both with control: both offs leave before either relay answered.
    let (r, _) = answering(&mut far_view, ok, live.control(&view)).await;
    r.unwrap();
    let (r, _) = answering(&mut far, ok, live.control(&id)).await;
    r.unwrap();
    let release = live.release(None);
    tokio::pin!(release);
    tokio::select! {
        _ = &mut release => panic!("answered before the relays did"),
        () = tokio::time::sleep(Duration::from_millis(100)) => {}
    }
    let mut replies = Vec::new();
    for f in [&mut far_view, &mut far] {
        match f.sent.try_recv() {
            Ok(ScreenSend::Call {
                method,
                params,
                reply,
            }) => {
                assert_eq!((method, params), ("screen.control", json!({ "on": false })));
                replies.push(reply);
            }
            _ => panic!("no off went"),
        }
    }
    for r in replies {
        let _ = r.send(Ok(json!({ "on": false })));
    }
    assert_eq!(release.await.unwrap(), json!({ "on": false }));
}

/// A still page sends no frames; while the page keeps asking for images an empty credit
/// goes to the relay when nothing else went for `keep_alive` (the relay closes a silent
/// `screen` stream), and none while frames come.
#[tokio::test]
async fn a_still_view_keeps_its_stream_alive() {
    let b = Backend::default();
    let live = LiveScreens::new(LiveTimings {
        wait: Duration::from_millis(100),
        idle: Duration::from_secs(30),
        keep_alive: Duration::from_millis(500),
    });
    let (id, mut far) = opened(&live, &b, false).await;
    show_one(&live, &id, &mut far, 1).await;
    assert_eq!(drain(&mut far, ok), ["credit 2", "credit 1"]);
    let started = Instant::now();
    let mut n = 1;
    while started.elapsed() < Duration::from_millis(1300) {
        n += 1;
        live.frame(&id, n).await.unwrap();
    }
    let sent = drain(&mut far, ok);
    assert!(
        (1..=3).contains(&sent.len()) && sent.iter().all(|s| s == "credit 0"),
        "{sent:?}"
    );
    // Frames come again: their credit is enough.
    for _ in 0..5 {
        n += 1;
        far.notices
            .send(frame_notice(n, &jpeg(10, 10), 10, 10))
            .await
            .unwrap();
        live.frame(&id, n).await.unwrap();
    }
    assert!(drain(&mut far, ok).iter().all(|s| s == "credit 1"));
}

// ---- control that ends on the far side (design 3a-100) ----

/// A `LiveScreens` that counts how often the pages were told a screen changed.
fn counted() -> (LiveScreens, Arc<std::sync::atomic::AtomicUsize>) {
    let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let t = told.clone();
    let live = LiveScreens::new(quick()).with_changed(Arc::new(move || {
        t.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    (live, told)
}

fn told_count(told: &std::sync::atomic::AtomicUsize) -> usize {
    told.load(std::sync::atomic::Ordering::SeqCst)
}

/// Waits (up to 2 s) until `f` holds.
async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not happen");
}

fn off(why: &str) -> (String, Value) {
    ("screen.control.off".into(), json!({ "why": why }))
}

/// The relay says control it turned on is off (the lease ran out, the remote turned it off):
/// off here at once, the pages are told and read it, and the off goes to the relay as well
/// (a person's "조작" answered just before would be on there and off here otherwise).
#[tokio::test]
async fn a_far_side_off_is_told_to_the_pages() {
    let b = Backend::default();
    let (live, told) = counted();
    let (id, mut far) = opened(&live, &b, true).await;
    show_one(&live, &id, &mut far, 1).await;
    let (r, _) = answering(&mut far, ok, live.control(&id)).await;
    r.unwrap();
    drain(&mut far, ok);
    assert_eq!(
        live.state(&id).unwrap(),
        json!({ "control": true, "mayInput": true })
    );
    let before = told_count(&told);
    far.notices.send(off("daemon")).await.unwrap();
    until("told", || told_count(&told) > before).await;
    assert_eq!(
        live.state(&id).unwrap(),
        json!({ "control": false, "mayInput": true })
    );
    let e = live
        .input(&id, 1, json!([{ "type": "move", "x": 1, "y": 1 }]))
        .await
        .unwrap_err();
    assert_eq!(e.code, "control_off");
    match tokio::time::timeout(Duration::from_secs(2), far.sent.recv()).await {
        Ok(Some(ScreenSend::Call {
            method,
            params,
            reply,
        })) => {
            assert_eq!((method, params), ("screen.control", json!({ "on": false })));
            let _ = reply.send(Ok(json!({ "on": false })));
        }
        _ => panic!("no off went to the relay"),
    }
    // Control can be turned on again by a person.
    let (r, _) = answering(&mut far, ok, live.control(&id)).await;
    r.unwrap();
    assert_eq!(live.state(&id).unwrap()["control"], true);
}

/// Losing `screen.input` (the relay's `revoked`, or the log read again): view only, control
/// cannot come back on this stream, and no off goes (the relay has no `screen.control` for
/// this device any more).
#[tokio::test]
async fn a_lost_screen_input_leaves_the_screen_view_only() {
    let b = Backend::default();
    let (live, told) = counted();
    let (id, mut far) = opened(&live, &b, true).await;
    show_one(&live, &id, &mut far, 1).await;
    let (r, _) = answering(&mut far, ok, live.control(&id)).await;
    r.unwrap();
    drain(&mut far, ok);
    far.notices.send(off("revoked")).await.unwrap();
    until("told", || told_count(&told) > 0).await;
    assert_eq!(
        live.state(&id).unwrap(),
        json!({ "control": false, "mayInput": false })
    );
    assert_eq!(live.control(&id).await.unwrap_err().code, "not_allowed");
    let (r, seen) = answering(&mut far, ok, live.release(None)).await;
    r.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        seen.iter()
            .chain(drain(&mut far, ok).iter())
            .all(|s| !s.contains("screen.control")),
        "{seen:?}"
    );
    // The log read again says the same of another stream of the relay.
    let (id2, mut far2) = opened(&live, &b, true).await;
    show_one(&live, &id2, &mut far2, 1).await;
    let before = told_count(&told);
    live.lose_input(RELAY);
    assert!(told_count(&told) > before);
    assert_eq!(live.state(&id2).unwrap()["mayInput"], false);
    assert_eq!(live.control(&id2).await.unwrap_err().code, "not_allowed");
}

/// Nothing the relay sends turns control on: an off notice of another form, a notice that
/// says "on", or any other name is dropped (failure condition 10: on only from a person's
/// input).
#[tokio::test]
async fn no_notice_turns_control_on() {
    let b = Backend::default();
    let (live, _) = counted();
    let (id, mut far) = opened(&live, &b, true).await;
    show_one(&live, &id, &mut far, 1).await;
    for n in [
        ("screen.control".to_string(), json!({ "on": true })),
        ("screen.control.on".to_string(), json!({})),
        (
            "screen.control.off".to_string(),
            json!({ "why": "daemon", "on": true }),
        ),
        ("screen.control.off".to_string(), json!({ "why": "on" })),
        ("screen.control.off".to_string(), json!({ "on": true })),
        off("daemon"),
    ] {
        far.notices.send(n).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        live.state(&id).unwrap(),
        json!({ "control": false, "mayInput": true })
    );
    let e = live
        .input(&id, 1, json!([{ "type": "move", "x": 1, "y": 1 }]))
        .await
        .unwrap_err();
    assert_eq!(e.code, "control_off");
    // Control was never asked for: no off went either (only the credit for the frame).
    assert_eq!(drain(&mut far, ok), ["credit 2", "credit 1"]);
}

/// The screen gone, or the stream ended, while control is on: off, and the pages are told.
#[tokio::test]
async fn a_gone_or_ended_screen_is_told_to_the_pages() {
    let b = Backend::default();
    let (live, told) = counted();
    let (id, mut far) = opened(&live, &b, true).await;
    show_one(&live, &id, &mut far, 1).await;
    let (r, _) = answering(&mut far, ok, live.control(&id)).await;
    r.unwrap();
    far.notices
        .send(("screen.gone".into(), json!({ "code": "tab_gone" })))
        .await
        .unwrap();
    until("told", || told_count(&told) > 0).await;
    assert_eq!(live.state(&id).unwrap()["control"], false);
    let before = told_count(&told);
    drop(far);
    until("told again", || told_count(&told) > before).await;
    assert_eq!(live.state(&id).unwrap_err().code, "not_found");
}

/// The relay's off notice is read before the answer to a person's "조작" sent just before it
/// (they come on separate ways): control stays off, and an off goes to the relay as well.
#[tokio::test]
async fn an_off_read_before_the_answer_to_control_keeps_it_off() {
    let b = Backend::default();
    let (live, told) = counted();
    let (id, mut far) = opened(&live, &b, true).await;
    show_one(&live, &id, &mut far, 1).await;
    drain(&mut far, ok);
    let asking = live.control(&id);
    tokio::pin!(asking);
    // The request leaves; it is not answered yet.
    let reply = loop {
        tokio::select! {
            _ = &mut asking => panic!("answered before the relay did"),
            s = far.sent.recv() => match s {
                Some(ScreenSend::Call { method, params, reply }) => {
                    assert_eq!((method, params), ("screen.control", json!({ "on": true })));
                    break reply;
                }
                Some(ScreenSend::Credit(_)) => {}
                None => panic!("closed"),
            },
        }
    };
    far.notices.send(off("daemon")).await.unwrap();
    until("the off read", || told_count(&told) > 0).await;
    let _ = reply.send(Ok(json!({ "on": true })));
    let (r, seen) = answering(&mut far, ok, asking).await;
    assert_eq!(r.unwrap_err().code, "control_off");
    assert_eq!(live.state(&id).unwrap()["control"], false);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let all: Vec<String> = seen.into_iter().chain(drain(&mut far, ok)).collect();
    assert!(
        all.iter().any(|s| s == r#"screen.control {"on":false}"#),
        "{all:?}"
    );
    // The same when the level went meanwhile: not allowed, and nothing goes (the relay has
    // no screen.control for this device any more).
    let asking = live.control(&id);
    tokio::pin!(asking);
    let reply = loop {
        tokio::select! {
            _ = &mut asking => panic!("answered before the relay did"),
            s = far.sent.recv() => match s {
                Some(ScreenSend::Call { method: "screen.control", reply, .. }) => break reply,
                Some(_) => {}
                None => panic!("closed"),
            },
        }
    };
    far.notices.send(off("revoked")).await.unwrap();
    until("the level gone", || {
        live.state(&id).is_ok_and(|v| v["mayInput"] == false)
    })
    .await;
    let _ = reply.send(Ok(json!({ "on": true })));
    let (r, seen) = answering(&mut far, ok, asking).await;
    assert_eq!(r.unwrap_err().code, "not_allowed");
    assert!(
        seen.iter().all(|s| !s.contains("screen.control")),
        "{seen:?}"
    );
    assert_eq!(live.state(&id).unwrap()["control"], false);
}

/// A `screen.control.off` this side cannot read (a field a later relay adds, no `why`, an
/// unknown `why`) still turns control off: only `revoked` needs its form.
#[tokio::test]
async fn an_off_of_another_form_still_turns_control_off() {
    let b = Backend::default();
    let (live, told) = counted();
    let (id, mut far) = opened(&live, &b, true).await;
    show_one(&live, &id, &mut far, 1).await;
    for params in [
        json!({ "why": "daemon", "since": 3 }),
        json!({}),
        json!({ "why": "later" }),
        json!(null),
    ] {
        let (r, _) = answering(&mut far, ok, live.control(&id)).await;
        r.unwrap();
        let before = told_count(&told);
        far.notices
            .send(("screen.control.off".into(), params.clone()))
            .await
            .unwrap();
        until("told", || told_count(&told) > before).await;
        assert_eq!(
            live.state(&id).unwrap(),
            json!({ "control": false, "mayInput": true }),
            "{params}"
        );
        drain(&mut far, ok);
    }
}
