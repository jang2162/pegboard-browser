//! Phase 3b task 6: the product name in the browser's own strings is Pegboard, in English and
//! in a translation (the generated `rebrand-strings (generated)` commit, which also rewrites
//! the translation IDs; if those were wrong the Korean page would fall back to English).
//! Task 9: sign-in to the browser and the built-in password manager are off by default
//! (`//pegboard/browser_parts/profile_defaults.h`), in every profile, from the first window.
//! Phase 3c task 10: the help page shows no Chromium update status (Sparkle updates the app;
//! Chromium's own updater is not in the app, so its check could only fail).
//! Phase 3d task 1: chrome://version and the help page show the release version
//! (`<Chromium>-pb.<N>`, "Official Build") only when the app's `Info.plist` has a well-formed
//! `PegboardVersion` (release builds; the tests put it in an APFS clone of the app), the user
//! agent is the same either way, and the web UI's product logos are Pegboard's
//! (`browser/branding/webui`).
//!
//! Fork only: `PEGBOARD_TEST_HOOKS=1 PEGBOARD_TEST_BROWSER=fork:<Pegboard.app> cargo test -p
//! pegboard-core --test e2e_branding -- --ignored --test-threads=1`. Without a fork the tests
//! print a line and pass. The browser is launched with its DevTools on a pipe, no daemon, a
//! temporary profile and the mock keychain; the UI language comes from `-AppleLanguages`
//! (on macOS the browser takes its locale from Cocoa, not from `--lang`).
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use pegboard_core::browser::{fork_executable, test_fork_binary, DevToolsPipes};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::pipe;
use tokio::process::{Child, Command};
use tokio::time::Instant;

const LIMIT: Duration = Duration::from_secs(10);

/// The DevTools pipe of a launched fork (NUL-terminated JSON messages).
struct PipeLink {
    read: pipe::Receiver,
    write: pipe::Sender,
    buf: Vec<u8>,
    next_id: u64,
}

impl PipeLink {
    /// Launches the fork whose UI language is `lang` (a macOS language code).
    fn launch(binary: &Path, user_data_dir: &Path, lang: &str) -> (Child, PipeLink) {
        let pipes = DevToolsPipes::new().unwrap();
        let mut cmd = Command::new(fork_executable(binary));
        cmd.arg("-AppleLanguages")
            .arg(format!("({lang})"))
            .arg(format!("--user-data-dir={}", user_data_dir.display()))
            .arg("--remote-debugging-pipe")
            .arg("--pegboard-no-daemon")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--use-mock-keychain")
            .args(pegboard_core::browser::fork_test_args::<&str>(&[]))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        // SAFETY: the closure only makes async-signal-safe system calls.
        unsafe { cmd.pre_exec(pipes.child_setup()) };
        let child = cmd.spawn().unwrap();
        let (read, write) = pipes.into_parent_ends();
        let link = PipeLink {
            read: pipe::Receiver::from_owned_fd(read).unwrap(),
            write: pipe::Sender::from_owned_fd(write).unwrap(),
            buf: Vec::new(),
            next_id: 0,
        };
        (child, link)
    }

    /// Sends a command and returns its `result` (events are dropped). The first call may wait
    /// for the browser to start reading its pipe.
    async fn call(&mut self, session: Option<&str>, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        let mut bytes = msg.to_string().into_bytes();
        bytes.push(0);
        self.write.write_all(&bytes).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            while let Some(end) = self.buf.iter().position(|&b| b == 0) {
                let raw: Vec<u8> = self.buf.drain(..=end).collect();
                let v: Value = serde_json::from_slice(&raw[..end]).unwrap();
                if v["id"] == json!(id) {
                    return match v.get("result") {
                        Some(r) => r.clone(),
                        None => panic!("{method} failed: {v}"),
                    };
                }
            }
            self.buf.reserve(64 * 1024);
            match tokio::time::timeout_at(deadline, self.read.read_buf(&mut self.buf)).await {
                Err(_) => panic!("no answer to {method}"),
                Ok(Ok(0)) => panic!("pipe closed"),
                Ok(Err(e)) => panic!("pipe error: {e}"),
                Ok(Ok(_)) => {}
            }
        }
    }
}

