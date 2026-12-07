//! The server's HTTP API: bootstrap, tokens, the log, presence, audit and limits (task 5).

use pegboard_server::store::Store;
use pegboard_server::{App, Config};
use pegboard_testkit::{entry_json, Account, TestServer};
use pegboard_tunnel::log::{self, Op};
use pegboard_tunnel::{Kind, MemberId, MemberKeys};
use serde_json::json;

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_utc()
}

#[tokio::test]
async fn health_answers_without_auth() {
    let s = TestServer::start().await;
    let (st, v) = s.api().get("/v1/health", None).await;
    assert_eq!(st, 200);
    assert_eq!(v["ok"], true);
    let (st, v) = s.api().get("/v1/nothing", None).await;
    assert_eq!(st, 404);
    assert_eq!(v["error"]["code"], "not_found");
}

#[tokio::test]
async fn bootstrap_once_then_the_code_is_spent() {
    let s = TestServer::start().await;
    let api = s.api();
    let code = s.add_account("me");
    let k = MemberKeys::generate();
    let (st, _) = api.bootstrap(&code, &k, "laptop").await;
    // The answer names the account, and a token works for the root.
    let tok = api.login(&k, Kind::Device).await;
    let log = api.log(&tok).await;
    assert_eq!(
        log::replay(&k.public().ed25519, &log).unwrap().account,
        st.account
    );
    // The same code again, even with another key, is refused.
    let k2 = MemberKeys::generate();
    let root = log::build(
        None,
        &k2,
        Op::Root {
            member: log::NewMember::new(Kind::Device, "x", "macos", k2.public()),
        },
        now(),
    );
    let (code_status, v) = api
        .post("/v1/bootstrap", None, entry_json(&root, Some(&code)))
        .await;
    assert_eq!(code_status, 401, "{v}");
    // Upper case and spaces around it are the same code (still spent).
    let (code_status, _) = api
        .post(
            "/v1/bootstrap",
            None,
            entry_json(&root, Some(&format!(" {} ", code.to_uppercase()))),
        )
        .await;
    assert_eq!(code_status, 401);
}

#[tokio::test]
async fn bootstrap_code_expires() {
    let s = TestServer::start().await;
    let api = s.api();
    let code = s.add_account("me");
    s.app.clock.advance(pegboard_server::BOOTSTRAP_SECS + 1);
    let k = MemberKeys::generate();
    let root = log::build(
        None,
        &k,
        Op::Root {
            member: log::NewMember::new(Kind::Device, "laptop", "macos", k.public()),
        },
        now(),
    );
    let (st, _) = api
        .post("/v1/bootstrap", None, entry_json(&root, Some(&code)))
        .await;
    assert_eq!(st, 401);
}

#[tokio::test]
async fn bootstrap_refused_when_the_account_has_a_log() {
    let s = TestServer::start().await;
    let api = s.api();
    let a = Account::new(&s, "me").await;
    // An admin sets a new code on the account by mistake: it still has a log.
    let code = pegboard_server::admin::new_code();
    let acct = s
        .app
        .store
        .lock()
        .unwrap()
        .account_by_name("me")
        .unwrap()
        .unwrap();
    s.app
        .store
        .lock()
        .unwrap()
        .set_bootstrap(
            acct.id,
            Some(&pegboard_server::admin::code_hash(&code)),
            Some(i64::MAX),
        )
        .unwrap();
    let k = MemberKeys::generate();
    let root = log::build(
        None,
        &k,
        Op::Root {
            member: log::NewMember::new(Kind::Device, "evil", "macos", k.public()),
        },
        now(),
    );
    let (st, v) = api
        .post("/v1/bootstrap", None, entry_json(&root, Some(&code)))
        .await;
    assert_eq!(st, 409, "{v}");
    assert_eq!(api.log(&a.token).await.len(), 1);
    // A bad root entry is refused before anything is stored.
    let code2 = s.add_account("other");
    let (st, _) = api
        .post(
            "/v1/bootstrap",
            None,
            json!({ "code": code2, "entry": "e30", "sig": pegboard_tunnel::b64(&[0; 64]) }),
        )
        .await;
    assert_eq!(st, 422);
}

