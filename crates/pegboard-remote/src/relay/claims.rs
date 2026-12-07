//! Heads a relay was shown but cannot get from the server, and the entries devices bring for
//! them (design 11, "tail hiding"; review I1, N1–N3).
//!
//! The relay's canonical log is only ever what the server gives and the relay verifies. A
//! device that shows a newer head makes a *claim*; the entries it brings (inside the
//! end-to-end channel) are verified from the canonical state and kept beside it, never
//! adopted: they can only take access away (a device's levels are those of the canonical log
//! *and* of every brought chain), never add a member or a level. A claim ends when the
//! canonical log holds its head (same hash), or when its claimant no longer has `use` in the
//! canonical log. While a claim waits for its entries, or its chain disagrees with the
//! canonical log or another chain, the relay serves nothing (fail closed) but stays
//! connected.

use pegboard_tunnel::log::{Entry, Head, Level, SignedEntry, State};
use pegboard_tunnel::{AccountId, MemberId};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Entries one claim may bring in all.
pub const MAX_CHAIN: usize = 10_000;
/// Entries one `relay.log` call may bring.
pub const MAX_CALL: usize = 1000;
/// Claims kept at once (one per claimant).
pub const MAX_CLAIMS: usize = 64;
pub const FILE: &str = "relay-claims.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Waiting for its entries: fail closed.
    Pending,
    /// Its chain reaches its head and agrees with everything known: access it takes away
    /// applies, the relay serves.
    Complete,
    /// Its chain disagrees with the canonical log or another chain: fail closed until the
    /// claimant loses `use`.
    Disputed,
}

/// A claim. What is saved is the claim itself (who, which head, its status), not its chain:
/// after a restart a device brings the entries again (until then the relay fails closed).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Claim {
    pub claimant: MemberId,
    pub head: Head,
    /// The canonical sequence number the chain continues.
    pub base: u64,
    pub status: Status,
    /// Entries `base + 1 ..`, verified from the canonical state at `base`.
    #[serde(skip)]
    pub chain: Vec<SignedEntry>,
    /// Their hashes.
    #[serde(skip)]
    hashes: Vec<[u8; 32]>,
    /// The canonical state with the chain applied.
    #[serde(skip)]
    pub overlay: Option<State>,
    /// Bumped on every change (to notice a concurrent one).
    #[serde(skip)]
    pub rev: u64,
}

impl Claim {
    fn new(claimant: &MemberId, head: Head, base: u64) -> Claim {
        Claim {
            claimant: claimant.clone(),
            head,
            base,
            status: Status::Pending,
            chain: Vec::new(),
            hashes: Vec::new(),
            overlay: None,
            rev: 0,
        }
    }

    fn hash_at(&self, seq: u64) -> Option<[u8; 32]> {
        if seq <= self.base {
            return None;
        }
        self.hashes.get((seq - self.base - 1) as usize).copied()
    }

    pub fn top(&self) -> u64 {
        self.base + self.chain.len() as u64
    }

    fn clear(&mut self) {
        self.chain.clear();
        self.hashes.clear();
        self.overlay = None;
    }

