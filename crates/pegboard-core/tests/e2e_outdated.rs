//! The outdated-version notice (phase 3d task 10, design 5.8): the updater's judge reads the
//! Info.plist's PegboardUpdateStatus and the statuses of signed feeds (here fed through the
//! test hook PEGBOARD_TEST_UPDATE_STATUS, one status per line, as if read from a verified
//! feed), and shows the person a notice when this Chromium lacks an upstream release older
//! than W days (late) or the status is older than S days (stale). Every test needs
//! `PEGBOARD_TEST_APP=<Pegboard.app>` made by `PEGBOARD_DEV_SPARKLE=1 package-dev.sh` (the
//! updater starts only with Sparkle) and is skipped otherwise.
//!
//! Each test works on its own APFS clone of that app with the release Info.plist's Sparkle keys
//! (a feed nobody serves), launched with `open -n -a`, test hooks, PEGBOARD_TEST_UPDATER=1 (the
//! updater starts despite --user-data-dir), PEGBOARD_TEST_NOW (the judgement's clock) and the
//! dialog log. The tests change the app's user defaults (Sparkle's) and put them back.
//!
//! Run in a GUI session: `PEGBOARD_TEST_APP=<app> cargo test -p pegboard-core --test
//! e2e_outdated -- --ignored --test-threads=1`.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const FEED: &str = "https://pegboard.invalid/appcast.xml";
const DOMAIN: &str = "app.pegboard.browser";
const START: Duration = Duration::from_secs(30);
/// The judgement's "now" in every test.
const NOW: &str = "2026-12-20T00:00:00Z";
/// NOW as days since 1970-01-01 (a day is 86400 s here: no leap seconds).
const NOW_DAY: i64 = 20_807;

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

/// The app's Chromium version (CFBundleShortVersionString).
fn own_version(app: &Path) -> String {
    let out = run(Command::new("plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw"])
        .arg(app.join("Contents/Info.plist")));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// `version` with its last number raised by `by` (a newer upstream release).
fn newer(version: &str, by: u32) -> String {
    let mut parts: Vec<u32> = version.split('.').map(|p| p.parse().unwrap()).collect();
    *parts.last_mut().unwrap() += by;
    parts
        .iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(".")
}

