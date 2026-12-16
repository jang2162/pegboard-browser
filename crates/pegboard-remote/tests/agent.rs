//! The daemon's account role (phase 5 task 5).

mod common;

use common::Rig;
use pegboard_core::sync::{SyncedFile, SyncedSettings};
use pegboard_remote::agent::AccountAgent;
use pegboard_remote::keystore::FileStore;
use pegboard_remote::{account, settings, state};
use pegboard_tunnel::Kind;
use std::time::Duration;

#[tokio::test]
async fn agent_keeps_this_devices_settings_read() {
    let rig = Rig::new().await;
    let b = rig.device("phone", false).await;
    let agent = AccountAgent::start(
        b.home(),
        Box::new(FileStore::new(b.dir.path().join("keys"))),
        Duration::from_millis(50),
    )
    .expect("b is in an account");
    let mut st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let mut s = SyncedSettings::new(0);
    s.policy.forbid_clipboard = true;
    settings::publish(&rig.a.home(), &api, &mut st, s, None)
        .await
        .unwrap();
    let path = settings::synced_file(&b.home(), Kind::Device);
    for _ in 0..200 {
        if let Some(SyncedFile::Known { settings, .. }) = std::fs::read(&path)
            .ok()
            .and_then(|x| serde_json::from_slice(&x).ok())
        {
            assert!(settings.policy.forbid_clipboard);
            drop(agent);
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the agent did not bring the settings");
}

#[tokio::test]
async fn agent_starts_only_in_an_account() {
    let dir = tempfile::tempdir().unwrap();
    assert!(AccountAgent::start(
        dir.path().to_path_buf(),
        Box::new(FileStore::new(dir.path().join("keys"))),
        Duration::from_millis(50),
    )
    .is_none());
}

#[tokio::test]
async fn agent_and_cli_share_remote_json_without_losing_the_head() {
    let rig = Rig::new().await;
    let home = rig.a.home();
    let stale = rig.a.state(Kind::Device).unwrap();
    // The log moves on (another process verified and saved it).
    let _b = rig.device("phone", false).await;
    let newer = rig.a.state(Kind::Device).unwrap();
    assert!(newer.head.seq > stale.head.seq);
    // A process that read the file before saves what it had: the newer head stays.
    state::save(&home, &stale).unwrap();
    assert_eq!(rig.a.state(Kind::Device).unwrap().head, newer.head);
}

/// Security review I6: a removal whose key change did not happen (the removing command
/// stopped) is made good by the account role: a new epoch, the settings sealed again.
#[tokio::test]
async fn agent_changes_the_key_after_a_removal_that_did_not() {
    let rig = Rig::new().await;
    let b = rig.device("phone", false).await;
    let mut st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let mut s = SyncedSettings::new(0);
    s.policy.forbid_clipboard = true;
    settings::publish(&rig.a.home(), &api, &mut st, s, None)
        .await
        .unwrap();
    let bid = b.state(Kind::Device).unwrap().me;
    account::append_entries(&rig.a.home(), &api, &mut st, |_| {
        Ok(pegboard_tunnel::log::Op::Remove {
            id: bid.clone(),
            reason: "lost".into(),
        })
    })
    .await
    .unwrap();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st)
        .await
        .unwrap();
    assert!(v.epoch_stale());
    pegboard_remote::agent::round(&rig.a.home(), &rig.a.store)
        .await
        .unwrap();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st)
        .await
        .unwrap();
    assert_eq!(v.epoch(), 2);
    assert!(!v.epoch_stale());
    let r = v.settings().unwrap();
    assert_eq!((r.epoch, r.version), (2, 2));
}