#[tokio::test]
async fn token_needs_a_signature_over_this_servers_origin() {
    let s = TestServer::start().await;
    let api = s.api();
    let a = Account::new(&s, "me").await;
    let id = a.root_id();
    let (st, _) = api
        .token_for(&a.root, &id, "https://other.example.invalid")
        .await;
    assert_eq!(st, 401);
    let (st, v) = api.token_for(&a.root, &id, &s.url).await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["expiresIn"], 900);
    // Signed with another purpose: refused.
    let (_, c) = api
        .post("/v1/auth/challenge", None, json!({ "member": id }))
        .await;
    let nonce: [u8; 32] = pegboard_tunnel::unb64(c["nonce"].as_str().unwrap()).unwrap();
    let msg = pegboard_server::auth::auth_message(&s.url, &id, &nonce);
    let sig = a.root.sign("pegboard-log-v1", &msg);
    let (st, _) = api
        .post(
            "/v1/auth/token",
            None,
            json!({ "member": id, "nonce": c["nonce"], "sig": pegboard_tunnel::b64(&sig) }),
        )
        .await;
    assert_eq!(st, 401);
}

#[tokio::test]
async fn challenge_is_single_use_and_expires() {
    let s = TestServer::start().await;
    let api = s.api();
    let a = Account::new(&s, "me").await;
    let id = a.root_id();
    let (_, c) = api
        .post("/v1/auth/challenge", None, json!({ "member": id }))
        .await;
    let nonce: [u8; 32] = pegboard_tunnel::unb64(c["nonce"].as_str().unwrap()).unwrap();
    let sig = a.root.sign(
        pegboard_server::auth::AUTH_PURPOSE,
        &pegboard_server::auth::auth_message(&s.url, &id, &nonce),
    );
    let body = json!({ "member": id, "nonce": c["nonce"], "sig": pegboard_tunnel::b64(&sig) });
    assert_eq!(api.post("/v1/auth/token", None, body.clone()).await.0, 200);
    assert_eq!(api.post("/v1/auth/token", None, body).await.0, 401);
    // Expired.
    let (_, c) = api
        .post("/v1/auth/challenge", None, json!({ "member": id }))
        .await;
    let nonce: [u8; 32] = pegboard_tunnel::unb64(c["nonce"].as_str().unwrap()).unwrap();
    let sig = a.root.sign(
        pegboard_server::auth::AUTH_PURPOSE,
        &pegboard_server::auth::auth_message(&s.url, &id, &nonce),
    );
    s.app.clock.advance(61);
    let body = json!({ "member": id, "nonce": c["nonce"], "sig": pegboard_tunnel::b64(&sig) });
    assert_eq!(api.post("/v1/auth/token", None, body).await.0, 401);
    // A challenge for another member does not serve this one.
    let other = MemberId::of(Kind::Device, &[1; 32]);
    let (_, c) = api
        .post("/v1/auth/challenge", None, json!({ "member": other }))
        .await;
    let nonce: [u8; 32] = pegboard_tunnel::unb64(c["nonce"].as_str().unwrap()).unwrap();
    let sig = a.root.sign(
        pegboard_server::auth::AUTH_PURPOSE,
        &pegboard_server::auth::auth_message(&s.url, &id, &nonce),
    );
    let body = json!({ "member": id, "nonce": c["nonce"], "sig": pegboard_tunnel::b64(&sig) });
    assert_eq!(api.post("/v1/auth/token", None, body).await.0, 401);
}

