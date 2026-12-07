//! Tunnel brokering through a real server (task 6).

use pegboard_testkit::{Account, Api, RawWs, TestServer};
use pegboard_tunnel::channel::{self, AcceptPayload, Channel, OpenPayload};
use pegboard_tunnel::frame::{ClientFrame, Notice, RelayFrame};
use pegboard_tunnel::log::{Head, Level, NewMember, Op};
use pegboard_tunnel::{Kind, MemberId, MemberKeys};

struct Relay {
    keys: MemberKeys,
    id: MemberId,
    ws: RawWs,
}

async fn relay(api: &Api, acct: &mut Account, name: &str) -> Relay {
    let keys = acct.add_member(api, Kind::Relay, name).await;
    let id = MemberId::of(Kind::Relay, &keys.public().ed25519);
    let tok = api.login(&keys, Kind::Relay).await;
    let mut ws = RawWs::connect(api, "/v1/tunnel/relay", Some(&tok))
        .await
        .unwrap();
    ws.send_relay(RelayFrame::Status {
        version: "0.1.0-dev".into(),
        os: "macos-arm64".into(),
    })
    .await;
    // Wait until the server has it.
    for _ in 0..50 {
        let (_, p) = api.get("/v1/presence", Some(&acct.token)).await;
        if p.as_array()
            .unwrap()
            .iter()
            .any(|r| r["relay"] == id.as_str() && r["online"] == true)
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    Relay { keys, id, ws }
}

async fn client(api: &Api, token: &str, relay: &MemberId) -> Result<RawWs, String> {
    RawWs::connect(
        api,
        &format!("/v1/tunnel/client?relay={relay}"),
        Some(token),
    )
    .await
    .map_err(|e| e.to_string())
}

/// The relay takes the next OPEN and accepts it; the stream number.
async fn accept(r: &mut Relay) -> (u32, MemberId) {
    loop {
        match r.ws.recv_relay().await.unwrap() {
            RelayFrame::Open {
                stream,
                device,
                channel,
            } => {
                assert_eq!(channel, "core");
                r.ws.send_relay(RelayFrame::Accept { stream }).await;
                return (stream, device);
            }
            RelayFrame::Notice(_) => continue,
            f => panic!("{f:?}"),
        }
    }
}

#[tokio::test]
async fn client_stream_reaches_the_relay_and_back() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut acct = Account::new(&s, "me").await;
    let mut r = relay(&api, &mut acct, "office").await;
    let mut c = client(&api, &acct.token, &r.id).await.unwrap();
    let (stream, device) = accept(&mut r).await;
    assert_eq!(device, acct.root_id());
    // A real end-to-end handshake through it.
    let open = OpenPayload {
        v: 1,
        channel: Channel::Core,
        device: acct.root_id(),
        head: acct.st.head,
        client: "0.1.0-dev".into(),
    };
    let (init, m1) = channel::initiate(&acct.root, &r.keys.public().x25519, &open);
    c.send_client(ClientFrame::Data(m1)).await;
    let m1 = match r.ws.recv_relay().await.unwrap() {
        RelayFrame::Data { stream: s2, bytes } => {
            assert_eq!(s2, stream);
            bytes
        }
        f => panic!("{f:?}"),
    };
    let (resp, peer, got) = channel::respond(&r.keys, &m1).unwrap();
    assert_eq!(peer.0, acct.root.public().x25519);
    assert_eq!(got, open);
    let (mut rs, m2) = resp.accept(&AcceptPayload {
        v: 1,
        relay: r.id.clone(),
        version: "0.1.0-dev".into(),
        levels: vec![Level::Use],
        head: open.head,
    });
    r.ws.send_relay(RelayFrame::Data { stream, bytes: m2 })
        .await;
    let m2 = match c.recv_client().await.unwrap() {
        ClientFrame::Data(b) => b,
        f => panic!("{f:?}"),
    };
    let (mut cs, _) = init.finish(&m2).unwrap();
    let req = br#"{"jsonrpc":"2.0","id":1,"method":"session.list","params":{}}"#;
    for rec in cs.seal(req).unwrap() {
        c.send_client(ClientFrame::Data(rec)).await;
    }
    let RelayFrame::Data { bytes, .. } = r.ws.recv_relay().await.unwrap() else {
        panic!()
    };
    assert_eq!(rs.open(&bytes).unwrap().unwrap(), req);
    // The server saw only ciphertext.
    assert!(!String::from_utf8_lossy(&bytes).contains("session.list"));
    for rec in rs.seal(b"answer").unwrap() {
        r.ws.send_relay(RelayFrame::Data { stream, bytes: rec })
            .await;
    }
    let ClientFrame::Data(b) = c.recv_client().await.unwrap() else {
        panic!()
    };
    assert_eq!(cs.open(&b).unwrap().unwrap(), b"answer");
    // App-level ping from the client.
    c.send_client(ClientFrame::Ping).await;
    assert_eq!(c.recv_client().await.unwrap(), ClientFrame::Pong);
    // The client leaves: the relay hears it.
    drop(c);
    assert!(
        matches!(r.ws.recv_relay().await.unwrap(), RelayFrame::Close { stream: s2, .. } if s2 == stream)
    );
    // Presence says what the relay said.
    let (_, p) = api.get("/v1/presence", Some(&acct.token)).await;
    assert_eq!(p[0]["version"], "0.1.0-dev");
    assert_eq!(p[0]["online"], true);
}