/// Review m-6: settings left sealed with an older epoch than the log's are sealed again by
/// a member holding the key.
#[tokio::test]
async fn agent_seals_settings_again_after_a_key_change_that_did_not() {
    let rig = Rig::new().await;
    let mut st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    settings::publish(&rig.a.home(), &api, &mut st, SyncedSettings::new(0), None)
        .await
        .unwrap();
    let key = pegboard_tunnel::acctkey::AccountKey::generate(2);
    account::append_entries(&rig.a.home(), &api, &mut st, |s| {
        Ok(pegboard_tunnel::log::Op::KeyEpoch {
            epoch: 2,
            wraps: pegboard_tunnel::acctkey::wrap_all(&key, s).unwrap(),
        })
    })
    .await
    .unwrap();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st)
        .await
        .unwrap();
    assert_eq!((v.epoch(), v.settings().unwrap().epoch), (2, 1));
    pegboard_remote::agent::round(&rig.a.home(), &rig.a.store)
        .await
        .unwrap();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st)
        .await
        .unwrap();
    let r = v.settings().unwrap();
    assert_eq!((r.epoch, r.version), (2, 2));
}

// ---- the confirm streams and the other channels (phase 5 task 5 and 6) ----

use common::{pair, start_relay, Member, Ui};
use pegboard_core::confirm::ConfirmAsk;
use pegboard_protocol::{ActionClass, ConfirmAnswer, ConfirmBy, ConfirmOutcome, SessionId};
use pegboard_remote::agent::{AgentOpts, RemoteConfirm, MAX_AGENT_STREAMS};
use pegboard_remote::relay::run::Opts;
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::log::Level;
use pegboard_tunnel::MemberId;
use serde_json::json;

fn quick() -> AgentOpts {
    AgentOpts {
        period: Duration::from_millis(100),
        backoff_min: Duration::from_millis(100),
        backoff_max: Duration::from_millis(400),
    }
}

fn agent_of(m: &Member) -> AccountAgent {
    AccountAgent::start_with(
        m.home(),
        Box::new(FileStore::new(m.dir.path().join("keys"))),
        quick(),
    )
    .expect("in an account")
}

async fn give(rig: &Rig, relay: &str, name: &str, levels: &[Level], yes: bool) {
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        relay,
        name,
        levels.to_vec(),
        yes,
    )
    .await
    .unwrap();
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{what} did not happen");
}

/// A remote session `m` makes through the rig's relay.
async fn session_of(rig: &Rig, m: &Member) -> String {
    let mut st = m.state(Kind::Device).unwrap();
    let api = account::api_for(&m.home(), &m.store, &st).unwrap();
    let (mut c, _) = pegboard_remote::client::open_after_sync(
        &m.home(),
        &api,
        &mut st,
        &rig.relay_id,
        Channel::Core,
    )
    .await
    .unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    c.close().await;
    info["id"].as_str().unwrap().to_owned()
}

fn ask(
    rig: &Rig,
    session: &str,
) -> tokio::task::JoinHandle<pegboard_core::confirm::ConfirmDecision> {
    let (b, sid) = (rig.fake.confirm.clone(), session.to_owned());
    tokio::spawn(async move {
        b.ask(ConfirmAsk {
            session_id: SessionId(sid),
            session_name: "x".into(),
            profile: "default".into(),
            class: ActionClass::Upload,
            details: Vec::new(),
            offer_allow_for_session: false,
            place: None,
        })
        .await
    })
}

async fn next_event(rx: &mut tokio::sync::broadcast::Receiver<RemoteConfirm>) -> RemoteConfirm {
    tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .expect("an event")
        .unwrap()
}

/// The relays a link is connected to.
fn connected(agent: &AccountAgent) -> Vec<MemberId> {
    agent
        .confirm_links()
        .into_iter()
        .filter(|l| l.connected)
        .map(|l| l.relay)
        .collect()
}

