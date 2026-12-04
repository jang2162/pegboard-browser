//! A member on this machine for the tests: its own home and a file key store.
#![allow(dead_code)]

use pegboard_remote::account::{self, ApproveRequest, ApproveUi, Approved};
use pegboard_remote::keystore::FileStore;
use pegboard_remote::state::{self, RemoteState};
use pegboard_testkit::TestServer;
use pegboard_tunnel::Kind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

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