#[tokio::test]
async fn client_cannot_reach_another_accounts_relay() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let b = Account::new(&s, "b").await;
    let mut r = relay(&api, &mut a, "office").await;
    let e = client(&api, &b.token, &r.id).await.err().unwrap();
    assert!(e.contains("404"), "{e}");
    // Same answer as a relay that does not exist at all.
    let e2 = client(&api, &b.token, &MemberId::of(Kind::Relay, &[1; 32]))
        .await
        .err()
        .unwrap();
    assert_eq!(e, e2);
    // And the relay heard nothing.
    assert!(r.ws.recv_relay().await.is_none());
}

#[tokio::test]
async fn relay_cannot_open_client_streams() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let r = relay(&api, &mut a, "office").await;
    let rtok = api.login(&r.keys, Kind::Relay).await;
    let e = client(&api, &rtok, &r.id).await.err().unwrap();
    assert!(e.contains("403"), "{e}");
    // And a device cannot connect as a relay.
    let e = RawWs::connect(&api, "/v1/tunnel/relay", Some(&a.token))
        .await
        .err()
        .unwrap();
    assert!(e.to_string().contains("403"), "{e}");
    // Nor without a token.
    let e = RawWs::connect(&api, "/v1/tunnel/relay", None)
        .await
        .err()
        .unwrap();
    assert!(e.to_string().contains("401"), "{e}");
}

#[tokio::test]
async fn offline_relay_answers_relay_offline() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let rk = a.add_member(&api, Kind::Relay, "office").await;
    let e = client(
        &api,
        &a.token,
        &MemberId::of(Kind::Relay, &rk.public().ed25519),
    )
    .await
    .err()
    .unwrap();
    assert!(e.contains("503"), "{e}");
}

#[tokio::test]
async fn stream_limits_per_relay_device_and_account() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut r1 = relay(&api, &mut a, "r1").await;
    let mut r2 = relay(&api, &mut a, "r2").await;
    let r3 = relay(&api, &mut a, "r3").await;
    let mut devices = vec![(MemberKeys::generate(), a.token.clone())];
    for i in 0..4 {
        let k = a.add_member(&api, Kind::Device, &format!("d{i}")).await;
        let t = api.login(&k, Kind::Device).await;
        devices.push((k, t));
    }
    let mut open = Vec::new();
    // Device 0 (the root): 16 on r1, then the 17th is refused.
    for _ in 0..16 {
        open.push(client(&api, &devices[0].1, &r1.id).await.unwrap());
        accept(&mut r1).await;
    }
    assert!(client(&api, &devices[0].1, &r1.id)
        .await
        .err()
        .unwrap()
        .contains("429"));
    // Device 1: 16 more on r1 makes 32; the 33rd on r1 from device 2 is refused.
    for _ in 0..16 {
        open.push(client(&api, &devices[1].1, &r1.id).await.unwrap());
        accept(&mut r1).await;
    }
    assert!(client(&api, &devices[2].1, &r1.id)
        .await
        .err()
        .unwrap()
        .contains("429"));
    // Devices 2 and 3 fill r2 (64 in the account); the 65th, on r3, is refused.
    for d in [2, 3] {
        for _ in 0..16 {
            open.push(client(&api, &devices[d].1, &r2.id).await.unwrap());
            accept(&mut r2).await;
        }
    }
    assert!(client(&api, &devices[4].1, &r3.id)
        .await
        .err()
        .unwrap()
        .contains("429"));
    // One closes: there is room again.
    drop(open.pop());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(client(&api, &devices[4].1, &r3.id).await.is_ok());
}

