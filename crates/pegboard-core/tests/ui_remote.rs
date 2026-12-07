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
    Question, RemoteBackend, RemoteChannel, RemoteConfirmEvent, RemotePage, MAX_FRAME_CACHE_BYTES,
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
    synced: Option<SyncedSettings>,
    sync_sets: Vec<SyncedSettings>,
}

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
        self.seen
            .lock()
            .unwrap()
            .responds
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
    let asker = Arc::new(asker.unwrap_or_default());
    let topics = Arc::new(Mutex::new(Vec::new()));
    let t = topics.clone();
    let page = Arc::new(RemotePage::with_ask_timeout(
        Some(asker.clone() as Arc<dyn PersonAsker>),
        move |topic| t.lock().unwrap().push(topic),
        Duration::from_millis(300),
    ));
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
        "laptop-2에게 office-mac의 화면 조작 권한을 준다"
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
    assert_eq!(q["details"][0]["value"], "true");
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

fn frame_answer(size: usize) -> impl Fn(&str, &Value) -> Result<Value, RpcError> {
    move |method, p| match method {
        "recording.frame" => Ok(json!({
            "name": p["name"],
            "bytes": size,
            "data": data_encoding::BASE64.encode(&vec![0xab; size]),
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
        "recording.model" => Ok(json!({ "title": "<b>x</b>" })),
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
    assert_eq!(v["title"], "<b>x</b>", "a JSON string as it came");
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
        expires_at: "2026-12-07T00:01:00Z".into(),
    }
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
