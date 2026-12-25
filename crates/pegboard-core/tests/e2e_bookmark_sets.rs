//! Bookmark sets (phase 3-2 design, "시험 훅"): a person's profile shows one of several bookmark
//! folders on its bookmark bar, chosen from a selector at the bar's left. Measured on the fork
//! through its browser-side test hook: the browser runs each line of the command file
//! (`PEGBOARD_TEST_BOOKMARK_COMMANDS`) through the functions the bookmark manager, the bar
//! and the selector use, and logs the result and what a person would see
//! (`PEGBOARD_TEST_BOOKMARK_LOG`). Every test needs `PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>`
//! (a test hook build) and is skipped otherwise; each launches its own fork on a fresh user
//! data directory, with its DevTools on a pipe (for agent profiles and tabs).
//!
//! Run in a GUI session: `PEGBOARD_TEST_BROWSER=fork:<app> cargo test -p pegboard-core --test
//! e2e_bookmark_sets -- --ignored --test-threads=1`.
mod common;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use pegboard_core::browser::{fork_executable, test_fork_binary, DevToolsPipes};
use pegboard_core::cdp::{page_targets, CdpConn};
use pegboard_core::link::BrowserLink;
use serde_json::{json, Value};
use tokio::process::{Child, Command};

const AGENT: &str = "PegboardAgent";
/// The container folder's fixed UUID (design K3).
const CONTAINER: &str = "31a36e41-9c43-4ed9-8cc0-03df17ddcb53";
const PREF: &str = "pegboard.bookmark_sets.selected";

/// A fork launched by the test with the bookmark test hook. The browser is killed when this
/// is dropped.
struct Fork {
    link: BrowserLink,
    exe: PathBuf,
    udd: PathBuf,
    hook: tempfile::TempDir,
    next: Cell<u64>,
    _child: Child,
    env: common::Env,
}

impl Fork {
    /// The fork on a fresh user data directory, or `None` (the test is skipped) without
    /// `PEGBOARD_TEST_BROWSER=fork:…`.
    async fn start() -> Option<Fork> {
        Fork::start_with(&[]).await
    }

    async fn start_with(extra: &[&str]) -> Option<Fork> {
        std::env::set_var("PEGBOARD_TEST_HOOKS", "1");
        let Some(binary) = test_fork_binary() else {
            eprintln!("skipped: needs PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>");
            return None;
        };
        let f = Fork::launch(&binary, common::env(), extra);
        f.ready().await;
        Some(f)
    }

