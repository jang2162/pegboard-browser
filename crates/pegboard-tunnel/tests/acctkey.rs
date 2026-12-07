//! The account key through the log: epochs, wraps for newcomers, removal.

use pegboard_tunnel::acctkey::{self, AccountKey};
use pegboard_tunnel::log::{build, replay, NewMember, Op, SettingsRef, SignedEntry, State};
use pegboard_tunnel::{Kind, MemberId, MemberKeys};
use time::OffsetDateTime;

fn now() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn id(kind: Kind, k: &MemberKeys) -> MemberId {
    MemberId::of(kind, &k.public().ed25519)
}

struct Log {
    root: MemberKeys,
    entries: Vec<SignedEntry>,
    st: State,
}

impl Log {
    fn new() -> Log {
        let root = MemberKeys::generate();
        let e = build(
            None,
            &root,
            Op::Root {
                member: NewMember::new(Kind::Device, "a", "macos-arm64", root.public()),
            },
            now(),
        );
        let st = replay(&root.public().ed25519, std::slice::from_ref(&e)).unwrap();
        Log {
            root,
            entries: vec![e],
            st,
        }
    }

    fn add(&mut self, op: Op) {
        let e = build(Some(&self.st), &self.root, op, now());
        self.entries.push(e);
        // Always through a full replay, as a member would.
        self.st = replay(&self.root.public().ed25519, &self.entries).unwrap();
    }

    fn new_epoch(&mut self) -> AccountKey {
        let key = AccountKey::generate(self.st.epoch() + 1);
        let wraps = acctkey::wrap_all(&key, &self.st).unwrap();
        self.add(Op::KeyEpoch {
            epoch: key.epoch(),
            wraps,
        });
        key
    }
}

fn seal(k: &AccountKey, st: &State, version: u64, plain: &[u8]) -> (SettingsRef, Vec<u8>) {
    let blob = acctkey::seal_settings(k, &st.account, version, plain).unwrap();
    (acctkey::settings_ref(k.epoch(), version, &blob), blob)
}

fn open(k: &AccountKey, st: &State, r: &SettingsRef, blob: &[u8]) -> Option<Vec<u8>> {
    acctkey::open_settings(k, &st.account, r, blob)
        .ok()
        .map(|p| p.to_vec())
}

#[test]
fn current_key_follows_the_latest_epoch_in_the_log() {
    let mut log = Log::new();
    let aid = id(Kind::Device, &log.root);
    let b = MemberKeys::generate();
    let bid = id(Kind::Device, &b);
    log.add(Op::DeviceAdd {
        member: NewMember::new(Kind::Device, "b", "macos-arm64", b.public()),
    });
    assert!(acctkey::current_key(&log.st, &aid, &log.root)
        .unwrap()
        .is_none());
    let k1 = log.new_epoch();
    let (r1, blob) = seal(&k1, &log.st, 1, b"one");
    let got = acctkey::current_key(&log.st, &bid, &b).unwrap().unwrap();
    assert_eq!(got.epoch(), 1);
    assert_eq!(open(&got, &log.st, &r1, &blob).unwrap(), b"one");
    let k2 = log.new_epoch();
    let got = acctkey::current_key(&log.st, &bid, &b).unwrap().unwrap();
    assert_eq!(got.epoch(), 2);
    // The epoch 2 key does not open what epoch 1 sealed, and the other way round.
    assert!(open(&got, &log.st, &r1, &blob).is_none());
    let (r2, blob2) = seal(&k2, &log.st, 2, b"two");
    assert!(open(&k1, &log.st, &r2, &blob2).is_none());
    assert_eq!(open(&got, &log.st, &r2, &blob2).unwrap(), b"two");
}

