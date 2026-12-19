//! The app's Sparkle updater (`//pegboard/updater`, phase 3c design, "업데이터"), seen through
//! the browser's updater log (`PEGBOARD_TEST_UPDATER_LOG`, test hooks builds only). Every test
//! needs `PEGBOARD_TEST_APP=<Pegboard.app>` made by `PEGBOARD_DEV_SPARKLE=1
//! browser/scripts/package-dev.sh` (Sparkle in `Contents/Frameworks`) and is skipped otherwise.
//!
//! Each test works on its own APFS clone of that app, with the release `Info.plist`'s Sparkle
//! keys (phase 3c design, "묶기") but a feed nobody serves (`https://pegboard.invalid/appcast.xml`),
//! signed again ad hoc. The updater's checks never reach a feed: the log shows what Sparkle would
//! use.
//!
//! The tests change the user defaults of `app.pegboard.browser` (Sparkle's own keys, the
//! channel, a planted `SUFeedURL`): each saves the domain first and puts it back at the end.
//!
//! Run in a GUI session: `PEGBOARD_TEST_APP=<app> cargo test -p pegboard-core --test
//! e2e_updater -- --ignored --test-threads=1`.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

/// The feed the test copies' `Info.plist` names.
const FEED: &str = "https://pegboard.invalid/appcast.xml";
/// The feed planted in the user defaults.
const PLANTED_FEED: &str = "https://evil.invalid/appcast.xml";
/// The app's user defaults domain (its bundle identifier).
const DOMAIN: &str = "app.pegboard.browser";
/// How long the app may take to start and log.
const START: Duration = Duration::from_secs(30);
/// The updater's menu items, in the application menu's order.
const MENU: [&str; 2] = ["업데이트 확인…", "업데이트 채널"];

fn app_under_test() -> Option<PathBuf> {
    std::env::set_var("PEGBOARD_TEST_HOOKS", "1");
    let app = pegboard_core::testenv::var("PEGBOARD_TEST_APP").map(PathBuf::from);
    let Some(app) = app else {
        eprintln!("skipped: needs PEGBOARD_TEST_APP=<Pegboard.app with Sparkle>");
        return None;
    };
    assert!(
        app.join("Contents/Frameworks/Sparkle.framework").is_dir(),
        "{} has no Sparkle.framework (package it with PEGBOARD_DEV_SPARKLE=1)",
        app.display()
    );
    Some(app)
}

fn run(cmd: &mut Command) -> std::process::Output {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// The app's user defaults as they were before the test; put back on drop.
struct Defaults {
    saved: Option<tempfile::NamedTempFile>,
}

impl Defaults {
    /// Saves the domain and empties it.
    fn save() -> Defaults {
        let file = tempfile::NamedTempFile::new().unwrap();
        let exported = Command::new("defaults")
            .args(["export", DOMAIN])
            .arg(file.path())
            .output()
            .unwrap()
            .status
            .success();
        let _ = Command::new("defaults").args(["delete", DOMAIN]).output();
        Defaults {
            saved: exported.then_some(file),
        }
    }

    fn write(key: &str, value: &str) {
        run(Command::new("defaults").args(["write", DOMAIN, key, "-string", value]));
    }

    fn read(key: &str) -> Option<String> {
        let out = Command::new("defaults")
            .args(["read", DOMAIN, key])
            .output()
            .unwrap();
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }
}

impl Drop for Defaults {
    fn drop(&mut self) {
        let _ = Command::new("defaults").args(["delete", DOMAIN]).output();
        if let Some(file) = &self.saved {
            let _ = Command::new("defaults")
                .args(["import", DOMAIN])
                .arg(file.path())
                .output();
        }
    }
}

/// An APFS clone of the app under test, changed for one test.
struct AppCopy {
    _dir: tempfile::TempDir,
    app: PathBuf,
}

impl AppCopy {
    /// With the release `Info.plist`'s Sparkle keys (feed `FEED`), and without Sparkle when
    /// `sparkle` is false.
    fn new(src: &Path, sparkle: bool) -> AppCopy {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Pegboard.app");
        run(Command::new("cp").arg("-cRp").arg(src).arg(&app));
        let key = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../browser/release/sparkle-public-ed-key"),
        )
        .unwrap();
        let plist = app.join("Contents/Info.plist");
        for (key, kind, value) in [
            ("SUFeedURL", "-string", FEED),
            ("SUPublicEDKey", "-string", key.trim()),
            ("SUEnableAutomaticChecks", "-bool", "YES"),
            ("SUAutomaticallyUpdate", "-bool", "YES"),
            ("SUScheduledCheckInterval", "-integer", "86400"),
            ("SUVerifyUpdateBeforeExtraction", "-bool", "YES"),
            ("SURequireSignedFeed", "-bool", "YES"),
        ] {
            run(Command::new("plutil")
                .args(["-replace", key, kind, value])
                .arg(&plist));
        }
        if !sparkle {
            std::fs::remove_dir_all(app.join("Contents/Frameworks/Sparkle.framework")).unwrap();
        }
        // The bundle's own seal (Info.plist, Frameworks); what is inside stays signed.
        run(Command::new("codesign")
            .args(["--force", "-s", "-"])
            .arg(&app));
        AppCopy { _dir: dir, app }
    }
}