    /// The fork of `binary` on the user data directory of `env`, the person's `Default`
    /// profile showing its bookmark bar on every tab (so that its windows have one).
    fn launch(binary: &Path, env: common::Env, extra: &[&str]) -> Fork {
        let exe = fork_executable(binary);
        let udd = env.paths.chrome_udd.clone();
        let prefs = udd.join("Default/Preferences");
        if !prefs.exists() {
            std::fs::create_dir_all(prefs.parent().unwrap()).unwrap();
            std::fs::write(&prefs, r#"{"bookmark_bar": {"show_on_all_tabs": true}}"#).unwrap();
        }
        // New command and log files for each launch: the browser runs a command file from
        // its first line.
        let hook = tempfile::tempdir().unwrap();
        std::fs::write(hook.path().join("commands.jsonl"), "").unwrap();
        let _vars = [
            common::EnvVar::set(
                "PEGBOARD_TEST_BOOKMARK_COMMANDS",
                hook.path().join("commands.jsonl").to_str().unwrap(),
            ),
            common::EnvVar::set(
                "PEGBOARD_TEST_BOOKMARK_LOG",
                hook.path().join("log.jsonl").to_str().unwrap(),
            ),
        ];
        let pipes = DevToolsPipes::new().unwrap();
        let mut cmd = Command::new(&exe);
        cmd.arg(format!("--user-data-dir={}", udd.display()))
            .arg("--remote-debugging-pipe")
            .arg("--pegboard-no-daemon")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--use-mock-keychain")
            .args(pegboard_core::browser::fork_test_args(extra))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            // Kept for a failing test to show (a crash's last lines).
            .stderr(std::fs::File::create(hook.path().join("stderr.txt")).unwrap())
            .kill_on_drop(true);
        // SAFETY: the closure only makes async-signal-safe system calls.
        unsafe { cmd.pre_exec(pipes.child_setup()) };
        let child = cmd.spawn().unwrap();
        let (read, write) = pipes.into_parent_ends();
        Fork {
            link: BrowserLink::pipe(read, write).unwrap(),
            exe,
            udd,
            hook,
            next: Cell::new(1),
            _child: child,
            env,
        }
    }

    /// Waits until the hook answers and a window of `Default` with its bar is there.
    async fn ready(&self) {
        for _ in 0..60 {
            let s = self.try_cmd(json!({"cmd": "state"}), 2).await;
            if let Some(s) = s {
                if window_of(&s["state"], "Default", false).is_some_and(|w| w["bar"] == true) {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let log = read(&self.hook.path().join("log.jsonl"));
        let err = read(&self.hook.path().join("stderr.txt"));
        let tail: Vec<&str> = err.lines().rev().take(40).collect();
        panic!(
            "the browser's bookmark test hook did not answer with a Default window\n\
             last log line: {}\nstderr (last lines, newest first):\n{}",
            log.lines().last().unwrap_or("(none)"),
            tail.join("\n")
        );
    }

    /// Runs `command` and returns its log entry (within `secs`), or `None`.
    async fn try_cmd(&self, mut command: Value, secs: u64) -> Option<Value> {
        let id = self.next.get();
        self.next.set(id + 1);
        command["id"] = json!(id);
        let file = self.hook.path().join("commands.jsonl");
        let mut text = std::fs::read_to_string(&file).unwrap();
        text.push_str(&command.to_string());
        text.push('\n');
        std::fs::write(&file, text).unwrap();
        let log = self.hook.path().join("log.jsonl");
        for _ in 0..secs * 20 {
            if let Ok(text) = std::fs::read_to_string(&log) {
                for line in text.lines() {
                    if let Ok(v) = serde_json::from_str::<Value>(line) {
                        if v["id"] == json!(id) {
                            return Some(v);
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        None
    }

    /// Runs `command` and returns its log entry.
    async fn cmd(&self, command: Value) -> Value {
        let c = command.clone();
        self.try_cmd(command, 30).await.unwrap_or_else(|| {
            let err = read(&self.hook.path().join("stderr.txt"));
            let tail: Vec<&str> = err.lines().rev().take(40).collect();
            panic!(
                "no answer to {c}; stderr, newest first:\n{}",
                tail.join("\n")
            )
        })
    }

    /// Runs `command`, which must succeed.
    async fn ok(&self, command: Value) -> Value {
        let e = self.cmd(command.clone()).await;
        assert_eq!(e["ok"], true, "{command} failed: {}", e["error"]);
        e
    }

    /// Runs `command`, which must fail; returns its error.
    async fn err(&self, command: Value) -> String {
        let e = self.cmd(command.clone()).await;
        assert_eq!(e["ok"], false, "{command} succeeded: {e}");
        e["error"].as_str().unwrap().to_string()
    }

    async fn state(&self) -> Value {
        self.ok(json!({"cmd": "state"})).await["state"].clone()
    }

    /// Makes a set in `Default` (it is then shown) and returns its UUID.
    async fn create(&self, name: &str) -> String {
        uuid_of(&self.ok(json!({"cmd": "sets.create", "name": name})).await)
    }

    /// Adds a bookmark (with `url`) or a folder to `parent`; returns its UUID.
    async fn add(&self, parent: &str, title: &str, url: Option<&str>) -> String {
        let mut c = json!({"cmd": "model.add", "parent": parent, "title": title});
        if let Some(u) = url {
            c["url"] = json!(u);
        }
        uuid_of(&self.ok(c).await)
    }

    async fn tree(&self) -> Value {
        self.ok(json!({"cmd": "model.tree"})).await["result"].clone()
    }

    /// A new virtual connection that owns the Pegboard domain.
    async fn control(&self) -> CdpConn {
        let c = CdpConn::over(&self.link).await.unwrap();
        c.send("Pegboard.claim", json!({}), None).await.unwrap();
        c
    }

    /// Opens a window of the agent profile `dir` (made when missing); returns its context.
    async fn agent_window(&self, c: &CdpConn, dir: &str) -> String {
        let r = c
            .send(
                "Pegboard.openProfileWindow",
                json!({ "profileDirectory": dir }),
                None,
            )
            .await
            .unwrap();
        r["browserContextId"].as_str().unwrap().to_string()
    }

    /// The browser context of the person's profile `dir` once it is loaded.
    async fn context_of(&self, c: &CdpConn, dir: &str) -> String {
        for _ in 0..100 {
            let r = c
                .send("Pegboard.getProfiles", json!({}), None)
                .await
                .unwrap();
            for p in r["profiles"].as_array().unwrap() {
                if p["profileDirectory"] == dir {
                    return p["browserContextId"].as_str().unwrap().to_string();
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the profile {dir} was not loaded");
    }

    /// Opens `url` in a new tab of the agent profile's context `ctx` (an agent tab group, as
    /// the daemon makes them) and waits until the tab has it.
    async fn open_agent_tab(&self, c: &CdpConn, ctx: &str, url: &str) {
        let made = c
            .send(
                "Pegboard.createGroup",
                json!({ "browserContextId": ctx, "title": "t", "color": "blue" }),
                None,
            )
            .await
            .unwrap();
        let id = made["targetId"].as_str().unwrap().to_string();
        let session = c
            .send(
                "Target.attachToTarget",
                json!({ "targetId": id, "flatten": true }),
                None,
            )
            .await
            .unwrap()["sessionId"]
            .as_str()
            .unwrap()
            .to_string();
        c.send("Page.navigate", json!({ "url": url }), Some(&session))
            .await
            .unwrap();
        // The star bookmarks the window's active tab.
        c.send("Target.activateTarget", json!({ "targetId": id }), None)
            .await
            .unwrap();
        for _ in 0..100 {
            let t = page_targets(c).await.unwrap();
            if t.iter().any(|t| t.target_id == id && t.url == url) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{url} did not load");
    }

    /// Opens `url` in a new tab of the context `ctx` (the active tab of its window) and waits
    /// until the tab has it.
    async fn open_tab(&self, c: &CdpConn, ctx: &str, url: &str) {
        let made = c
            .send(
                "Target.createTarget",
                json!({ "url": url, "browserContextId": ctx }),
                None,
            )
            .await
            .unwrap();
        let id = made["targetId"].as_str().unwrap().to_string();
        for _ in 0..100 {
            let t = page_targets(c).await.unwrap();
            if t.iter().any(|t| t.target_id == id && t.url == url) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{url} did not load");
    }

    /// Opens a window of the person's profile `dir` (made when missing) the way a person
    /// would: the binary invoked again hands the request to the running browser.
    async fn open_human_profile(&self, c: &CdpConn, dir: &str) {
        let status = tokio::time::timeout(
            Duration::from_secs(20),
            Command::new(&self.exe)
                .arg(format!("--user-data-dir={}", self.udd.display()))
                .arg(format!("--profile-directory={dir}"))
                .arg("--no-first-run")
                .arg("--use-mock-keychain")
                .args(pegboard_core::browser::fork_test_args::<&str>(&[]))
                .arg("about:blank")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status(),
        )
        .await
        .expect("the second invocation did not end")
        .unwrap();
        assert!(status.success(), "{status}");
        self.context_of(c, dir).await;
    }

    /// Quits the browser as a person does (`Browser.close`: the bookmarks and the
    /// preferences are written out) and returns its user data directory's environment.
    async fn quit(self) -> common::Env {
        let c = CdpConn::over(&self.link).await.unwrap();
        let _ = c.send("Browser.close", json!({}), None).await;
        let Fork {
            mut _child, env, ..
        } = self;
        tokio::time::timeout(Duration::from_secs(30), _child.wait())
            .await
            .expect("the browser did not quit")
            .unwrap();
        env
    }

    /// Quits and starts again on the same user data directory.
    async fn restart(self) -> Fork {
        let env = self.quit().await;
        let f = Fork::launch(&test_fork_binary().unwrap(), env, &[]);
        f.ready().await;
        f
    }
}

fn uuid_of(entry: &Value) -> String {
    entry["result"]["uuid"].as_str().unwrap().to_string()
}

fn profile_of<'a>(state: &'a Value, dir: &str) -> &'a Value {
    state["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["dir"] == dir)
        .unwrap_or_else(|| panic!("no profile {dir} in {state}"))
}

fn window_of<'a>(state: &'a Value, dir: &str, incognito: bool) -> Option<&'a Value> {
    state["windows"]
        .as_array()?
        .iter()
        .find(|w| w["profile"] == dir && w["incognito"] == incognito)
}

/// The sets of `dir`: (UUID, name).
fn sets_of(state: &Value, dir: &str) -> Vec<(String, String)> {
    profile_of(state, dir)["sets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["uuid"].as_str().unwrap().to_string(),
                s["name"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn selected(state: &Value, dir: &str) -> String {
    profile_of(state, dir)["selected"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The node `uuid` in a `model.tree` result, and its parent's UUID.
fn find<'a>(tree: &'a Value, uuid: &str) -> Option<(&'a Value, String)> {
    fn walk<'a>(node: &'a Value, uuid: &str) -> Option<(&'a Value, String)> {
        for child in node["children"].as_array()? {
            if child["uuid"] == uuid {
                return Some((child, node["uuid"].as_str().unwrap().to_string()));
            }
            if let Some(found) = walk(child, uuid) {
                return Some(found);
            }
        }
        None
    }
    walk(&tree["bar"], uuid).or_else(|| walk(&tree["other"], uuid))
}

/// Whether `uuid` is somewhere under `node`.
fn holds(node: &Value, uuid: &str) -> bool {
    node["children"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|c| c["uuid"] == uuid || holds(c, uuid))
}

/// Every URL under `node`, depth first.
fn urls(node: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(u) = node["url"].as_str() {
        out.push(u.to_string());
    }
    for child in node["children"].as_array().into_iter().flatten() {
        out.extend(urls(child));
    }
    out
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The value at the dotted `name` of a preferences JSON file.
fn pref_in(file: &Path, name: &str) -> Value {
    let v: Value = serde_json::from_str(&read(file)).unwrap_or(Value::Null);
    name.split('.').fold(v, |v, k| v[k].clone())
}

fn set_pref_in(file: &Path, name: &str, value: &str) {
    let mut v: Value = serde_json::from_str(&read(file)).unwrap();
    let mut at = &mut v;
    let keys: Vec<&str> = name.split('.').collect();
    for k in &keys[..keys.len() - 1] {
        if at.get(*k).is_none() {
            at[*k] = json!({});
        }
        at = &mut at[*k];
    }
    at[keys[keys.len() - 1]] = json!(value);
    std::fs::write(file, v.to_string()).unwrap();
}

/// A page URL of its own for each star (the star adds nothing for a URL already
/// bookmarked).
fn page(name: &str) -> String {
    format!("data:text/html,<title>{name}</title>{name}")
}

// --- The set rules and the service ---

/// Before the first set nothing is written: no container, and neither the bookmarks file
/// nor the preferences hold anything of the sets.
#[tokio::test]
#[ignore]
async fn no_container_until_first_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let s = f.state().await;
    let p = profile_of(&s, "Default");
    assert_eq!(p["service"], true, "{p}");
    assert_eq!(p["sets"], json!([]), "{p}");
    assert!(p["container"].is_null(), "{p}");
    assert_eq!(p["selected"], "", "{p}");
    let udd = f.udd.clone();
    let _env = f.quit().await;
    assert!(!read(&udd.join("Default/Bookmarks")).contains(CONTAINER));
    let prefs = read(&udd.join("Default/Preferences"));
    assert!(!prefs.contains("bookmark_sets"), "{prefs}");
}

/// The first set makes the container at the end of "Other bookmarks", named "북마크 세트",
/// with the fixed UUID.
#[tokio::test]
#[ignore]
async fn create_makes_container_in_other() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let s = f.state().await;
    assert_eq!(profile_of(&s, "Default")["container"], CONTAINER);
    assert_eq!(
        sets_of(&s, "Default"),
        vec![(work.clone(), "업무".to_string())]
    );
    let t = f.tree().await;
    let other = t["other"]["children"].as_array().unwrap();
    let last = other.last().unwrap();
    assert_eq!(last["uuid"], CONTAINER, "{t}");
    assert_eq!(last["title"], "북마크 세트");
    assert_eq!(last["children"][0]["uuid"], work.as_str());
}

/// The name rule (K10).
#[tokio::test]
#[ignore]
async fn names_are_checked() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let long: String = "가".repeat(41);
    for (name, why) in [
        ("", "empty"),
        ("   ", "empty"),
        ("기본", "reserved"),
        (long.as_str(), "tooLong"),
        ("a\nb", "badCharacter"),
        ("a\tb", "badCharacter"),
    ] {
        let e = f.err(json!({"cmd": "sets.create", "name": name})).await;
        assert_eq!(e, why, "{name:?}");
    }
    let made = f.ok(json!({"cmd": "sets.create", "name": " 업무 "})).await;
    assert_eq!(made["result"]["name"], "업무");
    assert_eq!(
        f.err(json!({"cmd": "sets.create", "name": "업무"})).await,
        "taken"
    );
    let forty: String = "가".repeat(40);
    f.ok(json!({"cmd": "sets.create", "name": forty})).await;
    // Renaming to its own name is fine, to another set's is not.
    let work = uuid_of(&made);
    f.ok(json!({"cmd": "sets.rename", "set": work, "name": "업무"}))
        .await;
    assert_eq!(
        f.err(json!({"cmd": "sets.rename", "set": work, "name": forty}))
            .await,
        "taken"
    );
    assert_eq!(sets_of(&f.state().await, "Default").len(), 2);
}

/// Selecting a set stores its UUID; the default stores nothing.
#[tokio::test]
#[ignore]
async fn select_and_resolve() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let s = f.state().await;
    assert_eq!(selected(&s, "Default"), work);
    assert_eq!(profile_of(&s, "Default")["pref"], work.as_str());
    f.ok(json!({"cmd": "sets.select", "set": "default"})).await;
    let s = f.state().await;
    assert_eq!(selected(&s, "Default"), "");
    assert_eq!(profile_of(&s, "Default")["pref"], "");
    f.ok(json!({"cmd": "sets.select", "set": work})).await;
    assert_eq!(selected(&f.state().await, "Default"), work);
}

/// A stored value that names no set (malformed, missing, a folder outside the container)
/// resolves to the default and is left as it is.
#[tokio::test]
#[ignore]
async fn resolve_falls_back_to_default() {
    let Some(f) = Fork::start().await else {
        return;
    };
    f.create("업무").await;
    let outside = f.add("other", "밖", None).await;
    let mut env = f.quit().await;
    let prefs = env.paths.chrome_udd.join("Default/Preferences");
    for bad in [
        "NOT-A-UUID",
        "0fd8f0a2-3c1d-4b6e-9a55-5c0e8f1d2b3a",
        outside.as_str(),
        &outside.to_uppercase(),
    ] {
        set_pref_in(&prefs, PREF, bad);
        let f = Fork::launch(&test_fork_binary().unwrap(), env, &[]);
        f.ready().await;
        let s = f.state().await;
        assert_eq!(selected(&s, "Default"), "", "{bad}");
        assert_eq!(profile_of(&s, "Default")["pref"], bad, "{bad}");
        env = f.quit().await;
        assert_eq!(pref_in(&prefs, PREF), bad, "{bad}");
    }
}

/// The selection is kept across a restart.
#[tokio::test]
#[ignore]
async fn selection_survives_restart() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let f = f.restart().await;
    assert_eq!(selected(&f.state().await, "Default"), work);
}

/// Each person's profile has its own sets and selection.
#[tokio::test]
#[ignore]
async fn selection_is_per_profile() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let c = f.control().await;
    f.open_human_profile(&c, "Profile 1").await;
    let mine = uuid_of(
        &f.ok(json!({"cmd": "sets.create", "profile": "Profile 1", "name": "업무"}))
            .await,
    );
    let s = f.state().await;
    assert_eq!(selected(&s, "Profile 1"), mine);
    assert_eq!(selected(&s, "Default"), "");
    assert_eq!(sets_of(&s, "Default"), vec![]);
    // (The most recent person window is now Profile 1's: name the profile.)
    let work = uuid_of(
        &f.ok(json!({"cmd": "sets.create", "profile": "Default", "name": "업무"}))
            .await,
    );
    f.ok(json!({"cmd": "sets.select", "profile": "Profile 1", "set": "default"}))
        .await;
    let s = f.state().await;
    assert_eq!(selected(&s, "Default"), work);
    assert_eq!(selected(&s, "Profile 1"), "");
}

/// The container is found by its UUID: renamed and moved (into a folder on the bar), it
/// still holds the sets.
#[tokio::test]
#[ignore]
async fn container_found_after_rename_and_move() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    f.ok(json!({"cmd": "model.rename", "node": "container", "title": "x"}))
        .await;
    let folder = f.add("bar", "f", None).await;
    f.ok(json!({"cmd": "model.move", "node": "container", "parent": folder, "index": 0}))
        .await;
    let s = f.state().await;
    assert_eq!(profile_of(&s, "Default")["container"], CONTAINER);
    assert_eq!(
        sets_of(&s, "Default"),
        vec![(work.clone(), "업무".to_string())]
    );
    assert_eq!(selected(&s, "Default"), work);
}

/// A set moved out of the container is a plain folder: no longer listed, and the
/// selection resolves to the default.
#[tokio::test]
#[ignore]
async fn moved_out_set_is_not_a_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    f.ok(json!({"cmd": "model.move", "node": work, "parent": "other"}))
        .await;
    let s = f.state().await;
    assert_eq!(sets_of(&s, "Default"), vec![]);
    assert_eq!(selected(&s, "Default"), "");
    // Moved back, it is the shown set again (the stored value was kept).
    f.ok(json!({"cmd": "model.move", "node": work, "parent": "container"}))
        .await;
    assert_eq!(selected(&f.state().await, "Default"), work);
}

/// A folder inside a set is not a set, and cannot be selected.
#[tokio::test]
#[ignore]
async fn nested_folder_is_not_a_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let sub = f.add(&work, "하위", None).await;
    let s = f.state().await;
    assert_eq!(
        sets_of(&s, "Default"),
        vec![(work.clone(), "업무".to_string())]
    );
    f.ok(json!({"cmd": "sets.select", "set": sub})).await;
    assert_eq!(selected(&f.state().await, "Default"), work);
}

/// "Move to Other bookmarks" keeps every bookmark: the set folder, whole, at the end of
/// "Other bookmarks"; the default is shown.
#[tokio::test]
#[ignore]
async fn delete_move_keeps_every_bookmark() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    for i in 0..3 {
        f.add(
            &work,
            &format!("b{i}"),
            Some(&format!("https://example.com/{i}")),
        )
        .await;
    }
    let inner = f.add(&work, "f", None).await;
    for i in 0..2 {
        f.add(
            &inner,
            &format!("c{i}"),
            Some(&format!("https://example.com/c{i}")),
        )
        .await;
    }
    let before = find(&f.tree().await, &work).unwrap().0.clone();
    f.ok(json!({"cmd": "sets.delete", "set": work, "mode": "move"}))
        .await;
    let t = f.tree().await;
    let last = t["other"]["children"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last, before, "{t}");
    assert_eq!(urls(&last).len(), 5);
    let s = f.state().await;
    assert_eq!(selected(&s, "Default"), "");
    assert_eq!(sets_of(&s, "Default"), vec![]);
}

/// "Delete with contents" removes the set and what it holds.
#[tokio::test]
#[ignore]
async fn delete_with_contents() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let b = f.add(&work, "b", Some("https://example.com/b")).await;
    f.ok(json!({"cmd": "sets.delete", "set": work, "mode": "delete"}))
        .await;
    let t = f.tree().await;
    assert!(find(&t, &work).is_none(), "{t}");
    assert!(find(&t, &b).is_none(), "{t}");
    assert_eq!(selected(&f.state().await, "Default"), "");
}

/// A container the person removed comes back, with the same UUID, at the next new set.
#[tokio::test]
#[ignore]
async fn recreate_container_after_manual_delete() {
    let Some(f) = Fork::start().await else {
        return;
    };
    f.create("업무").await;
    f.ok(json!({"cmd": "model.remove", "node": "container"}))
        .await;
    let s = f.state().await;
    assert_eq!(sets_of(&s, "Default"), vec![]);
    assert!(profile_of(&s, "Default")["container"].is_null());
    assert_eq!(selected(&s, "Default"), "");
    f.create("개인").await;
    let s = f.state().await;
    assert_eq!(profile_of(&s, "Default")["container"], CONTAINER);
    assert_eq!(sets_of(&s, "Default").len(), 1);
}

/// The star of the person's window, after opening `url` in a new tab of `Default`; returns
/// the new bookmark's folder.
async fn star(f: &Fork, url: &str) -> String {
    let c = f.control().await;
    let ctx = f.context_of(&c, "Default").await;
    f.open_tab(&c, &ctx, url).await;
    let e = f.ok(json!({"cmd": "star"})).await;
    assert_eq!(e["result"]["url"], url, "{e}");
    e["result"]["parent"].as_str().unwrap().to_string()
}

/// The star saves into the shown set.
#[tokio::test]
#[ignore]
async fn star_saves_into_selected_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    assert_eq!(star(&f, &page("s1")).await, work);
}

/// The star saves into the most recently modified folder of the shown set.
#[tokio::test]
#[ignore]
async fn star_prefers_recent_folder_inside_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let sub = f.add(&work, "하위", None).await;
    f.add(&sub, "x", Some("https://example.com/x")).await;
    assert_eq!(star(&f, &page("s2")).await, sub);
}

/// A more recently modified folder in another set does not take the star.
#[tokio::test]
#[ignore]
async fn star_ignores_recent_folder_in_other_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let personal = f.create("개인").await;
    f.add(&personal, "x", Some("https://example.com/x")).await;
    f.ok(json!({"cmd": "sets.select", "set": work})).await;
    assert_eq!(star(&f, &page("s3")).await, work);
}

/// With the default shown, the star saves outside the sets even when a set holds the most
/// recently modified folder.
#[tokio::test]
#[ignore]
async fn star_in_default_stays_outside_sets() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    f.add(&work, "x", Some("https://example.com/x")).await;
    f.ok(json!({"cmd": "sets.select", "set": "default"})).await;
    let parent = star(&f, &page("s4")).await;
    let t = f.tree().await;
    let container = find(&t, CONTAINER).unwrap().0.clone();
    assert!(
        parent != CONTAINER && !holds(&container, &parent),
        "{parent} is in the sets: {t}"
    );
}