#[tokio::test]
async fn slow_reader_overflow_closes_only_that_stream() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut r = relay(&api, &mut a, "office").await;
    let _slow = client(&api, &a.token, &r.id).await.unwrap();
    let (slow_id, _) = accept(&mut r).await;
    let mut fast = client(&api, &a.token, &r.id).await.unwrap();
    let (fast_id, _) = accept(&mut r).await;
    // The relay pushes far more than 8 MiB at a client that never reads.
    let chunk = vec![7u8; 60_000];
    let mut closed = false;
    for _ in 0..1200 {
        r.ws.send_relay(RelayFrame::Data {
            stream: slow_id,
            bytes: chunk.clone(),
        })
        .await;
    }
    for _ in 0..200 {
        match tokio::time::timeout(std::time::Duration::from_millis(50), r.ws.recv_relay()).await {
            Ok(Some(RelayFrame::Close { stream, reason })) if stream == slow_id => {
                assert_eq!(reason, "overflow");
                closed = true;
                break;
            }
            _ => {}
        }
    }
    assert!(closed, "the slow stream was not closed");
    // The other stream still works.
    r.ws.send_relay(RelayFrame::Data {
        stream: fast_id,
        bytes: b"still here".to_vec(),
    })
    .await;
    assert_eq!(
        fast.recv_client().await.unwrap(),
        ClientFrame::Data(b"still here".to_vec())
    );
}

#[tokio::test]
async fn second_relay_connection_replaces_the_first_and_is_audited() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut r = relay(&api, &mut a, "office").await;
    let _c = client(&api, &a.token, &r.id).await.unwrap();
    accept(&mut r).await;
    let tok = api.login(&r.keys, Kind::Relay).await;
    let mut second = RawWs::connect(&api, "/v1/tunnel/relay", Some(&tok))
        .await
        .unwrap();
    assert!(r.ws.closed().await);
    let mut c2 = client(&api, &a.token, &r.id).await.unwrap();
    assert!(matches!(
        second.recv_relay().await.unwrap(),
        RelayFrame::Open { .. }
    ));
    let _ = &mut c2;
    let rows = s.app.store.lock().unwrap().audit_rows(None, 0).unwrap();
    assert!(rows.iter().any(|r| r.event == "relay.duplicate"));
}

