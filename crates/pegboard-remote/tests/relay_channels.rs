//! The relay's phase 5 channels (phase 5 task 6, design 6.3, S10, S13, S19): each needs its
//! levels, has its own list of messages, and checks the origin of what it touches.

mod common;

use common::*;
use pegboard_core::confirm::{ConfirmAsk, ConfirmDecision};
use pegboard_protocol::{codes, ActionClass, ConfirmBy, ConfirmOutcome, RpcError, SessionId};
use pegboard_remote::account;
use pegboard_remote::client::Stream;
use pegboard_remote::keystore::KeyStore;
use pegboard_remote::relay::filter::unknown_method;
use pegboard_remote::relay::run::Opts;
use pegboard_testkit::fake::{recording_summary, tiny_jpeg, Fake, FAKE_TARGET};
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::log::Level;
use pegboard_tunnel::{Kind, MemberId};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const ALL_PHASE5: [Channel; 5] = [
    Channel::Recording,
    Channel::Screen,
    Channel::Confirm,
    Channel::Credential,
    Channel::Admin,
];

async fn open_on(rig: &Rig, m: &Member, ch: Channel) -> Result<Stream, RpcError> {
    let mut st = m.state(Kind::Device).unwrap();
    let api = account::api_for(&m.home(), &m.store, &st).unwrap();
    let (v, _) = account::sync_log(&m.home(), &api, &mut st).await.unwrap();
    Stream::open_channel(
        &api,
        &v,
        st.head,
        None,
        &rig.relay_id,
        pegboard_core::version(),
        ch,
    )
    .await
}

async fn grant(rig: &Rig, name: &str, levels: &[Level], give: bool) {
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        name,
        levels.to_vec(),
        give,
    )
    .await
    .unwrap();
}

/// A second device holding exactly `levels` on the relay.
async fn device_with(rig: &Rig, name: &str, levels: &[Level]) -> Member {
    let d = rig.device(name, false).await;
    if !levels.is_empty() {
        grant(rig, name, levels, true).await;
    }
    d
}

fn id_of(m: &Member) -> MemberId {
    m.state(Kind::Device).unwrap().me
}

/// A remote session `m` makes through the relay.
async fn session_of(rig: &Rig, m: &Member) -> Value {
    let mut c = open_on(rig, m, Channel::Core).await.unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    c.close().await;
    info
}

fn ask(fake: &Arc<Fake>, session: &str) -> tokio::task::JoinHandle<ConfirmDecision> {
    let (broker, sid) = (fake.confirm.clone(), session.to_owned());
    tokio::spawn(async move {
        broker
            .ask(ConfirmAsk {
                session_id: SessionId(sid),
                session_name: "x".into(),
                profile: "default".into(),
                class: ActionClass::Upload,
                details: Vec::new(),
                offer_allow_for_session: false,
                place: None,
            })
            .await
    })
}

/// The next message on a stream within `t`, if any.
async fn next_within(s: &mut Stream, t: Duration) -> Option<Value> {
    tokio::time::timeout(t, s.next_message())
        .await
        .ok()
        .and_then(Result::ok)
}

/// A confirm stream whose relay subscribed (its `confirm.list` answered).
async fn confirm_stream(rig: &Rig, m: &Member) -> Stream {
    let mut s = open_on(rig, m, Channel::Confirm).await.unwrap();
    let v = s.call("confirm.list", json!({})).await.unwrap();
    assert_eq!(v, json!({ "pending": [] }));
    s
}