impl PipeLink {
    /// A flat session on the page `target`.
    async fn attach(&mut self, target: &str) -> String {
        self.call(
            None,
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
        )
        .await["sessionId"]
            .as_str()
            .unwrap()
            .to_string()
    }

    /// Navigates `session`'s page to `url` and returns what `script` gives there once it is
    /// not null (within the time limit).
    async fn eval_at(&mut self, session: &str, url: &str, script: &str) -> Value {
        self.call(Some(session), "Page.navigate", json!({ "url": url }))
            .await;
        let deadline = Instant::now() + LIMIT;
        while Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let r = self
                .call(
                    Some(session),
                    "Runtime.evaluate",
                    json!({ "expression": script, "returnByValue": true, "awaitPromise": true }),
                )
                .await;
            let v = r["result"]["value"].clone();
            if !v.is_null() {
                return v;
            }
        }
        panic!("nothing from {url}");
    }

    /// The value of the preference `name` of `session`'s profile
    /// (`chrome://prefs-internals/<name>`).
    async fn pref(&mut self, session: &str, name: &str) -> Value {
        let text = self
            .eval_at(
                session,
                &format!("chrome://prefs-internals/{name}"),
                "document.body && document.body.innerText.trim() !== '' ? document.body.innerText : null",
            )
            .await;
        let text = text.as_str().unwrap();
        serde_json::from_str(text).unwrap_or_else(|_| panic!("{name}: {text}"))
    }

    /// The first page target there is (the startup window's tab), within the time limit.
    async fn first_page(&mut self) -> String {
        let deadline = Instant::now() + LIMIT;
        while Instant::now() < deadline {
            let r = self.call(None, "Target.getTargets", json!({})).await;
            if let Some(t) = r["targetInfos"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["type"] == "page")
            {
                return t["targetId"].as_str().unwrap().to_string();
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("no page");
    }
}

/// The preferences pegboard turns off by default.
const OFF_BY_DEFAULT: [&str; 5] = [
    "signin.allowed",
    "signin.allowed_on_next_startup",
    "credentials_enable_service",
    "credentials_enable_autosignin",
    "credentials_enable_passkeys",
];

/// The values of `OFF_BY_DEFAULT` in `session`'s profile.
async fn off_values(link: &mut PipeLink, session: &str) -> Vec<(String, Value)> {
    let mut values = Vec::new();
    for name in OFF_BY_DEFAULT {
        values.push((name.to_string(), link.pref(session, name).await));
    }
    values
}

fn all_false(values: &[(String, Value)]) -> bool {
    values.iter().all(|(_, v)| v == &json!(false))
}

/// All text on the page, shadow roots included (the settings pages are web components).
const DEEP_TEXT: &str = r#"(() => {
  const out = [];
  const walk = (n) => {
    if (n.nodeType === Node.TEXT_NODE) { out.push(n.textContent); return; }
    if (n.nodeName === 'STYLE' || n.nodeName === 'SCRIPT') return;
    if (n.shadowRoot) walk(n.shadowRoot);
    for (const c of n.childNodes) walk(c);
  };
  walk(document);
  return out.join(' ').replace(/\s+/g, ' ');
})()"#;

/// Opens `url` in a new tab of a fork running in `lang` and returns the page's text once it
/// contains `wait_for` (or whatever it has after the time limit).
async fn page_text(lang: &str, url: &str, wait_for: &str) -> Option<String> {
    page_text_settled(lang, url, wait_for, Duration::ZERO).await
}

/// `page_text`, read again `settle` after `wait_for` showed up (for what the page shows only
/// after an asynchronous answer, such as the help page's update status).
async fn page_text_settled(
    lang: &str,
    url: &str,
    wait_for: &str,
    settle: Duration,
) -> Option<String> {
    let binary = test_fork_binary()?;
    let profile = tempfile::tempdir().unwrap();
    let (_child, mut link) = PipeLink::launch(&binary, profile.path(), lang);
    let text = link.text_of(url, wait_for, settle).await;
    let _ = link.call(None, "Browser.close", json!({})).await;
    Some(text)
}

