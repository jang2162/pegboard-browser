//! A member's two key pairs (design K8): Ed25519 to sign (server auth, the account log) and
//! X25519 as its Noise static key. Both come from one 64-byte seed, which is what the key
//! store keeps.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::fmt;
use x25519_dalek::StaticSecret;
use zeroize::Zeroizing;

/// A member's private keys. `Debug` prints only the fingerprint; both secrets are wiped when
/// dropped.
pub struct MemberKeys {
    ed: SigningKey,
    x: StaticSecret,
}

/// A member's public keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PublicKeys {
    #[serde(with = "b64_32")]
    pub ed25519: [u8; 32],
    #[serde(with = "b64_32")]
    pub x25519: [u8; 32],
}

impl PublicKeys {
    pub fn fingerprint(&self) -> String {
        crate::fingerprint(&self.ed25519, &self.x25519)
    }
}

/// The byte string a signature covers: `purpose || 0 || msg`, so a signature made for one
/// purpose never verifies for another.
fn signed_bytes(purpose: &str, msg: &[u8]) -> Vec<u8> {
    assert!(
        !purpose.as_bytes().contains(&0),
        "a signing purpose has no NUL"
    );
    let mut v = Vec::with_capacity(purpose.len() + 1 + msg.len());
    v.extend_from_slice(purpose.as_bytes());
    v.push(0);
    v.extend_from_slice(msg);
    v
}

impl MemberKeys {
    /// New keys from the OS random number generator.
    pub fn generate() -> MemberKeys {
        let mut seed = Zeroizing::new([0u8; 64]);
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut seed[..]);
        Self::from_seed(&seed)
    }

    pub fn from_seed(seed: &[u8; 64]) -> MemberKeys {
        let mut ed = Zeroizing::new([0u8; 32]);
        let mut x = Zeroizing::new([0u8; 32]);
        ed.copy_from_slice(&seed[..32]);
        x.copy_from_slice(&seed[32..]);
        MemberKeys {
            ed: SigningKey::from_bytes(&ed),
            // Moved, not copied: the array leaves `x` zeroed (its drop zeroes it again).
            x: StaticSecret::from(std::mem::take(&mut *x)),
        }
    }

    /// The 64-byte seed the key store keeps.
    pub fn seed(&self) -> Zeroizing<[u8; 64]> {
        let mut s = Zeroizing::new([0u8; 64]);
        s[..32].copy_from_slice(&self.ed.to_bytes());
        s[32..].copy_from_slice(self.x.as_bytes());
        s
    }

    pub fn public(&self) -> PublicKeys {
        PublicKeys {
            ed25519: self.ed.verifying_key().to_bytes(),
            x25519: x25519_dalek::PublicKey::from(&self.x).to_bytes(),
        }
    }

    /// The X25519 private key, for the Noise handshakes (they need the raw bytes).
    pub fn x25519_secret(&self) -> Zeroizing<[u8; 32]> {
        Zeroizing::new(self.x.to_bytes())
    }

    /// Signs `purpose || 0 || msg`.
    pub fn sign(&self, purpose: &str, msg: &[u8]) -> [u8; 64] {
        self.ed.sign(&signed_bytes(purpose, msg)).to_bytes()
    }
}

impl fmt::Debug for MemberKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MemberKeys({})", self.public().fingerprint())
    }
}

/// Whether `sig` is `ed25519`'s signature over `purpose || 0 || msg` (strict verification:
/// no small-order keys, no malleable signatures).
pub fn verify(ed25519: &[u8; 32], purpose: &str, msg: &[u8], sig: &[u8; 64]) -> bool {
    let Ok(key) = VerifyingKey::from_bytes(ed25519) else {
        return false;
    };
    key.verify_strict(&signed_bytes(purpose, msg), &Signature::from_bytes(sig))
        .is_ok()
}