    /// Verifies `entries` from the canonical state and adds those the chain lacks; settles
    /// the status once the chain reaches the claimed height.
    pub fn extend(&mut self, canon: &Canon, entries: &[SignedEntry]) -> Result<Events, String> {
        if entries.len() > MAX_CALL {
            return Err("too many entries".into());
        }
        rebase(self, canon)?;
        let mut st = match self.overlay.take() {
            Some(s) => s,
            None => overlay_of(canon, &self.chain)?,
        };
        for e in entries {
            let seq = Entry::parse(&e.entry).map_err(|e| e.to_string())?.seq;
            if seq <= canon.state.head.seq {
                if canon.hash_at(seq) != Some(e.hash()) {
                    return Err("an entry forks from the relay's log".into());
                }
                continue;
            }
            if seq <= self.top() {
                if self.hash_at(seq) != Some(e.hash()) {
                    return Err("an entry forks from the entries brought before".into());
                }
                continue;
            }
            if self.chain.len() >= MAX_CHAIN {
                return Err("too many entries".into());
            }
            st.apply(e).map_err(|e| e.to_string())?;
            self.chain.push(e.clone());
            self.hashes.push(e.hash());
        }
        self.overlay = Some(st);
        let mut ev = Events::new();
        if self.status == Status::Pending && self.top() >= self.head.seq {
            if self.hash_at(self.head.seq) == Some(self.head.hash) {
                self.status = Status::Complete;
                ev.push((
                    "log.brought",
                    serde_json::json!({ "device": self.claimant, "seq": self.head.seq }),
                ));
            } else {
                self.status = Status::Disputed;
                ev.push((
                    "claim.disputed",
                    serde_json::json!({ "device": self.claimant, "seq": self.head.seq }),
                ));
            }
        }
        self.rev += 1;
        Ok(ev)
    }
}

/// The canonical log as the relay verified it.
#[derive(Clone)]
pub struct Canon<'a> {
    pub state: &'a State,
    pub entries: &'a [SignedEntry],
}