#[test]
fn a_newcomer_gets_the_current_key_by_key_wrap() {
    let mut log = Log::new();
    let k1 = log.new_epoch();
    let c = MemberKeys::generate();
    let cid = id(Kind::Relay, &c);
    log.add(Op::RelayAdd {
        member: NewMember::new(Kind::Relay, "r", "macos-arm64", c.public()),
    });
    assert!(acctkey::current_key(&log.st, &cid, &c).unwrap().is_none());
    let w = acctkey::wrap(&k1, &log.st.account, &cid, &c.public()).unwrap();
    log.add(Op::KeyWrap { epoch: 1, wrap: w });
    let got = acctkey::current_key(&log.st, &cid, &c).unwrap().unwrap();
    let (r, blob) = seal(&k1, &log.st, 1, b"x");
    assert!(open(&got, &log.st, &r, &blob).is_some());
}

#[test]
fn removed_member_cannot_open_the_next_epoch() {
    let mut log = Log::new();
    let b = MemberKeys::generate();
    let bid = id(Kind::Device, &b);
    log.add(Op::DeviceAdd {
        member: NewMember::new(Kind::Device, "b", "macos-arm64", b.public()),
    });
    log.new_epoch();
    let old = log.st.wrap_for(&bid).cloned().unwrap();
    log.add(Op::Remove {
        id: bid.clone(),
        reason: "lost".into(),
    });
    let k2 = log.new_epoch();
    assert!(log.st.wrap_for(&bid).is_none());
    assert!(acctkey::current_key(&log.st, &bid, &b).unwrap().is_none());
    assert!(acctkey::key_for(&log.st, 2, &bid, &b).unwrap().is_none());
    // b's old wrap opens only epoch 1; nothing it holds opens epoch 2's blob.
    let k_old = acctkey::unwrap(&old, &log.st.account, 1, &bid, &b).unwrap();
    let (r, blob) = seal(&k2, &log.st, 1, b"after");
    assert!(open(&k_old, &log.st, &r, &blob).is_none());
    // Relabelling b's old wrap as epoch 2 does not open either.
    assert!(acctkey::unwrap(&old, &log.st.account, 2, &bid, &b).is_err());
}

/// Review of task 3, I1: between a new epoch and the re-sealed settings, an existing member
/// still reads the old blob with the old epoch's key from the log; a member that joined in
/// between has no key for it (task 4 then applies the strictest defaults).
#[test]
fn old_epoch_settings_stay_readable_for_members_that_held_that_epoch() {
    let mut log = Log::new();
    let aid = id(Kind::Device, &log.root);
    let b = MemberKeys::generate();
    let bid = id(Kind::Device, &b);
    log.add(Op::DeviceAdd {
        member: NewMember::new(Kind::Device, "b", "macos-arm64", b.public()),
    });
    let k1 = log.new_epoch();
    let (r1, blob1) = seal(&k1, &log.st, 1, b"{\"v\":1}");
    log.add(Op::SettingsSet { settings: r1 });
    log.add(Op::Remove {
        id: bid,
        reason: "lost".into(),
    });
    log.new_epoch();
    // A relay joins and gets epoch 2 before the settings are sealed again.
    let c = MemberKeys::generate();
    let cid = id(Kind::Relay, &c);
    log.add(Op::RelayAdd {
        member: NewMember::new(Kind::Relay, "r", "macos-arm64", c.public()),
    });
    let k2 = acctkey::current_key(&log.st, &aid, &log.root)
        .unwrap()
        .unwrap();
    let w = acctkey::wrap(&k2, &log.st.account, &cid, &c.public()).unwrap();
    log.add(Op::KeyWrap { epoch: 2, wrap: w });
    let logged = *log.st.settings().unwrap();
    assert_eq!(logged.epoch, 1);
    // The root reads it with its epoch 1 key.
    let k = acctkey::key_for(&log.st, logged.epoch, &aid, &log.root)
        .unwrap()
        .unwrap();
    assert_eq!(open(&k, &log.st, &logged, &blob1).unwrap(), b"{\"v\":1}");
    // The relay has no epoch 1 key.
    assert!(acctkey::key_for(&log.st, 1, &cid, &c).unwrap().is_none());
}
