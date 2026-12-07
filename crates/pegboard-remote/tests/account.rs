//! The client's account commands against a real server (task 9).

mod common;

use common::*;
use pegboard_remote::account::{self, Approved};
use pegboard_remote::keystore::KeyStore;
use pegboard_remote::state;
use pegboard_testkit::TestServer;
use pegboard_tunnel::log::Level;
use pegboard_tunnel::{Kind, MemberId};

#[tokio::test]
async fn bootstrap_login_pins_its_own_key_as_root() {
    let s = TestServer::start().await;
    let m = first_device(&s, "me").await;
    let st = m.state(Kind::Device).unwrap();
    let keys = m.store.load(Kind::Device, &s.url).unwrap().unwrap();
    assert_eq!(st.root, keys.public().ed25519);
    assert_eq!(st.me, MemberId::of(Kind::Device, &keys.public().ed25519));
    assert_eq!(st.head.seq, 0);
    assert_eq!(st.server, s.url);
    assert!(pegboard_remote::keystore::is_private_file(
        &state::state_path(&m.home(), Kind::Device)
    ));
    // A second login on the same home is refused.
    let code = s.add_account("other");
    let (_d, ca) = ca_file(&s);
    let e = account::login_bootstrap(&m.home(), &m.store, &s.url, Some(&ca), &code, "x")
        .await
        .unwrap_err();
    assert!(e.to_string().contains("logout"), "{e}");
    // A wrong code changes nothing.
    let m2 = Member::new();
    let e = account::login_bootstrap(&m2.home(), &m2.store, &s.url, Some(&ca), "wrong", "x")
        .await
        .unwrap_err();
    assert_eq!(e.server_code(), Some("unauthorized"));
    assert!(m2.state(Kind::Device).is_none());
}

#[tokio::test]
async fn second_device_pairs_and_verifies_the_log_from_root() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let b = Member::new();
    let mut ui = Ui::new(true);
    let (joined, approved) = pair(&s, &a, &b, Kind::Device, "laptop-2", &mut ui).await;
    let st = joined.unwrap();
    assert!(matches!(
        approved.unwrap(),
        Approved::Added {
            kind: Kind::Device,
            ..
        }
    ));
    let ast = a.state(Kind::Device).unwrap();
    assert_eq!(st.root, ast.root);
    assert_eq!(st.account, ast.account);
    assert_eq!(st.head, ast.head);
    assert_eq!(st.head.seq, 1);
    // The new device can make entries of its own.
    account::rename(&b.home(), &b.store, "laptop", Kind::Device, "old-laptop")
        .await
        .unwrap();
    // A relay joins the same way.
    let r = Member::new();
    let (joined, approved) = pair(&s, &a, &r, Kind::Relay, "office-mac", &mut Ui::new(true)).await;
    let rst = joined.unwrap();
    assert_eq!(rst.me.kind(), Kind::Relay);
    assert!(state::state_path(&r.home(), Kind::Relay).exists());
    assert!(matches!(
        approved.unwrap(),
        Approved::Added {
            kind: Kind::Relay,
            ..
        }
    ));
}

#[tokio::test]
async fn approve_shows_kind_name_os_fingerprint_and_peer_ip() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let r = Member::new();
    let mut ui = Ui::new(true);
    let (joined, _) = pair(&s, &a, &r, Kind::Relay, "office-mac", &mut ui).await;
    joined.unwrap();
    let shown = ui.shown.lock().unwrap().clone();
    assert_eq!(shown.len(), 1);
    let req = &shown[0];
    assert_eq!(req.kind, Kind::Relay);
    assert_eq!(req.name, "office-mac");
    assert_eq!(req.os, account::this_os());
    assert_eq!(req.version, "0.1.0-dev");
    assert_eq!(req.ip, "127.0.0.1");
    let keys = r.store.load(Kind::Relay, &s.url).unwrap().unwrap();
    assert_eq!(req.fingerprint, keys.public().fingerprint());
    // With a relay this device manages, a new device is offered `use` on it.
    let d = Member::new();
    let mut ui = Ui::new(true);
    ui.grant = true;
    let (joined, approved) = pair(&s, &a, &d, Kind::Device, "phone", &mut ui).await;
    let dst = joined.unwrap();
    assert_eq!(ui.asked_grants.lock().unwrap().as_slice(), ["office-mac"]);
    match approved.unwrap() {
        Approved::Added { granted, .. } => assert_eq!(granted, ["office-mac"]),
        x => panic!("{x:?}"),
    }
    // The grant is in the log the new device verified.
    let api = account::api_for(&d.home(), &d.store, &dst).unwrap();
    let mut dst = dst;
    let (v, _) = account::sync_log(&d.home(), &api, &mut dst).await.unwrap();
    assert_eq!(
        v.levels(&MemberId::of(Kind::Relay, &keys.public().ed25519), &dst.me),
        vec![Level::Use]
    );
}

