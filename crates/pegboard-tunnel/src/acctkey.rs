//! The account key (phase 5 design S5, S6): a random 32-byte key per epoch, wrapped for each
//! member with HPKE (RFC 9180 base mode, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256,
//! ChaCha20-Poly1305) and carried in the log; and the synced settings blob sealed with a key
//! derived from it (HKDF-SHA256, purpose "pegboard-settings-v1"; XChaCha20-Poly1305, a random
//! 24-byte nonce, the plaintext padded to whole KiB).
//!
//! Assembled from `hpke`, `hkdf` and `chacha20poly1305`, never written here. Every wrap is
//! bound to the account, the epoch and the member it is for (HPKE `info`); every blob to the
//! account, the epoch and the settings version (associated data), and checked against the
//! `settings.set` entry (size and hash) before it is decrypted, so the server can neither
//! move one between accounts or members nor pass an old blob off as a newer version.

use crate::keys::{keys_usable, MemberKeys, PublicKeys};
use crate::log::{SettingsRef, State, Wrap, MAX_SETTINGS, WRAP_CT};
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
/// The plaintext is padded to a multiple of this, so the blob's size says little about how
/// many domains the settings list.
const PAD: usize = 1024;
/// The largest plaintext that seals into at most [`MAX_SETTINGS`] bytes.
pub const MAX_PLAIN: usize = (MAX_SETTINGS as usize - NONCE - TAG) / PAD * PAD;

type Kem = X25519HkdfSha256;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the wrapped key is not for this member")]
    NotMine,
    #[error("the wrapped key does not open")]
    Unwrap,
    #[error("that member's key cannot receive a wrapped key")]
    BadKey,
    #[error("the settings blob does not open")]
    Open,
    #[error("the settings blob is not the one the log names")]
    NotLogged,
    #[error("the settings are too large")]
    TooBig,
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

    /// The key for one purpose (review of task 3: the account key itself is never an AEAD
    /// key, so phase 6 can derive others).
    fn subkey(&self, purpose: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut out = Zeroizing::new([0u8; 32]);
        hkdf::Hkdf::<sha2::Sha256>::new(None, &self.key[..])
            .expand(purpose, &mut out[..])
            .expect("32 bytes is a valid HKDF-SHA256 length");
        out
    }

    fn settings_cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new_from_slice(&self.subkey(SETTINGS_PURPOSE)[..])
            .expect("a 32-byte key")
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

