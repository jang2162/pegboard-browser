//! The end-to-end channel (design 6.6, K1, K2): Noise `IK_25519_ChaChaPoly_BLAKE2s` between
//! a client device (the initiator, which knows the relay's static key from the verified log)
//! and a relay (which learns the device's true static key from the handshake). The server
//! carries the handshake and the records and sees neither the plain text nor who asked
//! (the device's identity travels encrypted).
//!
//! After the handshake every application message (a core API JSON-RPC line on the `core`
//! channel) is cut into records: one Noise transport message each, the plain text starting
//! with one header byte (`0x00` last piece, `0x01` more pieces follow, `0x10` a flow-control
//! credit, only on the `screen` channel). A message is at most 16 MiB.
//!
//! Sans-I/O; any error is final for the session.

use crate::id::MemberId;
use crate::keys::MemberKeys;
use crate::log::{Head, Level};
use serde::{Deserialize, Serialize};

const NOISE: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"pegboard-tunnel-v1";
/// The largest application message.
pub const MAX_MESSAGE: usize = 16 << 20;
/// The largest Noise message (and so record).
pub const MAX_RECORD: usize = 65535;
const TAG: usize = 16;
/// The most application bytes in one record (a Noise message less its tag and the header).
pub const MAX_PIECE: usize = MAX_RECORD - TAG - 1;
const HEAD_LAST: u8 = 0x00;
const HEAD_MORE: u8 = 0x01;
const HEAD_CREDIT: u8 = 0x10;
const MAX_HANDSHAKE_PAYLOAD: usize = 4096;

/// The channels a stream can carry (phase 5 design 6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Core,
    Recording,
    Screen,
    Confirm,
    Credential,
    Admin,
}

impl Channel {
    pub const ALL: [Channel; 6] = [
        Channel::Core,
        Channel::Recording,
        Channel::Screen,
        Channel::Confirm,
        Channel::Credential,
        Channel::Admin,
    ];

    pub fn parse(s: &str) -> Result<Channel, ChannelError> {
        Channel::ALL
            .into_iter()
            .find(|c| c.as_str() == s)
            .ok_or(ChannelError::Malformed)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Core => "core",
            Channel::Recording => "recording",
            Channel::Screen => "screen",
            Channel::Confirm => "confirm",
            Channel::Credential => "credential",
            Channel::Admin => "admin",
        }
    }

    /// The levels a device must hold on the relay to open this channel (all of them).
    pub fn required(self) -> &'static [Level] {
        match self {
            Channel::Core => &[Level::Use],
            Channel::Recording => &[Level::RecordingRead],
            Channel::Screen => &[Level::ScreenView],
            Channel::Confirm => &[Level::Confirm],
            Channel::Credential => &[Level::CredentialProvide, Level::ScreenView],
            Channel::Admin => &[Level::Manage],
        }
    }

    /// Whether `levels` allow this channel.
    pub fn allowed(self, levels: &[Level]) -> bool {
        self.required().iter().all(|l| levels.contains(l))
    }

    /// The levels the relay names in its accept on this channel: on `core` only the ones a
    /// phase 4 device can read (use, manage), so that a newer relay never sends an old
    /// device a value it refuses (review of task 2, I3); on a phase 5 channel only the ones
    /// that channel needs.
    pub fn accept_levels(self, held: &[Level]) -> Vec<Level> {
        held.iter()
            .copied()
            .filter(|l| match self {
                Channel::Core => !l.is_phase5(),
                _ => self.required().contains(l),
            })
            .collect()
    }

    /// Whether flow-control credit records belong on this channel (only the screen's).
    pub fn has_credit(self) -> bool {
        self == Channel::Screen
    }
}

/// What a record opened into.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    /// A whole application message.
    Message(Vec<u8>),
    /// A piece of a longer message; more records follow.
    Partial,
    /// Flow-control credit: the peer will take this many more messages.
    Credit(u32),
}

/// The first handshake message's payload. It is encrypted, but a relay key that leaks later
/// would open it, so it holds no secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenPayload {
    pub v: u8,
    pub channel: Channel,
    pub device: MemberId,
    pub head: Head,
    pub client: String,
}

