//! `pegboard-server` (phase 4 design, "서버", K14): accounts, key-signed tokens, the account log, the
//! pairing rendezvous and the tunnel broker. It connects members and keeps the log; it
//! cannot sign log entries, read pairing codes or open the end-to-end channel.

pub mod admin;
pub mod auth;
pub mod blobs;
#[cfg(feature = "hostile-test")]
pub mod hostile;
pub mod http;
pub mod limits;
pub mod pair;
pub mod store;
pub mod tls;
pub mod tunnel;

use pegboard_tunnel::log::State;
use pegboard_tunnel::MemberId;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use tokio::net::TcpListener;

/// How long a token lives.
pub const TOKEN_SECS: i64 = 900;
/// How long an auth challenge lives.
pub const CHALLENGE_SECS: i64 = 60;
/// How long a bootstrap code lives.
pub const BOOTSTRAP_SECS: i64 = 24 * 3600;
/// How long audit rows are kept.
pub const AUDIT_DAYS: i64 = 90;
const MAX_CHALLENGES: usize = 10_000;
/// TCP connections served at once.
pub const MAX_CONNECTIONS: usize = 4096;

/// The server's clock: the system clock plus an offset the tests can move.
#[derive(Default)]
pub struct Clock {
    offset: AtomicI64,
}

impl Clock {
    pub fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc() + time::Duration::seconds(self.offset.load(Ordering::Relaxed))
    }

    pub fn unix(&self) -> i64 {
        self.now().unix_timestamp()
    }

    pub fn unix_f(&self) -> f64 {
        let n = self.now();
        n.unix_timestamp() as f64 + n.nanosecond() as f64 / 1e9
    }

    /// Moves the clock forward (tests).
    pub fn advance(&self, secs: i64) {
        self.offset.fetch_add(secs, Ordering::Relaxed);
    }
}

pub struct Config {
    /// `https://host[:port]`: what signatures and pairing identities bind.
    pub public_url: String,
    /// Believe `X-Forwarded-For` (behind a proxy).
    pub trust_proxy: bool,
    pub timings: Timings,
}

/// Times the tunnel and pairing use (phase 4 design, "만드는 쪽에 맡긴 것과 정한 값"); the tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timings {
    /// How often the server pings a WebSocket.
    pub ping: std::time::Duration,
    /// A WebSocket that sends nothing for this long is dropped.
    pub dead: std::time::Duration,
    /// How long a client stream waits for the relay's ACCEPT.
    pub accept: std::time::Duration,
    /// How long a pairing channel lives, in seconds.
    pub pair_secs: i64,
}

impl Default for Timings {
    fn default() -> Self {
        Timings {
            ping: std::time::Duration::from_secs(20),
            dead: std::time::Duration::from_secs(60),
            accept: std::time::Duration::from_secs(10),
            pair_secs: 600,
        }
    }
}

/// Where the server's log lines go (stderr in the binary; captured in tests).
pub type LogSink = Box<dyn Fn(&str) + Send + Sync>;

pub struct App {
    pub cfg: Config,
    pub store: Mutex<store::Store>,
    pub clock: Clock,
    pub limits: limits::Limits,
    pub hub: tunnel::Hub,
    pub pairs: pair::Rendezvous,
    /// Test-only misbehaviour (the `hostile-test` feature).
    #[cfg(feature = "hostile-test")]
    pub hostile: hostile::Hostile,
    challenges: Mutex<HashMap<[u8; 32], (MemberId, i64)>>,
    states: Mutex<HashMap<i64, State>>,
    sink: LogSink,
}

impl App {
    pub fn new(cfg: Config, store: store::Store, sink: LogSink) -> Arc<App> {
        Arc::new(App {
            cfg,
            store: Mutex::new(store),
            clock: Clock::default(),
            limits: limits::Limits::default(),
            hub: tunnel::Hub::default(),
            pairs: pair::Rendezvous::default(),
            #[cfg(feature = "hostile-test")]
            hostile: hostile::Hostile::default(),
            challenges: Mutex::new(HashMap::new()),
            states: Mutex::new(HashMap::new()),
            sink,
        })
    }

    /// One log line. Never pass a secret here.
    pub fn log(&self, msg: &str) {
        (self.sink)(msg)
    }

    /// Writes an audit row (and logs a failure to write it).
    pub fn audit(
        &self,
        account: Option<i64>,
        member: Option<&MemberId>,
        ip: &str,
        event: &str,
        detail: serde_json::Value,
    ) {
        let r = self.store.lock().unwrap().audit(
            self.clock.unix(),
            account,
            member.map(|m| m.as_str()),
            ip,
            event,
            &detail.to_string(),
        );
        if let Err(e) = r {
            self.log(&format!("audit write failed: {e}"));
        }
    }

    /// The verified state of an account's log (`None` when it has none yet).
    pub fn state(&self, account: i64) -> Result<Option<State>, String> {
        if let Some(s) = self.states.lock().unwrap().get(&account) {
            return Ok(Some(s.clone()));
        }
        // Read, replayed and cached under the store lock, which appends hold while they
        // cache theirs: an older replay never replaces a newer state (security review I-4).
        let store = self.store.lock().unwrap();
        if let Some(s) = self.states.lock().unwrap().get(&account) {
            return Ok(Some(s.clone()));
        }
        let entries = store.log(account, None).map_err(|e| e.to_string())?;
        let Some(first) = entries.first() else {
            return Ok(None);
        };
        let root = pegboard_tunnel::log::claimed_root(first).map_err(|e| e.to_string())?;
        let st = pegboard_tunnel::log::replay(&root, &entries).map_err(|e| {
            self.log(&format!(
                "account {account}: its log fails verification: {e}"
            ));
            e.to_string()
        })?;
        self.states.lock().unwrap().insert(account, st.clone());
        drop(store);
        Ok(Some(st))
    }

