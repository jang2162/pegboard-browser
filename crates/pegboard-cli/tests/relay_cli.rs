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

/// The CLI as a device of an account, a relay in this process with a fake daemon behind it.
struct CliRig {
    s: TestServer,
    dev_home: std::path::PathBuf,
    dev_keys: std::path::PathBuf,
    relay_id: MemberId,
    fake: std::sync::Arc<pegboard_testkit::fake::Fake>,
    _dirs: Vec<tempfile::TempDir>,
    _tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl CliRig {
    async fn new() -> CliRig {
        let s = TestServer::start().await;
        let ca_dir = tempfile::tempdir().unwrap();
        let ca = ca_dir.path().join("ca.pem");
        std::fs::write(&ca, &s.ca_pem).unwrap();
        let dev = tempfile::Builder::new()
            .prefix("pbd")
            .tempdir_in("/tmp")
            .unwrap();
        let dev_home = dev.path().join("h");
        let dev_keys = dev.path().join("k");
        let dev_store = FileStore::new(&dev_keys);
        let code = s.add_account("me");
        account::login_bootstrap(&dev_home, &dev_store, &s.url, Some(&ca), &code, "laptop")
            .await
            .unwrap();
        std::fs::write(
            dev_home.join("config.toml"),
            "[browser]\nkind = \"stock\"\n",
        )
        .unwrap();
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
            async { account::approve(&dev_home, &dev_store, &rx.await.unwrap(), &mut Ui).await }
        );
        let rst = joined.unwrap();
        approved.unwrap();
        let paths = pegboard_core::paths::paths_in(&home);
        let (fake, daemon) = pegboard_testkit::fake::serve(&paths).await;
        let relay_task = tokio::spawn(async move {
            let store = FileStore::new(keys);
            let link = std::sync::Arc::new(pegboard_remote::relay::filter::LocalDaemon {
                paths: paths.clone(),
            });
            let opts = pegboard_remote::relay::run::Opts {
                check_binary: None,
                ..Default::default()
            };
            pegboard_remote::relay::run::run(&paths, &store, link, opts).await;
        });
        for _ in 0..200 {
            if s.app.hub.is_online(1, &rst.me) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        CliRig {
            s,
            dev_home,
            dev_keys,
            relay_id: rst.me,
            fake,
            _dirs: vec![ca_dir, dev, relay],
            _tasks: vec![daemon, relay_task],
        }
    }

    /// Runs the CLI as the device: (exit code, stdout, stderr).
    async fn run(&self, args: &[&str]) -> (i32, String, String) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_pegboard"));
        c.args(args)
            .env("PEGBOARD_HOME", &self.dev_home)
            .env("PEGBOARD_TEST_HOOKS", "1")
            .env("PEGBOARD_TEST_KEYSTORE_DIR", &self.dev_keys)
            .env_remove("PEGBOARD_SESSION")
            .env_remove("PEGBOARD_BROWSER")
            .stdin(Stdio::null());
        let out = tokio::task::spawn_blocking(move || c.output().unwrap())
            .await
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cli_session_create_and_exec_through_a_relay() {
    let rig = CliRig::new().await;
    let (code, out, err) = rig
        .run(&[
            "session",
            "create",
            "--browser",
            "office-mac",
            "--name",
            "far",
        ])
        .await;
    assert_eq!(code, 0, "{err}");
    let handle = out.lines().next().unwrap().to_owned();
    assert!(handle.ends_with(&format!("@{}", rig.relay_id)), "{handle}");
    // The handle alone takes the command to the relay.
    let (code, out, err) = rig.run(&["--session", &handle, "get", "url"]).await;
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("ran"), "{out}");
    assert!(rig.fake.methods().contains(&"command.exec".to_string()));
    let (code, out, _) = rig
        .run(&["session", "list", "--browser", "office-mac", "--json"])
        .await;
    assert_eq!(code, 0);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&out)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let (code, _, err) = rig.run(&["session", "info", &handle]).await;
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = rig.run(&["session", "close", &handle]).await;
    assert_eq!(code, 0, "{err}");
    // A local listing does not see it (and needs no daemon here: it fails as not running).
    let (code, _, _) = rig.run(&["session", "list"]).await;
    assert_eq!(code, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_flag_and_handle_must_agree() {
    let rig = CliRig::new().await;
    let (_, out, _) = rig
        .run(&["session", "create", "--browser", rig.relay_id.as_str()])
        .await;
    let handle = out.lines().next().unwrap().to_owned();
    for b in ["local", "home-mac"] {
        let (code, _, err) = rig
            .run(&["--browser", b, "--session", &handle, "get", "url"])
            .await;
        assert_ne!(code, 0, "{b}: {err}");
    }
    let (code, _, err) = rig
        .run(&[
            "--browser",
            "OFFICE-MAC",
            "--session",
            &handle,
            "get",
            "url",
        ])
        .await;
    assert_eq!(code, 0, "{err}");
    // A malformed suffix is a usage error.
    let (code, _, _) = rig
        .run(&["--session", &format!("{handle}x"), "get", "url"])
        .await;
    assert_eq!(code, 2);
    // An unknown relay name.
    let (code, _, err) = rig
        .run(&["session", "create", "--browser", "home-mac"])
        .await;
    assert_eq!(code, 1);
    assert!(err.contains("relay_unknown"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_list_shows_log_members_and_server_presence() {
    let rig = CliRig::new().await;
    let (code, out, err) = rig.run(&["browser", "list", "--json"]).await;
    assert_eq!(code, 0, "{err}");
    let rows: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(rows[0]["name"], "local");
    assert_eq!(rows[1]["name"], "office-mac");
    assert_eq!(rows[1]["state"], "online");
    assert_eq!(
        rows[1]["access"],
        serde_json::json!(["use", "manage", "recording.read", "screen.view", "confirm"])
    );
    assert_eq!(rows[1]["version"], pegboard_core::version());
    let (code, out, err) = rig.run(&["browser", "list", "--details"]).await;
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("office-mac") && out.contains("browser running"),
        "{out}"
    );
    let _ = &rig.s;
}

/// `--browser ssh://…` through a stand-in `ssh` on PATH that checks its arguments and runs
/// the "remote" `pegboard relay stdio` here, with a fake daemon behind it (task 13).
#[tokio::test(flavor = "multi_thread")]
async fn ssh_browser_runs_relay_stdio_with_the_relays_filter() {
    let dir = tempfile::Builder::new()
        .prefix("pbs")
        .tempdir_in("/tmp")
        .unwrap();
    let remote_home = dir.path().join("r");
    let local_home = dir.path().join("l");
    std::fs::create_dir_all(&local_home).unwrap();
    std::fs::write(
        local_home.join("config.toml"),
        "[browser]\nkind = \"stock\"\n",
    )
    .unwrap();
    let (fake, _daemon) =
        pegboard_testkit::fake::serve(&pegboard_core::paths::paths_in(&remote_home)).await;
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let ssh = bin.join("ssh");
    std::fs::write(
        &ssh,
        format!(
            "#!/bin/sh\n[ \"$1 $2 $3\" = \"-T -o BatchMode=yes\" ] || {{ echo bad args >&2; exit 9; }}\nwhile [ \"$1\" != \"--\" ]; do shift; done\nshift; shift\nSSH_CLIENT='203.0.113.7 5000 22' PEGBOARD_HOME='{}' exec \"$@\"\n",
            remote_home.display()
        ),
    )
    .unwrap();
    std::os::unix::fs::PermissionsExt::set_mode(
        &mut std::fs::metadata(&ssh).unwrap().permissions(),
        0o755,
    );
    std::fs::set_permissions(&ssh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let run = |args: Vec<String>| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_pegboard"));
        c.args(&args)
            .env("PEGBOARD_HOME", &local_home)
            .env("PATH", &path)
            .env("PEGBOARD_SSH_REMOTE_BIN", env!("CARGO_BIN_EXE_pegboard"))
            .env_remove("PEGBOARD_SESSION")
            .env_remove("PEGBOARD_BROWSER")
            .stdin(Stdio::null());
        async move {
            let out = tokio::task::spawn_blocking(move || c.output().unwrap())
                .await
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            )
        }
    };
    let url = "ssh://me@office.example.invalid:2222";
    let (code, out, err) = run(vec![
        "session".into(),
        "create".into(),
        "--browser".into(),
        url.into(),
    ])
    .await;
    assert_eq!(code, 0, "{err}");
    let handle = out.lines().next().unwrap().to_owned();
    let alias = pegboard_remote::ssh::SshTarget::parse(url).unwrap().alias();
    assert!(handle.ends_with(&format!("@{alias}")), "{handle}");
    // The handle alone finds the way back (the alias is remembered).
    let (code, out, err) = run(vec![
        "--session".into(),
        handle.clone(),
        "get".into(),
        "url".into(),
    ])
    .await;
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("ran"), "{out}");
    let seen = fake.seen.lock().unwrap().clone();
    let (_, create) = seen.iter().find(|(m, _)| m == "session.create").unwrap();
    assert_eq!(
        create["origin"],
        serde_json::json!({ "via": "ssh", "device": "ssh", "deviceName": "203.0.113.7" })
    );
    // Methods outside the allow-list stay out, as through a relay.
    let (code, _, _) = run(vec![
        "profile".into(),
        "list".into(),
        "--browser".into(),
        url.into(),
    ])
    .await;
    assert_eq!(code, 0);
    assert!(!fake.methods().iter().any(|m| m.starts_with("confirm.")));
}

/// S4, S9: `--level all` never gives screen input or providing credentials.
#[tokio::test(flavor = "multi_thread")]
async fn grant_level_all_is_refused() {
    let rig = CliRig::new().await;
    let (code, _, err) = rig
        .run(&["relay", "grant", "office-mac", "laptop", "--level", "all"])
        .await;
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("only for ungrant"), "{err}");
}
