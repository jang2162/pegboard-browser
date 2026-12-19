//! Pairing with a short code (phase 4 design, "짝짓기와 부트스트랩", K5): the newcomer shows `NNNN-XXXXXX`
//! (a channel the server chose and a 30-bit secret from the OS), a person types it on an approving
//! device, and the two run SPAKE2 through the server. The SPAKE2 key, through HKDF, is the
//! PSK of a Noise `NNpsk0` handshake: a wrong code (or a server in the middle, which gets a
//! single online guess) breaks that handshake, and every later message is sealed by it.
//!
//! This is a sans-I/O state machine: the caller moves the bytes. Any error is final: the
//! same `Pairing` refuses everything after it, and the server closes the channel, so a code
//! is never tried twice.

use crate::id::{AccountId, Kind, MemberId};
use crate::keys::PublicKeys;
use crate::log::Head;
use serde::{Deserialize, Serialize};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::fmt;
use zeroize::Zeroizing;

const NOISE: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PSK_INFO: &[u8] = b"pegboard-pair-psk-v1";
/// The largest pairing message (the server's limit too).
pub const MAX_PAIR_MESSAGE: usize = 64 * 1024;
/// Crockford's base32: no I, L, O or U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// A pairing code: the server's channel number and the newcomer's 30-bit secret. `Debug`
/// does not show the secret.
#[derive(PartialEq, Eq, zeroize::ZeroizeOnDrop)]
pub struct PairCode {
    #[zeroize(skip)]
    pub channel: u16,
    secret: [u8; 4],
}

// Not `Clone` outside the tests: one copy of the secret, zeroed when dropped.
#[cfg(test)]
impl Clone for PairCode {
    fn clone(&self) -> PairCode {
        PairCode {
            channel: self.channel,
            secret: self.secret,
        }
    }
}

impl fmt::Debug for PairCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PairCode({:04}-******)", self.channel)
    }
}

impl PairCode {
    /// A new code for `channel` with a secret from the OS random number generator.
    pub fn new(channel: u16) -> PairCode {
        assert!(channel <= 9999, "a channel has four digits");
        let mut b = [0u8; 4];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut b);
        b[0] &= 0x3f;
        PairCode { channel, secret: b }
    }

    fn secret_value(&self) -> u32 {
        u32::from_be_bytes(self.secret)
    }

    /// Reads a code as a person typed it: case does not matter, `O` reads as `0`, `I` and `L`
    /// as `1`, spaces around it are ignored, the dash is required.
    pub fn parse(s: &str) -> Option<PairCode> {
        let (ch, sec) = s.trim().split_once('-')?;
        if ch.len() != 4 || !ch.bytes().all(|b| b.is_ascii_digit()) || sec.len() != 6 {
            return None;
        }
        let channel: u16 = ch.parse().ok()?;
        let mut v: u32 = 0;
        for c in sec.bytes() {
            let c = match c.to_ascii_uppercase() {
                b'O' => b'0',
                b'I' | b'L' => b'1',
                c => c,
            };
            let d = ALPHABET.iter().position(|&a| a == c)? as u32;
            v = (v << 5) | d;
        }
        Some(PairCode {
            channel,
            secret: v.to_be_bytes(),
        })
    }

    /// A one-way digest of the whole code (to remember a code was tried, without keeping it).
    pub fn digest(&self) -> [u8; 32] {
        let mut b = b"pegboard-pair-code-v1\0".to_vec();
        b.extend_from_slice(&self.channel.to_be_bytes());
        b.extend_from_slice(&self.secret);
        let d = crate::sha256(&b);
        zeroize::Zeroize::zeroize(&mut b);
        d
    }

    /// `"4821-K7QM2X"`. This is the secret: show it to the person, never log it.
    pub fn display(&self) -> String {
        let v = self.secret_value();
        let sec: String = (0..6)
            .rev()
            .map(|i| ALPHABET[((v >> (i * 5)) & 31) as usize] as char)
            .collect();
        format!("{:04}-{sec}", self.channel)
    }
}

/// Which side of the pairing this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Newcomer,
    Approver,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Newcomer => "newcomer",
            Role::Approver => "approver",
        }
    }
}

/// The newcomer's introduction, sent once the handshake is done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub kind: Kind,
    pub name: String,
    pub os: String,
    pub version: String,
    pub keys: PublicKeys,
}

/// The approver's answer when the person said yes and the entry is in the log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    pub account: AccountId,
    #[serde(with = "crate::keys::b64_32")]
    pub root: [u8; 32],
    pub head: Head,
    pub approver: MemberId,
}

