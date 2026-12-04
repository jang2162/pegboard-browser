//! The relay against a real server and a fake daemon (task 10).

mod common;

use common::*;
use pegboard_core::paths::{paths_in, Paths};
use pegboard_protocol::{codes, RpcError};
use pegboard_remote::account;
use pegboard_remote::client::Stream;
use pegboard_remote::keystore::{FileStore, KeyStore};
use pegboard_remote::relay::filter::LocalDaemon;
use pegboard_remote::relay::run::{run, Opts};
use pegboard_remote::state::{self, RemoteState};
use pegboard_testkit::TestServer;
use pegboard_tunnel::log::{Level, Op};
use pegboard_tunnel::{Kind, MemberId};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

use pegboard_testkit::fake::Fake;

struct Rig {
    s: TestServer,
    a: Member,
    relay: Member,
    relay_id: MemberId,
    fake: Arc<Fake>,
    task: tokio::task::JoinHandle<i32>,
    _daemon: tokio::task::JoinHandle<()>,
}

fn short_home() -> tempfile::TempDir {
    // A unix socket path must be short: a temporary directory under /tmp.
    tempfile::Builder::new()
        .prefix("pbr")
        .tempdir_in("/tmp")
        .unwrap()
}

async fn start_relay(
    relay: &Member,
    opts: Opts,
) -> (
    Arc<Fake>,
    tokio::task::JoinHandle<i32>,
    tokio::task::JoinHandle<()>,
) {
    let paths = paths_in(&relay.home());
    std::fs::create_dir_all(&paths.home).unwrap();
    let (fake, daemon) = pegboard_testkit::fake::serve(&paths).await;
    let keys = relay.dir.path().join("keys");
    let task = tokio::spawn(async move {
        let store = FileStore::new(keys);
        run(
            &paths,
            &store,
            Arc::new(LocalDaemon {
                paths: paths.clone(),
            }),
            opts,
        )
        .await
    });
    (fake, task, daemon)
}

impl Rig {
    async fn new() -> Rig {
        Self::with(
            Opts {
                check_binary: None,
                ..Opts::default()
            },
            None,
        )
        .await
    }

    async fn with(opts: Opts, relay_toml: Option<&str>) -> Rig {
        let s = TestServer::start().await;
        let a = first_device(&s, "me").await;
        let relay = Member::at(short_home());
        let rst = pair(
            &s,
            &a,
            &relay,
            Kind::Relay,
            "office-mac",
            &mut Ui::new(true),
        )
        .await
        .0
        .unwrap();
        if let Some(t) = relay_toml {
            std::fs::write(relay.home().join("relay.toml"), t).unwrap();
        }
        let (fake, task, daemon) = start_relay(&relay, opts).await;
        let rig = Rig {
            s,
            a,
            relay,
            relay_id: rst.me,
            fake,
            task,
            _daemon: daemon,
        };
        rig.wait_online(true).await;
        rig
    }