#[tokio::test]
async fn removed_member_gets_no_token() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "me").await;
    let d2 = a.add_member(&api, Kind::Device, "laptop-2").await;
    let d2_id = MemberId::of(Kind::Device, &d2.public().ed25519);
    let t2 = api.login(&d2, Kind::Device).await;
    let (st, v) = a
        .add(
            &api,
            None,
            Op::Remove {
                id: d2_id.clone(),
                reason: "lost".into(),
            },
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = api.token_for(&d2, &d2_id, &s.url).await;
    assert_eq!(st, 401);
    assert_eq!(v["error"]["code"], "member_removed");
    // Naming no head, it is shown nothing of the log.
    assert_eq!(v["log"]["entries"], json!([]), "{v}");
    // Naming one, it is shown the entries after it up to its removal, no more (review m6).
    let root_id = MemberId::of(Kind::Device, &a.root.public().ed25519);
    let (st, v) = a
        .add(
            &api,
            None,
            Op::Rename {
                id: root_id,
                name: "after".into(),
            },
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let seqs = |v: &serde_json::Value| -> Vec<u64> {
        serde_json::from_value::<Vec<pegboard_tunnel::log::SignedEntry>>(
            v["log"]["entries"].clone(),
        )
        .unwrap()
        .iter()
        .map(|e| pegboard_tunnel::log::Entry::parse(&e.entry).unwrap().seq)
        .collect()
    };
    let (_, v) = api.token_for_known(&d2, &d2_id, &s.url, Some(1)).await;
    assert_eq!(seqs(&v), vec![2], "{v}");
    let (_, v) = api.token_for_known(&d2, &d2_id, &s.url, Some(0)).await;
    assert_eq!(seqs(&v), vec![1, 2], "{v}");
    // Its old token is gone too.
    assert_eq!(api.get("/v1/log", Some(&t2)).await.0, 401);
    // Someone without the key learns nothing about removal.
    let (st, v) = api.token_for(&MemberKeys::generate(), &d2_id, &s.url).await;
    assert_eq!(st, 401);
    assert_eq!(v["error"]["code"], "unauthorized");
}

#[tokio::test]
async fn token_expires_after_15_minutes() {
    let s = TestServer::start().await;
    let api = s.api();
    let a = Account::new(&s, "me").await;
    assert_eq!(api.get("/v1/log", Some(&a.token)).await.0, 200);
    s.app.clock.advance(899);
    assert_eq!(api.get("/v1/log", Some(&a.token)).await.0, 200);
    s.app.clock.advance(2);
    assert_eq!(api.get("/v1/log", Some(&a.token)).await.0, 401);
}

#[tokio::test]
async fn log_append_verifies_and_needs_the_next_seq() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "me").await;
    let k = MemberKeys::generate();
    let good = log::build(
        Some(&a.st),
        &a.root,
        Op::DeviceAdd {
            member: log::NewMember::new(Kind::Device, "d2", "macos", k.public()),
        },
        now(),
    );
    // A bad signature.
    let mut bad = good.clone();
    bad.sig[0] ^= 1;
    assert_eq!(api.append(&a.token, &bad).await.0, 422);
    // Good.
    let (st, v) = api.append(&a.token, &good).await;
    assert_eq!((st, v["seq"].as_u64()), (200, Some(1)));
    a.st.apply(&good).unwrap();
    // The same entry again, or one built on the old head: 409.
    assert_eq!(api.append(&a.token, &good).await.0, 409);
    let st0 = log::replay(&a.root.public().ed25519, &api.log(&a.token).await[..1]).unwrap();
    let k3 = MemberKeys::generate();
    let stale = log::build(
        Some(&st0),
        &a.root,
        Op::DeviceAdd {
            member: log::NewMember::new(Kind::Device, "d3", "macos", k3.public()),
        },
        now(),
    );
    assert_eq!(api.append(&a.token, &stale).await.0, 409);
    // An entry signed by another member than the token's.
    let t2 = api.login(&k, Kind::Device).await;
    let by_root = log::build(
        Some(&a.st),
        &a.root,
        Op::Rename {
            id: a.root_id(),
            name: "lap".into(),
        },
        now(),
    );
    assert_eq!(api.append(&t2, &by_root).await.0, 403);
    // A relay key that belongs to another account is refused.
    let mut b = Account::new(&s, "other").await;
    let rk = b.add_member(&api, Kind::Relay, "r").await;
    let (st, _) = a
        .add(
            &api,
            None,
            Op::RelayAdd {
                member: log::NewMember::new(Kind::Relay, "r", "macos", rk.public()),
            },
        )
        .await;
    assert_eq!(st, 409);
    // The log reads back as appended, with ?after.
    let (st, v) = api.get("/v1/log?after=0", Some(&a.token)).await;
    assert_eq!(st, 200);
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    assert_eq!(v["head"]["seq"], 1);
}