#[tokio::test]
async fn declined_approval_adds_nothing() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let b = Member::new();
    let (joined, approved) = pair(&s, &a, &b, Kind::Device, "intruder", &mut Ui::new(false)).await;
    assert_eq!(approved.unwrap(), Approved::Declined);
    assert!(joined.unwrap_err().to_string().contains("said no"));
    assert!(b.state(Kind::Device).is_none());
    let mut st = a.state(Kind::Device).unwrap();
    let api = account::api_for(&a.home(), &a.store, &st).unwrap();
    let (v, _) = account::sync_log(&a.home(), &api, &mut st).await.unwrap();
    assert_eq!(v.len(), 1);
    // A wrong code: both sides fail, nothing is added.
    let c = Member::new();
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let mut tx = Some(tx);
    let (_d, ca) = ca_file(&s);
    let home = c.home();
    let join = async {
        let mut show = |code: &str| {
            let _ = tx.take().unwrap().send(code.to_owned());
        };
        account::join(
            &home,
            &c.store,
            Kind::Device,
            &s.url,
            Some(&ca),
            "c",
            "1",
            &mut show,
        )
        .await
    };
    let ahome = a.home();
    let approve = async {
        let code = rx.await.unwrap();
        let wrong = format!("{}-000000", &code[..4]);
        account::approve(&ahome, &a.store, &wrong, &mut Ui::new(true)).await
    };
    let (j, ap) = tokio::join!(join, approve);
    assert!(j.is_err() && ap.is_err());
    let (v, _) = account::sync_log(&a.home(), &api, &mut st).await.unwrap();
    assert_eq!(v.len(), 1);
}

#[tokio::test]
async fn log_changes_are_told_once() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let b = Member::new();
    let (joined, _) = pair(&s, &a, &b, Kind::Device, "laptop-2", &mut Ui::new(true)).await;
    let mut bst = joined.unwrap();
    // a adds a relay; b hears it once.
    let r = Member::new();
    pair(&s, &a, &r, Kind::Relay, "office-mac", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    let api = account::api_for(&b.home(), &b.store, &bst).unwrap();
    let (_, notices) = account::sync_log(&b.home(), &api, &mut bst).await.unwrap();
    assert_eq!(
        notices,
        [
            "relay office-mac added by laptop",
            "laptop may recording.read, screen.view, confirm relay office-mac (granted by laptop)"
        ]
    );
    let (_, again) = account::sync_log(&b.home(), &api, &mut bst).await.unwrap();
    assert!(again.is_empty());
    // And it is remembered across runs (the state file).
    let mut fresh = b.state(Kind::Device).unwrap();
    let (_, again) = account::sync_log(&b.home(), &api, &mut fresh)
        .await
        .unwrap();
    assert!(again.is_empty());
}