/// "Bookmark all tabs" offers the shown set.
#[tokio::test]
#[ignore]
async fn all_tabs_parent_follows_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let e = f.ok(json!({"cmd": "allTabs"})).await;
    assert_eq!(e["result"]["parent"], work.as_str());
}

/// An agent profile has no service: no sets, and its star follows upstream's rule.
#[tokio::test]
#[ignore]
async fn agent_profile_has_no_service() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let c = f.control().await;
    let ctx = f.agent_window(&c, AGENT).await;
    let s = f.state().await;
    assert_eq!(profile_of(&s, AGENT)["service"], false);
    assert_eq!(profile_of(&s, AGENT)["sets"], json!([]));
    assert_eq!(
        f.err(json!({"cmd": "sets.create", "profile": AGENT, "name": "업무"}))
            .await,
        "no service"
    );
    assert_eq!(
        f.err(json!({"cmd": "sets.select", "profile": AGENT, "set": "default"}))
            .await,
        "no service"
    );
    // The person's sets change nothing for the agent's star.
    f.create("업무").await;
    let url = page("a1");
    f.open_agent_tab(&c, &ctx, &url).await;
    let e = f.ok(json!({"cmd": "star", "profile": AGENT})).await;
    assert_eq!(e["result"]["url"], url, "{e}");
    let parent = e["result"]["parent"].as_str().unwrap().to_string();
    let t = f.ok(json!({"cmd": "model.tree", "profile": AGENT})).await["result"].clone();
    assert!(
        parent == t["other"]["uuid"] || parent == t["bar"]["uuid"],
        "{parent}: {t}"
    );
}