    async fn wait_online(&self, want: bool) {
        for _ in 0..200 {
            if self.s.app.hub.is_online(1, &self.relay_id) == want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!(
            "the relay is not {}",
            if want { "online" } else { "offline" }
        );
    }

    /// A device member's stream to the relay.
    async fn stream(&self, m: &Member) -> Result<Stream, RpcError> {
        let mut st = m.state(Kind::Device).unwrap();
        let api = account::api_for(&m.home(), &m.store, &st).unwrap();
        let (v, _) = account::sync_log(&m.home(), &api, &mut st).await.unwrap();
        Stream::open(&api, &v, st.head, &self.relay_id, pegboard_core::version()).await
    }

    /// A second device in the account, with `use` on the relay if `grant`.
    async fn device(&self, name: &str, grant: bool) -> Member {
        let d = Member::new();
        pair(&self.s, &self.a, &d, Kind::Device, name, &mut Ui::new(true))
            .await
            .0
            .unwrap();
        if grant {
            account::grant(
                &self.a.home(),
                &self.a.store,
                "office-mac",
                name,
                vec![Level::Use],
                true,
            )
            .await
            .unwrap();
        }
        // Let the relay take in the log change.
        tokio::time::sleep(Duration::from_millis(200)).await;
        d
    }

    fn audit(&self) -> String {
        std::fs::read_to_string(self.relay.home().join("relay-audit.jsonl")).unwrap_or_default()
    }
}

impl Member {
    fn at(dir: tempfile::TempDir) -> Member {
        let store = FileStore::new(dir.path().join("keys"));
        Member { dir, store }
    }
}

#[tokio::test]
async fn enroll_pairs_and_writes_relay_json() {
    let rig = Rig::new().await;
    let p = state::state_path(&rig.relay.home(), Kind::Relay);
    assert!(pegboard_remote::keystore::is_private_file(&p));
    let st: RemoteState = state::load(&rig.relay.home(), Kind::Relay)
        .unwrap()
        .unwrap();
    assert_eq!(st.me, rig.relay_id);
    assert_eq!(st.root, rig.a.state(Kind::Device).unwrap().root);
    // The relay said who it is.
    let (_, p) = rig
        .s
        .api()
        .get(
            "/v1/presence",
            Some(
                &rig.s
                    .api()
                    .login(
                        &rig.a.store.load(Kind::Device, &rig.s.url).unwrap().unwrap(),
                        Kind::Device,
                    )
                    .await,
            ),
        )
        .await;
    assert_eq!(p[0]["version"], pegboard_core::version());
}

#[tokio::test]
async fn session_create_and_exec_through_the_relay() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    let id = info["id"].as_str().unwrap().to_owned();
    let tok = info["token"].as_str().unwrap().to_owned();
    let out = c
        .call(
            "command.exec",
            json!({ "sessionId": id, "argv": ["get", "url"], "token": tok, "timeoutMs": 1000 }),
        )
        .await
        .unwrap();
    assert_eq!(out["output"]["data"], "ran");
    assert_eq!(c.accept.levels, vec![Level::Use, Level::Manage]);
}

#[tokio::test]
async fn relay_checks_the_noise_key_not_the_open_frame() {
    use futures_util::{SinkExt, StreamExt};
    use pegboard_tunnel::channel::{self, Channel, OpenPayload};
    use pegboard_tunnel::frame::ClientFrame;
    let rig = Rig::new().await;
    let st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let relay_x = {
        let mut st = st.clone();
        let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st)
            .await
            .unwrap();
        v.member(&rig.relay_id).unwrap().keys.x25519
    };
    // a's token (the server's OPEN names a), but another key in the handshake.
    let d2 = rig.device("laptop-2", false).await;
    let d2_keys = d2.store.load(Kind::Device, &rig.s.url).unwrap().unwrap();
    for (keys, claim) in [
        (pegboard_tunnel::MemberKeys::generate(), st.me.clone()),
        (d2_keys, st.me.clone()),
    ] {
        let mut ws = api.tunnel_client(&rig.relay_id).await.unwrap();
        let head = rig.a.state(Kind::Device).unwrap().head;
        let open = OpenPayload {
            v: 1,
            channel: Channel::Core,
            device: claim,
            head,
            client: pegboard_core::version().into(),
        };
        let (_init, m1) = channel::initiate(&keys, &relay_x, &open);
        ws.send(tokio_tungstenite::tungstenite::Message::Binary(
            ClientFrame::Data(m1).encode().into(),
        ))
        .await
        .unwrap();
        let got = loop {
            match tokio::time::timeout(Duration::from_secs(5), ws.next())
                .await
                .unwrap()
            {
                Some(Ok(tokio_tungstenite::tungstenite::Message::Binary(b))) => {
                    break ClientFrame::decode(&b).unwrap()
                }
                Some(Ok(_)) => continue,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            got,
            ClientFrame::Close {
                reason: "not_allowed".into()
            }
        );
    }
    assert!(rig.fake.methods().is_empty(), "{:?}", rig.fake.methods());
}

#[tokio::test]
async fn device_without_use_is_refused() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", false).await;
    let e = rig.stream(&d2).await.err().unwrap();
    assert_eq!(e.code, codes::RELAY_REFUSED);
    assert!(rig.fake.methods().is_empty());
    // Granted: it works; taken back: refused again.
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "laptop-2",
        vec![Level::Use],
        true,
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut c = rig.stream(&d2).await.unwrap();
    c.call("session.list", json!({})).await.unwrap();
}

