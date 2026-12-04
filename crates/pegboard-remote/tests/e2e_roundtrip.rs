//! The whole remote path in one process (task 15): two accounts, three devices, three
//! relays with fake daemons; bootstrap, pairing, grants, sessions, commands, files,
//! revocation and reconnection.

mod common;

use common::*;
use pegboard_protocol::codes;
use pegboard_remote::account;
use pegboard_remote::client::Stream;
use pegboard_remote::relay::run::Opts;
use pegboard_testkit::TestServer;
use pegboard_tunnel::log::Level;
use pegboard_tunnel::{Kind, MemberId};
use serde_json::json;
use std::time::{Duration, Instant};

async fn enroll(s: &TestServer, approver: &Member, name: &str) -> (Member, MemberId) {
    let r = Member::at(short_home());
    let st = pair(s, approver, &r, Kind::Relay, name, &mut Ui::new(true))
        .await
        .0
        .unwrap();
    (r, st.me)
}

async fn open(
    s: &TestServer,
    m: &Member,
    relay: &MemberId,
) -> Result<Stream, pegboard_protocol::RpcError> {
    let _ = s;
    let mut st = m.state(Kind::Device).unwrap();
    let api = account::api_for(&m.home(), &m.store, &st).unwrap();
    let (v, _) = account::sync_log(&m.home(), &api, &mut st).await.unwrap();
    Stream::open(&api, &v, st.head, relay, pegboard_core::version()).await
}