#[tokio::test]
async fn rollback_and_fork_are_refused() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let b = Member::new();
    pair(&s, &a, &b, Kind::Device, "laptop-2", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    let mut st = a.state(Kind::Device).unwrap();
    assert_eq!(st.head.seq, 1);
    let api = account::api_for(&a.home(), &a.store, &st).unwrap();
    // The server forgets the last entry.
    let saved: (Vec<u8>, Vec<u8>, Vec<u8>) = {
        let db = s.app.store.lock().unwrap();
        let row = db
            .conn()
            .query_row("SELECT hash, entry, sig FROM log WHERE seq = 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        db.conn()
            .execute("DELETE FROM log WHERE seq = 1", [])
            .unwrap();
        row
    };
    s.app.forget_state(1);
    let e = account::sync_log(&a.home(), &api, &mut st)
        .await
        .unwrap_err();
    assert!(
        matches!(
            e,
            pegboard_remote::RemoteError::Log(pegboard_tunnel::log::LogError::Rollback { .. })
        ),
        "{e}"
    );
    assert_eq!(st.head.seq, 1);
    // The server shows another entry at the same number.
    {
        let db = s.app.store.lock().unwrap();
        let mut entry = saved.1.clone();
        let i = entry.iter().position(|&c| c == b'l').unwrap();
        entry[i] = b'L';
        db.conn()
            .execute(
                "INSERT INTO log(account, seq, hash, entry, sig) VALUES(1, 1, ?1, ?2, ?3)",
                rusqlite::params![saved.0, entry, saved.2],
            )
            .unwrap();
    }
    let e = account::sync_log(&a.home(), &api, &mut st)
        .await
        .unwrap_err();
    assert!(
        matches!(
            e,
            pegboard_remote::RemoteError::Log(pegboard_tunnel::log::LogError::Fork { seq: 1 })
        ),
        "{e}"
    );
    let rpc: pegboard_protocol::RpcError = e.into();
    assert_eq!(rpc.code, "log_fork");
}

#[tokio::test]
async fn logout_removes_itself_and_forgets_keys() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let b = Member::new();
    let bst = pair(&s, &a, &b, Kind::Device, "laptop-2", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    account::logout(&b.home(), &b.store).await.unwrap();
    assert!(b.state(Kind::Device).is_none());
    assert!(b.store.load(Kind::Device, &s.url).unwrap().is_none());
    assert!(!state::token_path(&b.home(), Kind::Device).exists());
    let mut ast = a.state(Kind::Device).unwrap();
    let api = account::api_for(&a.home(), &a.store, &ast).unwrap();
    let (v, notices) = account::sync_log(&a.home(), &api, &mut ast).await.unwrap();
    assert!(!v.alive(&bst.me));
    assert_eq!(notices, ["device laptop-2 removed by laptop-2"]);
    // Commands now say: not logged in.
    let e = account::remove(&b.home(), &b.store, "laptop", Kind::Device, "x")
        .await
        .unwrap_err();
    assert!(matches!(e, pegboard_remote::RemoteError::NotLoggedIn));
}

/// A device another one removed logs out all the same: its key and state are forgotten.
#[tokio::test]
async fn logout_after_being_removed_forgets_keys() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let b = Member::new();
    pair(&s, &a, &b, Kind::Device, "laptop-2", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    account::remove(&a.home(), &a.store, "laptop-2", Kind::Device, "lost")
        .await
        .unwrap();
    // Its cached token is gone server-side; the next one is refused as removed.
    std::fs::remove_file(state::token_path(&b.home(), Kind::Device)).ok();
    account::logout(&b.home(), &b.store).await.unwrap();
    assert!(b.state(Kind::Device).is_none());
    assert!(b.store.load(Kind::Device, &s.url).unwrap().is_none());
}

#[tokio::test]
async fn device_remove_by_name_and_id() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let b = Member::new();
    let c = Member::new();
    let bst = pair(&s, &a, &b, Kind::Device, "laptop-2", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    let cst = pair(&s, &a, &c, Kind::Device, "phone", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    assert_eq!(
        account::remove(&a.home(), &a.store, "LAPTOP-2", Kind::Device, "lost")
            .await
            .unwrap(),
        bst.me
    );
    assert_eq!(
        account::remove(&a.home(), &a.store, cst.me.as_str(), Kind::Device, "lost")
            .await
            .unwrap(),
        cst.me
    );
    // Removed: not found again; a relay is not a device.
    assert!(
        account::remove(&a.home(), &a.store, "laptop-2", Kind::Device, "x")
            .await
            .is_err()
    );
    let r = Member::new();
    pair(&s, &a, &r, Kind::Relay, "office", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    assert!(
        account::remove(&a.home(), &a.store, "office", Kind::Device, "x")
            .await
            .is_err()
    );
    // b is out: its token and its key do nothing.
    let mut bst2 = bst.clone();
    let api = account::api_for(&b.home(), &b.store, &bst).unwrap();
    let e = account::sync_log(&b.home(), &api, &mut bst2)
        .await
        .unwrap_err();
    assert_eq!(e.server_code(), Some("member_removed"));
}

#[tokio::test]
async fn http_server_url_is_refused() {
    let s = TestServer::start().await;
    let m = Member::new();
    let code = s.add_account("me");
    for url in [
        s.url.replace("https://", "http://"),
        "pegboard.example.invalid".into(),
        format!("{}/path", s.url),
    ] {
        let e = account::login_bootstrap(&m.home(), &m.store, &url, None, &code, "laptop")
            .await
            .unwrap_err();
        assert!(e.to_string().contains("https://"), "{e}");
    }
    // Without the CA, the test server's certificate is not trusted.
    let e = account::login_bootstrap(&m.home(), &m.store, &s.url, None, &code, "laptop")
        .await
        .unwrap_err();
    assert!(matches!(e, pegboard_remote::RemoteError::Net(_)), "{e}");
    assert!(m.state(Kind::Device).is_none());
}

#[tokio::test]
async fn token_cache_is_0600_and_dropped_on_401() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let mut st = a.state(Kind::Device).unwrap();
    let api = account::api_for(&a.home(), &a.store, &st).unwrap();
    account::sync_log(&a.home(), &api, &mut st).await.unwrap();
    let cache = state::token_path(&a.home(), Kind::Device);
    assert!(pegboard_remote::keystore::is_private_file(&cache));
    let first = std::fs::read(&cache).unwrap();
    // The server forgets every token (a restart with a wiped table): the next call gets a
    // 401, drops the cache, signs again and goes on.
    s.app
        .store
        .lock()
        .unwrap()
        .conn()
        .execute("DELETE FROM tokens", [])
        .unwrap();
    let api = account::api_for(&a.home(), &a.store, &st).unwrap();
    account::sync_log(&a.home(), &api, &mut st).await.unwrap();
    let second = std::fs::read(&cache).unwrap();
    assert_ne!(first, second);
    assert!(pegboard_remote::keystore::is_private_file(&cache));
}

#[tokio::test]
async fn client_never_logs_secrets() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let b = Member::new();
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let mut tx = Some(tx);
    let (_d, ca) = ca_file(&s);
    let home = b.home();
    let join = async {
        let mut show = |code: &str| {
            let _ = tx.take().unwrap().send(code.to_owned());
        };
        account::join(
            &home,
            &b.store,
            Kind::Device,
            &s.url,
            Some(&ca),
            "laptop-2",
            "1",
            &mut show,
        )
        .await
    };
    let ahome = a.home();
    let code_seen = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let cs = code_seen.clone();
    let approve = async move {
        let code = rx.await.unwrap();
        *cs.lock().unwrap() = code.clone();
        account::approve(&ahome, &a.store, &code, &mut Ui::new(true)).await
    };
    let (j, ap) = tokio::join!(join, approve);
    j.unwrap();
    ap.unwrap();
    let code = code_seen.lock().unwrap().clone();
    let token =
        String::from_utf8(std::fs::read(state::token_path(&b.home(), Kind::Device)).unwrap())
            .unwrap();
    let token: serde_json::Value = serde_json::from_str(&token).unwrap();
    let token = token["token"].as_str().unwrap().to_owned();
    let seed = b.store.load(Kind::Device, &s.url).unwrap().unwrap().seed();
    let secrets = [
        token.clone(),
        code[5..].to_owned(),
        pegboard_tunnel::b64(&seed[..32]),
        pegboard_tunnel::b64(&seed[32..]),
    ];
    // Not in the state file, not in the server's logs or store, not in errors.
    let state_text = std::fs::read_to_string(state::state_path(&b.home(), Kind::Device)).unwrap();
    let errors = [
        format!(
            "{}",
            pegboard_remote::RemoteError::Server {
                status: 401,
                code: "x".into(),
                message: "y".into()
            }
        ),
        format!("{:?}", b.store.load(Kind::Device, &s.url).unwrap().unwrap()),
    ];
    for hay in [state_text, s.logs(), s.dump(), errors.join("\n")] {
        for sec in &secrets {
            assert!(
                !hay.contains(sec.as_str()),
                "a secret shows: {}…",
                &sec[..4]
            );
        }
    }
}

/// Review of task 2, I1: approving a relay gives the approver use and manage by the entry,
/// and the phase 5 defaults by a grant of their own once every member reports phase 5.
#[tokio::test]
async fn approving_a_relay_grants_the_phase5_defaults_by_their_own_entry() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let r = Member::new();
    let (joined, approved) = pair(&s, &a, &r, Kind::Relay, "office-mac", &mut Ui::new(true)).await;
    let rst = joined.unwrap();
    match approved.unwrap() {
        Approved::Added { defaults, .. } => assert!(defaults),
        x => panic!("{x:?}"),
    }
    let mut st = a.state(Kind::Device).unwrap();
    let api = account::api_for(&a.home(), &a.store, &st).unwrap();
    let (v, entries) = {
        let (v, _, e) = account::sync_log_entries(&a.home(), &api, &mut st)
            .await
            .unwrap();
        (v, e)
    };
    assert_eq!(
        v.levels(&rst.me, &st.me),
        vec![
            Level::Use,
            Level::Manage,
            Level::RecordingRead,
            Level::ScreenView,
            Level::Confirm
        ]
    );
    let last = pegboard_tunnel::log::Entry::parse(&entries.last().unwrap().entry).unwrap();
    assert!(matches!(last.op, pegboard_tunnel::log::Op::Grant { .. }));
}