/// The approver's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "lowercase", deny_unknown_fields)]
pub enum Answer {
    Welcome(Welcome),
    Declined,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PairError {
    /// The code was wrong, or someone came between the two sides.
    #[error("pairing failed: the code was wrong or someone interfered")]
    Failed,
    #[error("pairing message out of order")]
    OutOfOrder,
    #[error("pairing message too big")]
    TooBig,
    #[error("this pairing already failed; start again with a new code")]
    Spent,
}

enum Step {
    /// Waiting for the other side's SPAKE2 message.
    Spake(Spake2<Ed25519Group>),
    /// Approver: waiting for the Noise message 1.
    NoiseResponder(Box<snow::HandshakeState>),
    /// Newcomer: waiting for the Noise message 2.
    NoiseInitiator(Box<snow::HandshakeState>),
    Done(Box<snow::TransportState>),
    Failed,
}

/// One side of a pairing.
pub struct Pairing {
    role: Role,
    prologue: Vec<u8>,
    step: Step,
}

/// The identity both sides bind into SPAKE2 and the Noise prologue.
fn identity(server_origin: &str, channel: u16, role: Role) -> Vec<u8> {
    format!(
        "pegboard-pair-v1|{server_origin}|{channel:04}|{}",
        role.as_str()
    )
    .into_bytes()
}

fn noise_error<T>(_: T) -> PairError {
    PairError::Failed
}

impl Pairing {
    /// Starts one side; the returned bytes are its SPAKE2 message, to send right away.
    pub fn start(role: Role, server_origin: &str, code: &PairCode) -> (Pairing, Vec<u8>) {
        let pw = Password::new(code.secret);
        let a = Identity::new(&identity(server_origin, code.channel, Role::Newcomer));
        let b = Identity::new(&identity(server_origin, code.channel, Role::Approver));
        let (spake, msg) = match role {
            Role::Newcomer => Spake2::<Ed25519Group>::start_a(&pw, &a, &b),
            Role::Approver => Spake2::<Ed25519Group>::start_b(&pw, &a, &b),
        };
        let prologue = format!("pegboard-pair-v1|{server_origin}|{:04}", code.channel).into_bytes();
        (
            Pairing {
                role,
                prologue,
                step: Step::Spake(spake),
            },
            msg,
        )
    }

    pub fn role(&self) -> Role {
        self.role
    }

    /// Whether the handshake is done and sealed messages may flow.
    pub fn is_ready(&self) -> bool {
        matches!(self.step, Step::Done(_))
    }

    fn fail<T>(&mut self, e: PairError) -> Result<T, PairError> {
        self.step = Step::Failed;
        Err(e)
    }

    /// Takes the other side's next handshake message; returns the message to send back, if
    /// there is one.
    pub fn receive(&mut self, msg: &[u8]) -> Result<Option<Vec<u8>>, PairError> {
        if msg.len() > MAX_PAIR_MESSAGE {
            return self.fail(PairError::TooBig);
        }
        match std::mem::replace(&mut self.step, Step::Failed) {
            Step::Failed => Err(PairError::Spent),
            Step::Done(_) => Err(PairError::OutOfOrder),
            Step::Spake(spake) => {
                let key = match spake.finish(msg) {
                    Ok(k) => Zeroizing::new(k),
                    Err(_) => return self.fail(PairError::Failed),
                };
                let mut psk = Zeroizing::new([0u8; 32]);
                hkdf::Hkdf::<sha2::Sha256>::new(None, &key)
                    .expand(PSK_INFO, &mut psk[..])
                    .expect("32 bytes is a valid HKDF length");
                let builder = snow::Builder::new(NOISE.parse().expect("a valid Noise pattern"))
                    .prologue(&self.prologue)
                    .and_then(|b| b.psk(0, &psk));
                let built = match self.role {
                    Role::Newcomer => builder.and_then(|b| b.build_initiator()),
                    Role::Approver => builder.and_then(|b| b.build_responder()),
                };
                let Ok(mut hs) = built else {
                    return self.fail(PairError::Failed);
                };
                match self.role {
                    Role::Newcomer => {
                        let mut out = vec![0u8; 256];
                        let n = match hs.write_message(&[], &mut out) {
                            Ok(n) => n,
                            Err(e) => return self.fail(noise_error(e)),
                        };
                        out.truncate(n);
                        self.step = Step::NoiseInitiator(Box::new(hs));
                        Ok(Some(out))
                    }
                    Role::Approver => {
                        self.step = Step::NoiseResponder(Box::new(hs));
                        Ok(None)
                    }
                }
            }
            Step::NoiseResponder(mut hs) => {
                let mut buf = vec![0u8; MAX_PAIR_MESSAGE];
                if hs.read_message(msg, &mut buf).is_err() {
                    return self.fail(PairError::Failed);
                }
                let mut out = vec![0u8; 256];
                let n = match hs.write_message(&[], &mut out) {
                    Ok(n) => n,
                    Err(e) => return self.fail(noise_error(e)),
                };
                out.truncate(n);
                match hs.into_transport_mode() {
                    Ok(t) => self.step = Step::Done(Box::new(t)),
                    Err(e) => return self.fail(noise_error(e)),
                }
                Ok(Some(out))
            }
            Step::NoiseInitiator(mut hs) => {
                let mut buf = vec![0u8; MAX_PAIR_MESSAGE];
                if hs.read_message(msg, &mut buf).is_err() {
                    return self.fail(PairError::Failed);
                }
                match hs.into_transport_mode() {
                    Ok(t) => self.step = Step::Done(Box::new(t)),
                    Err(e) => return self.fail(noise_error(e)),
                }
                Ok(None)
            }
        }
    }

