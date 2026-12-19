//! The server as an attacker (phase 4 design, "위협과 대응", "시험"): it rewrites OPEN, injects and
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
    // A device that only shows its newer head: the relay serves nothing on that stream.
    let mut c = rig.stream(&rig.a).await.unwrap();
    let e = c.call("session.list", json!({})).await.unwrap_err();
    assert_eq!(e.code, codes::LOG_WITHHELD, "{e:?}");
    assert!(rig.audit().contains("log.withheld"));
    assert!(rig.audit().contains("relay.stale"));
    assert!(rig.fake.methods().is_empty());
    // A device that brings the entries: the relay verifies them itself and serves again,
    // although the server still hides them.
    let mut c = rig.stream_bringing(&rig.a).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
    assert!(rig.audit().contains("log.brought"), "{}", rig.audit());
    c.close().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
    // Entries come only on the stream that made the claim: on another, the stream ends.
    let (_, entries) = rig.verified_entries(&rig.a).await;
    let e = c
        .call(
            pegboard_remote::client::LOG_METHOD,
            json!({ "entries": &entries[entries.len() - 1..] }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::RELAY_DISCONNECTED, "{e:?}");
}

/// A live device shows a head the relay cannot get: every other stream ends and new ones
/// are refused until the relay's verified log reaches that head (fail closed).
#[tokio::test]
async fn hostile_unverifiable_head_fails_closed() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let phone = rig.device("phone", false).await;
    let mut c2 = rig.stream(&d2).await.unwrap();
    c2.call("session.list", json!({})).await.unwrap();
    let old = rig.a.state(Kind::Device).unwrap().head;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), old.seq));
    let d3 = Member::new();
    pair(
        &rig.s,
        &rig.a,
        &d3,
        Kind::Device,
        "tablet",
        &mut Ui::new(true),
    )
    .await
    .0
    .unwrap();
    // A device the relay knows, without `use`, showing the newer head cannot make it wait.
    assert_eq!(
        rig.stream(&phone).await.err().unwrap().code,
        codes::RELAY_REFUSED
    );
    c2.call("session.list", json!({})).await.unwrap();
    let served = rig.fake.methods().len();
    // a claims the newer head and brings nothing.
    let mut c = rig.stream(&rig.a).await.unwrap();
    assert_eq!(
        c.call("session.list", json!({})).await.unwrap_err().code,
        codes::LOG_WITHHELD
    );
    // d2's open stream was ended (by the relay, before d2 asked anything), and a new one
    // serves nothing either.
    assert!(rig.audit().contains("fail_closed"), "{}", rig.audit());
    assert!(c2.call("session.list", json!({})).await.is_err());
    let mut c2 = rig.stream(&d2).await.unwrap();
    assert_eq!(
        c2.call("session.list", json!({})).await.unwrap_err().code,
        codes::LOG_WITHHELD
    );
    // The relay fetching the (still cut) log again does not end the wait.
    *rig.s.app.hub.no_notices.lock().unwrap() = false;
    let seq = rig.a.state(Kind::Device).unwrap().head.seq;
    rig.s.app.hub.log_updated(1, seq);
    tokio::time::sleep(Duration::from_millis(500)).await;
    // A stream showing the relay's own (old) head is refused outright.
    let st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let mut st2 = st.clone();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st2)
        .await
        .unwrap();
    let e = pegboard_remote::client::Stream::open(
        &api,
        &v,
        old,
        &rig.relay_id,
        pegboard_core::version(),
    )
    .await
    .err()
    .unwrap();
    assert_eq!(e.code, codes::LOG_WITHHELD, "{e:?}");
    assert_eq!(rig.fake.methods().len(), served, "{:?}", rig.fake.methods());
    // a brings the entries: the relay serves again (d2's claim, the same head, is answered
    // by them too), though they are not its log.
    let mut c = rig.stream_bringing(&rig.a).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
    assert!(rig.audit().contains("log.brought"), "{}", rig.audit());
    let mut c2 = rig.stream(&d2).await.unwrap();
    c2.call("session.list", json!({})).await.unwrap();
    // Once the server gives the log, the claims end.
    *rig.s.app.hostile.hide_tail.lock().unwrap() = None;
    rig.s.app.hub.log_updated(1, seq);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rig.audit().contains("relay.fresh"), "{}", rig.audit());
}

