//! Tunnel frames (phase 4 design, "터널"): one WebSocket binary message is one frame.
//!
//! Server ↔ relay: `[u8 kind][u32 stream, big-endian][content]`, many streams on one
//! connection. Server ↔ client: `[u8 kind][content]`, one stream per connection. The
//! content of `DATA` is one Noise message the server cannot read; the rest is small JSON.

use crate::id::MemberId;
use serde::{Deserialize, Serialize};

/// A frame's largest size: a Noise message and the header.
pub const MAX_FRAME: usize = crate::channel::MAX_RECORD + 5;
const MAX_JSON: usize = 4096;

const OPEN: u8 = 1;
const ACCEPT: u8 = 2;
const REFUSE: u8 = 3;
const DATA: u8 = 4;
const CLOSE: u8 = 5;
const NOTICE: u8 = 6;
const STATUS: u8 = 7;
const PING: u8 = 8;
const PONG: u8 = 9;

/// What the server tells a relay outside any stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "notice", rename_all = "camelCase", deny_unknown_fields)]
pub enum Notice {
    /// The account log has a new entry.
    #[serde(rename = "log.updated")]
    LogUpdated { seq: u64 },
    /// This relay was removed from the account.
    #[serde(rename = "relay.removed")]
    RelayRemoved,
}

/// A frame between the server and a relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayFrame {
    /// Server → relay: a client wants a stream. The server's word: the relay uses it only to
    /// refuse early, never to trust.
    Open {
        stream: u32,
        device: MemberId,
        channel: String,
    },
    Accept {
        stream: u32,
    },
    Refuse {
        stream: u32,
        reason: String,
    },
    Data {
        stream: u32,
        bytes: Vec<u8>,
    },
    Close {
        stream: u32,
        reason: String,
    },
    Notice(Notice),
    /// Relay → server, once on connecting.
    Status {
        version: String,
        os: String,
    },
    Ping,
    Pong,
}