#[tokio::test]
async fn cross_account_log_and_presence_are_invisible() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut b = Account::new(&s, "b").await;
    let ra = a.add_member(&api, Kind::Relay, "ra").await;
    let rb = b.add_member(&api, Kind::Relay, "rb").await;
    let ra_id = MemberId::of(Kind::Relay, &ra.public().ed25519);
    let rb_id = MemberId::of(Kind::Relay, &rb.public().ed25519);
    {
        let st = s.app.store.lock().unwrap();
        let ida = st.account_by_name("a").unwrap().unwrap().id;
        let idb = st.account_by_name("b").unwrap().unwrap().id;
        st.presence_set(ida, &ra_id, 1, "1", "macos").unwrap();
        st.presence_set(idb, &rb_id, 1, "1", "macos").unwrap();
    }
    let la = api.log(&a.token).await;
    let lb = api.log(&b.token).await;
    assert_eq!(la.len(), 2);
    assert_eq!(lb.len(), 2);
    assert!(la.iter().all(|e| !lb.contains(e)));
    let (_, pa) = api.get("/v1/presence", Some(&a.token)).await;
    let (_, pb) = api.get("/v1/presence", Some(&b.token)).await;
    assert_eq!(pa.as_array().unwrap().len(), 1);
    assert_eq!(pa[0]["relay"], ra_id.as_str());
    assert_eq!(pa[0]["online"], false);
    assert_eq!(pb[0]["relay"], rb_id.as_str());
    // b cannot append to a's log with a's head.
    let e = log::build(
        Some(&a.st),
        &b.root,
        Op::Rename {
            id: a.root_id(),
            name: "x".into(),
        },
        now(),
    );
    let (st, _) = api.append(&b.token, &e).await;
    assert_ne!(st, 200);
    assert_eq!(api.log(&a.token).await.len(), 2);
}

#[tokio::test]
async fn cross_account_member_id_in_token_request_fails() {
    let s = TestServer::start().await;
    let api = s.api();
    let a = Account::new(&s, "a").await;
    let b = Account::new(&s, "b").await;
    // b's key signs a challenge for a's member ID.
    let (st, _) = api.token_for(&b.root, &a.root_id(), &s.url).await;
    assert_eq!(st, 401);
    // A relay ID that has the device's key bytes: not a member.
    let as_relay = MemberId::of(Kind::Relay, &a.root.public().ed25519);
    let (st, _) = api.token_for(&a.root, &as_relay, &s.url).await;
    assert_eq!(st, 401);
}

#[tokio::test]
async fn token_in_query_string_is_ignored() {
    let s = TestServer::start().await;
    let api = s.api();
    let a = Account::new(&s, "me").await;
    let (st, _) = api.get(&format!("/v1/log?token={}", a.token), None).await;
    assert_ne!(st, 200);
    let (st, _) = api
        .get(&format!("/v1/presence?access_token={}", a.token), None)
        .await;
    assert_eq!(st, 401);
    // A malformed header is not a token either.
    let (st, _) = api
        .call("GET", "/v1/log", Some(&format!("{} extra", a.token)), None)
        .await;
    assert_eq!(st, 401);
}

#[tokio::test]
async fn rate_limits_on_unauthenticated_endpoints() {
    let s = TestServer::start().await;
    let api = s.api();
    let id = MemberId::of(Kind::Device, &[1; 32]);
    for i in 0..60 {
        let (st, _) = api
            .post("/v1/auth/challenge", None, json!({ "member": id }))
            .await;
        assert_eq!(st, 200, "{i}");
    }
    // The bucket refills by one a second: a slow machine may get a token or two more.
    let mut refused = false;
    for _ in 0..10 {
        if api
            .post("/v1/auth/challenge", None, json!({ "member": id }))
            .await
            .0
            == 429
        {
            refused = true;
            break;
        }
    }
    assert!(refused);
    // 20 failed token requests block the address for 15 minutes.
    s.app.clock.advance(120);
    let body = json!({ "member": id, "nonce": pegboard_tunnel::b64(&[0; 32]), "sig": pegboard_tunnel::b64(&[0; 64]) });
    for _ in 0..20 {
        assert_eq!(api.post("/v1/auth/token", None, body.clone()).await.0, 401);
    }
    assert_eq!(api.post("/v1/auth/token", None, body.clone()).await.0, 429);
    assert_eq!(
        api.post("/v1/auth/challenge", None, json!({ "member": id }))
            .await
            .0,
        429
    );
    assert_eq!(
        api.post(
            "/v1/bootstrap",
            None,
            json!({ "code": "x", "entry": "e30", "sig": "x" })
        )
        .await
        .0,
        429
    );
    s.app.clock.advance(901);
    assert_eq!(
        api.post("/v1/auth/challenge", None, json!({ "member": id }))
            .await
            .0,
        200
    );
    // Wrong bootstrap codes count too.
    for _ in 0..20 {
        assert_eq!(
            api.post(
                "/v1/bootstrap",
                None,
                json!({ "code": "wrong", "entry": "e30", "sig": pegboard_tunnel::b64(&[0; 64]) })
            )
            .await
            .0,
            401
        );
    }
    assert_eq!(
        api.post(
            "/v1/bootstrap",
            None,
            json!({ "code": "wrong", "entry": "e30", "sig": "x" })
        )
        .await
        .0,
        429
    );
}