/// Waits until the daemon has a responder for `session` (the relay subscribed for its
/// device).
async fn wait_responder(fake: &Fake, session: &Value) {
    let id = SessionId(session["id"].as_str().unwrap().to_owned());
    for _ in 0..200 {
        if fake.confirm.has_responder(&id, false) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the relay did not subscribe");
}

#[tokio::test]
async fn each_channel_refuses_a_device_without_its_level() {
    let rig = Rig::new().await;
    let d = device_with(&rig, "laptop-2", &[Level::Use]).await;
    for ch in ALL_PHASE5 {
        let e = open_on(&rig, &d, ch).await.err().expect("refused");
        assert_eq!(e.code, codes::RELAY_REFUSED, "{ch:?}: {e:?}");
    }
    // A device with phase 5 levels and no `use` cannot open `core`.
    let v = device_with(&rig, "viewer", &[Level::RecordingRead, Level::Confirm]).await;
    let e = open_on(&rig, &v, Channel::Core)
        .await
        .err()
        .expect("refused");
    assert_eq!(e.code, codes::RELAY_REFUSED);
    // `credential` needs `screen.view` too.
    grant(&rig, "laptop-2", &[Level::CredentialProvide], true).await;
    let e = open_on(&rig, &d, Channel::Credential).await.err().unwrap();
    assert_eq!(e.code, codes::RELAY_REFUSED);
    // Each opens with exactly its levels.
    grant(
        &rig,
        "laptop-2",
        &[Level::RecordingRead, Level::ScreenView, Level::Confirm],
        true,
    )
    .await;
    for ch in [
        Channel::Recording,
        Channel::Screen,
        Channel::Confirm,
        Channel::Credential,
    ] {
        let s = open_on(&rig, &d, ch)
            .await
            .unwrap_or_else(|e| panic!("{ch:?}: {e:?}"));
        assert_eq!(s.channel(), ch);
        assert!(!s.accept.levels.contains(&Level::Use), "{ch:?}");
        s.close().await;
    }
    // `admin` needs `manage`.
    assert!(open_on(&rig, &d, Channel::Admin).await.is_err());
    grant(&rig, "laptop-2", &[Level::Manage], true).await;
    let mut a = open_on(&rig, &d, Channel::Admin).await.unwrap();
    a.call("relay.status", json!({})).await.unwrap();
    a.close().await;
    let m = rig.fake.methods();
    assert!(
        m.iter()
            .all(|x| x == "session.list" || x == "confirm.subscribe"),
        "{m:?}"
    );
    assert!(rig.audit().contains("\"channel\":\"admin\""));
}

#[tokio::test]
async fn channel_methods_outside_their_list_answer_unknown_method() {
    let rig = Rig::new().await;
    let all = [
        Level::Use,
        Level::Manage,
        Level::RecordingRead,
        Level::ScreenView,
        Level::ScreenInput,
        Level::Confirm,
        Level::CredentialProvide,
    ];
    let d = device_with(&rig, "laptop-2", &all).await;
    let info = session_of(&rig, &d).await;
    let (sid, rid) = (info["id"].clone(), info["recordingId"].clone());
    rig.fake.clear();
    let outside = [
        "session.list",
        "session.create",
        "command.exec",
        "browser.stop",
        "recording.get",
        "recording.delete",
        "recording.keep",
        "recording.open",
        "recording.prune",
        "confirm.subscribe",
        "relay.log.x",
        "screen.next",
        "assist.fill.x",
        "settings.get",
    ];
    let lists: [(Channel, &[&str]); 5] = [
        (
            Channel::Recording,
            &["confirm.respond", "relay.status", "screen.open"],
        ),
        (
            Channel::Admin,
            &["recording.list", "confirm.list", "assist.begin"],
        ),
        (
            Channel::Screen,
            &["recording.model", "relay.audit.tail", "assist.begin"],
        ),
        (
            Channel::Credential,
            &["screen.open", "recording.frame", "confirm.respond"],
        ),
        (
            Channel::Confirm,
            &["recording.list", "relay.status", "screen.input"],
        ),
    ];
    for (ch, others) in lists {
        let mut s = open_on(&rig, &d, ch).await.unwrap();
        for m in outside.iter().chain(others) {
            let p =
                json!({ "sessionId": sid, "recordingId": rid, "name": "t/1.jpg", "token": "tok0" });
            let e = s.call(m, p).await.unwrap_err();
            assert_eq!(e, unknown_method(m), "{ch:?} {m}");
        }
        s.close().await;
    }
    // `core` keeps phase 4's list.
    let mut s = open_on(&rig, &d, Channel::Core).await.unwrap();
    for m in [
        "recording.list",
        "recording.model",
        "confirm.list",
        "relay.status",
    ] {
        assert_eq!(s.call(m, json!({})).await.unwrap_err(), unknown_method(m));
    }
    // Nothing outside the lists reached the daemon.
    let m = rig.fake.methods();
    assert!(
        m.iter().all(|x| [
            "session.info_any",
            "session.list",
            "recording.list",
            "confirm.subscribe"
        ]
        .contains(&x.as_str())),
        "{m:?}"
    );
}

#[tokio::test]
async fn recordings_are_filtered_to_the_devices_sessions_unless_manage() {
    let rig = Rig::new().await;
    let lv = [Level::Use, Level::RecordingRead];
    let d1 = device_with(&rig, "laptop-2", &lv).await;
    let d2 = device_with(&rig, "phone", &lv).await;
    let s1 = session_of(&rig, &d1).await;
    let s2 = session_of(&rig, &d2).await;
    // A recording of a session the person at the relay made.
    rig.fake
        .recordings
        .lock()
        .unwrap()
        .push(recording_summary("r_localzzz", "s_localzzz"));
    let (r1, r2) = (
        s1["recordingId"].as_str().unwrap(),
        s2["recordingId"].as_str().unwrap(),
    );
    let ids = |v: &Value| -> Vec<String> {
        v["recordings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["recordingId"].as_str().unwrap().to_owned())
            .collect()
    };
    let mut c = open_on(&rig, &d1, Channel::Recording).await.unwrap();
    let l = c.call("recording.list", json!({})).await.unwrap();
    assert_eq!(ids(&l), vec![r1.to_owned()]);
    assert_eq!(l["totalBytes"], 1000);
    c.call("recording.model", json!({ "recordingId": r1 }))
        .await
        .unwrap();
    let f = c
        .call(
            "recording.frame",
            json!({ "recordingId": r1, "name": "t1/1.jpg" }),
        )
        .await
        .unwrap();
    assert_eq!(f["data"], "UE5HIQ==");
    // Another device's recording answers as one that is not there, to the letter.
    for rid in [r2, "r_localzzz"] {
        let e = c
            .call("recording.model", json!({ "recordingId": rid }))
            .await
            .unwrap_err();
        let none = c
            .call("recording.model", json!({ "recordingId": "r_nonexist" }))
            .await
            .unwrap_err();
        assert_eq!(e.code, codes::RECORDING_NOT_FOUND);
        assert_eq!(e, none);
        let e = c
            .call(
                "recording.frame",
                json!({ "recordingId": rid, "name": "t1/1.jpg" }),
            )
            .await
            .unwrap_err();
        assert_eq!(e.code, codes::FILE_NOT_FOUND);
    }
    // Nothing of another's recording reached the daemon.
    assert!(!rig
        .fake
        .seen
        .lock()
        .unwrap()
        .iter()
        .any(|(m, p)| m != "recording.list"
            && (p["recordingId"] == r2 || p["recordingId"] == "r_localzzz")));
    // The session closed: its recording is still d1's (the relay remembers who made it).
    let mut core = open_on(&rig, &d1, Channel::Core).await.unwrap();
    core.call(
        "session.close",
        json!({ "sessionId": s1["id"], "token": s1["token"] }),
    )
    .await
    .unwrap();
    let l = c.call("recording.list", json!({})).await.unwrap();
    assert_eq!(ids(&l), vec![r1.to_owned()]);
    // A device with `manage` reads them all.
    grant(&rig, "laptop-2", &[Level::Manage], true).await;
    let mut c = open_on(&rig, &d1, Channel::Recording).await.unwrap();
    let l = c.call("recording.list", json!({})).await.unwrap();
    assert_eq!(ids(&l).len(), 3);
    c.call("recording.model", json!({ "recordingId": r2 }))
        .await
        .unwrap();
    c.call("recording.model", json!({ "recordingId": "r_localzzz" }))
        .await
        .unwrap();
}

#[tokio::test]
async fn confirmations_go_only_to_the_origin_device() {
    let rig = Rig::new().await;
    let lv = [Level::Use, Level::Confirm];
    let d1 = device_with(&rig, "laptop-2", &lv).await;
    let d2 = device_with(&rig, "phone", &lv).await;
    let s1 = session_of(&rig, &d1).await;
    let s2 = session_of(&rig, &d2).await;
    let mut c1 = confirm_stream(&rig, &d1).await;
    let mut c2 = confirm_stream(&rig, &d2).await;
    wait_responder(&rig.fake, &s1).await;
    wait_responder(&rig.fake, &s2).await;
    let q1 = ask(&rig.fake, s1["id"].as_str().unwrap());
    let n = next_within(&mut c1, Duration::from_secs(5)).await.unwrap();
    assert_eq!(n["method"], "confirm.pending");
    assert_eq!(n["params"]["sessionId"], s1["id"]);
    let id1 = n["params"]["confirmId"].as_str().unwrap().to_owned();
    assert!(next_within(&mut c2, Duration::from_millis(500))
        .await
        .is_none());
    // The other device cannot list or answer it.
    let l = c2.call("confirm.list", json!({})).await.unwrap();
    assert_eq!(l, json!({ "pending": [] }));
    let e = c2
        .call(
            "confirm.respond",
            json!({ "confirmId": id1, "answer": "approve" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::CONFIRM_NOT_FOUND);
    assert!(!q1.is_finished());
    // d2's question goes to d2 alone.
    let q2 = ask(&rig.fake, s2["id"].as_str().unwrap());
    let n = next_within(&mut c2, Duration::from_secs(5)).await.unwrap();
    assert_eq!(n["params"]["sessionId"], s2["id"]);
    assert!(next_within(&mut c1, Duration::from_millis(500))
        .await
        .is_none());
    // A question of a session the person at the relay made goes to no device.
    let _q3 = ask(&rig.fake, "s_localzzz");
    assert!(next_within(&mut c1, Duration::from_millis(300))
        .await
        .is_none());
    assert!(next_within(&mut c2, Duration::from_millis(300))
        .await
        .is_none());
    // The list too gives only its own.
    let l = c1.call("confirm.list", json!({})).await.unwrap();
    let ids: Vec<&Value> = l["pending"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["sessionId"])
        .collect();
    assert_eq!(ids, vec![&s1["id"]]);
    // d1's answer ends its question; d2 hears nothing of it.
    c1.call(
        "confirm.respond",
        json!({ "confirmId": id1, "answer": "deny" }),
    )
    .await
    .unwrap();
    let n = next_within(&mut c1, Duration::from_secs(5)).await.unwrap();
    assert_eq!(n["method"], "confirm.gone");
    assert!(next_within(&mut c2, Duration::from_millis(500))
        .await
        .is_none());
    assert_eq!(q1.await.unwrap().outcome, ConfirmOutcome::Denied);
    drop(q2);
}

#[tokio::test]
async fn remote_confirm_answer_is_recorded_as_remote_by() {
    let rig = Rig::new().await;
    let d1 = device_with(&rig, "laptop-2", &[Level::Use, Level::Confirm]).await;
    let s1 = session_of(&rig, &d1).await;
    let mut c = confirm_stream(&rig, &d1).await;
    wait_responder(&rig.fake, &s1).await;
    let q = ask(&rig.fake, s1["id"].as_str().unwrap());
    let n = next_within(&mut c, Duration::from_secs(5)).await.unwrap();
    let id = n["params"]["confirmId"].as_str().unwrap().to_owned();
    // The device cannot say who answered.
    for bad in [
        json!({ "confirmId": id, "answer": "approve", "by": "browser" }),
        json!({ "confirmId": id, "answer": "approve", "by": "remote:d_aaaaaaaaaaaaaaaa" }),
    ] {
        let e = c.call("confirm.respond", bad).await.unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS);
    }
    assert!(!q.is_finished());
    let rid = c
        .send_request(
            "confirm.respond",
            json!({ "confirmId": id, "answer": "approve" }),
        )
        .await
        .unwrap();
    let (mut answered, mut gone) = (false, false);
    while !(answered && gone) {
        let m = next_within(&mut c, Duration::from_secs(5)).await.unwrap();
        if m["id"] == rid {
            assert_eq!(m["result"], json!({}));
            answered = true;
        } else {
            assert_eq!(m["method"], "confirm.gone");
            assert_eq!(
                m["params"],
                json!({ "confirmId": id, "outcome": "approved" })
            );
            gone = true;
        }
    }
    let d = tokio::time::timeout(Duration::from_secs(5), q)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(d.outcome, ConfirmOutcome::Approved);
    assert_eq!(d.by, Some(ConfirmBy::Remote(id_of(&d1).to_string())));
    assert!(rig.audit().contains("\"method\":\"confirm.respond\""));
}

#[tokio::test]
async fn admin_needs_manage_and_audit_tail_has_no_secrets() {
    let rig = Rig::new().await;
    let d = device_with(&rig, "laptop-2", &[Level::Use]).await;
    assert_eq!(
        open_on(&rig, &d, Channel::Admin).await.err().unwrap().code,
        codes::RELAY_REFUSED
    );
    // Something with a token and arguments goes through the relay first.
    let info = session_of(&rig, &rig.a).await;
    let token = info["token"].as_str().unwrap().to_owned();
    let mut core = open_on(&rig, &rig.a, Channel::Core).await.unwrap();
    core.call(
        "command.exec",
        json!({ "sessionId": info["id"], "token": token, "argv": ["fill", "@e1", "hunter2-secret"] }),
    )
    .await
    .unwrap();
    let mut s = open_on(&rig, &rig.a, Channel::Admin).await.unwrap();
    let st = s.call("relay.status", json!({})).await.unwrap();
    assert_eq!(st["relay"], rig.relay_id.as_str());
    assert_eq!(st["version"], pegboard_core::version());
    let tail = s
        .call("relay.audit.tail", json!({ "limit": 500 }))
        .await
        .unwrap();
    let events = tail["events"].as_array().unwrap();
    assert!(!events.is_empty() && events.len() <= 500);
    assert!(events
        .iter()
        .any(|e| e["event"] == "channel.open" && e["channel"] == "admin"));
    let text = tail.to_string();
    for secret in [token.as_str(), "hunter2-secret", "@e1", "Bearer"] {
        assert!(!text.contains(secret), "{secret} in the audit tail");
    }
    let short = s
        .call("relay.audit.tail", json!({ "limit": 2 }))
        .await
        .unwrap();
    assert_eq!(short["events"].as_array().unwrap().len(), 2);
    for bad in [
        json!({ "limit": 501 }),
        json!({ "limit": 0 }),
        json!({ "limit": 5, "path": "/" }),
    ] {
        let e = s.call("relay.audit.tail", bad).await.unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS);
    }
    // The channel.open events name the channel and no value.
    for e in events.iter().filter(|e| e["event"] == "channel.open") {
        let keys: Vec<&String> = e.as_object().unwrap().keys().collect();
        assert!(
            keys.iter()
                .all(|k| ["device", "deviceName", "channel", "ts", "event"].contains(&k.as_str())),
            "{keys:?}"
        );
    }
}

#[tokio::test]
async fn screen_and_credential_refuse_another_devices_session() {
    let rig = Rig::new().await;
    let lv = [
        Level::Use,
        Level::ScreenView,
        Level::ScreenInput,
        Level::CredentialProvide,
    ];
    let d1 = device_with(&rig, "laptop-2", &lv).await;
    let d2 = device_with(&rig, "phone", &lv).await;
    let s1 = session_of(&rig, &d1).await;
    let sid = s1["id"].as_str().unwrap();
    for (ch, m) in [
        (Channel::Screen, "screen.open"),
        (Channel::Screen, "screen.input"),
        (Channel::Credential, "assist.begin"),
    ] {
        let mut other = open_on(&rig, &d2, ch).await.unwrap();
        let e = other
            .call(m, json!({ "sessionId": sid }))
            .await
            .unwrap_err();
        assert_eq!(e.code, codes::SESSION_NOT_FOUND, "{m}");
        assert_eq!(e.message, format!("no session {sid}"));
        let none = other
            .call(m, json!({ "sessionId": "s_zzzzzzzz" }))
            .await
            .unwrap_err();
        assert_eq!(none.code, codes::SESSION_NOT_FOUND);
        // Its own session passes the checks: the screen opens; input needs it open
        // first; login help is served from task 12 on.
        let mut own = open_on(&rig, &d1, ch).await.unwrap();
        let r = own.call(m, json!({ "sessionId": sid })).await;
        match m {
            "screen.open" => assert_eq!(r.unwrap(), json!({})),
            "screen.input" => assert_eq!(r.unwrap_err().code, codes::INVALID_PARAMS),
            _ => assert_eq!(r.unwrap_err(), unknown_method(m)),
        }
    }
    // Input needs `screen.input`.
    grant(&rig, "laptop-2", &[Level::ScreenInput], false).await;
    let mut own = open_on(&rig, &d1, Channel::Screen).await.unwrap();
    assert_eq!(
        own.call("screen.input", json!({ "sessionId": sid }))
            .await
            .unwrap_err(),
        unknown_method("screen.input")
    );
    // Without the level the method is not there at all, whatever the session.
    assert_eq!(
        own.call("screen.input", json!({ "sessionId": "s_zzzzzzzz" }))
            .await
            .unwrap_err(),
        unknown_method("screen.input")
    );
}

#[tokio::test]
async fn allow_login_help_false_refuses_the_credential_channel() {
    let rig = Rig::with(
        Opts {
            check_binary: None,
            ..Opts::default()
        },
        Some("[remote]\nallow_login_help = false\n"),
    )
    .await;
    let d = device_with(
        &rig,
        "laptop-2",
        &[Level::Use, Level::ScreenView, Level::CredentialProvide],
    )
    .await;
    let e = open_on(&rig, &d, Channel::Credential).await.err().unwrap();
    assert_eq!(e.code, codes::RELAY_REFUSED);
    assert!(rig.audit().contains("login help is off"));
    // The screen still opens.
    open_on(&rig, &d, Channel::Screen)
        .await
        .unwrap()
        .close()
        .await;
}

#[tokio::test]
async fn ungrant_closes_open_streams_of_that_channel_within_10s() {
    let rig = Rig::new().await;
    let d = device_with(
        &rig,
        "laptop-2",
        &[Level::Use, Level::RecordingRead, Level::Confirm],
    )
    .await;
    let mut core = open_on(&rig, &d, Channel::Core).await.unwrap();
    let mut rec = open_on(&rig, &d, Channel::Recording).await.unwrap();
    rec.call("recording.list", json!({})).await.unwrap();
    let mut conf = confirm_stream(&rig, &d).await;
    // Taking `confirm` closes the confirm stream, with nothing sent on it.
    let t0 = std::time::Instant::now();
    grant(&rig, "laptop-2", &[Level::Confirm], false).await;
    let r = tokio::time::timeout(Duration::from_secs(10), conf.next_message())
        .await
        .expect("closed within 10 s");
    assert_eq!(r.unwrap_err().code, codes::RELAY_DISCONNECTED);
    assert!(t0.elapsed() < Duration::from_secs(10));
    // The others stay.
    rec.call("recording.list", json!({})).await.unwrap();
    core.call("session.list", json!({})).await.unwrap();
    // Taking `recording.read` closes the recording stream.
    grant(&rig, "laptop-2", &[Level::RecordingRead], false).await;
    let r = tokio::time::timeout(Duration::from_secs(10), rec.next_message()).await;
    assert_eq!(
        r.expect("closed within 10 s").unwrap_err().code,
        codes::RELAY_DISCONNECTED
    );
    core.call("session.list", json!({})).await.unwrap();
    assert!(rig.audit().contains("revoked"));
    // A new one is refused.
    assert!(open_on(&rig, &d, Channel::Recording).await.is_err());
}

/// Credit records (`0x10`) belong to the screen channel alone; the relay adds them up
/// without overflow.
#[tokio::test]
async fn credit_records_only_on_screen_and_capped() {
    let rig = Rig::new().await;
    let d = device_with(
        &rig,
        "laptop-2",
        &[
            Level::Use,
            Level::ScreenView,
            Level::Confirm,
            Level::RecordingRead,
        ],
    )
    .await;
    let mut s = open_on(&rig, &d, Channel::Screen).await.unwrap();
    s.send_credit(2).await.unwrap();
    s.send_credit(u32::MAX).await.unwrap();
    s.send_credit(u32::MAX).await.unwrap();
    let e = tokio::time::timeout(
        Duration::from_secs(5),
        s.call("screen.open", json!({ "sessionId": "s_zzzzzzzz" })),
    )
    .await
    .expect("the screen stream still answers")
    .unwrap_err();
    assert_eq!(e.code, codes::SESSION_NOT_FOUND);
    // This side does not seal credit on another channel …
    let mut r = open_on(&rig, &d, Channel::Recording).await.unwrap();
    assert!(r.send_credit(1).await.is_err());
    // … and a device that does anyway loses its stream.
    for ch in [Channel::Recording, Channel::Confirm, Channel::Core] {
        let mut raw = RawStream::open(&rig, &d, ch).await;
        raw.send_plain(&[0x10, 0, 0, 0, 1]).await;
        let mut line = br#"{"jsonrpc":"2.0","id":1,"method":"confirm.list","params":{}}"#.to_vec();
        line.insert(0, 0x00);
        raw.send_plain(&line).await;
        assert!(raw.closed_within(Duration::from_secs(5)).await, "{ch:?}");
    }
}

/// An end-to-end stream built by hand (`snow`), to send records the client never makes.
struct RawStream {
    ws: pegboard_remote::net::Ws,
    t: snow::TransportState,
}

impl RawStream {
    async fn open(rig: &Rig, m: &Member, ch: Channel) -> RawStream {
        use futures_util::{SinkExt, StreamExt};
        use pegboard_tunnel::channel::OpenPayload;
        use pegboard_tunnel::frame::ClientFrame;
        use tokio_tungstenite::tungstenite::Message;
        let mut st = m.state(Kind::Device).unwrap();
        let api = account::api_for(&m.home(), &m.store, &st).unwrap();
        let (v, _) = account::sync_log(&m.home(), &api, &mut st).await.unwrap();
        let relay_x = v.member(&rig.relay_id).unwrap().keys.x25519;
        let keys = m.store.load(Kind::Device, &rig.s.url).unwrap().unwrap();
        let secret = keys.x25519_secret();
        let mut hs = snow::Builder::new("Noise_IK_25519_ChaChaPoly_BLAKE2s".parse().unwrap())
            .prologue(b"pegboard-tunnel-v1")
            .unwrap()
            .local_private_key(&secret[..])
            .unwrap()
            .remote_public_key(&relay_x)
            .unwrap()
            .build_initiator()
            .unwrap();
        let open = OpenPayload {
            v: 1,
            channel: ch,
            device: st.me.clone(),
            head: st.head,
            client: pegboard_core::version().into(),
        };
        let mut m1 = vec![0u8; 2048];
        let n = hs
            .write_message(&serde_json::to_vec(&open).unwrap(), &mut m1)
            .unwrap();
        m1.truncate(n);
        let mut ws = api.tunnel_client(&rig.relay_id).await.unwrap();
        ws.send(Message::Binary(ClientFrame::Data(m1).encode().into()))
            .await
            .unwrap();
        let m2 = loop {
            match tokio::time::timeout(Duration::from_secs(5), ws.next())
                .await
                .unwrap()
            {
                Some(Ok(Message::Binary(b))) => match ClientFrame::decode(&b).unwrap() {
                    ClientFrame::Data(d) => break d,
                    other => panic!("{other:?}"),
                },
                Some(Ok(_)) => continue,
                other => panic!("{other:?}"),
            }
        };
        let mut buf = vec![0u8; 65535];
        hs.read_message(&m2, &mut buf).unwrap();
        RawStream {
            ws,
            t: hs.into_transport_mode().unwrap(),
        }
    }

    async fn send_plain(&mut self, plain: &[u8]) {
        use futures_util::SinkExt;
        use pegboard_tunnel::frame::ClientFrame;
        let mut rec = vec![0u8; plain.len() + 16];
        let n = self.t.write_message(plain, &mut rec).unwrap();
        rec.truncate(n);
        let _ = self
            .ws
            .send(tokio_tungstenite::tungstenite::Message::Binary(
                ClientFrame::Data(rec).encode().into(),
            ))
            .await;
    }

    /// Whether the relay ends the stream (no answer comes, the stream closes).
    async fn closed_within(&mut self, t: Duration) -> bool {
        use futures_util::StreamExt;
        use pegboard_tunnel::frame::ClientFrame;
        let until = tokio::time::Instant::now() + t;
        loop {
            match tokio::time::timeout_at(until, self.ws.next()).await {
                Err(_) => return false,
                Ok(Some(Ok(tokio_tungstenite::tungstenite::Message::Binary(b)))) => {
                    match ClientFrame::decode(&b) {
                        Ok(ClientFrame::Close { .. }) => return true,
                        Ok(ClientFrame::Data(_)) => return false,
                        _ => continue,
                    }
                }
                Ok(Some(Ok(_))) => continue,
                Ok(_) => return true,
            }
        }
    }
}

/// While a claim waits (the server hides the log's tail), the new channels are not served
/// either: open ones end, new ones are refused (design 3a-1).
#[tokio::test]
async fn new_channels_are_not_served_while_a_claim_waits() {
    let rig = Rig::new().await;
    let d = device_with(
        &rig,
        "laptop-2",
        &[Level::Use, Level::RecordingRead, Level::Confirm],
    )
    .await;
    let mut rec = open_on(&rig, &d, Channel::Recording).await.unwrap();
    rec.call("recording.list", json!({})).await.unwrap();
    let mut conf = confirm_stream(&rig, &d).await;
    let old = d.state(Kind::Device).unwrap().head;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), old.seq));
    let t = Member::new();
    pair(
        &rig.s,
        &rig.a,
        &t,
        Kind::Device,
        "tablet",
        &mut Ui::new(true),
    )
    .await
    .0
    .unwrap();
    // a shows the newer head and brings nothing: the relay waits for it.
    let mut c = rig.stream(&rig.a).await.unwrap();
    assert_eq!(
        c.call("session.list", json!({})).await.unwrap_err().code,
        codes::LOG_WITHHELD
    );
    // The open streams of the new channels end …
    for s in [&mut rec, &mut conf] {
        let r = tokio::time::timeout(Duration::from_secs(5), s.next_message()).await;
        assert!(r.expect("closed").is_err());
    }
    // … and new ones at the head the relay knows are refused.
    let st = d.state(Kind::Device).unwrap();
    let api = account::api_for(&d.home(), &d.store, &st).unwrap();
    let (entries, _) = api.log().await.unwrap();
    let v = pegboard_tunnel::log::replay(&st.root, &entries).unwrap();
    rig.fake.clear();
    for ch in [Channel::Recording, Channel::Confirm] {
        let e = Stream::open_channel(
            &api,
            &v,
            old,
            None,
            &rig.relay_id,
            pegboard_core::version(),
            ch,
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("{ch:?} opened"));
        assert_eq!(e.code, codes::LOG_WITHHELD, "{ch:?}");
    }
    assert!(rig.fake.methods().is_empty(), "{:?}", rig.fake.methods());
}