impl PipeLink {
    /// Opens `url` in a new tab and returns the page's text once it contains `wait_for` (or
    /// whatever it has after the time limit), read again `settle` later when that is not zero.
    async fn text_of(&mut self, url: &str, wait_for: &str, settle: Duration) -> String {
        let target = self
            .call(None, "Target.createTarget", json!({ "url": url }))
            .await["targetId"]
            .as_str()
            .unwrap()
            .to_string();
        let session = self
            .call(
                None,
                "Target.attachToTarget",
                json!({ "targetId": target, "flatten": true }),
            )
            .await["sessionId"]
            .as_str()
            .unwrap()
            .to_string();
        let deadline = Instant::now() + LIMIT;
        let mut text = String::new();
        while Instant::now() < deadline {
            let r = self
                .call(
                    Some(&session),
                    "Runtime.evaluate",
                    json!({ "expression": DEEP_TEXT, "returnByValue": true }),
                )
                .await;
            text = r["result"]["value"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if text.contains(wait_for) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        if !settle.is_zero() {
            tokio::time::sleep(settle).await;
            let r = self
                .call(
                    Some(&session),
                    "Runtime.evaluate",
                    json!({ "expression": DEEP_TEXT, "returnByValue": true }),
                )
                .await;
            text = r["result"]["value"]
                .as_str()
                .unwrap_or_default()
                .to_string();
        }
        text
    }
}

/// "Chromium" left on the page as the product name: everything except the copyright holder
/// and the Chromium project named in the open source notice.
fn product_chromium(text: &str) -> usize {
    text.replace("The Chromium Authors", "")
        .replace("Chromium open source project", "")
        .replace("Chromium 오픈소스 프로젝트", "")
        .matches("Chromium")
        .count()
}

fn head(text: &str) -> String {
    text.chars().take(400).collect()
}

fn skip() {
    println!("SKIPPED: e2e_branding needs PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>");
}

#[tokio::test]
#[ignore]
async fn about_page_says_pegboard_in_english() {
    let Some(text) = page_text("en", "chrome://settings/help", "About Pegboard").await else {
        return skip();
    };
    println!("OBSERVED en: {}", head(&text));
    assert!(text.contains("About Pegboard"), "{text}");
    assert_eq!(product_chromium(&text), 0, "{text}");
}

#[tokio::test]
#[ignore]
async fn about_page_says_pegboard_in_korean() {
    let Some(text) = page_text("ko", "chrome://settings/help", "Pegboard 정보").await else {
        return skip();
    };
    println!("OBSERVED ko: {}", head(&text));
    assert!(text.contains("Pegboard 정보"), "{text}");
    assert!(
        !text.contains("About Pegboard"),
        "fell back to English: {text}"
    );
    assert_eq!(product_chromium(&text), 0, "{text}");
}

/// How long the help page may take to show the update check's answer.
const UPDATE_STATUS_SETTLE: Duration = Duration::from_secs(4);

#[tokio::test]
#[ignore]
async fn help_page_has_no_update_error_in_korean() {
    let Some(text) = page_text_settled(
        "ko",
        "chrome://settings/help",
        "Pegboard 정보",
        UPDATE_STATUS_SETTLE,
    )
    .await
    else {
        return skip();
    };
    println!("OBSERVED ko: {}", head(&text));
    assert!(text.contains("Pegboard 정보"), "{text}");
    assert!(!text.contains("업데이트를 확인하는 동안 오류"), "{text}");
    assert!(!text.contains("오류"), "{text}");
}

#[tokio::test]
#[ignore]
async fn help_page_has_no_update_error_in_english() {
    let Some(text) = page_text_settled(
        "en",
        "chrome://settings/help",
        "About Pegboard",
        UPDATE_STATUS_SETTLE,
    )
    .await
    else {
        return skip();
    };
    println!("OBSERVED en: {}", head(&text));
    assert!(text.contains("About Pegboard"), "{text}");
    assert!(
        !text.contains("An error occurred while checking for updates"),
        "{text}"
    );
    assert!(!text.to_lowercase().contains("error"), "{text}");
}

/// B13: in a person's profile and in an agent profile, sign-in to the browser, password
/// saving, automatic sign-in and passkey saving are off.
#[tokio::test]
#[ignore]
async fn signin_and_password_saving_are_off_by_default() {
    let Some(binary) = test_fork_binary() else {
        return skip();
    };
    let profile = tempfile::tempdir().unwrap();
    let (_child, mut link) = PipeLink::launch(&binary, profile.path(), "en");
    // A new tab of the person's Default profile.
    let tab = link
        .call(None, "Target.createTarget", json!({ "url": "about:blank" }))
        .await["targetId"]
        .as_str()
        .unwrap()
        .to_string();
    let s = link.attach(&tab).await;
    let person = off_values(&mut link, &s).await;
    // An agent profile, made by the domain as the daemon does.
    link.call(None, "Pegboard.claim", json!({})).await;
    let ctx = link
        .call(
            None,
            "Pegboard.openProfileWindow",
            json!({ "profileDirectory": "PegboardAgent" }),
        )
        .await["browserContextId"]
        .as_str()
        .unwrap()
        .to_string();
    let agent_tab = link
        .call(
            None,
            "Pegboard.createGroup",
            json!({ "browserContextId": ctx, "title": "t", "color": "blue" }),
        )
        .await["targetId"]
        .as_str()
        .unwrap()
        .to_string();
    let s = link.attach(&agent_tab).await;
    let agent = off_values(&mut link, &s).await;
    let _ = link.call(None, "Browser.close", json!({})).await;
    println!("OBSERVED Default {person:?}");
    println!("OBSERVED PegboardAgent {agent:?}");
    assert!(all_false(&person), "{person:?}");
    assert!(all_false(&agent), "{agent:?}");
}

/// The first window, right after the browser starts, already sees the defaults (they are
/// set when the profile's preferences are registered, before its services read them).
#[tokio::test]
#[ignore]
async fn the_first_window_sees_the_defaults() {
    let Some(binary) = test_fork_binary() else {
        return skip();
    };
    let profile = tempfile::tempdir().unwrap();
    let (_child, mut link) = PipeLink::launch(&binary, profile.path(), "en");
    let first = link.first_page().await;
    let s = link.attach(&first).await;
    let values = off_values(&mut link, &s).await;
    let _ = link.call(None, "Browser.close", json!({})).await;
    println!("OBSERVED first window {values:?}");
    assert!(all_false(&values), "{values:?}");
}

/// The people page offers no sign-in (its profile and Google account rows are those of a
/// browser where sign-in is not allowed), and the browser is not managed.
#[tokio::test]
#[ignore]
async fn the_people_page_offers_no_sign_in() {
    let Some(binary) = test_fork_binary() else {
        return skip();
    };
    const PEOPLE: &str = r#"(() => {
      const found = {};
      const walk = (n) => {
        if (n.nodeType === 1) {
          if (n.id) found['#' + n.id] = true;
          found[n.localName] = true;
        }
        if (n.shadowRoot) walk(n.shadowRoot);
        for (const c of n.childNodes) walk(c);
      };
      walk(document);
      return found['#importDataDialogTrigger'] ? found : null;
    })()"#;
    let profile = tempfile::tempdir().unwrap();
    let (_child, mut link) = PipeLink::launch(&binary, profile.path(), "en");
    let first = link.first_page().await;
    let s = link.attach(&first).await;
    let found = link.eval_at(&s, "chrome://settings/people", PEOPLE).await;
    let text = link
        .call(
            Some(&s),
            "Runtime.evaluate",
            json!({ "expression": DEEP_TEXT, "returnByValue": true }),
        )
        .await["result"]["value"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let management = link
        .eval_at(
            &s,
            "chrome://management",
            &DEEP_TEXT.replace(
                "return out.join(' ')",
                "if (!out.join(' ').includes('managed')) return null; return out.join(' ')",
            ),
        )
        .await;
    let management = management.as_str().unwrap_or_default().to_string();
    let _ = link.call(None, "Browser.close", json!({})).await;
    println!("OBSERVED people page: {}", head(&text));
    println!("OBSERVED management page: {}", head(&management));
    for hidden in [
        "settings-sync-account-control",
        "#edit-profile",
        "#manage-google-account",
    ] {
        assert!(
            found.get(hidden).is_none(),
            "{hidden} is on the page: {text}"
        );
    }
    assert!(!text.contains("Turn on sync"), "{text}");
    // Defaults, not policies: chrome://management says so. (The people page's own text holds
    // hidden "managed by your administrator" notes of the sync settings either way.)
    assert!(
        management.contains("Your browser is not managed"),
        "{management}"
    );
}

/// A value the person chose wins over pegboard's default: saved before the browser starts
/// (as from an earlier run, or the settings' switches), it is the value in effect.
#[tokio::test]
#[ignore]
async fn a_chosen_value_wins_over_the_default() {
    let Some(binary) = test_fork_binary() else {
        return skip();
    };
    let profile = tempfile::tempdir().unwrap();
    let default = profile.path().join("Default");
    std::fs::create_dir_all(&default).unwrap();
    std::fs::write(
        default.join("Preferences"),
        r#"{"credentials_enable_service": true, "signin": {"allowed_on_next_startup": true}}"#,
    )
    .unwrap();
    let (_child, mut link) = PipeLink::launch(&binary, profile.path(), "en");
    let first = link.first_page().await;
    let s = link.attach(&first).await;
    let values = off_values(&mut link, &s).await;
    let _ = link.call(None, "Browser.close", json!({})).await;
    println!("OBSERVED chosen {values:?}");
    let value = |name: &str| values.iter().find(|(n, _)| n == name).unwrap().1.clone();
    assert_eq!(
        value("credentials_enable_service"),
        json!(true),
        "{values:?}"
    );
    assert_eq!(
        value("signin.allowed_on_next_startup"),
        json!(true),
        "{values:?}"
    );
    // (signin.allowed follows it only in a build with a Google OAuth client: this one has
    // none, so upstream never allows sign-in here, CanEnableDiceForBuild.)
    // The rest keep pegboard's default.
    assert_eq!(
        value("credentials_enable_autosignin"),
        json!(false),
        "{values:?}"
    );
}

/// The help page's and chrome://version's text in `lang`, for the app (or app copy) `app`:
/// read once both show the app's Chromium version.
async fn version_pages(app: &Path, lang: &str) -> (String, String) {
    let chromium = chromium_version(app);
    let profile = tempfile::tempdir().unwrap();
    let (_child, mut link) = PipeLink::launch(app, profile.path(), lang);
    let help = link
        .text_of("chrome://settings/help", &chromium, Duration::ZERO)
        .await;
    let version = link
        .text_of("chrome://version", &chromium, Duration::ZERO)
        .await;
    let _ = link.call(None, "Browser.close", json!({})).await;
    println!("OBSERVED {lang} {}: help: {}", app.display(), head(&help));
    println!(
        "OBSERVED {lang} {}: version: {}",
        app.display(),
        head(&version)
    );
    (help, version)
}

/// The app's Chromium version (`CFBundleShortVersionString`, "156.0.8078.109").
fn chromium_version(app: &Path) -> String {
    let out = std::process::Command::new("plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", app.display());
    let v = String::from_utf8(out.stdout).unwrap().trim().to_string();
    assert!(v.split('.').count() == 4, "{v}");
    v
}

/// An APFS clone of the app whose `Info.plist` has `PegboardVersion` = `value`, signed again
/// ad hoc (the bundle's own seal; what is inside stays signed), as release.sh writes it.
struct ReleaseCopy {
    _dir: tempfile::TempDir,
    app: PathBuf,
}

impl ReleaseCopy {
    fn new(src: &Path, value: &str) -> ReleaseCopy {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Pegboard.app");
        let run = |cmd: &mut std::process::Command| {
            let out = cmd.output().unwrap();
            assert!(
                out.status.success(),
                "{cmd:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(std::process::Command::new("cp")
            .arg("-cRp")
            .arg(src)
            .arg(&app));
        run(std::process::Command::new("plutil")
            .args(["-replace", "PegboardVersion", "-string", value])
            .arg(app.join("Contents/Info.plist")));
        run(std::process::Command::new("codesign")
            .args(["--force", "-s", "-"])
            .arg(&app));
        ReleaseCopy { _dir: dir, app }
    }
}

/// The text chrome://version and the help page say for a Developer Build.
const DEV_KO: &str = "개발자 빌드";
const OFFICIAL_KO: &str = "공식 빌드";

/// D14: a development app (no `PegboardVersion`) shows Chromium's version as a Developer
/// Build, with no `-pb.` anywhere.
#[tokio::test]
#[ignore]
async fn dev_build_says_developer_build() {
    let Some(app) = test_fork_binary() else {
        return skip();
    };
    let chromium = chromium_version(&app);
    let (help, version) = version_pages(&app, "ko").await;
    for (page, text) in [("help", &help), ("version", &version)] {
        assert!(text.contains(&chromium), "{page}: {text}");
        assert!(text.contains(DEV_KO), "{page}: {text}");
        assert!(!text.contains(OFFICIAL_KO), "{page}: {text}");
        assert!(!text.contains("-pb."), "{page}: {text}");
    }
}

/// D14: with the release `Info.plist` value, both pages show `<Chromium>-pb.<N>` and
/// "Official Build", in Korean and in English.
#[tokio::test]
#[ignore]
async fn release_plist_shows_the_release_version() {
    let Some(app) = test_fork_binary() else {
        return skip();
    };
    let release = format!("{}-pb.99", chromium_version(&app));
    let copy = ReleaseCopy::new(&app, &release);
    let (help, version) = version_pages(&copy.app, "ko").await;
    for (page, text) in [("help", &help), ("version", &version)] {
        assert!(text.contains(&release), "{page}: {text}");
        assert!(text.contains(OFFICIAL_KO), "{page}: {text}");
        assert!(!text.contains(DEV_KO), "{page}: {text}");
    }
    let (help, version) = version_pages(&copy.app, "en").await;
    for (page, text) in [("help", &help), ("version", &version)] {
        assert!(text.contains(&release), "{page}: {text}");
        // (chrome://version's text reads "( Official Build )": its parts are separate nodes.)
        assert!(text.contains("Official Build"), "{page}: {text}");
        assert!(!text.contains("Developer Build"), "{page}: {text}");
    }
}

/// D14: a `PegboardVersion` without the release form is not shown: the pages stay those of a
/// Developer Build.
#[tokio::test]
#[ignore]
async fn a_malformed_plist_version_is_ignored() {
    let Some(app) = test_fork_binary() else {
        return skip();
    };
    let chromium = chromium_version(&app);
    for value in [
        "evil<b>".to_string(),
        format!("{chromium}-pb.4 extra"),
        format!("{chromium}-pb."),
        format!("{chromium}.1-pb.4"),
    ] {
        let copy = ReleaseCopy::new(&app, &value);
        let (help, version) = version_pages(&copy.app, "ko").await;
        for (page, text) in [("help", &help), ("version", &version)] {
            assert!(text.contains(&chromium), "{value} {page}: {text}");
            assert!(text.contains(DEV_KO), "{value} {page}: {text}");
            assert!(!text.contains(OFFICIAL_KO), "{value} {page}: {text}");
            assert!(!text.contains("-pb."), "{value} {page}: {text}");
            assert!(!text.contains("evil"), "{value} {page}: {text}");
        }
    }
}

/// The user agent a page sees in the app at `app`.
async fn user_agent(app: &Path) -> String {
    let profile = tempfile::tempdir().unwrap();
    let (_child, mut link) = PipeLink::launch(app, profile.path(), "en");
    let tab = link.first_page().await;
    let s = link.attach(&tab).await;
    let ua = link
        .eval_at(&s, "about:blank", "navigator.userAgent")
        .await
        .as_str()
        .unwrap()
        .to_string();
    let _ = link.call(None, "Browser.close", json!({})).await;
    ua
}

/// D14: the release version is for the two pages only: the user agent is the same with and
/// without it and has no `-pb`.
#[tokio::test]
#[ignore]
async fn user_agent_is_unchanged() {
    let Some(app) = test_fork_binary() else {
        return skip();
    };
    let copy = ReleaseCopy::new(&app, &format!("{}-pb.99", chromium_version(&app)));
    let dev = user_agent(&app).await;
    let release = user_agent(&copy.app).await;
    println!("OBSERVED dev UA {dev}");
    println!("OBSERVED release UA {release}");
    assert_eq!(dev, release);
    assert!(!dev.contains("-pb"), "{dev}");
}

/// The URL of the image a page shows as its logo (`currentSrc` of the first `<img>` matching
/// the CSS `selector`, shadow roots included), once it has loaded.
fn logo_src_script(selector: &str) -> String {
    format!(
        r#"(() => {{
  const walk = (n) => {{
    if (n.nodeType === 1 && n.matches({selector:?}))
      return n.complete && n.naturalWidth > 0 ? n.currentSrc : null;
    if (n.shadowRoot) {{ const r = walk(n.shadowRoot); if (r) return r; }}
    for (const c of n.childNodes) {{ const r = walk(c); if (r) return r; }}
    return null;
  }};
  return walk(document);
}})()"#
    )
}