/// The UTC time `days` before NOW (whole days), as a status writes it.
fn days_ago(days: i64) -> String {
    let secs = (NOW_DAY - days) * 86_400;
    let out = Command::new("date")
        .args(["-u", "-r", &secs.to_string(), "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// A status in its canonical form.
fn status(signed_days_ago: i64, upstream: &[(&str, i64)]) -> String {
    let ups: Vec<Value> = upstream
        .iter()
        .map(|(v, d)| json!([v, days_ago(*d)]))
        .collect();
    serde_json::to_string(&json!({"signedAt": days_ago(signed_days_ago), "upstream": ups})).unwrap()
}

/// The app's user defaults, saved and emptied; put back on drop.
struct Defaults {
    saved: Option<tempfile::NamedTempFile>,
}

impl Defaults {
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

/// An APFS clone of the app with the release Info.plist's Sparkle keys and, when given, a
/// PegboardUpdateStatus, signed again ad hoc.
struct AppCopy {
    _dir: tempfile::TempDir,
    app: PathBuf,
}

impl AppCopy {
    fn new(src: &Path, baseline: Option<&str>) -> AppCopy {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Pegboard.app");
        run(Command::new("cp").arg("-cRp").arg(src).arg(&app));
        let key = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../browser/release/sparkle-public-ed-key"),
        )
        .unwrap();
        let plist = app.join("Contents/Info.plist");
        let mut keys = vec![
            ("SUFeedURL", "-string", FEED.to_string()),
            ("SUPublicEDKey", "-string", key.trim().to_string()),
            ("SUEnableAutomaticChecks", "-bool", "YES".to_string()),
            ("SUAutomaticallyUpdate", "-bool", "YES".to_string()),
            ("SUScheduledCheckInterval", "-integer", "86400".to_string()),
            ("SUVerifyUpdateBeforeExtraction", "-bool", "YES".to_string()),
            ("SURequireSignedFeed", "-bool", "YES".to_string()),
        ];
        if let Some(b) = baseline {
            keys.push(("PegboardUpdateStatus", "-string", b.to_string()));
        }
        for (k, kind, v) in keys {
            run(Command::new("plutil")
                .args(["-replace", k, kind, &v])
                .arg(&plist));
        }
        run(Command::new("codesign")
            .args(["--force", "-s", "-"])
            .arg(&app));
        AppCopy { _dir: dir, app }
    }
}

/// One instance with its own user data directory (kept across `relaunch`es of the same
/// `Session`) and pegboard home.
struct Session {
    udd: tempfile::TempDir,
    home: tempfile::TempDir,
}

struct Instance<'a> {
    session: &'a Session,
    app: PathBuf,
}

impl Session {
    fn new() -> Session {
        Session {
            udd: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn dialog_log(&self) -> PathBuf {
        self.home.path().join("dialog.jsonl")
    }

    fn updater_log(&self) -> PathBuf {
        self.home.path().join("updater.jsonl")
    }

    fn statuses_file(&self) -> PathBuf {
        self.home.path().join("statuses.txt")
    }

    /// `open -n -a` the copy with the hooks, `now`, the statuses and `env`, and `args`.
    fn open<'a>(
        &'a self,
        copy: &AppCopy,
        now: &str,
        statuses: &[String],
        env: &[(&str, &str)],
        args: &[&str],
        updater: bool,
    ) -> Instance<'a> {
        std::fs::write(self.statuses_file(), statuses.join("\n")).unwrap();
        let mut cmd = Command::new("open");
        cmd.arg("-n").arg("-a").arg(&copy.app);
        let dialog = self.dialog_log().display().to_string();
        let upd = self.updater_log().display().to_string();
        let st = self.statuses_file().display().to_string();
        let home = self.home.path().display().to_string();
        let mut vars = vec![
            ("PEGBOARD_TEST_HOOKS", "1"),
            ("PEGBOARD_HOME", home.as_str()),
            ("PEGBOARD_TEST_DIALOG_LOG", dialog.as_str()),
            ("PEGBOARD_TEST_UPDATER_LOG", upd.as_str()),
            ("PEGBOARD_TEST_UPDATE_STATUS", st.as_str()),
            ("PEGBOARD_TEST_NOW", now),
        ];
        if updater {
            vars.push(("PEGBOARD_TEST_UPDATER", "1"));
        }
        for (k, v) in vars.into_iter().chain(env.iter().copied()) {
            cmd.arg("--env").arg(format!("{k}={v}"));
        }
        cmd.arg("--args")
            .arg(format!("--user-data-dir={}", self.udd.path().display()))
            .arg("--use-mock-keychain")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .args(args)
            .args(pegboard_core::browser::fork_test_args::<&str>(&[
                "--pegboard-no-daemon",
            ]));
        run(&mut cmd);
        Instance {
            session: self,
            app: copy.app.clone(),
        }
    }

    fn entries(path: &Path) -> Vec<Value> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// The dialog log's entries of `kind`.
    fn dialog(&self, kind: &str) -> Vec<Value> {
        Self::entries(&self.dialog_log())
            .into_iter()
            .filter(|e| e["kind"] == kind)
            .collect()
    }
}

impl Instance<'_> {
    /// The first dialog log entry of `kind` that `matches`, within `limit`.
    fn wait(&self, kind: &str, limit: Duration, matches: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(e) = self.session.dialog(kind).into_iter().find(&matches) {
                println!("OBSERVED {e}");
                return e;
            }
            assert!(
                Instant::now() < deadline,
                "no {kind} entry within {limit:?}; dialog log: {:?}; updater log: {:?}",
                Session::entries(&self.session.dialog_log()),
                Session::entries(&self.session.updater_log())
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The last judgement of the start (the one after the saved file was read and the
    /// statuses were taken).
    fn judgement(&self) -> Value {
        let e = self.wait("outdated", START, |e| e["loaded"] == true);
        // A moment for a second judgement (statuses after the saved file).
        std::thread::sleep(Duration::from_millis(500));
        self.session.dialog("outdated").pop().unwrap_or(e)
    }

    fn quit(self) {}
}

impl Drop for Instance<'_> {
    fn drop(&mut self) {
        let flag = format!("--user-data-dir={}", self.session.udd.path().display());
        let _ = Command::new("pkill")
            .args(["-KILL", "-f", "--"])
            .arg(&flag)
            .output();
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
        let _ = &self.app;
    }
}

/// Opens one instance with `statuses` and returns its last judgement.
fn judge(statuses: &[String], baseline: Option<&str>) -> Option<Value> {
    let src = app_under_test()?;
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, baseline);
    let session = Session::new();
    let app = session.open(
        &copy,
        NOW,
        statuses,
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=none")],
        &[],
        true,
    );
    let j = app.judgement();
    app.quit();
    Some(j)
}

fn own() -> Option<String> {
    app_under_test().map(|a| own_version(&a))
}

#[test]
#[ignore]
fn current_build_shows_nothing() {
    let Some(v) = own() else { return };
    let j = judge(&[status(1, &[(&v, 10)])], None).unwrap();
    assert_eq!(
        (&j["state"], &j["shown"]),
        (&json!("ok"), &json!(false)),
        "{j}"
    );
}

#[test]
#[ignore]
fn late_after_w_days_shows_the_notice() {
    let Some(v) = own() else { return };
    let j = judge(&[status(1, &[(&newer(&v, 5), 15), (&v, 30)])], None).unwrap();
    assert_eq!(
        (&j["state"], &j["days"], &j["shown"]),
        (&json!("late"), &json!(15), &json!(true)),
        "{j}"
    );
}

#[test]
#[ignore]
fn not_late_before_w_days() {
    let Some(v) = own() else { return };
    let j = judge(&[status(1, &[(&newer(&v, 5), 13)])], None).unwrap();
    assert_eq!(
        (&j["state"], &j["shown"]),
        (&json!("ok"), &json!(false)),
        "{j}"
    );
}

#[test]
#[ignore]
fn late_counts_from_the_oldest_missing_release() {
    let Some(v) = own() else { return };
    let j = judge(
        &[status(
            1,
            &[(&newer(&v, 9), 16), (&newer(&v, 5), 20), (&v, 40)],
        )],
        None,
    )
    .unwrap();
    assert_eq!(
        (&j["state"], &j["days"]),
        (&json!("late"), &json!(20)),
        "{j}"
    );
}

#[test]
#[ignore]
fn stale_feed_shows_the_notice() {
    let Some(v) = own() else { return };
    let j = judge(&[status(22, &[(&v, 30)])], None).unwrap();
    assert_eq!(
        (&j["state"], &j["days"], &j["shown"]),
        (&json!("stale"), &json!(22), &json!(true)),
        "{j}"
    );
    let j = judge(&[status(20, &[(&v, 30)])], None).unwrap();
    assert_eq!(j["state"], "ok", "{j}");
}

#[test]
#[ignore]
fn an_older_status_does_not_replace_a_newer_one() {
    let Some(v) = own() else { return };
    // The newer one says: up to date. The older one, read after it, says: late.
    let newer_ok = status(1, &[(&v, 10)]);
    let older_late = status(3, &[(&newer(&v, 5), 20)]);
    let j = judge(&[newer_ok, older_late], None).unwrap();
    assert_eq!(
        (&j["state"], &j["signedAt"]),
        (&json!("ok"), &json!(days_ago(1))),
        "{j}"
    );
    // Nor an older feed over the Info.plist's newer baseline.
    let j = judge(
        &[status(5, &[(&newer(&v, 5), 20)])],
        Some(&status(1, &[(&v, 10)])),
    )
    .unwrap();
    assert_eq!(j["state"], "ok", "{j}");
}

#[test]
#[ignore]
fn the_plist_baseline_counts() {
    let Some(v) = own() else { return };
    let j = judge(&[], Some(&status(1, &[(&newer(&v, 5), 18)]))).unwrap();
    assert_eq!(
        (&j["state"], &j["days"]),
        (&json!("late"), &json!(18)),
        "{j}"
    );
    let j = judge(&[], None).unwrap();
    assert_eq!(
        (&j["state"], &j["shown"]),
        (&json!("none"), &json!(false)),
        "{j}"
    );
}

#[test]
#[ignore]
fn a_future_status_is_dropped() {
    let Some(v) = own() else { return };
    let j = judge(&[status(-3, &[(&newer(&v, 5), 20)])], None).unwrap();
    assert_eq!(
        (&j["state"], &j["shown"]),
        (&json!("none"), &json!(false)),
        "{j}"
    );
}

#[test]
#[ignore]
fn malformed_status_is_ignored() {
    let Some(v) = own() else { return };
    let good = status(1, &[(&newer(&v, 5), 20)]);
    for bad in [
        good.replace("signedAt", "signedat"),
        good.replace(&newer(&v, 5), &format!("{};x", newer(&v, 5))),
        good.replace("Z\"", "+09:00\""),
        good.replace("]]}", "]],\"extra\":1}"),
        "not json".to_string(),
        // A leading zero; an upstream release after the status was signed.
        status(1, &[(&format!("0{}", newer(&v, 5)), 20)]),
        status(5, &[(&newer(&v, 5), 1)]),
        "[".repeat(50_000),
    ] {
        let j = judge(std::slice::from_ref(&bad), None).unwrap();
        assert_eq!(
            (&j["state"], &j["shown"]),
            (&json!("none"), &json!(false)),
            "{bad:.80}: {j}"
        );
    }
}

/// Opens one instance whose user data directory already holds `prepare`'s doing, with the
/// baseline and statuses given; returns the session, the instance's last judgement.
fn judge_prepared(
    statuses: &[String],
    baseline: Option<&str>,
    prepare: impl FnOnce(&Path),
) -> Option<(Session, Value)> {
    let src = app_under_test()?;
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, baseline);
    let session = Session::new();
    prepare(session.udd.path());
    let app = session.open(
        &copy,
        NOW,
        statuses,
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=none")],
        &[],
        true,
    );
    let j = app.judgement();
    app.quit();
    Some((session, j))
}

/// Something that is not a regular file where the saved status goes (a FIFO nobody writes):
/// the judge does not wait on it; it judges from the baseline, and the browser still quits.
#[test]
#[ignore]
fn a_fifo_in_place_of_the_saved_file_blocks_nothing() {
    let Some(src) = app_under_test() else { return };
    let v = own_version(&src);
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, Some(&status(1, &[(&newer(&v, 5), 20)])));
    let session = Session::new();
    run(Command::new("mkfifo").arg(session.udd.path().join("Pegboard Update Status")));
    let app = session.open(
        &copy,
        NOW,
        &[],
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=none")],
        &[],
        true,
    );
    let j = app.judgement();
    assert_eq!(
        (&j["state"], &j["days"], &j["shown"]),
        (&json!("late"), &json!(20), &json!(true)),
        "{j}"
    );
    // A normal quit (SIGTERM) ends the browser.
    let flag = format!("--user-data-dir={}", session.udd.path().display());
    let _ = Command::new("pkill")
        .args(["-TERM", "-f", "--"])
        .arg(&flag)
        .output();
    let deadline = Instant::now() + Duration::from_secs(20);
    while Command::new("pgrep")
        .args(["-f", "--"])
        .arg(&flag)
        .output()
        .is_ok_and(|o| o.status.success())
    {
        assert!(Instant::now() < deadline, "the browser did not quit");
        std::thread::sleep(Duration::from_millis(200));
    }
    app.quit();
}