/// A frame between the server and a client (one stream per connection).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientFrame {
    Data(Vec<u8>),
    Close { reason: String },
    Ping,
    Pong,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    #[error("a malformed tunnel frame")]
    Malformed,
    #[error("a tunnel frame is too big")]
    TooBig,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenJson {
    device: MemberId,
    channel: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReasonJson {
    reason: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusJson {
    version: String,
    os: String,
}

/// A reason: 1 to 64 characters of `a-z`, `0-9`, `_` and `.`.
pub fn is_reason(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

fn short_text(s: &str) -> bool {
    s.len() <= 64 && !s.chars().any(char::is_control)
}

fn json<'a, T: Deserialize<'a>>(b: &'a [u8]) -> Result<T, FrameError> {
    if b.len() > MAX_JSON {
        return Err(FrameError::TooBig);
    }
    serde_json::from_slice(b).map_err(|_| FrameError::Malformed)
}

fn reason(b: &[u8]) -> Result<String, FrameError> {
    let r: ReasonJson = json(b)?;
    if !is_reason(&r.reason) {
        return Err(FrameError::Malformed);
    }
    Ok(r.reason)
}

fn with_header(kind: u8, stream: u32, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(5 + body.len());
    v.push(kind);
    v.extend_from_slice(&stream.to_be_bytes());
    v.extend_from_slice(body);
    v
}

fn to_json<T: Serialize>(t: &T) -> Vec<u8> {
    serde_json::to_vec(t).expect("a frame serialises")
}

impl RelayFrame {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            RelayFrame::Open {
                stream,
                device,
                channel,
            } => with_header(
                OPEN,
                *stream,
                &to_json(&OpenJson {
                    device: device.clone(),
                    channel: channel.clone(),
                }),
            ),
            RelayFrame::Accept { stream } => with_header(ACCEPT, *stream, &[]),
            RelayFrame::Refuse { stream, reason } => with_header(
                REFUSE,
                *stream,
                &to_json(&ReasonJson {
                    reason: reason.clone(),
                }),
            ),
            RelayFrame::Data { stream, bytes } => with_header(DATA, *stream, bytes),
            RelayFrame::Close { stream, reason } => with_header(
                CLOSE,
                *stream,
                &to_json(&ReasonJson {
                    reason: reason.clone(),
                }),
            ),
            RelayFrame::Notice(n) => with_header(NOTICE, 0, &to_json(n)),
            RelayFrame::Status { version, os } => with_header(
                STATUS,
                0,
                &to_json(&StatusJson {
                    version: version.clone(),
                    os: os.clone(),
                }),
            ),
            RelayFrame::Ping => with_header(PING, 0, &[]),
            RelayFrame::Pong => with_header(PONG, 0, &[]),
        }
    }

    pub fn decode(b: &[u8]) -> Result<RelayFrame, FrameError> {
        if b.len() > MAX_FRAME {
            return Err(FrameError::TooBig);
        }
        if b.len() < 5 {
            return Err(FrameError::Malformed);
        }
        let kind = b[0];
        let stream = u32::from_be_bytes([b[1], b[2], b[3], b[4]]);
        let body = &b[5..];
        let empty = |f: RelayFrame| {
            if body.is_empty() {
                Ok(f)
            } else {
                Err(FrameError::Malformed)
            }
        };
        let no_stream = |f: Result<RelayFrame, FrameError>| {
            if stream == 0 {
                f
            } else {
                Err(FrameError::Malformed)
            }
        };
        match kind {
            OPEN => {
                let o: OpenJson = json(body)?;
                if !is_reason(&o.channel) {
                    return Err(FrameError::Malformed);
                }
                Ok(RelayFrame::Open {
                    stream,
                    device: o.device,
                    channel: o.channel,
                })
            }
            ACCEPT => empty(RelayFrame::Accept { stream }),
            REFUSE => Ok(RelayFrame::Refuse {
                stream,
                reason: reason(body)?,
            }),
            DATA => Ok(RelayFrame::Data {
                stream,
                bytes: body.to_vec(),
            }),
            CLOSE => Ok(RelayFrame::Close {
                stream,
                reason: reason(body)?,
            }),
            NOTICE => no_stream(json(body).map(RelayFrame::Notice)),
            STATUS => no_stream({
                let s: StatusJson = json(body)?;
                if short_text(&s.version) && short_text(&s.os) {
                    Ok(RelayFrame::Status {
                        version: s.version,
                        os: s.os,
                    })
                } else {
                    Err(FrameError::Malformed)
                }
            }),
            PING => no_stream(empty(RelayFrame::Ping)),
            PONG => no_stream(empty(RelayFrame::Pong)),
            _ => Err(FrameError::Malformed),
        }
    }
}

impl ClientFrame {
    pub fn encode(&self) -> Vec<u8> {
        let (kind, body) = match self {
            ClientFrame::Data(b) => (DATA, b.clone()),
            ClientFrame::Close { reason } => (
                CLOSE,
                to_json(&ReasonJson {
                    reason: reason.clone(),
                }),
            ),
            ClientFrame::Ping => (PING, Vec::new()),
            ClientFrame::Pong => (PONG, Vec::new()),
        };
        let mut v = Vec::with_capacity(1 + body.len());
        v.push(kind);
        v.extend_from_slice(&body);
        v
    }

    pub fn decode(b: &[u8]) -> Result<ClientFrame, FrameError> {
        if b.len() > MAX_FRAME {
            return Err(FrameError::TooBig);
        }
        let (&kind, body) = b.split_first().ok_or(FrameError::Malformed)?;
        match kind {
            DATA => Ok(ClientFrame::Data(body.to_vec())),
            CLOSE => Ok(ClientFrame::Close {
                reason: reason(body)?,
            }),
            PING if body.is_empty() => Ok(ClientFrame::Ping),
            PONG if body.is_empty() => Ok(ClientFrame::Pong),
            _ => Err(FrameError::Malformed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Kind;
    use proptest::prelude::*;

    fn all_relay_frames() -> Vec<RelayFrame> {
        let device = MemberId::of(Kind::Device, &[1; 32]);
        vec![
            RelayFrame::Open {
                stream: 7,
                device,
                channel: "core".into(),
            },
            RelayFrame::Accept { stream: 7 },
            RelayFrame::Refuse {
                stream: 7,
                reason: "not_allowed".into(),
            },
            RelayFrame::Data {
                stream: u32::MAX,
                bytes: vec![0, 1, 2, 255],
            },
            RelayFrame::Data {
                stream: 1,
                bytes: vec![],
            },
            RelayFrame::Close {
                stream: 3,
                reason: "relay_disconnected".into(),
            },
            RelayFrame::Notice(Notice::LogUpdated { seq: 12 }),
            RelayFrame::Notice(Notice::RelayRemoved),
            RelayFrame::Status {
                version: "0.1.0-dev".into(),
                os: "macos-arm64".into(),
            },
            RelayFrame::Ping,
            RelayFrame::Pong,
        ]
    }

    #[test]
    fn frame_roundtrip() {
        for f in all_relay_frames() {
            assert_eq!(RelayFrame::decode(&f.encode()), Ok(f.clone()), "{f:?}");
        }
        for f in [
            ClientFrame::Data(vec![9; 100]),
            ClientFrame::Data(vec![]),
            ClientFrame::Close {
                reason: "overflow".into(),
            },
            ClientFrame::Ping,
            ClientFrame::Pong,
        ] {
            assert_eq!(ClientFrame::decode(&f.encode()), Ok(f.clone()), "{f:?}");
        }
        let n = RelayFrame::Notice(Notice::LogUpdated { seq: 3 }).encode();
        assert_eq!(&n[5..], br#"{"notice":"log.updated","seq":3}"#);
        // A big data frame is fine up to one Noise message.
        let big = RelayFrame::Data {
            stream: 1,
            bytes: vec![0; crate::channel::MAX_RECORD],
        };
        assert!(RelayFrame::decode(&big.encode()).is_ok());
        let mut too_big = big.encode();
        too_big.push(0);
        assert_eq!(RelayFrame::decode(&too_big), Err(FrameError::TooBig));
    }

    #[test]
    fn frames_refuse_bad_forms() {
        let bad: Vec<Vec<u8>> = vec![
            vec![],
            vec![OPEN, 0, 0, 0],
            vec![0, 0, 0, 0, 0],
            vec![42, 0, 0, 0, 1],
            with_header(PING, 1, &[]),
            with_header(PING, 0, b"x"),
            with_header(ACCEPT, 1, b"x"),
            with_header(REFUSE, 1, br#"{"reason":"Not Allowed"}"#),
            with_header(REFUSE, 1, br#"{"reason":"x","extra":1}"#),
            with_header(NOTICE, 0, br#"{"notice":"shell"}"#),
            with_header(NOTICE, 2, br#"{"notice":"relay.removed"}"#),
            with_header(OPEN, 1, br#"{"device":"d_bad","channel":"core"}"#),
            with_header(STATUS, 0, br#"{"version":"1\n","os":"x"}"#),
        ];
        for b in bad {
            assert!(RelayFrame::decode(&b).is_err(), "{b:?}");
        }
        assert!(ClientFrame::decode(&[]).is_err());
        assert!(ClientFrame::decode(&[PING, 1]).is_err());
        assert!(ClientFrame::decode(&[OPEN]).is_err());
    }

    proptest! {
        #[test]
        fn frame_decode_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let _ = RelayFrame::decode(&bytes);
            let _ = ClientFrame::decode(&bytes);
        }

        #[test]
        fn frame_decode_never_panics_on_known_kinds(kind in 1u8..10, stream in any::<u32>(), body in proptest::collection::vec(any::<u8>(), 0..200)) {
            let b = with_header(kind, stream, &body);
            let _ = RelayFrame::decode(&b);
            let mut c = vec![kind];
            c.extend_from_slice(&body);
            let _ = ClientFrame::decode(&c);
        }
    }
}