/// In an image document, whether the image's pixels equal those of the PNG `data_url`
/// (both drawn at their natural size): `{{w, h, rw, rh, differing}}`, or `{{error}}` when the PNG
/// does not load. (`Image.decode()` never settled in an image document; `onload` does.)
fn same_pixels_script(data_url: &str) -> String {
    format!(
        r#"(async () => {{
  const pixels = (img) => {{
    const c = document.createElement('canvas');
    c.width = img.naturalWidth; c.height = img.naturalHeight;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    return g.getImageData(0, 0, c.width, c.height).data;
  }};
  const page = document.images[0];
  if (!page || !page.complete || page.naturalWidth === 0) return null;
  const ref = new Image();
  const loaded = new Promise((done) => {{
    ref.onload = () => done('loaded');
    ref.onerror = () => done('error');
    setTimeout(() => done('timeout'), 5000);
  }});
  ref.src = {data_url:?};
  const how = await loaded;
  if (how !== 'loaded') return {{ error: how }};
  const a = pixels(page), b = pixels(ref);
  let differing = 0;
  if (a.length === b.length) {{
    for (let i = 0; i < a.length; i += 4) {{
      if (Math.abs(a[i] - b[i]) > 2 || Math.abs(a[i + 1] - b[i + 1]) > 2 ||
          Math.abs(a[i + 2] - b[i + 2]) > 2 || Math.abs(a[i + 3] - b[i + 3]) > 2) differing++;
    }}
  }}
  return {{ w: page.naturalWidth, h: page.naturalHeight, rw: ref.naturalWidth,
           rh: ref.naturalHeight, differing }};
}})()"#
    )
}

