//! A member on this machine for the tests: its own home and a file key store.
#![allow(dead_code)]

use pegboard_core::paths::paths_in;
use pegboard_protocol::RpcError;
use pegboard_remote::account::{self, ApproveRequest, ApproveUi, Approved};
use pegboard_remote::client::Stream;
use pegboard_remote::keystore::FileStore;
use pegboard_remote::relay::filter::LocalDaemon;
use pegboard_remote::relay::run::{run, Opts};
use pegboard_remote::state::{self, RemoteState};
use pegboard_testkit::fake::Fake;
use pegboard_testkit::TestServer;
use pegboard_tunnel::log::Level;
use pegboard_tunnel::Kind;
use pegboard_tunnel::MemberId;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Member {
    pub dir: tempfile::TempDir,
    pub store: FileStore,
}

impl Member {
    pub fn new() -> Member {
        let dir = tempfile::tempdir().unwrap();
        let store = FileStore::new(dir.path().join("keys"));
        Member { dir, store }
    }

    pub fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    pub fn state(&self, kind: Kind) -> Option<RemoteState> {
        state::load(&self.home(), kind).unwrap()
    }
}

/// The server's CA in a file.
pub fn ca_file(s: &TestServer) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("ca.pem");
    std::fs::write(&p, &s.ca_pem).unwrap();
    (d, p)
}

/// An account with a root device ("laptop").
pub async fn first_device(s: &TestServer, account: &str) -> Member {
    let m = Member::new();
    let code = s.add_account(account);
    let (_d, ca) = ca_file(s);
    account::login_bootstrap(&m.home(), &m.store, &s.url, Some(&ca), &code, "laptop")
        .await
        .unwrap();
    m
}

/// A UI that answers as told and remembers what it was shown.
#[derive(Clone)]
pub struct Ui {
    pub yes: bool,
    pub grant: bool,
    pub shown: Arc<Mutex<Vec<ApproveRequest>>>,
    pub asked_grants: Arc<Mutex<Vec<String>>>,
}

impl Ui {
    pub fn new(yes: bool) -> Ui {
        Ui {
            yes,
            grant: false,
            shown: Default::default(),
            asked_grants: Default::default(),
        }
    }
}

impl ApproveUi for Ui {
    fn confirm(&mut self, req: &ApproveRequest) -> bool {
        self.shown.lock().unwrap().push(req.clone());
        self.yes
    }
    fn grant_use(&mut self, relay: &str) -> bool {
        self.asked_grants.lock().unwrap().push(relay.to_owned());
        self.grant
    }
}

/// A newcomer (`kind`, `name`) joins through `approver`; both results.
pub async fn pair(
    s: &TestServer,
    approver: &Member,
    newcomer: &Member,
    kind: Kind,
    name: &str,
    ui: &mut Ui,
) -> (
    Result<RemoteState, pegboard_remote::RemoteError>,
    Result<Approved, pegboard_remote::RemoteError>,
) {
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let mut tx = Some(tx);
    let (_d, ca) = ca_file(s);
    let home = newcomer.home();
    let join = async {
        let mut show = |code: &str| {
            if let Some(t) = tx.take() {
                let _ = t.send(code.to_owned());
            }
        };
        account::join(
            &home,
            &newcomer.store,
            kind,
            &s.url,
            Some(&ca),
            name,
            "0.1.0-dev",
            &mut show,
        )
        .await
    };
    let ahome = approver.home();
    let approve = async {
        let code = rx.await.unwrap();
        account::approve(&ahome, &approver.store, &code.to_lowercase(), ui).await
    };
    tokio::join!(join, approve)
}

pub struct Rig {
    pub s: TestServer,
    pub a: Member,
    pub relay: Member,
    pub relay_id: MemberId,
    pub fake: Arc<Fake>,
    pub task: tokio::task::JoinHandle<i32>,
    pub _daemon: tokio::task::JoinHandle<()>,
}

pub fn short_home() -> tempfile::TempDir {
    // A unix socket path must be short: a temporary directory under /tmp.
    tempfile::Builder::new()
        .prefix("pbr")
        .tempdir_in("/tmp")
        .unwrap()
}

pub async fn start_relay(
    relay: &Member,
    opts: Opts,
) -> (
    Arc<Fake>,
    tokio::task::JoinHandle<i32>,
    tokio::task::JoinHandle<()>,
) {
    let paths = paths_in(&relay.home());
    std::fs::create_dir_all(&paths.home).unwrap();
    let (fake, daemon) = pegboard_testkit::fake::serve(&paths).await;
    let keys = relay.dir.path().join("keys");
    let task = tokio::spawn(async move {
        let store = FileStore::new(keys);
        run(
            &paths,
            &store,
            Arc::new(LocalDaemon {
                paths: paths.clone(),
            }),
            opts,
        )
        .await
    });
    (fake, task, daemon)
}