const ALL_METHODS: [&str; 29] = [
    "browser.status",
    "browser.start",
    "browser.stop",
    "browser.quit",
    "profile.list",
    "profile.create",
    "profile.open",
    "profile.delete",
    "session.create",
    "session.list",
    "session.info",
    "session.close",
    "session.info_any",
    "session.close_any",
    "command.exec",
    "confirm.list",
    "confirm.respond",
    "confirm.subscribe",
    "test.dropDownloadPolicy",
    "test.linkStats",
    "files.list",
    "files.get",
    "recording.list",
    "recording.get",
    "recording.open",
    "recording.keep",
    "recording.delete",
    "recording.prune",
    "no.such.method",
];

#[tokio::test]
async fn only_allowed_methods_reach_the_daemon() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    for m in ALL_METHODS {
        rig.fake.clear();
        let params = json!({ "sessionId": "s_abcdefgh", "token": "x", "name": "default", "recordingId": "r_abcdefgh" });
        let r = c.call(m, params).await;
        let reached = rig.fake.methods();
        // The design's list (K10), written out here: not the crate's own constant.
        let allowed = [
            "browser.status",
            "browser.start",
            "browser.stop",
            "profile.list",
            "session.create",
            "session.list",
            "session.info",
            "session.close",
            "command.exec",
            "files.list",
            "files.get",
        ]
        .contains(&m);
        if !allowed {
            assert!(reached.is_empty(), "{m} reached the daemon: {reached:?}");
            let e = r.unwrap_err();
            assert_eq!(e.code, codes::UNKNOWN_METHOD, "{m}");
        } else {
            // Only the method itself, or the relay's own look-ups (`session.info_any` with the
            // session ID alone, `session.list` to count).
            for got in &reached {
                let own = got == m
                    || got == "session.info_any"
                    || got == "session.list"
                    || (m == "browser.start" && got == "browser.status")
                    || (m == "browser.stop" && got == "browser.quit");
                assert!(own, "{m}: {got}");
            }
        }
    }
    // The relay's own look-up never carries a token.
    for (m, p) in rig.fake.seen.lock().unwrap().iter() {
        if m == "session.info_any" {
            assert!(p.get("token").is_none(), "{p}");
        }
    }
}

#[tokio::test]
async fn unknown_and_refused_methods_answer_identically() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    let refused = c.call("confirm.list", json!({})).await.unwrap_err();
    let unknown = c.call("confirm.lists", json!({})).await.unwrap_err();
    assert_eq!(refused.code, unknown.code);
    assert_eq!(
        refused.message.replace("confirm.list", "X"),
        unknown.message.replace("confirm.lists", "X")
    );
    assert_eq!(refused.data, unknown.data);
    // And as the daemon itself says it.
    let daemon = pegboard_remote::relay::filter::unknown_method("confirm.lists");
    assert_eq!(unknown, daemon);
}

#[tokio::test]
async fn origin_from_client_is_refused() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    let e = c
        .call("session.create", json!({ "name": null, "url": null, "profile": null, "origin": { "via": "relay", "device": "d_aaaaaaaaaaaaaaaa", "deviceName": "x" } }))
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    assert!(!rig.fake.methods().contains(&"session.create".to_string()));
}

#[tokio::test]
async fn origin_is_stamped_by_the_relay() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call(
        "session.create",
        json!({ "name": "x", "url": null, "profile": null }),
    )
    .await
    .unwrap();
    let seen = rig.fake.seen.lock().unwrap().clone();
    let (_, p) = seen.iter().find(|(m, _)| m == "session.create").unwrap();
    assert_eq!(p["origin"]["via"], "relay");
    assert_eq!(
        p["origin"]["device"],
        rig.a.state(Kind::Device).unwrap().me.as_str()
    );
    assert_eq!(p["origin"]["deviceName"], "laptop");
    // The caps narrowed it.
    assert_eq!(p["policy"]["noLocalhost"], true);
    assert_eq!(p["policy"]["deny"], json!(["upload"]));
}

