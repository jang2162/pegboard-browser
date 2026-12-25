//! The Pegboard page's phase 5a methods (phase 5 task 8, Rust side), without a browser: a
//! fake account role (`RemoteBackend`) and a fake dialog (`PersonAsker`).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use pegboard_core::sync::SyncedSettings;
use pegboard_core::ui::methods::{Change, METHODS};
use pegboard_core::ui::remote::{
    AccountChange, AccountView, ConfirmLinkView, GrantView, MemberKind, MemberView, PersonAsker,
    Question, RelayPending, RemoteBackend, RemoteChannel, RemoteConfirmEvent, RemotePage,
    RemoteTimings, MAX_FRAME_CACHE_BYTES,
};
use pegboard_core::ui::{Topic, UiAnswer, UiError};
use pegboard_protocol::{
    ActionClass, ConfirmAnswer, ConfirmDetail, ConfirmRequired, RpcError, SessionId,
};
use serde_json::{json, Value};
use tokio::sync::mpsc;

const ME: &str = "d_aaaaaaaaaaaaaaaa";
const LAPTOP: &str = "d_bbbbbbbbbbbbbbbb";
const OFFICE: &str = "r_cccccccccccccccc";
const HOME: &str = "r_dddddddddddddddd";
const REC: &str = "r_abcdefgh";
const TARGET: &str = "0123456789ABCDEF0123456789ABCDEF";

// ---- the method lists ----

fn header() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../browser/pegboard/webui/pegboard_ui_methods.h");
    std::fs::read_to_string(path).expect("the browser's list")
}

/// The browser's `kUiMethods` (`{"name", change}`) and its declared size.
fn browser_methods(h: &str) -> (Vec<(String, bool)>, usize) {
    let start = h.find("kUiMethods").expect("kUiMethods");
    let size: usize = h[..start]
        .rsplit("std::array<UiMethod, ")
        .next()
        .and_then(|s| s.split('>').next())
        .and_then(|n| n.trim().parse().ok())
        .expect("its size");
    let body = &h[start..start + h[start..].find("}};").expect("its end")];
    let mut out = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("{\"") else {
            continue;
        };
        let (name, rest) = rest.split_once('"').unwrap();
        let change = match rest.trim_start_matches(',').trim() {
            r if r.starts_with("true") => true,
            r if r.starts_with("false") => false,
            r => panic!("{name}: {r}"),
        };
        out.push((name.to_string(), change));
    }
    (out, size)
}

fn browser_topics(h: &str) -> Vec<String> {
    let start = h.find("kUiTopics").expect("kUiTopics");
    let body = &h[start..start + h[start..].find("};").unwrap()];
    body.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

#[test]
fn method_lists_match_including_phase5() {
    let h = header();
    let (browser, size) = browser_methods(&h);
    let daemon: Vec<(String, bool)> = METHODS
        .iter()
        .map(|(m, c)| (m.to_string(), *c == Change::Change))
        .collect();
    assert_eq!(browser, daemon, "the two lists, with their changes");
    assert_eq!(size, daemon.len(), "the array's size");
    for (m, change) in [
        ("remote.browsers", false),
        ("remote.sessions", false),
        ("remote.recordings.list", false),
        ("remote.recordings.get", false),
        ("remote.confirm.respond", true),
        ("account.members", false),
        ("account.grant", true),
        ("account.ungrant", true),
        ("account.rename", true),
        ("account.remove", true),
        ("account.audit", false),
        ("settings.sync.get", false),
        ("settings.sync.set", true),
        ("policy.local.get", false),
        ("policy.local.set", true),
        // Task 10b: control on and input are changes; open, frames, release and close are
        // not (letting go is never refused).
        ("remote.screen.open", false),
        ("remote.screen.frame", false),
        ("remote.screen.control", true),
        ("remote.screen.release", false),
        ("remote.screen.input", true),
        ("remote.screen.close", false),
        // 3a-100: a read.
        ("remote.screen.state", false),
    ] {
        assert!(
            daemon.contains(&(m.to_string(), change)),
            "{m} (change {change})"
        );
    }
    let topics: Vec<&str> = Topic::ALL.iter().map(|t| t.name()).collect();
    assert_eq!(browser_topics(&h), topics);
}

// ---- fakes ----

fn member(id: &str, kind: MemberKind, name: &str) -> MemberView {
    MemberView {
        id: id.into(),
        kind,
        name: name.into(),
        os: "macos".into(),
        alive: true,
        added_by: None,
        added_seq: 1,
    }
}

/// `me` ("this-mac") manages `office-mac`, not `home-mac`.
fn view() -> AccountView {
    AccountView {
        me: ME.into(),
        members: vec![
            member(ME, MemberKind::Device, "this-mac"),
            member(LAPTOP, MemberKind::Device, "laptop-2"),
            member(OFFICE, MemberKind::Relay, "office-mac"),
            member(HOME, MemberKind::Relay, "home-mac"),
        ],
        grants: vec![
            GrantView {
                relay: OFFICE.into(),
                device: ME.into(),
                levels: vec!["use".into(), "manage".into(), "recording.read".into()],
            },
            GrantView {
                relay: HOME.into(),
                device: ME.into(),
                levels: vec!["use".into(), "recording.read".into(), "confirm".into()],
            },
        ],
        presence: None,
    }
}

#[derive(Default)]
struct Seen {
    changes: Vec<AccountChange>,
    calls: Vec<(String, RemoteChannel, String, Value)>,
    responds: Vec<(String, String, ConfirmAnswer)>,
    /// `respond_confirm` fails (the confirm stream is down).
    respond_fails: bool,
    synced: Option<SyncedSettings>,
    sync_sets: Vec<SyncedSettings>,
    /// The relays a live screen was opened to (`open_screen`).
    screen_opens: Vec<String>,
    /// `open_screen` opens a stream (else the session is not found); the far ends kept.
    screen_ok: bool,
    screen_far: Vec<ScreenFar>,
}

/// The relay's end of a live screen stream: its notices, and what the page sent.
type ScreenFar = (
    mpsc::Sender<(String, Value)>,
    mpsc::UnboundedReceiver<pegboard_core::ui::live::ScreenSend>,
);

type Answer = dyn Fn(&str, &Value) -> Result<Value, RpcError> + Send + Sync;

struct FakeBackend {
    view: Mutex<AccountView>,
    seen: Mutex<Seen>,
    /// What a call answers (by method).
    answer: Box<Answer>,
    events: Mutex<Option<mpsc::UnboundedReceiver<RemoteConfirmEvent>>>,
}

impl FakeBackend {
    fn new(
        answer: impl Fn(&str, &Value) -> Result<Value, RpcError> + Send + Sync + 'static,
    ) -> (Arc<FakeBackend>, mpsc::UnboundedSender<RemoteConfirmEvent>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Arc::new(FakeBackend {
                view: Mutex::new(view()),
                seen: Mutex::new(Seen::default()),
                answer: Box::new(answer),
                events: Mutex::new(Some(rx)),
            }),
            tx,
        )
    }

    fn changes(&self) -> Vec<AccountChange> {
        self.seen.lock().unwrap().changes.clone()
    }
}