impl Rig {
    pub async fn new() -> Rig {
        Self::with(
            Opts {
                check_binary: None,
                ..Opts::default()
            },
            None,
        )
        .await
    }

    pub async fn with(opts: Opts, relay_toml: Option<&str>) -> Rig {
        let s = TestServer::start().await;
        let a = first_device(&s, "me").await;
        let relay = Member::at(short_home());
        let rst = pair(
            &s,
            &a,
            &relay,
            Kind::Relay,
            "office-mac",
            &mut Ui::new(true),
        )
        .await
        .0
        .unwrap();
        if let Some(t) = relay_toml {
            std::fs::write(relay.home().join("relay.toml"), t).unwrap();
        }
        let (fake, task, daemon) = start_relay(&relay, opts).await;
        let rig = Rig {
            s,
            a,
            relay,
            relay_id: rst.me,
            fake,
            task,
            _daemon: daemon,
        };
        rig.wait_online(true).await;
        rig
    }

    pub async fn wait_online(&self, want: bool) {
        for _ in 0..200 {
            if self.s.app.hub.is_online(1, &self.relay_id) == want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!(
            "the relay is not {}",
            if want { "online" } else { "offline" }
        );
    }

    /// A device member's stream to the relay.
    pub async fn stream(&self, m: &Member) -> Result<Stream, RpcError> {
        let mut st = m.state(Kind::Device).unwrap();
        let api = account::api_for(&m.home(), &m.store, &st).unwrap();
        let (v, _) = account::sync_log(&m.home(), &api, &mut st).await.unwrap();
        Stream::open(&api, &v, st.head, &self.relay_id, pegboard_core::version()).await
    }

    /// A member's verified log and entries.
    pub async fn verified_entries(
        &self,
        m: &Member,
    ) -> (
        pegboard_tunnel::log::State,
        Vec<pegboard_tunnel::log::SignedEntry>,
    ) {
        let mut st = m.state(Kind::Device).unwrap();
        let api = account::api_for(&m.home(), &m.store, &st).unwrap();
        let (v, _, e) = account::sync_log_entries(&m.home(), &api, &mut st)
            .await
            .unwrap();
        (v, e)
    }

    /// A device member's stream showing `head` (whatever its log is), its relay key from
    /// what it verified before.
    pub async fn stream_at(
        &self,
        m: &Member,
        head: pegboard_tunnel::log::Head,
    ) -> Result<Stream, RpcError> {
        let st = m.state(Kind::Device).unwrap();
        let api = account::api_for(&m.home(), &m.store, &st).unwrap();
        let (entries, _) = api.log().await.unwrap();
        let v = pegboard_tunnel::log::replay(&st.root, &entries).unwrap();
        Stream::open(&api, &v, head, &self.relay_id, pegboard_core::version()).await
    }

    /// A device member's stream that brings the relay the log entries it lacks.
    pub async fn stream_bringing(&self, m: &Member) -> Result<Stream, RpcError> {
        let mut st = m.state(Kind::Device).unwrap();
        let api = account::api_for(&m.home(), &m.store, &st).unwrap();
        let (v, _, entries) = account::sync_log_entries(&m.home(), &api, &mut st)
            .await
            .unwrap();
        Stream::open_with(
            &api,
            &v,
            st.head,
            Some(&entries),
            &self.relay_id,
            pegboard_core::version(),
        )
        .await
    }

    /// A second device in the account, with `use` on the relay if `grant`.
    pub async fn device(&self, name: &str, grant: bool) -> Member {
        let d = Member::new();
        pair(&self.s, &self.a, &d, Kind::Device, name, &mut Ui::new(true))
            .await
            .0
            .unwrap();
        if grant {
            account::grant(
                &self.a.home(),
                &self.a.store,
                "office-mac",
                name,
                vec![Level::Use],
                true,
            )
            .await
            .unwrap();
        }
        // Let the relay take in the log change.
        tokio::time::sleep(Duration::from_millis(200)).await;
        d
    }

    pub fn audit(&self) -> String {
        std::fs::read_to_string(self.relay.home().join("relay-audit.jsonl")).unwrap_or_default()
    }
}

impl Member {
    pub fn at(dir: tempfile::TempDir) -> Member {
        let store = FileStore::new(dir.path().join("keys"));
        Member { dir, store }
    }
}
