//! The remote daemon's socket methods for the relay (phase 5 S10, S12, S13): a recording's
//! replay model and frames, and confirmation answers of a person on another device. The API
//! server with a stub handler that answers them as the daemon's dispatch does: no browser.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use pegboard_core::actionlog::{
    read, write_manifest_file, ActionEntry, ActionLog, Manifest, ScreenStatus,
};
use pegboard_core::api::{serve_with, Client, Handler, ServeOptions};
use pegboard_core::confirm::{
    confirm_method, ConfirmAsk, ConfirmBroker, ConfirmSubscription, CONFIRM_TIMEOUT,
};
use pegboard_core::paths::{paths_in, Paths};
use pegboard_core::recording::config::RecordingConfig;
use pegboard_core::recording::format::{FrameKind, IndexLine};
use pegboard_core::recording::replay::remote::{
    recording_method, MAX_FRAME_BYTES, MAX_MODEL_BYTES,
};
use pegboard_protocol::{
    codes, ActionClass, ConfirmBy, ConfirmOutcome, Request, Response, RpcError, SessionId, JSONRPC,
};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader as AsyncBufReader};

const T1: &str = "0123456789ABCDEF0123456789ABCDEF";
const T2: &str = "FEDCBA9876543210FEDCBA9876543210";
const RA: &str = "r_aaaaaaaa";
const RB: &str = "r_bbbbbbbb";
const DEVICE: &str = "d_abcdefghijk23456";

/// Answers the confirmation and recording methods as the daemon's dispatch does.
struct Stub {
    paths: Paths,
    config: RecordingConfig,
    broker: Arc<ConfirmBroker>,
}

#[async_trait]
impl Handler for Stub {
    async fn handle(&self, req: Request) -> Response {
        let outcome = confirm_method(&self.broker, &req.method, &req.params)
            .or_else(|| recording_method(&self.paths, &self.config, &req.method, &req.params))
            .unwrap_or_else(|| {
                Err(RpcError {
                    code: codes::UNKNOWN_METHOD.into(),
                    message: "unknown method".into(),
                    data: None,
                })
            });
        let (result, error) = match outcome {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e)),
        };
        Response {
            jsonrpc: JSONRPC.to_string(),
            id: req.id,
            result,
            error,
        }
    }

    fn confirm_subscription(
        &self,
        scope: pegboard_core::confirm::ConfirmScope,
    ) -> Result<ConfirmSubscription, RpcError> {
        self.broker.subscribe_to(scope)
    }
}