/// A device's stream at a known head is refused while another device's claim waits, also
/// when its head was ahead and the fetch reached it (review N2).
#[tokio::test]
async fn a_known_head_is_not_served_while_a_claim_waits() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let old = rig.a.state(Kind::Device).unwrap().head.seq;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), old));
    for name in ["tablet", "phone"] {
        let m = Member::new();
        pair(&rig.s, &rig.a, &m, Kind::Device, name, &mut Ui::new(true))
            .await
            .0
            .unwrap();
    }
    // a claims the newest head and brings nothing.
    let mut c = rig.stream(&rig.a).await.unwrap();
    assert_eq!(
        c.call("session.list", json!({})).await.unwrap_err().code,
        codes::LOG_WITHHELD
    );
    // The server now gives one entry more: d2 shows exactly that head.
    let (_, entries) = rig.verified_entries(&rig.a).await;
    let mid = old + 1;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), mid));
    let head = pegboard_tunnel::log::Head {
        seq: mid,
        hash: entries[mid as usize].hash(),
    };
    let e = rig.stream_at(&d2, head).await.err().unwrap();
    assert_eq!(e.code, codes::LOG_WITHHELD, "{e:?}");
    assert!(rig.fake.methods().is_empty(), "{:?}", rig.fake.methods());
}

/// A device with `use` brings an entry it signed and never posted (review N1): the relay
/// keeps it aside; when the server's log has another entry there, the relay fails closed
/// but stays connected, and serves again once that device loses `use`.
#[tokio::test]
async fn a_planted_entry_does_not_take_the_relay_offline() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let mut st = d2.state(Kind::Device).unwrap();
    let api = account::api_for(&d2.home(), &d2.store, &st).unwrap();
    let (v, _, mut entries) = account::sync_log_entries(&d2.home(), &api, &mut st)
        .await
        .unwrap();
    let keys = d2.store.load(Kind::Device, &rig.s.url).unwrap().unwrap();
    let fake = log::build(
        Some(&v),
        &keys,
        Op::Rename {
            id: st.me.clone(),
            name: "planted".into(),
        },
        time::OffsetDateTime::now_utc(),
    );
    let mut planted = v.clone();
    planted.apply(&fake).unwrap();
    entries.push(fake);
    let mut c = pegboard_remote::client::Stream::open_with(
        &api,
        &planted,
        planted.head,
        Some(&entries),
        &rig.relay_id,
        pegboard_core::version(),
    )
    .await
    .unwrap();
    c.call("session.list", json!({})).await.unwrap();
    c.close().await;
    // The server's log goes on with a different entry at that height.
    let m = Member::new();
    pair(
        &rig.s,
        &rig.a,
        &m,
        Kind::Device,
        "tablet",
        &mut Ui::new(true),
    )
    .await
    .0
    .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rig.audit().contains("claim.disputed"), "{}", rig.audit());
    let mut c = rig.stream(&rig.a).await;
    let code = match c.as_mut() {
        Ok(c) => c.call("session.list", json!({})).await.unwrap_err().code,
        Err(e) => e.code.clone(),
    };
    assert_eq!(code, codes::LOG_WITHHELD);
    // Connected all along.
    assert!(rig.s.app.hub.is_online(1, &rig.relay_id));
    assert!(!rig.task.is_finished());
    // d2 loses use: the relay serves again.
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "laptop-2",
        vec![pegboard_tunnel::log::Level::Use],
        false,
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
}

/// Forged entries brought inside the channel do not verify: the relay keeps its log.
#[tokio::test]
async fn hostile_forged_entries_brought_are_refused() {
    let rig = Rig::new().await;
    let relay_head = rig.a.state(Kind::Device).unwrap().head;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), relay_head.seq));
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
    let mut st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let (v, _, mut entries) = account::sync_log_entries(&rig.a.home(), &api, &mut st)
        .await
        .unwrap();
    // The last entry's signature broken.
    let last = entries.last_mut().unwrap();
    last.sig[0] ^= 1;
    let e = pegboard_remote::client::Stream::open_with(
        &api,
        &v,
        st.head,
        Some(&entries),
        &rig.relay_id,
        pegboard_core::version(),
    )
    .await
    .err()
    .unwrap();
    assert_eq!(e.code, codes::LOG_WITHHELD, "{e:?}");
    assert!(rig.audit().contains("log.reject"), "{}", rig.audit());
    assert!(rig.fake.methods().is_empty());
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
    let opened = rig.audit().matches("stream.open").count();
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
    // A replayed first message proves no key: no stream.open is written for it.
    assert_eq!(
        rig.audit().matches("stream.open").count(),
        opened,
        "{}",
        rig.audit()
    );
}