/// A saved file someone else wrote (same user) with a later status that leaves out the release
/// the baseline knows of does not hide it: lateness is judged over every release taken. And a
/// saved status ahead of the clock is not judged with.
#[test]
#[ignore]
fn a_forged_saved_status_does_not_hide_a_known_release() {
    let Some(v) = own() else { return };
    let baseline = status(2, &[(&newer(&v, 5), 20), (&v, 40)]);
    let forged = status(0, &[(&v, 40)]);
    let write = |text: String| {
        move |udd: &Path| {
            let file = json!({"status": text}).to_string();
            std::fs::write(udd.join("Pegboard Update Status"), file).unwrap();
        }
    };
    let (_, j) = judge_prepared(&[], Some(&baseline), write(forged)).unwrap();
    assert_eq!(
        (&j["state"], &j["days"], &j["shown"]),
        (&json!("late"), &json!(20), &json!(true)),
        "{j}"
    );
    assert_eq!(
        j["signedAt"],
        days_ago(0),
        "the forged status is the current one: {j}"
    );
    // Signed ahead of the clock: the baseline is judged.
    let ahead = status(-1, &[(&v, 40)]);
    let (_, j) = judge_prepared(&[], Some(&baseline), write(ahead)).unwrap();
    assert_eq!(
        (&j["state"], &j["signedAt"]),
        (&json!("late"), &json!(days_ago(2))),
        "{j}"
    );
}

