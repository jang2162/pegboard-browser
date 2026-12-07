//! Settings sync end to end (phase 5 task 4): a device seals and logs them, the other
//! members open and write them, the server keeps bytes it cannot read or swap.

mod common;

use common::{pair, Member, Rig, Ui};
use pegboard_core::sync::{SyncCaps, SyncedFile, SyncedSettings};
use pegboard_protocol::ActionClass;
use pegboard_remote::account;
use pegboard_remote::settings::{self, synced_file, Pulled};
use pegboard_remote::RemoteError;
use pegboard_tunnel::Kind;
use std::time::Duration;

const SECRET_DOMAIN: &str = "bank-only-in-settings.example";

fn sample(relay: &str) -> SyncedSettings {
    let mut s = SyncedSettings::new(0);
    s.policy.deny = vec![ActionClass::Eval];
    s.policy.forbid_clipboard = true;
    s.recording.max_age_days = Some(7);
    s.recording.screen_off_domains = vec![SECRET_DOMAIN.into()];
    s.relays.insert(
        relay.to_owned(),
        SyncCaps {
            profiles: None,
            deny: vec![ActionClass::Download],
            max_sessions: Some(1),
        },
    );
    s
}

async fn publish(
    m: &Member,
    s: SyncedSettings,
    based_on: Option<u64>,
) -> Result<SyncedSettings, RemoteError> {
    let mut st = m.state(Kind::Device).unwrap();
    let api = account::api_for(&m.home(), &m.store, &st).unwrap();
    settings::publish(&m.home(), &api, &mut st, s, based_on).await
}

async fn pull(m: &Member) -> Pulled {
    let mut st = m.state(Kind::Device).unwrap();
    let api = account::api_for(&m.home(), &m.store, &st).unwrap();
    settings::pull(&m.home(), &api, &mut st).await.unwrap()
}

fn file(m: &Member, kind: Kind) -> Option<SyncedFile> {
    serde_json::from_slice(&std::fs::read(synced_file(&m.home(), kind)).ok()?).ok()
}

fn known_version(f: Option<SyncedFile>) -> Option<u64> {
    match f {
        Some(SyncedFile::Known { settings, .. }) => Some(settings.version),
        _ => None,
    }
}

async fn wait_for<F: Fn() -> bool>(what: &str, f: F) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn settings_from_one_device_apply_on_the_other_and_the_relay() {
    let rig = Rig::new().await;
    let relay = rig.relay_id.to_string();
    // A device added before there is any account key.
    let b = rig.device("phone", false).await;
    let s = publish(&rig.a, sample(&relay), None).await.unwrap();
    assert_eq!(s.version, 1);
    // Written on the publishing device too.
    assert_eq!(known_version(file(&rig.a, Kind::Device)), Some(1));
    // The other device opens them.
    match pull(&b).await {
        Pulled::Known(got) => assert_eq!(got, s),
        x => panic!("{x:?}"),
    }
    let mode = std::fs::metadata(synced_file(&b.home(), Kind::Device))
        .unwrap()
        .permissions();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777,
        0o600
    );
    // The relay takes them in on its next log sync and narrows its caps with them.
    let rhome = rig.relay.home();
    wait_for("the relay's synced file", || {
        known_version(
            serde_json::from_slice(
                &std::fs::read(synced_file(&rhome, Kind::Relay)).unwrap_or_default(),
            )
            .ok(),
        ) == Some(1)
    })
    .await;
    let caps = pegboard_remote::relay::caps::effective(
        &pegboard_remote::relay::caps::Caps::default(),
        &rhome,
        &relay,
    );
    assert_eq!(caps.max_sessions, 1);
    assert!(caps.deny.contains(&ActionClass::Download));
    // The machine's daemon reads them as tightening rules.
    let paths = pegboard_core::paths::paths_in(&b.home());
    let rules = pegboard_core::sync::synced_rules(&pegboard_core::sync::Synced::load(&paths));
    assert!(rules.forbid_clipboard);
    assert_eq!(rules.deny, vec![ActionClass::Eval]);

    // A device that joins once a key exists gets it from its approver and reads them.
    let c = Member::new();
    let (joined, approved) = pair(
        &rig.s,
        &rig.a,
        &c,
        Kind::Device,
        "tablet",
        &mut Ui::new(true),
    )
    .await;
    joined.unwrap();
    approved.unwrap();
    match pull(&c).await {
        Pulled::Known(got) => assert_eq!(got.version, 1),
        x => panic!("{x:?}"),
    }
    // A second version from the other device reaches the first.
    let mut s2 = s.clone();
    s2.policy.require_allow_domain = true;
    let s2 = publish(&b, s2, Some(1)).await.unwrap();
    assert_eq!(s2.version, 2);
    match pull(&rig.a).await {
        Pulled::Known(got) => assert!(got.policy.require_allow_domain),
        x => panic!("{x:?}"),
    }
}