/// The same, with the channel still a string, so a reserved one gets its own error.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOpen {
    v: u8,
    channel: String,
    device: MemberId,
    head: Head,
    client: String,
}

/// The relay's answer in the second handshake message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptPayload {
    pub v: u8,
    pub relay: MemberId,
    pub version: String,
    pub levels: Vec<Level>,
    /// The relay's verified log head: a device ahead of it brings the missing entries.
    pub head: Head,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChannelError {
    #[error("the end-to-end handshake failed")]
    Handshake,
    #[error("the relay is not the one this device expected")]
    WrongRelay,
    #[error("a malformed end-to-end message")]
    Malformed,
    #[error("an end-to-end record failed to decrypt")]
    Decrypt,
    #[error("a message is over 16 MiB")]
    TooBig,
    #[error("a flow-control record on a channel without flow control")]
    Credit,
    #[error("this end-to-end session already failed")]
    Spent,
}

/// The device's static X25519 key as the handshake proved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerStatic(pub [u8; 32]);

/// The device's side between its first message and the relay's answer.
pub struct Initiator {
    hs: Box<snow::HandshakeState>,
    relay_x25519: [u8; 32],
    channel: Channel,
}

/// The relay's side between reading the first message and answering.
pub struct Responder {
    hs: Box<snow::HandshakeState>,
    channel: Channel,
}

fn builder() -> snow::Builder<'static> {
    snow::Builder::new(NOISE.parse().expect("a valid Noise pattern"))
}

/// Starts a stream to the relay whose static key is `relay_x25519` (from the verified log).
pub fn initiate(
    me: &MemberKeys,
    relay_x25519: &[u8; 32],
    open: &OpenPayload,
) -> (Initiator, Vec<u8>) {
    let secret = me.x25519_secret();
    let mut hs = builder()
        .prologue(PROLOGUE)
        .and_then(|b| b.local_private_key(&secret[..]))
        .and_then(|b| b.remote_public_key(relay_x25519))
        .and_then(|b| b.build_initiator())
        .expect("a valid IK initiator");
    let payload = serde_json::to_vec(open).expect("an open payload serialises");
    let mut out = vec![0u8; payload.len() + 256];
    let n = hs
        .write_message(&payload, &mut out)
        .expect("the first message fits");
    out.truncate(n);
    (
        Initiator {
            hs: Box::new(hs),
            relay_x25519: *relay_x25519,
            channel: open.channel,
        },
        out,
    )
}

/// The relay reads a first message: the device's proven static key and what it asks for.
pub fn respond(
    me: &MemberKeys,
    msg1: &[u8],
) -> Result<(Responder, PeerStatic, OpenPayload), ChannelError> {
    if msg1.len() > MAX_RECORD {
        return Err(ChannelError::Malformed);
    }
    let secret = me.x25519_secret();
    let mut hs = builder()
        .prologue(PROLOGUE)
        .and_then(|b| b.local_private_key(&secret[..]))
        .and_then(|b| b.build_responder())
        .expect("a valid IK responder");
    let mut buf = vec![0u8; MAX_RECORD];
    let n = hs
        .read_message(msg1, &mut buf)
        .map_err(|_| ChannelError::Handshake)?;
    if n > MAX_HANDSHAKE_PAYLOAD {
        return Err(ChannelError::Malformed);
    }
    let raw: RawOpen = serde_json::from_slice(&buf[..n]).map_err(|_| ChannelError::Malformed)?;
    let channel = Channel::parse(&raw.channel)?;
    if raw.v != 1 {
        return Err(ChannelError::Malformed);
    }
    let peer: [u8; 32] = hs
        .get_remote_static()
        .and_then(|k| k.try_into().ok())
        .ok_or(ChannelError::Handshake)?;
    Ok((
        Responder {
            hs: Box::new(hs),
            channel,
        },
        PeerStatic(peer),
        OpenPayload {
            v: raw.v,
            channel,
            device: raw.device,
            head: raw.head,
            client: raw.client,
        },
    ))
}

