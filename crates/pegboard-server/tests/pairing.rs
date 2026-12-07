//! The pairing rendezvous through a real server (task 6).

use pegboard_testkit::{Account, Api, RawWs, TestServer};
use pegboard_tunnel::pair::{Answer, Hello, PairCode, Pairing, Role, Welcome};
use pegboard_tunnel::{Kind, MemberId, MemberKeys};
use serde_json::Value;
use tokio_tungstenite::tungstenite::Message;

async fn open(api: &Api) -> (u16, String) {
    let (st, v) = api.post("/v1/pair", None, serde_json::json!({})).await;
    assert_eq!(st, 200, "{v}");
    (
        v["channel"].as_u64().unwrap() as u16,
        v["ticket"].as_str().unwrap().to_owned(),
    )
}

async fn newcomer(api: &Api, ch: u16, ticket: &str) -> RawWs {
    RawWs::connect(api, &format!("/v1/pair/{ch}?role=newcomer"), Some(ticket))
        .await
        .unwrap()
}

async fn approver(api: &Api, ch: u16, token: &str) -> Result<RawWs, String> {
    RawWs::connect(api, &format!("/v1/pair/{ch}?role=approver"), Some(token))
        .await
        .map_err(|e| e.to_string())
}

/// The approver's first message is the server's note of the newcomer's address.
async fn newcomer_ip(a: &mut RawWs) -> String {
    match a.recv().await.unwrap() {
        Message::Text(t) => serde_json::from_str::<Value>(&t).unwrap()["newcomerIp"]
            .as_str()
            .unwrap()
            .to_owned(),
        m => panic!("{m:?}"),
    }
}

#[tokio::test]
async fn pairing_end_to_end_through_the_server() {
    let s = TestServer::start().await;
    let api = s.api();
    let acct = Account::new(&s, "me").await;
    let (ch, ticket) = open(&api).await;
    let code = PairCode::new(ch);
    let mut nws = newcomer(&api, ch, &ticket).await;
    let (mut n, nmsg) = Pairing::start(Role::Newcomer, &s.url, &code);
    nws.send(nmsg).await;
    // The person types the code on the approving device.
    let typed = PairCode::parse(&code.display().to_lowercase()).unwrap();
    let mut aws = approver(&api, ch, &acct.token).await.unwrap();
    assert_eq!(newcomer_ip(&mut aws).await, "127.0.0.1");
    let (mut a, amsg) = Pairing::start(Role::Approver, &s.url, &typed);
    aws.send(amsg).await;
    assert!(a.receive(&aws.recv_bin().await.unwrap()).unwrap().is_none());
    let n1 = n.receive(&nws.recv_bin().await.unwrap()).unwrap().unwrap();
    nws.send(n1).await;
    let a2 = a.receive(&aws.recv_bin().await.unwrap()).unwrap().unwrap();
    aws.send(a2).await;
    assert!(n.receive(&nws.recv_bin().await.unwrap()).unwrap().is_none());
    let keys = MemberKeys::generate();
    let hello = Hello {
        kind: Kind::Relay,
        name: "office-mac".into(),
        os: "macos-arm64".into(),
        version: "0.1.0".into(),
        keys: keys.public(),
    };
    nws.send(n.send_sealed(&serde_json::to_vec(&hello).unwrap()).unwrap())
        .await;
    let got: Hello =
        serde_json::from_slice(&a.open_sealed(&aws.recv_bin().await.unwrap()).unwrap()).unwrap();
    assert_eq!(got, hello);
    let w = Answer::Welcome(Welcome {
        account: acct.st.account.clone(),
        root: acct.root.public().ed25519,
        head: acct.st.head,
        approver: acct.root_id(),
    });
    aws.send(a.send_sealed(&serde_json::to_vec(&w).unwrap()).unwrap())
        .await;
    let got: Answer =
        serde_json::from_slice(&n.open_sealed(&nws.recv_bin().await.unwrap()).unwrap()).unwrap();
    assert_eq!(got, w);
    // Done: the approver leaves, the channel goes, and so does the newcomer's socket.
    drop(aws);
    assert!(nws.closed().await);
    assert_eq!(s.app.pairs.open_count(), 0);
    // The server never saw the code's secret.
    assert!(!s.dump().contains(&code.display()[5..]));
    assert!(!s.logs().contains(&code.display()[5..]));
}

#[tokio::test]
async fn approver_cannot_claim_a_channel_twice() {
    let s = TestServer::start().await;
    let api = s.api();
    let a = Account::new(&s, "a").await;
    let b = Account::new(&s, "b").await;
    let (ch, ticket) = open(&api).await;
    let _n = newcomer(&api, ch, &ticket).await;
    let _first = approver(&api, ch, &a.token).await.unwrap();
    let e = approver(&api, ch, &b.token).await.err().unwrap();
    assert!(e.contains("404"), "{e}");
    let e = approver(&api, ch, &a.token).await.err().unwrap();
    assert!(e.contains("404"), "{e}");
    // Nor a second newcomer.
    let e = RawWs::connect(&api, &format!("/v1/pair/{ch}?role=newcomer"), Some(&ticket))
        .await
        .err()
        .unwrap();
    assert!(e.to_string().contains("404"), "{e}");
}

