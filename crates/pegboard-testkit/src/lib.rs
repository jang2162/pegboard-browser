//! An in-process `pegboard-server` on a loopback port with a fresh test CA, and small
//! helpers to talk to it. Every test gets its own temporary store.

pub mod fake;

use pegboard_remote::net::{self, Origin};
use pegboard_server::{store::Store, tls::Tls, App, Config};
use pegboard_tunnel::log::{self, Op, SignedEntry, State};
use pegboard_tunnel::{Kind, MemberId, MemberKeys};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// A test CA and a leaf for `127.0.0.1` and `localhost`.
pub struct TestCa {
    pub ca_pem: String,
    pub cert_pem: String,
    pub key_pem: String,
}

impl TestCa {
    pub fn new() -> TestCa {
        use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
        let ca_key = KeyPair::generate().unwrap();
        let mut ca_params = CertificateParams::default();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "Pegboard test CA");
        let ca = ca_params.self_signed(&ca_key).unwrap();
        let issuer = Issuer::new(ca_params, ca_key);
        let leaf_key = KeyPair::generate().unwrap();
        let leaf = CertificateParams::new(vec!["127.0.0.1".to_owned(), "localhost".to_owned()])
            .unwrap()
            .signed_by(&leaf_key, &issuer)
            .unwrap();
        TestCa {
            ca_pem: ca.pem(),
            cert_pem: leaf.pem(),
            key_pem: leaf_key.serialize_pem(),
        }
    }
}

impl Default for TestCa {
    fn default() -> Self {
        Self::new()
    }
}

pub struct TestServer {
    pub url: String,
    pub origin: Origin,
    pub ca_pem: Vec<u8>,
    pub app: Arc<App>,
    pub dir: tempfile::TempDir,
    logs: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl TestServer {
    pub async fn start() -> TestServer {
        Self::start_with(false).await
    }

    pub async fn start_with(trust_proxy: bool) -> TestServer {
        Self::start_opts(trust_proxy, pegboard_server::Timings::default()).await
    }

    pub async fn start_opts(trust_proxy: bool, timings: pegboard_server::Timings) -> TestServer {
        let ca = TestCa::new();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("https://127.0.0.1:{port}");
        let dir = tempfile::tempdir().unwrap();
        let logs = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let logs = logs.clone();
            Box::new(move |m: &str| logs.lock().unwrap().push(m.to_owned()))
        };
        let app = App::new(
            Config {
                public_url: url.clone(),
                trust_proxy,
                timings,
            },
            Store::open(dir.path()).unwrap(),
            sink,
        );
        let tls = Arc::new(Tls::from_pem(ca.cert_pem.as_bytes(), ca.key_pem.as_bytes()).unwrap());
        let task = tokio::spawn(pegboard_server::serve(app.clone(), listener, Some(tls)));
        TestServer {
            origin: Origin::parse(&url).unwrap(),
            url,
            ca_pem: ca.ca_pem.into_bytes(),
            app,
            dir,
            logs,
            task,
        }
    }

    /// Everything the server logged.
    pub fn logs(&self) -> String {
        self.logs.lock().unwrap().join("\n")
    }

    /// A new account; its bootstrap code.
    pub fn add_account(&self, name: &str) -> String {
        pegboard_server::admin::account_add(&self.app, name).unwrap()
    }

    /// The whole store as text (every table, every row), to look for secrets in.
    pub fn dump(&self) -> String {
        let s = self.app.store.lock().unwrap();
        let mut out = String::new();
        for t in ["accounts", "log", "members", "tokens", "presence", "audit"] {
            let mut st = s.conn().prepare(&format!("SELECT * FROM {t}")).unwrap();
            let n = st.column_count();
            let rows = st
                .query_map([], |r| {
                    let mut line = Vec::new();
                    for i in 0..n {
                        let v: pegboard_server::store::Value = r.get(i)?;
                        line.push(format!("{v:?}"));
                    }
                    Ok(line.join("|"))
                })
                .unwrap();
            for r in rows {
                out.push_str(&r.unwrap());
                out.push('\n');
            }
        }
        out
    }