#[tokio::test]
async fn a_member_without_the_key_writes_unreadable() {
    let rig = Rig::new().await;
    let b = rig.device("phone", false).await;
    publish(&rig.a, sample(rig.relay_id.as_str()), None)
        .await
        .unwrap();
    // A member the log never gave a key to (as a newcomer is until its `key.wrap`).
    let mut st = b.state(Kind::Device).unwrap();
    let api = account::api_for(&b.home(), &b.store, &st).unwrap();
    let (v, _) = account::sync_log(&b.home(), &api, &mut st).await.unwrap();
    let stranger = &pegboard_tunnel::MemberId::of(
        Kind::Device,
        &pegboard_tunnel::MemberKeys::generate().public().ed25519,
    );
    let dir = tempfile::tempdir().unwrap();
    let got = settings::apply(dir.path(), &api, &v, stranger)
        .await
        .unwrap();
    assert!(matches!(got, Pulled::NoKey { version: 1 }), "{got:?}");
    assert!(matches!(
        serde_json::from_slice::<SyncedFile>(
            &std::fs::read(dir.path().join("synced.json")).unwrap()
        )
        .unwrap(),
        SyncedFile::Unreadable {
            version: 1,
            last: None
        }
    ));
    assert_eq!(
        pegboard_core::sync::Synced::load(&pegboard_core::paths::paths_in(dir.path())),
        pegboard_core::sync::Synced::Unreadable { last: None }
    );
    // Security review C1: settings it read before keep tightening while it has no key for
    // the newer ones (another account's member could cause that on purpose).
    let dir = tempfile::tempdir().unwrap();
    let mut before = SyncedSettings::new(0);
    before.policy.deny = vec![pegboard_protocol::ActionClass::Eval];
    std::fs::write(
        dir.path().join("synced.json"),
        serde_json::to_vec(&SyncedFile::Known {
            settings: before.clone(),
            hash: None,
            behind: None,
        })
        .unwrap(),
    )
    .unwrap();
    let got = settings::apply(dir.path(), &api, &v, stranger)
        .await
        .unwrap();
    assert!(matches!(got, Pulled::NoKey { version: 1 }), "{got:?}");
    let synced = pegboard_core::sync::Synced::load(&pegboard_core::paths::paths_in(dir.path()));
    assert_eq!(
        synced,
        pegboard_core::sync::Synced::Unreadable { last: Some(before) }
    );
    assert_eq!(
        pegboard_core::sync::synced_rules(&synced).deny,
        vec![pegboard_protocol::ActionClass::Eval]
    );
}