/// One instance of an app copy, with its own user data directory and pegboard home. Dropping
/// it kills the instance and its daemon.
struct Instance {
    udd: tempfile::TempDir,
    home: tempfile::TempDir,
    app: PathBuf,
}

impl Instance {
    /// `open -n -a` with test hooks, the updater log and `env`, and `--pegboard-no-daemon`
    /// unless `daemon`.
    fn open(copy: &AppCopy, env: &[(&str, &str)], daemon: bool) -> Instance {
        Instance::open_with(copy, env, daemon, &[])
    }

    /// `open`, with more arguments for the app.
    fn open_with(copy: &AppCopy, env: &[(&str, &str)], daemon: bool, args: &[&str]) -> Instance {
        let instance = Instance {
            udd: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
            app: copy.app.clone(),
        };
        let mut cmd = Command::new("open");
        cmd.arg("-n").arg("-a").arg(&copy.app);
        let log = instance.log_path().display().to_string();
        let home = instance.home.path().display().to_string();
        for (k, v) in [
            ("PEGBOARD_TEST_HOOKS", "1"),
            ("PEGBOARD_HOME", home.as_str()),
            ("PEGBOARD_TEST_UPDATER_LOG", log.as_str()),
        ]
        .into_iter()
        .chain(env.iter().copied())
        {
            cmd.arg("--env").arg(format!("{k}={v}"));
        }
        cmd.arg("--args")
            .arg(format!("--user-data-dir={}", instance.udd.path().display()))
            .arg("--use-mock-keychain")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .args(args)
            .args(pegboard_core::browser::fork_test_args::<&str>(if daemon {
                &[]
            } else {
                &["--pegboard-no-daemon"]
            }));
        run(&mut cmd);
        instance
    }

    fn log_path(&self) -> PathBuf {
        self.home.path().join("updater.jsonl")
    }