/// The committed web UI logo for a `chrome://theme/<resource>[@2x]` URL.
fn webui_logo_file(url: &str) -> PathBuf {
    let path = url.strip_prefix("chrome://theme/").unwrap_or(url);
    let (resource, scale) = match path.strip_suffix("@2x") {
        Some(r) => (r, "200"),
        None => (path.strip_suffix("@1x").unwrap_or(path), "100"),
    };
    let file = match resource {
        "current-channel-logo" | "IDR_PRODUCT_LOGO_32" => {
            "chrome/app/theme/default_{s}_percent/chromium/product_logo_32.png"
        }
        "IDR_PRODUCT_LOGO" => "components/resources/default_{s}_percent/chromium/product_logo.png",
        "IDR_PRODUCT_LOGO_WHITE" => {
            "components/resources/default_{s}_percent/chromium/product_logo_white.png"
        }
        other => panic!("no committed logo for {other} ({url})"),
    };
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../browser/branding/webui")
        .join(file.replace("{s}", scale))
}

/// D15: the logo the help page (`chrome://theme/current-channel-logo`) and chrome://version
/// (`IDR_PRODUCT_LOGO`, or its white form in dark mode) show is the committed Pegboard logo:
/// the served image and the committed PNG, drawn in the same page, have the same pixels.
#[tokio::test]
#[ignore]
async fn about_logo_is_pegboards() {
    let Some(app) = test_fork_binary() else {
        return skip();
    };
    let profile = tempfile::tempdir().unwrap();
    let (_child, mut link) = PipeLink::launch(&app, profile.path(), "en");
    let tab = link.first_page().await;
    let s = link.attach(&tab).await;
    let mut checked = Vec::new();
    for (page, selector) in [
        ("chrome://settings/help", "img#productLogo"),
        ("chrome://version", "#logo img"),
    ] {
        let src = link.eval_at(&s, page, &logo_src_script(selector)).await;
        let src = src.as_str().unwrap().to_string();
        let file = webui_logo_file(&src);
        let data_url = format!(
            "data:image/png;base64,{}",
            data_encoding::BASE64.encode(&std::fs::read(&file).unwrap())
        );
        let r = link.eval_at(&s, &src, &same_pixels_script(&data_url)).await;
        println!("OBSERVED {page}: {src} vs {}: {r}", file.display());
        checked.push((page, src, r));
    }
    let _ = link.call(None, "Browser.close", json!({})).await;
    for (page, src, r) in checked {
        assert!(r["error"].is_null(), "{page} {src}: {r}");
        assert_eq!(r["w"], r["rw"], "{page} {src}: {r}");
        assert_eq!(r["h"], r["rh"], "{page} {src}: {r}");
        assert_eq!(r["differing"], json!(0), "{page} {src}: {r}");
    }
}