#[tokio::test]
async fn server_cannot_read_change_or_roll_back_settings() {
    let rig = Rig::new().await;
    let b = rig.device("phone", false).await;
    let relay = rig.relay_id.to_string();
    publish(&rig.a, sample(&relay), None).await.unwrap();
    assert_eq!(
        known_version(Some(match pull(&b).await {
            Pulled::Known(s) => SyncedFile::Known {
                settings: s,
                hash: None,
                behind: None,
            },
            x => panic!("{x:?}"),
        })),
        Some(1)
    );
    let v1_blob = rig
        .s
        .app
        .store
        .lock()
        .unwrap()
        .blob_get(1, "settings")
        .unwrap()
        .unwrap()
        .1;
    // The server never has the plaintext.
    assert!(!String::from_utf8_lossy(&v1_blob).contains(SECRET_DOMAIN));
    assert!(!rig.s.dump().contains(SECRET_DOMAIN));
    let mut s2 = sample(&relay);
    s2.policy.require_allow_domain = true;
    publish(&rig.a, s2, Some(1)).await.unwrap();
    let v2_blob = rig
        .s
        .app
        .store
        .lock()
        .unwrap()
        .blob_get(1, "settings")
        .unwrap()
        .unwrap()
        .1;

    // A changed blob, the older blob, another account's blob: none is taken; b keeps v1.
    let mut flipped = v2_blob.clone();
    let last = flipped.len() - 1;
    flipped[last] ^= 1;
    let other = Member::new();
    let other_blob = {
        let s = &rig.s;
        let code = s.add_account("other");
        let (_d, ca) = common::ca_file(s);
        account::login_bootstrap(&other.home(), &other.store, &s.url, Some(&ca), &code, "x")
            .await
            .unwrap();
        publish(&other, sample("r"), None).await.unwrap();
        rig.s
            .app
            .store
            .lock()
            .unwrap()
            .blob_get(2, "settings")
            .unwrap()
            .unwrap()
            .1
    };
    for bad in [flipped, v1_blob, other_blob] {
        *rig.s.app.hostile.blob_override.lock().unwrap() = Some(bad);
        match pull(&b).await {
            Pulled::Kept { version: 2, .. } => {}
            x => panic!("{x:?}"),
        }
        assert_eq!(known_version(file(&b, Kind::Device)), Some(1));
    }
    // A member that never read any: unreadable (no new session), not "no settings".
    std::fs::remove_file(synced_file(&b.home(), Kind::Device)).unwrap();
    *rig.s.app.hostile.blob_override.lock().unwrap() = Some(b"not a blob".to_vec());
    assert!(matches!(pull(&b).await, Pulled::Kept { version: 2, .. }));
    assert!(matches!(
        file(&b, Kind::Device),
        Some(SyncedFile::Unreadable { version: 2, .. })
    ));
    // Review I4: a file saying "no settings" while the log names some is no reading either.
    let none = serde_json::to_vec(&SyncedFile::None).unwrap();
    std::fs::write(synced_file(&b.home(), Kind::Device), &none).unwrap();
    assert!(matches!(pull(&b).await, Pulled::Kept { version: 2, .. }));
    assert!(matches!(
        file(&b, Kind::Device),
        Some(SyncedFile::Unreadable { version: 2, .. })
    ));
    *rig.s.app.hostile.blob_override.lock().unwrap() = None;
    // Review I4: a server that fails the GET on a first reading: unreadable, not "none".
    std::fs::remove_file(synced_file(&b.home(), Kind::Device)).unwrap();
    *rig.s.app.hostile.blob_fail.lock().unwrap() = true;
    assert!(matches!(pull(&b).await, Pulled::Kept { version: 2, .. }));
    assert!(matches!(
        file(&b, Kind::Device),
        Some(SyncedFile::Unreadable { version: 2, .. })
    ));
    *rig.s.app.hostile.blob_fail.lock().unwrap() = false;
    match pull(&b).await {
        Pulled::Known(s) => assert_eq!(s.version, 2),
        x => panic!("{x:?}"),
    }
}

#[tokio::test]
async fn remove_rotates_the_epoch_and_reseals() {
    let rig = Rig::new().await;
    let b = rig.device("phone", false).await;
    publish(&rig.a, sample(rig.relay_id.as_str()), None)
        .await
        .unwrap();
    let removed_keys = {
        let st = b.state(Kind::Device).unwrap();
        let api = account::api_for(&b.home(), &b.store, &st).unwrap();
        (st.me.clone(), api)
    };
    account::remove(&rig.a.home(), &rig.a.store, "phone", Kind::Device, "lost")
        .await
        .unwrap();
    let mut st = rig.a.state(Kind::Device).unwrap();
    let api = account::api_for(&rig.a.home(), &rig.a.store, &st).unwrap();
    let (v, _) = account::sync_log(&rig.a.home(), &api, &mut st)
        .await
        .unwrap();
    assert_eq!(v.epoch(), 2);
    assert!(!v.epoch_stale());
    let r = v.settings().unwrap();
    assert_eq!((r.epoch, r.version), (2, 2));
    // The removed device was never given epoch 2.
    let (bid, bapi) = removed_keys;
    assert!(pegboard_tunnel::acctkey::key_for(&v, 2, &bid, bapi.keys())
        .unwrap()
        .is_none());
    // The relay still reads them.
    let rhome = rig.relay.home();
    wait_for("the relay's resealed settings", || {
        known_version(
            serde_json::from_slice(
                &std::fs::read(synced_file(&rhome, Kind::Relay)).unwrap_or_default(),
            )
            .ok(),
        ) == Some(2)
    })
    .await;
}

