//! The relay against a real server and a fake daemon (task 10).

mod common;

use async_trait::async_trait;
use common::*;
use pegboard_core::api::{serve_with, Handler, ServeOptions};
use pegboard_core::paths::{paths_in, Paths};
use pegboard_protocol::{codes, Request, Response, RpcError};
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
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A daemon that keeps sessions in memory and remembers every request.
#[derive(Default)]
struct Fake {
    seen: Mutex<Vec<(String, Value)>>,
    sessions: Mutex<HashMap<String, Value>>,
}

fn err(code: &str, m: String) -> Response {
    Response {
        jsonrpc: "2.0".into(),
        id: 0,
        result: None,
        error: Some(RpcError {
            code: code.into(),
            message: m,
            data: None,
        }),
    }
}

#[async_trait]
impl Handler for Fake {
    async fn handle(&self, req: Request) -> Response {
        self.seen
            .lock()
            .unwrap()
            .push((req.method.clone(), req.params.clone()));
        let p = &req.params;
        let sid = p["sessionId"].as_str().unwrap_or("").to_owned();
        let ok = |v: Value| Response {
            jsonrpc: "2.0".into(),
            id: req.id,
            result: Some(v),
            error: None,
        };
        let mut r = match req.method.as_str() {
            "browser.status" => ok(
                json!({ "running": true, "pid": 1, "chromeVersion": "156", "sessions": 0, "stopping": false, "hosted": false, "version": pegboard_core::version() }),
            ),
            "browser.stop" | "browser.quit" => ok(json!({})),
            "profile.list" => ok(
                json!([{ "name": "default", "kind": "default", "sessions": [] }, { "name": "work", "kind": "named", "sessions": [] }]),
            ),
            "session.create" => {
                let n = self.sessions.lock().unwrap().len();
                let id = format!("s_{:08}", n + 10_000_000)
                    .replace('1', "b")
                    .replace('0', "a");
                let id = format!("s_{}", &id[2..]);
                let mut info = json!({
                    "id": id, "name": p["name"].as_str().unwrap_or(""), "profile": p["profile"].as_str().unwrap_or("default"),
                    "tabGroupId": 1, "targets": [], "state": "active", "recordingId": format!("r_{}", &id[2..]),
                    "createdAt": "2026-12-04T00:00:00Z", "lastActivityAt": "2026-12-04T00:00:00Z",
                    "policy": p["policy"], "allowedForSession": [],
                });
                if !p["origin"].is_null() {
                    info["origin"] = p["origin"].clone();
                }
                let mut stored = info.clone();
                stored["token"] = json!(format!("tok{}", n));
                self.sessions
                    .lock()
                    .unwrap()
                    .insert(id.clone(), stored.clone());
                ok(stored)
            }
            "session.list" => ok(Value::Array(
                self.sessions
                    .lock()
                    .unwrap()
                    .values()
                    .map(|v| {
                        let mut v = v.clone();
                        v.as_object_mut().unwrap().remove("token");
                        v
                    })
                    .collect(),
            )),
            "session.info_any" => match self.sessions.lock().unwrap().get(&sid) {
                Some(v) => {
                    let mut v = v.clone();
                    v.as_object_mut().unwrap().remove("token");
                    ok(v)
                }
                None => err(codes::SESSION_NOT_FOUND, format!("no session {sid}")),
            },
            "session.info" | "session.close" | "command.exec" | "files.list" | "files.get" => {
                let s = self.sessions.lock().unwrap().get(&sid).cloned();
                match s {
                    Some(v) if v["token"] == p["token"] => match req.method.as_str() {
                        "command.exec" => {
                            ok(json!({ "exitCode": 0, "output": { "data": "ran" }, "stderr": "" }))
                        }
                        "files.get" => {
                            ok(json!({ "name": "shot.png", "bytes": 4, "data": "UE5HIQ==" }))
                        }
                        "files.list" => ok(json!([])),
                        "session.close" => {
                            self.sessions.lock().unwrap().remove(&sid);
                            ok(json!({}))
                        }
                        _ => {
                            let mut v = v.clone();
                            v.as_object_mut().unwrap().remove("token");
                            ok(v)
                        }
                    },
                    _ => err(codes::SESSION_NOT_FOUND, format!("no session {sid}")),
                }
            }
            other => err(codes::UNKNOWN_METHOD, format!("unknown method {other:?}")),
        };
        r.id = req.id;
        r
    }
}

impl Fake {
    fn methods(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|(m, _)| m.clone())
            .collect()
    }
    fn clear(&self) {
        self.seen.lock().unwrap().clear();
    }
}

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
    let fake = Arc::new(Fake::default());
    let daemon = {
        let (paths, fake) = (paths.clone(), fake.clone());
        tokio::spawn(async move {
            let _ = serve_with(&paths, fake, ServeOptions::default()).await;
        })
    };
    for _ in 0..100 {
        if paths.socket.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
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