#[async_trait]
impl RemoteBackend for FakeBackend {
    async fn account(&self) -> Result<AccountView, RpcError> {
        Ok(self.view.lock().unwrap().clone())
    }
    fn confirm_links(&self) -> Vec<ConfirmLinkView> {
        vec![ConfirmLinkView {
            relay: HOME.into(),
            connected: true,
            failures: 0,
        }]
    }
    async fn call(
        &self,
        relay: &str,
        channel: RemoteChannel,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        self.seen.lock().unwrap().calls.push((
            relay.into(),
            channel,
            method.into(),
            params.clone(),
        ));
        (self.answer)(method, &params)
    }
    async fn change(&self, change: &AccountChange) -> Result<(), RpcError> {
        self.seen.lock().unwrap().changes.push(change.clone());
        Ok(())
    }
    async fn open_screen(
        &self,
        relay: &str,
        _session_id: &str,
        _target_id: Option<&str>,
    ) -> Result<pegboard_core::ui::live::ScreenLink, RpcError> {
        let mut seen = self.seen.lock().unwrap();
        seen.screen_opens.push(relay.into());
        if seen.screen_ok {
            let (notice_tx, notices) = mpsc::channel(4);
            let (send, sent) = mpsc::unbounded_channel();
            seen.screen_far.push((notice_tx, sent));
            return Ok(pegboard_core::ui::live::ScreenLink { notices, send });
        }
        Err(RpcError {
            code: pegboard_protocol::codes::SESSION_NOT_FOUND.into(),
            message: "no such session".into(),
            data: None,
        })
    }
    async fn sync_get(&self) -> Result<Option<SyncedSettings>, RpcError> {
        Ok(self.seen.lock().unwrap().synced.clone())
    }
    async fn sync_set(
        &self,
        mut new: SyncedSettings,
        based_on: Option<u64>,
    ) -> Result<SyncedSettings, RpcError> {
        let mut seen = self.seen.lock().unwrap();
        new.version = based_on.unwrap_or(0) + 1;
        seen.sync_sets.push(new.clone());
        seen.synced = Some(new.clone());
        Ok(new)
    }
    fn confirm_events(&self) -> mpsc::UnboundedReceiver<RemoteConfirmEvent> {
        self.events.lock().unwrap().take().expect("taken once")
    }
    async fn respond_confirm(
        &self,
        relay: &str,
        confirm_id: &str,
        answer: ConfirmAnswer,
    ) -> Result<(), RpcError> {
        let mut seen = self.seen.lock().unwrap();
        if seen.respond_fails {
            return Err(RpcError {
                code: "relay_disconnected".into(),
                message: "the stream is down".into(),
                data: None,
            });
        }
        seen.responds
            .push((relay.into(), confirm_id.into(), answer));
        Ok(())
    }
}

/// The browser's dialog: what it was asked to show and to close; `answer` (when set) is the
/// person's answer to each account question, given at once.
#[derive(Default)]
struct FakeAsker {
    shown: Mutex<Vec<Question>>,
    cancelled: Mutex<Vec<String>>,
    page: Mutex<Option<std::sync::Weak<RemotePage>>>,
    answer: Mutex<Option<ConfirmAnswer>>,
    fail: bool,
}

#[async_trait]
impl PersonAsker for FakeAsker {
    async fn show(&self, q: &Question) -> Result<(), UiError> {
        if self.fail {
            return Err(UiError::new("no_dialog", "no window"));
        }
        self.shown.lock().unwrap().push(q.clone());
        if let (Question::Account { confirm_id, .. }, Some(a)) = (q, *self.answer.lock().unwrap()) {
            let page = self.page.lock().unwrap().clone().unwrap();
            let id = confirm_id.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(5)).await;
                if let Some(p) = page.upgrade() {
                    assert!(p.on_person_answer(&id, a));
                }
            });
        }
        Ok(())
    }
    async fn cancel(&self, confirm_id: &str) {
        self.cancelled.lock().unwrap().push(confirm_id.into());
    }
}

struct Rig {
    page: Arc<RemotePage>,
    backend: Arc<FakeBackend>,
    asker: Arc<FakeAsker>,
    events: mpsc::UnboundedSender<RemoteConfirmEvent>,
    topics: Arc<Mutex<Vec<Topic>>>,
}

fn rig_with(
    asker: Option<FakeAsker>,
    answer: impl Fn(&str, &Value) -> Result<Value, RpcError> + Send + Sync + 'static,
) -> Rig {
    rig_guarded(asker, answer, Duration::ZERO)
}

/// `rig_with`, a dialog's answer counting only `guard` after it was asked for.
fn rig_guarded(
    asker: Option<FakeAsker>,
    answer: impl Fn(&str, &Value) -> Result<Value, RpcError> + Send + Sync + 'static,
    guard: Duration,
) -> Rig {
    rig_timed(asker, answer, guard, RemoteTimings::default())
}

/// `rig_guarded` with other remote timings.
fn rig_timed(
    asker: Option<FakeAsker>,
    answer: impl Fn(&str, &Value) -> Result<Value, RpcError> + Send + Sync + 'static,
    guard: Duration,
    timings: RemoteTimings,
) -> Rig {
    let asker = Arc::new(asker.unwrap_or_default());
    let topics = Arc::new(Mutex::new(Vec::new()));
    let t = topics.clone();
    let page = Arc::new(
        RemotePage::with_timings(
            Some(asker.clone() as Arc<dyn PersonAsker>),
            move |topic| t.lock().unwrap().push(topic),
            Duration::from_millis(300),
            guard,
        )
        .with_remote_timings(timings),
    );
    *asker.page.lock().unwrap() = Some(Arc::downgrade(&page));
    let (backend, events) = FakeBackend::new(answer);
    page.set_backend(backend.clone());
    Rig {
        page,
        backend,
        asker,
        events,
        topics,
    }
}

fn rig(answer: Option<ConfirmAnswer>) -> Rig {
    let r = rig_with(None, |_, _| Ok(json!({})));
    *r.asker.answer.lock().unwrap() = answer;
    r
}

async fn json_of(r: Result<UiAnswer, UiError>) -> Value {
    match r {
        Ok(UiAnswer::Json(v)) => v,
        other => panic!("{other:?}"),
    }
}

fn grant_params(relay: &str) -> Value {
    json!({ "relay": relay, "device": LAPTOP, "levels": ["screen.input"] })
}

// ---- account changes ----