impl Responder {
    /// Accepts the stream: the second message and the relay's session.
    pub fn accept(mut self, a: &AcceptPayload) -> (Session, Vec<u8>) {
        let payload = serde_json::to_vec(a).expect("an accept payload serialises");
        let mut out = vec![0u8; payload.len() + 128];
        let n = self
            .hs
            .write_message(&payload, &mut out)
            .expect("the second message fits");
        out.truncate(n);
        let t = self
            .hs
            .into_transport_mode()
            .expect("the handshake is done");
        (Session::new(t, self.channel), out)
    }
}

impl Initiator {
    /// Reads the relay's answer.
    pub fn finish(mut self, msg2: &[u8]) -> Result<(Session, AcceptPayload), ChannelError> {
        if msg2.len() > MAX_RECORD {
            return Err(ChannelError::Malformed);
        }
        let mut buf = vec![0u8; MAX_RECORD];
        let n = self
            .hs
            .read_message(msg2, &mut buf)
            .map_err(|_| ChannelError::Handshake)?;
        // IK fixes the responder's key before the first message; check it all the same.
        if self.hs.get_remote_static() != Some(&self.relay_x25519[..]) {
            return Err(ChannelError::WrongRelay);
        }
        if n > MAX_HANDSHAKE_PAYLOAD {
            return Err(ChannelError::Malformed);
        }
        let a: AcceptPayload =
            serde_json::from_slice(&buf[..n]).map_err(|_| ChannelError::Malformed)?;
        if a.v != 1 {
            return Err(ChannelError::Malformed);
        }
        let t = self
            .hs
            .into_transport_mode()
            .map_err(|_| ChannelError::Handshake)?;
        Ok((Session::new(t, self.channel), a))
    }
}

/// An open end-to-end session: seals application messages into records and opens them.
/// It is bound to the channel named inside its handshake: credit records belong to the
/// screen's alone (phase 5 design 6.3).
pub struct Session {
    t: Option<Box<snow::TransportState>>,
    partial: Vec<u8>,
    channel: Channel,
}

impl Session {
    fn new(t: snow::TransportState, channel: Channel) -> Session {
        Session {
            t: Some(Box::new(t)),
            partial: Vec::new(),
            channel,
        }
    }

    /// The channel named inside the handshake.
    pub fn channel(&self) -> Channel {
        self.channel
    }

    fn transport(&mut self) -> Result<&mut snow::TransportState, ChannelError> {
        self.t.as_deref_mut().ok_or(ChannelError::Spent)
    }

    fn fail<T>(&mut self, e: ChannelError) -> Result<T, ChannelError> {
        self.t = None;
        self.partial = Vec::new();
        Err(e)
    }

    fn record(&mut self, head: u8, piece: &[u8]) -> Result<Vec<u8>, ChannelError> {
        let mut plain = Vec::with_capacity(piece.len() + 1);
        plain.push(head);
        plain.extend_from_slice(piece);
        let mut out = vec![0u8; plain.len() + TAG];
        let t = self.transport()?;
        match t.write_message(&plain, &mut out) {
            Ok(n) => {
                out.truncate(n);
                Ok(out)
            }
            Err(_) => self.fail(ChannelError::Handshake),
        }
    }

    /// Seals one application message into records, in order.
    pub fn seal(&mut self, app_msg: &[u8]) -> Result<Vec<Vec<u8>>, ChannelError> {
        self.transport()?;
        if app_msg.len() > MAX_MESSAGE {
            return Err(ChannelError::TooBig);
        }
        let mut out = Vec::with_capacity(app_msg.len() / MAX_PIECE + 1);
        let mut pieces = app_msg.chunks(MAX_PIECE).peekable();
        if pieces.peek().is_none() {
            out.push(self.record(HEAD_LAST, &[])?);
        }
        while let Some(p) = pieces.next() {
            let head = if pieces.peek().is_some() {
                HEAD_MORE
            } else {
                HEAD_LAST
            };
            out.push(self.record(head, p)?);
        }
        Ok(out)
    }

    /// Seals a flow-control credit record; only on a channel with credit (`Channel`).
    pub fn seal_credit(&mut self, n: u32) -> Result<Vec<u8>, ChannelError> {
        if !self.channel.has_credit() {
            return Err(ChannelError::Credit);
        }
        self.record(HEAD_CREDIT, &n.to_be_bytes())
    }