#[tokio::test]
async fn agent_keeps_one_confirm_stream_per_relay_with_the_level() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    give(&rig, "office-mac", "phone", &[Level::Confirm], true).await;
    // A second relay where b has no `confirm`.
    let home2 = Member::at(common::short_home());
    let r2 = pair(
        &rig.s,
        &rig.a,
        &home2,
        Kind::Relay,
        "home-mac",
        &mut Ui::new(true),
    )
    .await
    .0
    .unwrap()
    .me;
    let (fake2, _t2, _d2) = start_relay(
        &home2,
        Opts {
            check_binary: None,
            ..Opts::default()
        },
    )
    .await;
    give(&rig, "home-mac", "phone", &[Level::Use], true).await;
    let sid = session_of(&rig, &b).await;
    let agent = agent_of(&b);
    let mut events = agent.confirm_events();
    until("the confirm stream", || {
        connected(&agent) == vec![rig.relay_id.clone()]
    })
    .await;
    // One stream, kept: several rounds later still one, and one subscription on the relay.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(agent.confirm_links().len(), 1);
    assert_eq!(agent.streams_open(), 1);
    let subs = rig
        .fake
        .methods()
        .iter()
        .filter(|m| *m == "confirm.subscribe")
        .count();
    assert_eq!(subs, 1);
    assert!(fake2.methods().iter().all(|m| m != "confirm.subscribe"));
    // A question of b's session comes as an event, and b's answer is the remote one.
    let q = ask(&rig, &sid);
    let RemoteConfirm::Pending {
        relay,
        relay_name,
        confirm,
    } = next_event(&mut events).await
    else {
        panic!("not pending")
    };
    assert_eq!(
        (relay.clone(), relay_name.as_str()),
        (rig.relay_id.clone(), "office-mac")
    );
    assert_eq!(confirm.session_id.0, sid);
    agent
        .respond_confirm(&relay, &confirm.confirm_id, ConfirmAnswer::Deny)
        .await
        .unwrap();
    let d = q.await.unwrap();
    assert_eq!(d.outcome, ConfirmOutcome::Denied);
    assert_eq!(
        d.by,
        Some(ConfirmBy::Remote(
            b.state(Kind::Device).unwrap().me.to_string()
        ))
    );
    assert!(matches!(
        next_event(&mut events).await,
        RemoteConfirm::Gone {
            outcome: Some(ConfirmOutcome::Denied),
            ..
        }
    ));
    // The level on the second relay: a stream there too. Taken on the first: that one ends.
    give(&rig, "home-mac", "phone", &[Level::Confirm], true).await;
    until("the second stream", || connected(&agent).len() == 2).await;
    give(&rig, "office-mac", "phone", &[Level::Confirm], false).await;
    until("the first stream gone", || {
        agent
            .confirm_links()
            .iter()
            .map(|l| &l.relay)
            .collect::<Vec<_>>()
            == vec![&r2]
    })
    .await;
    until("one stream", || agent.streams_open() == 1).await;
}

#[tokio::test]
async fn agent_reconnects_with_backoff() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    give(&rig, "office-mac", "phone", &[Level::Confirm], true).await;
    let sid = session_of(&rig, &b).await;
    let agent = AccountAgent::start_with(
        b.home(),
        Box::new(FileStore::new(b.dir.path().join("keys"))),
        AgentOpts {
            period: Duration::from_millis(100),
            backoff_min: Duration::from_millis(300),
            backoff_max: Duration::from_millis(600),
        },
    )
    .unwrap();
    let mut events = agent.confirm_events();
    until("the confirm stream", || connected(&agent).len() == 1).await;
    // The server drops the relay; it comes back after its own backoff (about a second).
    let t0 = std::time::Instant::now();
    rig.s.app.hub.kick(1, &rig.relay_id);
    let mut worst = 0;
    until("the stream broke", || connected(&agent).is_empty()).await;
    loop {
        let l = agent.confirm_links();
        worst = worst.max(l[0].failures);
        if l[0].connected {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(15), "not back");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // It waited between tries (300 ms doubling to 600 ms), not hammering the server: each
    // failure was followed by at least 300 ms.
    let secs = t0.elapsed().as_secs_f64();
    assert!(worst >= 1, "it never failed");
    assert!(
        (worst as f64) <= secs / 0.3 + 1.0,
        "{worst} failures in {secs} s"
    );
    // And it serves again.
    let q = ask(&rig, &sid);
    assert!(matches!(
        next_event(&mut events).await,
        RemoteConfirm::Pending { .. }
    ));
    drop(q);
}