#[tokio::test]
async fn account_changes_need_activation_and_the_native_confirm() {
    // Activation is the browser's (★); every account change is one.
    for m in [
        "account.grant",
        "account.ungrant",
        "account.rename",
        "account.remove",
        "settings.sync.set",
    ] {
        assert_eq!(
            pegboard_core::ui::methods::lookup(m),
            Some(Change::Change),
            "{m}"
        );
    }
    let changes: [(&str, Value); 4] = [
        ("account.grant", grant_params(OFFICE)),
        ("account.ungrant", grant_params(OFFICE)),
        (
            "account.rename",
            json!({ "member": LAPTOP, "name": "laptop-3" }),
        ),
        ("account.remove", json!({ "member": LAPTOP })),
    ];
    // The person says no: nothing is signed.
    let r = rig(Some(ConfirmAnswer::Deny));
    for (m, p) in &changes {
        let e = r.page.call(m, p.clone()).await.unwrap_err();
        assert_eq!(e.code, "denied", "{m}");
    }
    assert_eq!(r.asker.shown.lock().unwrap().len(), 4);
    // allowForSession is no approval of an account change.
    *r.asker.answer.lock().unwrap() = Some(ConfirmAnswer::AllowForSession);
    let e = r
        .page
        .call("account.grant", grant_params(OFFICE))
        .await
        .unwrap_err();
    assert_eq!(e.code, "denied");
    assert!(r.backend.changes().is_empty());
    // Nobody answers: nothing is signed, and the dialog is closed.
    let r = rig(None);
    let e = r
        .page
        .call("account.grant", grant_params(OFFICE))
        .await
        .unwrap_err();
    assert_eq!(e.code, "timeout");
    let id = r.asker.shown.lock().unwrap()[0].confirm_id().to_string();
    assert_eq!(*r.asker.cancelled.lock().unwrap(), vec![id.clone()]);
    // A late answer counts for nothing.
    assert!(!r.page.on_person_answer(&id, ConfirmAnswer::Approve));
    assert!(r.backend.changes().is_empty());
    // No dialog to ask in: nothing is signed.
    let r = rig_with(
        Some(FakeAsker {
            fail: true,
            ..FakeAsker::default()
        }),
        |_, _| Ok(json!({})),
    );
    let e = r
        .page
        .call("account.remove", json!({ "member": LAPTOP }))
        .await
        .unwrap_err();
    assert_eq!(e.code, "no_dialog");
    assert!(r.backend.changes().is_empty());
    let none = RemotePage::new(None, |_| {});
    let (b, _tx) = FakeBackend::new(|_, _| Ok(json!({})));
    none.set_backend(b.clone());
    let e = none
        .call("account.remove", json!({ "member": LAPTOP }))
        .await
        .unwrap_err();
    assert_eq!(e.code, "no_dialog");
    assert!(b.changes().is_empty());
    // The person approves: exactly that change, once; the dialog said it as a sentence with
    // the log's names.
    let r = rig(Some(ConfirmAnswer::Approve));
    json_of(r.page.call("account.grant", grant_params(OFFICE)).await).await;
    assert_eq!(
        r.backend.changes(),
        vec![AccountChange::Grant {
            relay: OFFICE.into(),
            device: LAPTOP.into(),
            levels: vec!["screen.input".into()],
        }]
    );
    let shown = r.asker.shown.lock().unwrap()[0].clone();
    let params = shown.request_params();
    assert_eq!(params["kind"], "account");
    assert_eq!(
        params["summary"],
        "「laptop-2」에 「office-mac」의 화면 조작 권한을 추가합니다"
    );
    assert_eq!(params["offerAllowForSession"], false);
    assert!(params.get("browserContextId").is_none());
    assert!(r.topics.lock().unwrap().contains(&Topic::Devices));
    // The synced settings, the same way.
    let r = rig(Some(ConfirmAnswer::Deny));
    let set = json!({ "settings": { "policy": { "forbidClipboard": true } }, "basedOn": null });
    let e = r
        .page
        .call("settings.sync.set", set.clone())
        .await
        .unwrap_err();
    assert_eq!(e.code, "denied");
    assert!(r.backend.seen.lock().unwrap().sync_sets.is_empty());
    *r.asker.answer.lock().unwrap() = Some(ConfirmAnswer::Approve);
    let v = json_of(r.page.call("settings.sync.set", set.clone()).await).await;
    assert_eq!(v["version"], 1);
    let q = r.asker.shown.lock().unwrap()[1].request_params();
    assert_eq!(q["kind"], "account");
    assert_eq!(q["details"][0]["label"], "policy.forbidClipboard");
    assert_eq!(q["details"][0]["value"], "꺼짐 → 켜짐");
    // Read at version 0 (none), now 1: a conflict, before anyone is asked.
    let e = r.page.call("settings.sync.set", set).await.unwrap_err();
    assert_eq!(e.code, "conflict");
    assert_eq!(r.asker.shown.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn grant_button_hidden_and_refused_without_manage() {
    let r = rig(Some(ConfirmAnswer::Approve));
    let v = json_of(r.page.call("account.members", json!({})).await).await;
    assert_eq!(
        v["manages"],
        json!([OFFICE]),
        "the button is on office-mac only"
    );
    assert_eq!(v["me"], ME);
    // home-mac: no manage there; refused before the person is asked.
    let e = r
        .page
        .call("account.grant", grant_params(HOME))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed");
    let e = r
        .page
        .call("account.ungrant", grant_params(HOME))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed");
    let e = r
        .page
        .call("account.audit", json!({ "browser": HOME }))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed");
    assert!(r.asker.shown.lock().unwrap().is_empty());
    assert!(r.backend.changes().is_empty());
    assert!(r.backend.seen.lock().unwrap().calls.is_empty());
    // Taking one's own level back needs no manage (as the log's verifier).
    let own = json!({ "relay": HOME, "device": ME, "levels": ["confirm"] });
    json_of(r.page.call("account.ungrant", own).await).await;
    assert_eq!(r.backend.changes().len(), 1);
    // The log changed since the page read it: manage is read again.
    r.backend.view.lock().unwrap().grants[0].levels = vec!["use".into()];
    let e = r
        .page
        .call("account.grant", grant_params(OFFICE))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed");
    assert_eq!(r.backend.changes().len(), 1);
    // Names and levels the log does not have.
    for p in [
        json!({ "relay": OFFICE, "device": LAPTOP, "levels": ["root"] }),
        json!({ "relay": OFFICE, "device": LAPTOP, "levels": [] }),
        json!({ "relay": "office-mac", "device": LAPTOP, "levels": ["use"] }),
        json!({ "relay": OFFICE, "device": OFFICE, "levels": ["use"] }),
        json!({ "relay": OFFICE, "device": LAPTOP, "levels": ["use"], "by": ME }),
    ] {
        let e = r.page.call("account.grant", p.clone()).await.unwrap_err();
        assert_eq!(e.code, "bad_params", "{p}");
    }
}

#[tokio::test]
async fn without_an_account_every_remote_method_says_no_account() {
    let page = RemotePage::new(None, |_| {});
    for (m, _) in METHODS {
        if !pegboard_core::ui::remote::handles(m) {
            continue;
        }
        let e = page.call(m, json!({})).await.unwrap_err();
        assert_eq!(e.code, "no_account", "{m}");
    }
    let e = page
        .frame(OFFICE, REC, &format!("{TARGET}/000001.jpg"))
        .await
        .unwrap_err();
    assert_eq!(e.code, "no_account");
}

// ---- remote recordings ----

/// A replay model as a remote daemon serializes it (`ReplayModel`), with no actions.
fn model(id: &str) -> Value {
    json!({
        "manifest": {
            "format": 2, "recordingId": id, "sessionId": "s_abcdefgh", "sessionName": "x",
            "profile": "PegboardAgent", "startedAt": "2026-12-07T00:00:00Z", "endedAt": null,
            "chromeVersion": "c", "agentBrowserVersion": "a", "keep": false,
            "screen": "none", "record": [],
        },
        "actions": [], "network": [], "console": [], "incidents": [], "startSeq": null,
        "tabs": [], "tabInfo": [], "visits": [], "views": [],
    })
}

/// Every file under `dir` with its length.
fn files(dir: &Path) -> BTreeSet<(String, u64)> {
    let mut out = BTreeSet::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            let m = std::fs::symlink_metadata(e.path()).unwrap();
            if m.is_dir() {
                todo.push(e.path());
            }
            out.insert((e.path().display().to_string(), m.len()));
        }
    }
    out
}

