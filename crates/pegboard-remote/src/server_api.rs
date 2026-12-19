//! The server's HTTP API as a member uses it (phase 4 design, "서버"): a key-signed token (cached in
//! a 0600 file until a minute before it expires, dropped on a 401), the account log, presence
//! and the pairing sockets.

use crate::error::RemoteError;
use crate::net::{self, Origin, Ws};
use pegboard_tunnel::log::{Head, SignedEntry};
use pegboard_tunnel::{Kind, MemberId, MemberKeys};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// The purpose server-auth signatures are bound to (the server's `AUTH_PURPOSE`).
pub const AUTH_PURPOSE: &str = "pegboard-auth-v1";

/// A test hook: a CA file to trust besides the OS's (development and test builds only).
pub const TEST_SERVER_CA_ENV: &str = "PEGBOARD_TEST_SERVER_CA";

/// A relay as the server saw it (the server's word: never a name or a key).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub relay: MemberId,
    pub online: bool,
    pub last_seen: String,
    pub version: String,
    pub os: String,
}

#[derive(Serialize, Deserialize)]
struct CachedToken {
    token: String,
    expires: i64,
}

pub struct ServerApi {
    pub origin: Origin,
    cfg: Arc<rustls::ClientConfig>,
    keys: MemberKeys,
    pub me: MemberId,
    cache: Option<PathBuf>,
    token: std::sync::Mutex<Option<(String, i64)>>,
    /// The head this member verified: a "removed" answer brings only the entries after it.
    pub known: std::sync::Mutex<Option<u64>>,
    /// When this member last told the server its log rules, and last tried to.
    reported: std::sync::Mutex<Reported>,
}

fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

/// The TLS configuration for a server: the OS's roots, a CA file if the member keeps one, and
/// the test CA in development and test builds.
pub fn tls_for(
    ca_file: Option<&std::path::Path>,
) -> Result<Arc<rustls::ClientConfig>, RemoteError> {
    let mut pem = Vec::new();
    if let Some(p) = ca_file {
        pem.extend(std::fs::read(p).map_err(|e| RemoteError::io("reading the CA file", e))?);
    }
    if let Some(p) = pegboard_core::testenv::var(TEST_SERVER_CA_ENV) {
        if let Ok(b) = std::fs::read(p) {
            pem.push(b'\n');
            pem.extend(b);
        }
    }
    Ok(net::client_config(if pem.is_empty() {
        None
    } else {
        Some(&pem)
    })?)
}

