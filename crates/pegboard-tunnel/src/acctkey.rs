//! The account key (phase 5 design S5, S6): a random 32-byte key per epoch, wrapped for each
//! member with HPKE (RFC 9180 base mode, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256,
//! ChaCha20-Poly1305) and carried in the log; and the synced settings blob sealed with it
//! (XChaCha20-Poly1305, a random 24-byte nonce).
//!
//! Assembled from `hpke` and `chacha20poly1305`, never written here. Every wrap is bound to
//! the account, the epoch and the member it is for (HPKE `info`); every blob to the account,
//! the epoch and the settings version (associated data), so the server can neither move one
//! between accounts or members nor pass an old blob off as a newer version.

use crate::keys::MemberKeys;
use crate::log::{State, Wrap, WRAP_CT};
use crate::{AccountId, MemberId};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use hpke::aead::ChaCha20Poly1305;
use hpke::kdf::HkdfSha256;
use hpke::kem::X25519HkdfSha256;
use hpke::{Deserializable, OpModeR, OpModeS, Serializable};
use std::fmt;
use zeroize::Zeroizing;

const WRAP_PURPOSE: &[u8] = b"pegboard-acct-key-v1";
const SETTINGS_PURPOSE: &[u8] = b"pegboard-settings-v1";
const NONCE: usize = 24;
const TAG: usize = 16;

type Kem = X25519HkdfSha256;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the wrapped key is not for this member")]
    NotMine,
    #[error("the wrapped key does not open")]
    Unwrap,
    #[error("the settings blob does not open")]
    Open,
    #[error("the settings blob is malformed")]
    Malformed,
}

/// One epoch's account key. Its bytes never print.
pub struct AccountKey {
    epoch: u32,
    key: Zeroizing<[u8; 32]>,
}

impl AccountKey {
    /// A new random key for `epoch`.
    pub fn generate(epoch: u32) -> AccountKey {
        let mut key = Zeroizing::new([0u8; 32]);
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut key[..]);
        AccountKey { epoch, key }
    }

    pub fn epoch(&self) -> u32 {
        self.epoch
    }
}

impl fmt::Debug for AccountKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AccountKey(epoch {})", self.epoch)
    }
}

/// Appends `b` with its length, so that no two different field lists give the same bytes.
fn put(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(&(b.len() as u32).to_be_bytes());
    out.extend_from_slice(b);
}

fn wrap_info(account: &AccountId, epoch: u32, member: &MemberId) -> Vec<u8> {
    let mut info = Vec::new();
    put(&mut info, WRAP_PURPOSE);
    put(&mut info, account.as_str().as_bytes());
    put(&mut info, &epoch.to_be_bytes());
    put(&mut info, member.as_str().as_bytes());
    info
}

fn settings_aad(account: &AccountId, epoch: u32, version: u64) -> Vec<u8> {
    let mut aad = Vec::new();
    put(&mut aad, SETTINGS_PURPOSE);
    put(&mut aad, account.as_str().as_bytes());
    put(&mut aad, &epoch.to_be_bytes());
    put(&mut aad, &version.to_be_bytes());
    aad
}

/// Wraps `key` for the member `to` whose X25519 public key is `to_x25519`.
pub fn wrap(key: &AccountKey, account: &AccountId, to: &MemberId, to_x25519: &[u8; 32]) -> Wrap {
    let pk = <Kem as hpke::Kem>::PublicKey::from_bytes(to_x25519)
        .expect("an X25519 public key is any 32 bytes");
    let info = wrap_info(account, key.epoch, to);
    let (enc, ct) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Kem>(
        &OpModeS::Base,
        &pk,
        &info,
        &key.key[..],
        &[],
    )
    .expect("sealing to a valid key does not fail");
    let enc: [u8; 32] = enc.to_bytes().into();
    debug_assert_eq!(ct.len(), WRAP_CT);
    Wrap {
        member: to.clone(),
        enc,
        ct,
    }
}