/// Wraps `key` for the member `to` whose public keys are `to_keys`.
pub fn wrap(
    key: &AccountKey,
    account: &AccountId,
    to: &MemberId,
    to_keys: &PublicKeys,
) -> Result<Wrap, Error> {
    if !keys_usable(to_keys) {
        return Err(Error::BadKey);
    }
    let pk =
        <Kem as hpke::Kem>::PublicKey::from_bytes(&to_keys.x25519).map_err(|_| Error::BadKey)?;
    let info = wrap_info(account, key.epoch, to);
    let (enc, ct) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Kem>(
        &OpModeS::Base,
        &pk,
        &info,
        &key.key[..],
        &[],
    )
    .map_err(|_| Error::BadKey)?;
    let enc: [u8; 32] = enc.to_bytes().into();
    if ct.len() != WRAP_CT {
        return Err(Error::BadKey);
    }
    Ok(Wrap {
        member: to.clone(),
        enc,
        ct,
    })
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

/// Seals the settings `plain` as `version` with `key`: nonce ‖ ciphertext. The
/// `settings.set` entry names the result's size and SHA-256 ([`settings_ref`]).
pub fn seal_settings(
    key: &AccountKey,
    account: &AccountId,
    version: u64,
    plain: &[u8],
) -> Result<Vec<u8>, Error> {
    // Zero bytes pad the plaintext to whole KiB; the settings are JSON, which never ends in
    // a zero byte, so opening strips them.
    if plain.len() > MAX_PLAIN || plain.last() == Some(&0) {
        return Err(Error::TooBig);
    }
    let padded_len = plain.len().div_ceil(PAD).max(1) * PAD;
    let mut padded = Zeroizing::new(vec![0u8; padded_len]);
    padded[..plain.len()].copy_from_slice(plain);
    let mut nonce = [0u8; NONCE];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut nonce);
    let aad = settings_aad(account, key.epoch, version);
    let ct = key
        .settings_cipher()
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &padded,
                aad: &aad,
            },
        )
        .expect("sealing does not fail");
    let mut out = Vec::with_capacity(NONCE + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// What a `settings.set` entry names for `blob`.
pub fn settings_ref(epoch: u32, version: u64, blob: &[u8]) -> SettingsRef {
    SettingsRef {
        epoch,
        version,
        hash: crate::sha256(blob),
        size: blob.len() as u32,
    }
}

/// Opens the blob the log's `settings.set` names as `r`. The blob must be that one (size and
/// SHA-256) before anything is decrypted; the caller also checks the plaintext's own version
/// against `r.version`.
pub fn open_settings(
    key: &AccountKey,
    account: &AccountId,
    r: &SettingsRef,
    blob: &[u8],
) -> Result<Zeroizing<Vec<u8>>, Error> {
    if r.epoch != key.epoch
        || r.size as usize != blob.len()
        || blob.len() > MAX_SETTINGS as usize
        || blob.len() < NONCE + TAG
        || !bool::from(subtle::ConstantTimeEq::ct_eq(
            &crate::sha256(blob)[..],
            &r.hash[..],
        ))
    {
        return Err(Error::NotLogged);
    }
    let (nonce, ct) = blob.split_at(NONCE);
    let nonce: [u8; NONCE] = nonce.try_into().expect("split at NONCE");
    let aad = settings_aad(account, key.epoch, r.version);
    let mut plain = key
        .settings_cipher()
        .decrypt(&XNonce::from(nonce), Payload { msg: ct, aad: &aad })
        .map(Zeroizing::new)
        .map_err(|_| Error::Open)?;
    let end = plain.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    plain.truncate(end);
    Ok(plain)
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
    key_for(state, state.epoch(), me, my)
}

/// `epoch`'s key for `me`, from the wrap the log gave it then (a member that held an older
/// epoch reads settings sealed with it). `None` when the log never gave `me` that epoch.
pub fn key_for(
    state: &State,
    epoch: u32,
    me: &MemberId,
    my: &MemberKeys,
) -> Result<Option<AccountKey>, Error> {
    match state.wrap_at(epoch, me) {
        None => Ok(None),
        Some(w) => unwrap(w, &state.account, epoch, me, my).map(Some),
    }
}

/// `key` wrapped for every alive member of `state`: the body of a new `key.epoch` (the next
/// epoch number is `key.epoch()`).
pub fn wrap_all(key: &AccountKey, state: &State) -> Result<Vec<Wrap>, Error> {
    state
        .members()
        .filter(|m| m.alive)
        .map(|m| wrap(key, &state.account, &m.id, &m.keys))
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
        let w = wrap(&key, &account(), &aid, &a.public()).unwrap();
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
        let w = wrap(&key, &account(), &aid, &a.public()).unwrap();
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

    fn sealed(key: &AccountKey, version: u64, plain: &[u8]) -> (SettingsRef, Vec<u8>) {
        let blob = seal_settings(key, &account(), version, plain).unwrap();
        (settings_ref(key.epoch(), version, &blob), blob)
    }

    #[test]
    fn sealed_settings_are_bound_to_account_epoch_and_version() {
        let key = AccountKey::generate(1);
        let (r, blob) = sealed(&key, 5, b"{\"v\":1}");
        assert_eq!(
            &*open_settings(&key, &account(), &r, &blob).unwrap(),
            b"{\"v\":1}"
        );
        // The entry names another version: the hash still matches, the AAD does not.
        for v in [4, 6] {
            let r2 = SettingsRef { version: v, ..r };
            assert_eq!(
                open_settings(&key, &account(), &r2, &blob).unwrap_err(),
                Error::Open
            );
        }
        let other = AccountId::of_root(&[4; 32]);
        assert!(open_settings(&key, &other, &r, &blob).is_err());
        // The same key bytes named as another epoch (and an entry that says so).
        let relabeled = AccountKey {
            epoch: 2,
            key: key.key.clone(),
        };
        let r2 = SettingsRef { epoch: 2, ..r };
        assert_eq!(
            open_settings(&relabeled, &account(), &r2, &blob).unwrap_err(),
            Error::Open
        );
        // The entry's epoch is not the key's.
        assert_eq!(
            open_settings(&relabeled, &account(), &r, &blob).unwrap_err(),
            Error::NotLogged
        );
        // Another key.
        assert!(open_settings(&AccountKey::generate(1), &account(), &r, &blob).is_err());
        // Two seals of the same thing differ (random nonce).
        assert_ne!(blob, sealed(&key, 5, b"{\"v\":1}").1);
    }

    #[test]
    fn blob_must_be_the_one_the_log_names() {
        let key = AccountKey::generate(1);
        let (r, blob) = sealed(&key, 1, b"{}");
        let (_, other) = sealed(&key, 1, b"{}");
        // A valid blob of the same key and version, but not the logged one.
        assert_eq!(
            open_settings(&key, &account(), &r, &other).unwrap_err(),
            Error::NotLogged
        );
        let r2 = SettingsRef {
            size: r.size + 1,
            ..r
        };
        assert_eq!(
            open_settings(&key, &account(), &r2, &blob).unwrap_err(),
            Error::NotLogged
        );
    }

    #[test]
    fn tampered_blob_fails_to_open() {
        let key = AccountKey::generate(1);
        let (r, blob) = sealed(&key, 1, b"settings");
        for i in [0, NONCE, blob.len() - 1] {
            let mut b = blob.clone();
            b[i] ^= 0x80;
            // Caught by the hash; with an entry that names the tampered blob, by the AEAD.
            assert_eq!(
                open_settings(&key, &account(), &r, &b).unwrap_err(),
                Error::NotLogged
            );
            let rb = settings_ref(1, 1, &b);
            assert_eq!(
                open_settings(&key, &account(), &rb, &b).unwrap_err(),
                Error::Open
            );
        }
        let short = &blob[..NONCE + TAG - 1];
        assert_eq!(
            open_settings(&key, &account(), &settings_ref(1, 1, short), short).unwrap_err(),
            Error::NotLogged
        );
    }

    #[test]
    fn settings_are_padded_to_whole_kib() {
        let key = AccountKey::generate(1);
        let (_, a) = sealed(&key, 1, b"{}");
        let (_, b) = sealed(&key, 1, &[b'x'; 900]);
        assert_eq!(a.len(), b.len());
        assert_eq!(a.len(), NONCE + PAD + TAG);
        let (r, c) = sealed(&key, 1, &[b'x'; 1025]);
        assert_eq!(c.len(), NONCE + 2 * PAD + TAG);
        assert_eq!(open_settings(&key, &account(), &r, &c).unwrap().len(), 1025);
        // Largest, and one too large.
        let (r, big) = sealed(&key, 1, &vec![b'y'; MAX_PLAIN]);
        assert!(big.len() <= MAX_SETTINGS as usize);
        assert_eq!(
            open_settings(&key, &account(), &r, &big).unwrap().len(),
            MAX_PLAIN
        );
        assert_eq!(
            seal_settings(&key, &account(), 1, &vec![b'y'; MAX_PLAIN + 1]).unwrap_err(),
            Error::TooBig
        );
        assert_eq!(
            seal_settings(&key, &account(), 1, b"x\0").unwrap_err(),
            Error::TooBig
        );
    }

    #[test]
    fn a_low_order_key_is_refused_not_a_panic() {
        let a = MemberKeys::generate();
        let mut pk = a.public();
        pk.x25519 = [0; 32];
        assert_eq!(
            wrap(&AccountKey::generate(1), &account(), &member(&a), &pk).unwrap_err(),
            Error::BadKey
        );
    }

    #[test]
    fn the_settings_key_is_derived_not_the_account_key() {
        let key = AccountKey::generate(1);
        assert_ne!(*key.subkey(SETTINGS_PURPOSE), *key.key);
        assert_ne!(*key.subkey(SETTINGS_PURPOSE), *key.subkey(b"other"));
        // A blob does not open with the account key itself as the AEAD key.
        let (r, blob) = sealed(&key, 1, b"{}");
        let raw = XChaCha20Poly1305::new_from_slice(&key.key[..]).unwrap();
        let (nonce, ct) = blob.split_at(NONCE);
        let aad = settings_aad(&account(), 1, r.version);
        assert!(raw
            .decrypt(
                &XNonce::from(<[u8; NONCE]>::try_from(nonce).unwrap()),
                Payload { msg: ct, aad: &aad }
            )
            .is_err());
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