async fn wait_online(s: &TestServer, account: i64, relay: &MemberId) {
    for _ in 0..200 {
        if s.app.hub.is_online(account, relay) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("relay {relay} did not come online");
}

fn opts() -> Opts {
    Opts {
        check_binary: None,
        ..Opts::default()
    }
}

#[tokio::test]
async fn full_flow_two_accounts_three_devices_two_relays() {
    let s = TestServer::start().await;
    // Account A: laptop (root), laptop-2; relays r1, r2. Account B: other (root); relay s1.
    let a1 = first_device(&s, "a").await;
    let a2 = Member::new();
    pair(&s, &a1, &a2, Kind::Device, "laptop-2", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    let (r1, r1_id) = enroll(&s, &a1, "r1").await;
    let (r2, r2_id) = enroll(&s, &a1, "r2").await;
    let b1 = first_device(&s, "b").await;
    let (s1, s1_id) = enroll(&s, &b1, "s1").await;
    let (f1, _t1, _d1) = start_relay(&r1, opts()).await;
    let (f2, _t2, _d2) = start_relay(&r2, opts()).await;
    let (_fs, _ts, _ds) = start_relay(&s1, opts()).await;
    wait_online(&s, 1, &r1_id).await;
    wait_online(&s, 1, &r2_id).await;
    wait_online(&s, 2, &s1_id).await;
    // laptop-2 gets use on r1 only.
    account::grant(
        &a1.home(),
        &a1.store,
        "r1",
        "laptop-2",
        vec![Level::Use],
        true,
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    // The root: a session on r1, a command, a file, closed.
    let mut c = open(&s, &a1, &r1_id).await.unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "root's", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    let (id, tok) = (info["id"].clone(), info["token"].clone());
    assert_eq!(
        c.call(
            "command.exec",
            json!({ "sessionId": id, "token": tok, "argv": ["snapshot"], "timeoutMs": 1000 })
        )
        .await
        .unwrap()["output"]["data"],
        "ran"
    );
    assert_eq!(
        c.call(
            "files.get",
            json!({ "sessionId": id, "token": tok, "name": "shot.png" })
        )
        .await
        .unwrap()["bytes"],
        4
    );
    c.call(
        "session.close",
        json!({ "sessionId": id, "token": tok, "keepTabs": false }),
    )
    .await
    .unwrap();
    // laptop-2: r1 yes, r2 no.
    let mut c2 = open(&s, &a2, &r1_id).await.unwrap();
    c2.call(
        "session.create",
        json!({ "name": "second's", "url": null, "profile": null }),
    )
    .await
    .unwrap();
    assert_eq!(
        open(&s, &a2, &r2_id).await.err().unwrap().code,
        codes::RELAY_REFUSED
    );
    assert!(f2.methods().is_empty());
    // Account B cannot reach account A's relays (nor the reverse).
    let mut bst = b1.state(Kind::Device).unwrap();
    let bapi = account::api_for(&b1.home(), &b1.store, &bst).unwrap();
    let (bv, _) = account::sync_log(&b1.home(), &bapi, &mut bst)
        .await
        .unwrap();
    assert!(bv.member(&r1_id).is_none());
    let e: pegboard_protocol::RpcError = bapi.tunnel_client(&r1_id).await.err().unwrap().into();
    assert_eq!(e.code, codes::RELAY_UNKNOWN);
    assert_eq!(
        open(&s, &a1, &s1_id).await.err().unwrap().code,
        codes::RELAY_UNKNOWN
    );
    // laptop-2 is removed: its stream ends, it cannot open another.
    account::remove(&a1.home(), &a1.store, "laptop-2", Kind::Device, "lost")
        .await
        .unwrap();
    assert_eq!(
        c2.call("session.list", json!({})).await.unwrap_err().code,
        codes::RELAY_DISCONNECTED
    );
    // r1 reconnects: its sessions survive on its daemon.
    let mut c = open(&s, &a1, &r1_id).await.unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "kept", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    s.app.hub.kick(1, &r1_id);
    tokio::time::sleep(Duration::from_millis(300)).await;
    wait_online(&s, 1, &r1_id).await;
    let mut c = open(&s, &a1, &r1_id).await.unwrap();
    c.call(
        "session.info",
        json!({ "sessionId": info["id"], "token": info["token"] }),
    )
    .await
    .unwrap();
    assert!(f1.methods().contains(&"session.info".to_string()));
}

/// Each way of taking access back, against an open stream, a new stream and a cached
/// token: all ineffective within 10 seconds (failure condition 3).
#[tokio::test]
async fn revocation_matrix_is_effective_within_10_seconds() {
    for how in ["remove device", "remove relay", "ungrant"] {
        let rig = Rig::new().await;
        let d2 = rig.device("laptop-2", true).await;
        let mut open_stream = rig.stream(&d2).await.unwrap();
        open_stream.call("session.list", json!({})).await.unwrap();
        let t0 = Instant::now();
        match how {
            "remove device" => {
                account::remove(&rig.a.home(), &rig.a.store, "laptop-2", Kind::Device, "x")
                    .await
                    .unwrap();
            }
            "remove relay" => {
                account::remove(&rig.a.home(), &rig.a.store, "office-mac", Kind::Relay, "x")
                    .await
                    .unwrap();
            }
            _ => {
                account::grant(
                    &rig.a.home(),
                    &rig.a.store,
                    "office-mac",
                    "laptop-2",
                    vec![Level::Use],
                    false,
                )
                .await
                .unwrap();
            }
        }
        // The open stream.
        let mut gone = false;
        while t0.elapsed() < Duration::from_secs(10) {
            if open_stream.call("session.list", json!({})).await.is_err() {
                gone = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(gone, "{how}: the open stream lived on");
        // A new stream (through the device's cached token).
        let mut st = d2.state(Kind::Device).unwrap();
        let api = account::api_for(&d2.home(), &d2.store, &st).unwrap();
        let new = match account::sync_log(&d2.home(), &api, &mut st).await {
            Ok((v, _)) => Stream::open(&api, &v, st.head, &rig.relay_id, pegboard_core::version())
                .await
                .err()
                .map(|e| e.code),
            Err(e) => Some(format!("{e}")),
        };
        assert!(new.is_some(), "{how}: a new stream opened");
        // The cached token.
        if how == "remove device" {
            let e = api.presence().await.unwrap_err();
            assert_eq!(e.server_code(), Some("member_removed"), "{how}");
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "{how}: {:?}",
            t0.elapsed()
        );
    }
}

#[tokio::test]
async fn agent_device_with_use_only_cannot_grant_or_stop() {
    let rig = Rig::new().await;
    let agent = rig.device("agent", true).await;
    let other = rig.device("phone", false).await;
    let _ = other;
    // It cannot give itself or another device more.
    assert!(account::grant(
        &agent.home(),
        &agent.store,
        "office-mac",
        "agent",
        vec![Level::Manage],
        true
    )
    .await
    .is_err());
    assert!(account::grant(
        &agent.home(),
        &agent.store,
        "office-mac",
        "phone",
        vec![Level::Use],
        true
    )
    .await
    .is_err());
    // Nor stop the browser.
    let mut c = rig.stream(&agent).await.unwrap();
    assert_eq!(
        c.call("browser.stop", json!({})).await.unwrap_err().code,
        codes::POLICY_DENIED
    );
    assert!(!rig
        .fake
        .methods()
        .iter()
        .any(|m| m == "browser.stop" || m == "browser.quit"));
}