/// After the above, the agent profile's files hold nothing of the sets.
#[tokio::test]
#[ignore]
async fn agent_profile_files_are_untouched() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let c = f.control().await;
    let ctx = f.agent_window(&c, AGENT).await;
    f.create("업무").await;
    f.open_agent_tab(&c, &ctx, &page("a2")).await;
    let e = f.ok(json!({"cmd": "star", "profile": AGENT})).await;
    assert_eq!(e["result"]["url"], page("a2"), "{e}");
    let _ = f
        .cmd(json!({"cmd": "sets.create", "profile": AGENT, "name": "x"}))
        .await;
    let udd = f.udd.clone();
    let _env = f.quit().await;
    let bookmarks = read(&udd.join(AGENT).join("Bookmarks"));
    assert!(bookmarks.contains("a2"), "the agent's star was not saved");
    assert!(!bookmarks.contains(CONTAINER));
    assert!(!bookmarks.contains("was_folder_suggested"), "{bookmarks}");
    let prefs = read(&udd.join(AGENT).join("Preferences"));
    assert!(!prefs.contains("bookmark_sets"));
    assert!(read(&udd.join("Default/Bookmarks")).contains(CONTAINER));
}

/// An incognito window of a person's profile follows its original profile.
#[tokio::test]
#[ignore]
async fn incognito_follows_the_original() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    f.ok(json!({"cmd": "window.new", "incognito": true})).await;
    let s = f.state().await;
    assert!(window_of(&s, "Default", true).is_some(), "{s}");
    f.ok(json!({"cmd": "sets.select", "incognito": true, "set": "default"}))
        .await;
    assert_eq!(selected(&f.state().await, "Default"), "");
    f.ok(json!({"cmd": "sets.select", "incognito": true, "set": work}))
        .await;
    assert_eq!(selected(&f.state().await, "Default"), work);
}