#[tokio::test]
async fn another_device_sees_no_session() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let mut ca = rig.stream(&rig.a).await.unwrap();
    let info = ca
        .call(
            "session.create",
            json!({ "name": "mine", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    let (id, tok) = (
        info["id"].as_str().unwrap().to_owned(),
        info["token"].as_str().unwrap().to_owned(),
    );
    let mut cb = rig.stream(&d2).await.unwrap();
    assert_eq!(cb.call("session.list", json!({})).await.unwrap(), json!([]));
    assert_eq!(
        ca.call("session.list", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let missing = cb
        .call(
            "session.info",
            json!({ "sessionId": "s_zzzzzzzz", "token": tok }),
        )
        .await
        .unwrap_err();
    rig.fake.clear();
    for (m, extra) in [
        ("session.info", json!({})),
        (
            "command.exec",
            json!({ "argv": ["get", "url"], "timeoutMs": 1000 }),
        ),
        ("files.get", json!({ "name": "shot.png" })),
        ("files.list", json!({})),
        ("session.close", json!({ "keepTabs": false })),
    ] {
        let mut p = json!({ "sessionId": id, "token": tok });
        p.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let e = cb.call(m, p).await.unwrap_err();
        assert_eq!(e.code, codes::SESSION_NOT_FOUND, "{m}");
        assert_eq!(e.message, missing.message.replace("s_zzzzzzzz", &id), "{m}");
    }
    // Only the relay's own look-ups reached the daemon.
    assert!(
        rig.fake.methods().iter().all(|m| m == "session.info_any"),
        "{:?}",
        rig.fake.methods()
    );
    // a still has it.
    ca.call("session.info", json!({ "sessionId": id, "token": tok }))
        .await
        .unwrap();
}

#[tokio::test]
async fn cap_keep_tabs_refused() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    rig.fake.clear();
    let e = c
        .call(
            "session.close",
            json!({ "sessionId": info["id"], "token": info["token"], "keepTabs": true }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    assert!(!rig.fake.methods().contains(&"session.close".to_string()));
}

#[tokio::test]
async fn cap_profiles_are_enforced_through_the_relay() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    let e = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": "work" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, codes::POLICY_DENIED);
    assert_eq!(e.data.unwrap()["relayCap"], "profiles");
    // profile.list shows only what the caps allow.
    let list = c.call("profile.list", json!({})).await.unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "default");
}

#[tokio::test]
async fn bad_relay_toml_stops_the_relay() {
    let s = TestServer::start().await;
    let a = first_device(&s, "me").await;
    let relay = Member::at(short_home());
    pair(
        &s,
        &a,
        &relay,
        Kind::Relay,
        "office-mac",
        &mut Ui::new(true),
    )
    .await
    .0
    .unwrap();
    std::fs::write(
        relay.home().join("relay.toml"),
        "[remote]\nallow_localhost = \"sure\"\n",
    )
    .unwrap();
    let (_fake, task, _d) = start_relay(
        &relay,
        Opts {
            check_binary: None,
            ..Opts::default()
        },
    )
    .await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap(),
        1
    );
    // Not enrolled: 2.
    let other = Member::at(short_home());
    let (_fake, task, _d) = start_relay(&other, Opts::default()).await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn browser_stop_needs_manage_and_allow_quit() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let mut cb = rig.stream(&d2).await.unwrap();
    let e = cb.call("browser.stop", json!({})).await.unwrap_err();
    assert_eq!(e.code, codes::POLICY_DENIED);
    assert!(!rig
        .fake
        .methods()
        .iter()
        .any(|m| m.starts_with("browser.st") || m == "browser.quit"));
    let mut ca = rig.stream(&rig.a).await.unwrap();
    ca.call("browser.stop", json!({})).await.unwrap();
    // `browser.stop` for the stock browser, `browser.quit` for the fork (this home's setting).
    assert!(rig
        .fake
        .methods()
        .iter()
        .any(|m| m == "browser.stop" || m == "browser.quit"));
    drop(rig);
    let rig = Rig::with(
        Opts {
            check_binary: None,
            ..Opts::default()
        },
        Some("[remote]\nallow_quit = false\n"),
    )
    .await;
    let mut ca = rig.stream(&rig.a).await.unwrap();
    let e = ca.call("browser.stop", json!({})).await.unwrap_err();
    assert_eq!(e.data.unwrap()["relayCap"], "allow_quit");
}

#[tokio::test]
async fn log_update_closes_streams_of_removed_device() {
    let rig = Rig::new().await;
    let d2 = rig.device("laptop-2", true).await;
    let mut cb = rig.stream(&d2).await.unwrap();
    cb.call("session.list", json!({})).await.unwrap();
    let t0 = std::time::Instant::now();
    account::remove(
        &rig.a.home(),
        &rig.a.store,
        "laptop-2",
        Kind::Device,
        "lost",
    )
    .await
    .unwrap();
    let e = cb.call("session.list", json!({})).await.unwrap_err();
    assert_eq!(e.code, codes::RELAY_DISCONNECTED);
    assert!(t0.elapsed() < Duration::from_secs(10));
    // Taking `use` back closes too (the server does not close those: the relay does).
    let d3 = rig.device("phone", true).await;
    let mut cc = rig.stream(&d3).await.unwrap();
    cc.call("session.list", json!({})).await.unwrap();
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "phone",
        vec![Level::Use],
        false,
    )
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        cc.call("session.list", json!({})).await.unwrap_err().code,
        codes::RELAY_DISCONNECTED
    );
    assert!(rig.audit().contains("revoked"));
}