/// Sparkle's recovery mode hands over a feed whose signature did not verify
/// (signingValidationStatus Failed): its status is ignored, so an old verified status still
/// turns stale after S days, and a shown notice stays.
#[test]
#[ignore]
fn unverified_feeds_are_ignored_and_stale_still_shows() {
    let Some(v) = own() else { return };
    let fresh_ok = status(0, &[(&v, 10)]);
    let j = judge(
        &[format!("unverified {fresh_ok}")],
        Some(&status(22, &[(&v, 30)])),
    )
    .unwrap();
    assert_eq!(
        (&j["state"], &j["days"], &j["shown"]),
        (&json!("stale"), &json!(22), &json!(true)),
        "{j}"
    );
    // A verified late status, then an unverified one that would say ok: still late.
    let j = judge(
        &[
            status(1, &[(&newer(&v, 5), 20)]),
            format!("unverified {fresh_ok}"),
        ],
        None,
    )
    .unwrap();
    assert_eq!(
        (&j["state"], &j["shown"]),
        (&json!("late"), &json!(true)),
        "{j}"
    );
}

#[test]
#[ignore]
fn the_notice_takes_no_focus() {
    let Some(src) = app_under_test() else { return };
    let v = own_version(&src);
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, None);
    let session = Session::new();
    let app = session.open(
        &copy,
        NOW,
        &[status(1, &[(&newer(&v, 5), 20)])],
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=none")],
        &[],
        true,
    );
    let e = app.wait("outdated_notice", START, |_| true);
    assert_eq!(e["profile"], "Default", "{e}");
    let before = &e["keyWindowProfileBefore"];
    assert_eq!(&e["keyWindowProfileAt0"], before, "{e}");
    assert_eq!(&e["keyWindowProfileAt200ms"], before, "{e}");
    assert_eq!(e["appActiveAt0"], e["appActiveBefore"], "{e}");
    assert_eq!(e["appActiveAt200ms"], e["appActiveBefore"], "{e}");
    let looks = e["buttonsLook"].as_array().unwrap_or_else(|| panic!("{e}"));
    let close = looks.iter().find(|b| b["label"] == "닫기").unwrap();
    assert_eq!(close["style"], "prominent", "{e}");
    assert!(looks.iter().any(|b| b["label"] == "업데이트 확인"), "{e}");
    app.quit();
}