/// In the current page: whether the image at `url` and the SVG `data_url`, both drawn at
/// 96 x 96, have the same pixels: `{{loaded, differing, opaque}}` (opaque: pixels the served
/// image covers, so an empty image does not pass), or `{{error}}`.
fn same_svg_pixels_script(url: &str, data_url: &str) -> String {
    format!(
        r#"(async () => {{
  const load = (src) => new Promise((done) => {{
    const img = new Image();
    img.onload = () => done(img);
    img.onerror = () => done(null);
    setTimeout(() => done(null), 5000);
    img.src = src;
  }});
  const pixels = (img) => {{
    const c = document.createElement('canvas');
    c.width = 96; c.height = 96;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0, 96, 96);
    return g.getImageData(0, 0, 96, 96).data;
  }};
  const [a, b] = await Promise.all([load({url:?}), load({data_url:?})]);
  if (!a) return {{ error: 'served image did not load' }};
  if (!b) return {{ error: 'committed image did not load' }};
  const pa = pixels(a), pb = pixels(b);
  let differing = 0, opaque = 0;
  for (let i = 0; i < pa.length; i += 4) {{
    if (pa[i + 3] > 128) opaque++;
    if (Math.abs(pa[i] - pb[i]) > 2 || Math.abs(pa[i + 1] - pb[i + 1]) > 2 ||
        Math.abs(pa[i + 2] - pb[i + 2]) > 2 || Math.abs(pa[i + 3] - pb[i + 3]) > 2) differing++;
  }}
  return {{ loaded: true, differing, opaque }};
}})()"#
    )
}