struct Harness {
    _tmp: tempfile::TempDir,
    paths: Paths,
    broker: Arc<ConfirmBroker>,
    server: tokio::task::JoinHandle<anyhow::Result<()>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn harness(config: RecordingConfig) -> Harness {
    let tmp = tempfile::tempdir().unwrap();
    let paths = paths_in(tmp.path());
    let broker = ConfirmBroker::new(CONFIRM_TIMEOUT);
    let stub = Stub {
        paths: paths.clone(),
        config,
        broker: broker.clone(),
    };
    let p = paths.clone();
    let server =
        tokio::spawn(async move { serve_with(&p, Arc::new(stub), ServeOptions::default()).await });
    while !paths.socket.exists() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Harness {
        _tmp: tmp,
        paths,
        broker,
        server,
    }
}

async fn rpc(paths: &Paths, method: &str, params: Value) -> Result<Value, RpcError> {
    let p = paths.clone();
    let method = method.to_string();
    tokio::task::spawn_blocking(move || Client::connect(&p).unwrap().call(&method, params))
        .await
        .unwrap()
}

fn ts(sec: u32) -> String {
    format!("2026-11-17T10:00:{sec:02}Z")
}

fn frame(sec: u32, n: u32, url: &str) -> IndexLine {
    IndexLine {
        ts: ts(sec),
        file: Some(format!("{n:06}.jpg")),
        url: Some(url.into()),
        width: Some(10),
        height: Some(10),
        kind: FrameKind::Change,
    }
}

fn off(sec: u32, url: &str) -> IndexLine {
    IndexLine {
        ts: ts(sec),
        file: None,
        url: Some(url.into()),
        width: None,
        height: None,
        kind: FrameKind::Off,
    }
}

fn command(seq: u64, sec: u32, name: &str) -> ActionEntry {
    ActionEntry {
        seq,
        ts: ts(sec),
        session_id: "s_abcdefgh".into(),
        target_id: Some(T1.into()),
        command: name.into(),
        ok: true,
        frame_before: Some(format!("{T1}/{:06}.jpg", seq * 2 - 1)),
        frame_after: Some(format!("{T1}/{:06}.jpg", seq * 2)),
        ..ActionEntry::default()
    }
}

/// A finished recording `id` with these actions and, for tab `T1`, these index lines;
/// each frame file of the index is written with a few bytes naming it.
fn plant(paths: &Paths, id: &str, actions: &[ActionEntry], index: &[IndexLine]) -> PathBuf {
    let dir = paths.recordings.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let mut m = Manifest::new(id, "s_abcdefgh", "조사", "PegboardAgent", &ts(0), "c", "a");
    m.ended_at = Some(ts(59));
    m.screen = ScreenStatus::Recorded;
    write_manifest_file(&dir, &m).unwrap();
    let lines: String = actions
        .iter()
        .map(|a| serde_json::to_string(a).unwrap() + "\n")
        .collect();
    std::fs::write(dir.join("actions.jsonl"), lines).unwrap();
    let t = dir.join("screen").join(T1);
    std::fs::create_dir_all(&t).unwrap();
    let lines: String = index
        .iter()
        .map(|l| serde_json::to_string(l).unwrap() + "\n")
        .collect();
    std::fs::write(t.join("index.jsonl"), lines).unwrap();
    for l in index {
        if let Some(f) = &l.file {
            std::fs::write(t.join(f), frame_bytes(id, f)).unwrap();
        }
    }
    dir
}

fn frame_bytes(id: &str, file: &str) -> Vec<u8> {
    format!("jpeg {id} {file}").into_bytes()
}

/// The frame's bytes from the answer of `recording.frame`.
fn served(answer: &Value) -> Vec<u8> {
    let data = answer["data"].as_str().expect("base64 data");
    let bytes = data_encoding::BASE64.decode(data.as_bytes()).unwrap();
    assert_eq!(answer["bytes"], bytes.len() as u64, "{answer}");
    bytes
}

fn refused(answer: Result<Value, RpcError>, code: &str, what: &str) {
    match answer {
        Ok(v) => panic!("{what}: served {v}"),
        Err(e) => assert_eq!(e.code, code, "{what}: {}", e.message),
    }
}

async fn frame_of(paths: &Paths, id: &str, name: &str) -> Result<Value, RpcError> {
    rpc(
        paths,
        "recording.frame",
        json!({ "recordingId": id, "name": name }),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn recording_model_matches_the_ui_channel_model() {
    let h = harness(RecordingConfig::default()).await;
    let index = [
        frame(1, 1, "https://example.test/"),
        frame(1, 2, "https://example.test/"),
        frame(2, 3, "https://example.test/next"),
        frame(2, 4, "https://example.test/next"),
    ];
    plant(
        &h.paths,
        RA,
        &[command(1, 1, "open"), command(2, 2, "click")],
        &index,
    );
    let got = rpc(&h.paths, "recording.model", json!({ "recordingId": RA }))
        .await
        .unwrap();
    // What the built-in page's `recordings.get` answers: the same function's model.
    let ui = pegboard_core::recording::replay::model_json(&h.paths, RA).unwrap();
    assert_eq!(got, ui);
    let built = pegboard_core::recording::replay::model::build(&h.paths, RA).unwrap();
    assert_eq!(got, serde_json::to_value(&built).unwrap());
    assert_eq!(got["manifest"]["recordingId"], RA);
    assert_eq!(got["actions"].as_array().unwrap().len(), 2);
    // Nothing the page does not get (the indexes and navigation stay on the machine).
    assert!(got.get("screens").is_none() && got.get("navigation").is_none());

    // Unknown fields, a missing or bad id: refused, no file named outside the recordings.
    for bad in [
        json!({ "recordingId": RA, "extra": 1 }),
        json!({}),
        json!({ "recordingId": 7 }),
    ] {
        refused(
            rpc(&h.paths, "recording.model", bad.clone()).await,
            codes::INVALID_PARAMS,
            &bad.to_string(),
        );
    }
    for id in [RB, "../r_aaaaaaaa", "r_AAAAAAAA", "", "r_aaaaaaaa/"] {
        refused(
            rpc(&h.paths, "recording.model", json!({ "recordingId": id })).await,
            codes::RECORDING_NOT_FOUND,
            id,
        );
    }
    // A recording directory that is a link: not followed.
    std::os::unix::fs::symlink(h.paths.recordings.join(RA), h.paths.recordings.join(RB)).unwrap();
    refused(
        rpc(&h.paths, "recording.model", json!({ "recordingId": RB })).await,
        codes::RECORDING_NOT_FOUND,
        "a linked recording",
    );

    // Over 16 MiB: that request fails, the next one is answered. (A log line is at most
    // 64 KiB: many lines.)
    let big = "x".repeat(60 * 1024);
    let actions: Vec<ActionEntry> = (1..=300)
        .map(|n| ActionEntry {
            error: Some(big.clone()),
            ..command(n, 3, "get")
        })
        .collect();
    let id = "r_cccccccc";
    plant(&h.paths, id, &actions, &[]);
    assert!(
        serde_json::to_vec(&pegboard_core::recording::replay::model::build(&h.paths, id).unwrap())
            .unwrap()
            .len()
            > MAX_MODEL_BYTES
    );
    refused(
        rpc(&h.paths, "recording.model", json!({ "recordingId": id })).await,
        codes::LIMIT_EXCEEDED,
        "a model over 16 MiB",
    );
    assert!(
        rpc(&h.paths, "recording.model", json!({ "recordingId": RA }))
            .await
            .is_ok()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn recording_frame_refuses_bad_names_links_and_outside_paths() {
    let h = harness(RecordingConfig::default()).await;
    let index = [
        frame(1, 1, "https://example.test/"),
        frame(2, 2, "https://example.test/"),
        frame(3, 3, "https://example.test/"),
        frame(4, 4, "https://example.test/"),
    ];
    let dir = plant(&h.paths, RA, &[command(1, 1, "open")], &index);
    let ok = frame_of(&h.paths, RA, &format!("{T1}/000001.jpg"))
        .await
        .unwrap();
    assert_eq!(served(&ok), frame_bytes(RA, "000001.jpg"));
    assert_eq!(ok["name"], format!("{T1}/000001.jpg"));

    // Files outside the recording, and around it.
    std::fs::write(h.paths.recordings.join("secret.jpg"), b"secret").unwrap();
    std::fs::write(dir.join("manifest.jpg"), b"secret").unwrap();
    std::fs::write(dir.join("screen").join("000001.jpg"), b"secret").unwrap();
    let lower = T1.to_ascii_lowercase();
    for name in [
        "".to_string(),
        "000001.jpg".to_string(),
        T1.to_string(),
        format!("{T1}/"),
        format!("/{T1}/000001.jpg"),
        format!("{T1}/../000001.jpg"),
        format!("{T1}/../../secret.jpg"),
        format!("../{T1}/000001.jpg"),
        format!("{T1}/./000001.jpg"),
        format!("{T1}//000001.jpg"),
        format!("{T1}/000001.jpg/"),
        format!("{T1}/000001.JPG"),
        format!("{T1}/000001.png"),
        format!("{T1}/00001.jpg"),
        format!("{T1}/index.jsonl"),
        format!("{lower}/000001.jpg"),
        format!("{T1}/000001.jpg\0"),
        format!("{T1}\\000001.jpg"),
        "../../secret.jpg".to_string(),
        "/etc/passwd".to_string(),
        format!("{T1}/0000000000001.jpg"),
    ] {
        refused(
            frame_of(&h.paths, RA, &name).await,
            codes::FILE_NOT_FOUND,
            &format!("{name:?}"),
        );
    }
    // Files the index names but no writer would: refused by the name, not only by the index
    // (a hand-edited or planted index never makes a path of its own).
    let t = dir.join("screen").join(T1);
    let mut lines = std::fs::read_to_string(t.join("index.jsonl")).unwrap();
    for f in [
        "notes.txt",
        "000001.jpeg",
        "index.jsonl",
        "000005.jpg.bak",
        "1.jpg",
    ] {
        let named = IndexLine {
            file: Some(f.into()),
            ..frame(5, 0, "https://example.test/")
        };
        lines += &(serde_json::to_string(&named).unwrap() + "\n");
        if f != "index.jsonl" {
            std::fs::write(t.join(f), b"secret").unwrap();
        }
    }
    std::fs::write(t.join("index.jsonl"), lines).unwrap();
    for f in [
        "notes.txt",
        "000001.jpeg",
        "index.jsonl",
        "000005.jpg.bak",
        "1.jpg",
    ] {
        refused(
            frame_of(&h.paths, RA, &format!("{T1}/{f}")).await,
            codes::FILE_NOT_FOUND,
            f,
        );
    }
    // A tab directory not named like a target id, with an index naming its frame (not a
    // lower-case one: the file system may not tell the cases apart).
    let odd_target = "0123456789ABCDEF0123456789ABCDEG";
    let odd = dir.join("screen").join(odd_target);
    std::fs::create_dir_all(&odd).unwrap();
    std::fs::copy(t.join("index.jsonl"), odd.join("index.jsonl")).unwrap();
    std::fs::write(odd.join("000001.jpg"), b"secret").unwrap();
    refused(
        frame_of(&h.paths, RA, &format!("{odd_target}/000001.jpg")).await,
        codes::FILE_NOT_FOUND,
        "a tab directory not named like a target id",
    );
    // A bad recording id: never a path.
    for id in [
        "../r_aaaaaaaa",
        "r_aaaaaaaa/..",
        "",
        RB,
        "r_aaaaaaaa/screen",
    ] {
        refused(
            frame_of(&h.paths, id, &format!("{T1}/000001.jpg")).await,
            codes::FILE_NOT_FOUND,
            id,
        );
    }
    refused(
        rpc(
            &h.paths,
            "recording.frame",
            json!({ "recordingId": RA, "name": format!("{T1}/000001.jpg"), "x": 1 }),
        )
        .await,
        codes::INVALID_PARAMS,
        "an unknown field",
    );

    // Links: a frame file, the tab's directory, the screen directory, the recording.
    std::fs::remove_file(t.join("000002.jpg")).unwrap();
    std::os::unix::fs::symlink(h.paths.recordings.join("secret.jpg"), t.join("000002.jpg"))
        .unwrap();
    refused(
        frame_of(&h.paths, RA, &format!("{T1}/000002.jpg")).await,
        codes::FILE_NOT_FOUND,
        "a linked frame",
    );
    // A tab directory that links to another tab's (listed under the link's name).
    let t2 = dir.join("screen").join(T2);
    std::os::unix::fs::symlink(&t, &t2).unwrap();
    refused(
        frame_of(&h.paths, RA, &format!("{T2}/000001.jpg")).await,
        codes::FILE_NOT_FOUND,
        "a linked tab directory",
    );
    // A recording whose screen directory is a link to another recording's.
    let other = plant(&h.paths, RB, &[command(1, 1, "open")], &index);
    std::fs::remove_dir_all(other.join("screen")).unwrap();
    std::os::unix::fs::symlink(dir.join("screen"), other.join("screen")).unwrap();
    refused(
        frame_of(&h.paths, RB, &format!("{T1}/000001.jpg")).await,
        codes::FILE_NOT_FOUND,
        "a linked screen directory",
    );
    // A FIFO with a frame's name: refused without waiting.
    std::fs::remove_file(t.join("000003.jpg")).unwrap();
    let c = std::ffi::CString::new(t.join("000003.jpg").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    refused(
        tokio::time::timeout(
            Duration::from_secs(5),
            frame_of(&h.paths, RA, &format!("{T1}/000003.jpg")),
        )
        .await
        .expect("no wait on a FIFO"),
        codes::FILE_NOT_FOUND,
        "a FIFO",
    );

    // Over 8 MiB: that request fails; 8 MiB itself is served.
    std::fs::write(
        t.join("000004.jpg"),
        vec![7u8; MAX_FRAME_BYTES as usize + 1],
    )
    .unwrap();
    refused(
        frame_of(&h.paths, RA, &format!("{T1}/000004.jpg")).await,
        codes::FILE_TOO_LARGE,
        "a frame over 8 MiB",
    );
    std::fs::write(t.join("000004.jpg"), vec![7u8; MAX_FRAME_BYTES as usize]).unwrap();
    let whole = frame_of(&h.paths, RA, &format!("{T1}/000004.jpg"))
        .await
        .unwrap();
    assert_eq!(served(&whole).len(), MAX_FRAME_BYTES as usize);
}

#[tokio::test(flavor = "multi_thread")]
async fn screen_off_frames_are_never_served_by_recording_frame() {
    let config = RecordingConfig {
        screen_off_domains: vec!["mail.test".into()],
        ..RecordingConfig::default()
    };
    let h = harness(config).await;
    let index = [
        frame(1, 1, "https://example.test/"),
        // The tab went to a screen-off page: no frame is written until it leaves.
        off(2, "https://bank.test/login"),
        frame(4, 3, "https://example.test/after"),
        // A frame of a host the tab's own `off` marker names (one that slipped past).
        frame(5, 4, "https://bank.test/account"),
        frame(6, 5, "https://www.bank.test/"),
        // A frame of a host that is screen-off now (the machine's rules tightened since).
        frame(7, 6, "https://mail.test/inbox"),
        frame(8, 7, "https://a.mail.test/inbox"),
        frame(9, 8, "https://example.test/last"),
    ];
    let dir = plant(&h.paths, RA, &[command(1, 1, "open")], &index);
    let t = dir.join("screen").join(T1);
    // A frame file during the screen-off time that no index line names.
    std::fs::write(t.join("000002.jpg"), b"the screen-off page").unwrap();
    // An index line that is a marker with a file (and no address of its own).
    let mut lines = std::fs::read_to_string(t.join("index.jsonl")).unwrap();
    let marker_with_file = IndexLine {
        file: Some("000009.jpg".into()),
        url: None,
        ..off(10, "https://other.test/")
    };
    lines += &(serde_json::to_string(&marker_with_file).unwrap() + "\n");
    // A frame line with no address: it cannot be judged against the screen-off rules.
    let without_url = IndexLine {
        url: None,
        ..frame(11, 10, "https://example.test/")
    };
    lines += &(serde_json::to_string(&without_url).unwrap() + "\n");
    std::fs::write(t.join("index.jsonl"), lines).unwrap();
    std::fs::write(t.join("000009.jpg"), b"marker").unwrap();
    std::fs::write(t.join("000010.jpg"), b"no address").unwrap();

    for n in [1, 3, 8] {
        let name = format!("{T1}/{n:06}.jpg");
        let answer = frame_of(&h.paths, RA, &name).await.unwrap();
        assert_eq!(served(&answer), frame_bytes(RA, &format!("{n:06}.jpg")));
    }
    for n in [2, 4, 5, 6, 7, 9, 10] {
        let name = format!("{T1}/{n:06}.jpg");
        refused(
            frame_of(&h.paths, RA, &name).await,
            codes::FILE_NOT_FOUND,
            &name,
        );
    }
    // No index at all: nothing is served.
    std::fs::remove_file(t.join("index.jsonl")).unwrap();
    refused(
        frame_of(&h.paths, RA, &format!("{T1}/000001.jpg")).await,
        codes::FILE_NOT_FOUND,
        "no index",
    );
}

fn ask_state(session: &str) -> ConfirmAsk {
    ConfirmAsk {
        session_id: SessionId(session.into()),
        session_name: "demo".into(),
        profile: "default".into(),
        class: ActionClass::State,
        details: Vec::new(),
        offer_allow_for_session: true,
        place: None,
    }
}

async fn next_line(conn: &mut AsyncBufReader<tokio::net::UnixStream>) -> Value {
    let mut line = String::new();
    let n = tokio::time::timeout(Duration::from_secs(5), conn.read_line(&mut line))
        .await
        .expect("a line within 5 s")
        .unwrap();
    assert!(n > 0, "the connection ended");
    serde_json::from_str(&line).unwrap()
}

async fn subscribed(paths: &Path) -> AsyncBufReader<tokio::net::UnixStream> {
    let stream = tokio::net::UnixStream::connect(paths).await.unwrap();
    let mut conn = AsyncBufReader::new(stream);
    conn.get_mut()
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"confirm.subscribe\"}\n")
        .await
        .unwrap();
    let answer = next_line(&mut conn).await;
    assert_eq!(answer["result"], json!({}), "{answer}");
    conn
}

#[tokio::test(flavor = "multi_thread")]
async fn confirm_respond_accepts_remote_by_and_logs_it() {
    let h = harness(RecordingConfig::default()).await;
    let mut conn = subscribed(&h.paths.socket).await;
    let asking = {
        let b = h.broker.clone();
        tokio::spawn(async move { b.ask(ask_state("s_aaaaaaaa")).await })
    };
    let required = next_line(&mut conn).await;
    let id = required["params"]["confirmId"]
        .as_str()
        .unwrap()
        .to_string();

    // Anything but `remote:<device id>`: refused, and the confirmation still waits. A
    // client cannot pass its answer off as the browser's, the page's or a session grant.
    for by in [
        json!("browser"),
        json!("ui"),
        json!("session"),
        json!("api"),
        json!("remote:"),
        json!("remote:r_abcdefghijk23456"),
        json!("remote:d_ABCDEFGHIJK23456"),
        json!("remote:d_abcdefghijk2345"),
        json!("remote:d_abcdefghijk234567"),
        json!("remote:d_abcdefghijk23450"),
        json!("remote:d_abcdefghijk2345/"),
        json!("remote:d_abcdefghijk2345\n"),
        json!("remote:../d_abcdefghijk23456"),
        json!("Remote:d_abcdefghijk23456"),
        json!("d_abcdefghijk23456"),
        json!(7),
        json!({ "remote": DEVICE }),
    ] {
        refused(
            rpc(
                &h.paths,
                "confirm.respond",
                json!({ "confirmId": id, "answer": "approve", "by": by }),
            )
            .await,
            codes::INVALID_PARAMS,
            &by.to_string(),
        );
    }
    let list = rpc(&h.paths, "confirm.list", json!({})).await.unwrap();
    assert_eq!(list["pending"][0]["confirmId"], id.as_str(), "{list}");

    let answered = rpc(
        &h.paths,
        "confirm.respond",
        json!({ "confirmId": id, "answer": "approve", "by": format!("remote:{DEVICE}") }),
    )
    .await
    .unwrap();
    assert_eq!(answered, json!({}));
    let resolved = next_line(&mut conn).await;
    assert_eq!(
        resolved["params"],
        json!({ "confirmId": id, "outcome": "approved", "by": format!("remote:{DEVICE}") })
    );
    let d = asking.await.unwrap();
    assert_eq!(
        (d.outcome, d.by.clone()),
        (
            ConfirmOutcome::Approved,
            Some(ConfirmBy::Remote(DEVICE.into()))
        )
    );

    // The action log keeps who answered: `confirm.by` is `remote:d_…`, apart from the
    // local answers.
    let manifest = Manifest::new(RA, "s_aaaaaaaa", "n", "default", &ts(0), "c", "a");
    let mut log = ActionLog::open(&h.paths, manifest).unwrap();
    log.append(ActionEntry {
        ts: ts(1),
        session_id: "s_aaaaaaaa".into(),
        command: "cookies".into(),
        ok: true,
        confirm: Some(pegboard_core::daemon::confirm_log(&d)),
        ..ActionEntry::default()
    })
    .unwrap();
    let text = std::fs::read_to_string(log.dir().join("actions.jsonl")).unwrap();
    assert!(
        text.contains(&format!("\"by\":\"remote:{DEVICE}\"")),
        "{text}"
    );
    let (_, entries) = read(&h.paths, RA).unwrap();
    let logged = entries[0].confirm.as_ref().unwrap();
    assert_eq!(logged.by, Some(ConfirmBy::Remote(DEVICE.into())));
    assert_ne!(logged.by, Some(ConfirmBy::Api));

    // Without `by` the socket's client answers itself, as before.
    let asking = {
        let b = h.broker.clone();
        tokio::spawn(async move { b.ask(ask_state("s_aaaaaaaa")).await })
    };
    let required = next_line(&mut conn).await;
    let id = required["params"]["confirmId"]
        .as_str()
        .unwrap()
        .to_string();
    rpc(
        &h.paths,
        "confirm.respond",
        json!({ "confirmId": id, "answer": "deny" }),
    )
    .await
    .unwrap();
    let d = asking.await.unwrap();
    assert_eq!(
        (d.outcome, d.by),
        (ConfirmOutcome::Denied, Some(ConfirmBy::Api))
    );
}
