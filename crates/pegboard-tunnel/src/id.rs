//! Member and account identities (phase 4 design, "신원과 키").

use serde::{Deserialize, Serialize};
use std::fmt;

/// What a member is: a client device or a relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Device,
    Relay,
}

impl Kind {
    fn prefix(self) -> &'static str {
        match self {
            Kind::Device => "d_",
            Kind::Relay => "r_",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Device => "device",
            Kind::Relay => "relay",
        }
    }
}

/// The 16 lowercase base32 characters of the first 80 bits of `hash`.
fn short(hash: &[u8; 32]) -> String {
    data_encoding::BASE32_NOPAD
        .encode(&hash[..10])
        .to_ascii_lowercase()
}

fn is_short(s: &str) -> bool {
    s.len() == 16
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

/// A member's ID: `d_` or `r_` and 16 lowercase base32 characters, from the SHA-256 of its
/// Ed25519 public key.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MemberId(String);

impl MemberId {
    pub fn of(kind: Kind, ed25519: &[u8; 32]) -> MemberId {
        MemberId(format!(
            "{}{}",
            kind.prefix(),
            short(&crate::sha256(ed25519))
        ))
    }

    /// Parses the exact form; anything else (upper case, other lengths, other prefixes,
    /// characters outside base32) is `None`.
    pub fn parse(s: &str) -> Option<MemberId> {
        Self::kind_of(s).map(|_| MemberId(s.to_owned()))
    }

    fn kind_of(s: &str) -> Option<Kind> {
        let (kind, rest) = if let Some(r) = s.strip_prefix("d_") {
            (Kind::Device, r)
        } else {
            (Kind::Relay, s.strip_prefix("r_")?)
        };
        is_short(rest).then_some(kind)
    }

    pub fn kind(&self) -> Kind {
        Self::kind_of(&self.0).expect("a MemberId is always well formed")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for MemberId {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        MemberId::parse(&s).ok_or_else(|| "not a member id".to_owned())
    }
}

impl From<MemberId> for String {
    fn from(m: MemberId) -> String {
        m.0
    }
}

impl fmt::Display for MemberId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for MemberId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An account's ID: `a_` and 16 lowercase base32 characters, from the hash of its root entry.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AccountId(String);

impl AccountId {
    pub fn of_root(root_entry_hash: &[u8; 32]) -> AccountId {
        AccountId(format!("a_{}", short(root_entry_hash)))
    }

    pub fn parse(s: &str) -> Option<AccountId> {
        s.strip_prefix("a_")
            .filter(|r| is_short(r))
            .map(|_| AccountId(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AccountId {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        AccountId::parse(&s).ok_or_else(|| "not an account id".to_owned())
    }
}

impl From<AccountId> for String {
    fn from(a: AccountId) -> String {
        a.0
    }
}

impl fmt::Display for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a person compares: the first 100 bits of SHA-256(ed25519 || x25519) as 20 upper-case
/// base32 characters in groups of four (`K7QM-2XPA-…`).
pub fn fingerprint(ed25519: &[u8; 32], x25519: &[u8; 32]) -> String {
    let mut both = [0u8; 64];
    both[..32].copy_from_slice(ed25519);
    both[32..].copy_from_slice(x25519);
    let h = crate::sha256(&both);
    let chars = data_encoding::BASE32_NOPAD.encode(&h[..13]);
    let chars = &chars[..20];
    chars
        .as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).expect("base32 is ascii"))
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_id_is_stable_and_prefixed() {
        let k = [7u8; 32];
        let d = MemberId::of(Kind::Device, &k);
        assert_eq!(d, MemberId::of(Kind::Device, &k));
        assert!(d.as_str().starts_with("d_"));
        assert_eq!(d.as_str().len(), 18);
        assert_eq!(d.kind(), Kind::Device);
        let r = MemberId::of(Kind::Relay, &k);
        assert!(r.as_str().starts_with("r_"));
        assert_eq!(r.kind(), Kind::Relay);
        assert_eq!(&d.as_str()[2..], &r.as_str()[2..]);
        assert_eq!(MemberId::parse(d.as_str()), Some(d.clone()));
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(serde_json::from_str::<MemberId>(&json).unwrap(), d);
        assert_ne!(d, MemberId::of(Kind::Device, &[8u8; 32]));
        let a = AccountId::of_root(&[1u8; 32]);
        assert!(a.as_str().starts_with("a_"));
        assert_eq!(AccountId::parse(a.as_str()), Some(a));
    }

    #[test]
    fn member_id_parse_rejects_bad_forms() {
        let good = MemberId::of(Kind::Device, &[1u8; 32]);
        let tail = &good.as_str()[2..];
        for bad in [
            format!("D_{tail}"),
            format!("d_{}", tail.to_ascii_uppercase()),
            format!("x_{tail}"),
            format!("a_{tail}"),
            format!("d_{}", &tail[1..]),
            format!("d_{tail}a"),
            format!("d_{}1", &tail[1..]),
            format!("d_{}8", &tail[1..]),
            format!("d_{}-", &tail[1..]),
            format!(" d_{tail}"),
            String::new(),
            "d_".into(),
        ] {
            assert_eq!(MemberId::parse(&bad), None, "{bad:?}");
            assert!(serde_json::from_value::<MemberId>(serde_json::json!(bad)).is_err());
        }
        assert_eq!(AccountId::parse(&format!("d_{tail}")), None);
    }

    #[test]
    fn fingerprint_groups_and_differs_per_key() {
        let f = fingerprint(&[1; 32], &[2; 32]);
        assert_eq!(f.len(), 24);
        let groups: Vec<&str> = f.split('-').collect();
        assert_eq!(groups.len(), 5);
        assert!(groups.iter().all(|g| g.len() == 4));
        assert!(f
            .bytes()
            .all(|b| b == b'-' || b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b)));
        assert_ne!(f, fingerprint(&[1; 32], &[3; 32]));
        assert_ne!(f, fingerprint(&[3; 32], &[2; 32]));
        assert_eq!(f, fingerprint(&[1; 32], &[2; 32]));
    }
}
