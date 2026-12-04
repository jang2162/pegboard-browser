//! `pegboard relay run` as its own process (task 10): it connects out and listens on no
//! port. Needs no browser.

use pegboard_remote::account;
use pegboard_remote::keystore::FileStore;
use pegboard_testkit::TestServer;
use pegboard_tunnel::{Kind, MemberId};
use std::process::{Command, Stdio};
use std::time::Duration;

struct Ui;
impl account::ApproveUi for Ui {
    fn confirm(&mut self, _: &account::ApproveRequest) -> bool {
        true
    }
    fn grant_use(&mut self, _: &str) -> bool {
        false
    }
}

fn lsof(pid: u32, what: &[&str]) -> String {
    let out = Command::new("lsof")
        .args(["-a", "-n", "-P", "-p", &pid.to_string()])
        .args(what)
        .output()
        .expect("lsof");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[tokio::test]
async fn relay_listens_on_no_port() {
    let s = TestServer::start().await;
    let ca_dir = tempfile::tempdir().unwrap();
    let ca = ca_dir.path().join("ca.pem");
    std::fs::write(&ca, &s.ca_pem).unwrap();
    // The account's first device, in this process.
    let dev = tempfile::tempdir().unwrap();
    let dev_store = FileStore::new(dev.path().join("keys"));
    let code = s.add_account("me");
    account::login_bootstrap(
        &dev.path().join("home"),
        &dev_store,
        &s.url,
        Some(&ca),
        &code,
        "laptop",
    )
    .await
    .unwrap();
    // The relay's home and key store, as the process will see them.
    let relay = tempfile::Builder::new()
        .prefix("pbr")
        .tempdir_in("/tmp")
        .unwrap();
    let home = relay.path().join("h");
    let keys = relay.path().join("k");
    let relay_store = FileStore::new(&keys);
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let mut tx = Some(tx);
    let mut show = |c: &str| {
        let _ = tx.take().unwrap().send(c.to_owned());
    };
    let (joined, approved) = tokio::join!(
        account::join(
            &home,
            &relay_store,
            Kind::Relay,
            &s.url,
            Some(&ca),
            "office-mac",
            pegboard_core::version(),
            &mut show
        ),
        async {
            account::approve(
                &dev.path().join("home"),
                &dev_store,
                &rx.await.unwrap(),
                &mut Ui,
            )
            .await
        }
    );
    let rst = joined.unwrap();
    approved.unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_pegboard"))
        .args(["relay", "run"])
        .env("PEGBOARD_HOME", &home)
        .env("PEGBOARD_TEST_HOOKS", "1")
        .env("PEGBOARD_TEST_KEYSTORE_DIR", &keys)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let id: MemberId = rst.me.clone();
    let mut online = false;
    for _ in 0..200 {
        if s.app.hub.is_online(1, &id) {
            online = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(online, "the relay process did not connect");
    let pid = child.id();
    // It has its connection out, and listens on nothing (TCP or UDP).
    assert!(
        lsof(pid, &["-iTCP", "-sTCP:ESTABLISHED"]).contains("TCP"),
        "lsof sees no connection"
    );
    let listening = lsof(pid, &["-iTCP", "-sTCP:LISTEN"]);
    assert!(listening.trim().is_empty(), "{listening}");
    let udp = lsof(pid, &["-iUDP"]);
    assert!(udp.trim().is_empty(), "{udp}");
    child.kill().unwrap();
    let _ = child.wait();
}