    fn entries(&self) -> Vec<Value> {
        std::fs::read_to_string(self.log_path())
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// The first log entry `matches` takes, within `limit`.
    fn entry(&self, limit: Duration, matches: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(e) = self.entries().into_iter().find(&matches) {
                println!("OBSERVED {e}");
                return e;
            }
            assert!(
                Instant::now() < deadline,
                "no such updater log entry within {limit:?}; log: {:?}",
                self.entries()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn stage(&self, stage: &str) -> Value {
        self.entry(START, |e| e["stage"] == stage)
    }

    fn quit(self) {}
}

impl Drop for Instance {
    fn drop(&mut self) {
        let flag = format!("--user-data-dir={}", self.udd.path().display());
        let _ = Command::new("pkill")
            .args(["-KILL", "-f", "--"])
            .arg(&flag)
            .output();
        if let Some(pid) = std::fs::read_to_string(self.home.path().join("daemon.pid"))
            .ok()
            .and_then(|p| p.trim().parse::<i32>().ok())
        {
            let cmd = Command::new("ps")
                .args(["-o", "command=", "-p", &pid.to_string()])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            if cmd.starts_with(&self.app.display().to_string()) {
                // SAFETY: plain syscall on this test's daemon.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        // Gone before the user defaults go back.
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline
            && Command::new("pgrep")
                .args(["-f", "--"])
                .arg(&flag)
                .output()
                .is_ok_and(|o| o.status.success())
        {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap_or_else(|| panic!("not a list: {v}"))
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

/// The titles of the channel menu that are checked.
fn checked(entry: &Value) -> Vec<String> {
    entry["channelMenu"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["checked"] == true)
        .map(|i| i["title"].as_str().unwrap().to_string())
        .collect()
}

/// With Sparkle and the test hook that lifts the `--user-data-dir` rule, the updater starts
/// with the `Info.plist`'s feed and settings and puts its items in the application menu; they
/// are still there, in the same main menu, after the first window opened (phase 3c design, "위험과 측정할
/// 것", risk 6).
#[test]
#[ignore]
fn updater_starts_with_sparkle_and_reads_the_plist() {
    let Some(src) = app_under_test() else { return };
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, true);
    let app = Instance::open(&copy, &[("PEGBOARD_TEST_UPDATER", "1")], false);
    let start = app.stage("start");
    assert_eq!(start["started"], true, "{start}");
    assert_eq!(start["feedURL"], FEED, "{start}");
    assert_eq!(start["automaticChecks"], true, "{start}");
    assert_eq!(start["automaticDownloads"], true, "{start}");
    assert_eq!(start["interval"].as_f64(), Some(86400.0), "{start}");
    assert_eq!(strings(&start["menu"]), MENU, "{start}");
    let later = app.stage("later");
    assert_eq!(strings(&later["menu"]), MENU, "{later}");
    assert_eq!(later["sameMainMenu"], true, "{later}");
    app.quit();
}

/// An instance started with `--user-data-dir` (every test launch, any instance someone starts
/// apart from the app's own data) has no updater and no menu items.
#[test]
#[ignore]
fn no_updater_with_a_user_data_dir() {
    let Some(src) = app_under_test() else { return };
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, true);
    let app = Instance::open(&copy, &[], false);
    let start = app.stage("start");
    assert_eq!(start["started"], false, "{start}");
    assert_eq!(start["reason"], "user-data-dir", "{start}");
    // Nothing more is logged: no menu, no later state.
    std::thread::sleep(Duration::from_secs(10));
    assert_eq!(app.entries().len(), 1, "{:?}", app.entries());
    app.quit();
}

/// Without Sparkle in the bundle the updater does not start, and the app runs as before: its
/// daemon answers.
#[test]
#[ignore]
fn no_updater_without_sparkle() {
    let Some(src) = app_under_test() else { return };
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, false);
    let app = Instance::open(&copy, &[("PEGBOARD_TEST_UPDATER", "1")], true);
    let start = app.stage("start");
    assert_eq!(start["started"], false, "{start}");
    assert_eq!(start["reason"], "no-framework", "{start}");
    let deadline = Instant::now() + START;
    loop {
        let out = Command::new(copy.app.join("Contents/Helpers/pegboard"))
            .env("PEGBOARD_HOME", app.home.path())
            .args(["browser", "status", "--json"])
            .output()
            .unwrap();
        let status: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
        if out.status.success() && status["running"] == true {
            println!("OBSERVED daemon {status}");
            break;
        }
        assert!(Instant::now() < deadline, "the daemon did not answer");
        std::thread::sleep(Duration::from_millis(200));
    }
    app.quit();
}

/// Sparkle 2 takes an `SUFeedURL` from the app's user defaults before the `Info.plist`'s
/// (measured: this test fails when the updater's delegate gives no feed). The updater's feed
/// stays the `Info.plist`'s.
#[test]
#[ignore]
fn user_defaults_feed_url_is_ignored() {
    let Some(src) = app_under_test() else { return };
    let _defaults = Defaults::save();
    Defaults::write("SUFeedURL", PLANTED_FEED);
    let copy = AppCopy::new(&src, true);
    let app = Instance::open(&copy, &[("PEGBOARD_TEST_UPDATER", "1")], false);
    let start = app.stage("start");
    assert_eq!(start["started"], true, "{start}");
    assert_eq!(start["feedURL"], FEED, "{start}");
    let later = app.stage("later");
    assert_eq!(later["feedURL"], FEED, "{later}");
    app.quit();
}

/// The channel: none chosen is the default channel only; the menu's "카나리" sets the user
/// default and lets Sparkle take canary items; a launch with canary chosen starts with it;
/// "안정" goes back.
#[test]
#[ignore]
fn channel_menu_sets_the_default_and_the_channels() {
    let Some(src) = app_under_test() else { return };
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, true);

    let app = Instance::open(
        &copy,
        &[
            ("PEGBOARD_TEST_UPDATER", "1"),
            ("PEGBOARD_TEST_UPDATER_CHOOSE", "canary"),
        ],
        false,
    );
    let start = app.stage("start");
    assert_eq!(strings(&start["channels"]), Vec::<String>::new(), "{start}");
    assert_eq!(start["channelDefault"], Value::Null, "{start}");
    assert_eq!(strings(&start["menu"]), MENU, "{start}");
    assert_eq!(checked(&start), ["안정"], "{start}");
    let chosen = app.stage("channel");
    assert_eq!(strings(&chosen["channels"]), ["canary"], "{chosen}");
    assert_eq!(chosen["channelDefault"], "canary", "{chosen}");
    assert_eq!(checked(&chosen), ["카나리"], "{chosen}");
    app.quit();
    assert_eq!(
        Defaults::read("PegboardUpdateChannel").as_deref(),
        Some("canary")
    );

    let app = Instance::open(
        &copy,
        &[
            ("PEGBOARD_TEST_UPDATER", "1"),
            ("PEGBOARD_TEST_UPDATER_CHOOSE", "stable"),
        ],
        false,
    );
    let start = app.stage("start");
    assert_eq!(strings(&start["channels"]), ["canary"], "{start}");
    assert_eq!(checked(&start), ["카나리"], "{start}");
    let chosen = app.stage("channel");
    assert_eq!(
        strings(&chosen["channels"]),
        Vec::<String>::new(),
        "{chosen}"
    );
    assert_eq!(chosen["channelDefault"], "stable", "{chosen}");
    assert_eq!(checked(&chosen), ["안정"], "{chosen}");
    app.quit();
    assert_eq!(
        Defaults::read("PegboardUpdateChannel").as_deref(),
        Some("stable")
    );
}

/// Before Sparkle relaunches the app after an update, the updater sets Local State's
/// `was.restarted` and writes it, so the relaunched browser restores the last session; it
/// does not set `restart.last.session.on.shutdown` (the browser would relaunch itself too).
#[test]
#[ignore]
fn relaunch_sets_session_restore() {
    let Some(src) = app_under_test() else { return };
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, true);
    let app = Instance::open(
        &copy,
        &[
            ("PEGBOARD_TEST_UPDATER", "1"),
            ("PEGBOARD_TEST_UPDATER_RELAUNCH", "1"),
        ],
        false,
    );
    let start = app.stage("start");
    assert_eq!(start["started"], true, "{start}");
    app.entry(START, |e| e["relaunchPrepared"] == true);
    let local_state: Value =
        serde_json::from_str(&std::fs::read_to_string(app.udd.path().join("Local State")).unwrap())
            .unwrap();
    println!(
        "OBSERVED was {} restart {}",
        local_state["was"], local_state["restart"]
    );
    assert_eq!(local_state["was"]["restarted"], true, "{local_state}");
    assert_ne!(
        local_state["restart"]["last"]["session"]["on"]["shutdown"], true,
        "{local_state}"
    );
    app.quit();
}

/// The channel is the app's own persistent user default only: `-PegboardUpdateChannel canary`
/// on the command line (the argument domain) does not choose canary.
#[test]
#[ignore]
fn channel_from_the_command_line_is_ignored() {
    let Some(src) = app_under_test() else { return };
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, true);
    let app = Instance::open_with(
        &copy,
        &[("PEGBOARD_TEST_UPDATER", "1")],
        false,
        &["-PegboardUpdateChannel", "canary"],
    );
    let start = app.stage("start");
    assert_eq!(start["started"], true, "{start}");
    assert_eq!(strings(&start["channels"]), Vec::<String>::new(), "{start}");
    assert_eq!(start["channelDefault"], Value::Null, "{start}");
    assert_eq!(checked(&start), ["안정"], "{start}");
    app.quit();
}