/// The version gate: a phase 5 grant waits while a member reports phase 4 rules; taking
/// levels back does not wait.
#[tokio::test]
async fn phase5_grant_waits_for_a_member_on_phase4() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let r = Member::new();
    let (joined, _) = pair(&s, &a, &r, Kind::Relay, "office-mac", &mut Ui::new(true)).await;
    let rst = joined.unwrap();
    // The relay says it runs phase 4 rules.
    let rapi = account::api_for(&r.home(), &r.store, &rst).unwrap();
    let me = a.state(Kind::Device).unwrap().me.to_string();
    let me = me.as_str();
    rapi.call(
        "POST",
        "/v1/features",
        Some(serde_json::json!({ "logFeatures": 1 })),
    )
    .await
    .unwrap();
    let e = account::grant(
        &a.home(),
        &a.store,
        "office-mac",
        me,
        vec![Level::ScreenInput],
        true,
    )
    .await
    .unwrap_err();
    assert_eq!(
        pegboard_protocol::RpcError::from(e).code,
        pegboard_protocol::codes::MEMBER_OUTDATED
    );
    // Phase 4 entries are not held up: giving use, taking manage back.
    account::grant(
        &a.home(),
        &a.store,
        "office-mac",
        me,
        vec![Level::Use],
        true,
    )
    .await
    .unwrap();
    account::grant(
        &a.home(),
        &a.store,
        "office-mac",
        me,
        vec![Level::Manage],
        false,
    )
    .await
    .unwrap();
    // Nor is taking back phase 5 levels ("all": only those it holds).
    account::grant(
        &a.home(),
        &a.store,
        "office-mac",
        me,
        Level::ALL.to_vec(),
        false,
    )
    .await
    .unwrap();
    let mut st = a.state(Kind::Device).unwrap();
    let api = account::api_for(&a.home(), &a.store, &st).unwrap();
    let (v, _, entries) = account::sync_log_entries(&a.home(), &api, &mut st)
        .await
        .unwrap();
    assert!(v.levels(&rst.me, &st.me).is_empty());
    // "all" came as two entries: use first (a phase 4 member applies it), then the rest.
    let ops: Vec<_> = entries[entries.len() - 2..]
        .iter()
        .map(|e| pegboard_tunnel::log::Entry::parse(&e.entry).unwrap().op)
        .collect();
    match (&ops[0], &ops[1]) {
        (
            pegboard_tunnel::log::Op::Ungrant { levels: a, .. },
            pegboard_tunnel::log::Op::Ungrant { levels: b, .. },
        ) => {
            assert_eq!(a, &vec![Level::Use]);
            assert!(b.iter().all(|l| l.is_phase5()) && !b.is_empty(), "{b:?}");
        }
        x => panic!("{x:?}"),
    }
    // Once the relay reports phase 5 rules, the gate lets the entry through (the log then
    // refuses it: this device gave its manage away above).
    rapi.report_features().await.unwrap();
    let e = account::grant(
        &a.home(),
        &a.store,
        "office-mac",
        me,
        vec![Level::ScreenView],
        true,
    )
    .await
    .unwrap_err();
    assert!(matches!(e, pegboard_remote::RemoteError::Log(_)), "{e:?}");
}