/// A device's confirm stream answers for that device's sessions only (review I-1): a
/// question of another device's session, or of the machine's own, has nobody at once, and an
/// upload would be refused before any file is copied.
#[tokio::test]
async fn a_confirm_stream_answers_only_for_its_devices_sessions() {
    let rig = Rig::new().await;
    let lv = [Level::Use, Level::Confirm];
    let d1 = device_with(&rig, "laptop-2", &lv).await;
    let d2 = device_with(&rig, "phone", &[Level::Use]).await;
    let s1 = session_of(&rig, &d1).await;
    let s2 = session_of(&rig, &d2).await;
    let mut c1 = confirm_stream(&rig, &d1).await;
    wait_responder(&rig.fake, &s1).await;
    // The relay subscribed for d1's sessions.
    assert!(rig.fake.seen.lock().unwrap().iter().any(
        |(m, p)| m == "confirm.subscribe" && *p == json!({ "origin": id_of(&d1).to_string() })
    ));
    for (sid, what) in [
        (s2["id"].as_str().unwrap(), "d2's"),
        ("s_localzzz", "a local"),
    ] {
        let id = SessionId(sid.to_owned());
        // What an upload looks at before it copies anything.
        assert!(!rig.fake.confirm.has_responder(&id, false), "{what}");
        let d = tokio::time::timeout(Duration::from_secs(2), ask(&rig.fake, sid))
            .await
            .unwrap_or_else(|_| panic!("{what} session's question waited"))
            .unwrap();
        assert_eq!(d.outcome, ConfirmOutcome::NoResponder, "{what}");
    }
    assert!(next_within(&mut c1, Duration::from_millis(300))
        .await
        .is_none());
    // d1's own still reaches it.
    let q = ask(&rig.fake, s1["id"].as_str().unwrap());
    let n = next_within(&mut c1, Duration::from_secs(5)).await.unwrap();
    assert_eq!(n["params"]["sessionId"], s1["id"]);
    assert!(!q.is_finished());
}

