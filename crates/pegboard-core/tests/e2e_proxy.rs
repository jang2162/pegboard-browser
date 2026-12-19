// Shared browser: every test here except the two marked `own browser` uses the binary's one
// browser, with its own proxy, bridge group and tabs (closed at the end). Own browser:
// the test that plants a cookie in the human profile, and the one that manipulates which window
// is last active.
mod common;

use std::time::Duration;

use pegboard_core::cdp::{page_targets, CdpConn};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

/// HTTP status of a websocket upgrade attempt (101 when it succeeds).
async fn upgrade_status(url: &str, auth: Option<&str>) -> u16 {
    let mut req = url.into_client_request().unwrap();
    if let Some(a) = auth {
        req.headers_mut()
            .insert("Authorization", a.parse().unwrap());
    }
    match tokio_tungstenite::connect_async(req).await {
        Ok(_) => 101,
        Err(tungstenite::Error::Http(resp)) => resp.status().as_u16(),
        Err(e) => panic!("unexpected upgrade failure: {e}"),
    }
}

/// Target ids the client sees through `Target.getTargets`, sorted.
async fn listed(client: &CdpConn) -> Vec<String> {
    let r = client
        .send("Target.getTargets", json!({}), None)
        .await
        .unwrap();
    let mut ids: Vec<String> = r["targetInfos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["targetId"].as_str().unwrap().to_string())
        .collect();
    ids.sort();
    ids
}

async fn create_tab(client: &CdpConn, params: Value) -> String {
    let r = client
        .send("Target.createTarget", params, None)
        .await
        .unwrap();
    r["targetId"].as_str().unwrap().to_string()
}

#[test]
#[ignore]
fn rejects_missing_or_wrong_token() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let url = &s.endpoint.url;
        assert_eq!(upgrade_status(url, None).await, 401);
        assert_eq!(upgrade_status(url, Some("Bearer wrong")).await, 401);
        let mut short = s.endpoint.token.clone();
        short.pop();
        assert_eq!(
            upgrade_status(url, Some(&format!("Bearer {short}"))).await,
            401
        );
        let unknown = format!("ws://127.0.0.1:{}/s/s_unknown00", s.proxy.port());
        let good = format!("Bearer {}", s.endpoint.token);
        assert_eq!(upgrade_status(&unknown, Some(&good)).await, 401);
        assert_eq!(upgrade_status(url, Some(&good)).await, 101);

        // A plain HTTP request is not a websocket upgrade.
        let mut sock = tokio::net::TcpStream::connect(("127.0.0.1", s.proxy.port()))
            .await
            .unwrap();
        let path = url.split_once(&format!(":{}", s.proxy.port())).unwrap().1;
        sock.write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut resp = String::new();
        sock.read_to_string(&mut resp).await.unwrap();
        assert!(resp.starts_with("HTTP/1.1 404"), "{resp}");
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn lists_only_session_targets() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        assert_eq!(listed(&c).await, vec![s.first_target.clone()]);
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn cannot_attach_to_human_target() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        let r = c
            .send(
                "Target.attachToTarget",
                json!({ "targetId": s.human_target, "flatten": true }),
                None,
            )
            .await;
        let err = format!("{:#}", r.unwrap_err());
        assert!(err.contains("No target with given id"), "{err}");
        s.shutdown().await;
    });
}

#[tokio::test]
#[ignore]
async fn created_tab_lands_in_agent_profile_even_when_human_window_is_active() {
    let s = common::session_fixture().await;
    let c = common::client(&s.endpoint).await;
    let human_context = common::human_context(&s.browser).await;
    let held =
        common::establish_human_premise(&s.env, &s.browser.conn, &human_context, &s.human_target)
            .await;
    if !held {
        eprintln!(
            "PREMISE NOT ESTABLISHED: even after re-invoking Chrome for a new human window a \
             context-less createTarget did not land in the human profile (manual check M8)"
        );
    }
    eprintln!("premise (human window last active) held: {held}");
    let t = create_tab(
        &c,
        json!({ "url": format!("{}/counter", s.fixture.origin) }),
    )
    .await;
    assert_eq!(
        common::context_of(&s.browser.conn, &t).await,
        s.agent_context
    );
    assert!(s.bridge.members(&s.group).await.unwrap().contains(&t));
    assert!(listed(&c).await.contains(&t));
    assert!(s.proxy.targets(&s.session).contains(&t));
    s.shutdown().await;
}