#[test]
#[ignore]
fn agent_windows_never_get_the_notice() {
    let Some(src) = app_under_test() else { return };
    let v = own_version(&src);
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, None);
    let session = Session::new();
    // Only an agent profile's window.
    let app = session.open(
        &copy,
        NOW,
        &[status(1, &[(&newer(&v, 5), 20)])],
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=none")],
        &["--profile-directory=PegboardAgent"],
        true,
    );
    let j = app.judgement();
    assert_eq!(
        (&j["state"], &j["shown"]),
        (&json!("late"), &json!(true)),
        "{j}"
    );
    std::thread::sleep(Duration::from_secs(5));
    assert!(
        session.dialog("outdated_notice").is_empty(),
        "shown over an agent window"
    );
    // A person's window opens: the notice goes there.
    run(
        Command::new(pegboard_core::browser::fork_executable(&copy.app))
            .arg(format!("--user-data-dir={}", session.udd.path().display()))
            .arg("--profile-directory=Default")
            .arg("about:blank"),
    );
    let e = app.wait("outdated_notice", START, |_| true);
    assert_eq!(e["profile"], "Default", "{e}");
    app.quit();
}

#[test]
#[ignore]
fn close_snoozes_for_a_day() {
    let Some(src) = app_under_test() else { return };
    let v = own_version(&src);
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, None);
    let session = Session::new();
    let late = [status(1, &[(&newer(&v, 5), 20)])];
    let app = session.open(
        &copy,
        NOW,
        &late,
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=close")],
        &[],
        true,
    );
    let closed = app.wait("outdated_notice_closed", START, |_| true);
    assert_eq!(closed["pressed"], "close", "{closed}");
    // The saved file is written in the background: a moment before quitting.
    std::thread::sleep(Duration::from_secs(2));
    drop(app);
    // The same time again: not shown.
    let _ = std::fs::remove_file(session.dialog_log());
    let app = session.open(
        &copy,
        NOW,
        &[],
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=none")],
        &[],
        true,
    );
    let j = app.judgement();
    assert_eq!(
        (&j["state"], &j["shown"], &j["snoozed"]),
        (&json!("late"), &json!(false), &json!(true)),
        "{j}"
    );
    drop(app);
    // 25 hours later: shown again.
    let _ = std::fs::remove_file(session.dialog_log());
    let later = "2026-12-21T01:00:00Z";
    let app = session.open(
        &copy,
        later,
        &[],
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=none")],
        &[],
        true,
    );
    let j = app.judgement();
    assert_eq!(
        (&j["state"], &j["shown"]),
        (&json!("late"), &json!(true)),
        "{j}"
    );
    app.quit();
}