// --- The bookmark bar shows the selected set (pegboard-bookmark-sets.patch) ---

/// The window of `Default` (not incognito) in `state`.
fn default_window(state: &Value) -> &Value {
    window_of(state, "Default", false).unwrap_or_else(|| panic!("no Default window: {state}"))
}

fn buttons(window: &Value) -> Vec<String> {
    window["buttons"]
        .as_array()
        .unwrap_or_else(|| panic!("no buttons: {window}"))
        .iter()
        .map(|b| b.as_str().unwrap().to_string())
        .collect()
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Bookmarks `titles` in `parent` (https://example.com/<title>); returns their UUIDs.
async fn add_all(f: &Fork, parent: &str, titles: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for t in titles {
        out.push(
            f.add(parent, t, Some(&format!("https://example.com/{t}")))
                .await,
        );
    }
    out
}

/// With no set and with the default chosen, the bar shows the bookmark bar folder.
#[tokio::test]
#[ignore]
async fn default_bar_is_upstream() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["a", "b"]).await;
    let w = default_window(&f.state().await).clone();
    assert_eq!(buttons(&w), s(&["a", "b"]), "{w}");
    assert_eq!(w["selector"], "기본");
    let work = f.create("업무").await;
    assert_eq!(
        buttons(default_window(&f.state().await)),
        Vec::<String>::new()
    );
    f.ok(json!({"cmd": "sets.select", "set": "default"})).await;
    let w = default_window(&f.state().await).clone();
    assert_eq!(buttons(&w), s(&["a", "b"]), "{w}");
    assert_eq!(w["selector"], "기본");
    f.ok(json!({"cmd": "sets.select", "set": work})).await;
    assert_eq!(default_window(&f.state().await)["selector"], "업무");
}

/// The bar shows the shown set's bookmarks.
#[tokio::test]
#[ignore]
async fn bar_shows_selected_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["x"]).await;
    let work = f.create("업무").await;
    add_all(&f, &work, &["a", "b"]).await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["a", "b"]));
    f.ok(json!({"cmd": "sets.select", "set": "default"})).await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["x"]));
}

/// Every window of the profile, incognito included, switches together.
#[tokio::test]
#[ignore]
async fn all_windows_switch_together() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["x"]).await;
    f.ok(json!({"cmd": "window.new"})).await;
    f.ok(json!({"cmd": "window.new", "incognito": true})).await;
    let work = f.create("업무").await;
    add_all(&f, &work, &["a", "b"]).await;
    let all = |st: &Value| -> Vec<(bool, Vec<String>, Value)> {
        st["windows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|w| w["profile"] == "Default")
            .map(|w| (w["incognito"] == true, buttons(w), w["selector"].clone()))
            .collect()
    };
    let st = f.state().await;
    let ws = all(&st);
    assert_eq!(ws.len(), 3, "{st}");
    assert!(ws.iter().any(|w| w.0), "no incognito window: {st}");
    for w in &ws {
        assert_eq!(w.1, s(&["a", "b"]), "{st}");
        assert_eq!(w.2, "업무", "{st}");
    }
    f.ok(json!({"cmd": "sets.select", "incognito": true, "set": "default"}))
        .await;
    for w in all(&f.state().await) {
        assert_eq!(w.1, s(&["x"]));
        assert_eq!(w.2, "기본");
    }
}

/// A bookmark added to the shown set appears in its place.
#[tokio::test]
#[ignore]
async fn added_bookmark_appears_in_place() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    add_all(&f, &work, &["a", "b"]).await;
    f.ok(
        json!({"cmd": "model.add", "parent": work, "index": 0, "title": "z",
                "url": "https://example.com/z"}),
    )
    .await;
    assert_eq!(
        buttons(default_window(&f.state().await)),
        s(&["z", "a", "b"])
    );
    f.ok(
        json!({"cmd": "model.add", "parent": work, "index": 2, "title": "m",
                "url": "https://example.com/m"}),
    )
    .await;
    assert_eq!(
        buttons(default_window(&f.state().await)),
        s(&["z", "a", "m", "b"])
    );
}

/// A bookmark removed from the shown set disappears.
#[tokio::test]
#[ignore]
async fn removed_bookmark_disappears() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let ids = add_all(&f, &work, &["a", "b", "c"]).await;
    f.ok(json!({"cmd": "model.remove", "node": ids[1]})).await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["a", "c"]));
    // Moved out of the set: gone from the bar too.
    f.ok(json!({"cmd": "model.move", "node": ids[0], "parent": "other"}))
        .await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["c"]));
}

/// Moving within the shown set reorders the bar.
#[tokio::test]
#[ignore]
async fn moved_within_set_reorders() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let ids = add_all(&f, &work, &["a", "b"]).await;
    f.ok(json!({"cmd": "model.move", "node": ids[0], "parent": work, "index": 2}))
        .await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["b", "a"]));
    // Moved in from elsewhere: appears.
    let n = f.add("other", "n", Some("https://example.com/n")).await;
    f.ok(json!({"cmd": "model.move", "node": n, "parent": work, "index": 0}))
        .await;
    assert_eq!(
        buttons(default_window(&f.state().await)),
        s(&["n", "b", "a"])
    );
}