#[tokio::test]
async fn channel_closes_after_failure_and_after_10_minutes() {
    let s = TestServer::start().await;
    let api = s.api();
    let acct = Account::new(&s, "me").await;
    let (ch, ticket) = open(&api).await;
    let code = PairCode::new(ch);
    let mut nws = newcomer(&api, ch, &ticket).await;
    let (mut n, nmsg) = Pairing::start(Role::Newcomer, &s.url, &code);
    nws.send(nmsg).await;
    // A wrong code on the approving side.
    let wrong = PairCode::parse(&format!("{ch:04}-000000")).unwrap();
    let mut aws = approver(&api, ch, &acct.token).await.unwrap();
    newcomer_ip(&mut aws).await;
    let (mut a, amsg) = Pairing::start(Role::Approver, &s.url, &wrong);
    aws.send(amsg).await;
    a.receive(&aws.recv_bin().await.unwrap()).unwrap();
    let n1 = n.receive(&nws.recv_bin().await.unwrap()).unwrap().unwrap();
    nws.send(n1).await;
    assert!(a.receive(&aws.recv_bin().await.unwrap()).is_err());
    // The approver gives up: both sockets close and the channel cannot be used again.
    drop(aws);
    assert!(nws.closed().await);
    assert!(approver(&api, ch, &acct.token)
        .await
        .err()
        .unwrap()
        .contains("404"));
    // Ten minutes.
    let (ch, ticket) = open(&api).await;
    s.app.clock.advance(601);
    let e = RawWs::connect(&api, &format!("/v1/pair/{ch}?role=newcomer"), Some(&ticket))
        .await
        .err()
        .unwrap();
    assert!(e.to_string().contains("404"), "{e}");
    // An open socket is closed when its channel expires.
    let (ch, ticket) = open(&api).await;
    let mut nws = newcomer(&api, ch, &ticket).await;
    s.app.clock.advance(601);
    s.app.maintain();
    assert!(nws.closed().await);
}

#[tokio::test]
async fn pairing_channel_limits_messages_and_sizes() {
    let s = TestServer::start().await;
    let api = s.api();
    let acct = Account::new(&s, "me").await;
    // Nine messages: the ninth closes the channel.
    let (ch, ticket) = open(&api).await;
    let mut nws = newcomer(&api, ch, &ticket).await;
    let mut aws = approver(&api, ch, &acct.token).await.unwrap();
    newcomer_ip(&mut aws).await;
    for i in 0..8u8 {
        nws.send(vec![i]).await;
        assert_eq!(aws.recv_bin().await.unwrap(), vec![i]);
    }
    nws.send(vec![9]).await;
    assert!(aws.closed().await);
    // One message over 64 KiB.
    let (ch, ticket) = open(&api).await;
    let mut nws = newcomer(&api, ch, &ticket).await;
    nws.send(vec![0; 64 * 1024 + 1]).await;
    assert!(nws.closed().await);
    // Opening is limited per address: 10 an hour (2 used above).
    let mut last = 200;
    for _ in 0..9 {
        last = api.post("/v1/pair", None, serde_json::json!({})).await.0;
    }
    assert_eq!(last, 429);
}

#[tokio::test]
async fn newcomer_side_needs_no_token_but_approver_does() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut acct = Account::new(&s, "me").await;
    let (ch, ticket) = open(&api).await;
    // The approver needs a device token.
    assert!(approver(&api, ch, "nonsense")
        .await
        .err()
        .unwrap()
        .contains("401"));
    let rk = acct.add_member(&api, Kind::Relay, "office").await;
    let rtok = api.login(&rk, Kind::Relay).await;
    assert!(approver(&api, ch, &rtok)
        .await
        .err()
        .unwrap()
        .contains("403"));
    // The newcomer needs no account, only the ticket of whoever opened the channel.
    let e = RawWs::connect(&api, &format!("/v1/pair/{ch}?role=newcomer"), None)
        .await
        .err()
        .unwrap();
    assert!(e.to_string().contains("401"), "{e}");
    let e = RawWs::connect(
        &api,
        &format!("/v1/pair/{ch}?role=newcomer"),
        Some(&acct.token),
    )
    .await
    .err()
    .unwrap();
    assert!(e.to_string().contains("404"), "{e}");
    let _n = newcomer(&api, ch, &ticket).await;
    let _a = approver(&api, ch, &acct.token).await.unwrap();
    let _ = MemberId::of(Kind::Device, &[0; 32]);
}

#[tokio::test]
async fn pairing_needs_the_subprotocol() {
    let s = TestServer::start().await;
    let api = s.api();
    let (ch, ticket) = open(&api).await;
    let e = pegboard_remote::net::websocket_with(
        &api.cfg,
        &api.origin,
        &format!("/v1/pair/{ch}?role=newcomer"),
        Some(&ticket),
        None,
    )
    .await
    .err()
    .unwrap();
    assert!(e.to_string().contains("400"), "{e}");
}

/// A member of some account cannot sweep the four-digit channels: 10 joins an hour, and
/// misses count as authentication failures of its address.
#[tokio::test]
async fn approvers_cannot_enumerate_channels() {
    let s = TestServer::start().await;
    let api = s.api();
    let acct = Account::new(&s, "me").await;
    let other = Account::new(&s, "other").await;
    let third = Account::new(&s, "third").await;
    let mut codes = Vec::new();
    for ch in 0..10u16 {
        let e = approver(&api, ch, &acct.token).await.err().unwrap();
        codes.push(e);
    }
    assert!(codes.iter().all(|e| e.contains("404")), "{codes:?}");
    let e = approver(&api, 11, &acct.token).await.err().unwrap();
    assert!(e.contains("429"), "{e}");
    let rows = s.app.store.lock().unwrap().audit_rows(None, 0).unwrap();
    assert_eq!(rows.iter().filter(|r| r.event == "pair.miss").count(), 10);
    // Misses are failures of the address: other accounts' members there get 10 more, then
    // the address is blocked whoever asks.
    for ch in 20..30u16 {
        assert!(approver(&api, ch, &other.token)
            .await
            .err()
            .unwrap()
            .contains("404"));
    }
    let e = approver(&api, 40, &third.token).await.err().unwrap();
    assert!(e.contains("429"), "{e}");
}
