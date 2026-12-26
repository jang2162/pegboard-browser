//! The signed, notarized release app: what a person installs, measured
//! without any test hook, since a release build has none (the browser's are compiled out,
//! `pegboard_test_hooks = false`; the daemon's too, `PEGBOARD_RELEASE_VERSION`). Every test
//! needs `PEGBOARD_TEST_RELEASE_APP=<installed Pegboard.app>` (from the release DMG) and is
//! skipped otherwise. The daemon is spoken to through the app's own `Contents/Helpers/pegboard`.
//!
//! Each test opens its own instance (`open -n -a`) with a temporary `--user-data-dir` and
//! `PEGBOARD_HOME`, the mock keychain and `fork_test_args`, and gives it the test variables a
//! test hooks build would obey; the release app must not. Pages come from the internet
//! (`https://example.com/`): the test hooks that map a name to a loopback server are off.
//!
//! Run in a GUI session: `PEGBOARD_TEST_RELEASE_APP=/Applications/Pegboard.app cargo test -p
//! pegboard-core --test e2e_release -- --ignored --test-threads=1`.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// A page on the internet that answers quickly.
const PUBLIC_PAGE: &str = "https://example.com/";
/// How long the daemon may take to answer.
const DAEMON_START: Duration = Duration::from_secs(20);

fn release_app() -> Option<PathBuf> {
    let app = std::env::var_os("PEGBOARD_TEST_RELEASE_APP").map(PathBuf::from);
    if app.is_none() {
        eprintln!("skipped: needs PEGBOARD_TEST_RELEASE_APP=<installed Pegboard.app>");
    }
    app
}

