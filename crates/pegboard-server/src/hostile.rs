//! Test-only hooks that make this server misbehave (task 15): the end-to-end checks must
//! hold against a server an attacker controls. Compiled only with the `hostile-test`
//! feature, which no shipped build enables.

use pegboard_tunnel::log::SignedEntry;
use pegboard_tunnel::MemberId;
use std::sync::Mutex;

#[derive(Default)]
pub struct Hostile {
    /// OPEN names this device instead of the token's.
    pub open_device: Mutex<Option<MemberId>>,
    /// Flip a bit in every DATA frame from a client.
    pub flip_bits: Mutex<bool>,
    /// After this many DATA frames from a client, send this forged frame to the relay too.
    pub inject_after: Mutex<Option<(usize, Vec<u8>)>>,
    /// Every DATA payload a client sent, as the server saw it.
    pub seen_from_clients: Mutex<Vec<Vec<u8>>>,
    /// `GET /v1/log` returns this instead (to everyone).
    pub log_override: Mutex<Option<Vec<SignedEntry>>>,
    /// `GET /v1/log` gives this member only the entries up to this sequence number.
    pub hide_tail: Mutex<Option<(MemberId, u64)>>,
    /// Flip a byte of every pairing message.
    pub pair_tamper: Mutex<bool>,
    /// A removed member keeps its sockets and streams (the server hides the removal).
    pub no_kick: Mutex<bool>,
    /// `POST /v1/auth/token` tells this member it was removed (with no log to show it).
    pub say_removed: Mutex<Option<MemberId>>,
    /// A client stream's upgrade never happens (after the stream is registered).
    pub fail_upgrade: Mutex<bool>,
    /// Extra presence rows: (relay, version).
    pub presence_lie: Mutex<Vec<(MemberId, String)>>,
    /// `GET /v1/features` answers this instead: `Err(status)` or a body.
    pub features_lie: Mutex<Option<Result<serde_json::Value, u16>>>,
    /// `GET /v1/blobs/settings` answers these bytes instead (to everyone).
    pub blob_override: Mutex<Option<Vec<u8>>>,
    /// `GET /v1/blobs/settings` fails with a server error.
    pub blob_fail: Mutex<bool>,
    /// No per-device stream limit (the relay must keep its own).
    pub no_device_limit: Mutex<bool>,
}

impl Hostile {
    /// What the server does to a client's DATA payload; the frames to send the relay.
    pub fn client_data(&self, mut bytes: Vec<u8>) -> Vec<Vec<u8>> {
        let n = {
            let mut seen = self.seen_from_clients.lock().unwrap();
            seen.push(bytes.clone());
            seen.len()
        };
        if *self.flip_bits.lock().unwrap() {
            if let Some(b) = bytes.last_mut() {
                *b ^= 0x01;
            }
        }
        let mut out = vec![bytes];
        if let Some((after, forged)) = self.inject_after.lock().unwrap().clone() {
            if n == after {
                out.push(forged);
            }
        }
        out
    }
}
