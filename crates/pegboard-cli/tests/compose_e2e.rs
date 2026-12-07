//! The CLI against a real `docker compose` server (scripts/compose-e2e.sh starts one from a
//! fresh clone and runs this): login with the bootstrap code, a relay enrolled by pairing and
//! approved at a (pseudo) terminal, the relay as its own process with a fake daemon behind
//! it, and a remote session through the tunnel. Ignored unless a server is given:
//! PEGBOARD_E2E_URL, PEGBOARD_E2E_CA (a PEM file) and PEGBOARD_E2E_CODE.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Member {
    home: PathBuf,
    keys: PathBuf,
}

impl Member {
    fn new(root: &Path, name: &str) -> Member {
        Member {
            home: root.join(format!("{name}-h")),
            keys: root.join(format!("{name}-k")),
        }
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_pegboard"));
        c.args(args)
            .env("PEGBOARD_HOME", &self.home)
            .env("PEGBOARD_TEST_HOOKS", "1")
            .env("PEGBOARD_TEST_KEYSTORE_DIR", &self.keys)
            .env_remove("PEGBOARD_SESSION")
            .env_remove("PEGBOARD_BROWSER");
        c
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let out = self.cmd(args).stdin(Stdio::null()).output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a compose server: scripts/compose-e2e.sh"]
async fn cli_against_a_compose_server() {
    let url = std::env::var("PEGBOARD_E2E_URL").unwrap();
    let ca = std::env::var("PEGBOARD_E2E_CA").unwrap();
    let code = std::env::var("PEGBOARD_E2E_CODE").unwrap();
    // Short paths: the daemon's socket lives in the relay's home.
    let root = tempfile::Builder::new()
        .prefix("pbe")
        .tempdir_in("/tmp")
        .unwrap();
    let dev = Member::new(root.path(), "d");
    let relay = Member::new(root.path(), "r");
    std::fs::create_dir_all(&dev.home).unwrap();
    std::fs::write(
        dev.home.join("config.toml"),
        "[browser]\nkind = \"stock\"\n",
    )
    .unwrap();

    // The first device, with the server admin's bootstrap code.
    let (rc, _, err) = dev.run(&[
        "login",
        "--server",
        &url,
        "--bootstrap",
        &code,
        "--name",
        "laptop",
        "--ca-file",
        &ca,
    ]);
    assert_eq!(rc, 0, "login: {err}");
    let (rc, out, err) = dev.run(&["whoami"]);
    assert_eq!(rc, 0, "{err}");
    assert!(out.contains("laptop"), "{out}");

    // The relay enrolls by pairing; the device approves at a (pseudo) terminal.
    let mut enroll = relay
        .cmd(&[
            "relay",
            "enroll",
            "--server",
            &url,
            "--name",
            "office-mac",
            "--ca-file",
            &ca,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = enroll.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if let Some(c) = line.trim().strip_prefix("pegboard approve ") {
                let _ = tx.send(c.trim().to_owned());
            }
        }
    });
    let pair = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("a pairing code");
    // `script` gives the approval the terminal it insists on.
    let mut approve = Command::new("script");
    approve
        .args([
            "-q",
            "/dev/null",
            env!("CARGO_BIN_EXE_pegboard"),
            "approve",
            &pair,
        ])
        .env("PEGBOARD_HOME", &dev.home)
        .env("PEGBOARD_TEST_HOOKS", "1")
        .env("PEGBOARD_TEST_KEYSTORE_DIR", &dev.keys)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut approve = approve.spawn().unwrap();
    // Approve, and let it use the relay; stdin stays open until it is done.
    let mut stdin = approve.stdin.take().unwrap();
    stdin.write_all(b"y\ny\n").unwrap();
    let out = approve.wait_with_output().unwrap();
    drop(stdin);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "approve: {text}");
    assert!(text.contains("added relay office-mac"), "{text}");
    let st = enroll.wait().unwrap();
    assert!(st.success(), "enroll failed");

    // The relay as its own process, a fake daemon behind it.
    let paths = pegboard_core::paths::paths_in(&relay.home);
    let (fake, _daemon) = pegboard_testkit::fake::serve(&paths).await;
    let _relay = Kill(
        relay
            .cmd(&["relay", "run"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let (_, out, _) = dev.run(&["browser", "list", "--json"]);
        if out.contains("\"online\"") {
            break;
        }
        assert!(
            Instant::now() < until,
            "the relay did not come online: {out}"
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    // A remote session through the tunnel.
    let (rc, out, err) = dev.run(&[
        "session",
        "create",
        "--browser",
        "office-mac",
        "--name",
        "far",
    ]);
    assert_eq!(rc, 0, "{err}");
    let handle = out.lines().next().unwrap().to_owned();
    let (rc, out, err) = dev.run(&["--session", &handle, "get", "url"]);
    assert_eq!(rc, 0, "{err}");
    assert!(out.contains("ran"), "{out}");
    assert!(fake.methods().contains(&"command.exec".to_string()));
    let (rc, _, err) = dev.run(&["session", "close", &handle]);
    assert_eq!(rc, 0, "{err}");

    // Settings sync (phase 5 task 4): the device seals and logs them, the server keeps the
    // blob, the relay opens them and writes its synced file.
    use pegboard_remote::{account, keystore::FileStore, settings, state};
    let store = FileStore::new(dev.keys.clone());
    let mut st = state::require(&dev.home, pegboard_tunnel::Kind::Device).unwrap();
    let api = account::api_for(&dev.home, &store, &st).unwrap();
    let mut s = pegboard_core::sync::SyncedSettings::new(0);
    s.policy.forbid_clipboard = true;
    s.recording.screen_off_domains = vec!["settings-e2e.example".into()];
    let s = settings::publish(&dev.home, &api, &mut st, s, None)
        .await
        .unwrap();
    assert_eq!(s.version, 1);
    let synced = settings::synced_file(&relay.home, pegboard_tunnel::Kind::Relay);
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let got = std::fs::read(&synced)
            .ok()
            .and_then(|b| serde_json::from_slice::<pegboard_core::sync::SyncedFile>(&b).ok());
        if let Some(pegboard_core::sync::SyncedFile::Known { settings, .. }) = got {
            assert_eq!(settings, s);
            break;
        }
        assert!(
            Instant::now() < until,
            "the relay did not take the settings in"
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}