#[tokio::test]
async fn log_appends_are_limited_per_account() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "me").await;
    let mut last = 200;
    for i in 0..31 {
        let (st, _) = a
            .add(
                &api,
                None,
                Op::Rename {
                    id: a.root_id(),
                    name: format!("lap{i}"),
                },
            )
            .await;
        last = st;
        if st != 200 {
            assert_eq!(i, 30);
        }
    }
    assert_eq!(last, 429);
}

#[test]
fn forwarded_for_only_with_trust_proxy() {
    use axum::http::HeaderMap;
    let mut h = HeaderMap::new();
    h.append(
        "x-forwarded-for",
        "203.0.113.9, 198.51.100.7".parse().unwrap(),
    );
    let peer = Some(pegboard_server::Peer("127.0.0.1:5000".parse().unwrap()));
    let app = |trust| {
        App::new(
            Config {
                public_url: "https://pegboard.example.invalid".into(),
                trust_proxy: trust,
                timings: Default::default(),
            },
            Store::memory().unwrap(),
            Box::new(|_| {}),
        )
    };
    assert_eq!(
        pegboard_server::http::client_ip(&app(false), &h, peer),
        "127.0.0.1"
    );
    // The proxy appends the address it saw: the last one counts.
    assert_eq!(
        pegboard_server::http::client_ip(&app(true), &h, peer),
        "198.51.100.7"
    );
    let mut junk = HeaderMap::new();
    junk.append("x-forwarded-for", "not-an-ip".parse().unwrap());
    assert_eq!(
        pegboard_server::http::client_ip(&app(true), &junk, peer),
        "127.0.0.1"
    );
}

/// Strings that must never show: tokens, codes and key seeds, in their usual encodings.
fn secrets_absent(hay: &str, secrets: &[String]) {
    for s in secrets {
        assert!(
            !hay.contains(s.as_str()),
            "a secret shows up: {}…",
            &s[..6.min(s.len())]
        );
    }
}

async fn exercise() -> (TestServer, Vec<String>) {
    let s = TestServer::start().await;
    let api = s.api();
    let code = s.add_account("me");
    let k = MemberKeys::generate();
    api.bootstrap(&code, &k, "laptop").await;
    let tok = api.login(&k, Kind::Device).await;
    api.log(&tok).await;
    // A failing bootstrap with a guessed code and a failing token.
    api.post(
        "/v1/bootstrap",
        None,
        json!({ "code": "guessed-code-1234", "entry": "e30", "sig": "x" }),
    )
    .await;
    let other = MemberKeys::generate();
    api.token_for(
        &other,
        &MemberId::of(Kind::Device, &k.public().ed25519),
        &s.url,
    )
    .await;
    let seed = k.seed();
    let secrets = vec![
        tok,
        code.clone(),
        code.to_uppercase(),
        "guessed-code-1234".into(),
        pegboard_tunnel::b64(&seed[..32]),
        pegboard_tunnel::b64(&seed[32..]),
        data_encoding_hex(&seed[..32]),
    ];
    (s, secrets)
}

fn data_encoding_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[tokio::test]
async fn audit_records_events_without_secrets() {
    let (s, secrets) = exercise().await;
    let dump = s.dump();
    secrets_absent(&dump, &secrets);
    let rows = s.app.store.lock().unwrap().audit_rows(None, 0).unwrap();
    let events: Vec<&str> = rows.iter().map(|r| r.event.as_str()).collect();
    for e in [
        "account.add",
        "bootstrap",
        "auth.ok",
        "auth.fail",
        "bootstrap.fail",
    ] {
        assert!(events.contains(&e), "{e} in {events:?}");
    }
}

#[tokio::test]
async fn server_never_logs_secrets() {
    let (s, secrets) = exercise().await;
    secrets_absent(&s.logs(), &secrets);
}