fn svg_data_url(tree_path: &str) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../browser/branding/webui")
        .join(tree_path);
    format!(
        "data:image/svg+xml;base64,{}",
        data_encoding::BASE64.encode(&std::fs::read(&file).unwrap())
    )
}

/// The vector logos (3d, after task 1): in dark mode the WebUI toolbar (settings) shows
/// `chrome://resources/images/chrome_logo_dark.svg`, and it is the committed Pegboard SVG;
/// `IDR_PRODUCT_LOGO_SVG` (the profile picker's `picker_logo.svg`) is too.
#[tokio::test]
#[ignore]
async fn vector_logos_are_pegboards() {
    let Some(app) = test_fork_binary() else {
        return skip();
    };
    let profile = tempfile::tempdir().unwrap();
    let (_child, mut link) = PipeLink::launch(&app, profile.path(), "en");
    let tab = link.first_page().await;
    let s = link.attach(&tab).await;
    link.call(
        Some(&s),
        "Emulation.setEmulatedMedia",
        json!({"features": [{"name": "prefers-color-scheme", "value": "dark"}]}),
    )
    .await;
    let toolbar = link
        .eval_at(
            &s,
            "chrome://settings",
            &logo_src_script("img#product-logo"),
        )
        .await;
    let dark = link
        .eval_at(
            &s,
            "chrome://settings",
            &same_svg_pixels_script(
                "chrome://resources/images/chrome_logo_dark.svg",
                &svg_data_url("ui/webui/resources/images/chrome_logo_dark.svg"),
            ),
        )
        .await;
    let product = link
        .eval_at(
            &s,
            "chrome://profile-picker",
            &same_svg_pixels_script(
                "chrome://profile-picker/picker_logo.svg",
                &svg_data_url("chrome/app/theme/chromium/product_logo.svg"),
            ),
        )
        .await;
    println!("OBSERVED toolbar logo (dark): {toolbar}; dark svg: {dark}; product svg: {product}");
    let _ = link.call(None, "Browser.close", json!({})).await;
    assert_eq!(
        toolbar.as_str(),
        Some("chrome://resources/images/chrome_logo_dark.svg"),
        "{toolbar}"
    );
    for (what, r) in [
        ("chrome_logo_dark.svg", &dark),
        ("IDR_PRODUCT_LOGO_SVG", &product),
    ] {
        assert!(r["error"].is_null(), "{what}: {r}");
        assert_eq!(r["differing"], json!(0), "{what}: {r}");
        assert!(r["opaque"].as_u64().unwrap() > 1000, "{what}: {r}");
    }
}