/// Renaming a bookmark of the shown set updates its button.
#[tokio::test]
#[ignore]
async fn renamed_bookmark_updates() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let ids = add_all(&f, &work, &["a", "b"]).await;
    f.ok(json!({"cmd": "model.rename", "node": ids[0], "title": "A2"}))
        .await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["A2", "b"]));
}

/// Sorting the shown set reorders the bar.
#[tokio::test]
#[ignore]
async fn sorted_set_reorders_bar() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    add_all(&f, &work, &["c", "a", "b"]).await;
    f.ok(json!({"cmd": "model.sort", "node": work})).await;
    assert_eq!(
        buttons(default_window(&f.state().await)),
        s(&["a", "b", "c"])
    );
}

/// Removing the shown set (as the bookmark manager or an extension does) leaves no button
/// of it: the bar shows the default.
#[tokio::test]
#[ignore]
async fn removing_the_shown_set_falls_back() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["x"]).await;
    let work = f.create("업무").await;
    add_all(&f, &work, &["a", "b"]).await;
    let sub = f.add(&work, "f", None).await;
    add_all(&f, &sub, &["c"]).await;
    f.ok(json!({"cmd": "model.remove", "node": work})).await;
    let w = default_window(&f.state().await).clone();
    assert_eq!(buttons(&w), s(&["x"]), "{w}");
    assert_eq!(w["selector"], "기본");
    // The browser is still there and answers.
    f.ok(json!({"cmd": "model.add", "parent": "bar", "title": "y",
                "url": "https://example.com/y"}))
        .await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["x", "y"]));
}

/// Removing the container (with the shown set in it) falls back the same way.
#[tokio::test]
#[ignore]
async fn removing_the_container_falls_back() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["x"]).await;
    let work = f.create("업무").await;
    add_all(&f, &work, &["a", "b"]).await;
    f.ok(json!({"cmd": "model.remove", "node": "container"}))
        .await;
    let w = default_window(&f.state().await).clone();
    assert_eq!(buttons(&w), s(&["x"]), "{w}");
    assert_eq!(w["selector"], "기본");
}

/// Moving the shown set out of the container falls back too.
#[tokio::test]
#[ignore]
async fn moving_the_shown_set_out_falls_back() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["x"]).await;
    let work = f.create("업무").await;
    add_all(&f, &work, &["a", "b"]).await;
    f.ok(json!({"cmd": "model.move", "node": work, "parent": "other"}))
        .await;
    let w = default_window(&f.state().await).clone();
    assert_eq!(buttons(&w), s(&["x"]), "{w}");
    assert_eq!(w["selector"], "기본");
    // A bookmark added to the folder now changes nothing on the bar.
    add_all(&f, &work, &["c"]).await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["x"]));
}

/// The overflow menu of a shown set starts at its first hidden bookmark.
#[tokio::test]
#[ignore]
async fn overflow_menu_starts_at_first_hidden() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let titles: Vec<String> = (0..40).map(|i| format!("북마크{i:02}")).collect();
    let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    add_all(&f, &work, &refs).await;
    f.ok(json!({"cmd": "window.bounds", "width": 700})).await;
    let w = default_window(&f.state().await).clone();
    let shown = buttons(&w);
    let hidden = w["hidden"].as_u64().unwrap() as usize;
    assert!(hidden > 0, "{w}");
    assert_eq!(shown.len() + hidden, 40, "{w}");
    assert_eq!(shown[..], titles[..shown.len()]);
    let items = f.ok(json!({"cmd": "bar.overflowMenu"})).await["result"]["items"].clone();
    let items: Vec<String> = serde_json::from_value(items).unwrap();
    assert_eq!(items[..], titles[shown.len()..], "{items:?}");
}

/// A folder of the shown set opens its menu from its bar button.
#[tokio::test]
#[ignore]
async fn folder_menu_of_a_set_folder() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let folder = f.add(&work, "f", None).await;
    add_all(&f, &folder, &["x", "y"]).await;
    assert_eq!(buttons(default_window(&f.state().await)), s(&["f"]));
    let items =
        f.ok(json!({"cmd": "bar.folderMenu", "node": folder})).await["result"]["items"].clone();
    assert_eq!(items, json!(["x", "y"]));
}

/// The bookmarks side panel's "Add to / Remove from bookmarks bar" stay upstream's (they
/// act on the bookmark bar folder, which the side panel shows; design K13 as built).
#[tokio::test]
#[ignore]
async fn add_to_bar_stays_upstream() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let n = f.add("other", "n", Some("https://example.com/n")).await;
    let e = f.ok(json!({"cmd": "bar.addToBar", "node": n})).await;
    assert_eq!(e["result"]["enabled"], true);
    let t = f.tree().await;
    assert_eq!(find(&t, &n).unwrap().1, t["bar"]["uuid"].as_str().unwrap());
    let e = f.ok(json!({"cmd": "bar.removeFromBar", "node": n})).await;
    assert_eq!(e["result"]["enabled"], true);
    let a = f.add(&work, "a", Some("https://example.com/a")).await;
    let e = f.ok(json!({"cmd": "bar.removeFromBar", "node": a})).await;
    assert_eq!(e["result"]["enabled"], false);
    assert_eq!(find(&f.tree().await, &a).unwrap().1, work);
}

/// The selector is the leftmost thing on a person's bar and the first in its focus order.
#[tokio::test]
#[ignore]
async fn selector_is_leftmost_and_first_in_focus() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["a"]).await;
    let w = default_window(&f.state().await).clone();
    assert_eq!(w["selector"], "기본", "{w}");
    assert_eq!(w["focusFirst"], true, "{w}");
    assert_eq!(w["selectorVisible"], true, "{w}");
    let sx = w["selectorX"].as_i64().unwrap();
    assert!(sx < w["leftmostOtherX"].as_i64().unwrap(), "{w}");
    assert!(
        sx + w["selectorWidth"].as_i64().unwrap() <= w["firstButtonX"].as_i64().unwrap(),
        "{w}"
    );
    assert_eq!(w["selectorAccessibleName"], "북마크 세트: 기본");
}

/// An agent window's bar is upstream's: no selector, its own bookmark bar folder, whatever
/// the person's profile shows.
#[tokio::test]
#[ignore]
async fn agent_window_bar_is_upstream() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let c = f.control().await;
    f.agent_window(&c, AGENT).await;
    f.ok(json!({"cmd": "bar.show", "profile": AGENT})).await;
    f.ok(
        json!({"cmd": "model.add", "profile": AGENT, "parent": "bar", "title": "ag",
                "url": "https://example.com/ag"}),
    )
    .await;
    let work = f.create("업무").await;
    add_all(&f, &work, &["a"]).await;
    let st = f.state().await;
    let w = window_of(&st, AGENT, false).unwrap_or_else(|| panic!("no agent window: {st}"));
    assert_eq!(w["bar"], true, "{w}");
    assert!(w["selector"].is_null(), "{w}");
    assert_eq!(buttons(w), s(&["ag"]), "{w}");
    assert_eq!(buttons(default_window(&st)), s(&["a"]));
}

// --- The selector's menu and dialogs ---