/// The defaults wait at most the time given; while a member reports phase 4 they fail
/// (`approve` then says `defaults: false`).
#[tokio::test]
async fn phase5_defaults_give_up_after_the_wait() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let r = Member::new();
    let (joined, _) = pair(&s, &a, &r, Kind::Relay, "office-mac", &mut Ui::new(true)).await;
    let rst = joined.unwrap();
    let rapi = account::api_for(&r.home(), &r.store, &rst).unwrap();
    rapi.call(
        "POST",
        "/v1/features",
        Some(serde_json::json!({ "logFeatures": 1 })),
    )
    .await
    .unwrap();
    let mut st = a.state(Kind::Device).unwrap();
    let api = account::api_for(&a.home(), &a.store, &st).unwrap();
    let t = std::time::Instant::now();
    let e = account::grant_phase5_defaults(
        &a.home(),
        &api,
        &mut st,
        &rst.me,
        std::time::Duration::from_millis(600),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(e, pegboard_remote::RemoteError::OldMember(_)),
        "{e:?}"
    );
    assert!(t.elapsed() >= std::time::Duration::from_millis(600));
}

/// What the server says about members' rules only decides availability: a server that
/// hides the list or answers 404 holds phase 5 entries back.
#[tokio::test]
async fn a_server_that_hides_features_holds_phase5_entries_back() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let r = Member::new();
    pair(&s, &a, &r, Kind::Relay, "office-mac", &mut Ui::new(true))
        .await
        .0
        .unwrap();
    let me = a.state(Kind::Device).unwrap().me.to_string();
    for lie in [Ok(serde_json::json!([])), Err(404)] {
        *s.app.hostile.features_lie.lock().unwrap() = Some(lie);
        let e = account::grant(
            &a.home(),
            &a.store,
            "office-mac",
            &me,
            vec![Level::ScreenInput],
            true,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(e, pegboard_remote::RemoteError::OldMember(_)),
            "{e:?}"
        );
    }
    // Malformed: an error, not a pass.
    *s.app.hostile.features_lie.lock().unwrap() = Some(Ok(serde_json::json!([{ "member": 1 }])));
    assert!(account::grant(
        &a.home(),
        &a.store,
        "office-mac",
        &me,
        vec![Level::ScreenInput],
        true,
    )
    .await
    .is_err());
    *s.app.hostile.features_lie.lock().unwrap() = None;
    account::grant(
        &a.home(),
        &a.store,
        "office-mac",
        &me,
        vec![Level::ScreenInput],
        true,
    )
    .await
    .unwrap();
}