/// Drives `finish_tab`'s refusal branch without a test hook: a second session is registered
/// with a context that is not the one the bridge really creates tabs in (as if the bridge had
/// put the tab in the wrong profile). The proxy must refuse the creation and close the tab.
#[test]
#[ignore]
fn tab_created_in_another_context_is_refused() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let wrong = pegboard_protocol::SessionId::generate();
        let human_context = common::human_context(&s.browser).await;
        let endpoint = s.proxy.register(
            &wrong,
            &human_context, // not the agent context the bridge creates tabs in
            s.group.clone(),
            s.bridge.clone(),
            vec![],
        );
        let c = common::client(&endpoint).await;
        let before: Vec<String> = page_targets(&s.browser.conn)
            .await
            .unwrap()
            .into_iter()
            .map(|t| t.target_id)
            .collect();
        let err = c
            .send(
                "Target.createTarget",
                json!({ "url": format!("{}/counter", s.fixture.origin) }),
                None,
            )
            .await
            .expect_err("creation in another context must be refused");
        assert!(
            format!("{err:#}").contains("not created in the session's profile"),
            "{err:#}"
        );
        // The stray tab is gone (the proxy closes it and verifies, retrying), and the session
        // never owned it. The error says nothing about a tab remaining.
        let mut stray = Vec::new();
        for _ in 0..30 {
            stray = page_targets(&s.browser.conn)
                .await
                .unwrap()
                .into_iter()
                .map(|t| t.target_id)
                .filter(|id| !before.contains(id))
                .collect();
            if stray.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(stray.is_empty(), "the refused tab was left open: {stray:?}");
        assert!(
            !format!("{err:#}").contains("could not be closed"),
            "{err:#}"
        );
        assert!(s.proxy.targets(&wrong).is_empty());
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn created_tab_is_announced_and_auto_attached() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        let mut events = c.events();
        c.send(
            "Target.setDiscoverTargets",
            json!({ "discover": true }),
            None,
        )
        .await
        .unwrap();
        c.send(
            "Target.setAutoAttach",
            json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
            None,
        )
        .await
        .unwrap();
        let t = create_tab(
            &c,
            json!({ "url": format!("{}/counter", s.fixture.origin) }),
        )
        .await;
        // Chrome reports the new tab before the bridge returns its id; the client must still
        // see both events for its own tab, and nothing about anyone else's.
        let mut created = false;
        let mut attached = None;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !(created && attached.is_some()) && tokio::time::Instant::now() < deadline {
            let Ok(Ok(e)) = tokio::time::timeout(Duration::from_millis(200), events.recv()).await
            else {
                continue;
            };
            if e.method.starts_with("Target.") && e.session_id.is_none() {
                let id = e.params["targetInfo"]["targetId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(id == t || id == s.first_target, "{} about {id}", e.method);
                if id == t && e.method == "Target.targetCreated" {
                    created = true;
                }
                if id == t && e.method == "Target.attachedToTarget" {
                    attached = e.params["sessionId"].as_str().map(String::from);
                }
            }
        }
        assert!(created, "no Target.targetCreated for the new tab");
        let sid = attached.expect("no Target.attachedToTarget for the new tab");
        // The auto-attached session is in scope and usable.
        c.send("Runtime.runIfWaitingForDebugger", json!({}), Some(&sid))
            .await
            .unwrap();
        assert_eq!(c.evaluate(&sid, "1 + 1").await.unwrap(), 2);
        s.shutdown().await;
    });
}