impl Canon<'_> {
    fn hash_at(&self, seq: u64) -> Option<[u8; 32]> {
        self.entries.get(seq as usize).map(|e| e.hash())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Claims {
    /// The relay and account these claims are of (a file of another enrolment is not read).
    #[serde(default)]
    pub owner: Option<(MemberId, AccountId)>,
    pub list: Vec<Claim>,
    /// A claim could not be kept (the list was full): fail closed until no claim is left.
    #[serde(default)]
    pub overflow: bool,
}

/// What a check found, for the audit.
pub type Events = Vec<(&'static str, serde_json::Value)>;

impl Claims {
    /// The saved claims of this relay in this account (none of another). Their chains are not
    /// saved: a complete claim waits again for its entries.
    pub fn load(home: &Path, relay: &MemberId, account: &AccountId) -> Claims {
        let owner = Some((relay.clone(), account.clone()));
        let mut c: Claims = std::fs::read(home.join(FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .filter(|c: &Claims| c.owner == owner)
            .unwrap_or_default();
        c.owner = owner;
        for x in &mut c.list {
            if x.status == Status::Complete {
                x.status = Status::Pending;
            }
        }
        c
    }

    pub fn save(&self, home: &Path) {
        let p = home.join(FILE);
        if self.list.is_empty() && !self.overflow {
            let _ = std::fs::remove_file(p);
            return;
        }
        let _ = crate::state::write_private(
            &p,
            serde_json::to_vec(self)
                .expect("claims serialise")
                .as_slice(),
        );
    }

    /// Whether the relay must serve nothing.
    pub fn stale(&self) -> bool {
        self.overflow || self.list.iter().any(|c| c.status != Status::Complete)
    }

    /// What is saved (who claims what, and the statuses): written only when it changes.
    pub fn saved_part(&self) -> (Vec<(MemberId, Head, Status)>, bool) {
        (
            self.list
                .iter()
                .map(|c| (c.claimant.clone(), c.head, c.status))
                .collect(),
            self.overflow,
        )
    }

    pub fn of(&self, who: &MemberId) -> Option<&Claim> {
        self.list.iter().find(|c| &c.claimant == who)
    }

    /// Whether `head` is a head the relay knows: `Some(true)` in the canonical log or in a
    /// complete claim's chain, `Some(false)` a fork of the canonical log. `None`: anything
    /// else beyond the canonical log, even where a brought chain says otherwise (that chain
    /// proves nothing: the device makes a claim, and disagreeing chains dispute each other).
    pub fn knows(&self, canon: &Canon, head: &Head) -> Option<bool> {
        if head.seq <= canon.state.head.seq {
            return Some(canon.hash_at(head.seq) == Some(head.hash));
        }
        self.list
            .iter()
            .filter(|c| c.status == Status::Complete)
            .any(|c| c.hash_at(head.seq) == Some(head.hash))
            .then_some(true)
    }

    /// A device that may use the relay shows `head`, beyond everything known. Its claim is
    /// kept at its highest: a lower or equal one changes nothing (a different hash at the same
    /// height disputes it).
    pub fn claim(&mut self, canon: &Canon, who: &MemberId, head: Head) -> Events {
        let mut ev = Events::new();
        if let Some(c) = self.list.iter_mut().find(|c| &c.claimant == who) {
            if head.seq < c.head.seq {
                return ev;
            }
            if head.seq == c.head.seq {
                if head.hash != c.head.hash && c.status != Status::Disputed {
                    c.status = Status::Disputed;
                    ev.push((
                        "claim.disputed",
                        serde_json::json!({ "device": who, "seq": head.seq }),
                    ));
                }
                return ev;
            }
            // Higher: a new claim from the canonical head.
            *c = Claim::new(who, head, canon.state.head.seq);
        } else {
            if self.list.len() >= MAX_CLAIMS {
                // Not kept, but not forgotten either: fail closed.
                self.overflow = true;
                ev.push(("claim.full", serde_json::json!({ "device": who })));
                return ev;
            }
            self.list.push(Claim::new(who, head, canon.state.head.seq));
        }
        ev.push((
            "relay.stale",
            serde_json::json!({ "device": who, "theirs": head.seq }),
        ));
        ev
    }

    /// Verifies entries `who` brought for its claim and keeps them (never in the canonical
    /// log). Entries the canonical log or the chain already has must be the same.
    pub fn bring(
        &mut self,
        canon: &Canon,
        who: &MemberId,
        entries: &[SignedEntry],
    ) -> Result<Events, String> {
        let mut c = self.of(who).ok_or("no claim")?.clone();
        let mut ev = c.extend(canon, entries)?;
        self.put(c, &mut ev);
        Ok(ev)
    }

    /// Puts back a claim changed (by [`Claim::extend`]) on a copy, and checks it against the
    /// others.
    pub fn put(&mut self, c: Claim, ev: &mut Events) {
        if let Some(x) = self.list.iter_mut().find(|x| x.claimant == c.claimant) {
            *x = c;
        }
        self.cross_check(ev);
    }

    /// Two chains that disagree at a height: both disputed. A waiting claim whose head
    /// another complete chain holds (same hash) is answered by it.
    fn cross_check(&mut self, ev: &mut Events) {
        let done: Vec<usize> = (0..self.list.len())
            .filter(|&i| {
                let c = &self.list[i];
                c.status == Status::Pending
                    && self.list.iter().any(|o| {
                        o.status == Status::Complete && o.hash_at(c.head.seq) == Some(c.head.hash)
                    })
            })
            .collect();
        for i in done.into_iter().rev() {
            let c = self.list.remove(i);
            ev.push(("log.brought", serde_json::json!({ "device": c.claimant, "seq": c.head.seq, "by": "another device" })));
        }
        let n = self.list.len();
        let mut bad = vec![false; n];
        for a in 0..n {
            for b in a + 1..n {
                let (x, y) = (&self.list[a], &self.list[b]);
                let lo = x.base.max(y.base) + 1;
                let hi = x.top().min(y.top());
                if (lo..=hi).any(|s| x.hash_at(s) != y.hash_at(s)) {
                    bad[a] = true;
                    bad[b] = true;
                }
            }
        }
        for (c, bad) in self.list.iter_mut().zip(bad) {
            if bad && c.status != Status::Disputed {
                c.status = Status::Disputed;
                ev.push((
                    "claim.disputed",
                    serde_json::json!({ "device": c.claimant, "seq": c.head.seq }),
                ));
            }
        }
    }

    /// After the canonical log changed (or at start): claims it now holds, or whose claimant
    /// lost `use` there, end; chains are trimmed to what it lacks and checked against it.
    pub fn reconcile(&mut self, canon: &Canon, relay: &MemberId) -> Events {
        let mut ev = Events::new();
        let mut keep = Vec::new();
        for mut c in std::mem::take(&mut self.list) {
            if !canon.state.levels(relay, &c.claimant).contains(&Level::Use) {
                ev.push((
                    "relay.fresh",
                    serde_json::json!({ "device": c.claimant, "why": "claimant has no use" }),
                ));
                continue;
            }
            if c.head.seq <= canon.state.head.seq {
                if canon.hash_at(c.head.seq) == Some(c.head.hash) {
                    ev.push((
                        "relay.fresh",
                        serde_json::json!({ "device": c.claimant, "seq": c.head.seq }),
                    ));
                    continue;
                }
                if c.status != Status::Disputed {
                    c.status = Status::Disputed;
                    ev.push((
                        "claim.disputed",
                        serde_json::json!({ "device": c.claimant, "seq": c.head.seq }),
                    ));
                }
            }
            if let Err(why) = rebase(&mut c, canon) {
                if c.status != Status::Disputed {
                    c.status = Status::Disputed;
                    ev.push((
                        "claim.disputed",
                        serde_json::json!({ "device": c.claimant, "why": why }),
                    ));
                }
            }
            if c.overlay.is_none() && !c.chain.is_empty() {
                match overlay_of(canon, &c.chain) {
                    Ok(s) => c.overlay = Some(s),
                    Err(why) => {
                        c.status = Status::Disputed;
                        c.clear();
                        ev.push((
                            "claim.disputed",
                            serde_json::json!({ "device": c.claimant, "why": why }),
                        ));
                    }
                }
            }
            c.rev += 1;
            keep.push(c);
        }
        self.list = keep;
        if self.list.is_empty() && self.overflow {
            self.overflow = false;
            ev.push(("relay.fresh", serde_json::json!({ "why": "no claim left" })));
        }
        self.cross_check(&mut ev);
        ev
    }

    /// `device`'s levels on `relay`: the canonical log's, less what any brought chain took
    /// away.
    pub fn levels(&self, canon: &State, relay: &MemberId, device: &MemberId) -> Vec<Level> {
        let mut lv = canon.levels(relay, device);
        for o in self.list.iter().filter_map(|c| c.overlay.as_ref()) {
            let theirs = o.levels(relay, device);
            lv.retain(|l| theirs.contains(l));
        }
        lv
    }
}

/// Drops the chain's entries the canonical log now has (they must be the same), so that the
/// chain continues the canonical head.
fn rebase(c: &mut Claim, canon: &Canon) -> Result<(), String> {
    let top = canon.state.head.seq;
    if c.base == top {
        return Ok(());
    }
    if c.base > top {
        // The canonical log went back: never (sync refuses a rollback). Start again.
        c.clear();
        c.base = top;
        return Ok(());
    }
    let have = (top - c.base) as usize;
    for (i, e) in c.chain.iter().take(have).enumerate() {
        if canon.hash_at(c.base + 1 + i as u64) != Some(e.hash()) {
            return Err("the brought entries fork from the server's log".into());
        }
    }
    let n = have.min(c.chain.len());
    c.chain.drain(..n);
    c.hashes.drain(..n);
    c.base = top;
    c.overlay = None;
    Ok(())
}

fn overlay_of(canon: &Canon, chain: &[SignedEntry]) -> Result<State, String> {
    let mut st = canon.state.clone();
    for e in chain {
        st.apply(e).map_err(|e| e.to_string())?;
    }
    Ok(st)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pegboard_tunnel::log::{build, replay, NewMember, Op};
    use pegboard_tunnel::{Kind, MemberKeys};

    fn now() -> time::OffsetDateTime {
        time::OffsetDateTime::now_utc()
    }

    fn nm(kind: Kind, name: &str, k: &MemberKeys) -> NewMember {
        NewMember::new(kind, name, "macos-arm64", k.public())
    }

    fn id(kind: Kind, k: &MemberKeys) -> MemberId {
        MemberId::of(kind, &k.public().ed25519)
    }

    /// A (root) and D with `use` on R.
    struct Fx {
        a: MemberKeys,
        d: MemberKeys,
        r: MemberId,
        st: State,
        log: Vec<SignedEntry>,
    }

    impl Fx {
        fn new() -> Fx {
            let a = MemberKeys::generate();
            let d = MemberKeys::generate();
            let rk = MemberKeys::generate();
            let root = build(
                None,
                &a,
                Op::Root {
                    member: nm(Kind::Device, "a", &a),
                },
                now(),
            );
            let st = replay(&a.public().ed25519, std::slice::from_ref(&root)).unwrap();
            let mut f = Fx {
                r: id(Kind::Relay, &rk),
                a,
                d,
                st,
                log: vec![root],
            };
            let (dm, rm) = (nm(Kind::Device, "d", &f.d), nm(Kind::Relay, "r", &rk));
            f.push_a(Op::DeviceAdd { member: dm });
            f.push_a(Op::RelayAdd { member: rm });
            for dev in [f.aid(), f.did()] {
                f.push_a(Op::Grant {
                    relay: f.r.clone(),
                    device: dev,
                    levels: vec![Level::Use],
                });
            }
            f
        }
        fn aid(&self) -> MemberId {
            id(Kind::Device, &self.a)
        }
        fn did(&self) -> MemberId {
            id(Kind::Device, &self.d)
        }
        /// An entry by `k` after the canonical log (not added to it).
        fn next(&self, k: &MemberKeys, op: Op) -> SignedEntry {
            build(Some(&self.st), k, op, now())
        }
        fn push_a(&mut self, op: Op) -> SignedEntry {
            let e = build(Some(&self.st), &self.a, op, now());
            self.st.apply(&e).unwrap();
            self.log.push(e.clone());
            e
        }
        fn canon(&self) -> Canon<'_> {
            Canon {
                state: &self.st,
                entries: &self.log,
            }
        }
        fn head_of(e: &SignedEntry) -> Head {
            Head {
                seq: Entry::parse(&e.entry).unwrap().seq,
                hash: e.hash(),
            }
        }
    }

    /// N1: D brings an entry it signed itself; it is never adopted, and when the server's log
    /// holds another entry at that height the claim is disputed (fail closed) until D loses
    /// `use`, without the relay's canonical log changing.
    #[test]
    fn a_self_signed_entry_is_kept_aside_and_disputed_by_the_server_log() {
        let mut f = Fx::new();
        let (did, r) = (f.did(), f.r.clone());
        let fake = f.next(
            &f.d,
            Op::Rename {
                id: did.clone(),
                name: "dd".into(),
            },
        );
        let mut c = Claims::default();
        c.claim(&f.canon(), &did, Fx::head_of(&fake));
        assert!(c.stale());
        c.bring(&f.canon(), &did, std::slice::from_ref(&fake))
            .unwrap();
        assert!(!c.stale());
        assert_eq!(c.knows(&f.canon(), &Fx::head_of(&fake)), Some(true));
        // The server's log goes on with another entry at that height.
        let real = f.push_a(Op::Rename {
            id: f.aid(),
            name: "aa".into(),
        });
        assert_ne!(real.hash(), fake.hash());
        c.reconcile(&f.canon(), &r);
        assert!(c.stale(), "{:?}", c.list);
        // The server's own head stays known; D's is not.
        assert_eq!(c.knows(&f.canon(), &Fx::head_of(&real)), Some(true));
        // D loses use: the claim ends.
        f.push_a(Op::Ungrant {
            relay: r.clone(),
            device: did,
            levels: vec![Level::Use],
        });
        c.reconcile(&f.canon(), &r);
        assert!(!c.stale());
        assert!(c.list.is_empty());
    }

    /// Brought entries only take access away: a removal applies, an added device or a new
    /// grant does not.
    #[test]
    fn brought_entries_only_take_access_away() {
        let f = Fx::new();
        let (aid, did, r) = (f.aid(), f.did(), f.r.clone());
        let x = MemberKeys::generate();
        let xid = id(Kind::Device, &x);
        let mut st = f.st.clone();
        let mut chain = Vec::new();
        for op in [
            Op::DeviceAdd {
                member: nm(Kind::Device, "x", &x),
            },
            Op::Grant {
                relay: r.clone(),
                device: xid.clone(),
                levels: vec![Level::Use, Level::Manage],
            },
            Op::Grant {
                relay: r.clone(),
                device: did.clone(),
                levels: vec![Level::Manage],
            },
            Op::Remove {
                id: did.clone(),
                reason: "stolen".into(),
            },
        ] {
            let e = build(Some(&st), &f.a, op, now());
            st.apply(&e).unwrap();
            chain.push(e);
        }
        let mut c = Claims::default();
        c.claim(&f.canon(), &aid, Fx::head_of(chain.last().unwrap()));
        c.bring(&f.canon(), &aid, &chain).unwrap();
        assert!(!c.stale());
        assert!(c.levels(&f.st, &r, &did).is_empty());
        assert!(c.levels(&f.st, &r, &xid).is_empty());
        assert_eq!(c.levels(&f.st, &r, &aid), f.st.levels(&r, &aid));
    }

    /// Phase 5: brought chains only reduce phase 5 levels too, and settings come from the
    /// canonical log alone (the overlay's are never read).
    #[test]
    fn brought_chains_only_reduce_phase5_levels_and_settings_come_from_the_canonical_log() {
        use pegboard_tunnel::log::{SettingsRef, Wrap, WRAP_CT};
        let mut f = Fx::new();
        let (aid, did, r) = (f.aid(), f.did(), f.r.clone());
        f.push_a(Op::Grant {
            relay: r.clone(),
            device: aid.clone(),
            levels: pegboard_tunnel::log::PHASE5_RELAY_DEFAULTS.to_vec(),
        });
        assert!(f.st.levels(&r, &aid).contains(&Level::ScreenView));
        let wraps =
            f.st.members()
                .filter(|m| m.alive)
                .map(|m| Wrap {
                    member: m.id.clone(),
                    enc: [1; 32],
                    ct: vec![1; WRAP_CT],
                })
                .collect();
        let mut st = f.st.clone();
        let mut chain = Vec::new();
        for op in [
            Op::Grant {
                relay: r.clone(),
                device: did.clone(),
                levels: vec![Level::ScreenView, Level::CredentialProvide],
            },
            Op::Ungrant {
                relay: r.clone(),
                device: aid.clone(),
                levels: vec![Level::ScreenView],
            },
            Op::KeyEpoch { epoch: 1, wraps },
            Op::SettingsSet {
                settings: SettingsRef {
                    epoch: 1,
                    version: 1,
                    hash: [9; 32],
                    size: 10,
                },
            },
        ] {
            let e = build(Some(&st), &f.a, op, now());
            st.apply(&e).unwrap();
            chain.push(e);
        }
        let mut c = Claims::default();
        c.claim(&f.canon(), &aid, Fx::head_of(chain.last().unwrap()));
        c.bring(&f.canon(), &aid, &chain).unwrap();
        assert!(!c.stale());
        assert_eq!(c.levels(&f.st, &r, &did), vec![Level::Use]);
        let a = c.levels(&f.st, &r, &aid);
        assert!(!a.contains(&Level::ScreenView));
        assert!(a.contains(&Level::Confirm));
        // The overlay has the settings; the canonical state the relay serves from does not.
        assert!(c
            .of(&aid)
            .unwrap()
            .overlay
            .as_ref()
            .unwrap()
            .settings()
            .is_some());
        assert!(f.st.settings().is_none());
    }

    /// N3: a lower claim neither replaces another device's claim nor releases it; a lower
    /// claim by the same device changes nothing; release needs the same hash.
    #[test]
    fn claims_are_per_device_highest_and_released_only_by_the_same_hash() {
        let mut f = Fx::new();
        let (aid, did, r) = (f.aid(), f.did(), f.r.clone());
        // A's chain of two entries, not given to the relay.
        let mut st = f.st.clone();
        let mut chain = Vec::new();
        for n in ["a1", "a2"] {
            let e = build(
                Some(&st),
                &f.a,
                Op::Rename {
                    id: aid.clone(),
                    name: n.into(),
                },
                now(),
            );
            st.apply(&e).unwrap();
            chain.push(e);
        }
        let high = Fx::head_of(&chain[1]);
        let mut c = Claims::default();
        c.claim(&f.canon(), &aid, high);
        // D shows the lower head and brings its entry: A's claim still waits.
        c.claim(&f.canon(), &did, Fx::head_of(&chain[0]));
        c.bring(&f.canon(), &did, &chain[..1]).unwrap();
        assert_eq!(c.of(&aid).unwrap().head, high);
        assert_eq!(c.of(&aid).unwrap().status, Status::Pending);
        assert!(c.stale());
        // A lower claim by A changes nothing.
        c.claim(&f.canon(), &aid, Fx::head_of(&chain[0]));
        assert_eq!(c.of(&aid).unwrap().head, high);
        // The server's log reaching A's height with another entry: disputed, not released.
        f.push_a(Op::Rename {
            id: aid.clone(),
            name: "a1".into(),
        });
        let other = f.push_a(Op::Rename {
            id: aid.clone(),
            name: "zz".into(),
        });
        assert_eq!(Fx::head_of(&other).seq, high.seq);
        c.reconcile(&f.canon(), &r);
        assert!(c.stale());
        assert_eq!(c.of(&aid).unwrap().status, Status::Disputed);
    }

    /// Two devices bring chains that disagree at a height: both are disputed.
    #[test]
    fn disagreeing_chains_are_both_disputed() {
        let f = Fx::new();
        let (aid, did) = (f.aid(), f.did());
        let ea = f.next(
            &f.a,
            Op::Rename {
                id: aid.clone(),
                name: "aa".into(),
            },
        );
        let ed = f.next(
            &f.d,
            Op::Rename {
                id: did.clone(),
                name: "dd".into(),
            },
        );
        let mut c = Claims::default();
        c.claim(&f.canon(), &aid, Fx::head_of(&ea));
        c.bring(&f.canon(), &aid, &[ea]).unwrap();
        assert!(!c.stale());
        c.claim(&f.canon(), &did, Fx::head_of(&ed));
        c.bring(&f.canon(), &did, &[ed]).unwrap();
        assert!(
            c.list.iter().all(|c| c.status == Status::Disputed),
            "{:?}",
            c.list
        );
        assert!(c.stale());
    }

    /// A chain whose entry at the claimed height is not the claimed one: disputed.
    #[test]
    fn a_chain_that_misses_the_claimed_head_is_disputed() {
        let f = Fx::new();
        let aid = f.aid();
        let e = f.next(
            &f.a,
            Op::Rename {
                id: aid.clone(),
                name: "aa".into(),
            },
        );
        let mut c = Claims::default();
        c.claim(
            &f.canon(),
            &aid,
            Head {
                seq: Fx::head_of(&e).seq,
                hash: [9; 32],
            },
        );
        c.bring(&f.canon(), &aid, &[e]).unwrap();
        assert_eq!(c.of(&aid).unwrap().status, Status::Disputed);
        assert!(c.stale());
    }

    /// More claims than are kept: fail closed, not forgotten (review q1); it ends when no
    /// claim is left.
    #[test]
    fn a_full_list_fails_closed() {
        let f = Fx::new();
        let mut c = Claims::default();
        for i in 0..MAX_CLAIMS {
            let who = MemberId::of(Kind::Device, &[i as u8; 32]);
            c.claim(
                &f.canon(),
                &who,
                Head {
                    seq: 99,
                    hash: [1; 32],
                },
            );
        }
        for x in &mut c.list {
            x.status = Status::Complete;
        }
        assert!(!c.stale());
        c.claim(
            &f.canon(),
            &f.did(),
            Head {
                seq: 99,
                hash: [1; 32],
            },
        );
        assert!(c.stale());
        // The claimants have no use: all end, and with them the overflow.
        c.reconcile(&f.canon(), &f.r);
        assert!(c.list.is_empty());
        assert!(!c.stale());
    }

    /// A claim ends when the server's log holds its head with the same hash.
    #[test]
    fn a_claim_ends_when_the_server_log_holds_it() {
        let mut f = Fx::new();
        let (aid, r) = (f.aid(), f.r.clone());
        let e = f.next(
            &f.a,
            Op::Rename {
                id: aid.clone(),
                name: "aa".into(),
            },
        );
        let mut c = Claims::default();
        c.claim(&f.canon(), &aid, Fx::head_of(&e));
        assert!(c.stale());
        f.st.apply(&e).unwrap();
        f.log.push(e);
        c.reconcile(&f.canon(), &r);
        assert!(!c.stale());
        assert!(c.list.is_empty());
    }

    /// The claimant losing `use` in the server's log ends its waiting claim.
    #[test]
    fn a_claimant_without_use_ends_its_claim() {
        let mut f = Fx::new();
        let (did, r) = (f.did(), f.r.clone());
        let mut c = Claims::default();
        c.claim(
            &f.canon(),
            &did,
            Head {
                seq: 99,
                hash: [7; 32],
            },
        );
        assert!(c.stale());
        f.push_a(Op::Ungrant {
            relay: r.clone(),
            device: did,
            levels: vec![Level::Use],
        });
        c.reconcile(&f.canon(), &r);
        assert!(!c.stale());
    }

    /// Entries of another account do not continue this one.
    #[test]
    fn another_accounts_entries_are_refused() {
        let f = Fx::new();
        let g = Fx::new();
        let aid = f.aid();
        let e = g.next(
            &g.a,
            Op::Rename {
                id: g.aid(),
                name: "x".into(),
            },
        );
        let mut c = Claims::default();
        c.claim(
            &f.canon(),
            &aid,
            Head {
                seq: Fx::head_of(&e).seq,
                hash: e.hash(),
            },
        );
        assert!(c.bring(&f.canon(), &aid, &[e]).is_err());
        assert!(c.stale());
    }

    /// At most 1000 entries a call; a longer chain comes in several.
    #[test]
    fn long_chains_come_in_calls_of_at_most_1000() {
        let f = Fx::new();
        let aid = f.aid();
        let mut st = f.st.clone();
        let mut chain = Vec::new();
        for i in 0..1201 {
            let e = build(
                Some(&st),
                &f.a,
                Op::Rename {
                    id: aid.clone(),
                    name: format!("a{i}"),
                },
                now(),
            );
            st.apply(&e).unwrap();
            chain.push(e);
        }
        let mut c = Claims::default();
        c.claim(&f.canon(), &aid, Fx::head_of(chain.last().unwrap()));
        assert!(c.bring(&f.canon(), &aid, &chain[..1001]).is_err());
        c.bring(&f.canon(), &aid, &chain[..600]).unwrap();
        assert!(c.stale());
        c.bring(&f.canon(), &aid, &chain[600..]).unwrap();
        assert!(!c.stale());
    }

    /// Claims survive a restart (fail closed stays).
    #[test]
    fn claims_are_saved() {
        let f = Fx::new();
        let dir = tempfile::tempdir().unwrap();
        let acct = f.st.account.clone();
        let mut c = Claims::load(dir.path(), &f.r, &acct);
        c.claim(
            &f.canon(),
            &f.did(),
            Head {
                seq: 99,
                hash: [7; 32],
            },
        );
        c.save(dir.path());
        assert!(Claims::load(dir.path(), &f.r, &acct).stale());
        // Not another relay's, nor another account's.
        let other = MemberId::of(Kind::Relay, &[5; 32]);
        assert!(!Claims::load(dir.path(), &other, &acct).stale());
        let g = Fx::new();
        assert!(!Claims::load(dir.path(), &f.r, &g.st.account).stale());
    }
}