/// A device has one confirm stream on the relay (a new one replaces the old), so however
/// many it opens, the daemon's subscriptions stay for the others (review I-1).
#[tokio::test]
async fn one_device_cannot_use_up_the_confirm_subscriptions() {
    let rig = Rig::new().await;
    let lv = [Level::Use, Level::Confirm];
    let d1 = device_with(&rig, "laptop-2", &lv).await;
    let d2 = device_with(&rig, "phone", &lv).await;
    let s2 = session_of(&rig, &d2).await;
    let mut first = confirm_stream(&rig, &d1).await;
    let mut later = Vec::new();
    for _ in 0..12 {
        later.push(confirm_stream(&rig, &d1).await);
    }
    // The first was replaced: closed.
    let closed = tokio::time::timeout(Duration::from_secs(5), first.next_message()).await;
    assert!(
        matches!(closed, Ok(Err(_))),
        "the replaced stream is still open"
    );
    // The machine's own subscribers still get all their places.
    let own: Vec<_> = (0..pegboard_core::confirm::MAX_SUBSCRIBERS)
        .map(|_| rig.fake.confirm.subscribe().expect("a local subscriber"))
        .collect();
    // And another device still gets its own, and its questions.
    let mut c2 = confirm_stream(&rig, &d2).await;
    wait_responder(&rig.fake, &s2).await;
    let q = ask(&rig.fake, s2["id"].as_str().unwrap());
    let n = next_within(&mut c2, Duration::from_secs(5)).await.unwrap();
    assert_eq!(n["params"]["sessionId"], s2["id"]);
    // The newest of d1's streams is the one served.
    let last = later.last_mut().unwrap();
    let v = last.call("confirm.list", json!({})).await.unwrap();
    assert_eq!(v, json!({ "pending": [] }));
    drop((own, q));
}