    pub fn api(&self) -> Api {
        Api {
            cfg: net::client_config(Some(&self.ca_pem)).unwrap(),
            origin: self.origin.clone(),
        }
    }
}

/// A raw client of the server API.
#[derive(Clone)]
pub struct Api {
    pub cfg: Arc<net::ClientConfig>,
    pub origin: Origin,
}

impl Api {
    pub async fn call(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (u16, Value) {
        let (status, bytes) = net::request(
            &self.cfg,
            &self.origin,
            method,
            path,
            token,
            body.map(|b| serde_json::to_vec(&b).unwrap()),
        )
        .await
        .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub async fn get(&self, path: &str, token: Option<&str>) -> (u16, Value) {
        self.call("GET", path, token, None).await
    }

    pub async fn post(&self, path: &str, token: Option<&str>, body: Value) -> (u16, Value) {
        self.call("POST", path, token, Some(body)).await
    }

    /// Signs a challenge with `keys` for the member `id`; the HTTP answer.
    pub async fn token_for(&self, keys: &MemberKeys, id: &MemberId, origin: &str) -> (u16, Value) {
        self.token_for_known(keys, id, origin, None).await
    }

    /// `token_for`, naming the head the member knows.
    pub async fn token_for_known(
        &self,
        keys: &MemberKeys,
        id: &MemberId,
        origin: &str,
        known: Option<u64>,
    ) -> (u16, Value) {
        let (s, c) = self
            .post("/v1/auth/challenge", None, json!({ "member": id }))
            .await;
        assert_eq!(s, 200, "{c}");
        let nonce: [u8; 32] = pegboard_tunnel::unb64(c["nonce"].as_str().unwrap()).unwrap();
        let msg = pegboard_server::auth::auth_message(origin, id, &nonce);
        let sig = keys.sign(pegboard_server::auth::AUTH_PURPOSE, &msg);
        let mut body =
            json!({ "member": id, "nonce": c["nonce"], "sig": pegboard_tunnel::b64(&sig) });
        if let Some(k) = known {
            body["known"] = k.into();
        }
        self.post("/v1/auth/token", None, body).await
    }

    /// A token for a member (panics if refused).
    pub async fn login(&self, keys: &MemberKeys, kind: Kind) -> String {
        let id = MemberId::of(kind, &keys.public().ed25519);
        let (s, v) = self.token_for(keys, &id, &self.origin.url()).await;
        assert_eq!(s, 200, "{v}");
        v["token"].as_str().unwrap().to_owned()
    }

    /// Bootstraps an account with `keys` as its root device; the verified state.
    pub async fn bootstrap(
        &self,
        code: &str,
        keys: &MemberKeys,
        name: &str,
    ) -> (State, Vec<SignedEntry>) {
        let root = log::build(
            None,
            keys,
            Op::Root {
                member: log::NewMember::new(Kind::Device, name, "macos-arm64", keys.public()),
            },
            time::OffsetDateTime::now_utc(),
        );
        let (s, v) = self
            .post("/v1/bootstrap", None, entry_json(&root, Some(code)))
            .await;
        assert_eq!(s, 200, "{v}");
        let st = log::replay(&keys.public().ed25519, std::slice::from_ref(&root)).unwrap();
        (st, vec![root])
    }

    /// Posts the next entry; the HTTP answer.
    pub async fn append(&self, token: &str, e: &SignedEntry) -> (u16, Value) {
        self.post("/v1/log", Some(token), entry_json(e, None)).await
    }

    /// The account log as the server gives it.
    pub async fn log(&self, token: &str) -> Vec<SignedEntry> {
        let (s, v) = self.get("/v1/log", Some(token)).await;
        assert_eq!(s, 200, "{v}");
        serde_json::from_value(v["entries"].clone()).unwrap()
    }
}

/// `{entry, sig}` (and `code` for a bootstrap).
pub fn entry_json(e: &SignedEntry, code: Option<&str>) -> Value {
    let mut v =
        json!({ "entry": pegboard_tunnel::b64(&e.entry), "sig": pegboard_tunnel::b64(&e.sig) });
    if let Some(c) = code {
        v["code"] = json!(c);
    }
    v
}

/// An account with a root device: its keys, token, state and log.
pub struct Account {
    pub root: MemberKeys,
    pub token: String,
    pub st: State,
    pub log: Vec<SignedEntry>,
}

impl Account {
    pub async fn new(server: &TestServer, name: &str) -> Account {
        let api = server.api();
        let code = server.add_account(name);
        let root = MemberKeys::generate();
        let (st, log) = api.bootstrap(&code, &root, "laptop").await;
        let token = api.login(&root, Kind::Device).await;
        Account {
            root,
            token,
            st,
            log,
        }
    }

    pub fn root_id(&self) -> MemberId {
        MemberId::of(Kind::Device, &self.root.public().ed25519)
    }

    /// Adds an entry signed by `by` (the root when `None`) through the server.
    pub async fn add(
        &mut self,
        api: &Api,
        by: Option<(&MemberKeys, &str)>,
        op: Op,
    ) -> (u16, Value) {
        let (keys, token) = by.unwrap_or((&self.root, &self.token));
        let e = log::build(Some(&self.st), keys, op, time::OffsetDateTime::now_utc());
        let r = api.append(token, &e).await;
        if r.0 == 200 {
            self.st.apply(&e).unwrap();
            self.log.push(e);
        }
        r
    }

    /// Adds a member (a device or a relay) as the root; its keys.
    pub async fn add_member(&mut self, api: &Api, kind: Kind, name: &str) -> MemberKeys {
        let k = MemberKeys::generate();
        let m = log::NewMember::new(kind, name, "macos-arm64", k.public());
        let op = match kind {
            Kind::Device => Op::DeviceAdd { member: m },
            Kind::Relay => Op::RelayAdd { member: m },
        };
        let (s, v) = self.add(api, None, op).await;
        assert_eq!(s, 200, "{v}");
        k
    }
}

/// Seconds to wait for a frame in the tests.
pub const WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// A WebSocket used raw by a test (a relay, a client or a pairing side).
pub struct RawWs {
    pub ws: net::Ws,
}

impl RawWs {
    pub async fn connect(
        api: &Api,
        path: &str,
        bearer: Option<&str>,
    ) -> Result<RawWs, net::NetError> {
        Ok(RawWs {
            ws: net::websocket(&api.cfg, &api.origin, path, bearer).await?,
        })
    }

    pub async fn send(&mut self, b: Vec<u8>) {
        use futures_util::SinkExt;
        self.ws
            .send(tokio_tungstenite::tungstenite::Message::Binary(b.into()))
            .await
            .unwrap();
    }

    /// The next binary or text message; `None` when the socket closes (or after `WAIT`).
    pub async fn recv(&mut self) -> Option<tokio_tungstenite::tungstenite::Message> {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::Message;
        loop {
            match tokio::time::timeout(WAIT, self.ws.next()).await {
                Ok(Some(Ok(m @ (Message::Binary(_) | Message::Text(_))))) => return Some(m),
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)))) => continue,
                _ => return None,
            }
        }
    }

    pub async fn recv_bin(&mut self) -> Option<Vec<u8>> {
        loop {
            match self.recv().await? {
                tokio_tungstenite::tungstenite::Message::Binary(b) => return Some(b.to_vec()),
                _ => continue,
            }
        }
    }

    pub async fn send_relay(&mut self, f: pegboard_tunnel::frame::RelayFrame) {
        self.send(f.encode()).await
    }

    pub async fn recv_relay(&mut self) -> Option<pegboard_tunnel::frame::RelayFrame> {
        let b = self.recv_bin().await?;
        Some(pegboard_tunnel::frame::RelayFrame::decode(&b).unwrap())
    }

    pub async fn send_client(&mut self, f: pegboard_tunnel::frame::ClientFrame) {
        self.send(f.encode()).await
    }

    pub async fn recv_client(&mut self) -> Option<pegboard_tunnel::frame::ClientFrame> {
        let b = self.recv_bin().await?;
        Some(pegboard_tunnel::frame::ClientFrame::decode(&b).unwrap())
    }

    /// Whether the server closed this socket within `WAIT`.
    pub async fn closed(&mut self) -> bool {
        self.recv().await.is_none()
    }
}