#[tokio::test]
async fn remove_kicks_tokens_sockets_and_streams_within_a_second() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut r = relay(&api, &mut a, "office").await;
    let d2 = a.add_member(&api, Kind::Device, "laptop-2").await;
    let d2_id = MemberId::of(Kind::Device, &d2.public().ed25519);
    let t2 = api.login(&d2, Kind::Device).await;
    let mut c2 = client(&api, &t2, &r.id).await.unwrap();
    let (stream2, _) = accept(&mut r).await;
    // Remove the device: its stream closes at both ends, its token stops working.
    let t0 = std::time::Instant::now();
    a.add(
        &api,
        None,
        Op::Remove {
            id: d2_id.clone(),
            reason: "lost".into(),
        },
    )
    .await;
    assert_eq!(
        c2.recv_client().await.unwrap(),
        ClientFrame::Close {
            reason: "revoked".into()
        }
    );
    let mut saw_close = false;
    for _ in 0..3 {
        match r.ws.recv_relay().await.unwrap() {
            RelayFrame::Close { stream, reason } if stream == stream2 => {
                assert_eq!(reason, "revoked");
                saw_close = true;
                break;
            }
            RelayFrame::Notice(Notice::LogUpdated { .. }) => {}
            f => panic!("{f:?}"),
        }
    }
    assert!(saw_close);
    assert!(t0.elapsed() < std::time::Duration::from_secs(1));
    assert_eq!(api.get("/v1/log", Some(&t2)).await.0, 401);
    assert!(client(&api, &t2, &r.id).await.is_err());
    // Remove the relay: it hears so, its socket and its client streams close.
    let mut c = client(&api, &a.token, &r.id).await.unwrap();
    accept(&mut r).await;
    let t0 = std::time::Instant::now();
    a.add(
        &api,
        None,
        Op::Remove {
            id: r.id.clone(),
            reason: "stolen".into(),
        },
    )
    .await;
    assert_eq!(
        c.recv_client().await.unwrap(),
        ClientFrame::Close {
            reason: "relay_removed".into()
        }
    );
    let mut removed = false;
    while let Some(f) = r.ws.recv_relay().await {
        if f == RelayFrame::Notice(Notice::RelayRemoved) {
            removed = true;
        }
    }
    assert!(removed);
    assert!(t0.elapsed() < std::time::Duration::from_secs(1));
    let rtok = RawWs::connect(&api, "/v1/tunnel/relay", None).await;
    assert!(rtok.is_err());
    let (st, v) = api.token_for(&r.keys, &r.id, &s.url).await;
    assert_eq!(
        (st, v["error"]["code"].as_str()),
        (401, Some("member_removed"))
    );
}

#[tokio::test]
async fn log_append_notifies_connected_relays() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut b = Account::new(&s, "b").await;
    let mut ra = relay(&api, &mut a, "office").await;
    let mut rb = relay(&api, &mut b, "office").await;
    let k = MemberKeys::generate();
    let (st, _) = a
        .add(
            &api,
            None,
            Op::DeviceAdd {
                member: NewMember::new(Kind::Device, "d2", "macos", k.public()),
            },
        )
        .await;
    assert_eq!(st, 200);
    assert_eq!(
        ra.ws.recv_relay().await.unwrap(),
        RelayFrame::Notice(Notice::LogUpdated { seq: 2 })
    );
    // The other account's relay hears nothing.
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(300), rb.ws.recv_relay())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn ping_timeout_drops_a_silent_peer() {
    let timings = pegboard_server::Timings {
        ping: std::time::Duration::from_millis(100),
        dead: std::time::Duration::from_millis(400),
        ..Default::default()
    };
    let s = TestServer::start_opts(false, timings).await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let keys = a.add_member(&api, Kind::Relay, "office").await;
    let id = MemberId::of(Kind::Relay, &keys.public().ed25519);
    let tok = api.login(&keys, Kind::Relay).await;
    // Connected, then silent: it never reads, so it never answers a ping.
    let _silent = RawWs::connect(&api, "/v1/tunnel/relay", Some(&tok))
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(s.app.hub.is_online(1, &id) || s.app.hub.is_online(2, &id));
    tokio::time::sleep(std::time::Duration::from_millis(900)).await;
    let acct = s
        .app
        .store
        .lock()
        .unwrap()
        .account_by_name("a")
        .unwrap()
        .unwrap()
        .id;
    assert!(!s.app.hub.is_online(acct, &id));
}

#[tokio::test]
async fn missing_subprotocol_is_refused() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let keys = a.add_member(&api, Kind::Relay, "office").await;
    let tok = api.login(&keys, Kind::Relay).await;
    for proto in [None, Some("chat")] {
        let e = pegboard_remote::net::websocket_with(
            &api.cfg,
            &api.origin,
            "/v1/tunnel/relay",
            Some(&tok),
            proto,
        )
        .await
        .err()
        .unwrap();
        assert!(e.to_string().contains("400"), "{e}");
    }
}