fn plist(app: &Path, key: &str) -> String {
    let out = Command::new("/usr/libexec/PlistBuddy")
        .args(["-c", &format!("Print :{key}")])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn json(text: &str) -> Value {
    serde_json::from_str(text.trim()).unwrap_or(Value::Null)
}

fn command_env(pid: i32) -> String {
    let out = Command::new("ps")
        .args(["eww", "-o", "command=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// One instance of the release app with its own home and user data directory; dropping it
/// kills the instance, its daemon and its sessions' agent-browser daemons.
struct Instance {
    app: PathBuf,
    home: tempfile::TempDir,
    udd: tempfile::TempDir,
}

impl Instance {
    fn open(app: &Path, env: &[(&str, &str)]) -> Instance {
        let i = Instance {
            app: app.canonicalize().unwrap(),
            home: tempfile::tempdir().unwrap(),
            udd: tempfile::tempdir().unwrap(),
        };
        let mut cmd = Command::new("open");
        cmd.arg("-n").arg("-a").arg(&i.app);
        let home = i.home.path().display().to_string();
        for (k, v) in [("PEGBOARD_HOME", home.as_str())]
            .into_iter()
            .chain(env.iter().copied())
        {
            cmd.arg("--env").arg(format!("{k}={v}"));
        }
        cmd.arg("--args")
            .arg(format!("--user-data-dir={}", i.udd.path().display()))
            .arg("--use-mock-keychain")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .args(pegboard_core::browser::fork_test_args::<&str>(&[]));
        assert!(cmd.status().unwrap().success(), "open failed");
        i
    }

    /// The app's own pegboard against this home.
    fn cli(&self, args: &[&str], session: Option<&str>) -> (i32, String, String) {
        let mut cmd = Command::new(self.app.join("Contents/Helpers/pegboard"));
        cmd.env("PEGBOARD_HOME", self.home.path())
            .env_remove("PEGBOARD_SESSION")
            .args(args)
            .stdin(Stdio::null());
        if let Some(s) = session {
            cmd.env("PEGBOARD_SESSION", s);
        }
        let out = cmd.output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn daemon_pid(&self) -> Option<i32> {
        std::fs::read_to_string(self.home.path().join("daemon.pid"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    /// `browser status` once the daemon answers with a running browser.
    fn status(&self) -> Value {
        let deadline = Instant::now() + DAEMON_START;
        loop {
            let (code, out, _) = self.cli(&["browser", "status", "--json"], None);
            let v = json(&out);
            if code == 0 && v["running"] == true {
                println!("OBSERVED status {v}");
                return v;
            }
            assert!(
                Instant::now() < deadline,
                "no daemon within {DAEMON_START:?}; daemon.log:\n{}",
                std::fs::read_to_string(self.home.path().join("daemon.log")).unwrap_or_default()
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn create_session(&self, url: &str) -> String {
        let (code, out, err) = self.cli(&["session", "create", "--url", url], None);
        assert_eq!(code, 0, "session create: {out} {err}");
        out.lines().next().unwrap().trim().to_string()
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // The sessions' agent-browser daemons (children of this app's daemon or not).
        let _ = Command::new("pkill")
            .args(["-KILL", "-f", "--"])
            .arg(
                self.app
                    .join("Contents/Helpers/agent-browser")
                    .display()
                    .to_string(),
            )
            .output();
        if let Some(pid) = self.daemon_pid() {
            if command_env(pid).starts_with(&self.app.display().to_string()) {
                // SAFETY: plain syscall on this test's daemon.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        let _ = Command::new("pkill")
            .args(["-KILL", "-f", "--"])
            .arg(format!("--user-data-dir={}", self.udd.path().display()))
            .output();
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Signed with a Developer ID, notarized, stapled; its versions are build N's; the daemon of
/// the app says the same version.
#[test]
#[ignore]
fn release_app_is_signed_notarized_and_versioned() {
    let Some(app) = release_app() else { return };
    let out = Command::new("spctl")
        .args(["-a", "-t", "exec", "-vv"])
        .arg(&app)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    println!(
        "OBSERVED spctl {}",
        said.lines().take(2).collect::<Vec<_>>().join(" | ")
    );
    assert!(out.status.success(), "{said}");
    assert!(said.contains("source=Notarized Developer ID"), "{said}");
    let display = plist(&app, "PegboardVersion");
    let bundle = plist(&app, "CFBundleVersion");
    let n = display
        .rsplit_once("-pb.")
        .map(|(_, n)| n.to_string())
        .unwrap();
    assert!(bundle.ends_with(&format!(".{n}")), "{bundle} {display}");
    assert_eq!(
        plist(&app, "CFBundleShortVersionString"),
        display.split('-').next().unwrap()
    );
    let i = Instance::open(&app, &[]);
    assert_eq!(i.status()["version"], display.as_str());
    let (_, out, _) = i.cli(&["--version"], None);
    assert_eq!(out.trim(), format!("pegboard {display}"));
}

/// The browser's dialog hooks are not in a release build: with every variable a test hooks
/// build would obey, a confirmation still waits for a person and nobody answers: the command
/// times out (60 s) and no dialog log is written.
#[test]
#[ignore]
fn release_app_has_no_dialog_hooks() {
    let Some(app) = release_app() else { return };
    let log = tempfile::tempdir().unwrap();
    let log_file = log.path().join("dialogs.jsonl");
    let log_path = log_file.display().to_string();
    let i = Instance::open(
        &app,
        &[
            ("PEGBOARD_TEST_HOOKS", "1"),
            ("PEGBOARD_TEST_DIALOG_ANSWER", "*=approve"),
            ("PEGBOARD_TEST_DIALOG_ANSWER_AFTER_MS", "0"),
            ("PEGBOARD_TEST_DIALOG_LOG", &log_path),
            ("PEGBOARD_TEST_CONFIRM_TIMEOUT_MS", "2000"),
        ],
    );
    i.status();
    let s = i.create_session(PUBLIC_PAGE);
    let started = Instant::now();
    let (code, out, err) = i.cli(&["storage", "local", "set", "pegrelease", "1"], Some(&s));
    let took = started.elapsed();
    println!("OBSERVED storage set after {took:?}: {code} {out} {err}");
    assert_ne!(code, 0, "the value was set without a person: {out}");
    assert!(
        format!("{out}{err}").contains("timed_out"),
        "not a timeout: {out} {err}"
    );
    // The full time a person has, not the test hook's 2 s.
    assert!(took >= Duration::from_secs(55), "{took:?}");
    assert!(!log_file.exists(), "a dialog log was written");
}

/// The launcher of a release build passes no test variable to the daemon, and the daemon's
/// own idle hook does nothing: a session is still there after 2 s with IDLE_SECS=1.
#[test]
#[ignore]
fn a_release_launcher_passes_no_test_env() {
    let Some(app) = release_app() else { return };
    let i = Instance::open(
        &app,
        &[
            ("PEGBOARD_TEST_HOOKS", "1"),
            ("PEGBOARD_TEST_IDLE_SECS", "1"),
            ("PEGBOARD_TEST_DIALOG_ANSWER", "*=approve"),
            ("PEGBOARD_TEST_IP_SPACE_OVERRIDES", "127.0.0.1=public"),
        ],
    );
    i.status();
    let pid = i.daemon_pid().unwrap();
    let env = command_env(pid);
    let names: Vec<&str> = env
        .split_whitespace()
        .filter(|w| w.starts_with("PEGBOARD_"))
        .map(|w| w.split('=').next().unwrap())
        .collect();
    println!("OBSERVED daemon env names {names:?}");
    assert!(
        names.iter().all(|n| !n.starts_with("PEGBOARD_TEST")),
        "{names:?}"
    );
    let s = i.create_session(PUBLIC_PAGE);
    std::thread::sleep(Duration::from_secs(3));
    let (code, out, err) = i.cli(&["get", "url"], Some(&s));
    assert_eq!(code, 0, "the session went idle: {out} {err}");
    assert!(out.contains("example.com"), "{out}");
}

/// A session opens a page of a local test server (loopback is open by default) and one on the
/// internet, and the request guard still refuses a private network address.
#[test]
#[ignore]
fn release_app_opens_a_page_and_keeps_the_guard() {
    let Some(app) = release_app() else { return };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = "<!doctype html><title>release-local</title><p>local</p>";
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\n\
                     connection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    let i = Instance::open(&app, &[]);
    i.status();
    let s = i.create_session(&format!("http://127.0.0.1:{port}/"));
    let (code, out, err) = i.cli(&["get", "title"], Some(&s));
    println!("OBSERVED local title {}", out.trim());
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("release-local"), "{out}");
    let (code, out, err) = i.cli(&["open", PUBLIC_PAGE], Some(&s));
    assert_eq!(code, 0, "{out} {err}");
    let (_, out, _) = i.cli(&["get", "title"], Some(&s));
    println!("OBSERVED public title {}", out.trim());
    assert!(out.contains("Example Domain"), "{out}");
    let (code, out, err) = i.cli(&["open", "http://10.255.255.1/"], Some(&s));
    println!(
        "OBSERVED private open: {code} {} {}",
        out.trim(),
        err.trim()
    );
    assert_ne!(code, 0, "opened a private address: {out}");
    assert!(
        format!("{out}{err}").contains("private"),
        "refused for another reason: {out} {err}"
    );
}

/// The license notices are in the app. chrome://credits is a page an agent session cannot
/// open (chrome:// is refused), so it is a person's check.
#[test]
#[ignore]
fn notices_and_credits_are_in_the_app() {
    let Some(app) = release_app() else { return };
    let notices = app.join("Contents/Resources/Notices");
    for entry in [
        "Pegboard-LICENSE.txt",
        "Pegboard-crates.txt",
        "Pegboard-webui.txt",
        "agent-browser",
        "Sparkle/LICENSE",
        "README.txt",
    ] {
        assert!(notices.join(entry).exists(), "no Notices/{entry}");
    }
    let readme = std::fs::read_to_string(notices.join("README.txt")).unwrap();
    assert!(readme.contains("chrome://credits"), "{readme}");
}

/// The app's Safe Storage keychain item (the key of the person's cookies and passwords) is
/// Pegboard's own, "Pegboard Safe Storage", not the "Chromium Safe Storage" item every
/// Chromium-branded browser on the Mac shares (pegboard-keychain-name.patch).
#[test]
#[ignore]
fn the_keychain_item_is_pegboards_own() {
    let Some(app) = release_app() else { return };
    let framework = app.join("Contents/Frameworks/Pegboard Framework.framework/Pegboard Framework");
    let bytes = std::fs::read(&framework).unwrap();
    let has = |s: &str| bytes.windows(s.len()).any(|w| w == s.as_bytes());
    assert!(
        has("Pegboard Safe Storage"),
        "no Pegboard Safe Storage in the framework"
    );
    assert!(
        !has("Chromium Safe Storage"),
        "the framework still names Chromium Safe Storage"
    );
}