    /// Opens one record: a message, a piece, or credit. A credit record on a channel
    /// without flow control ends the session (as `open`).
    pub fn open_with_credit(&mut self, record: &[u8]) -> Result<Opened, ChannelError> {
        match self.open_inner(record)? {
            Opened::Credit(_) if !self.channel.has_credit() => self.fail(ChannelError::Credit),
            o => Ok(o),
        }
    }

    /// Opens one record; returns the whole message with its last piece. A credit record is an
    /// error here (the channel has no flow control).
    pub fn open(&mut self, record: &[u8]) -> Result<Option<Vec<u8>>, ChannelError> {
        match self.open_inner(record)? {
            Opened::Message(m) => Ok(Some(m)),
            Opened::Partial => Ok(None),
            Opened::Credit(_) => self.fail(ChannelError::Credit),
        }
    }

    fn open_inner(&mut self, record: &[u8]) -> Result<Opened, ChannelError> {
        if record.len() > MAX_RECORD || record.len() <= TAG {
            return self.fail(ChannelError::Malformed);
        }
        let mut plain = vec![0u8; record.len()];
        let t = self.transport()?;
        let n = match t.read_message(record, &mut plain) {
            Ok(n) => n,
            Err(_) => return self.fail(ChannelError::Decrypt),
        };
        let (head, piece) = (plain[0], &plain[1..n]);
        match head {
            HEAD_LAST | HEAD_MORE => {}
            HEAD_CREDIT => {
                // Credit never splits a message.
                if !self.partial.is_empty() {
                    return self.fail(ChannelError::Malformed);
                }
                let Ok(b) = <[u8; 4]>::try_from(piece) else {
                    return self.fail(ChannelError::Malformed);
                };
                return Ok(Opened::Credit(u32::from_be_bytes(b)));
            }
            _ => return self.fail(ChannelError::Malformed),
        }
        if self.partial.len() + piece.len() > MAX_MESSAGE {
            return self.fail(ChannelError::TooBig);
        }
        self.partial.extend_from_slice(piece);
        if head == HEAD_LAST {
            Ok(Opened::Message(std::mem::take(&mut self.partial)))
        } else {
            Ok(Opened::Partial)
        }
    }

    #[cfg(test)]
    fn raw_record(&mut self, head: u8, piece: &[u8]) -> Vec<u8> {
        self.record(head, piece).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Kind;

    fn open_payload(dev: &MemberKeys) -> OpenPayload {
        OpenPayload {
            v: 1,
            channel: Channel::Core,
            device: MemberId::of(Kind::Device, &dev.public().ed25519),
            head: Head {
                seq: 4,
                hash: [9; 32],
            },
            client: "0.1.0-dev".into(),
        }
    }

    fn accept_payload(relay: &MemberKeys) -> AcceptPayload {
        AcceptPayload {
            v: 1,
            relay: MemberId::of(Kind::Relay, &relay.public().ed25519),
            version: "0.1.0-dev".into(),
            levels: vec![Level::Use],
            head: Head {
                seq: 2,
                hash: [3; 32],
            },
        }
    }

    fn connect(dev: &MemberKeys, relay: &MemberKeys) -> (Session, Session) {
        connect_on(dev, relay, Channel::Core)
    }

    fn connect_on(dev: &MemberKeys, relay: &MemberKeys, ch: Channel) -> (Session, Session) {
        let mut p = open_payload(dev);
        p.channel = ch;
        let (init, m1) = initiate(dev, &relay.public().x25519, &p);
        let (resp, peer, open) = respond(relay, &m1).unwrap();
        assert_eq!(peer, PeerStatic(dev.public().x25519));
        assert_eq!(open, p);
        let (rs, m2) = resp.accept(&accept_payload(relay));
        let (ds, acc) = init.finish(&m2).unwrap();
        assert_eq!(acc, accept_payload(relay));
        (ds, rs)
    }

    fn roundtrip(from: &mut Session, to: &mut Session, msg: &[u8]) -> Vec<u8> {
        let recs = from.seal(msg).unwrap();
        let mut got = None;
        for (i, r) in recs.iter().enumerate() {
            assert!(r.len() <= MAX_RECORD);
            let out = to.open(r).unwrap();
            assert_eq!(out.is_some(), i + 1 == recs.len());
            got = out;
        }
        got.unwrap()
    }

    #[test]
    fn ik_handshake_and_both_directions() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        let (mut d, mut r) = connect(&dev, &relay);
        let req = br#"{"jsonrpc":"2.0","id":1,"method":"session.list"}"#;
        assert_eq!(roundtrip(&mut d, &mut r, req), req);
        assert_eq!(roundtrip(&mut r, &mut d, b"answer"), b"answer");
        assert_eq!(roundtrip(&mut d, &mut r, b""), b"");
        // The first message does not show the device's ID in the clear.
        let (_, m1) = initiate(&dev, &relay.public().x25519, &open_payload(&dev));
        let id = MemberId::of(Kind::Device, &dev.public().ed25519);
        assert!(!String::from_utf8_lossy(&m1).contains(id.as_str()));
        assert!(!m1.windows(32).any(|w| w == dev.public().x25519));
    }

