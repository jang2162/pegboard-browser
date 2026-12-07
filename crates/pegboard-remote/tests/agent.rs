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
