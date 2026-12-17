//! End-to-end test of the live remote screen on the daemon (phase 5 S12, S14-S16): a real
//! browser's screencast through `screen.next`, a person's input through `screen.input`, and
//! the agent's commands refused with `human_control` meanwhile. It starts a browser, so it is
//! `#[ignore]`d:
//! `cargo test -p pegboard-core --test e2e_screen -- --ignored --test-threads=1`.

mod common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use pegboard_core::service::{Daemon, DaemonStart};
use pegboard_protocol::{codes, Request, Response};
use serde_json::{json, Value};

struct Rig {
    daemon: Arc<Daemon>,
    env: common::Env,
    fixture: common::Fixture,
    next: AtomicU64,
}

impl Rig {
    async fn start() -> Rig {
        let env = common::env();
        let fixture = common::fixture().await;
        let daemon = Daemon::start(env.paths.clone(), DaemonStart::Launch(env.cfg.clone()))
            .await
            .unwrap();
        Rig {
            daemon,
            env,
            fixture,
            next: AtomicU64::new(1),
        }
    }

    async fn call(&self, method: &str, params: Value) -> Response {
        self.daemon
            .handle(Request {
                jsonrpc: "2.0".into(),
                id: self.next.fetch_add(1, Ordering::SeqCst),
                method: method.into(),
                params,
            })
            .await
    }

    async fn ok(&self, method: &str, params: Value) -> Value {
        let r = self.call(method, params).await;
        r.result
            .unwrap_or_else(|| panic!("{method}: {:?}", r.error))
    }

    async fn exec(&self, id: &str, token: &str, argv: &[&str]) -> Response {
        self.call(
            "command.exec",
            json!({ "sessionId": id, "token": token, "argv": argv, "timeoutMs": 30000 }),
        )
        .await
    }

    /// The next frame after `after` (asked until one comes, 10 s at most).
    async fn frame(&self, id: &str, after: u64) -> Value {
        for _ in 0..5 {
            let v = self
                .ok(
                    "screen.next",
                    json!({ "sessionId": id, "after": after, "maxWaitMs": 2000 }),
                )
                .await;
            if v.get("jpeg").is_some() {
                return v;
            }
        }
        panic!("no frame of the session's tab within 10 s");
    }
}

#[test]
#[ignore]
fn e2e_remote_screen_input_pauses_the_agent_and_logs_no_text() {
    common::run(async {
        let rig = Rig::start().await;
        let info = rig
            .ok(
                "session.create",
                json!({ "url": format!("{}/form", rig.fixture.origin) }),
            )
            .await;
        let (id, token) = (
            info["id"].as_str().unwrap().to_string(),
            info["token"].as_str().unwrap().to_string(),
        );
        // Where the name field is, and how wide the page is, in CSS pixels.
        let out = rig
            .exec(
                &id,
                &token,
                &[
                    "eval",
                    "JSON.stringify({ r: document.querySelector('#name').getBoundingClientRect(), w: innerWidth })",
                ],
            )
            .await;
        let text = out.result.unwrap()["output"]["data"]["result"]
            .as_str()
            .unwrap()
            .to_string();
        let place: Value = serde_json::from_str(&text).unwrap();

        // The daemon's own screencast shows the tab (brought to the front: G7).
        let f = rig.frame(&id, 0).await;
        let (w, h) = (f["w"].as_f64().unwrap(), f["h"].as_f64().unwrap());
        assert!(w > 0.0 && w <= 1280.0 && h > 0.0, "{w}x{h}");
        let jpeg = data_encoding::BASE64
            .decode(f["jpeg"].as_str().unwrap().as_bytes())
            .unwrap();
        assert_eq!(&jpeg[..2], [0xFF, 0xD8]);

        rig.ok("screen.control", json!({ "sessionId": id, "on": true }))
            .await;
        let r = rig.exec(&id, &token, &["get", "url"]).await;
        assert_eq!(r.error.unwrap().code, codes::HUMAN_CONTROL);

        // The person clicks the field and types.
        let scale = w / place["w"].as_f64().unwrap();
        let x = (place["r"]["x"].as_f64().unwrap() + 5.0) * scale;
        let y = (place["r"]["y"].as_f64().unwrap() + 5.0) * scale;
        let secret = "Zq7-wx";
        let mut events = vec![json!({ "type": "click", "x": x, "y": y })];
        for c in secret.chars() {
            events.push(json!({ "type": "keydown", "key": c.to_string(), "code": "KeyA", "text": c.to_string() }));
            events.push(json!({ "type": "keyup", "key": c.to_string(), "code": "KeyA" }));
        }
        // No second frame is waited for: the form stays still, and a still page sends none
        // (the input is placed on the latest frame, this one).
        rig.ok(
            "screen.input",
            json!({ "sessionId": id, "device": "d_abcdefghijk23456", "events": events }),
        )
        .await;

        // Off: the agent goes on and sees what the person typed.
        rig.ok("screen.control", json!({ "sessionId": id, "on": false }))
            .await;
        let out = rig
            .exec(
                &id,
                &token,
                &["eval", "document.querySelector('#name').value"],
            )
            .await;
        assert_eq!(
            out.result.unwrap()["output"]["data"]["result"],
            json!(secret)
        );
        // The action log has the person's input, counted, without the text.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let rid = format!("r_{}", &id[2..]);
        let (_, entries) = pegboard_core::actionlog::read(&rig.env.paths, &rid).unwrap();
        let human: Vec<_> = entries.iter().filter(|e| e.input.is_some()).collect();
        assert_eq!(human.len(), 2, "{entries:?}");
        let all =
            std::fs::read_to_string(rig.env.paths.recordings.join(&rid).join("actions.jsonl"))
                .unwrap_or_default();
        assert!(!all.contains(secret));

        rig.ok("session.close", json!({ "sessionId": id, "token": token }))
            .await;
        rig.daemon.shutdown().await;
    });
}
