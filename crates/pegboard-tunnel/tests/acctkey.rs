//! The account key through the log: epochs, wraps for newcomers, removal.

use pegboard_tunnel::acctkey::{self, AccountKey};
use pegboard_tunnel::log::{build, replay, NewMember, Op, SignedEntry, State};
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
        let wraps = acctkey::wrap_all(&key, &self.st);
        self.add(Op::KeyEpoch {
            epoch: key.epoch(),
            wraps,
        });
        key
    }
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
    let blob = acctkey::seal_settings(&k1, &log.st.account, 1, b"one");
    let got = acctkey::current_key(&log.st, &bid, &b).unwrap().unwrap();
    assert_eq!(got.epoch(), 1);
    assert_eq!(
        &*acctkey::open_settings(&got, &log.st.account, 1, &blob).unwrap(),
        b"one"
    );
    let k2 = log.new_epoch();
    let got = acctkey::current_key(&log.st, &bid, &b).unwrap().unwrap();
    assert_eq!(got.epoch(), 2);
    // The epoch 2 key does not open what epoch 1 sealed, and the other way round.
    assert!(acctkey::open_settings(&got, &log.st.account, 1, &blob).is_err());
    let blob2 = acctkey::seal_settings(&k2, &log.st.account, 2, b"two");
    assert!(acctkey::open_settings(&k1, &log.st.account, 2, &blob2).is_err());
    assert_eq!(
        &*acctkey::open_settings(&got, &log.st.account, 2, &blob2).unwrap(),
        b"two"
    );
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
    let w = acctkey::wrap(&k1, &log.st.account, &cid, &c.public().x25519);
    log.add(Op::KeyWrap { epoch: 1, wrap: w });
    let got = acctkey::current_key(&log.st, &cid, &c).unwrap().unwrap();
    let blob = acctkey::seal_settings(&k1, &log.st.account, 1, b"x");
    assert!(acctkey::open_settings(&got, &log.st.account, 1, &blob).is_ok());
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
    // b's old wrap opens only epoch 1; nothing it holds opens epoch 2's blob.
    let k_old = acctkey::unwrap(&old, &log.st.account, 1, &bid, &b).unwrap();
    let blob = acctkey::seal_settings(&k2, &log.st.account, 1, b"after");
    assert!(acctkey::open_settings(&k_old, &log.st.account, 1, &blob).is_err());
    // Relabelling b's old wrap as epoch 2 does not open either.
    assert!(acctkey::unwrap(&old, &log.st.account, 2, &bid, &b).is_err());
}