    /// The cached state's last `settings.set` (`None`: not cached). Called with the store
    /// lock held, as appends set the cache under it.
    pub fn cached_settings(
        &self,
        account: i64,
    ) -> Option<Option<pegboard_tunnel::log::SettingsRef>> {
        self.states
            .lock()
            .unwrap()
            .get(&account)
            .map(|s| s.settings().copied())
    }

    fn set_state(&self, account: i64, st: State) {
        self.states.lock().unwrap().insert(account, st);
    }

    /// Forgets the cached state of an account (admin changes).
    pub fn forget_state(&self, account: i64) {
        self.states.lock().unwrap().remove(&account);
    }

    fn challenge_add(&self, nonce: [u8; 32], member: MemberId) -> bool {
        let now = self.clock.unix();
        let mut c = self.challenges.lock().unwrap();
        if c.len() >= MAX_CHALLENGES {
            c.retain(|_, (_, exp)| *exp > now);
            if c.len() >= MAX_CHALLENGES {
                return false;
            }
        }
        c.insert(nonce, (member, now + CHALLENGE_SECS));
        true
    }

    /// Takes a challenge out (single use): the member it was for, if it is still live.
    fn challenge_take(&self, nonce: &[u8; 32]) -> Option<MemberId> {
        let now = self.clock.unix();
        let (m, exp) = self.challenges.lock().unwrap().remove(nonce)?;
        (exp > now).then_some(m)
    }

    /// Test-only (`hostile-test`): the server hides removals: a removed member keeps its
    /// tokens, sockets and streams, and may open new ones.
    /// Whether a device's streams are limited (`MAX_PER_DEVICE`); a hostile test lifts it.
    pub fn limits_device_streams(&self) -> bool {
        #[cfg(feature = "hostile-test")]
        if *self.hostile.no_device_limit.lock().unwrap() {
            return false;
        }
        true
    }

    pub fn hides_removals(&self) -> bool {
        #[cfg(feature = "hostile-test")]
        if *self.hostile.no_kick.lock().unwrap() {
            return true;
        }
        false
    }

    /// A removed member loses its tokens, sockets and streams at once (phase 4 design, "서버").
    pub fn kick(&self, account: i64, member: &MemberId, ip: &str) {
        if self.hides_removals() {
            return;
        }
        let _ = self
            .store
            .lock()
            .unwrap()
            .tokens_drop_member(account, member);
        self.hub.kick(account, member);
        self.pairs.kick(account, member);
        self.audit(
            Some(account),
            Some(member),
            ip,
            "member.kicked",
            serde_json::json!({}),
        );
    }

    /// Periodic clean-up: expired tokens, challenges and old audit rows; idle limiter keys.
    pub fn maintain(&self) {
        let now = self.clock.unix();
        {
            let s = self.store.lock().unwrap();
            let _ = s.tokens_purge(now);
            let _ = s.audit_purge(now - AUDIT_DAYS * 86400);
        }
        self.challenges
            .lock()
            .unwrap()
            .retain(|_, (_, exp)| *exp > now);
        let nf = self.clock.unix_f();
        self.limits.pair_open.prune(nf);
        self.limits.challenge.prune(nf);
        self.limits.log_append.prune(nf);
        self.limits.auth_failures.prune(now);
        self.pairs.expire(now);
    }
}

/// The peer's socket address, put on each request by the accept loop.
#[derive(Clone, Copy, Debug)]
pub struct Peer(pub SocketAddr);

/// Serves `app` on `listener`, with TLS when `tls` is given (else plain HTTP for a proxy).
pub async fn serve(app: Arc<App>, listener: TcpListener, tls: Option<Arc<tls::Tls>>) {
    use hyper_util::rt::{TokioExecutor, TokioIo};
    use hyper_util::service::TowerToHyperService;
    let router = http::router(app.clone());
    {
        let app = app.clone();
        tokio::spawn(async move {
            let mut t = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                t.tick().await;
                app.maintain();
            }
        });
    }
    // Connections at once; one more waits (then closes when its peer gives up).
    let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok((tcp, addr)) = listener.accept().await else {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            continue;
        };
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            drop(tcp);
            continue;
        };
        let _ = tcp.set_nodelay(true);
        let svc = router.clone().layer(axum::Extension(Peer(addr)));
        let tls = tls.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let svc = TowerToHyperService::new(svc);
            let mut builder = hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
            // A peer that sends no complete request head in time is dropped.
            builder
                .http1()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(std::time::Duration::from_secs(15));
            match tls {
                Some(tls) => {
                    let Ok(Ok(stream)) = tokio::time::timeout(
                        std::time::Duration::from_secs(15),
                        tls.acceptor().accept(tcp),
                    )
                    .await
                    else {
                        return;
                    };
                    let _ = builder
                        .serve_connection_with_upgrades(TokioIo::new(stream), svc)
                        .await;
                }
                None => {
                    let _ = builder
                        .serve_connection_with_upgrades(TokioIo::new(tcp), svc)
                        .await;
                }
            }
        });
    }
}

/// A new random secret: `n` bytes from the OS.
pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut b);
    b
}