#[test]
#[ignore]
fn check_button_starts_a_sparkle_check() {
    let Some(src) = app_under_test() else { return };
    let v = own_version(&src);
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, None);
    let session = Session::new();
    let app = session.open(
        &copy,
        NOW,
        &[status(1, &[(&newer(&v, 5), 20)])],
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=check")],
        &[],
        true,
    );
    let closed = app.wait("outdated_notice_closed", START, |_| true);
    assert_eq!(closed["pressed"], "check", "{closed}");
    let deadline = Instant::now() + START;
    loop {
        let checks: Vec<Value> = Session::entries(&session.updater_log())
            .into_iter()
            .filter(|e| e["stage"] == "check")
            .collect();
        if let Some(c) = checks.first() {
            assert_eq!(c["by"], "outdated_notice", "{c}");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no check: {:?}",
            Session::entries(&session.updater_log())
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    app.quit();
}

#[test]
#[ignore]
fn no_judgement_without_the_updater() {
    let Some(src) = app_under_test() else { return };
    let v = own_version(&src);
    let _defaults = Defaults::save();
    let copy = AppCopy::new(&src, None);
    let session = Session::new();
    let app = session.open(
        &copy,
        NOW,
        &[status(1, &[(&newer(&v, 5), 20)])],
        &[("PEGBOARD_TEST_DIALOG_ANSWER", "*=none")],
        &[],
        false,
    );
    // The updater says it did not start; then nothing is judged.
    let deadline = Instant::now() + START;
    while Session::entries(&session.updater_log()).is_empty() {
        assert!(Instant::now() < deadline, "no updater line");
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_secs(5));
    assert!(
        session.dialog("outdated").is_empty(),
        "{:?}",
        session.dialog("outdated")
    );
    assert!(session.dialog("outdated_notice").is_empty());
    app.quit();
}