#[tokio::test]
async fn reconnects_with_backoff_and_sessions_survive() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    // The server drops the relay (and claims it was removed: the relay checks the log).
    rig.s.app.hub.kick(1, &rig.relay_id);
    rig.wait_online(false).await;
    rig.wait_online(true).await;
    assert!(!rig.task.is_finished());
    let mut c = rig.stream(&rig.a).await.unwrap();
    c.call(
        "session.info",
        json!({ "sessionId": info["id"], "token": info["token"] }),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn removed_relay_deletes_its_key_and_exits_0() {
    let rig = Rig::new().await;
    account::remove(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        Kind::Relay,
        "stolen",
    )
    .await
    .unwrap();
    let code = tokio::time::timeout(Duration::from_secs(10), rig.task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(code, 0);
    assert!(rig
        .relay
        .store
        .load(Kind::Relay, &rig.s.url)
        .unwrap()
        .is_none());
    assert!(state::load(&rig.relay.home(), Kind::Relay)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn changed_binary_exits_1_after_draining() {
    let d = tempfile::tempdir().unwrap();
    let exe = d.path().join("pegboard");
    std::fs::write(&exe, b"v1").unwrap();
    let rig = Rig::with(
        Opts {
            check_binary: Some(Duration::from_millis(100)),
            drain: Duration::from_secs(3),
            exe: Some(exe.clone()),
            ..Opts::default()
        },
        None,
    )
    .await;
    let c = rig.stream(&rig.a).await.unwrap();
    std::fs::write(&exe, b"v2, longer").unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    // Draining: no new stream, the open one may finish.
    assert!(rig.stream(&rig.a).await.is_err());
    assert!(!rig.task.is_finished());
    c.close().await;
    let code = tokio::time::timeout(Duration::from_secs(5), rig.task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(code, 1);
}

#[tokio::test]
async fn relay_audit_has_no_tokens_or_args() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    let tok = info["token"].as_str().unwrap().to_owned();
    c.call("command.exec", json!({ "sessionId": info["id"], "token": tok, "argv": ["fill", "#password", "hunter2-secret"], "timeoutMs": 1000 }))
        .await
        .unwrap();
    let audit = rig.audit();
    assert!(audit.contains("\"argv0\":\"fill\""), "{audit}");
    for secret in [tok.as_str(), "hunter2-secret", "#password"] {
        assert!(!audit.contains(secret), "{secret} in {audit}");
    }
    assert!(pegboard_remote::keystore::is_private_file(
        &rig.relay.home().join("relay-audit.jsonl")
    ));
    let _ = Op::Remove {
        id: rig.relay_id.clone(),
        reason: String::new(),
    };
    let _: Option<Paths> = None;
}

#[tokio::test]
async fn relay_disconnect_mid_call_says_it_may_have_run() {
    let rig = Rig::new().await;
    let mut c = rig.stream(&rig.a).await.unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    *rig.fake.exec_delay.lock().unwrap() = Some(Duration::from_secs(3));
    let call = c.call("command.exec", json!({ "sessionId": info["id"], "token": info["token"], "argv": ["click", "#buy"], "timeoutMs": 10000 }));
    let kick = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        rig.s.app.hub.kick(1, &rig.relay_id);
    };
    let (r, _) = tokio::join!(call, kick);
    let e = r.unwrap_err();
    assert_eq!(e.code, codes::RELAY_DISCONNECTED);
    assert!(e.message.contains("may still have run"), "{}", e.message);
}

#[tokio::test]
async fn names_resolve_from_the_verified_log() {
    let rig = Rig::new().await;
    let st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let mut st2 = st.clone();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st2)
        .await
        .unwrap();
    assert_eq!(
        pegboard_remote::client::resolve_relay(&v, "OFFICE-MAC").unwrap(),
        rig.relay_id
    );
    assert_eq!(
        pegboard_remote::client::resolve_relay(&v, rig.relay_id.as_str()).unwrap(),
        rig.relay_id
    );
    assert_eq!(
        pegboard_remote::client::resolve_relay(&v, "home-mac")
            .unwrap_err()
            .code,
        codes::RELAY_UNKNOWN
    );
    // The server's presence names nobody: a relay it says is there but the log lacks is
    // unknown, whatever presence says.
    {
        let db = rig.s.app.store.lock().unwrap();
        db.presence_set(1, &MemberId::of(Kind::Relay, &[7; 32]), 1, "1", "macos")
            .unwrap();
    }
    assert_eq!(
        pegboard_remote::client::resolve_relay(&v, MemberId::of(Kind::Relay, &[7; 32]).as_str())
            .unwrap_err()
            .code,
        codes::RELAY_UNKNOWN
    );
    // Renamed in the log: the new name works, the old one does not.
    account::rename(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        Kind::Relay,
        "work-mac",
    )
    .await
    .unwrap();
    let mut st3 = rig.a.state(Kind::Device).unwrap();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st3)
        .await
        .unwrap();
    assert_eq!(
        pegboard_remote::client::resolve_relay(&v, "work-mac").unwrap(),
        rig.relay_id
    );
    assert!(pegboard_remote::client::resolve_relay(&v, "office-mac").is_err());
}

/// How long a call takes through a relay on loopback: run with `-- --ignored --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn per_call_overhead_is_measured() {
    let rig = Rig::new().await;
    let st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let mut st2 = st.clone();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st2)
        .await
        .unwrap();
    // A new stream per call (the CLI), token cached.
    let mut fresh = Vec::new();
    for _ in 0..20 {
        let t = std::time::Instant::now();
        let mut s = Stream::open(&api, &v, st2.head, &rig.relay_id, pegboard_core::version())
            .await
            .unwrap();
        s.call("session.list", json!({})).await.unwrap();
        s.close().await;
        fresh.push(t.elapsed());
    }
    // One kept stream (the MCP server).
    let mut s = Stream::open(&api, &v, st2.head, &rig.relay_id, pegboard_core::version())
        .await
        .unwrap();
    let mut kept = Vec::new();
    for _ in 0..50 {
        let t = std::time::Instant::now();
        s.call("session.list", json!({})).await.unwrap();
        kept.push(t.elapsed());
    }
    // The fake daemon alone.
    let paths = paths_in(&rig.relay.home());
    let direct = tokio::task::spawn_blocking(move || {
        let mut direct = Vec::new();
        for _ in 0..50 {
            let t = std::time::Instant::now();
            let _: Value = pegboard_core::api::Client::connect(&paths)
                .unwrap()
                .call("session.list", json!({}))
                .unwrap();
            direct.push(t.elapsed());
        }
        direct
    })
    .await
    .unwrap();
    let p50 = |mut v: Vec<Duration>| {
        v.sort();
        v[v.len() / 2]
    };
    println!(
        "per call p50: new stream {:?}, kept stream {:?}, daemon alone {:?}",
        p50(fresh),
        p50(kept),
        p50(direct)
    );
}