/// Phase 5 design S3: each member reports its own log rules; the list shows only the
/// account's alive members; values out of range are refused.
#[tokio::test]
async fn features_are_reported_by_each_member_about_itself() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let b = Account::new(&s, "b").await;
    let r = a.add_member(&api, Kind::Relay, "r").await;
    let r_id = MemberId::of(Kind::Relay, &r.public().ed25519);
    let rt = api.login(&r, Kind::Relay).await;
    for (tok, f) in [(&a.token, 2), (&rt, 1), (&b.token, 2)] {
        let (st, v) = api
            .post(
                "/v1/features",
                Some(tok),
                serde_json::json!({ "logFeatures": f }),
            )
            .await;
        assert_eq!(st, 200, "{v}");
    }
    for bad in [
        serde_json::json!({ "logFeatures": 0 }),
        serde_json::json!({ "logFeatures": 1001 }),
        serde_json::json!({ "logFeatures": 2, "member": r_id.as_str() }),
    ] {
        let (st, _) = api.post("/v1/features", Some(&a.token), bad).await;
        assert!((400..500).contains(&st), "{st}");
    }
    let (_, v) = api.get("/v1/features", Some(&a.token)).await;
    let mut got: Vec<(String, u64)> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["member"].as_str().unwrap().to_owned(),
                r["logFeatures"].as_u64().unwrap(),
            )
        })
        .collect();
    got.sort();
    let mut want = vec![(a.root_id().to_string(), 2), (r_id.to_string(), 1)];
    want.sort();
    assert_eq!(got, want);
    // A report older than a week counts as phase 4.
    s.app.clock.advance(8 * 24 * 3600);
    let at = api.login(&a.root, Kind::Device).await;
    let (_, v) = api.get("/v1/features", Some(&at)).await;
    assert!(
        v.as_array().unwrap().iter().all(|r| r["logFeatures"] == 1),
        "{v}"
    );
    let (st, _) = api
        .post(
            "/v1/features",
            Some(&at),
            serde_json::json!({ "logFeatures": 2 }),
        )
        .await;
    assert_eq!(st, 200);
    a.token = at;
    // A removed member drops out.
    let (st, _) = a
        .add(
            &api,
            None,
            Op::Remove {
                id: r_id.clone(),
                reason: "gone".into(),
            },
        )
        .await;
    assert_eq!(st, 200);
    let (_, v) = api.get("/v1/features", Some(&a.token)).await;
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["logFeatures"], 2);
}

#[test]
fn a_schema_1_store_is_brought_to_schema_2() {
    let dir = tempfile::tempdir().unwrap();
    {
        let c = rusqlite::Connection::open(dir.path().join("pegboard.sqlite3")).unwrap();
        c.execute_batch("CREATE TABLE accounts(id INTEGER PRIMARY KEY);")
            .unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
    }
    let st = pegboard_server::store::Store::open(dir.path()).unwrap();
    let v: i64 = st
        .conn()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, pegboard_server::store::SCHEMA);
    assert!(st.features(1).unwrap().is_empty());
    assert!(st.blob_get(1, "settings").unwrap().is_none());
}

#[test]
fn a_schema_2_store_is_brought_to_schema_3() {
    let dir = tempfile::tempdir().unwrap();
    {
        let c = rusqlite::Connection::open(dir.path().join("pegboard.sqlite3")).unwrap();
        c.execute_batch(
            "CREATE TABLE accounts(id INTEGER PRIMARY KEY);
             CREATE TABLE features(account INTEGER, member TEXT, log_features INTEGER,
               reported_at INTEGER, PRIMARY KEY(account, member));",
        )
        .unwrap();
        c.pragma_update(None, "user_version", 2).unwrap();
    }
    let st = pegboard_server::store::Store::open(dir.path()).unwrap();
    let v: i64 = st
        .conn()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, 3);
    assert!(st.blob_get(1, "settings").unwrap().is_none());
}

