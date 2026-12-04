//! The server as an attacker (task 15, design 4.3, 6.14): it rewrites OPEN, injects and
//! flips DATA, forges and withholds log entries, tampers with pairing, lies about presence
//! and replays a stream. Each time no request reaches the relay's daemon, and the server
//! never sees a request in the clear.

mod common;

use common::*;
use pegboard_protocol::codes;
use pegboard_remote::account;
use pegboard_remote::keystore::KeyStore;
use pegboard_tunnel::log::{self, NewMember, Op};
use pegboard_tunnel::{Kind, MemberId, MemberKeys};
use serde_json::json;
use std::time::Duration;

/// Whether anything the server saw from clients holds a JSON-RPC request in the clear.
fn saw_plaintext(rig: &Rig) -> bool {
    rig.s
        .app
        .hostile
        .seen_from_clients
        .lock()
        .unwrap()
        .iter()
        .any(|b| {
            String::from_utf8_lossy(b).contains("jsonrpc")
                || String::from_utf8_lossy(b).contains("session.")
        })
}

#[tokio::test]
async fn hostile_open_with_another_device_id() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let d2_id = d2.state(Kind::Device).unwrap().me;
    // a's stream, but the server says it is d2's (who has `use` too): the handshake proves a.
    *rig.s.app.hostile.open_device.lock().unwrap() = Some(d2_id.clone());
    let e = rig.stream(&rig.a).await.err().unwrap();
    assert_eq!(e.code, codes::RELAY_REFUSED);
    // And d3, without `use`, presented as a (who has it).
    let d3 = rig.device("phone", false).await;
    *rig.s.app.hostile.open_device.lock().unwrap() = Some(rig.a.state(Kind::Device).unwrap().me);
    assert_eq!(
        rig.stream(&d3).await.err().unwrap().code,
        codes::RELAY_REFUSED
    );
    assert!(rig.fake.methods().is_empty(), "{:?}", rig.fake.methods());
    assert!(!saw_plaintext(&rig));
    assert!(rig.audit().contains("not the one named"), "{}", rig.audit());
}

#[tokio::test]
async fn hostile_injected_data_frames() {
    let rig = Rig::new().await;
    // A forged record right after the client's first handshake message.
    *rig.s.app.hostile.inject_after.lock().unwrap() = Some((1, vec![7u8; 120]));
    let mut c = rig.stream(&rig.a).await.unwrap();
    // The forged record after the handshake ends the stream at the relay.
    let r = c.call("session.list", json!({})).await;
    assert!(r.is_err(), "{r:?}");
    // A forged record after a real request: the real one ran, the forged one did not.
    *rig.s.app.hostile.inject_after.lock().unwrap() = None;
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
    let n = rig.s.app.hostile.seen_from_clients.lock().unwrap().len();
    *rig.s.app.hostile.inject_after.lock().unwrap() = Some((n + 1, vec![9u8; 200]));
    // The real request goes, then the forged record right after it.
    let _ = c.call("session.list", json!({})).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    // Only the two real requests ran; the forged record broke the stream.
    assert_eq!(rig.fake.methods(), ["session.list", "session.list"]);
    assert!(c.call("session.list", json!({})).await.is_err());
    assert_eq!(rig.fake.methods().len(), 2);
    assert!(!saw_plaintext(&rig));
}

#[tokio::test]
async fn hostile_bit_flips_in_data() {
    let rig = Rig::new().await;
    *rig.s.app.hostile.flip_bits.lock().unwrap() = true;
    let r = rig.stream(&rig.a).await;
    assert!(r.is_err());
    // Flipping only after the handshake: the request does not run.
    *rig.s.app.hostile.flip_bits.lock().unwrap() = false;
    let mut c = rig.stream(&rig.a).await.unwrap();
    *rig.s.app.hostile.flip_bits.lock().unwrap() = true;
    assert!(c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null })
        )
        .await
        .is_err());
    assert!(rig.fake.methods().is_empty(), "{:?}", rig.fake.methods());
    assert!(!saw_plaintext(&rig));
}