/// The selector menu's items: (label, enabled, checked); separators as "-".
async fn menu(f: &Fork) -> Vec<(String, bool, bool)> {
    let e = f.ok(json!({"cmd": "selector.menu"})).await;
    e["result"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            if i["separator"] == true {
                ("-".to_string(), false, false)
            } else {
                (
                    i["label"].as_str().unwrap().to_string(),
                    i["enabled"] == true,
                    i["checked"] == true,
                )
            }
        })
        .collect()
}

fn item(label: &str, enabled: bool, checked: bool) -> (String, bool, bool) {
    (label.to_string(), enabled, checked)
}

fn sep() -> (String, bool, bool) {
    ("-".to_string(), false, false)
}

async fn press(f: &Fork, label: &str) -> Value {
    f.ok(json!({"cmd": "selector.press", "item": label})).await
}

async fn dialog(f: &Fork) -> Value {
    f.state().await["dialog"].clone()
}

/// The menu: the default and the sets in order (the shown one checked), then the actions;
/// rename and delete are off for the default.
#[tokio::test]
#[ignore]
async fn menu_lists_default_and_sets_in_order() {
    let Some(f) = Fork::start().await else {
        return;
    };
    assert_eq!(
        menu(&f).await,
        vec![
            item("기본", true, true),
            sep(),
            item("새 세트…", true, false),
            item("세트 이름 바꾸기…", false, false),
            item("세트 삭제…", false, false),
            sep(),
            item("북마크 관리자에서 열기", false, false),
        ]
    );
    f.create("업무").await;
    f.create("개인").await;
    f.ok(json!({"cmd": "sets.select", "set": "default"})).await;
    assert_eq!(
        menu(&f).await,
        vec![
            item("기본", true, true),
            item("업무", true, false),
            item("개인", true, false),
            sep(),
            item("새 세트…", true, false),
            item("세트 이름 바꾸기…", false, false),
            item("세트 삭제…", false, false),
            sep(),
            item("북마크 관리자에서 열기", true, false),
        ]
    );
    press(&f, "업무").await;
    let m = menu(&f).await;
    assert_eq!(m[0], item("기본", true, false));
    assert_eq!(m[1], item("업무", true, true));
    assert_eq!(m[5], item("세트 이름 바꾸기…", true, false));
    assert_eq!(m[6], item("세트 삭제…", true, false));
}

/// The menu follows the order the bookmark manager gives the sets.
#[tokio::test]
#[ignore]
async fn menu_follows_manager_reorder() {
    let Some(f) = Fork::start().await else {
        return;
    };
    f.create("업무").await;
    let personal = f.create("개인").await;
    f.ok(json!({"cmd": "model.move", "node": personal, "parent": "container", "index": 0}))
        .await;
    let m = menu(&f).await;
    assert_eq!(m[1].0, "개인");
    assert_eq!(m[2].0, "업무");
}

/// Choosing a set in one window switches every window.
#[tokio::test]
#[ignore]
async fn pressing_a_set_switches_every_window() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["x"]).await;
    let work = f.create("업무").await;
    add_all(&f, &work, &["a"]).await;
    f.ok(json!({"cmd": "sets.select", "set": "default"})).await;
    f.ok(json!({"cmd": "window.new"})).await;
    press(&f, "업무").await;
    let st = f.state().await;
    let ws: Vec<&Value> = st["windows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["profile"] == "Default")
        .collect();
    assert_eq!(ws.len(), 2, "{st}");
    for w in ws {
        assert_eq!(w["selector"], "업무");
        assert_eq!(buttons(w), s(&["a"]));
    }
}

/// "New set…": the name dialog, then the new set at the end, shown in every window.
#[tokio::test]
#[ignore]
async fn new_set_via_dialog() {
    let Some(f) = Fork::start().await else {
        return;
    };
    f.create("업무").await;
    press(&f, "새 세트…").await;
    let d = dialog(&f).await;
    assert_eq!(d["kind"], "new", "{d}");
    assert_eq!(d["title"], "새 세트");
    assert_eq!(d["okEnabled"], false);
    f.ok(json!({"cmd": "dialog.type", "text": " 여행 "})).await;
    assert_eq!(dialog(&f).await["okEnabled"], true);
    f.ok(json!({"cmd": "dialog.press", "button": "ok"})).await;
    let st = f.state().await;
    assert!(st["dialog"].is_null(), "{st}");
    let sets = sets_of(&st, "Default");
    assert_eq!(sets.last().unwrap().1, "여행");
    assert_eq!(selected(&st, "Default"), sets.last().unwrap().0);
    assert_eq!(default_window(&st)["selector"], "여행");
}

/// What destroys and what went wrong have the danger colour (danger_color.h), light or dark.
fn assert_danger_color(d: &Value) {
    let color = d["dangerColor"].as_str().unwrap();
    assert!(["157,53,51", "255,160,152"].contains(&color), "{d}");
}

/// The name dialog refuses a bad name: OK off and the reason shown.
#[tokio::test]
#[ignore]
async fn dialog_rejects_bad_names() {
    let Some(f) = Fork::start().await else {
        return;
    };
    f.create("업무").await;
    press(&f, "새 세트…").await;
    for (text, why) in [
        ("   ", "이름을 입력하세요."),
        ("업무", "같은 이름의 세트가 있습니다."),
        ("기본", "‘기본’은 세트 이름으로 사용할 수 없습니다."),
    ] {
        f.ok(json!({"cmd": "dialog.type", "text": text})).await;
        let d = dialog(&f).await;
        assert_eq!(d["okEnabled"], false, "{text}: {d}");
        assert_eq!(d["error"], why, "{text}: {d}");
        assert_danger_color(&d);
        assert_eq!(
            f.err(json!({"cmd": "dialog.press", "button": "ok"})).await,
            "not pressed"
        );
    }
    f.ok(json!({"cmd": "dialog.press", "button": "cancel"}))
        .await;
    assert_eq!(sets_of(&f.state().await, "Default").len(), 1);
}

/// "Rename set…" renames the shown set; the selector follows.
#[tokio::test]
#[ignore]
async fn rename_via_dialog() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    press(&f, "세트 이름 바꾸기…").await;
    let d = dialog(&f).await;
    assert_eq!(d["kind"], "rename");
    assert_eq!(d["text"], "업무");
    assert_eq!(d["okEnabled"], true, "its own name is fine");
    f.ok(json!({"cmd": "dialog.type", "text": "일"})).await;
    f.ok(json!({"cmd": "dialog.press", "button": "ok"})).await;
    let st = f.state().await;
    assert_eq!(default_window(&st)["selector"], "일");
    assert_eq!(find(&f.tree().await, &work).unwrap().0["title"], "일");
}

/// The default cannot be renamed or deleted: both items off, and pressing them does nothing.
#[tokio::test]
#[ignore]
async fn default_cannot_be_renamed_or_deleted() {
    let Some(f) = Fork::start().await else {
        return;
    };
    f.create("업무").await;
    f.ok(json!({"cmd": "sets.select", "set": "default"})).await;
    for label in ["세트 이름 바꾸기…", "세트 삭제…"] {
        let e = press(&f, label).await;
        assert_eq!(e["result"]["enabled"], false);
        assert!(dialog(&f).await.is_null());
    }
    assert_eq!(sets_of(&f.state().await, "Default").len(), 1);
}