#[tokio::test]
async fn agent_brings_a_withheld_log_like_the_cli() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    give(&rig, "office-mac", "phone", &[Level::Confirm], true).await;
    let sid = session_of(&rig, &b).await;
    // The server hides the newer log from the relay, and tells it nothing.
    let relay_head = b.state(Kind::Device).unwrap().head.seq;
    *rig.s.app.hub.no_notices.lock().unwrap() = true;
    *rig.s.app.hostile.hide_tail.lock().unwrap() = Some((rig.relay_id.clone(), relay_head));
    let t = Member::new();
    pair(
        &rig.s,
        &rig.a,
        &t,
        Kind::Device,
        "tablet",
        &mut Ui::new(true),
    )
    .await
    .0
    .unwrap();
    // b's agent reads the newer log and opens its confirm stream: the relay waits for the
    // entries, the agent brings them inside the stream, and the stream is served.
    let agent = agent_of(&b);
    let mut events = agent.confirm_events();
    until("the confirm stream", || connected(&agent).len() == 1).await;
    until("the entries brought", || {
        std::fs::read_to_string(rig.relay.home().join("relay-audit.jsonl"))
            .unwrap_or_default()
            .contains("log.brought")
    })
    .await;
    assert!(b.state(Kind::Device).unwrap().head.seq > relay_head);
    let q = ask(&rig, &sid);
    assert!(matches!(
        next_event(&mut events).await,
        RemoteConfirm::Pending { .. }
    ));
    drop(q);
}

#[tokio::test]
async fn agent_stream_counts_stay_under_the_device_limit() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    give(
        &rig,
        "office-mac",
        "phone",
        &[
            Level::Confirm,
            Level::ScreenView,
            Level::RecordingRead,
            Level::CredentialProvide,
        ],
        true,
    )
    .await;
    let agent = agent_of(&b);
    until("the confirm stream", || connected(&agent).len() == 1).await;
    let r = rig.relay_id.clone();
    // The confirm stream is the agent's own.
    assert!(agent.open(&r, Channel::Confirm).await.is_err());
    let mut held = Vec::new();
    for _ in 0..2 {
        held.push(agent.open(&r, Channel::Screen).await.unwrap());
    }
    let e = agent.open(&r, Channel::Screen).await.err().unwrap();
    assert_eq!(e.code, pegboard_protocol::codes::RELAY_REFUSED);
    held.push(agent.open(&r, Channel::Credential).await.unwrap());
    assert!(agent.open(&r, Channel::Credential).await.is_err());
    while let Ok(s) = agent.open(&r, Channel::Recording).await {
        held.push(s);
        assert!(held.len() < 32, "no limit");
    }
    assert_eq!(agent.streams_open(), MAX_AGENT_STREAMS);
    const { assert!(MAX_AGENT_STREAMS < pegboard_server::tunnel::MAX_PER_DEVICE) };
    assert!(rig.s.app.hub.streams_open() <= pegboard_server::tunnel::MAX_PER_DEVICE);
    // The CLI still has room for its own streams.
    let mut st = b.state(Kind::Device).unwrap();
    let api = account::api_for(&b.home(), &b.store, &st).unwrap();
    let (mut c, _) =
        pegboard_remote::client::open_after_sync(&b.home(), &api, &mut st, &r, Channel::Core)
            .await
            .unwrap();
    c.call("session.list", json!({})).await.unwrap();
    // A place comes back when a stream ends.
    let s = held.pop().unwrap();
    s.close().await;
    assert_eq!(agent.streams_open(), MAX_AGENT_STREAMS - 1);
    held.push(agent.open(&r, Channel::Recording).await.unwrap());
}