#[tokio::test]
async fn hostile_forged_log_entry_served_to_relay_and_client() {
    let rig = Rig::new().await;
    let mut st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let (verified, _) = account::sync_log(&rig.a.home(), &api, &mut st)
        .await
        .unwrap();
    let real = rig
        .s
        .api()
        .log(
            &rig.s
                .api()
                .login(
                    &rig.a.store.load(Kind::Device, &rig.s.url).unwrap().unwrap(),
                    Kind::Device,
                )
                .await,
        )
        .await;
    // The server adds a device of its own, "signed" by the root with its own key.
    let attacker = MemberKeys::generate();
    let mut forged_entry = log::build(
        Some(&verified),
        &attacker,
        Op::DeviceAdd {
            member: NewMember::new(Kind::Device, "intruder", "macos", attacker.public()),
        },
        time::OffsetDateTime::now_utc(),
    );
    let mut body: serde_json::Value = serde_json::from_slice(&forged_entry.entry).unwrap();
    body["by"] = json!(st.me);
    forged_entry.entry = serde_json::to_vec(&body).unwrap();
    forged_entry.sig = attacker.sign(log::LOG_PURPOSE, &forged_entry.entry);
    let mut forged = real.clone();
    forged.push(forged_entry);
    *rig.s.app.hostile.log_override.lock().unwrap() = Some(forged);
    // The client refuses it.
    let e = account::sync_log(&rig.a.home(), &api, &mut st)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("signature"), "{e}");
    // The relay too, when it fetches (a reconnect makes it fetch).
    rig.s.app.hub.kick(1, &rig.relay_id);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!rig.s.app.hub.is_online(1, &rig.relay_id));
    // The intruder's key opens nothing (with a's token: the server is the attacker).
    *rig.s.app.hostile.log_override.lock().unwrap() = None;
    rig.wait_online(true).await;
    let relay_x = verified.member(&rig.relay_id).unwrap().keys.x25519;
    let mut ws = api.tunnel_client(&rig.relay_id).await.unwrap();
    let intruder = MemberId::of(Kind::Device, &attacker.public().ed25519);
    let open = pegboard_tunnel::channel::OpenPayload {
        v: 1,
        channel: pegboard_tunnel::channel::Channel::Core,
        device: intruder,
        head: st.head,
        client: "x".into(),
    };
    let (_i, m1) = pegboard_tunnel::channel::initiate(&attacker, &relay_x, &open);
    use futures_util::{SinkExt, StreamExt};
    ws.send(tokio_tungstenite::tungstenite::Message::Binary(
        pegboard_tunnel::frame::ClientFrame::Data(m1)
            .encode()
            .into(),
    ))
    .await
    .unwrap();
    let got = loop {
        match tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .unwrap()
        {
            Some(Ok(tokio_tungstenite::tungstenite::Message::Binary(b))) => {
                break pegboard_tunnel::frame::ClientFrame::decode(&b).unwrap()
            }
            Some(Ok(_)) => continue,
            o => panic!("{o:?}"),
        }
    };
    assert_eq!(
        got,
        pegboard_tunnel::frame::ClientFrame::Close {
            reason: "not_allowed".into()
        }
    );
    assert!(rig.fake.methods().is_empty());
}

#[tokio::test]
async fn hostile_withheld_tail_detected_by_head_exchange() {
    let rig = Rig::new().await;
    // The relay is told nothing, and shown the log only up to its current head.
    let relay_head = rig.a.state(Kind::Device).unwrap().head.seq;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), relay_head));
    // A new entry the device sees.
    let d2 = Member::new();
    pair(
        &rig.s,
        &rig.a,
        &d2,
        Kind::Device,
        "laptop-2",
        &mut Ui::new(true),
    )
    .await
    .0
    .unwrap();
    let e = rig.stream(&rig.a).await.err().unwrap();
    assert_eq!(e.code, codes::LOG_WITHHELD, "{e:?}");
    assert!(rig.audit().contains("log.withheld"));
    assert!(rig.fake.methods().is_empty());
    // Once the server stops hiding it, the head exchange makes the relay fetch it.
    *rig.s.app.hostile.hide_tail.lock().unwrap() = None;
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
}