/// The server hides a removal from the relay (no notice, its log cut at the old head); the
/// removing device tells the relay itself by opening a stream with its newer head (phase 4 design,
/// "남는 위험").
#[tokio::test]
async fn removal_reaches_the_relay_through_the_removing_device() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let mut c2 = rig.stream(&d2).await.unwrap();
    c2.call("session.list", json!({})).await.unwrap();
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.no_kick.lock().unwrap() = true;
    let relay_head = rig.a.state(Kind::Device).unwrap().head.seq;
    // The relay is shown only the log it had, and the server keeps d2's stream open (it is
    // the attacker's): only the relay's own check, on entries the removing device brings
    // inside the channel, can end it.
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), relay_head));
    account::remove(
        &rig.a.home(),
        &rig.a.store,
        "laptop-2",
        Kind::Device,
        "stolen",
    )
    .await
    .unwrap();
    // d2's stream ended: closed as revoked, or (while the relay waited for the entries the
    // removing device brought) as withheld. Either way nothing more is served on it.
    let e = c2.call("session.list", json!({})).await.unwrap_err();
    assert!(
        e.code == codes::RELAY_DISCONNECTED || e.code == codes::LOG_WITHHELD,
        "{e:?}"
    );
    assert!(rig.audit().contains("log.brought"), "{}", rig.audit());
    // And a new stream of d2 (the server lets it in) is refused by the relay.
    let e = rig
        .stream_at(&d2, d2.state(Kind::Device).unwrap().head)
        .await
        .err()
        .unwrap();
    assert_eq!(e.code, codes::RELAY_REFUSED, "{e:?}");
}

/// The server says the relay was removed, with no log to show it: the relay keeps its key
/// and comes back once the server stops lying.
#[tokio::test]
async fn hostile_bare_removed_answer_does_not_delete_the_relay_key() {
    let rig = Rig::new().await;
    *rig.s.app.hostile.say_removed.lock().unwrap() = Some(rig.relay_id.clone());
    rig.s
        .app
        .store
        .lock()
        .unwrap()
        .tokens_drop_member(1, &rig.relay_id)
        .unwrap();
    rig.s.app.hub.kick(1, &rig.relay_id);
    rig.wait_online(false).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!rig.task.is_finished());
    assert!(rig
        .relay
        .store
        .load(Kind::Relay, &rig.s.url)
        .unwrap()
        .is_some());
    *rig.s.app.hostile.say_removed.lock().unwrap() = None;
    rig.wait_online(true).await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
}

/// The MCP server's remote core verifies the log again before each new stream (review M1):
/// a change made since it connected reaches the relay, even one the server keeps from it.
#[tokio::test(flavor = "multi_thread")]
async fn remote_core_syncs_before_each_new_stream() {
    use pegboard_remote::client::{CoreLink, RemoteCore};
    let rig = Rig::new().await;
    let home = rig.a.home();
    let keys = rig.a.dir.path().join("keys");
    let relay = rig.relay_id.to_string();
    let mut core = tokio::task::spawn_blocking(move || {
        let store = pegboard_remote::keystore::FileStore::new(keys);
        let mut core = RemoteCore::connect(&home, &store, &relay, false, &mut |_| {}).unwrap();
        core.call("session.list", json!({})).unwrap();
        core
    })
    .await
    .unwrap();
    // A change the relay is not told of, and is kept from.
    let old = rig.a.state(Kind::Device).unwrap().head.seq;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), old));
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
    tokio::task::spawn_blocking(move || {
        core.call("session.list", json!({})).unwrap();
    })
    .await
    .unwrap();
    assert!(rig.audit().contains("log.brought"), "{}", rig.audit());
}