/// Opens a wrap of the `epoch` key meant for `me`.
pub fn unwrap(
    w: &Wrap,
    account: &AccountId,
    epoch: u32,
    me: &MemberId,
    my: &MemberKeys,
) -> Result<AccountKey, Error> {
    if &w.member != me {
        return Err(Error::NotMine);
    }
    if w.ct.len() != WRAP_CT {
        return Err(Error::Unwrap);
    }
    let sk = <Kem as hpke::Kem>::PrivateKey::from_bytes(&my.x25519_secret()[..])
        .map_err(|_| Error::Unwrap)?;
    let enc = <Kem as hpke::Kem>::EncappedKey::from_bytes(&w.enc).map_err(|_| Error::Unwrap)?;
    let info = wrap_info(account, epoch, me);
    let plain = Zeroizing::new(
        hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, Kem>(
            &OpModeR::Base,
            &sk,
            &enc,
            &info,
            &w.ct,
            &[],
        )
        .map_err(|_| Error::Unwrap)?,
    );
    let mut key = Zeroizing::new([0u8; 32]);
    if plain.len() != 32 {
        return Err(Error::Unwrap);
    }
    key.copy_from_slice(&plain);
    Ok(AccountKey { epoch, key })
}

/// Seals the settings `plain` as `version` with `key`: nonce ‖ ciphertext.
pub fn seal_settings(key: &AccountKey, account: &AccountId, version: u64, plain: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(&(*key.key).into());
    let mut nonce = [0u8; NONCE];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut nonce);
    let aad = settings_aad(account, key.epoch, version);
    let ct = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plain,
                aad: &aad,
            },
        )
        .expect("sealing does not fail");
    let mut out = Vec::with_capacity(NONCE + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

/// Opens a blob sealed as `version` with `key`.
pub fn open_settings(
    key: &AccountKey,
    account: &AccountId,
    version: u64,
    blob: &[u8],
) -> Result<Zeroizing<Vec<u8>>, Error> {
    if blob.len() < NONCE + TAG {
        return Err(Error::Malformed);
    }
    let (nonce, ct) = blob.split_at(NONCE);
    let nonce: [u8; NONCE] = nonce.try_into().expect("split at NONCE");
    let cipher = XChaCha20Poly1305::new(&(*key.key).into());
    let aad = settings_aad(account, key.epoch, version);
    cipher
        .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad: &aad })
        .map(Zeroizing::new)
        .map_err(|_| Error::Open)
}

/// The current epoch's key for `me` from a verified log: `None` before the first epoch or
/// while `me` waits for its `key.wrap`.
pub fn current_key(
    state: &State,
    me: &MemberId,
    my: &MemberKeys,
) -> Result<Option<AccountKey>, Error> {
    if state.epoch() == 0 {
        return Ok(None);
    }
    match state.wrap_for(me) {
        None => Ok(None),
        Some(w) => unwrap(w, &state.account, state.epoch(), me, my).map(Some),
    }
}