// ---- the ssh path (task 13) ----

fn stdio_run(
    paths: Paths,
    input: Vec<u8>,
    caps: pegboard_remote::relay::caps::Caps,
) -> (i32, Vec<Value>) {
    use pegboard_remote::relay::{audit::Audit, stdio};
    let mut out = Vec::new();
    let link = LocalDaemon {
        paths: paths.clone(),
    };
    let audit = Audit::new(&paths.home);
    let peer = stdio::ssh_peer(Some("203.0.113.9 52000 22"));
    let code = stdio::serve(
        &mut std::io::Cursor::new(input),
        &mut out,
        &link,
        &caps,
        &audit,
        &peer,
    );
    let lines = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    (code, lines)
}

fn lines(reqs: &[Value]) -> Vec<u8> {
    reqs.iter()
        .map(|r| format!("{r}\n"))
        .collect::<String>()
        .into_bytes()
}

#[tokio::test(flavor = "multi_thread")]
async fn stdio_applies_the_same_filter_and_caps() {
    let home = short_home();
    let paths = paths_in(home.path());
    std::fs::create_dir_all(&paths.home).unwrap();
    let (fake, _d) = pegboard_testkit::fake::serve(&paths).await;
    let req = |id: u64, m: &str, p: Value| json!({ "jsonrpc": "2.0", "id": id, "method": m, "params": p });
    let input = lines(&[
        req(
            1,
            "session.create",
            json!({ "name": "s", "url": null, "profile": null }),
        ),
        req(
            2,
            "session.create",
            json!({ "name": "s", "url": null, "profile": null, "origin": { "via": "ssh", "device": "ssh", "deviceName": "x" } }),
        ),
        req(3, "confirm.list", json!({})),
        req(
            4,
            "session.create",
            json!({ "name": "s", "url": null, "profile": "work" }),
        ),
        req(5, "session.close_any", json!({ "sessionId": "s_abcdefgh" })),
    ]);
    let p2 = paths.clone();
    let (code, out) = tokio::task::spawn_blocking(move || stdio_run(p2, input, Default::default()))
        .await
        .unwrap();
    assert_eq!(code, 0);
    assert_eq!(out.len(), 5);
    assert!(out[0]["result"]["id"].is_string(), "{}", out[0]);
    assert_eq!(out[1]["error"]["code"], codes::INVALID_PARAMS);
    assert_eq!(out[2]["error"]["code"], codes::UNKNOWN_METHOD);
    assert_eq!(out[3]["error"]["code"], codes::POLICY_DENIED);
    assert_eq!(out[4]["error"]["code"], codes::UNKNOWN_METHOD);
    let seen = fake.seen.lock().unwrap().clone();
    let creates: Vec<&Value> = seen
        .iter()
        .filter(|(m, _)| m == "session.create")
        .map(|(_, p)| p)
        .collect();
    assert_eq!(creates.len(), 1);
    assert_eq!(
        creates[0]["origin"],
        json!({ "via": "ssh", "device": "ssh", "deviceName": "203.0.113.9" })
    );
    assert_eq!(creates[0]["policy"]["noLocalhost"], true);
    assert!(!seen
        .iter()
        .any(|(m, _)| m == "confirm.list" || m == "session.close_any"));
}