#[tokio::test]
#[ignore]
async fn browser_level_cookie_read_is_refused_and_page_level_is_scoped() {
    let s = common::session_fixture().await;
    let c = common::client(&s.endpoint).await;
    let err = format!(
        "{:#}",
        c.send("Storage.getCookies", json!({}), None)
            .await
            .unwrap_err()
    );
    assert!(err.contains("browser-level"), "{err}");

    let origin = &s.fixture.origin;
    let names = |r: Value| -> Vec<String> {
        r["cookies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_string())
            .collect()
    };
    // The cookie exists in the human profile...
    let human = s.browser.conn.attach(&s.human_target).await.unwrap();
    let r = s
        .browser
        .conn
        .send(
            "Network.getCookies",
            json!({ "urls": [origin] }),
            Some(&human),
        )
        .await
        .unwrap();
    assert!(names(r).contains(&"spike".to_string()));
    // ...but not in the session's page of the same origin.
    let sid = c.attach(&s.first_target).await.unwrap();
    c.navigate(&sid, &format!("{origin}/counter"))
        .await
        .unwrap();
    let r = c
        .send(
            "Network.getCookies",
            json!({ "urls": [origin] }),
            Some(&sid),
        )
        .await
        .unwrap();
    assert!(!names(r).contains(&"spike".to_string()));
    s.shutdown().await;
}

/// Opens a popup from the session's first tab and returns the client's view after it appears.
async fn open_popup(s: &common::SharedSessionFixture, c: &CdpConn) -> Vec<String> {
    let sid = c.attach(&s.first_target).await.unwrap();
    c.navigate(&sid, &format!("{}/opener", s.fixture.origin))
        .await
        .unwrap();
    c.send(
        "Runtime.evaluate",
        json!({ "expression": "document.getElementById('open').click()", "userGesture": true }),
        Some(&sid),
    )
    .await
    .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let ids = listed(c).await;
        if ids.len() == 2 || tokio::time::Instant::now() >= deadline {
            return ids;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[test]
#[ignore]
fn popup_from_session_tab_becomes_visible() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        let mut events = c.events();
        c.send(
            "Target.setDiscoverTargets",
            json!({ "discover": true }),
            None,
        )
        .await
        .unwrap();
        let ids = open_popup(&s, &c).await;
        assert_eq!(ids.len(), 2, "{ids:?}");
        for id in &ids {
            assert_eq!(
                common::context_of(&s.browser.conn, id).await,
                s.agent_context
            );
        }
        let popup = ids
            .iter()
            .find(|id| **id != s.first_target)
            .unwrap()
            .clone();
        // The client learned about the popup from the event, not only from the listing.
        let mut announced = false;
        while let Ok(e) = events.try_recv() {
            announced |=
                e.method == "Target.targetCreated" && e.params["targetInfo"]["targetId"] == popup;
            assert_ne!(e.params["targetInfo"]["targetId"], s.human_target);
        }
        assert!(announced);
        assert!(s.proxy.targets(&s.session).contains(&popup));
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn popup_is_visible_without_target_discovery() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        let ids = open_popup(&s, &c).await;
        assert_eq!(ids.len(), 2, "{ids:?}");
        for id in &ids {
            assert_eq!(
                common::context_of(&s.browser.conn, id).await,
                s.agent_context
            );
        }
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn two_sessions_do_not_see_each_other() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let (g2, t2) = s.bridge.create_group("second", "red").await.unwrap();
        let id2 = pegboard_protocol::SessionId::generate();
        let ep2 = s.proxy.register(
            &id2,
            &s.agent_context,
            g2,
            s.bridge.clone(),
            vec![t2.clone()],
        );
        let a = common::client(&s.endpoint).await;
        let b = common::client(&ep2).await;
        assert_eq!(listed(&a).await, vec![s.first_target.clone()]);
        assert_eq!(listed(&b).await, vec![t2.clone()]);
        let r = a
            .send(
                "Target.attachToTarget",
                json!({ "targetId": t2, "flatten": true }),
                None,
            )
            .await;
        assert!(r.is_err());
        // A's CDP session is not usable through B's endpoint either.
        let sid = a.attach(&s.first_target).await.unwrap();
        assert!(b.evaluate(&sid, "1").await.is_err());
        // Each endpoint only accepts its own token.
        let wrong = format!("Bearer {}", s.endpoint.token);
        assert_eq!(upgrade_status(&ep2.url, Some(&wrong)).await, 401);
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn unregister_drops_clients() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        assert_eq!(listed(&c).await.len(), 1);
        s.proxy.unregister(&s.session);
        let failed = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if c.send("Target.getTargets", json!({}), None).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        assert!(failed.is_ok(), "client still works 2 s after unregister");
        let auth = format!("Bearer {}", s.endpoint.token);
        assert_eq!(upgrade_status(&s.endpoint.url, Some(&auth)).await, 401);
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn session_tabs_have_no_extension_privileges() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        let counter_url = format!("{}/counter", s.fixture.origin);
        let blank = create_tab(&c, json!({})).await;
        let counter = create_tab(&c, json!({ "url": counter_url })).await;
        let apis = r#"typeof chrome === "undefined" ? "none" : (typeof chrome.tabs + "," + typeof chrome.debugger + "," + typeof chrome.tabGroups)"#;
        for (target, expect_origin) in [
            (&s.first_target, None),
            (&blank, None),
            (&counter, Some(s.fixture.origin.as_str())),
        ] {
            let sid = c.attach(target).await.unwrap();
            if let Some(origin) = expect_origin {
                // The bridge navigates after creating the tab; wait for the page itself.
                let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
                while c.evaluate(&sid, "location.origin").await.unwrap() != origin {
                    assert!(tokio::time::Instant::now() < deadline, "page did not load");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
            let found = c.evaluate(&sid, apis).await.unwrap();
            let origin = c.evaluate(&sid, "location.origin").await.unwrap();
            let href = c.evaluate(&sid, "location.href").await.unwrap();
            eprintln!("{href}: apis={found} origin={origin}");
            assert!(
                !found.as_str().unwrap().contains("object"),
                "{href}: {found}"
            );
            assert!(
                !origin.as_str().unwrap().starts_with("chrome-extension://"),
                "{href}: {origin}"
            );
        }
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn navigate_to_file_url_is_refused() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        let sid = c.attach(&s.first_target).await.unwrap();
        let r = c
            .send(
                "Page.navigate",
                json!({ "url": "file:///etc/hosts" }),
                Some(&sid),
            )
            .await;
        let err = format!("{:#}", r.unwrap_err());
        assert!(err.contains("url scheme"), "{err}");
        let href = c.evaluate(&sid, "location.href").await.unwrap();
        assert_eq!(href, "about:blank");
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn human_tab_opened_during_session_loads_normally() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let c = common::client(&s.endpoint).await;
        c.send(
            "Target.setAutoAttach",
            json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
            None,
        )
        .await
        .unwrap();
        // CDP cannot address the human profile's context in Target.createTarget, so the human
        // page opens the tab itself, as a person clicking a link would.
        let b = &s.browser.conn;
        let before: Vec<String> = page_targets(b)
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.target_id)
            .collect();
        let human = b.attach(&s.human_target).await.unwrap();
        let open = format!("window.open('{}/counter'); 'opened'", s.fixture.origin);
        b.send(
            "Runtime.evaluate",
            json!({ "expression": open, "userGesture": true }),
            Some(&human),
        )
        .await
        .unwrap();
        let mut t = None;
        for _ in 0..30 {
            t = page_targets(b)
                .await
                .unwrap()
                .into_iter()
                .map(|p| p.target_id)
                .find(|id| !before.contains(id));
            if t.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let t = t.expect("the human page did not open a tab");
        assert_eq!(
            common::context_of(b, &t).await,
            common::human_context(&s.browser).await
        );
        let sid = b.attach(&t).await.unwrap();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let title = tokio::time::timeout(
                Duration::from_millis(500),
                b.evaluate(&sid, "document.title"),
            )
            .await;
            if let Ok(Ok(v)) = title {
                if v == "counter" {
                    break;
                }
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "human tab did not load within 5 s"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // The session never sees the human tab.
        assert!(!listed(&c).await.contains(&t));
        assert!(page_targets(b)
            .await
            .unwrap()
            .iter()
            .any(|p| p.target_id == t));
        s.shutdown().await;
    });
}

type RawWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A websocket client of the endpoint with no CDP machinery: it reads only when asked.
async fn raw_client(endpoint: &pegboard_core::proxy::server::Endpoint) -> RawWs {
    let mut req = endpoint.url.as_str().into_client_request().unwrap();
    let auth = format!("Bearer {}", endpoint.token);
    req.headers_mut()
        .insert("Authorization", auth.parse().unwrap());
    tokio_tungstenite::connect_async(req).await.unwrap().0
}

/// Sends one request and reads until its response, discarding everything else.
async fn raw_call(ws: &mut RawWs, id: u64, method: &str, params: Value) -> Value {
    use futures_util::{SinkExt, StreamExt};
    let msg = json!({ "id": id, "method": method, "params": params });
    ws.send(tungstenite::Message::text(msg.to_string()))
        .await
        .unwrap();
    loop {
        let m = ws.next().await.expect("closed").unwrap();
        if let tungstenite::Message::Text(t) = m {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v["id"] == id {
                return v;
            }
        }
    }
}

fn auto_attach_waiting() -> Value {
    json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true })
}

fn page_ids(v: Vec<pegboard_core::cdp::TargetInfo>) -> Vec<String> {
    v.into_iter().map(|p| p.target_id).collect()
}

/// Makes the human page open `/counter` in a new tab, as a click would, and returns the
/// page ids from before. The call is deferred with setTimeout so that a frozen popup
/// cannot block this evaluate.
async fn schedule_human_popup(
    s: &common::SharedSessionFixture,
    human_session: &str,
) -> Vec<String> {
    let b = &s.browser.conn;
    let before = page_ids(page_targets(b).await.unwrap());
    let open = format!(
        "setTimeout(() => window.open('{}/counter'), 0); 'scheduled'",
        s.fixture.origin
    );
    b.send(
        "Runtime.evaluate",
        json!({ "expression": open, "userGesture": true }),
        Some(human_session),
    )
    .await
    .unwrap();
    before
}

async fn new_page(b: &CdpConn, before: &[String]) -> String {
    for _ in 0..50 {
        let now = page_ids(page_targets(b).await.unwrap());
        if let Some(t) = now.into_iter().find(|id| !before.contains(id)) {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the human page did not open a tab");
}

async fn open_human_popup(s: &common::SharedSessionFixture, human_session: &str) -> String {
    let before = schedule_human_popup(s, human_session).await;
    new_page(&s.browser.conn, &before).await
}

/// Whether the tab reaches document.title "counter" within `limit`, seen from the browser connection.
async fn loads_within(b: &CdpConn, target: &str, limit: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + limit;
    let Ok(Ok(sid)) = tokio::time::timeout(limit, b.attach(target)).await else {
        return false;
    };
    while tokio::time::Instant::now() < deadline {
        let title = tokio::time::timeout(
            Duration::from_millis(500),
            b.evaluate(&sid, "document.title"),
        )
        .await;
        if let Ok(Ok(v)) = title {
            if v == "counter" {
                return true;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

async fn connections_reach_zero(s: &common::SharedSessionFixture, limit: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + limit;
    while s.proxy.open_connections() != 0 {
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    true
}

#[test]
#[ignore]
fn client_that_stops_reading_cannot_stall_unregister_or_freeze_human_tabs() {
    common::run(async {
        use futures_util::SinkExt;
        let s = common::shared_session_fixture().await;
        let mut ws = raw_client(&s.endpoint).await;
        let attached = raw_call(
            &mut ws,
            1,
            "Target.attachToTarget",
            json!({ "targetId": s.first_target, "flatten": true }),
        )
        .await;
        let sid = attached["result"]["sessionId"]
            .as_str()
            .unwrap()
            .to_string();
        raw_call(&mut ws, 2, "Target.setAutoAttach", auto_attach_waiting()).await;
        assert_eq!(s.proxy.open_connections(), 1);
        // From here on the client never reads: 1 MB answers pile up behind it.
        for id in 3..203u64 {
            let msg = json!({ "id": id, "sessionId": sid, "method": "Runtime.evaluate",
            "params": { "expression": "'x'.repeat(1 << 20)", "returnByValue": true } });
            if ws
                .send(tungstenite::Message::text(msg.to_string()))
                .await
                .is_err()
            {
                break;
            }
        }
        let human = s.browser.conn.attach(&s.human_target).await.unwrap();
        let popup = open_human_popup(&s, &human).await;
        assert!(
            loads_within(&s.browser.conn, &popup, Duration::from_secs(5)).await,
            "human popup froze behind a client that does not read"
        );
        s.proxy.unregister(&s.session);
        assert!(
            connections_reach_zero(&s, Duration::from_secs(3)).await,
            "upstream still open 3 s after unregister"
        );
        drop(ws);
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn human_popup_is_released_while_tab_creation_is_in_flight() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        // Every tab creation stays in flight for 8 s, longer than the 5 s the popup may take.
        s.proxy.set_tab_creation_delay(Duration::from_secs(8));
        let c = common::client(&s.endpoint).await;
        c.send("Target.setAutoAttach", auto_attach_waiting(), None)
            .await
            .unwrap();
        let creations: Vec<_> = (0..3)
            .map(|_| {
                let c = c.clone();
                tokio::spawn(async move { c.send("Target.createTarget", json!({}), None).await })
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let human = s.browser.conn.attach(&s.human_target).await.unwrap();
        let popup = open_human_popup(&s, &human).await;
        assert!(
            loads_within(&s.browser.conn, &popup, Duration::from_secs(5)).await,
            "human popup was held while tab creations were in flight"
        );
        for h in creations {
            let r = h.await.unwrap().unwrap();
            assert!(r["targetId"].is_string());
        }
        assert_eq!(listed(&c).await.len(), 4);
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn disconnect_right_after_human_popup_does_not_freeze_it() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let human = s.browser.conn.attach(&s.human_target).await.unwrap();
        for round in 0..5 {
            let mut ws = raw_client(&s.endpoint).await;
            raw_call(&mut ws, 1, "Target.setAutoAttach", auto_attach_waiting()).await;
            // Schedule the popup, then vanish at once without a close handshake.
            let before = schedule_human_popup(&s, &human).await;
            drop(ws);
            let popup = new_page(&s.browser.conn, &before).await;
            assert!(
                loads_within(&s.browser.conn, &popup, Duration::from_secs(5)).await,
                "round {round}: human popup froze after the client disconnected"
            );
        }
        assert!(connections_reach_zero(&s, Duration::from_secs(3)).await);
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn client_turning_auto_attach_off_does_not_freeze_human_popup() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let human = s.browser.conn.attach(&s.human_target).await.unwrap();
        let c = common::client(&s.endpoint).await;
        let off = json!({ "autoAttach": false, "waitForDebuggerOnStart": false, "flatten": true });
        for round in 0..5 {
            c.send("Target.setAutoAttach", auto_attach_waiting(), None)
                .await
                .unwrap();
            // Chrome detaches every auto-attached session when auto-attach goes off, also the
            // popup's if the proxy has not resumed it yet.
            let before = schedule_human_popup(&s, &human).await;
            c.send("Target.setAutoAttach", off.clone(), None)
                .await
                .unwrap();
            let popup = new_page(&s.browser.conn, &before).await;
            assert!(
                loads_within(&s.browser.conn, &popup, Duration::from_secs(5)).await,
                "round {round}: human popup froze after the client turned auto-attach off"
            );
        }
        s.shutdown().await;
    });
}

#[test]
#[ignore]
fn targets_entering_the_scope_are_reported_before_the_client_hears_of_them() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
        let log = seen.clone();
        s.proxy.on_target_added(move |id, target| {
            log.lock().unwrap().push((id.0.clone(), target.to_string()));
        });
        let c = common::client(&s.endpoint).await;
        // A tab created through the client: reported by the time the client has its reply.
        let t = create_tab(&c, json!({ "url": "about:blank" })).await;
        assert_eq!(
            seen.lock().unwrap().clone(),
            vec![(s.session.0.clone(), t.clone())]
        );
        // An adopted popup.
        let ids = open_popup(&s, &c).await;
        let popup = ids
            .iter()
            .find(|id| **id != s.first_target && **id != t)
            .expect("popup listed")
            .clone();
        assert!(seen
            .lock()
            .unwrap()
            .contains(&(s.session.0.clone(), popup.clone())));
        // add_target reports only targets new to the scope; remove_target takes them out.
        seen.lock().unwrap().clear();
        let (_, other) = s.bridge.create_group("other", "red").await.unwrap();
        assert!(s.proxy.add_target(&s.session, &other));
        assert!(s.proxy.add_target(&s.session, &other));
        assert_eq!(
            seen.lock().unwrap().clone(),
            vec![(s.session.0.clone(), other.clone())]
        );
        assert!(listed(&c).await.contains(&other));
        s.proxy.remove_target(&s.session, &other);
        assert!(!s.proxy.targets(&s.session).contains(&other));
        assert!(!listed(&c).await.contains(&other));
        let unknown = pegboard_protocol::SessionId::generate();
        assert!(!s.proxy.add_target(&unknown, &other));
        s.shutdown().await;
    });
}

/// A session client cannot lift the deny policy the daemon puts on the profile: every
/// download-control call is refused, and a download afterwards still writes no file.
#[test]
#[ignore]
fn agent_cannot_reenable_downloads() {
    common::run(async {
        let s = common::shared_session_fixture().await;
        let probe = common::DownloadProbe::new();
        let dir = tempfile::tempdir().unwrap();
        let c = common::client(&s.endpoint).await;
        let session = c.attach(&s.first_target).await.unwrap();
        let allow = |extra: Value| {
            let mut p = json!({ "behavior": "allow", "downloadPath": dir.path() });
            p.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            p
        };
        let attempts = [
            ("Browser.setDownloadBehavior", allow(json!({})), None),
            (
                "Browser.setDownloadBehavior",
                allow(json!({ "browserContextId": s.agent_context })),
                None,
            ),
            (
                "Browser.setDownloadBehavior",
                allow(json!({ "browserContextId": s.agent_context })),
                Some(session.as_str()),
            ),
            (
                "Page.setDownloadBehavior",
                allow(json!({})),
                Some(session.as_str()),
            ),
            ("Browser.cancelDownload", json!({ "guid": "x" }), None),
        ];
        for (method, params, sid) in attempts {
            let r = c.send(method, params, sid).await;
            assert!(r.is_err(), "{method} (session {sid:?}) was accepted: {r:?}");
        }

        // The tab has a page of its own first, as an agent's tab has: Chrome closes a tab that
        // has never shown anything when it turns out to be only a download, which would end the
        // session id this test navigates with before it has tried both kinds of download.
        c.navigate(&session, &format!("{}/counter", s.fixture.origin))
            .await
            .unwrap();
        for path in [
            format!("/dl/{}", probe.token),
            format!("/zip/{}.zip", probe.token),
        ] {
            c.send(
                "Page.navigate",
                json!({ "url": format!("{}{path}", s.fixture.origin) }),
                Some(&session),
            )
            .await
            .unwrap();
            tokio::time::sleep(Duration::from_secs(4)).await;
            // The tab and its session survived the blocked download.
            assert_eq!(c.evaluate(&session, "1 + 1").await.unwrap(), 2, "{path}");
            eprintln!(
                "after {path}: real ~/Downloads entries with the token: {:?}",
                probe.in_real_downloads()
            );
        }
        // A new blank tab whose first navigation is a download, as an agent's `tab new <url>`
        // makes one. Chrome may close such a tab and end its CDP session: that is allowed here
        // (errors below are ignored on purpose); what must hold is that no file is written.
        let blank_probe = common::DownloadProbe::new();
        let blank = create_tab(&c, json!({})).await;
        let blank_url = format!("{}/dl/{}", s.fixture.origin, blank_probe.token);
        match c.attach(&blank).await {
            Ok(blank_session) => {
                let r = c
                    .send(
                        "Page.navigate",
                        json!({ "url": blank_url }),
                        Some(&blank_session),
                    )
                    .await;
                eprintln!("blank tab: navigating straight to a download: {r:?}");
            }
            Err(e) => eprintln!("blank tab: attach failed: {e:#}"),
        }
        tokio::time::sleep(Duration::from_secs(4)).await;
        eprintln!(
            "blank tab still listed: {}",
            listed(&c).await.contains(&blank)
        );
        eprintln!(
            "after the blank tab's download: real ~/Downloads entries with the token: {:?}",
            blank_probe.in_real_downloads()
        );
        let leaked = probe.in_real_downloads();
        assert!(leaked.is_empty(), "a download was saved: {leaked:?}");
        let leaked = blank_probe.in_real_downloads();
        assert!(
            leaked.is_empty(),
            "a download of the blank tab was saved: {leaked:?}"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        s.shutdown().await;
    });
}

/// Closes a tab the way the human does: not through the session's connection.
async fn human_closes(b: &pegboard_core::browser::Browser, target: &str) {
    b.conn
        .send("Target.closeTarget", json!({ "targetId": target }), None)
        .await
        .unwrap();
}

#[test]
#[ignore]
fn client_learns_that_a_tab_it_knew_was_closed_by_the_human() {
    common::run(async {
        let h = common::Harness::start();
        let (info, ep) = h.create("/counter").await;
        let c = common::client(&ep).await;
        let mut events = c.events();
        c.send(
            "Target.setDiscoverTargets",
            json!({ "discover": true }),
            None,
        )
        .await
        .unwrap();
        let second = create_tab(&c, json!({ "url": "about:blank" })).await;
        let attached = c
            .send(
                "Target.attachToTarget",
                json!({ "targetId": second, "flatten": true }),
                None,
            )
            .await
            .unwrap();
        let cdp_session = attached["sessionId"].as_str().unwrap().to_string();
        assert!(listed(&c).await.contains(&second));

        // The daemon's watcher takes a closed target out of the scope as soon as it hears of
        // it, and which of it and this connection hears first is a race. Do the watcher's
        // part first, so the destroy event always finds the target outside the scope and
        // only the told-targets rule can pass it on.
        h.proxy.remove_target(&info.id, &second);
        human_closes(&h.browser, &second).await;

        let (mut destroyed, mut detached) = (false, false);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !(destroyed && detached) && tokio::time::Instant::now() < deadline {
            let Ok(Ok(e)) = tokio::time::timeout(Duration::from_millis(200), events.recv()).await
            else {
                continue;
            };
            destroyed |= e.method == "Target.targetDestroyed" && e.params["targetId"] == second;
            detached |=
                e.method == "Target.detachedFromTarget" && e.params["sessionId"] == cdp_session;
        }
        assert!(destroyed, "no Target.targetDestroyed for the closed tab");
        assert!(detached, "no Target.detachedFromTarget for its CDP session");
        assert_eq!(listed(&c).await, vec![info.targets[0].clone()]);
        h.finish().await;
    });
}

#[test]
#[ignore]
fn client_never_hears_about_targets_it_did_not_know() {
    common::run(async {
        let h = common::Harness::start();
        let (_a, a_ep) = h.create("/counter").await;
        let (b, _b_ep) = h.create("/counter").await;
        let c = common::client(&a_ep).await;
        let mut events = c.events();
        c.send(
            "Target.setDiscoverTargets",
            json!({ "discover": true }),
            None,
        )
        .await
        .unwrap();
        // Another session's tab and a tab of the human's, both closed by the human.
        let human = h
            .browser
            .conn
            .send("Target.createTarget", json!({ "url": "about:blank" }), None)
            .await
            .unwrap()["targetId"]
            .as_str()
            .unwrap()
            .to_string();
        human_closes(&h.browser, &human).await;
        human_closes(&h.browser, &b.targets[0]).await;
        // A tab of this session, closed the same way, is reported: the test can hear.
        let own = create_tab(&c, json!({ "url": "about:blank" })).await;
        human_closes(&h.browser, &own).await;
        let mut own_heard = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while tokio::time::Instant::now() < deadline {
            let Ok(Ok(e)) = tokio::time::timeout(Duration::from_millis(200), events.recv()).await
            else {
                continue;
            };
            let about = e.params["targetId"]
                .as_str()
                .or_else(|| e.params["targetInfo"]["targetId"].as_str())
                .unwrap_or_default();
            assert!(
                about != human && about != b.targets[0],
                "heard {} about a target it did not know",
                e.method
            );
            own_heard |= e.method == "Target.targetDestroyed" && about == own;
        }
        assert!(
            own_heard,
            "no Target.targetDestroyed for the client's own tab"
        );
        h.finish().await;
    });
}

// ---------------------------------------------------------------------------------------------
// DOM.setFileInputFiles through a session endpoint (made by the session manager, so the
// session's policy decides which directories its endpoint takes files from).
// ---------------------------------------------------------------------------------------------

/// The files the page's `#f` holds, as names.
async fn chosen_names(c: &CdpConn, sid: &str) -> Value {
    c.evaluate(
        sid,
        "Array.from(document.getElementById('f').files).map(f => f.name)",
    )
    .await
    .unwrap()
}

/// Tries to put `path` into the page's `#f` through the endpoint.
async fn set_file(c: &CdpConn, sid: &str, path: &std::path::Path) -> anyhow::Result<Value> {
    let doc = c
        .send("DOM.getDocument", json!({}), Some(sid))
        .await
        .unwrap();
    let node = c
        .send(
            "DOM.querySelector",
            json!({ "nodeId": doc["root"]["nodeId"], "selector": "#f" }),
            Some(sid),
        )
        .await
        .unwrap();
    c.send(
        "DOM.setFileInputFiles",
        json!({ "nodeId": node["nodeId"], "files": [path.display().to_string()] }),
        Some(sid),
    )
    .await
}

#[test]
#[ignore]
fn set_file_input_files_only_takes_files_from_the_sessions_directories() {
    use pegboard_protocol::{ActionClass, SessionPolicy};
    common::run(async {
        let h = common::Harness::start();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let (up, outside) = (root.join("up"), root.join("outside"));
        std::fs::create_dir_all(up.join("sub")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(up.join("a.txt"), "hello").unwrap();
        std::fs::write(up.join("sub/deep.txt"), "deep").unwrap();
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();
        let allowing = SessionPolicy {
            allow: vec![ActionClass::Upload],
            upload_dir: Some(up.display().to_string()),
            ..SessionPolicy::default()
        };
        let (a, a_ep) = h.session_with_policy("/form", allowing.clone()).await;
        let (b, _) = h.session_with_policy("/form", allowing).await;
        let (plain, plain_ep) = h
            .session_with_policy("/form", SessionPolicy::default())
            .await;
        // The sessions' files directories hold a file each.
        let files = |id| pegboard_core::paths::ensure_session_files(&h.env.paths, id).unwrap();
        let (a_files, b_files, plain_files) = (files(&a.id), files(&b.id), files(&plain.id));
        for d in [&a_files, &b_files, &plain_files] {
            std::fs::write(d.join("got.txt"), "got").unwrap();
        }

        let mut ready = Vec::new();
        for (info, ep) in [(&a, &a_ep), (&plain, &plain_ep)] {
            let target = h.manager.info(&info.id).unwrap().targets[0].clone();
            let c = common::client(ep).await;
            let sid = c.attach(&target).await.unwrap();
            c.evaluate(
                &sid,
                "document.body.innerHTML = '<input id=f type=file multiple>'",
            )
            .await
            .unwrap();
            ready.push((c, sid));
        }
        let ((ca, sa), (cp, sp)) = (&ready[0], &ready[1]);

        // A session without --allow upload takes no file at all, not even its own.
        for path in [plain_files.join("got.txt"), up.join("a.txt")] {
            let e = set_file(cp, sp, &path).await.unwrap_err();
            assert!(format!("{e:#}").contains("upload directories"), "{e:#}");
        }
        assert_eq!(chosen_names(cp, sp).await, json!([]));

        // A session with it still refuses everything outside its two directories.
        for path in [
            outside.join("secret.txt"),
            b_files.join("got.txt"),
            up.join("sub/deep.txt"),
            plain_files.join("got.txt"),
            std::path::PathBuf::from("/etc/hosts"),
            up.join("../outside/secret.txt"),
        ] {
            let e = set_file(ca, sa, &path).await.unwrap_err();
            assert!(
                format!("{e:#}").contains("upload directories"),
                "{path:?}: {e:#}"
            );
            assert_eq!(chosen_names(ca, sa).await, json!([]), "{path:?}");
        }

        // A file directly inside the upload directory, or the session's own files, goes in.
        set_file(ca, sa, &up.join("a.txt")).await.unwrap();
        assert_eq!(chosen_names(ca, sa).await, json!(["a.txt"]));
        set_file(ca, sa, &a_files.join("got.txt")).await.unwrap();
        assert_eq!(chosen_names(ca, sa).await, json!(["got.txt"]));

        for id in [&a.id, &b.id, &plain.id] {
            h.close_session(id).await;
        }
    });
}

/// A session that asks a person before an upload, even with an upload directory, gives its
/// endpoint no directory at all: a client attached to it directly cannot set a file nobody
/// approved (phase 3b design, "업로드"; the approved copy's directory is opened only while its command
/// runs, by the daemon).
#[test]
#[ignore]
fn an_unapproved_file_cannot_be_set_through_the_session_endpoint() {
    use pegboard_protocol::SessionPolicy;
    common::run(async {
        let h = common::Harness::start();
        let tmp = tempfile::tempdir().unwrap();
        let up = tmp.path().canonicalize().unwrap().join("up");
        std::fs::create_dir(&up).unwrap();
        std::fs::write(up.join("a.txt"), "hello").unwrap();
        let asking = SessionPolicy {
            upload_dir: Some(up.display().to_string()),
            ..SessionPolicy::default()
        };
        let (info, ep) = h.session_with_policy("/form", asking).await;
        let files = pegboard_core::paths::ensure_session_files(&h.env.paths, &info.id).unwrap();
        std::fs::write(files.join("got.txt"), "got").unwrap();
        let target = h.manager.info(&info.id).unwrap().targets[0].clone();
        let c = common::client(&ep).await;
        let sid = c.attach(&target).await.unwrap();
        c.evaluate(
            &sid,
            "document.body.innerHTML = '<input id=f type=file multiple>'",
        )
        .await
        .unwrap();
        for path in [up.join("a.txt"), files.join("got.txt")] {
            let e = set_file(&c, &sid, &path).await.unwrap_err();
            let e = format!("{e:#}");
            assert!(e.contains("upload directories"), "{path:?}: {e}");
            assert_eq!(chosen_names(&c, &sid).await, json!([]), "{path:?}");
        }
        h.close_session(&info.id).await;
    });
}

/// An approved upload's window (what the daemon opens while the command runs) takes the
/// approved copy only, once, and only into a file input of the asked tab's top document:
/// a raw CDP client that makes an iframe's input known first (`DOM.getDocument` with
/// `pierce`) and points the call at it is refused by the proxy's own check of the node.
#[test]
#[ignore]
fn an_approved_upload_goes_only_into_the_top_document() {
    use pegboard_core::proxy::filter::UploadWindow;
    use pegboard_protocol::SessionPolicy;
    common::run(async {
        let h = common::Harness::start();
        let port = h.fixture.origin.rsplit(':').next().unwrap().to_string();
        let (info, ep) = h
            .session_with_policy(&format!("/xorigin/{port}/upload"), SessionPolicy::default())
            .await;
        let target = h.manager.info(&info.id).unwrap().targets[0].clone();
        let c = common::client(&ep).await;
        let sid = c.attach(&target).await.unwrap();
        for _ in 0..50 {
            if c.evaluate(&sid, "window.__frLoaded === true")
                .await
                .unwrap()
                == json!(true)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        c.evaluate(
            &sid,
            "document.body.insertAdjacentHTML('beforeend', '<input id=top type=file>')",
        )
        .await
        .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().canonicalize().unwrap().join("ok.txt");
        std::fs::write(&file, "ok").unwrap();
        let doc = c
            .send(
                "DOM.getDocument",
                json!({ "depth": -1, "pierce": true }),
                Some(&sid),
            )
            .await
            .unwrap();
        fn node_with_id(v: &Value, id: &str) -> Option<i64> {
            if let Some(a) = v.get("attributes").and_then(Value::as_array) {
                if a.windows(2).any(|w| w[0] == "id" && w[1] == id) {
                    return v["nodeId"].as_i64();
                }
            }
            ["children", "contentDocument"]
                .iter()
                .find_map(|k| match v.get(*k) {
                    Some(Value::Array(a)) => a.iter().find_map(|x| node_with_id(x, id)),
                    Some(o @ Value::Object(_)) => node_with_id(o, id),
                    _ => None,
                })
        }
        let framed = node_with_id(&doc["root"], "f").expect("the iframe's input");
        let top = node_with_id(&doc["root"], "top").expect("the top input");
        let open = || {
            h.manager.set_upload_window(
                &info.id,
                Some(UploadWindow {
                    files: vec![file.clone()],
                    target: target.clone(),
                    origin: h.fixture.origin.clone(),
                }),
            )
        };
        let set = |node: i64| {
            let c = &c;
            let sid = &sid;
            let file = file.display().to_string();
            async move {
                c.send(
                    "DOM.setFileInputFiles",
                    json!({ "nodeId": node, "files": [file] }),
                    Some(sid),
                )
                .await
            }
        };
        // Into the iframe's input: refused by the node check.
        open();
        let e = set(framed).await.unwrap_err();
        assert!(format!("{e:#}").contains("not in the page"), "{e:#}");
        // Into the top document's input: it goes, once.
        open();
        set(top).await.unwrap();
        let n = c
            .evaluate(&sid, "document.getElementById('top').files.length")
            .await
            .unwrap();
        assert_eq!(n, json!(1));
        let e = set(top).await.unwrap_err();
        assert!(
            format!("{e:#}").contains("upload directories"),
            "used up: {e:#}"
        );
        h.manager.set_upload_window(&info.id, None);
        h.close_session(&info.id).await;
    });
}

/// The proxy's upload-check world (security review of the upload window): after an approved
/// upload's check ran, a raw client that has `Runtime.enable` was never told of the world's
/// context, and trying every context id it could guess either lands in a context it was told
/// of or is refused as pegboard's own (at least once: the world is there). Without the
/// refusal (filter rule 5b) a guessed id evaluates in the proxy's world.
#[test]
#[ignore]
fn a_client_cannot_reach_the_upload_check_world() {
    use pegboard_core::proxy::filter::UploadWindow;
    use pegboard_protocol::SessionPolicy;
    common::run(async {
        let h = common::Harness::start();
        let (info, ep) = h
            .session_with_policy("/upload", SessionPolicy::default())
            .await;
        let target = h.manager.info(&info.id).unwrap().targets[0].clone();
        let c = common::client(&ep).await;
        let sid = c.attach(&target).await.unwrap();
        let mut events = c.events();
        c.send("Runtime.enable", json!({}), Some(&sid))
            .await
            .unwrap();
        c.evaluate(&sid, "window.__mainWorld = 1").await.unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().canonicalize().unwrap().join("ok.txt");
        std::fs::write(&file, "ok").unwrap();
        h.manager.set_upload_window(
            &info.id,
            Some(UploadWindow {
                files: vec![file.clone()],
                target: target.clone(),
                origin: h.fixture.origin.clone(),
            }),
        );
        set_file(&c, &sid, &file).await.unwrap();
        assert_eq!(chosen_names(&c, &sid).await, json!(["ok.txt"]));
        h.manager.set_upload_window(&info.id, None);
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let mut told = std::collections::HashSet::new();
        while let Ok(e) = events.try_recv() {
            if e.method == "Runtime.executionContextCreated" {
                let ctx = &e.params["context"];
                assert!(
                    !ctx["name"]
                        .as_str()
                        .unwrap_or("")
                        .starts_with("pegboard-upload-check"),
                    "the client was told of the check's world: {ctx}"
                );
                told.insert(ctx["id"].as_i64().unwrap());
            }
        }
        let mut refused = 0;
        for id in 1..=400i64 {
            match c
                .send(
                    "Runtime.evaluate",
                    json!({ "expression": "typeof window.__mainWorld", "contextId": id,
                            "returnByValue": true }),
                    Some(&sid),
                )
                .await
            {
                Ok(_) => assert!(
                    told.contains(&id),
                    "evaluated in context {id}, not the client's"
                ),
                Err(e) if format!("{e:#}").contains("pegboard's own") => refused += 1,
                Err(_) => {}
            }
        }
        assert!(
            refused >= 1,
            "the check's world was not found among ids 1..=400"
        );
        h.close_session(&info.id).await;
    });
}

/// The screen stream is the recorder's: an agent can neither start, stop nor acknowledge one
/// on its own session (refused by the proxy), and the recording's stream goes on.
#[test]
#[ignore]
fn agent_cannot_start_or_stop_the_screencast() {
    common::run(async {
        let sh = common::shared();
        let (info, ep) = sh.session("/counter").await;
        let first = sh.manager.info(&info.id).unwrap().targets[0].clone();
        let manifest = pegboard_core::actionlog::Manifest::new(
            &info.recording_id,
            &info.id.0,
            "",
            &info.profile,
            &info.created_at,
            "chrome",
            "agent-browser",
        );
        let log = pegboard_core::actionlog::ActionLog::open(&sh.env.paths, manifest).unwrap();
        let handle = log.manifest_handle();
        let context = sh.manager.context_of(&info.id).unwrap();
        sh.recorder
            .begin_session(
                &info.id,
                &context,
                std::sync::Arc::new(tokio::sync::Mutex::new(log)),
                handle.clone(),
                Vec::new(),
            )
            .await;
        let screen = handle.dir().join("screen").join(&first);
        let frames = || {
            std::fs::read_dir(&screen)
                .map(|d| {
                    d.filter(|e| {
                        e.as_ref()
                            .unwrap()
                            .file_name()
                            .to_string_lossy()
                            .ends_with(".jpg")
                    })
                    .count()
                })
                .unwrap_or(0)
        };
        assert!(
            common::eventually(10, || async { frames() > 0 }).await,
            "the recording wrote no frame"
        );

        let c = common::client(&ep).await;
        let session = c.attach(&first).await.unwrap();
        for (method, params) in [
            (
                "Page.startScreencast",
                json!({ "format": "jpeg", "maxWidth": 320 }),
            ),
            ("Page.stopScreencast", json!({})),
            ("Page.screencastFrameAck", json!({ "sessionId": 1 })),
        ] {
            let r = c.send(method, params, Some(&session)).await;
            let err = format!("{:#}", r.expect_err(method));
            assert!(
                err.contains("pegboard records the session's screen itself"),
                "{method}: {err}"
            );
        }
        // The recorder's stream goes on (the page changes every 100 ms).
        let before = frames();
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let after = frames();
        assert!(after >= before + 3, "{before} -> {after} frames");
        sh.recorder.end_session(&info.id).await;
        assert_eq!(
            handle.get().screen,
            pegboard_core::actionlog::ScreenStatus::Recorded
        );
        c.close();
        sh.close_session(&info.id).await;
    });
}