/// A new confirm stream that cannot subscribe does not take the device's place: the stream
/// it would replace keeps being served (recheck of the task 8 review).
#[tokio::test]
async fn a_new_confirm_stream_that_cannot_subscribe_leaves_the_old_one() {
    let rig = Rig::new().await;
    let lv = [Level::Use, Level::Confirm];
    let d1 = device_with(&rig, "laptop-2", &lv).await;
    let s1 = session_of(&rig, &d1).await;
    let mut old = confirm_stream(&rig, &d1).await;
    wait_responder(&rig.fake, &s1).await;
    // The daemon refuses a new subscription (its places taken, or it is restarting).
    *rig.fake.refuse_confirm_subscribe.lock().unwrap() = true;
    let mut new = open_on(&rig, &d1, Channel::Confirm).await.unwrap();
    assert!(
        new.call("confirm.list", json!({})).await.is_err(),
        "the new stream was served"
    );
    // The old stream is still d1's: open, and told of d1's questions.
    let v = old.call("confirm.list", json!({})).await.unwrap();
    assert_eq!(v, json!({ "pending": [] }));
    let q = ask(&rig.fake, s1["id"].as_str().unwrap());
    let n = next_within(&mut old, Duration::from_secs(5)).await.unwrap();
    assert_eq!(n["params"]["sessionId"], s1["id"]);
    drop(q);
}