#[tokio::test(flavor = "multi_thread")]
async fn stdio_line_limit_and_eof() {
    let home = short_home();
    let paths = paths_in(home.path());
    std::fs::create_dir_all(&paths.home).unwrap();
    let (fake, _d) = pegboard_testkit::fake::serve(&paths).await;
    // The end of input ends it, after answering what came before.
    let input =
        lines(&[json!({ "jsonrpc": "2.0", "id": 1, "method": "session.list", "params": {} })]);
    let p2 = paths.clone();
    let (code, out) = tokio::task::spawn_blocking(move || stdio_run(p2, input, Default::default()))
        .await
        .unwrap();
    assert_eq!((code, out.len()), (0, 1));
    // A line over 4 MiB: refused, and the end.
    let mut big = vec![b' '; pegboard_remote::ssh::MAX_LINE + 10];
    big.push(b'\n');
    let p2 = paths.clone();
    let (code, out) = tokio::task::spawn_blocking(move || stdio_run(p2, big, Default::default()))
        .await
        .unwrap();
    assert_eq!(code, 1);
    assert_eq!(out[0]["error"]["code"], codes::INVALID_PARAMS);
    assert_eq!(fake.methods(), ["session.list"]);
}

/// From the development machine to the test machine over ssh (its `pegboard` built
/// there): `PEGBOARD_TEST_SSH_URL=ssh://… PEGBOARD_SSH_REMOTE_BIN=… cargo test -p
/// pegboard-remote ssh_roundtrip -- --ignored`.
#[test]
#[ignore]
fn ssh_roundtrip_to_the_test_machine() {
    use pegboard_remote::client::CoreLink;
    let url = std::env::var("PEGBOARD_TEST_SSH_URL").expect("PEGBOARD_TEST_SSH_URL");
    let t = pegboard_remote::ssh::SshTarget::parse(&url).unwrap();
    let mut c = pegboard_remote::ssh::SshCore::connect(&t).unwrap();
    let r = c.call("browser.status", json!({}));
    match r {
        Ok(v) => println!("browser.status over ssh: {v}"),
        Err(e) => assert_eq!(e.code, codes::NOT_RUNNING, "{e:?}"),
    }
    assert_eq!(
        c.call("confirm.list", json!({})).unwrap_err().code,
        codes::UNKNOWN_METHOD
    );
}