/// The delete dialog's default button moves the set, whole, to "Other bookmarks".
#[tokio::test]
#[ignore]
async fn delete_dialog_moves_by_default() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    add_all(&f, &work, &["a", "b"]).await;
    press(&f, "세트 삭제…").await;
    let d = dialog(&f).await;
    assert_eq!(d["kind"], "delete");
    assert_eq!(d["defaultButton"], "ok");
    assert_danger_color(&d);
    assert!(d["message"].as_str().unwrap().contains("‘업무’"), "{d}");
    assert!(d["message"].as_str().unwrap().contains("2개"), "{d}");
    f.ok(json!({"cmd": "dialog.press", "button": "ok"})).await;
    let t = f.tree().await;
    let last = t["other"]["children"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last["uuid"], work.as_str());
    assert_eq!(urls(&last).len(), 2);
    let st = f.state().await;
    assert_eq!(default_window(&st)["selector"], "기본");
    assert_eq!(sets_of(&st, "Default"), vec![]);
}

/// "Delete with contents" removes the set and what it holds.
#[tokio::test]
#[ignore]
async fn delete_dialog_with_contents() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    let ids = add_all(&f, &work, &["a"]).await;
    press(&f, "세트 삭제…").await;
    f.ok(json!({"cmd": "dialog.press", "button": "deleteContents"}))
        .await;
    let t = f.tree().await;
    assert!(find(&t, &work).is_none());
    assert!(find(&t, &ids[0]).is_none());
    assert!(f.state().await["dialog"].is_null());
}

/// Cancel changes nothing.
#[tokio::test]
#[ignore]
async fn delete_dialog_cancel_changes_nothing() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let work = f.create("업무").await;
    add_all(&f, &work, &["a"]).await;
    let before = f.tree().await;
    press(&f, "세트 삭제…").await;
    f.ok(json!({"cmd": "dialog.press", "button": "cancel"}))
        .await;
    assert_eq!(f.tree().await, before);
    assert_eq!(selected(&f.state().await, "Default"), work);
}

/// "Open in the bookmark manager" opens the container's folder there; off without one.
#[tokio::test]
#[ignore]
async fn manager_item_opens_the_container() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let e = press(&f, "북마크 관리자에서 열기").await;
    assert_eq!(e["result"]["enabled"], false);
    f.create("업무").await;
    press(&f, "북마크 관리자에서 열기").await;
    let c = f.control().await;
    let mut found = Vec::new();
    for _ in 0..50 {
        found = page_targets(&c)
            .await
            .unwrap()
            .into_iter()
            .map(|t| t.url)
            .filter(|u| u.starts_with("chrome://bookmarks"))
            .collect();
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let id = f.ok(json!({"cmd": "state"})).await;
    let _ = id;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("chrome://bookmarks/?id="), "{found:?}");
}

/// A long name is cut in the selector; its accessible name keeps all of it.
#[tokio::test]
#[ignore]
async fn long_names_are_elided() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let long: String = "가나다라마바사아자차".repeat(4);
    f.create(&long).await;
    let w = default_window(&f.state().await).clone();
    assert!(w["selectorWidth"].as_i64().unwrap() <= 160, "{w}");
    assert_eq!(w["selectorAccessibleName"], format!("북마크 세트: {long}"));
}

/// An agent window has no selector.
#[tokio::test]
#[ignore]
async fn agent_window_has_no_selector() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let c = f.control().await;
    f.agent_window(&c, AGENT).await;
    assert_eq!(
        f.err(json!({"cmd": "selector.menu", "profile": AGENT}))
            .await,
        "no selector"
    );
}

// --- Review of 3-2 (safety review) ---

/// Removing a shown set, its container, or a folder in it, in every way the bookmark
/// manager can, never leaves a bar button on a removed node: when a removal starts no
/// button stands for the doomed node or anything under it, and afterwards every button's
/// node is in the tree (the browser-side watch, a model observer added after the service).
#[tokio::test]
#[ignore]
async fn removal_never_leaves_a_button_on_a_removed_node() {
    let Some(f) = Fork::start().await else {
        return;
    };
    add_all(&f, "bar", &["x"]).await;
    for step in 0..4 {
        let work = f.create(&format!("업무{step}")).await;
        let folder = f.add(&work, "f", None).await;
        add_all(&f, &folder, &["c"]).await;
        add_all(&f, &work, &["a", "b"]).await;
        assert_eq!(
            buttons(default_window(&f.state().await)),
            s(&["f", "a", "b"])
        );
        match step {
            0 => f.ok(json!({"cmd": "model.remove", "node": work})).await,
            1 => {
                f.ok(json!({"cmd": "model.remove", "node": "container"}))
                    .await
            }
            2 => {
                f.ok(json!({"cmd": "sets.delete", "set": work, "mode": "delete"}))
                    .await
            }
            _ => f.ok(json!({"cmd": "model.remove", "node": folder})).await,
        };
        let st = f.state().await;
        assert_eq!(st["removalViolations"], 0, "step {step}: {st}");
    }
    // After the posted checks ran too.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(f.state().await["removalViolations"], 0);
}

/// The bar background's context menu (its target is the shown folder) offers no remove,
/// cut, copy or rename of the shown set: the set is deleted or renamed through the
/// selector's dialogs. New pages and folders still go into it. With the default shown the
/// menu is upstream's.
#[tokio::test]
#[ignore]
async fn background_menu_spares_the_shown_set() {
    let Some(f) = Fork::start().await else {
        return;
    };
    let t = f.tree().await;
    let e = f.ok(json!({"cmd": "bar.backgroundMenu"})).await;
    assert_eq!(e["result"]["target"], t["bar"]["uuid"]);
    assert_eq!(
        e["result"]["enabled"],
        json!({"remove": false, "cut": false, "copy": false, "rename": false,
               "addPage": true, "addFolder": true})
    );
    let work = f.create("업무").await;
    let e = f.ok(json!({"cmd": "bar.backgroundMenu"})).await;
    assert_eq!(e["result"]["target"], work.as_str());
    assert_eq!(
        e["result"]["enabled"],
        json!({"remove": false, "cut": false, "copy": false, "rename": false,
               "addPage": true, "addFolder": true})
    );
}

/// The name dialog's field is laid out tall enough for a line of text and holds the name
/// (manual check 12 found it drawn as a thin line: a preferred size with height 0).
#[tokio::test]
#[ignore]
async fn name_field_has_room_for_its_text() {
    let Some(f) = Fork::start().await else {
        return;
    };
    f.create("업무").await;
    for (item, text) in [("세트 이름 바꾸기…", "업무"), ("새 세트…", "")] {
        press(&f, item).await;
        let mut d = Value::Null;
        for _ in 0..20 {
            d = dialog(&f).await;
            if d["fieldHeight"].as_i64().unwrap_or(0) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let line = d["fieldLineHeight"].as_i64().unwrap();
        assert!(line > 0, "{d}");
        assert!(d["fieldHeight"].as_i64().unwrap() >= line, "{item}: {d}");
        assert!(d["fieldWidth"].as_i64().unwrap() >= 100, "{item}: {d}");
        assert_eq!(d["text"], text, "{d}");
        f.ok(json!({"cmd": "dialog.press", "button": "cancel"}))
            .await;
    }
}
