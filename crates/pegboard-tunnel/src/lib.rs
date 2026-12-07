//! Pegboard's remote-control building blocks that do no I/O (design K23): member identities
//! and keys, the signed account log, pairing with a short code, the end-to-end channel and
//! the tunnel frames. The server, the client and the relay all verify with this same code.
//!
//! Cryptography is assembled, never written here (plan, Global Constraints): Noise is `snow`,
//! the PAKE is `spake2`, signatures are `ed25519-dalek`, hashes and KDFs are `sha2` and `hkdf`,
//! the account key wrap is `hpke` and the settings blob `chacha20poly1305` (XChaCha).

pub mod acctkey;
pub mod channel;
pub mod frame;
pub mod id;
pub mod keys;
pub mod log;
pub mod pair;

pub use id::{fingerprint, AccountId, Kind, MemberId};
pub use keys::{verify, MemberKeys, PublicKeys};

/// base64url without padding: the form of keys, hashes and signatures in JSON.
pub fn b64(bytes: &[u8]) -> String {
    data_encoding::BASE64URL_NOPAD.encode(bytes)
}

/// Decodes base64url without padding into exactly `N` bytes.
pub fn unb64<const N: usize>(s: &str) -> Option<[u8; N]> {
    let v = data_encoding::BASE64URL_NOPAD.decode(s.as_bytes()).ok()?;
    v.try_into().ok()
}

/// Decodes base64url without padding.
pub fn unb64_vec(s: &str) -> Option<Vec<u8>> {
    data_encoding::BASE64URL_NOPAD.decode(s.as_bytes()).ok()
}

/// SHA-256 of `bytes`.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).into()
}