/// Whether a member's public keys are usable: an Ed25519 key that decodes and is not of
/// small order, and an X25519 key that is not of low order (with one, a Diffie-Hellman
/// result is a constant: no secret at all).
pub fn keys_usable(k: &PublicKeys) -> bool {
    let ed_ok = VerifyingKey::from_bytes(&k.ed25519).is_ok_and(|v| !v.is_weak());
    // A clamped scalar is a multiple of 8: the result is all zero exactly for a low-order
    // point.
    let probe = StaticSecret::from([0x55u8; 32]);
    let x_ok = probe
        .diffie_hellman(&x25519_dalek::PublicKey::from(k.x25519))
        .was_contributory();
    ed_ok && x_ok
}

/// serde for `[u8; 32]` as base64url.
pub mod b64_32 {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::b64(v))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let s = String::deserialize(d)?;
        crate::unb64::<32>(&s).ok_or_else(|| serde::de::Error::custom("not 32 bytes of base64url"))
    }
}

/// serde for `[u8; 64]` as base64url.
pub mod b64_64 {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8; 64], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::b64(v))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 64], D::Error> {
        let s = String::deserialize(d)?;
        crate::unb64::<64>(&s).ok_or_else(|| serde::de::Error::custom("not 64 bytes of base64url"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_roundtrip_gives_same_public_keys() {
        let k = MemberKeys::generate();
        let again = MemberKeys::from_seed(&k.seed());
        assert_eq!(k.public(), again.public());
        assert_ne!(k.public(), MemberKeys::generate().public());
        assert_ne!(k.public().ed25519, k.public().x25519);
    }

    #[test]
    fn signature_is_bound_to_its_purpose() {
        let k = MemberKeys::generate();
        let pk = k.public().ed25519;
        let sig = k.sign("pegboard-a", b"message");
        assert!(verify(&pk, "pegboard-a", b"message", &sig));
        assert!(!verify(&pk, "pegboard-b", b"message", &sig));
        assert!(!verify(&pk, "pegboard-a", b"messagE", &sig));
        // Moving bytes across the separator does not verify either.
        assert!(!verify(&pk, "pegboard-am", b"essage", &sig));
        assert!(!verify(
            &MemberKeys::generate().public().ed25519,
            "pegboard-a",
            b"message",
            &sig
        ));
        let mut bad = sig;
        bad[3] ^= 1;
        assert!(!verify(&pk, "pegboard-a", b"message", &bad));
    }

    #[test]
    fn debug_never_shows_secret_bytes() {
        let k = MemberKeys::generate();
        let seed = k.seed();
        let shown = format!("{k:?} {k:#?}");
        assert!(shown.starts_with("MemberKeys("), "{shown}");
        for forms in [
            crate::b64(&seed[..]),
            crate::b64(&seed[..32]),
            crate::b64(&seed[32..]),
            data_encoding::HEXLOWER.encode(&seed[..32]),
            data_encoding::HEXLOWER.encode(&seed[32..]),
            data_encoding::BASE64.encode(&seed[..32]),
            format!("{:?}", &seed[..4]),
        ] {
            assert!(!shown.contains(&forms), "{shown}");
        }
    }

    #[test]
    fn low_order_and_weak_keys_are_not_usable() {
        let good = MemberKeys::generate().public();
        assert!(keys_usable(&good));
        // The X25519 low-order points: 0, 1, and an order-8 point.
        let mut order8 = [0u8; 32];
        order8.copy_from_slice(
            &data_encoding::HEXLOWER
                .decode(b"e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800")
                .unwrap(),
        );
        for x in [
            [0u8; 32],
            {
                let mut one = [0u8; 32];
                one[0] = 1;
                one
            },
            order8,
        ] {
            assert!(!keys_usable(&PublicKeys { x25519: x, ..good }), "{x:?}");
        }
        // The Ed25519 identity point (small order).
        let mut id = [0u8; 32];
        id[0] = 1;
        assert!(!keys_usable(&PublicKeys {
            ed25519: id,
            ..good
        }));
    }
}