/// The current epoch's key wrapped for every alive member of `state`: the body of a new
/// `key.epoch` (the next epoch number is `key.epoch()`).
pub fn wrap_all(key: &AccountKey, state: &State) -> Vec<Wrap> {
    state
        .members()
        .filter(|m| m.alive)
        .map(|m| wrap(key, &state.account, &m.id, &m.keys.x25519))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hpke::Kem as _;

    fn account() -> AccountId {
        AccountId::of_root(&[3; 32])
    }

    fn member(k: &MemberKeys) -> MemberId {
        MemberId::of(crate::Kind::Device, &k.public().ed25519)
    }

    #[test]
    fn wrap_unwrap_roundtrip_for_the_named_member_only() {
        let (a, b) = (MemberKeys::generate(), MemberKeys::generate());
        let (aid, bid) = (member(&a), member(&b));
        let key = AccountKey::generate(1);
        let w = wrap(&key, &account(), &aid, &a.public().x25519);
        assert_eq!(w.ct.len(), WRAP_CT);
        let got = unwrap(&w, &account(), 1, &aid, &a).unwrap();
        assert_eq!(*got.key, *key.key);
        assert_eq!(got.epoch(), 1);
        // b cannot open it, naming itself or naming a.
        assert_eq!(
            unwrap(&w, &account(), 1, &bid, &b).unwrap_err(),
            Error::NotMine
        );
        assert_eq!(
            unwrap(&w, &account(), 1, &aid, &b).unwrap_err(),
            Error::Unwrap
        );
    }

    #[test]
    fn wrap_is_bound_to_account_epoch_and_member() {
        let a = MemberKeys::generate();
        let aid = member(&a);
        let key = AccountKey::generate(2);
        let w = wrap(&key, &account(), &aid, &a.public().x25519);
        let other = AccountId::of_root(&[4; 32]);
        assert!(unwrap(&w, &other, 2, &aid, &a).is_err());
        assert!(unwrap(&w, &account(), 3, &aid, &a).is_err());
        // The same keys under another member id (a relay id for the same key).
        let as_relay = MemberId::of(crate::Kind::Relay, &a.public().ed25519);
        let mut moved = w.clone();
        moved.member = as_relay.clone();
        assert!(unwrap(&moved, &account(), 2, &as_relay, &a).is_err());
        // A flipped byte.
        let mut bad = w.clone();
        bad.ct[0] ^= 1;
        assert!(unwrap(&bad, &account(), 2, &aid, &a).is_err());
        let mut bad = w;
        bad.enc[0] ^= 1;
        assert!(unwrap(&bad, &account(), 2, &aid, &a).is_err());
    }

    #[test]
    fn sealed_settings_are_bound_to_account_epoch_and_version() {
        let key = AccountKey::generate(1);
        let blob = seal_settings(&key, &account(), 5, b"{\"v\":1}");
        assert_eq!(
            &*open_settings(&key, &account(), 5, &blob).unwrap(),
            b"{\"v\":1}"
        );
        assert!(open_settings(&key, &account(), 4, &blob).is_err());
        assert!(open_settings(&key, &account(), 6, &blob).is_err());
        let other = AccountId::of_root(&[4; 32]);
        assert!(open_settings(&key, &other, 5, &blob).is_err());
        // The same key bytes named as another epoch.
        let relabeled = AccountKey {
            epoch: 2,
            key: key.key.clone(),
        };
        assert!(open_settings(&relabeled, &account(), 5, &blob).is_err());
        // Another key.
        assert!(open_settings(&AccountKey::generate(1), &account(), 5, &blob).is_err());
        // Two seals of the same thing differ (random nonce).
        assert_ne!(blob, seal_settings(&key, &account(), 5, b"{\"v\":1}"));
    }

    #[test]
    fn tampered_blob_fails_to_open() {
        let key = AccountKey::generate(1);
        let blob = seal_settings(&key, &account(), 1, b"settings");
        for i in [0, NONCE, blob.len() - 1] {
            let mut b = blob.clone();
            b[i] ^= 0x80;
            assert_eq!(
                open_settings(&key, &account(), 1, &b).unwrap_err(),
                Error::Open
            );
        }
        assert_eq!(
            open_settings(&key, &account(), 1, &blob[..NONCE + TAG - 1]).unwrap_err(),
            Error::Malformed
        );
        assert!(open_settings(&key, &account(), 1, &blob[..blob.len() - 1]).is_err());
    }

    #[test]
    fn account_key_debug_never_shows_key_bytes() {
        let key = AccountKey {
            epoch: 7,
            key: Zeroizing::new([0xab; 32]),
        };
        let s = format!("{key:?}");
        assert_eq!(s, "AccountKey(epoch 7)");
        assert!(!s.contains("ab") && !s.contains("171"));
    }

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// RFC 9180 A.2.1 (DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20Poly1305, base mode):
    /// the key pair from `ikmR`, and the first encryption opened with `skRm` and `enc`.
    #[test]
    fn rfc9180_test_vector_for_the_chosen_suite() {
        let ikm_r = hex("1ac01f181fdf9f352797655161c58b75c656a6cc2716dcb66372da835542e1df");
        let (sk, pk) = Kem::derive_keypair(&ikm_r);
        assert_eq!(
            pk.to_bytes().to_vec(),
            hex("4310ee97d88cc1f088a5576c77ab0cf5c3ac797f3d95139c6c84b5429c59662a")
        );
        // `skRm` itself is not compared: the crate keeps the clamped scalar (its last byte
        // differs), which is the same X25519 key.
        let enc = <Kem as hpke::Kem>::EncappedKey::from_bytes(&hex(
            "1afa08d3dec047a643885163f1180476fa7ddb54c6a8029ea33f95796bf2ac4a",
        ))
        .unwrap();
        let pt = hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, Kem>(
            &OpModeR::Base,
            &sk,
            &enc,
            &hex("4f6465206f6e2061204772656369616e2055726e"),
            &hex(
                "1c5250d8034ec2b784ba2cfd69dbdb8af406cfe3ff938e131f0def8c8b60b4db
                 21993c62ce81883d2dd1b51a28",
            ),
            &hex("436f756e742d30"),
        )
        .unwrap();
        assert_eq!(
            pt,
            hex("4265617574792069732074727574682c20747275746820626561757479")
        );
    }
}