    #[test]
    fn ik_rejects_a_responder_with_another_static_key() {
        let (dev, relay, other) = (
            MemberKeys::generate(),
            MemberKeys::generate(),
            MemberKeys::generate(),
        );
        // Another key cannot read the first message at all.
        let (_, m1) = initiate(&dev, &relay.public().x25519, &open_payload(&dev));
        assert_eq!(respond(&other, &m1).err(), Some(ChannelError::Handshake));
        // An answer from a handshake with another relay does not finish this one.
        let (init, _m1) = initiate(&dev, &relay.public().x25519, &open_payload(&dev));
        let (_, m1_other) = initiate(&dev, &other.public().x25519, &open_payload(&dev));
        let (resp, _, _) = respond(&other, &m1_other).unwrap();
        let (_, m2_other) = resp.accept(&accept_payload(&other));
        assert!(init.finish(&m2_other).is_err());
    }

    #[test]
    fn responder_learns_the_true_initiator_static() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        let liar = MemberKeys::generate();
        // The device claims another device's ID in the payload: the relay sees its true key.
        let mut p = open_payload(&liar);
        p.device = MemberId::of(Kind::Device, &liar.public().ed25519);
        let (_, m1) = initiate(&dev, &relay.public().x25519, &p);
        let (_, peer, open) = respond(&relay, &m1).unwrap();
        assert_eq!(peer, PeerStatic(dev.public().x25519));
        assert_ne!(peer.0, liar.public().x25519);
        assert_eq!(open.device, p.device);
    }

    #[test]
    fn replayed_first_message_gives_a_new_session_that_cannot_read_old_records() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        let (init, m1) = initiate(&dev, &relay.public().x25519, &open_payload(&dev));
        let (resp, _, _) = respond(&relay, &m1).unwrap();
        let (mut rs, m2) = resp.accept(&accept_payload(&relay));
        let (mut ds, _) = init.finish(&m2).unwrap();
        let old = ds.seal(b"session.close").unwrap();
        assert_eq!(rs.open(&old[0]).unwrap().unwrap(), b"session.close");
        // The server replays the first message and then the old records.
        let (resp2, _, _) = respond(&relay, &m1).unwrap();
        let (mut rs2, _m2b) = resp2.accept(&accept_payload(&relay));
        assert_eq!(rs2.open(&old[0]), Err(ChannelError::Decrypt));
        // Nor does the original session take the same record twice.
        assert_eq!(rs.open(&old[0]), Err(ChannelError::Decrypt));
    }

    #[test]
    fn tampered_record_fails() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        let (mut d, mut r) = connect(&dev, &relay);
        let mut rec = d.seal(b"hello").unwrap().remove(0);
        let last = rec.len() - 1;
        rec[last] ^= 0x80;
        assert_eq!(r.open(&rec), Err(ChannelError::Decrypt));
        // The session is spent after that.
        let rec = d.seal(b"again").unwrap().remove(0);
        assert_eq!(r.open(&rec), Err(ChannelError::Spent));
        // Records swapped between directions fail.
        let (mut d, _r) = connect(&dev, &relay);
        let rec = d.seal(b"x").unwrap().remove(0);
        assert!(d.open(&rec).is_err());
        // A tampered handshake fails.
        let (init, m1) = initiate(&dev, &relay.public().x25519, &open_payload(&dev));
        let mut bad = m1.clone();
        bad[40] ^= 1;
        assert!(respond(&relay, &bad).is_err());
        let (resp, _, _) = respond(&relay, &m1).unwrap();
        let (_, mut m2) = resp.accept(&accept_payload(&relay));
        m2[5] ^= 1;
        assert!(init.finish(&m2).is_err());
    }

    #[test]
    fn records_reassemble_across_pieces() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        let (mut d, mut r) = connect(&dev, &relay);
        for len in [
            1,
            MAX_PIECE,
            MAX_PIECE + 1,
            65519,
            65520,
            3 * MAX_PIECE,
            MAX_MESSAGE,
        ] {
            let msg: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let recs = d.seal(&msg).unwrap();
            assert_eq!(recs.len(), len.div_ceil(MAX_PIECE), "{len}");
            let mut got = None;
            for rec in &recs {
                assert!(rec.len() <= MAX_RECORD);
                got = r.open(rec).unwrap();
            }
            assert_eq!(got.unwrap(), msg, "{len}");
        }
    }

    #[test]
    fn message_over_16_mib_is_refused() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        let (mut d, mut r) = connect(&dev, &relay);
        assert_eq!(d.seal(&vec![0; MAX_MESSAGE + 1]), Err(ChannelError::TooBig));
        // A sender that never ends its message: the receiver stops at 16 MiB.
        let piece = vec![7u8; MAX_PIECE];
        let mut err = None;
        for _ in 0..=(MAX_MESSAGE / MAX_PIECE + 1) {
            let rec = d.raw_record(HEAD_MORE, &piece);
            if let Err(e) = r.open(&rec) {
                err = Some(e);
                break;
            }
        }
        assert_eq!(err, Some(ChannelError::TooBig));
    }

    #[test]
    fn credit_header_is_refused_outside_the_screen_channel() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        let (mut d, mut r) = connect(&dev, &relay);
        let rec = d.raw_record(HEAD_CREDIT, &[0, 0, 1, 0]);
        assert_eq!(r.open(&rec), Err(ChannelError::Credit));
        let (mut d, mut r) = connect(&dev, &relay);
        let rec = d.raw_record(0x02, b"x");
        assert_eq!(r.open(&rec), Err(ChannelError::Malformed));
    }

    #[test]
    fn unknown_channel_names_are_refused() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        for (name, want) in [
            ("Core", ChannelError::Malformed),
            ("shell", ChannelError::Malformed),
            ("screen.input", ChannelError::Malformed),
            ("", ChannelError::Malformed),
        ] {
            let mut v = serde_json::to_value(open_payload(&dev)).unwrap();
            v["channel"] = serde_json::json!(name);
            // Build a first message with that payload by hand.
            let secret = dev.x25519_secret();
            let relay_pub = relay.public().x25519;
            let mut hs = builder()
                .prologue(PROLOGUE)
                .and_then(|b| b.local_private_key(&secret[..]))
                .and_then(|b| b.remote_public_key(&relay_pub))
                .and_then(|b| b.build_initiator())
                .unwrap();
            let payload = serde_json::to_vec(&v).unwrap();
            let mut m1 = vec![0u8; 1024];
            let n = hs.write_message(&payload, &mut m1).unwrap();
            m1.truncate(n);
            assert_eq!(respond(&relay, &m1).err(), Some(want), "{name}");
        }
        assert_eq!(Channel::parse("core"), Ok(Channel::Core));
    }

    #[test]
    fn phase5_channels_parse_and_round_trip() {
        for c in Channel::ALL {
            assert_eq!(Channel::parse(c.as_str()), Ok(c));
            let v = serde_json::to_value(c).unwrap();
            assert_eq!(v, serde_json::json!(c.as_str()));
        }
    }

    #[test]
    fn channel_requires_its_levels() {
        use Level::*;
        assert!(Channel::Core.allowed(&[Use]));
        assert!(!Channel::Core.allowed(&[Manage, ScreenView]));
        assert!(Channel::Recording.allowed(&[RecordingRead]));
        assert!(!Channel::Recording.allowed(&[Use, Manage]));
        assert!(Channel::Screen.allowed(&[ScreenView]));
        assert!(!Channel::Screen.allowed(&[ScreenInput]));
        assert!(Channel::Confirm.allowed(&[Confirm]));
        assert!(!Channel::Confirm.allowed(&[Use]));
        // Login help needs both: providing credentials and seeing the screen.
        assert!(Channel::Credential.allowed(&[CredentialProvide, ScreenView]));
        assert!(!Channel::Credential.allowed(&[CredentialProvide]));
        assert!(!Channel::Credential.allowed(&[ScreenView]));
        assert!(Channel::Admin.allowed(&[Manage]));
        assert!(!Channel::Admin.allowed(&[Use]));
        // No channel opens with no level.
        for c in Channel::ALL {
            assert!(!c.allowed(&[]), "{c:?}");
        }
    }

    #[test]
    fn credit_opens_on_a_credit_channel_and_never_splits_a_message() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        let (mut d, mut r) = connect_on(&dev, &relay, Channel::Screen);
        assert_eq!(r.channel(), Channel::Screen);
        let rec = d.seal_credit(3).unwrap();
        assert_eq!(r.open_with_credit(&rec), Ok(Opened::Credit(3)));
        let recs = d.seal(b"frame").unwrap();
        assert_eq!(
            r.open_with_credit(&recs[0]),
            Ok(Opened::Message(b"frame".to_vec()))
        );
        // A credit record between the pieces of one message is malformed.
        let more = d.raw_record(HEAD_MORE, b"half");
        assert_eq!(r.open_with_credit(&more), Ok(Opened::Partial));
        let rec = d.seal_credit(1).unwrap();
        assert_eq!(r.open_with_credit(&rec), Err(ChannelError::Malformed));
        // A credit record whose body is not four bytes is malformed.
        let (mut d, mut r) = connect_on(&dev, &relay, Channel::Screen);
        let rec = d.raw_record(HEAD_CREDIT, &[1, 2]);
        assert_eq!(r.open_with_credit(&rec), Err(ChannelError::Malformed));
        // The largest credit opens as it is (the relay caps what it adds up).
        let (mut d, mut r) = connect_on(&dev, &relay, Channel::Screen);
        let rec = d.seal_credit(u32::MAX).unwrap();
        assert_eq!(r.open_with_credit(&rec), Ok(Opened::Credit(u32::MAX)));
    }

    /// The session is bound to the channel inside its handshake: credit only on `screen`,
    /// whichever way the record is opened (phase 5 task 6).
    #[test]
    fn credit_is_bound_to_the_sessions_channel() {
        let (dev, relay) = (MemberKeys::generate(), MemberKeys::generate());
        for ch in Channel::ALL.into_iter().filter(|c| *c != Channel::Screen) {
            let (mut d, mut r) = connect_on(&dev, &relay, ch);
            assert_eq!(r.channel(), ch);
            assert_eq!(d.seal_credit(1), Err(ChannelError::Credit), "{ch:?}");
            let rec = d.raw_record(HEAD_CREDIT, &[0, 0, 0, 1]);
            assert_eq!(
                r.open_with_credit(&rec),
                Err(ChannelError::Credit),
                "{ch:?}"
            );
            // The session is spent after that.
            let rec = d.seal(b"x").unwrap().remove(0);
            assert_eq!(r.open_with_credit(&rec), Err(ChannelError::Spent), "{ch:?}");
        }
    }

    #[test]
    fn accept_on_core_names_only_phase4_levels() {
        use Level::*;
        let held = [Use, Manage, RecordingRead, ScreenView, Confirm];
        assert_eq!(Channel::Core.accept_levels(&held), vec![Use, Manage]);
        assert_eq!(Channel::Screen.accept_levels(&held), vec![ScreenView]);
        assert_eq!(
            Channel::Credential.accept_levels(&[ScreenView, CredentialProvide, Use]),
            vec![ScreenView, CredentialProvide]
        );
        // What a phase 4 device parses: only "use" and "manage".
        for l in Channel::Core.accept_levels(&Level::ALL) {
            assert!(["use", "manage"].contains(&l.as_str()));
        }
    }
}