/// The relay keeps its own limit of a device's streams (the server's may not hold, review
/// M-8): one device cannot fill the relay's places during handshakes.
#[tokio::test]
async fn one_device_holds_at_most_16_streams_on_the_relay() {
    let rig = Rig::new().await;
    *rig.s.app.hostile.no_device_limit.lock().unwrap() = true;
    let d1 = device_with(&rig, "laptop-2", &[Level::RecordingRead]).await;
    let d2 = device_with(&rig, "phone", &[Level::RecordingRead]).await;
    let mut held = Vec::new();
    for i in 0..16 {
        held.push(
            open_on(&rig, &d1, Channel::Recording)
                .await
                .unwrap_or_else(|e| panic!("stream {i}: {e:?}")),
        );
    }
    let e = open_on(&rig, &d1, Channel::Recording)
        .await
        .err()
        .expect("a 17th stream of one device is refused");
    assert_eq!(e.code, codes::RELAY_REFUSED, "{e:?}");
    assert!(rig.audit().contains("too many streams of this device"));
    // Another device still opens.
    assert!(open_on(&rig, &d2, Channel::Recording).await.is_ok());
}

// ---- the screen channel (phase 5 task 10) ----

/// Reads a stream until the answer to request `id`; the notices that came first with it.
async fn answer_of(s: &mut Stream, id: u64) -> (Result<Value, RpcError>, Vec<Value>) {
    let mut notices = Vec::new();
    loop {
        let m = tokio::time::timeout(Duration::from_secs(10), s.next_message())
            .await
            .expect("an answer within 10 s")
            .expect("the stream is open");
        if m.get("method").is_some() {
            notices.push(m);
            continue;
        }
        assert_eq!(m["id"], id, "{m}");
        let r = match m.get("error").filter(|e| !e.is_null()) {
            Some(e) => Err(serde_json::from_value(e.clone()).unwrap()),
            None => Ok(m["result"].clone()),
        };
        return (r, notices);
    }
}

async fn ask_screen(s: &mut Stream, method: &str, params: Value) -> Result<Value, RpcError> {
    let id = s.send_request(method, params).await.unwrap();
    answer_of(s, id).await.0
}

/// A screen stream of `m` showing session `sid`.
async fn screen_of(rig: &Rig, m: &Member, sid: &str) -> Stream {
    let mut s = open_on(rig, m, Channel::Screen).await.unwrap();
    assert_eq!(
        ask_screen(&mut s, "screen.open", json!({ "sessionId": sid }))
            .await
            .unwrap(),
        json!({})
    );
    s
}

fn push(fake: &Fake) -> usize {
    fake.casts.push(&tiny_jpeg(1280, 800), 640.0, 400.0)
}