#[tokio::test]
async fn early_client_data_waits_for_accept_and_refuse_closes() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut r = relay(&api, &mut a, "office").await;
    let mut c = client(&api, &a.token, &r.id).await.unwrap();
    c.send_client(ClientFrame::Data(b"early".to_vec())).await;
    let RelayFrame::Open { stream, .. } = r.ws.recv_relay().await.unwrap() else {
        panic!()
    };
    // Nothing before ACCEPT.
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(200), r.ws.recv_relay())
            .await
            .is_err()
    );
    r.ws.send_relay(RelayFrame::Accept { stream }).await;
    assert_eq!(
        r.ws.recv_relay().await.unwrap(),
        RelayFrame::Data {
            stream,
            bytes: b"early".to_vec()
        }
    );
    // A refused stream closes at the client with relay_refused.
    let mut c2 = client(&api, &a.token, &r.id).await.unwrap();
    let RelayFrame::Open { stream, .. } = r.ws.recv_relay().await.unwrap() else {
        panic!()
    };
    r.ws.send_relay(RelayFrame::Refuse {
        stream,
        reason: "not_allowed".into(),
    })
    .await;
    assert_eq!(
        c2.recv_client().await.unwrap(),
        ClientFrame::Close {
            reason: "relay_refused".into()
        }
    );
    let _ = Head {
        seq: 0,
        hash: [0; 32],
    };
}

/// A client that asks for the upgrade and goes away before it: its stream does not stay
/// registered (it would hold the relay's, device's and account's slots).
#[tokio::test]
async fn an_upgrade_that_never_happens_frees_its_stream() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut r = relay(&api, &mut a, "office").await;
    *s.app.hostile.fail_upgrade.lock().unwrap() = true;
    // More than the relay's 32 streams.
    for _ in 0..40 {
        assert!(client(&api, &a.token, &r.id).await.is_err());
    }
    assert_eq!(s.app.hub.streams_open(), 0);
    // The slots are free: a real stream still opens.
    *s.app.hostile.fail_upgrade.lock().unwrap() = false;
    let _c = client(&api, &a.token, &r.id).await.unwrap();
    let _ = accept(&mut r).await;
}

/// Pings are answered at most once a second: a peer cannot fill the server's queue with
/// answers it never reads.
#[tokio::test]
async fn pings_are_answered_at_most_once_a_second() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut r = relay(&api, &mut a, "office").await;
    for _ in 0..50 {
        r.ws.send_relay(RelayFrame::Ping).await;
    }
    let mut pongs = 0;
    while let Ok(Some(f)) =
        tokio::time::timeout(std::time::Duration::from_millis(700), r.ws.recv_relay()).await
    {
        if f == RelayFrame::Pong {
            pongs += 1;
        }
    }
    assert!((1..=2).contains(&pongs), "{pongs}");
}

/// A stream of a relay's earlier connection, ending late, does not end the stream with the
/// same number on its new connection (review m2).
#[tokio::test]
async fn an_old_connections_stream_does_not_end_a_new_one() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut r = relay(&api, &mut a, "office").await;
    let c1 = client(&api, &a.token, &r.id).await.unwrap();
    let (s1, _) = accept(&mut r).await;
    // The relay connects again: a new connection, numbering from the start.
    let tok = api.login(&r.keys, Kind::Relay).await;
    let mut ws = RawWs::connect(&api, "/v1/tunnel/relay", Some(&tok))
        .await
        .unwrap();
    ws.send_relay(RelayFrame::Status {
        version: "0.1.0-dev".into(),
        os: "macos-arm64".into(),
    })
    .await;
    let mut r2 = Relay {
        keys: MemberKeys::from_seed(&r.keys.seed()),
        id: r.id.clone(),
        ws,
    };
    let mut c2 = loop {
        match client(&api, &a.token, &r2.id).await {
            Ok(c) => break c,
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
        }
    };
    let (s2, _) = accept(&mut r2).await;
    assert_eq!(s1, s2, "the test needs the same stream number");
    drop(c1);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    c2.send_client(ClientFrame::Data(b"hello".to_vec())).await;
    loop {
        match r2.ws.recv_relay().await.unwrap() {
            RelayFrame::Data { stream, bytes } => {
                assert_eq!((stream, bytes), (s2, b"hello".to_vec()));
                break;
            }
            RelayFrame::Notice(_) | RelayFrame::Ping => continue,
            f => panic!("{f:?}"),
        }
    }
}