/// `size` bytes that start as a JPEG does.
fn jpeg(size: usize) -> Vec<u8> {
    let mut b = vec![0xab; size];
    b[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
    b
}

fn frame_answer(size: usize) -> impl Fn(&str, &Value) -> Result<Value, RpcError> {
    move |method, p| match method {
        "recording.frame" => Ok(json!({
            "name": p["name"],
            "bytes": size,
            "data": data_encoding::BASE64.encode(&jpeg(size)),
        })),
        _ => Ok(json!({})),
    }
}

#[tokio::test]
async fn remote_recording_frames_never_touch_disk() {
    // This test alone makes files in this binary: the temporary directory is a fresh one,
    // and so is the home (a daemon's would be the same one).
    let root = tempfile::tempdir().unwrap();
    let tmp = root.path().join("tmp");
    let home = root.path().join("home");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::env::set_var("TMPDIR", &tmp);
    std::env::set_var("PEGBOARD_HOME", &home);
    let before = files(root.path());
    let mb = 1024 * 1024;
    let r = rig_with(None, frame_answer(7 * mb));
    let name = |n: u32| format!("{TARGET}/{n:06}.jpg");
    for n in 1..=12 {
        let b = r.page.frame(OFFICE, REC, &name(n)).await.unwrap();
        assert_eq!(b.len(), 7 * mb);
        assert!(r.page.cached_frame_bytes() <= MAX_FRAME_CACHE_BYTES);
    }
    // At most 64 MiB stays: the newest nine; the first went first.
    assert_eq!(r.page.cached_frame_bytes(), 9 * 7 * mb);
    let asked = |r: &Rig| r.backend.seen.lock().unwrap().calls.len();
    assert_eq!(asked(&r), 12);
    r.page.frame(OFFICE, REC, &name(12)).await.unwrap();
    assert_eq!(asked(&r), 12, "from memory");
    r.page.frame(OFFICE, REC, &name(1)).await.unwrap();
    assert_eq!(asked(&r), 13, "evicted, asked again");
    assert_eq!(files(root.path()), before, "nothing written");
    // Names a recording does not make are not asked for.
    for (rec, n) in [
        (REC, "../x.jpg".to_string()),
        (REC, format!("{TARGET}/1.jpg")),
        ("r_../../", name(1)),
    ] {
        let e = r.page.frame(OFFICE, rec, &n).await.unwrap_err();
        assert_eq!(e.code, "not_found", "{rec} {n}");
    }
    let e = r.page.frame("office-mac", REC, &name(1)).await.unwrap_err();
    assert_eq!(e.code, "bad_params");
    assert_eq!(asked(&r), 13);
    // Over 8 MiB: refused, not kept.
    let big = rig_with(None, frame_answer(9 * mb));
    let e = big.page.frame(OFFICE, REC, &name(1)).await.unwrap_err();
    assert_eq!(e.code, "too_large");
    assert_eq!(big.page.cached_frame_bytes(), 0);
    assert_eq!(files(root.path()), before, "nothing written");
}

#[tokio::test]
async fn remote_recordings_go_on_the_recording_channel() {
    let r = rig_with(None, |method, _| match method {
        "recording.list" => Ok(json!({
            "recordings": [], "totalBytes": 0, "keptBytes": 0,
        })),
        "recording.model" => Ok(model(REC)),
        _ => Ok(json!({})),
    });
    let v = json_of(
        r.page
            .call(
                "remote.recordings.list",
                json!({ "browser": OFFICE, "limit": 10 }),
            )
            .await,
    )
    .await;
    assert_eq!(v["total"], 0);
    let v = json_of(
        r.page
            .call(
                "remote.recordings.get",
                json!({ "browser": OFFICE, "recordingId": REC }),
            )
            .await,
    )
    .await;
    assert_eq!(v, model(REC), "a well-formed model comes as it is");
    let calls = r.backend.seen.lock().unwrap().calls.clone();
    assert_eq!(
        calls
            .iter()
            .map(|(relay, ch, m, _)| (relay.as_str(), *ch, m.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (OFFICE, RemoteChannel::Recording, "recording.list"),
            (OFFICE, RemoteChannel::Recording, "recording.model"),
        ]
    );
    let e = r
        .page
        .call(
            "remote.recordings.get",
            json!({ "browser": OFFICE, "recordingId": "../r" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_found");
}

// ---- remote confirmations ----

fn remote_confirm(id: &str, name: &str) -> ConfirmRequired {
    ConfirmRequired {
        confirm_id: id.into(),
        session_id: SessionId("s_abcdefgh".into()),
        session_name: name.into(),
        profile: "default".into(),
        class: ActionClass::Upload,
        details: vec![ConfirmDetail {
            label: "파일".into(),
            value: "a\u{202e}gpj.exe".into(),
        }],
        offer_allow_for_session: false,
        expires_at: in_secs(60),
    }
}

/// RFC 3339, `secs` from now.
fn in_secs(secs: i64) -> String {
    (time::OffsetDateTime::now_utc() + time::Duration::seconds(secs))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not happen");
}

#[tokio::test]
async fn remote_confirm_shows_on_the_native_dialog_and_answers() {
    let r = rig(None);
    let remote_id = "0123456789abcdef0123456789abcdef";
    r.events
        .send(RemoteConfirmEvent::Pending {
            relay: HOME.into(),
            relay_name: "home-mac".into(),
            confirm: remote_confirm(remote_id, "upload"),
        })
        .unwrap();
    until("the dialog", || !r.asker.shown.lock().unwrap().is_empty()).await;
    let q = r.asker.shown.lock().unwrap()[0].request_params();
    assert_eq!(q["kind"], "command");
    assert_eq!(
        q["remote"],
        json!({ "relay": HOME, "relayName": "home-mac" })
    );
    assert_eq!(q["sessionId"], "s_abcdefgh");
    assert_eq!(
        q["profileDirectory"], "PegboardAgent",
        "the directory name (3a-8)"
    );
    assert_eq!(q["actionClass"], "upload");
    assert_eq!(q["details"][0]["value"], "a\\u{202e}gpj.exe");
    let local = q["confirmId"].as_str().unwrap().to_string();
    assert_ne!(local, remote_id, "this daemon's own id, not the relay's");
    // The page's card says the same.
    let cards = r.page.pending_cards();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0]["confirmId"], local.as_str());
    assert_eq!(cards[0]["remote"]["relayName"], "home-mac");
    assert!(r.topics.lock().unwrap().contains(&Topic::Confirmations));
    // The dialog's answer goes back through the relay; the page's comes too late.
    assert!(r.page.on_person_answer(&local, ConfirmAnswer::Approve));
    until("the answer", || {
        !r.backend.seen.lock().unwrap().responds.is_empty()
    })
    .await;
    assert_eq!(
        r.backend.seen.lock().unwrap().responds,
        vec![(
            HOME.to_string(),
            remote_id.to_string(),
            ConfirmAnswer::Approve
        )]
    );
    let e = r
        .page
        .call(
            "remote.confirm.respond",
            json!({ "confirmId": local, "answer": "deny" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(r.page.pending_cards().is_empty());
    // A second one, answered on the page: the dialog is closed, the answer goes once.
    let second = "fedcba9876543210fedcba9876543210";
    r.events
        .send(RemoteConfirmEvent::Pending {
            relay: HOME.into(),
            relay_name: "home-mac".into(),
            confirm: remote_confirm(second, "x"),
        })
        .unwrap();
    until("the card", || r.page.pending_cards().len() == 1).await;
    let local2 = r.page.pending_cards()[0]["confirmId"]
        .as_str()
        .unwrap()
        .to_string();
    let e = r
        .page
        .call(
            "remote.confirm.respond",
            json!({ "confirmId": local2, "answer": "allowForSession" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "bad_params", "not offered");
    json_of(
        r.page
            .call(
                "remote.confirm.respond",
                json!({ "confirmId": local2, "answer": "deny" }),
            )
            .await,
    )
    .await;
    assert!(r.asker.cancelled.lock().unwrap().contains(&local2));
    assert!(!r.page.on_person_answer(&local2, ConfirmAnswer::Approve));
    assert_eq!(r.backend.seen.lock().unwrap().responds.len(), 2);
    assert_eq!(
        r.backend.seen.lock().unwrap().responds[1],
        (HOME.to_string(), second.to_string(), ConfirmAnswer::Deny)
    );
    // A third one ends elsewhere: dialog and card go.
    let third = "00000000000000000000000000000003";
    r.events
        .send(RemoteConfirmEvent::Pending {
            relay: HOME.into(),
            relay_name: "home-mac".into(),
            confirm: remote_confirm(third, "x"),
        })
        .unwrap();
    until("the card", || r.page.pending_cards().len() == 1).await;
    let local3 = r.page.pending_cards()[0]["confirmId"]
        .as_str()
        .unwrap()
        .to_string();
    r.events
        .send(RemoteConfirmEvent::Gone {
            relay: HOME.into(),
            confirm_id: third.into(),
        })
        .unwrap();
    until("gone", || r.page.pending_cards().is_empty()).await;
    until("closed", || {
        r.asker.cancelled.lock().unwrap().contains(&local3)
    })
    .await;
    // One the dialog would not take (another class, a bad id) is not shown at all.
    let mut odd = remote_confirm("00000000000000000000000000000004", "x");
    odd.class = ActionClass::Eval;
    let mut bad_id = remote_confirm("../", "x");
    bad_id.class = ActionClass::Upload;
    for c in [odd, bad_id] {
        r.events
            .send(RemoteConfirmEvent::Pending {
                relay: HOME.into(),
                relay_name: "home-mac".into(),
                confirm: c,
            })
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(r.page.pending_cards().is_empty());
    assert_eq!(r.asker.shown.lock().unwrap().len(), 3);
}

// ---- remote text ----

#[tokio::test]
async fn remote_text_is_passed_as_json_strings() {
    let html = "<img src=x onerror=alert(1)>";
    let r = rig_with(None, move |method, _| match method {
        "session.list" => Ok(json!([
            {
                "id": "s_abcdefgh", "name": format!("{html}\u{202e}"), "profile": "default",
                "tabGroupId": 1, "targets": [], "state": "active", "recordingId": REC,
                "createdAt": "x", "lastActivityAt": "x", "token": "secret-token",
                "origin": { "via": "relay", "device": ME, "deviceName": "this\u{0}mac" },
            },
            {
                "id": "s_bcdefghi", "name": "theirs", "profile": "work",
                "tabGroupId": 2, "targets": [], "state": "active", "recordingId": REC,
                "createdAt": "x", "lastActivityAt": "x",
                "origin": { "via": "relay", "device": LAPTOP, "deviceName": "laptop-2" },
            },
        ])),
        _ => Ok(json!({})),
    });
    r.backend.view.lock().unwrap().members[2].name = format!("{html}\u{200b}");
    let v = json_of(
        r.page
            .call("remote.sessions", json!({ "browser": OFFICE }))
            .await,
    )
    .await;
    let sessions = v["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1, "only this device's");
    assert_eq!(sessions[0]["name"], format!("{html}\\u{{202e}}"));
    assert_eq!(sessions[0]["profile"], "PegboardAgent");
    assert_eq!(sessions[0]["origin"]["deviceName"], "this\\u{0}mac");
    assert!(sessions[0].get("token").is_none());
    let v = json_of(r.page.call("remote.browsers", json!({})).await).await;
    let office = v["browsers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["browser"] == OFFICE)
        .unwrap();
    assert_eq!(office["name"], format!("{html}\\u{{200b}}"));
    assert!(office["name"].is_string());
    let home = v["browsers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["browser"] == HOME)
        .unwrap();
    assert_eq!(home["confirm"], "connected");
    assert_eq!(v["me"]["name"], "this-mac");
    // A remote error's words are text too.
    let r = rig_with(None, |_, _| {
        Err(RpcError {
            code: "relay_offline".into(),
            message: "down\u{202e}<script>".into(),
            data: None,
        })
    });
    let e = r
        .page
        .call("remote.sessions", json!({ "browser": OFFICE }))
        .await
        .unwrap_err();
    assert_eq!(e.code, "offline");
    assert_eq!(e.message, "down\\u{202e}<script>");
}

// ---- review of task 8: limits and typed answers ----

/// A relay id of its own for each `n`.
fn relay_n(n: u32) -> String {
    let mut s = String::from("r_");
    let mut x = n;
    for _ in 0..16 {
        s.push((b'a' + (x % 26) as u8) as char);
        x /= 26;
    }
    s
}

fn pending(relay: &str, n: u32) -> RemoteConfirmEvent {
    RemoteConfirmEvent::Pending {
        relay: relay.into(),
        relay_name: "home-mac".into(),
        confirm: remote_confirm(&format!("{n:032x}"), "x"),
    }
}

fn dialogs(r: &Rig) -> Vec<String> {
    r.asker
        .shown
        .lock()
        .unwrap()
        .iter()
        .map(|q| q.confirm_id().to_string())
        .collect()
}

/// A relay that sends confirmation after confirmation fills neither the page nor the
/// browser's dialogs: 8 a relay and 32 in all wait, more are not shown (and not answered
/// here: the remote's own time limit and its screen decide), one dialog a relay is up at a
/// time (the next when it closes), six a minute at most.
#[tokio::test]
async fn remote_confirmations_have_limits() {
    let r = rig(None);
    for n in 1..=10 {
        r.events.send(pending(HOME, n)).unwrap();
    }
    until("eight cards", || r.page.pending_cards().len() == 8).await;
    until("one dialog", || dialogs(&r).len() == 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.page.pending_cards().len(), 8);
    assert!(
        r.backend.seen.lock().unwrap().responds.is_empty(),
        "nothing is answered for the person"
    );
    assert_eq!(dialogs(&r).len(), 1, "one dialog a relay at a time");
    // Answering it shows the next one; six a minute, then cards only.
    for k in 1..=6 {
        let up = dialogs(&r)[k - 1].clone();
        assert!(r.page.on_person_answer(&up, ConfirmAnswer::Deny));
        if k < 6 {
            until("the next dialog", || dialogs(&r).len() == k + 1).await;
        }
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(dialogs(&r).len(), 6, "six a minute");
    until("answered", || r.page.pending_cards().len() == 2).await;
    assert_eq!(r.backend.seen.lock().unwrap().responds.len(), 6);
    // Other relays: 32 cards in all; the rest are not shown, and not denied.
    for k in 0..5u32 {
        let relay = relay_n(k);
        for n in 0..8 {
            r.events.send(pending(&relay, 100 + k * 10 + n)).unwrap();
        }
    }
    until("full", || r.page.pending_cards().len() == 32).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.page.pending_cards().len(), 32);
    assert_eq!(
        r.backend.seen.lock().unwrap().responds.len(),
        6,
        "only the person's answers went"
    );
}

/// A remote confirmation waits here until its `expiresAt`, five minutes at most and never
/// less than the least wait (the clocks of two machines differ); one with no time is not
/// shown.
#[tokio::test]
async fn remote_confirmations_expire_here_too() {
    let floor = Duration::from_millis(600);
    let r = rig_timed(
        None,
        |_, _| Ok(json!({})),
        Duration::ZERO,
        RemoteTimings {
            min_remote_wait: floor,
            ..RemoteTimings::default()
        },
    );
    let mut soon = remote_confirm(&format!("{:032x}", 1), "x");
    soon.expires_at = in_secs(1);
    let mut late = remote_confirm(&format!("{:032x}", 2), "x");
    late.expires_at = in_secs(3600);
    let mut none = remote_confirm(&format!("{:032x}", 4), "x");
    none.expires_at = "soon".into();
    for (n, c) in [soon, late, none].into_iter().enumerate() {
        let relay = if n == 0 { HOME } else { OFFICE };
        r.events
            .send(RemoteConfirmEvent::Pending {
                relay: relay.into(),
                relay_name: "x".into(),
                confirm: c,
            })
            .unwrap();
    }
    until("two cards", || r.page.pending_cards().len() == 2).await;
    let five = time::OffsetDateTime::now_utc() + time::Duration::seconds(301);
    for c in r.page.pending_cards() {
        let at = time::OffsetDateTime::parse(
            c["expiresAt"].as_str().unwrap(),
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert!(at <= five, "{at}");
    }
    let soon_id = r
        .page
        .pending_cards()
        .into_iter()
        .find(|c| c["remote"]["relay"] == HOME)
        .unwrap()["confirmId"]
        .as_str()
        .unwrap()
        .to_string();
    until("over", || r.page.pending_cards().len() == 1).await;
    until("its dialog closed", || {
        r.asker.cancelled.lock().unwrap().contains(&soon_id)
    })
    .await;
    assert!(r.backend.seen.lock().unwrap().responds.is_empty());
}

/// This machine's clock ahead of the remote's: a confirmation whose `expiresAt` is past
/// here is still shown for the least wait (the remote's own time limit ends it), not
/// dropped without a word.
#[tokio::test]
async fn a_clock_ahead_of_the_remotes_still_shows_its_confirmations() {
    let r = rig(None);
    let mut c = remote_confirm(&format!("{:032x}", 1), "x");
    // The remote gave it 60 s; this clock is 90 s ahead.
    c.expires_at = in_secs(-30);
    r.events
        .send(RemoteConfirmEvent::Pending {
            relay: HOME.into(),
            relay_name: "x".into(),
            confirm: c,
        })
        .unwrap();
    until("the card", || r.page.pending_cards().len() == 1).await;
    let at = time::OffsetDateTime::parse(
        r.page.pending_cards()[0]["expiresAt"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    let least = time::OffsetDateTime::now_utc() + time::Duration::seconds(50);
    assert!(at >= least, "{at}");
    until("its dialog", || dialogs(&r).len() == 1).await;
}

/// A dialog's answer that comes too soon is no person's: a remote one counts for nothing
/// (the card stays), an account question's is a "no".
#[tokio::test]
async fn answers_within_the_guard_count_for_nothing() {
    let r = rig_guarded(None, |_, _| Ok(json!({})), Duration::from_millis(400));
    r.events.send(pending(HOME, 1)).unwrap();
    until("the dialog", || dialogs(&r).len() == 1).await;
    let id = dialogs(&r)[0].clone();
    assert!(r.page.on_person_answer(&id, ConfirmAnswer::Approve));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(r.backend.seen.lock().unwrap().responds.is_empty());
    assert_eq!(r.page.pending_cards().len(), 1, "the card stays");
    // Its dialog is shown once more after the guard (the answer is not lost unseen).
    until("shown again", || dialogs(&r).len() == 2).await;
    assert_eq!(dialogs(&r)[1], id);
    // Too soon again: no third time.
    assert!(r.page.on_person_answer(&id, ConfirmAnswer::Approve));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(dialogs(&r).len(), 2, "shown again once only");
    assert!(r.backend.seen.lock().unwrap().responds.is_empty());
    // The page still answers it.
    json_of(
        r.page
            .call(
                "remote.confirm.respond",
                json!({ "confirmId": id, "answer": "approve" }),
            )
            .await,
    )
    .await;
    assert_eq!(r.backend.seen.lock().unwrap().responds.len(), 1);
    // An account question answered at once: a "no".
    *r.asker.answer.lock().unwrap() = Some(ConfirmAnswer::Approve);
    let e = r
        .page
        .call("account.grant", grant_params(OFFICE))
        .await
        .unwrap_err();
    assert_eq!(e.code, "denied");
    assert!(r.backend.changes().is_empty());
}

/// The dialog's `allowForSession` where it is not offered is taken as no answer.
#[tokio::test]
async fn the_dialog_cannot_allow_for_the_session_unoffered() {
    let r = rig(None);
    r.events.send(pending(HOME, 1)).unwrap();
    until("the dialog", || dialogs(&r).len() == 1).await;
    let id = dialogs(&r)[0].clone();
    assert!(r.page.on_person_answer(&id, ConfirmAnswer::AllowForSession));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(r.backend.seen.lock().unwrap().responds.is_empty());
    assert_eq!(r.page.pending_cards().len(), 1);
}

/// A page answer that does not reach the relay leaves the card on the page, and says so.
#[tokio::test]
async fn an_answer_that_did_not_go_leaves_the_card() {
    let r = rig(None);
    r.events.send(pending(HOME, 1)).unwrap();
    until("the card", || r.page.pending_cards().len() == 1).await;
    let id = r.page.pending_cards()[0]["confirmId"]
        .as_str()
        .unwrap()
        .to_string();
    r.backend.seen.lock().unwrap().respond_fails = true;
    let e = r
        .page
        .call(
            "remote.confirm.respond",
            json!({ "confirmId": id, "answer": "deny" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "offline");
    assert_eq!(r.page.pending_cards().len(), 1, "back on the page");
    r.backend.seen.lock().unwrap().respond_fails = false;
    json_of(
        r.page
            .call(
                "remote.confirm.respond",
                json!({ "confirmId": id, "answer": "deny" }),
            )
            .await,
    )
    .await;
    assert!(r.page.pending_cards().is_empty());
}

/// After lost events the page is told all that waits: what is not there goes, what is new
/// comes, the relay's name is the log's now.
#[tokio::test]
async fn a_resync_and_a_rename_set_the_cards_right() {
    let r = rig(None);
    r.events.send(pending(HOME, 1)).unwrap();
    r.events.send(pending(HOME, 2)).unwrap();
    until("two cards", || r.page.pending_cards().len() == 2).await;
    r.events
        .send(RemoteConfirmEvent::Resync {
            relays: vec![RelayPending {
                relay: HOME.into(),
                relay_name: "home\u{202e}2".into(),
                pending: vec![
                    remote_confirm(&format!("{:032x}", 2), "x"),
                    remote_confirm(&format!("{:032x}", 3), "x"),
                ],
            }],
        })
        .unwrap();
    until("resynced", || {
        let c = r.page.pending_cards();
        c.len() == 2
            && c.iter()
                .all(|c| c["remote"]["relayName"] == "home\\u{202e}2")
    })
    .await;
    r.events
        .send(RemoteConfirmEvent::Renamed {
            relay: HOME.into(),
            relay_name: "home-3".into(),
        })
        .unwrap();
    until("renamed", || {
        r.page
            .pending_cards()
            .iter()
            .all(|c| c["remote"]["relayName"] == "home-3")
    })
    .await;
    r.events
        .send(RemoteConfirmEvent::Resync { relays: vec![] })
        .unwrap();
    until("none", || r.page.pending_cards().is_empty()).await;
}

/// A confirmation answered here and still in a resync's list (it was read before the
/// answer reached the remote) does not come back as a card.
#[tokio::test]
async fn a_resync_does_not_bring_back_what_was_answered() {
    let r = rig(None);
    r.events.send(pending(HOME, 1)).unwrap();
    until("the card", || r.page.pending_cards().len() == 1).await;
    let id = r.page.pending_cards()[0]["confirmId"]
        .as_str()
        .unwrap()
        .to_string();
    json_of(
        r.page
            .call(
                "remote.confirm.respond",
                json!({ "confirmId": id, "answer": "deny" }),
            )
            .await,
    )
    .await;
    assert!(r.page.pending_cards().is_empty());
    r.events
        .send(RemoteConfirmEvent::Resync {
            relays: vec![RelayPending {
                relay: HOME.into(),
                relay_name: "home-mac".into(),
                pending: vec![
                    remote_confirm(&format!("{:032x}", 1), "x"),
                    remote_confirm(&format!("{:032x}", 2), "x"),
                ],
            }],
        })
        .unwrap();
    until("the new one", || r.page.pending_cards().len() == 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.page.pending_cards().len(), 1);
    // A plain notice of it again (a relay that sends it twice) does not bring it back either.
    r.events.send(pending(HOME, 1)).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.page.pending_cards().len(), 1);
}

/// A frame kept in memory is served only while the log says this device may read the
/// relay's recordings: a hit reads the log again when it was read long enough ago.
#[tokio::test]
async fn a_kept_frame_is_served_only_with_the_level() {
    let r = rig_timed(
        None,
        frame_answer(1000),
        Duration::ZERO,
        RemoteTimings {
            frame_recheck: Duration::ZERO,
            ..RemoteTimings::default()
        },
    );
    let name = format!("{TARGET}/000001.jpg");
    r.page.frame(HOME, REC, &name).await.unwrap();
    let asked = r.backend.seen.lock().unwrap().calls.len();
    r.page.frame(HOME, REC, &name).await.unwrap();
    assert_eq!(r.backend.seen.lock().unwrap().calls.len(), asked, "a hit");
    // The log takes recording.read away; nothing else reads it.
    r.backend.view.lock().unwrap().grants[1].levels = vec!["use".into()];
    r.page.frame(HOME, REC, &name).await.unwrap();
    assert_eq!(
        r.backend.seen.lock().unwrap().calls.len(),
        asked + 1,
        "not served from memory: the relay is asked (and judges)"
    );
}

/// Kept frames go when the relay or the log says this device may not read them any more;
/// a frame must be a JPEG.
#[tokio::test]
async fn kept_frames_go_with_the_level_and_are_jpeg() {
    let refuse = Arc::new(Mutex::new(false));
    let rf = refuse.clone();
    let r = rig_with(None, move |method, p| {
        if *rf.lock().unwrap() {
            return Err(RpcError {
                code: "relay_refused".into(),
                message: "no".into(),
                data: None,
            });
        }
        frame_answer(1000)(method, p)
    });
    let name = format!("{TARGET}/000001.jpg");
    r.page.frame(OFFICE, REC, &name).await.unwrap();
    r.page.frame(HOME, REC, &name).await.unwrap();
    assert_eq!(r.page.cached_frame_bytes(), 2000);
    // The relay refuses: its frames go.
    *refuse.lock().unwrap() = true;
    let e = r
        .page
        .call("remote.recordings.list", json!({ "browser": OFFICE }))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed");
    assert_eq!(r.page.cached_frame_bytes(), 1000);
    // The log takes recording.read away: its frames go when it is read.
    r.backend.view.lock().unwrap().grants[1].levels = vec!["use".into()];
    json_of(r.page.call("remote.browsers", json!({})).await).await;
    assert_eq!(r.page.cached_frame_bytes(), 0);
    let asked = r.backend.seen.lock().unwrap().calls.len();
    *refuse.lock().unwrap() = false;
    r.page.frame(HOME, REC, &name).await.unwrap();
    assert_eq!(
        r.backend.seen.lock().unwrap().calls.len(),
        asked + 1,
        "asked again"
    );
    // Not a JPEG: refused, not kept.
    let png = rig_with(None, |_, p| {
        Ok(json!({ "name": p["name"], "bytes": 4,
                   "data": data_encoding::BASE64.encode(b"\x89PNG") }))
    });
    let e = png.page.frame(OFFICE, REC, &name).await.unwrap_err();
    assert_eq!(e.code, "remote_failed");
    assert_eq!(png.page.cached_frame_bytes(), 0);
}

/// manage alone does not keep frames: the recording channel needs recording.read (design
/// S10, manage only widens what it shows).
#[tokio::test]
async fn kept_frames_go_when_only_manage_is_left() {
    let r = rig_with(None, frame_answer(1000));
    let name = format!("{TARGET}/000001.jpg");
    r.page.frame(OFFICE, REC, &name).await.unwrap();
    assert_eq!(r.page.cached_frame_bytes(), 1000);
    r.backend.view.lock().unwrap().grants[0].levels = vec!["use".into(), "manage".into()];
    json_of(r.page.call("remote.browsers", json!({})).await).await;
    assert_eq!(r.page.cached_frame_bytes(), 0);
}

/// The relay's model and audit are taken as types: a field the daemon does not write is
/// refused, the audit keeps its own fields as text, a list entry the page could not name is
/// left out.
#[tokio::test]
async fn relay_answers_are_typed() {
    let r = rig_with(None, |method, _| match method {
        "recording.model" => {
            let mut m = model(REC);
            m["html"] = json!("<b>x</b>");
            Ok(m)
        }
        "relay.audit.tail" => Ok(json!({ "events": [
            { "ts": "t", "event": "call", "deviceName": "a\u{202e}b", "html": "<b>" },
            { "ts": "t2", "event": "call.repeated", "count": 41, "since": "t1",
              "device": "d_x", "channel": "recording", "method": "recording.frame",
              "outcome": "ok" },
        ]})),
        "recording.list" => {
            let one = |id: &str| {
                json!({
                    "recordingId": id, "sessionId": "s_abcdefgh", "sessionName": "x",
                    "profile": "p", "startedAt": "t", "endedAt": null, "running": false,
                    "keep": false, "screen": "none", "screenBytes": 0, "totalBytes": 0,
                    "commands": 0, "failed": 0, "denied": 0, "human": 0,
                })
            };
            Ok(json!({ "recordings": [one(REC), one("../../x")],
                       "totalBytes": 0, "keptBytes": 0 }))
        }
        _ => Ok(json!({})),
    });
    let e = r
        .page
        .call(
            "remote.recordings.get",
            json!({ "browser": OFFICE, "recordingId": REC }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "remote_failed");
    let v = json_of(
        r.page
            .call("account.audit", json!({ "browser": OFFICE }))
            .await,
    )
    .await;
    assert_eq!(
        v,
        json!({ "events": [
            { "ts": "t", "event": "call", "deviceName": "a\\u{202e}b" },
            // The relay's count line keeps its count and since (design 3a-59).
            { "ts": "t2", "event": "call.repeated", "count": 41, "since": "t1",
              "device": "d_x", "channel": "recording", "method": "recording.frame",
              "outcome": "ok" },
        ] })
    );
    let v = json_of(
        r.page
            .call("remote.recordings.list", json!({ "browser": OFFICE }))
            .await,
    )
    .await;
    assert_eq!(v["total"], 1);
    assert_eq!(v["recordings"][0]["recordingId"], REC);
}

/// The account dialog's names: escaped once, marked off, and a warning when another member
/// has the same name.
#[tokio::test]
async fn account_dialog_names_are_shown_once_and_twins_warned() {
    let r = rig(Some(ConfirmAnswer::Approve));
    r.backend.view.lock().unwrap().members[1].name = "laptop\\2".into();
    json_of(r.page.call("account.grant", grant_params(OFFICE)).await).await;
    let q = r.asker.shown.lock().unwrap()[0].request_params();
    assert_eq!(
        q["summary"],
        "「laptop\\\\2」에 「office-mac」의 화면 조작 권한을 추가합니다"
    );
    assert_eq!(
        q["details"][1]["value"],
        format!("「laptop\\\\2」 ({LAPTOP})")
    );
    assert_eq!(q["details"].as_array().unwrap().len(), 3, "no warning");
    // Another member named office-mac.
    r.backend.view.lock().unwrap().members[3].name = "office-mac".into();
    json_of(r.page.call("account.grant", grant_params(OFFICE)).await).await;
    let q = r.asker.shown.lock().unwrap()[1].request_params();
    assert_eq!(q["details"][3]["label"], "주의");
    assert!(q["details"][3]["value"]
        .as_str()
        .unwrap()
        .contains("「office-mac」"));
    // A new name another member has.
    json_of(
        r.page
            .call(
                "account.rename",
                json!({ "member": LAPTOP, "name": "this-mac" }),
            )
            .await,
    )
    .await;
    let q = r.asker.shown.lock().unwrap()[2].request_params();
    assert_eq!(q["details"][2]["label"], "주의");
    json_of(
        r.page
            .call("account.remove", json!({ "member": OFFICE }))
            .await,
    )
    .await;
    let q = r.asker.shown.lock().unwrap()[3].request_params();
    assert_eq!(q["details"][1]["label"], "주의");
}

/// The synced settings' dialog shows every change whole: names added and taken out on
/// lines of their own, what loosens first and marked, and refuses what it cannot show.
#[tokio::test]
async fn the_synced_settings_dialog_hides_nothing() {
    let r = rig(Some(ConfirmAnswer::Approve));
    let set =
        |settings: Value, based_on: Value| json!({ "settings": settings, "basedOn": based_on });
    json_of(
        r.page
            .call(
                "settings.sync.set",
                set(
                    json!({ "policy": { "deny": ["eval", "upload"], "forbidClipboard": true },
                            "relays": { OFFICE: { "maxSessions": 2 } } }),
                    Value::Null,
                ),
            )
            .await,
    )
    .await;
    json_of(
        r.page
            .call(
                "settings.sync.set",
                set(
                    json!({ "policy": { "deny": ["upload", "state"] },
                            "relays": { OFFICE: { "maxSessions": 4 } } }),
                    json!(1),
                ),
            )
            .await,
    )
    .await;
    let q = r.asker.shown.lock().unwrap()[1].request_params();
    let lines: Vec<(String, String)> = q["details"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["label"].as_str().unwrap().to_string(),
                d["value"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        lines,
        vec![
            ("policy.deny".into(), "제한 완화 · −제거: eval".into()),
            (
                "policy.forbidClipboard".into(),
                "제한 완화 · 켜짐 → 꺼짐".into()
            ),
            (
                format!("relays.{OFFICE}.maxSessions"),
                "제한 완화 · 2 → 4".into()
            ),
            ("policy.deny".into(), "+추가: state".into()),
        ]
    );
    assert_eq!(
        q["summary"],
        "계정의 모든 기기에 동기화 설정(버전 2)을 적용합니다. 그중 3개 항목은 제한을 완화합니다."
    );
    // More than the dialog shows, or a value too long: refused before anyone is asked.
    let relays: serde_json::Map<String, Value> = (0..41)
        .map(|n| (relay_n(n), json!({ "maxSessions": 1 })))
        .collect();
    for (k, _) in relays.clone() {
        r.backend
            .view
            .lock()
            .unwrap()
            .members
            .push(member(&k, MemberKind::Relay, "x"));
    }
    let e = r
        .page
        .call(
            "settings.sync.set",
            set(json!({ "relays": relays }), json!(2)),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "bad_params", "{}", e.message);
    let long: Vec<String> = (0..60)
        .map(|n| format!("site-{n:02}.example.com"))
        .collect();
    let e = r
        .page
        .call(
            "settings.sync.set",
            set(
                json!({ "recording": { "screenOffDomains": long } }),
                json!(2),
            ),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "bad_params", "{}", e.message);
    assert_eq!(r.asker.shown.lock().unwrap().len(), 2);
    // A relay's limits for a relay that is not one of the account's.
    let e = r
        .page
        .call(
            "settings.sync.set",
            set(
                json!({ "relays": { "r_zzzzzzzzzzzzzzzz": { "maxSessions": 1 } } }),
                json!(2),
            ),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "bad_params");
    assert_eq!(r.asker.shown.lock().unwrap().len(), 2);
    // Every changed key is checked, not the first: a live relay of the account first does
    // not let one that is no member through after it.
    let e = r
        .page
        .call(
            "settings.sync.set",
            set(
                json!({ "relays": { OFFICE: { "maxSessions": 5 },
                                    "r_zzzzzzzzzzzzzzzz": { "maxSessions": 1 } } }),
                json!(2),
            ),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "bad_params", "{}", e.message);
    assert!(e.message.contains("r_zzzzzzzzzzzzzzzz"), "{}", e.message);
    assert_eq!(r.asker.shown.lock().unwrap().len(), 2);
    // A relay's profiles meet the local ones: naming some narrows, adding one loosens.
    let profiles = |p: Value| json!({ "relays": { OFFICE: { "maxSessions": 4, "profiles": p } } });
    for (n, (p, line)) in [
        (json!(["default"]), "제한 없음 → default"),
        (json!(["default", "work"]), "제한 완화 · +추가: work"),
        (json!(["work"]), "−제거: default"),
        (Value::Null, "제한 완화 · work → 제한 없음"),
    ]
    .into_iter()
    .enumerate()
    {
        let base = json!(2 + n);
        let mut s = profiles(p);
        s["policy"] = json!({ "deny": ["upload", "state"] });
        json_of(r.page.call("settings.sync.set", set(s, base)).await).await;
        let q = r.asker.shown.lock().unwrap()[2 + n].request_params();
        assert_eq!(q["details"][0]["value"], line, "{n}");
    }
}

/// A live remote screen opens only to a relay this device holds `screen.view` on in the
/// verified log read now: without it no stream is opened at all (task 10b, design 3a-94),
/// with it the stream is asked for.
#[tokio::test]
async fn a_live_screen_opens_only_with_screen_view() {
    let r = rig(None);
    let open = json!({ "browser": HOME, "sessionId": "s_abcdefgh" });
    let e = r
        .page
        .call("remote.screen.open", open.clone())
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed", "{e:?}");
    assert!(r.backend.seen.lock().unwrap().screen_opens.is_empty());
    // A relay this device may use and manage, but not view: refused too.
    let e = r
        .page
        .call(
            "remote.screen.open",
            json!({ "browser": OFFICE, "sessionId": "s_abcdefgh" }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed", "{e:?}");
    assert!(r.backend.seen.lock().unwrap().screen_opens.is_empty());
    r.backend.view.lock().unwrap().grants[1]
        .levels
        .push("screen.view".into());
    let e = r.page.call("remote.screen.open", open).await.unwrap_err();
    assert_eq!(e.code, "not_found", "{e:?}");
    assert_eq!(r.backend.seen.lock().unwrap().screen_opens, vec![HOME]);
}

/// A live screen closes as soon as the verified log, read again for anything, says this
/// device may not view that relay any more; and every one closes when this device is in no
/// account (design 3a-94).
#[tokio::test]
async fn a_live_screen_closes_when_screen_view_goes() {
    let r = rig(None);
    r.backend.view.lock().unwrap().grants[1]
        .levels
        .push("screen.view".into());
    r.backend.seen.lock().unwrap().screen_ok = true;
    let open = json!({ "browser": HOME, "sessionId": "s_abcdefgh" });
    json_of(r.page.call("remote.screen.open", open.clone()).await).await;
    assert_eq!(r.page.live_screens(), 1);
    // The log still grants it: the screen stays.
    json_of(r.page.call("account.members", json!({})).await).await;
    assert_eq!(r.page.live_screens(), 1);
    r.backend.view.lock().unwrap().grants[1]
        .levels
        .retain(|l| l != "screen.view");
    json_of(r.page.call("account.members", json!({})).await).await;
    assert_eq!(r.page.live_screens(), 0, "closed with the level");
    // Its stream to the relay is closed too (the relay turns its control off).
    let (_, mut sent) = r.backend.seen.lock().unwrap().screen_far.remove(0);
    while let Ok(_credit) = sent.try_recv() {}
    assert!(matches!(
        sent.try_recv(),
        Err(mpsc::error::TryRecvError::Disconnected)
    ));
}