    /// Seals `payload` for the other side (after the handshake).
    pub fn send_sealed(&mut self, payload: &[u8]) -> Result<Vec<u8>, PairError> {
        if payload.len() > MAX_PAIR_MESSAGE - 16 {
            return self.fail(PairError::TooBig);
        }
        match &mut self.step {
            Step::Failed => Err(PairError::Spent),
            Step::Done(t) => {
                let mut out = vec![0u8; payload.len() + 16];
                match t.write_message(payload, &mut out) {
                    Ok(n) => {
                        out.truncate(n);
                        Ok(out)
                    }
                    Err(_) => self.fail(PairError::Failed),
                }
            }
            _ => self.fail(PairError::OutOfOrder),
        }
    }

    /// Opens a sealed message from the other side. A replayed, reordered, swapped or altered
    /// message fails, and that ends the pairing.
    pub fn open_sealed(&mut self, msg: &[u8]) -> Result<Vec<u8>, PairError> {
        if msg.len() > MAX_PAIR_MESSAGE {
            return self.fail(PairError::TooBig);
        }
        match &mut self.step {
            Step::Failed => Err(PairError::Spent),
            Step::Done(t) => {
                let mut out = vec![0u8; msg.len()];
                match t.read_message(msg, &mut out) {
                    Ok(n) => {
                        out.truncate(n);
                        Ok(out)
                    }
                    Err(_) => self.fail(PairError::Failed),
                }
            }
            _ => self.fail(PairError::OutOfOrder),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::MemberKeys;

    const SERVER: &str = "https://pegboard.example.invalid";

    /// Runs the handshake between two sides; Err if it fails anywhere.
    fn handshake(
        n: &mut Pairing,
        nmsg: Vec<u8>,
        a: &mut Pairing,
        amsg: Vec<u8>,
    ) -> Result<(), PairError> {
        // Both SPAKE2 messages cross.
        let n1 = n
            .receive(&amsg)?
            .expect("the newcomer sends Noise message 1");
        assert!(a.receive(&nmsg)?.is_none());
        let a2 = a.receive(&n1)?.expect("the approver answers");
        assert!(n.receive(&a2)?.is_none());
        Ok(())
    }

    fn pair_with(
        ncode: &PairCode,
        acode: &PairCode,
        nserver: &str,
        aserver: &str,
    ) -> (Pairing, Pairing, Result<(), PairError>) {
        let (mut n, nmsg) = Pairing::start(Role::Newcomer, nserver, ncode);
        let (mut a, amsg) = Pairing::start(Role::Approver, aserver, acode);
        let r = handshake(&mut n, nmsg, &mut a, amsg);
        (n, a, r)
    }

    fn hello() -> Hello {
        Hello {
            kind: Kind::Relay,
            name: "office-mac".into(),
            os: "macos-arm64".into(),
            version: "0.1.0-dev".into(),
            keys: MemberKeys::generate().public(),
        }
    }

    #[test]
    fn same_code_pairs_and_exchanges_hello_and_welcome() {
        let code = PairCode::new(4821);
        let typed = PairCode::parse(&code.display().to_lowercase()).unwrap();
        let (mut n, mut a, r) = pair_with(&code, &typed, SERVER, SERVER);
        r.unwrap();
        assert!(n.is_ready() && a.is_ready());
        let h = hello();
        let sealed = n.send_sealed(&serde_json::to_vec(&h).unwrap()).unwrap();
        // The sealed bytes do not show the hello.
        assert!(!String::from_utf8_lossy(&sealed).contains("office-mac"));
        let got: Hello = serde_json::from_slice(&a.open_sealed(&sealed).unwrap()).unwrap();
        assert_eq!(got, h);
        let w = Answer::Welcome(Welcome {
            account: AccountId::of_root(&[1; 32]),
            root: [2; 32],
            head: Head {
                seq: 3,
                hash: [4; 32],
            },
            approver: MemberId::of(Kind::Device, &[5; 32]),
        });
        let sealed = a.send_sealed(&serde_json::to_vec(&w).unwrap()).unwrap();
        let got: Answer = serde_json::from_slice(&n.open_sealed(&sealed).unwrap()).unwrap();
        assert_eq!(got, w);
        let declined = serde_json::to_string(&Answer::Declined).unwrap();
        assert_eq!(declined, r#"{"answer":"declined"}"#);
    }

    #[test]
    fn wrong_secret_fails_at_the_noise_handshake() {
        let code = PairCode::new(4821);
        let mut wrong = code.clone();
        wrong.secret[3] ^= 1;
        let (mut n, mut a, r) = pair_with(&code, &wrong, SERVER, SERVER);
        assert_eq!(r, Err(PairError::Failed));
        // Nothing is sealed after that, on either side.
        assert!(n.send_sealed(b"x").is_err());
        assert!(a.send_sealed(b"x").is_err());
    }

    #[test]
    fn different_server_origin_or_channel_fails() {
        let code = PairCode::new(4821);
        let (_, _, r) = pair_with(&code, &code, SERVER, "https://other.example.invalid");
        assert_eq!(r, Err(PairError::Failed));
        let mut other = code.clone();
        other.channel = 4822;
        let (_, _, r) = pair_with(&code, &other, SERVER, SERVER);
        assert_eq!(r, Err(PairError::Failed));
    }

    #[test]
    fn man_in_the_middle_with_its_own_codes_fails() {
        // The server does not know the code: it pairs with each side using its own guess.
        let real = PairCode::new(4821);
        let guess = PairCode::new(4821);
        assert_ne!(real.display(), guess.display());
        let (mut n, nmsg) = Pairing::start(Role::Newcomer, SERVER, &real);
        let (mut a, amsg) = Pairing::start(Role::Approver, SERVER, &real);
        let (mut mitm_a, mitm_amsg) = Pairing::start(Role::Approver, SERVER, &guess);
        let (mut mitm_n, mitm_nmsg) = Pairing::start(Role::Newcomer, SERVER, &guess);
        assert_eq!(
            handshake(&mut n, nmsg, &mut mitm_a, mitm_amsg),
            Err(PairError::Failed)
        );
        assert_eq!(
            handshake(&mut mitm_n, mitm_nmsg, &mut a, amsg),
            Err(PairError::Failed)
        );
    }

    #[test]
    fn failed_pairing_cannot_be_retried() {
        let code = PairCode::new(1);
        let mut wrong = code.clone();
        wrong.secret[1] ^= 4;
        let (mut n, mut a, r) = pair_with(&code, &wrong, SERVER, SERVER);
        assert!(r.is_err());
        // The approver saw the failure; the newcomer learns it from the next message (or the
        // server closing the channel). After that, both are spent.
        assert_eq!(a.receive(b"anything"), Err(PairError::Spent));
        assert_eq!(n.receive(b"anything"), Err(PairError::Failed));
        for p in [&mut n, &mut a] {
            assert_eq!(p.receive(b"anything"), Err(PairError::Spent));
            assert_eq!(p.send_sealed(b"x"), Err(PairError::Spent));
            assert_eq!(p.open_sealed(b"x"), Err(PairError::Spent));
            assert!(!p.is_ready());
        }
    }

    #[test]
    fn messages_out_of_order_are_rejected() {
        let code = PairCode::new(7);
        // Sealing before the handshake.
        let (mut n, _) = Pairing::start(Role::Newcomer, SERVER, &code);
        assert_eq!(n.send_sealed(b"x"), Err(PairError::OutOfOrder));
        assert_eq!(n.receive(b"x"), Err(PairError::Spent));
        // The newcomer's own SPAKE2 message sent back to it (a reflection).
        let (mut n, nmsg) = Pairing::start(Role::Newcomer, SERVER, &code);
        assert_eq!(n.receive(&nmsg), Err(PairError::Failed));
        // Noise message 1 given to the approver before its SPAKE2 message.
        let (mut n, nmsg) = Pairing::start(Role::Newcomer, SERVER, &code);
        let (mut a, amsg) = Pairing::start(Role::Approver, SERVER, &code);
        let n1 = n.receive(&amsg).unwrap().unwrap();
        assert!(a.receive(&n1).is_err());
        let _ = nmsg;
        // A handshake message after the handshake.
        let (mut n, mut a, r) = pair_with(&code, &code, SERVER, SERVER);
        r.unwrap();
        assert_eq!(n.receive(b"x"), Err(PairError::OutOfOrder));
        assert_eq!(a.receive(b"x"), Err(PairError::OutOfOrder));
        // Too big.
        let (mut n, _) = Pairing::start(Role::Newcomer, SERVER, &code);
        assert_eq!(
            n.receive(&vec![0; MAX_PAIR_MESSAGE + 1]),
            Err(PairError::TooBig)
        );
    }

    #[test]
    fn code_parse_fixes_lookalikes_and_rejects_bad() {
        let c = PairCode::parse("4821-K7QM2X").unwrap();
        assert_eq!(c.channel, 4821);
        assert_eq!(c.display(), "4821-K7QM2X");
        assert_eq!(PairCode::parse(" 4821-k7qm2x ").unwrap(), c);
        // O → 0, I and L → 1.
        assert_eq!(
            PairCode::parse("0001-OOIILL").unwrap().display(),
            "0001-001111"
        );
        assert_eq!(
            PairCode::parse("0001-0O1Il1").unwrap(),
            PairCode::parse("0001-001111").unwrap()
        );
        assert_eq!(
            PairCode::parse("4821-K7QMZX").unwrap().display(),
            "4821-K7QMZX"
        );
        for bad in [
            "4821K7QM2X",
            "482-K7QM2X",
            "48211-K7QM2X",
            "4821-K7QM2",
            "4821-K7QM2XX",
            "4821-K7QM2U",
            "4821-K7QM2!",
            "abcd-K7QM2X",
            "",
            "-",
            "4821-",
            "４８２１-K7QM2X",
            "4821-K7QM2X-1",
        ] {
            assert_eq!(PairCode::parse(bad), None, "{bad:?}");
        }
        // Debug hides the secret.
        assert!(!format!("{c:?}").contains("K7QM2X"));
    }

    #[test]
    fn code_secret_has_30_bits_from_the_os_rng() {
        let mut seen = std::collections::HashSet::new();
        let mut high = 0u32;
        for _ in 0..2000 {
            let c = PairCode::new(9999);
            let v = c.secret_value();
            assert!(v < 1 << 30);
            high |= v;
            seen.insert(v);
            assert_eq!(PairCode::parse(&c.display()).unwrap(), c);
            assert_eq!(c.display().len(), 11);
        }
        // Every one of the 30 bits shows up, and no repeats in 2000 draws (p of a repeat ≈ 2e-3).
        assert_eq!(high, (1 << 30) - 1);
        assert!(seen.len() >= 1998);
    }

    #[test]
    fn sealed_messages_cannot_be_replayed_or_swapped() {
        let code = PairCode::new(42);
        // Replayed.
        let (mut n, mut a, r) = pair_with(&code, &code, SERVER, SERVER);
        r.unwrap();
        let m1 = n.send_sealed(b"one").unwrap();
        assert_eq!(a.open_sealed(&m1).unwrap(), b"one");
        assert_eq!(a.open_sealed(&m1), Err(PairError::Failed));
        // Reordered.
        let (mut n, mut a, r) = pair_with(&code, &code, SERVER, SERVER);
        r.unwrap();
        let m1 = n.send_sealed(b"one").unwrap();
        let m2 = n.send_sealed(b"two").unwrap();
        assert_eq!(a.open_sealed(&m2), Err(PairError::Failed));
        let _ = m1;
        // Reflected back to its sender.
        let (mut n, _a, r) = pair_with(&code, &code, SERVER, SERVER);
        r.unwrap();
        let m1 = n.send_sealed(b"one").unwrap();
        assert_eq!(n.open_sealed(&m1), Err(PairError::Failed));
        // Altered.
        let (mut n, mut a, r) = pair_with(&code, &code, SERVER, SERVER);
        r.unwrap();
        let mut m1 = n.send_sealed(b"one").unwrap();
        m1[0] ^= 1;
        assert_eq!(a.open_sealed(&m1), Err(PairError::Failed));
        // From another pairing with the same code.
        let (mut n1, _a1, r) = pair_with(&code, &code, SERVER, SERVER);
        r.unwrap();
        let (_n2, mut a2, r) = pair_with(&code, &code, SERVER, SERVER);
        r.unwrap();
        let m = n1.send_sealed(b"one").unwrap();
        assert_eq!(a2.open_sealed(&m), Err(PairError::Failed));
    }
}