#[tokio::test]
async fn concurrent_edits_get_409_and_rebase() {
    let rig = Rig::new().await;
    let b = rig.device("phone", false).await;
    let relay = rig.relay_id.to_string();
    publish(&rig.a, sample(&relay), None).await.unwrap();
    pull(&b).await;
    // Both start from version 1; b gets in first.
    publish(&b, sample(&relay), Some(1)).await.unwrap();
    match publish(&rig.a, sample(&relay), Some(1)).await {
        Err(RemoteError::Server { status: 409, .. }) => {}
        x => panic!("{x:?}"),
    }
    // Starting from what is there now works.
    let s = publish(&rig.a, sample(&relay), Some(2)).await.unwrap();
    assert_eq!(s.version, 3);
    // An editor that thinks there are none is refused too.
    assert!(matches!(
        publish(&b, sample(&relay), None).await,
        Err(RemoteError::Server { status: 409, .. })
    ));
}

#[tokio::test]
async fn settings_never_log_their_content() {
    let rig = Rig::new().await;
    publish(&rig.a, sample(rig.relay_id.as_str()), None)
        .await
        .unwrap();
    let rhome = rig.relay.home();
    wait_for("the relay's synced file", || {
        synced_file(&rhome, Kind::Relay).exists()
    })
    .await;
    assert!(!rig.audit().contains(SECRET_DOMAIN));
    assert!(!rig.s.logs().contains(SECRET_DOMAIN));
    assert!(!rig.s.dump().contains(SECRET_DOMAIN));
}

/// Review I-1, m-4, m-5: a file that does not parse is not overwritten with "unreadable"
/// (the daemon keeps what it knew from it); settings kept while a newer version cannot be
/// had say so; a log showing an older version never takes a member back.
#[tokio::test]
async fn kept_settings_say_they_are_behind_and_never_go_back() {
    let rig = Rig::new().await;
    let b = rig.device("phone", false).await;
    let relay = rig.relay_id.to_string();
    publish(&rig.a, sample(&relay), None).await.unwrap();
    assert!(matches!(pull(&b).await, Pulled::Known(_)));
    let mut s2 = sample(&relay);
    s2.policy.require_allow_domain = true;
    publish(&rig.a, s2, Some(1)).await.unwrap();
    // The server withholds v2: b keeps v1 and the file says v2 is not read yet.
    *rig.s.app.hostile.blob_fail.lock().unwrap() = true;
    assert!(matches!(pull(&b).await, Pulled::Kept { version: 2, .. }));
    match file(&b, Kind::Device) {
        Some(SyncedFile::Known {
            settings,
            behind: Some(behind),
            ..
        }) => assert_eq!((settings.version, behind.version), (1, 2)),
        x => panic!("{x:?}"),
    }
    // A broken file is left as it is while nothing can be read.
    let path = synced_file(&b.home(), Kind::Device);
    std::fs::write(&path, b"{").unwrap();
    assert!(matches!(pull(&b).await, Pulled::Kept { version: 2, .. }));
    assert_eq!(std::fs::read(&path).unwrap(), b"{");
    *rig.s.app.hostile.blob_fail.lock().unwrap() = false;
    assert!(matches!(pull(&b).await, Pulled::Known(s) if s.version == 2));
    // A file ahead of the log (its tail hidden): not taken back.
    let mut ahead = sample(&relay);
    ahead.version = 9;
    std::fs::write(
        &path,
        serde_json::to_vec(&SyncedFile::Known {
            settings: ahead,
            hash: None,
            behind: None,
        })
        .unwrap(),
    )
    .unwrap();
    assert!(matches!(pull(&b).await, Pulled::Kept { version: 2, .. }));
    assert_eq!(known_version(file(&b, Kind::Device)), Some(9));
}