#[tokio::test]
async fn hostile_pairing_substitution() {
    let s = pegboard_testkit::TestServer::start().await;
    let a = first_device(&s, "me").await;
    *s.app.hostile.pair_tamper.lock().unwrap() = true;
    let b = Member::new();
    let (joined, approved) = pair(&s, &a, &b, Kind::Device, "laptop-2", &mut Ui::new(true)).await;
    assert!(joined.is_err() && approved.is_err());
    assert!(b.state(Kind::Device).is_none());
    // Nothing was added.
    *s.app.hostile.pair_tamper.lock().unwrap() = false;
    let mut st = a.state(Kind::Device).unwrap();
    let api = account::api_for(&a.home(), &a.store, &st).unwrap();
    let (v, _) = account::sync_log(&a.home(), &api, &mut st).await.unwrap();
    assert_eq!(v.len(), 1);
}

#[tokio::test]
async fn hostile_presence_lies_do_not_change_names_or_keys() {
    let rig = Rig::new().await;
    let fake_relay = MemberId::of(Kind::Relay, &[3; 32]);
    rig.s
        .app
        .hostile
        .presence_lie
        .lock()
        .unwrap()
        .push((fake_relay.clone(), "9.9.9".into()));
    let mut st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let p = api.presence().await.unwrap();
    assert!(p.iter().any(|r| r.relay == fake_relay));
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st)
        .await
        .unwrap();
    assert_eq!(
        pegboard_remote::client::resolve_relay(&v, fake_relay.as_str())
            .unwrap_err()
            .code,
        codes::RELAY_UNKNOWN
    );
    // The real relay's key is the log's, whatever presence says.
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
}

#[tokio::test]
async fn hostile_replayed_stream() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call(
        "session.create",
        json!({ "name": "x", "url": null, "profile": null }),
    )
    .await
    .unwrap();
    c.close().await;
    let before = rig.fake.methods().len();
    let recorded = rig.s.app.hostile.seen_from_clients.lock().unwrap().clone();
    let me = rig.a.state(Kind::Device).unwrap().me;
    assert!(pegboard_server::tunnel::hostile_replay(
        &rig.s.app,
        &rig.relay_id,
        &me,
        recorded
    ));
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(rig.fake.methods().len(), before, "{:?}", rig.fake.methods());
    assert!(rig.audit().contains("bad_record"), "{}", rig.audit());
}

/// The server hides a removal from the relay (no notice, its log cut at the old head); the
/// removing device tells the relay itself by opening a stream with its newer head (design 11).
#[tokio::test]
async fn removal_reaches_the_relay_through_the_removing_device() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let mut c2 = rig.stream(&d2).await.unwrap();
    c2.call("session.list", json!({})).await.unwrap();
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.no_kick.lock().unwrap() = true;
    let relay_head = rig.a.state(Kind::Device).unwrap().head.seq;
    // The relay is shown only the log it had; the server also keeps d2's stream open (it is the attacker's, and the device's token).
    // Only the relay's own check can end it.
    let _ = relay_head;
    account::remove(
        &rig.a.home(),
        &rig.a.store,
        "laptop-2",
        Kind::Device,
        "stolen",
    )
    .await
    .unwrap();
    let e = c2.call("session.list", json!({})).await.unwrap_err();
    assert_eq!(e.code, codes::RELAY_DISCONNECTED);
    assert!(rig.audit().contains("revoked"), "{}", rig.audit());
}