/// Seals `plain` as the next settings version of `a` (a key epoch first when there is
/// none) and logs it; the blob.
async fn log_settings(
    a: &mut Account,
    api: &pegboard_testkit::Api,
    key: &mut Option<pegboard_tunnel::acctkey::AccountKey>,
    plain: &[u8],
) -> Vec<u8> {
    use pegboard_tunnel::acctkey;
    if key.is_none() {
        let k = acctkey::AccountKey::generate(a.st.epoch() + 1);
        let wraps = acctkey::wrap_all(&k, &a.st).unwrap();
        let (st, v) = a
            .add(
                api,
                None,
                Op::KeyEpoch {
                    epoch: k.epoch(),
                    wraps,
                },
            )
            .await;
        assert_eq!(st, 200, "{v}");
        *key = Some(k);
    }
    let k = key.as_ref().unwrap();
    let version = a.st.settings().map(|s| s.version).unwrap_or(0) + 1;
    let account = a.st.account.clone();
    let blob = acctkey::seal_settings(k, &account, version, plain).unwrap();
    let (st, v) = a
        .add(
            api,
            None,
            Op::SettingsSet {
                settings: acctkey::settings_ref(k.epoch(), version, &blob),
            },
        )
        .await;
    assert_eq!(st, 200, "{v}");
    blob
}

#[tokio::test]
async fn blob_put_requires_the_logged_hash() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "a").await;
    let mut b = Account::new(&s, "b").await;
    let put = |blob: &[u8]| serde_json::json!({ "blob": pegboard_tunnel::b64(blob) });
    // Nothing logged: nothing taken, nothing to get.
    let (st, _) = api
        .call("PUT", "/v1/blobs/settings", Some(&a.token), Some(put(b"x")))
        .await;
    assert_eq!(st, 409);
    let (st, _) = api.get("/v1/blobs/settings", Some(&a.token)).await;
    assert_eq!(st, 404);

    let mut key = None;
    let first = log_settings(&mut a, &api, &mut key, br#"{"v":1}"#).await;
    // Another blob than the logged one (same size, one byte changed) is refused.
    let mut other = first.clone();
    other[30] ^= 1;
    let (st, _) = api
        .call(
            "PUT",
            "/v1/blobs/settings",
            Some(&a.token),
            Some(put(&other)),
        )
        .await;
    assert_eq!(st, 409);
    let (st, v) = api
        .call(
            "PUT",
            "/v1/blobs/settings",
            Some(&a.token),
            Some(put(&first)),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = api.get("/v1/blobs/settings", Some(&a.token)).await;
    assert_eq!(st, 200);
    assert_eq!(
        pegboard_tunnel::unb64_vec(v["blob"].as_str().unwrap()).unwrap(),
        first
    );
    // A newer settings.set: the old blob is no longer taken (no rollback through PUT).
    let second = log_settings(&mut a, &api, &mut key, br#"{"v":2}"#).await;
    let (st, _) = api
        .call(
            "PUT",
            "/v1/blobs/settings",
            Some(&a.token),
            Some(put(&first)),
        )
        .await;
    assert_eq!(st, 409);
    let (st, _) = api
        .call(
            "PUT",
            "/v1/blobs/settings",
            Some(&a.token),
            Some(put(&second)),
        )
        .await;
    assert_eq!(st, 200);
    // Another account sees none of it and cannot put a's blob as its own.
    let (st, _) = api.get("/v1/blobs/settings", Some(&b.token)).await;
    assert_eq!(st, 404);
    let (st, _) = api
        .call(
            "PUT",
            "/v1/blobs/settings",
            Some(&b.token),
            Some(put(&second)),
        )
        .await;
    assert_eq!(st, 409);
    let mut bkey = None;
    let _ = log_settings(&mut b, &api, &mut bkey, br#"{"v":1}"#).await;
    let (st, _) = api
        .call(
            "PUT",
            "/v1/blobs/settings",
            Some(&b.token),
            Some(put(&second)),
        )
        .await;
    assert_eq!(st, 409);
    // A blob of the largest size goes through the body limit.
    let big = vec![b' '; pegboard_tunnel::acctkey::MAX_PLAIN];
    let mut big_json = br#"{"v":1}"#.to_vec();
    big_json.extend_from_slice(&big[..big.len() - big_json.len()]);
    let blob = log_settings(&mut a, &api, &mut key, &big_json).await;
    let (st, v) = api
        .call(
            "PUT",
            "/v1/blobs/settings",
            Some(&a.token),
            Some(put(&blob)),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    // No token, no blob.
    let (st, _) = api.get("/v1/blobs/settings", None).await;
    assert_eq!(st, 401);
}