/// The JSON of an error answer.
fn server_error(status: u16, body: &[u8]) -> RemoteError {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    if status == 401 && v["error"]["code"] == "member_removed" {
        let entries = serde_json::from_value(v["log"]["entries"].clone()).unwrap_or_default();
        return RemoteError::Removed { entries };
    }
    RemoteError::Server {
        status,
        code: v["error"]["code"].as_str().unwrap_or("http").to_owned(),
        message: v["error"]["message"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(200)
            .collect(),
    }
}

/// The schedule of the log-rules report.
#[derive(Default, Debug)]
pub struct Reported {
    ok: Option<std::time::Instant>,
    tried: Option<std::time::Instant>,
}

/// Again after a successful report.
pub const REPORT_EVERY: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
/// Again after a failed one.
pub const REPORT_RETRY: std::time::Duration = std::time::Duration::from_secs(30);

impl Reported {
    pub fn due(&self, now: std::time::Instant) -> bool {
        match (self.ok, self.tried) {
            (_, Some(t)) if self.ok != Some(t) && now.duration_since(t) < REPORT_RETRY => false,
            (Some(ok), _) => now.duration_since(ok) >= REPORT_EVERY,
            _ => true,
        }
    }

    pub fn done(&mut self, now: std::time::Instant, ok: bool) {
        self.tried = Some(now);
        if ok {
            self.ok = Some(now);
        }
    }
}

impl ServerApi {
    pub fn new(
        origin: Origin,
        cfg: Arc<rustls::ClientConfig>,
        keys: MemberKeys,
        kind: Kind,
        cache: Option<PathBuf>,
    ) -> ServerApi {
        let me = MemberId::of(kind, &keys.public().ed25519);
        ServerApi {
            origin,
            cfg,
            keys,
            me,
            cache,
            token: std::sync::Mutex::new(None),
            known: std::sync::Mutex::new(None),
            reported: std::sync::Mutex::new(Reported::default()),
        }
    }

    pub fn keys(&self) -> &MemberKeys {
        &self.keys
    }

    pub fn tls(&self) -> &Arc<rustls::ClientConfig> {
        &self.cfg
    }

    async fn raw(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Result<(u16, Vec<u8>), RemoteError> {
        Ok(net::request(
            &self.cfg,
            &self.origin,
            method,
            path,
            token,
            body.map(|b| serde_json::to_vec(&b).expect("json")),
        )
        .await?)
    }

    /// An unauthenticated call; the JSON answer or the server's error.
    pub async fn call_open(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, RemoteError> {
        let (st, b) = self.raw(method, path, None, body).await?;
        if st != 200 {
            return Err(server_error(st, &b));
        }
        serde_json::from_slice(&b)
            .map_err(|_| RemoteError::Other("the server's answer is not JSON".into()))
    }

    fn cached(&self) -> Option<String> {
        let limit = now() + 60;
        if let Some((t, exp)) = self.token.lock().unwrap().clone() {
            if exp > limit {
                return Some(t);
            }
        }
        let path = self.cache.as_ref()?;
        let c: CachedToken = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        (c.expires > limit).then(|| {
            *self.token.lock().unwrap() = Some((c.token.clone(), c.expires));
            c.token
        })
    }

    /// Forgets the cached token (after a 401).
    pub fn drop_token(&self) {
        *self.token.lock().unwrap() = None;
        if let Some(p) = &self.cache {
            let _ = std::fs::remove_file(p);
        }
    }

    /// A token: the cached one, or a new one from a signed challenge.
    pub async fn token(&self) -> Result<String, RemoteError> {
        if let Some(t) = self.cached() {
            return Ok(t);
        }
        let c = self
            .call_open(
                "POST",
                "/v1/auth/challenge",
                Some(json!({ "member": self.me })),
            )
            .await?;
        let nonce: [u8; 32] = c["nonce"]
            .as_str()
            .and_then(pegboard_tunnel::unb64::<32>)
            .ok_or_else(|| RemoteError::Other("the server's challenge is malformed".into()))?;
        let mut msg = Vec::new();
        msg.extend_from_slice(self.origin.url().as_bytes());
        msg.push(0);
        msg.extend_from_slice(self.me.as_str().as_bytes());
        msg.push(0);
        msg.extend_from_slice(&nonce);
        let sig = self.keys.sign(AUTH_PURPOSE, &msg);
        let t = self
            .call_open(
                "POST",
                "/v1/auth/token",
                Some({
                    let mut b = json!({ "member": self.me, "nonce": c["nonce"], "sig": pegboard_tunnel::b64(&sig) });
                    if let Some(k) = *self.known.lock().unwrap() {
                        b["known"] = k.into();
                    }
                    b
                }),
            )
            .await?;
        let token = t["token"]
            .as_str()
            .ok_or_else(|| RemoteError::Other("no token".into()))?
            .to_owned();
        let expires = now() + t["expiresIn"].as_i64().unwrap_or(0);
        *self.token.lock().unwrap() = Some((token.clone(), expires));
        if let Some(p) = &self.cache {
            let c = CachedToken {
                token: token.clone(),
                expires,
            };
            crate::state::write_private(p, &serde_json::to_vec(&c).expect("json"))?;
        }
        Ok(token)
    }

    /// An authenticated call; on a 401 the token is dropped and the call made once more.
    pub async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, RemoteError> {
        for attempt in 0..2 {
            let token = self.token().await?;
            let (st, b) = self.raw(method, path, Some(&token), body.clone()).await?;
            if st == 401 && attempt == 0 {
                self.drop_token();
                continue;
            }
            if st != 200 {
                return Err(server_error(st, &b));
            }
            return serde_json::from_slice(&b)
                .map_err(|_| RemoteError::Other("the server's answer is not JSON".into()));
        }
        unreachable!("the loop returns")
    }

    /// The whole account log and the server's head.
    pub async fn log(&self) -> Result<(Vec<SignedEntry>, Head), RemoteError> {
        // Every member reads the log; that is when it tells the server which rules it runs
        // (phase 5 design S3): at first, again a day later (the server forgets a week-old
        // report), and after a failure once a retry interval has passed.
        let due = self.reported.lock().unwrap().due(std::time::Instant::now());
        if due {
            let ok = self.report_features().await.is_ok();
            self.reported
                .lock()
                .unwrap()
                .done(std::time::Instant::now(), ok);
        }
        let v = self.call("GET", "/v1/log", None).await?;
        let entries: Vec<SignedEntry> = serde_json::from_value(v["entries"].clone())
            .map_err(|_| RemoteError::Other("the server's log is malformed".into()))?;
        let head: Head = serde_json::from_value(v["head"].clone())
            .map_err(|_| RemoteError::Other("the server's log is malformed".into()))?;
        Ok((entries, head))
    }

    /// Posts an entry; `Ok(None)` on a conflict (the log moved on: fetch and sign again).
    pub async fn append(&self, e: &SignedEntry) -> Result<Option<u64>, RemoteError> {
        let body =
            json!({ "entry": pegboard_tunnel::b64(&e.entry), "sig": pegboard_tunnel::b64(&e.sig) });
        match self.call("POST", "/v1/log", Some(body)).await {
            Ok(v) => Ok(v["seq"].as_u64()),
            Err(RemoteError::Server { status: 409, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Tells the server the log rules this member runs.
    pub async fn report_features(&self) -> Result<(), RemoteError> {
        self.call(
            "POST",
            "/v1/features",
            Some(json!({ "logFeatures": pegboard_tunnel::log::LOG_FEATURES })),
        )
        .await
        .map(|_| ())
    }

    /// What each alive member last reported. A server without the route gives nothing,
    /// which the version gate reads as "every member on phase 4".
    pub async fn features(&self) -> Result<Vec<pegboard_tunnel::log::Presence>, RemoteError> {
        let v = match self.call("GET", "/v1/features", None).await {
            Ok(v) => v,
            Err(RemoteError::Server { status: 404, .. }) => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let rows = v
            .as_array()
            .ok_or_else(|| RemoteError::Other("the server's features are malformed".into()))?;
        let mut out = Vec::new();
        for r in rows {
            let (Some(m), Some(f)) = (
                r["member"].as_str().and_then(MemberId::parse),
                r["logFeatures"].as_u64(),
            ) else {
                return Err(RemoteError::Other(
                    "the server's features are malformed".into(),
                ));
            };
            out.push(pegboard_tunnel::log::Presence {
                member: m,
                log_features: u32::try_from(f).unwrap_or(0),
            });
        }
        Ok(out)
    }

    pub async fn presence(&self) -> Result<Vec<Presence>, RemoteError> {
        let v = self.call("GET", "/v1/presence", None).await?;
        serde_json::from_value(v)
            .map_err(|_| RemoteError::Other("the server's presence is malformed".into()))
    }

    /// The approver's pairing socket.
    pub async fn pair_approver(&self, channel: u16) -> Result<Ws, RemoteError> {
        let token = self.token().await?;
        Ok(net::websocket(
            &self.cfg,
            &self.origin,
            &format!("/v1/pair/{channel:04}?role=approver"),
            Some(&token),
        )
        .await?)
    }

    /// A stream to a relay of this account.
    pub async fn tunnel_client(&self, relay: &MemberId) -> Result<Ws, RemoteError> {
        let token = self.token().await?;
        net::websocket(
            &self.cfg,
            &self.origin,
            &format!("/v1/tunnel/client?relay={relay}"),
            Some(&token),
        )
        .await
        .map_err(|e| match &e {
            net::NetError::Http(m) if m.contains("404") => RemoteError::Relay(
                pegboard_protocol::codes::RELAY_UNKNOWN,
                "the server knows no such relay in this account".into(),
            ),
            net::NetError::Http(m) if m.contains("503") => RemoteError::Relay(
                pegboard_protocol::codes::RELAY_OFFLINE,
                "the relay is not connected to the server".into(),
            ),
            net::NetError::Http(m) if m.contains("429") => RemoteError::Relay(
                pegboard_protocol::codes::RELAY_REFUSED,
                "too many streams are open".into(),
            ),
            _ => RemoteError::Net(e),
        })
    }

    /// The relay's one connection.
    pub async fn tunnel_relay(&self) -> Result<Ws, RemoteError> {
        let token = self.token().await?;
        Ok(net::websocket(&self.cfg, &self.origin, "/v1/tunnel/relay", Some(&token)).await?)
    }
}

/// Opens a pairing channel (no account needed): the channel and the newcomer's ticket.
pub async fn pair_open(
    cfg: &Arc<rustls::ClientConfig>,
    origin: &Origin,
) -> Result<(u16, String, Ws), RemoteError> {
    let (st, b) = net::request(cfg, origin, "POST", "/v1/pair", None, Some(b"{}".to_vec())).await?;
    if st != 200 {
        return Err(server_error(st, &b));
    }
    let v: Value =
        serde_json::from_slice(&b).map_err(|_| RemoteError::Other("bad pairing answer".into()))?;
    let channel = v["channel"]
        .as_u64()
        .filter(|c| *c < 10_000)
        .ok_or_else(|| RemoteError::Other("bad pairing answer".into()))? as u16;
    let ticket = v["ticket"]
        .as_str()
        .ok_or_else(|| RemoteError::Other("bad pairing answer".into()))?
        .to_owned();
    let ws = net::websocket(
        cfg,
        origin,
        &format!("/v1/pair/{channel:04}?role=newcomer"),
        Some(&ticket),
    )
    .await?;
    Ok((channel, ticket, ws))
}

#[cfg(test)]
mod report_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Review of 6329eae, 1: only a success stops the report; a failure is tried again
    /// after `REPORT_RETRY`; a success again after `REPORT_EVERY`.
    #[test]
    fn the_rules_report_is_retried_until_it_succeeds() {
        let t0 = Instant::now();
        let mut r = Reported::default();
        assert!(r.due(t0));
        r.done(t0, false);
        assert!(!r.due(t0 + Duration::from_secs(1)));
        assert!(r.due(t0 + REPORT_RETRY));
        let t1 = t0 + REPORT_RETRY;
        r.done(t1, true);
        assert!(!r.due(t1 + REPORT_RETRY));
        assert!(!r.due(t1 + REPORT_EVERY - Duration::from_secs(1)));
        assert!(r.due(t1 + REPORT_EVERY));
        // A failure after a success is retried too.
        let t2 = t1 + REPORT_EVERY;
        r.done(t2, false);
        assert!(!r.due(t2 + Duration::from_secs(1)));
        assert!(r.due(t2 + REPORT_RETRY));
    }
}