/// After a pairing that failed (here: the server tampered with it), the approver does not
/// try the same code again (review M5): the one on the channel gets one guess per code.
#[tokio::test]
async fn approver_does_not_retry_a_failed_code() {
    let s = pegboard_testkit::TestServer::start().await;
    let a = first_device(&s, "me").await;
    *s.app.hostile.pair_tamper.lock().unwrap() = true;
    let b = Member::new();
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let mut tx = Some(tx);
    let (_d, ca) = ca_file(&s);
    let bhome = b.home();
    let join = async {
        let mut show = |code: &str| {
            if let Some(t) = tx.take() {
                let _ = t.send(code.to_owned());
            }
        };
        account::join(
            &bhome,
            &b.store,
            Kind::Device,
            &s.url,
            Some(&ca),
            "laptop-2",
            "0.1.0-dev",
            &mut show,
        )
        .await
    };
    let ahome = a.home();
    let approve = async {
        let code = rx.await.unwrap();
        let first = account::approve(&ahome, &a.store, &code, &mut Ui::new(true)).await;
        (code, first)
    };
    let (joined, (code, first)) = tokio::join!(join, approve);
    assert!(joined.is_err() && first.is_err());
    *s.app.hostile.pair_tamper.lock().unwrap() = false;
    let again = account::approve(&ahome, &a.store, &code, &mut Ui::new(true))
        .await
        .err()
        .unwrap();
    assert!(again.to_string().contains("tried already"), "{again}");
    assert!(!std::fs::read_to_string(ahome.join("pair-tried"))
        .unwrap()
        .contains(&code));
}

/// A device brings a chain it forged (here: one that removes the honest device) while the
/// server hides the honest removal of that device from the relay. The honest device, coming
/// with the real head, is not refused as a fork: its claim and its entries dispute the forged
/// chain, and the relay stops serving the forger (review P1).
#[tokio::test]
async fn a_forged_chain_does_not_silence_the_honest_device() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let relay_head = rig.a.state(Kind::Device).unwrap().head.seq;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.no_kick.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), relay_head));
    // d2's forged next entry: a removed.
    let mut st = d2.state(Kind::Device).unwrap();
    let api = account::api_for(&d2.home(), &d2.store, &st).unwrap();
    let (v, _, mut entries) = account::sync_log_entries(&d2.home(), &api, &mut st)
        .await
        .unwrap();
    let keys = d2.store.load(Kind::Device, &rig.s.url).unwrap().unwrap();
    let a_id = rig.a.state(Kind::Device).unwrap().me;
    let fake = log::build(
        Some(&v),
        &keys,
        Op::Remove {
            id: a_id,
            reason: "forged".into(),
        },
        time::OffsetDateTime::now_utc(),
    );
    let mut forged = v.clone();
    forged.apply(&fake).unwrap();
    entries.push(fake);
    let mut cd = pegboard_remote::client::Stream::open_with(
        &api,
        &forged,
        forged.head,
        Some(&entries),
        &rig.relay_id,
        pegboard_core::version(),
    )
    .await
    .unwrap();
    cd.call("session.list", json!({})).await.unwrap();
    // a removes d2 for real; the server hides it from the relay. a tells the relay itself.
    account::remove(
        &rig.a.home(),
        &rig.a.store,
        "laptop-2",
        Kind::Device,
        "stolen",
    )
    .await
    .unwrap();
    assert!(rig.audit().contains("claim.disputed"), "{}", rig.audit());
    assert!(!rig.audit().contains("log.fork"), "{}", rig.audit());
    // d2 is served no more: its stream ended, and a new one serves nothing.
    assert!(cd.call("session.list", json!({})).await.is_err());
    let mut cd = rig.stream_at(&d2, forged.head).await.unwrap();
    assert_eq!(
        cd.call("session.list", json!({})).await.unwrap_err().code,
        codes::LOG_WITHHELD
    );
    // Connected all along.
    assert!(rig.s.app.hub.is_online(1, &rig.relay_id));
}

/// A removed relay's claims go with its key: an enrolment in the same home starts clean
/// (review q2).
#[tokio::test]
async fn a_removed_relay_forgets_its_claims() {
    let rig = Rig::new().await;
    let path = rig.relay.home().join("relay-claims.json");
    let relay_head = rig.a.state(Kind::Device).unwrap().head.seq;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), relay_head));
    let m = Member::new();
    pair(
        &rig.s,
        &rig.a,
        &m,
        Kind::Device,
        "tablet",
        &mut Ui::new(true),
    )
    .await
    .0
    .unwrap();
    let mut c = rig.stream(&rig.a).await.unwrap();
    assert!(c.call("session.list", json!({})).await.is_err());
    assert!(path.exists());
    // Removed: its claims go with its key.
    *rig.s.app.hostile.hide_tail.lock().unwrap() = None;
    account::remove(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        Kind::Relay,
        "gone",
    )
    .await
    .unwrap();
    let code = tokio::time::timeout(Duration::from_secs(10), rig.task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(code, 0);
    assert!(!path.exists());
}