/// Feeds frames until the relay asked its daemon for them (the screencast is open).
async fn cast_open(fake: &Fake) {
    for _ in 0..500 {
        if push(fake) > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the relay did not ask for the screen");
}

/// The `screen.frame` notices that came within `t`, frames pushed meanwhile.
async fn frames_within(fake: &Fake, s: &mut Stream, t: Duration) -> Vec<Value> {
    let deadline = tokio::time::Instant::now() + t;
    let mut got = Vec::new();
    let reading = async {
        while let Ok(Ok(m)) = tokio::time::timeout_at(deadline, s.next_message()).await {
            if m["method"] == "screen.frame" {
                got.push(m["params"].clone());
            }
        }
    };
    let feeding = async {
        while tokio::time::Instant::now() < deadline {
            push(fake);
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    };
    tokio::join!(reading, feeding);
    got
}

/// Frames go to the device only against its credit (`0x10`): none without, one a credit.
#[tokio::test]
async fn screen_frames_flow_only_with_credit() {
    let rig = Rig::new().await;
    let d = device_with(&rig, "laptop-2", &[Level::Use, Level::ScreenView]).await;
    let info = session_of(&rig, &d).await;
    let sid = info["id"].as_str().unwrap();
    let mut s = screen_of(&rig, &d, sid).await;
    cast_open(&rig.fake).await;
    // No credit: frames come to the relay, none to the device.
    let none = frames_within(&rig.fake, &mut s, Duration::from_millis(1200)).await;
    assert!(none.is_empty(), "{} frames without credit", none.len());
    assert!(
        rig.fake.methods().iter().any(|m| m == "screen.next"),
        "the relay asked for frames meanwhile"
    );
    // Two credits: two frames, then none.
    s.send_credit(2).await.unwrap();
    let two = frames_within(&rig.fake, &mut s, Duration::from_millis(1500)).await;
    assert_eq!(two.len(), 2, "{two:?}");
    let f = &two[0];
    assert_eq!((f["w"].clone(), f["h"].clone()), (json!(1280), json!(800)));
    assert_eq!(f["targetId"], FAKE_TARGET);
    let jpeg = data_encoding::BASE64
        .decode(f["jpeg"].as_str().unwrap().as_bytes())
        .unwrap();
    assert_eq!(jpeg, tiny_jpeg(1280, 800));
    assert!(two[1]["seq"].as_u64() > two[0]["seq"].as_u64());
    let more = frames_within(&rig.fake, &mut s, Duration::from_millis(1000)).await;
    assert!(more.is_empty(), "{} frames past the credit", more.len());
    // One more credit: one more frame.
    s.send_credit(1).await.unwrap();
    let one = frames_within(&rig.fake, &mut s, Duration::from_millis(1000)).await;
    assert_eq!(one.len(), 1);
    assert!(one[0]["seq"].as_u64() > two[1]["seq"].as_u64());
}

/// Without `screen.input`, control and input are not there (as unknown methods) and never
/// reach the daemon; with it, input still needs control on.
#[tokio::test]
async fn input_without_screen_input_level_is_refused() {
    let rig = Rig::new().await;
    let d = device_with(&rig, "laptop-2", &[Level::Use, Level::ScreenView]).await;
    let info = session_of(&rig, &d).await;
    let sid = info["id"].as_str().unwrap();
    let mut s = screen_of(&rig, &d, sid).await;
    cast_open(&rig.fake).await;
    let click = json!([{ "type": "click", "x": 10, "y": 10 }]);
    for (m, p) in [
        ("screen.control", json!({ "on": true })),
        ("screen.control", json!({ "sessionId": sid, "on": true })),
        ("screen.input", json!({ "events": click })),
        ("screen.input", json!({ "sessionId": sid, "events": click })),
    ] {
        assert_eq!(
            ask_screen(&mut s, m, p).await.unwrap_err(),
            unknown_method(m)
        );
    }
    let methods = rig.fake.methods();
    assert!(
        !methods
            .iter()
            .any(|m| m == "screen.control" || m == "screen.input"),
        "{methods:?}"
    );
    let id = SessionId(sid.into());
    assert!(!rig.fake.screen.control.is_on(&id));
    assert!(rig
        .fake
        .casts
        .sent_of("Input.dispatchMouseEvent")
        .is_empty());
    // With the level, input still needs control on (the daemon says so).
    grant(&rig, "laptop-2", &[Level::ScreenInput], true).await;
    let mut s2 = screen_of(&rig, &d, sid).await;
    let e = ask_screen(&mut s2, "screen.input", json!({ "events": click }))
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::CONTROL_OFF);
    assert!(rig
        .fake
        .casts
        .sent_of("Input.dispatchMouseEvent")
        .is_empty());
    // Another device's session is no session, also for control.
    let other = device_with(
        &rig,
        "phone",
        &[Level::Use, Level::ScreenView, Level::ScreenInput],
    )
    .await;
    let mut o = open_on(&rig, &other, Channel::Screen).await.unwrap();
    let e = ask_screen(
        &mut o,
        "screen.control",
        json!({ "sessionId": sid, "on": true }),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, codes::SESSION_NOT_FOUND);
    assert!(!rig.fake.screen.control.is_on(&id));
}

/// Control from a device pauses the agent of that session (`human_control` on its
/// commands); a person's clicks reach the tab and are logged with the device; when the
/// stream ends the relay turns control off at once, and the agent goes on.
#[tokio::test]
async fn control_pauses_the_agent_and_ends_with_the_stream() {
    let rig = Rig::new().await;
    let d = device_with(
        &rig,
        "laptop-2",
        &[Level::Use, Level::ScreenView, Level::ScreenInput],
    )
    .await;
    let info = session_of(&rig, &d).await;
    let (sid, tok) = (
        info["id"].as_str().unwrap().to_string(),
        info["token"].clone(),
    );
    let id = SessionId(sid.clone());
    let exec = json!({ "sessionId": sid, "argv": ["get", "url"], "token": tok, "timeoutMs": 1000 });
    let mut core = open_on(&rig, &d, Channel::Core).await.unwrap();
    core.call("command.exec", exec.clone()).await.unwrap();

    let mut s = screen_of(&rig, &d, &sid).await;
    cast_open(&rig.fake).await;
    s.send_credit(2).await.unwrap();
    assert!(
        !frames_within(&rig.fake, &mut s, Duration::from_millis(500))
            .await
            .is_empty()
    );
    let on = ask_screen(&mut s, "screen.control", json!({ "on": true }))
        .await
        .unwrap();
    assert_eq!(on["on"], true);
    assert!(rig.fake.screen.control.is_on(&id));
    let e = core.call("command.exec", exec.clone()).await.unwrap_err();
    assert_eq!(e.code, codes::HUMAN_CONTROL);
    // A click in the frame's pixels lands at the page's CSS pixels; the log names the
    // device the channel proved.
    let r = ask_screen(
        &mut s,
        "screen.input",
        json!({ "events": [{ "type": "click", "x": 640, "y": 400 }] }),
    )
    .await
    .unwrap();
    assert_eq!(r["logged"], 1);
    let pressed = rig.fake.casts.sent_of("Input.dispatchMouseEvent");
    assert_eq!(
        (pressed[0]["x"].clone(), pressed[0]["y"].clone()),
        (json!(320.0), json!(200.0))
    );
    let human = rig.fake.human.lock().unwrap().clone();
    assert_eq!(human.len(), 1);
    assert_eq!(
        (human[0].0.as_str(), human[0].1.as_str()),
        (sid.as_str(), FAKE_TARGET)
    );
    assert_eq!(human[0].2.device, id_of(&d).to_string());
    // A device cannot name another device for the log.
    let seen = rig.fake.seen.lock().unwrap().clone();
    let passed = seen
        .iter()
        .rev()
        .find(|(m, _)| m == "screen.input")
        .unwrap();
    assert_eq!(
        passed.1.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["device", "events", "sessionId"]
    );

    // The stream ends: control ends with it (not only when the lease runs out).
    s.close().await;
    let t0 = std::time::Instant::now();
    while rig.fake.screen.control.is_on(&id) {
        assert!(
            t0.elapsed() < Duration::from_secs(3),
            "control outlived its stream"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    core.call("command.exec", exec).await.unwrap();
    assert!(rig.audit().contains("screen.control.off"));
}

/// What a person types is in no output on the way: not the relay's audit, not an error,
/// not the daemon's log of the input.
#[tokio::test]
async fn screen_input_key_text_is_in_no_output() {
    let secret = "s3cr3t-Pa55w0rd-9f8e";
    let rig = Rig::new().await;
    let d = device_with(
        &rig,
        "laptop-2",
        &[Level::Use, Level::ScreenView, Level::ScreenInput],
    )
    .await;
    let info = session_of(&rig, &d).await;
    let sid = info["id"].as_str().unwrap().to_string();
    let mut s = screen_of(&rig, &d, &sid).await;
    cast_open(&rig.fake).await;
    s.send_credit(1).await.unwrap();
    assert!(
        !frames_within(&rig.fake, &mut s, Duration::from_millis(500))
            .await
            .is_empty()
    );
    ask_screen(&mut s, "screen.control", json!({ "on": true }))
        .await
        .unwrap();
    let mut events = Vec::new();
    for c in secret.chars() {
        events.push(json!({ "type": "keydown", "key": c.to_string(), "code": "KeyA", "text": c.to_string() }));
        events.push(json!({ "type": "keyup", "key": c.to_string(), "code": "KeyA" }));
    }
    ask_screen(&mut s, "screen.input", json!({ "events": events }))
        .await
        .unwrap();
    // Too long as one key's text: refused without quoting it.
    let e = ask_screen(
        &mut s,
        "screen.input",
        json!({ "events": [{ "type": "keydown", "key": "a", "code": "KeyA", "text": secret }] }),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    assert!(!format!("{e:?}").contains("s3cr3t"), "{e:?}");
    // Not on the channel's list: refused as unknown, nothing quoted.
    let e = ask_screen(&mut s, "screen.type", json!({ "text": secret }))
        .await
        .unwrap_err();
    assert_eq!(e, unknown_method("screen.type"));
    s.close().await;
    let audit = rig.audit();
    assert!(audit.contains("screen.input"), "the input call is audited");
    assert!(!audit.contains("s3cr3t"), "{audit}");
    let logged = format!("{:?}", rig.fake.human.lock().unwrap());
    assert!(!logged.contains("s3cr3t"), "{logged}");
    assert!(logged.contains("Keys"), "{logged}");
    // The relay's own files hold none either.
    for entry in walk(&rig.relay.home()) {
        let bytes = std::fs::read(&entry).unwrap_or_default();
        assert!(
            !String::from_utf8_lossy(&bytes).contains("s3cr3t"),
            "{}",
            entry.display()
        );
    }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// Each `screen` stream keeps a daemon socket connection asking for frames: a device holds
/// two at once, the relay four (design 3a-88); over that the stream is refused (`busy`).
#[tokio::test]
async fn screen_streams_are_capped_per_device_and_relay() {
    let rig = Rig::new().await;
    let lv = [Level::Use, Level::ScreenView];
    let d1 = device_with(&rig, "laptop-2", &lv).await;
    let d2 = device_with(&rig, "phone", &lv).await;
    let d3 = device_with(&rig, "tablet", &lv).await;
    let mut held = Vec::new();
    for _ in 0..2 {
        held.push(open_on(&rig, &d1, Channel::Screen).await.unwrap());
    }
    let e = open_on(&rig, &d1, Channel::Screen)
        .await
        .err()
        .expect("a third screen stream of one device is refused");
    assert_eq!(e.code, codes::RELAY_REFUSED, "{e:?}");
    assert!(rig
        .audit()
        .contains("too many screen streams of this device"));
    // Other channels of that device still open.
    open_on(&rig, &d1, Channel::Core)
        .await
        .unwrap()
        .close()
        .await;
    for _ in 0..2 {
        held.push(open_on(&rig, &d2, Channel::Screen).await.unwrap());
    }
    let e = open_on(&rig, &d3, Channel::Screen)
        .await
        .err()
        .expect("a fifth screen stream on the relay is refused");
    assert_eq!(e.code, codes::RELAY_REFUSED, "{e:?}");
    assert!(rig.audit().contains("too many screen streams\""));
    // A closed one frees its place.
    held.pop().unwrap().close().await;
    let mut opened = None;
    for _ in 0..100 {
        if let Ok(s) = open_on(&rig, &d3, Channel::Screen).await {
            opened = Some(s);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(opened.is_some(), "the freed place is taken again");
}

/// A viewing device that goes silent loses its stream, and the control it turned on, after
/// the idle limit, although the daemon keeps answering the relay's polls with frames; a
/// device that keeps sending credit keeps its stream.
#[tokio::test]
async fn a_silent_screen_device_loses_control_after_the_idle_limit() {
    let rig = Rig::with(
        Opts {
            check_binary: None,
            stream_idle: Duration::from_millis(1500),
            ..Opts::default()
        },
        None,
    )
    .await;
    let d = device_with(
        &rig,
        "laptop-2",
        &[Level::Use, Level::ScreenView, Level::ScreenInput],
    )
    .await;
    let info = session_of(&rig, &d).await;
    let sid = info["id"].as_str().unwrap().to_string();
    let id = SessionId(sid.clone());

    // Sends credit every 300 ms for 3 s: still open, control still on.
    let mut s = screen_of(&rig, &d, &sid).await;
    cast_open(&rig.fake).await;
    ask_screen(&mut s, "screen.control", json!({ "on": true }))
        .await
        .unwrap();
    for _ in 0..10 {
        push(&rig.fake);
        s.send_credit(1).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(rig.fake.screen.control.is_on(&id));
    assert!(!rig.audit().contains("screen.control.off"));

    // Silent from here; the daemon's frames keep the relay's polls answered.
    let t0 = std::time::Instant::now();
    while rig.fake.screen.control.is_on(&id) {
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "a silent device kept control"
        );
        push(&rig.fake);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let audit = rig.audit();
    assert!(
        audit.contains("screen.control.off") && audit.contains("idle"),
        "{audit}"
    );
}

/// `screen.input` may name the tab of the frame the device shows: the relay checks it as a
/// tab's id and passes it on, and the daemon refuses the input when its screen shows
/// another tab (design 3a-98).
#[tokio::test]
async fn screen_input_carries_the_tab_the_device_sees() {
    let rig = Rig::new().await;
    let d = device_with(
        &rig,
        "laptop-2",
        &[Level::Use, Level::ScreenView, Level::ScreenInput],
    )
    .await;
    let info = session_of(&rig, &d).await;
    let sid = info["id"].as_str().unwrap().to_string();
    let mut s = screen_of(&rig, &d, &sid).await;
    cast_open(&rig.fake).await;
    ask_screen(&mut s, "screen.control", json!({ "on": true }))
        .await
        .unwrap();
    let click = |target: Value| json!({ "targetId": target, "events": [{ "type": "click", "x": 640, "y": 400 }] });
    let passed = || {
        rig.fake
            .seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == "screen.input")
            .map(|(_, p)| p.clone())
            .collect::<Vec<_>>()
    };
    // The tab shown: passed on with it, and taken.
    let r = ask_screen(&mut s, "screen.input", click(json!(FAKE_TARGET)))
        .await
        .unwrap();
    assert_eq!(r["logged"], 1);
    assert_eq!(passed().last().unwrap()["targetId"], FAKE_TARGET);
    // Another tab: the daemon refuses it, nothing is pressed.
    let pressed = rig.fake.casts.sent_of("Input.dispatchMouseEvent").len();
    let e = ask_screen(
        &mut s,
        "screen.input",
        click(json!("FEDCBA9876543210FEDCBA9876543210")),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, codes::TAB_GONE);
    assert_eq!(
        rig.fake.casts.sent_of("Input.dispatchMouseEvent").len(),
        pressed
    );
    // Not a tab's id: refused by the relay, never at the daemon.
    let n = passed().len();
    for bad in [json!("../x"), json!(7), json!("A".repeat(65))] {
        let e = ask_screen(&mut s, "screen.input", click(bad.clone()))
            .await
            .unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS, "{bad}");
    }
    assert_eq!(passed().len(), n);
}
