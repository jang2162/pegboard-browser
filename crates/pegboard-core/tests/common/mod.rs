#![allow(dead_code)]
use std::path::PathBuf;

use pegboard_core::browser::{find_chrome, test_fork_binary, Browser, BrowserConfig};
use pegboard_core::cdp::{page_targets, CdpConn};
use pegboard_core::paths::{paths_in, Paths};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub struct Env {
    pub paths: Paths,
    pub cfg: BrowserConfig,
    _tmp: TempDir,
}

/// Fresh temporary pegboard home plus the browser to launch: stock Chrome with the
/// repository's bridge extension, or the Pegboard fork when the test variable
/// `PEGBOARD_TEST_BROWSER=fork:<Pegboard.app>` says so (with `PEGBOARD_TEST_HOOKS`).
pub fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = match test_fork_binary() {
        Some(binary) => BrowserConfig::ForkLaunched { binary },
        None => {
            let extension_dir =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extension/bridge");
            BrowserConfig::Stock {
                chrome: find_chrome().unwrap(),
                extension_dir: extension_dir.canonicalize().unwrap(),
            }
        }
    };
    Env {
        paths: paths_in(tmp.path()),
        cfg,
        _tmp: tmp,
    }
}

impl Env {
    /// The browser executable (invoked again to open a window in the running browser).
    pub fn browser_executable(&self) -> PathBuf {
        match &self.cfg {
            BrowserConfig::Stock { chrome, .. } => chrome.clone(),
            BrowserConfig::ForkLaunched { binary } => {
                pegboard_core::browser::fork_executable(binary)
            }
        }
    }
}

pub struct Fixture {
    pub origin: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head><body>{body}</body></html>"
    )
}

/// Returns (extra headers, body) for a path, mirroring spikes/lib/fixture.mjs.
fn route(path: &str) -> Option<(&'static str, String)> {
    Some(match path {
        "/counter" => ("", page("counter", r#"<h1>counter</h1><button id="btn">Add</button> <span id="clicks">0</span>
<script>
window.__ticks = 0; window.__frames = 0;
document.getElementById('btn').addEventListener('click', () => {
  const el = document.getElementById('clicks'); el.textContent = String(Number(el.textContent) + 1);
});
setInterval(() => { window.__ticks++; document.body.style.background = 'hsl(' + (window.__ticks * 7 % 360) + ',70%,85%)'; }, 100);
(function loop() { window.__frames++; requestAnimationFrame(loop); })();
</script>"#)),
        "/cookie/get" => ("", page("cookie-get", r#"<pre id="out"></pre><script>
document.getElementById('out').textContent = JSON.stringify({ cookie: document.cookie, ls: localStorage.getItem('spike') });
</script>"#)),
        "/cookie/set" => (
            "set-cookie: spike=1; Max-Age=86400; Path=/\r\n",
            page("cookie-set", "<p>set</p><script>localStorage.setItem('spike', '1');</script>"),
        ),
        "/opener" => ("", page("opener", r#"<button id="open" onclick="window.open('/counter')">Open</button>"#)),
        "/form" => ("", page("form", r#"<label>Name <input id="name"></label> <label>Password <input id="pw" type="password"></label>"#)),
        "/form-shadow" => ("", page("form-shadow", r#"<div id="host"></div><script>
const root = document.getElementById('host').attachShadow({ mode: 'open' });
root.innerHTML = '<input id="spw" type="password"> <input id="stext">';
</script>"#)),
        "/form-iframe" => ("", page("form-iframe", r#"<p>outer</p><iframe id="fr" src="/form"></iframe>"#)),
        "/form-submit" => ("", page("form-submit", r#"<form action="/counter" method="get"><input id="name" name="n"> <input id="pw" name="p" type="password"> <button type="submit">Go</button></form><script>
// Submits as soon as the password is long enough, like a form that submits on Enter.
const pw = document.getElementById('pw');
pw.addEventListener('input', () => { if (pw.value.length >= 8) pw.form.submit(); });
</script>"#)),
        "/form-otp" => ("", page("form-otp", r#"<input id="otp" autocomplete="one-time-code" oninput="this.blur()">"#)),
        "/form-blur" => ("", page("form-blur", r#"<input id="pw" type="password" oninput="this.blur()">"#)),
        "/frame" => ("", page("frame", r#"<p>outer</p><iframe id="fr" src="/form"></iframe>"#)),
        // A file input that reads what it was given: `window.__got` is `name:size:text` of
        // each file, joined by '|'.
        "/upload" => ("", page("upload", r#"<input id="f" type="file" multiple><script>
document.getElementById('f').addEventListener('change', async (e) => {
  const parts = [];
  for (const f of e.target.files) parts.push(f.name + ':' + f.size + ':' + await f.text());
  window.__got = parts.join('|');
});
</script>"#)),
        // A form that posts its file to `/echo`, which answers with what it received.
        "/upload-form" => ("", page("upload-form", r#"<form id="fm" method="post" action="/echo" enctype="multipart/form-data"><input id="f" type="file" name="file"></form>"#)),
        "/writer" => ("", page("writer", "<p>writer</p><script>setInterval(() => localStorage.setItem('busy', String(Date.now())), 100);</script>")),
        _ => return None,
    })
}

/// `/dl/<name>` is served as an attachment named `<name>`, `/zip/<name>` as a plain zip.
/// `/linkto/<rest>` is a page whose `#go` links to `/<rest>`. `/hop/<ms>` goes to
/// `localhost`'s `/counter` `<ms>` after it loads. `/xsite/<rest>` frames
/// `/inner/<rest>` from `localhost` (another site than the page's 127.0.0.1, so a separate
/// frame target), whose `#go` links to `/<rest>`.
fn download_route(path: &str) -> Option<(String, String)> {
    let html = |body: String| Some(("content-type: text/html\r\n".to_string(), body));
    if let Some(rest) = path.strip_prefix("/linkto/") {
        return html(page(
            "link",
            &format!(r#"<a id="go" href="/{rest}">go</a>"#),
        ));
    }
    if let Some(rest) = path.strip_prefix("/inner/") {
        return html(page(
            "inner",
            &format!(r#"<a id="go" href="/{rest}">go</a>"#),
        ));
    }
    // `/hop/<ms>`: goes to `/counter` on `localhost` (another origin) `<ms>` after load.
    if let Some(ms) = path.strip_prefix("/hop/") {
        let ms: u64 = ms.parse().unwrap_or(1000);
        return html(page(
            "hop",
            &format!(
                r#"<p>hop</p><script>
setTimeout(() => {{ location.href = 'http://localhost:' + location.port + '/counter'; }}, {ms});
</script>"#
            ),
        ));
    }
    // `/xorigin/<port>`: frames `/form` of `127.0.0.1:<port>` (another fixture): another
    // origin of the same site, so the frame stays in the page's process (agent-browser's
    // `frame` finds it); `window.__frLoaded` once it has loaded.
    // `/xorigin/<port>/<rest>` frames `/<rest>` instead.
    if let Some(rest) = path.strip_prefix("/xorigin/") {
        let (port, framed) = rest.split_once('/').unwrap_or((rest, "form"));
        let port: u16 = port.parse().unwrap_or(0);
        return html(page(
            "xorigin",
            &format!(
                r#"<iframe id="fr" onload="window.__frLoaded = true" src="http://127.0.0.1:{port}/{framed}"></iframe>"#
            ),
        ));
    }
    if let Some(rest) = path.strip_prefix("/xsite/") {
        return html(page(
            "xsite",
            &format!(
                r#"<iframe id="fr"></iframe><script>
document.getElementById('fr').src = 'http://localhost:' + location.port + '/inner/{rest}';
</script>"#
            ),
        ));
    }
    if let Some(name) = path.strip_prefix("/dl/") {
        return Some((
            format!(
                "content-type: application/octet-stream\r\ncontent-disposition: attachment; filename=\"{name}\"\r\n"
            ),
            "pegboard download test".into(),
        ));
    }
    if path.starts_with("/zip/") {
        return Some((
            "content-type: application/zip\r\n".into(),
            "pegboard download test".into(),
        ));
    }
    None
}

/// A file name no other run uses, and a read-only look at the real `~/Downloads`, where a
/// browser started by a test saves a download that nothing redirects (the browser cannot be
/// given another `HOME`). Only entries of `~/Downloads` whose name contains the token are
/// ever removed, on drop, so a failing test cleans up what it caused.
pub struct DownloadProbe {
    pub token: String,
    downloads: PathBuf,
}

impl DownloadProbe {
    pub fn new() -> DownloadProbe {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let home = std::env::var_os("HOME").expect("HOME");
        DownloadProbe {
            token: format!("pegdl-{}-{nanos:x}", std::process::id()),
            downloads: PathBuf::from(home).join("Downloads"),
        }
    }

    /// Entries of the real `~/Downloads` carrying the token.
    pub fn in_real_downloads(&self) -> Vec<PathBuf> {
        std::fs::read_dir(&self.downloads)
            .map(|d| {
                d.flatten()
                    .filter(|e| e.file_name().to_string_lossy().contains(&self.token))
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Drop for DownloadProbe {
    fn drop(&mut self) {
        for path in self.in_real_downloads() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A name the guard resolves to a public address while the shared browser reaches the
/// fixture server under it (both are set up by `Shared::start`): pages "from a public
/// address" that the guard serves again with its CSP.
pub const PUBLIC_NAME: &str = "public.test";

/// Size of the `/big` page and of what `/bomb` decodes to: over the guard's 16 MiB limit.
pub const OVERSIZED: usize = 20 << 20;

/// The largest message the shared browser's link takes (`PEGBOARD_TEST_LINK_MAX_MESSAGE`).
pub const LINK_MAX_MESSAGE: usize = 64 << 20;

fn crc32(crc: u32, bytes: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xedb8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// A gzip body of about 130 KB that decodes to `OVERSIZED` bytes of HTML: one deflate block
/// with fixed Huffman codes, a short literal prefix, then copies of length 258 at distance 1.
fn gzip_bomb() -> &'static [u8] {
    static BOMB: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BOMB.get_or_init(|| {
        struct Bits {
            out: Vec<u8>,
            acc: u32,
            n: u32,
        }
        impl Bits {
            fn lsb(&mut self, value: u32, count: u32) {
                for i in 0..count {
                    self.acc |= ((value >> i) & 1) << self.n;
                    self.n += 1;
                    if self.n == 8 {
                        self.out.push(self.acc as u8);
                        self.acc = 0;
                        self.n = 0;
                    }
                }
            }
            /// A Huffman code, most significant bit first.
            fn code(&mut self, code: u32, len: u32) {
                for i in (0..len).rev() {
                    self.lsb((code >> i) & 1, 1);
                }
            }
        }
        let prefix = b"<!doctype html><title>bomb</title><p>a";
        let copies = (OVERSIZED - prefix.len()) / 258 + 1;
        let mut bits = Bits {
            out: Vec::new(),
            acc: 0,
            n: 0,
        };
        bits.lsb(1, 1); // last block
        bits.lsb(1, 2); // fixed Huffman
        for &b in prefix {
            // literals 0..=143: 8-bit codes from 0x30
            bits.code(0x30 + u32::from(b), 8);
        }
        for _ in 0..copies {
            bits.code(0b1100_0101, 8); // length code 285 (258), no extra bits
            bits.code(0, 5); // distance code 0 (1)
        }
        bits.code(0, 7); // end of block
        if bits.n > 0 {
            bits.out.push(bits.acc as u8);
        }
        let total = prefix.len() + copies * 258;
        let mut crc = crc32(0, prefix);
        let chunk = vec![b'a'; 258];
        for _ in 0..copies {
            crc = crc32(crc, &chunk);
        }
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend_from_slice(&bits.out);
        gz.extend_from_slice(&crc.to_le_bytes());
        gz.extend_from_slice(&(total as u32).to_le_bytes());
        gz
    })
}

/// A 1x1 GIF (`/pixel.gif`).
pub const PIXEL_GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";

/// `/big`: an HTML page of `OVERSIZED` bytes with its length declared. `/bomb`: the same
/// size once decoded, sent gzip-compressed with the compressed length declared.
fn oversized_route(path: &str) -> Option<Vec<u8>> {
    let (headers, body): (&str, Vec<u8>) = match path {
        "/big" => {
            let mut body = b"<!doctype html><title>big</title><p>".to_vec();
            body.resize(OVERSIZED, b'a');
            ("", body)
        }
        "/bomb" => ("content-encoding: gzip\r\n", gzip_bomb().to_vec()),
        "/pixel.gif" => ("", PIXEL_GIF.to_vec()),
        "/plain.txt" => ("", b"plain text".to_vec()),
        _ => return None,
    };
    let ctype = match path {
        "/pixel.gif" => "image/gif",
        "/plain.txt" => "text/plain",
        _ => "text/html",
    };
    let mut out = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: {ctype}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(&body);
    Some(out)
}

/// What became of each `/slow/` stream, by name: `done` (all sent) or `cut` (the client
/// closed the connection first).
static STREAMS: std::sync::Mutex<Option<std::collections::HashMap<String, &'static str>>> =
    std::sync::Mutex::new(None);

pub fn stream_outcome(name: &str) -> Option<&'static str> {
    STREAMS
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get(name).copied())
}

/// `/slow/<bytes>/<len|nolen>/<name>`: an attachment named `<name>` of `<bytes>` bytes sent
/// 128 KiB every 100 ms (about 1.3 MB/s), with or without `Content-Length`.
async fn serve_slow(sock: &mut tokio::net::TcpStream, rest: &str) {
    let mut parts = rest.splitn(3, '/');
    let (Some(bytes), Some(len), Some(name)) = (parts.next(), parts.next(), parts.next()) else {
        return;
    };
    let Ok(total) = bytes.parse::<usize>() else {
        return;
    };
    let length = if len == "len" {
        format!("content-length: {total}\r\n")
    } else {
        String::new()
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/octet-stream\r\ncontent-disposition: attachment; filename=\"{name}\"\r\n{length}connection: close\r\n\r\n"
    );
    let mut outcome = "done";
    if sock.write_all(head.as_bytes()).await.is_err() {
        outcome = "cut";
    }
    let chunk = vec![b'x'; 128 << 10];
    let mut sent = 0;
    while outcome == "done" && sent < total {
        let n = chunk.len().min(total - sent);
        if sock.write_all(&chunk[..n]).await.is_err() {
            outcome = "cut";
            break;
        }
        sent += n;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    if outcome == "done" {
        let _ = sock.shutdown().await;
    }
    STREAMS
        .lock()
        .unwrap()
        .get_or_insert_with(Default::default)
        .insert(name.to_string(), outcome);
}

async fn serve(mut sock: tokio::net::TcpStream) {
    let mut buf = vec![0u8; 8192];
    let Ok(n) = sock.read(&mut buf).await else {
        return;
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let path = req
        .lines()
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|p| p.split('?').next())
        .unwrap_or("/");
    if let Some(rest) = path.strip_prefix("/slow/") {
        let rest = rest.to_string();
        serve_slow(&mut sock, &rest).await;
        return;
    }
    // `POST /echo`: answers with the request's body as text (a form's multipart body).
    if req.starts_with("POST /echo") {
        let mut got = buf[..n].to_vec();
        let header_end = |b: &[u8]| b.windows(4).position(|w| w == b"\r\n\r\n");
        while header_end(&got).is_none() {
            match sock.read(&mut buf).await {
                Ok(0) | Err(_) => return,
                Ok(m) => got.extend_from_slice(&buf[..m]),
            }
        }
        let end = header_end(&got).unwrap() + 4;
        let length = String::from_utf8_lossy(&got[..end])
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
            })
            .unwrap_or(0);
        while got.len() < end + length {
            match sock.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(m) => got.extend_from_slice(&buf[..m]),
            }
        }
        let body = &got[end..];
        let head = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        let _ = sock.write_all(head.as_bytes()).await;
        let _ = sock.write_all(body).await;
        let _ = sock.shutdown().await;
        return;
    }
    if let Some(bytes) = oversized_route(path) {
        let _ = sock.write_all(&bytes).await;
        let _ = sock.shutdown().await;
        return;
    }
    let resp = match (download_route(path), route(path)) {
        (Some((headers, body)), _) => format!(
            "HTTP/1.1 200 OK\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        ),
        (None, Some((headers, body))) => format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        ),
        (None, None) => "HTTP/1.1 404 Not Found\r\ncontent-length: 9\r\nconnection: close\r\n\r\nnot found".to_string(),
    };
    let _ = sock.write_all(resp.as_bytes()).await;
    let _ = sock.shutdown().await;
}

pub async fn fixture() -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let task = tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            tokio::spawn(serve(sock));
        }
    });
    Fixture { origin, task }
}

/// Environment, fixture server and a launched browser. The browser is killed when dropped.
pub async fn launched() -> (Env, Fixture, Browser) {
    let e = env();
    let f = fixture().await;
    let b = Browser::launch(&e.paths, &e.cfg).await.unwrap();
    (e, f, b)
}

/// Brings some page target of `context` to the front.
pub async fn activate_any_target_in(conn: &CdpConn, context: &str) {
    let t = page_targets(conn)
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.browser_context_id.as_deref() == Some(context))
        .expect("no page target in that context");
    conn.send(
        "Target.activateTarget",
        serde_json::json!({ "targetId": t.target_id }),
        None,
    )
    .await
    .unwrap();
}

/// Premise control for "the human window was the last active one": activates the human tab
/// (`Target.activateTarget`, `Page.bringToFront`), sends a context-less `Target.createTarget`
/// straight to the browser (it lands in the profile of the last active window), waits for that
/// tab to close again and returns the context it landed in. Equal to the human context when the
/// premise holds.
pub async fn establish_human_active(
    conn: &CdpConn,
    human_context: &str,
    human_target: &str,
) -> String {
    activate_any_target_in(conn, human_context).await;
    if let Ok(session) = conn.attach(human_target).await {
        let _ = conn
            .send("Page.bringToFront", serde_json::json!({}), Some(&session))
            .await;
        let _ = conn
            .send(
                "Target.detachFromTarget",
                serde_json::json!({ "sessionId": session }),
                None,
            )
            .await;
    }
    let r = conn
        .send(
            "Target.createTarget",
            serde_json::json!({ "url": "about:blank" }),
            None,
        )
        .await
        .unwrap();
    let id = r["targetId"].as_str().unwrap().to_string();
    let context = context_of(conn, &id).await;
    let _ = conn
        .send(
            "Target.closeTarget",
            serde_json::json!({ "targetId": id }),
            None,
        )
        .await;
    for _ in 0..50 {
        if page_targets(conn)
            .await
            .unwrap()
            .iter()
            .all(|t| t.target_id != id)
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    context
}

/// Makes the human window the browser's last active one if it can: runs the control and, when
/// it fails, re-invokes Chrome with this home's user-data-dir (a person starting Chrome again:
/// the running browser opens a new human window and the new process exits), then runs the
/// control again. Returns whether the premise now holds.
pub async fn establish_human_premise(
    env: &Env,
    conn: &CdpConn,
    human_context: &str,
    human_target: &str,
) -> bool {
    if establish_human_active(conn, human_context, human_target).await == human_context {
        return true;
    }
    let before: Vec<String> = page_targets(conn)
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.target_id)
        .collect();
    let status = tokio::process::Command::new(env.browser_executable())
        .arg(format!(
            "--user-data-dir={}",
            env.paths.chrome_udd.display()
        ))
        .arg("--profile-directory=Default")
        .arg("--no-first-run")
        .arg("--new-window")
        .arg("about:blank")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .unwrap();
    assert!(status.success(), "re-invoking Chrome failed: {status}");
    let mut window = None;
    for _ in 0..50 {
        window = page_targets(conn)
            .await
            .unwrap()
            .into_iter()
            .find(|t| {
                !before.contains(&t.target_id)
                    && t.browser_context_id.as_deref() == Some(human_context)
            })
            .map(|t| t.target_id);
        if window.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let window = window.expect("re-invoking Chrome did not open a human window");
    establish_human_active(conn, human_context, &window).await == human_context
}

/// The browserContextId of the human profile (`Default`, the profile stock mode launches
/// with): the one context of the open pages that is not an agent profile's. Panics when there
/// is none or more than one (the tests run one human profile), so an agent window landing in
/// the human profile is caught here too.
///
/// Panics too when called while an agent profile's window is opening
/// (`Browser::open_profile_window` not returned yet): its context is not an agent's until
/// then, so two non-agent contexts are seen. Call it before opening one, or after.
pub async fn human_context(browser: &Browser) -> String {
    let mut contexts: Vec<String> = page_targets(&browser.conn)
        .await
        .unwrap()
        .into_iter()
        .filter_map(|t| t.browser_context_id)
        .filter(|c| !c.is_empty() && !browser.agents.is_agent(c))
        .collect();
    contexts.sort();
    contexts.dedup();
    assert_eq!(
        contexts.len(),
        1,
        "expected the pages of exactly one human profile: {contexts:?}"
    );
    contexts.remove(0)
}

/// The browserContextId of a page target.
pub async fn context_of(conn: &CdpConn, target_id: &str) -> String {
    page_targets(conn)
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.target_id == target_id)
        .and_then(|t| t.browser_context_id)
        .expect("target not found")
}

/// A browser with a human `/cookie/set` tab, an agent window, a bridge group and a proxy
/// session registered for that group. The browser is killed when this is dropped (also on
/// test failure); `shutdown` closes it gracefully.
/// Fields drop in declaration order: the proxy and the browser go before the temp dir.
pub struct SessionFixture {
    pub proxy: pegboard_core::proxy::server::ProxyServer,
    pub bridge: std::sync::Arc<dyn pegboard_core::bridge::TabBridge>,
    pub browser: Browser,
    pub fixture: Fixture,
    pub env: Env,
    pub session: pegboard_protocol::SessionId,
    pub endpoint: pegboard_core::proxy::server::Endpoint,
    pub agent_context: String,
    pub group: pegboard_core::bridge::GroupId,
    pub human_target: String,
    pub first_target: String,
}

impl SessionFixture {
    pub async fn shutdown(self) {
        let SessionFixture { proxy, browser, .. } = self;
        drop(proxy);
        browser.shutdown().await.unwrap();
    }
}

pub async fn session_fixture() -> SessionFixture {
    use pegboard_core::bridge::TabBridge;
    use pegboard_core::proxy::server::{LinkUpstream, ProxyServer};
    use std::sync::Arc;

    let (env, fixture, browser) = launched().await;
    let human_context = human_context(&browser).await;
    let human_target = page_targets(&browser.conn)
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.browser_context_id.as_deref() == Some(human_context.as_str()))
        .expect("no human page")
        .target_id;
    let human_session = browser.conn.attach(&human_target).await.unwrap();
    browser
        .conn
        .navigate(&human_session, &format!("{}/cookie/set", fixture.origin))
        .await
        .unwrap();
    let agent_context = browser.open_profile_window("PegboardAgent").await.unwrap();
    let bridge: Arc<dyn TabBridge> = browser.tab_bridge(&agent_context).await.unwrap();
    let (group, first_target) = bridge.create_group("proxy", "blue").await.unwrap();
    let upstream = Arc::new(LinkUpstream {
        link: browser.link.clone(),
    });
    let proxy = ProxyServer::start(upstream).await.unwrap();
    let session = pegboard_protocol::SessionId::generate();
    let endpoint = proxy.register(
        &session,
        &agent_context,
        group.clone(),
        bridge.clone(),
        vec![first_target.clone()],
    );
    SessionFixture {
        env,
        fixture,
        browser,
        bridge,
        proxy,
        session,
        endpoint,
        agent_context,
        group,
        human_target,
        first_target,
    }
}

/// A CDP client of a session endpoint, sending its token.
pub async fn client(endpoint: &pegboard_core::proxy::server::Endpoint) -> CdpConn {
    let auth = format!("Bearer {}", endpoint.token);
    CdpConn::connect_with_headers(&endpoint.url, &[("Authorization", &auth)])
        .await
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// One browser per test binary.
//
// The browser, the fixture server, the proxy, the session manager and the runner live on a
// multi-thread runtime that is a static and so outlives every test. `#[tokio::test]` gives each
// test its own runtime, which would take the tasks these types spawn (proxy connections, focus
// emulation, the event watcher) down with the first test that ends; so shared-browser tests are
// plain `#[test]` functions whose whole body runs through `run` on that runtime.
// Statics are never dropped: an `atexit` hook closes the browser and removes the temp home when
// the test binary ends (also after a failing test), and a detached watcher process does the
// same if the binary is killed before the hook can run.
// ---------------------------------------------------------------------------------------------

use pegboard_core::profiles::Profiles;
use pegboard_core::proxy::server::{Endpoint, LinkUpstream, ProxyServer};
use pegboard_core::recording::recorder::{Recorder, RecorderOptions};
use pegboard_core::recording::replay::ReplayServer;
use pegboard_core::runner::Runner;
use pegboard_core::session::SessionManager;
use pegboard_protocol::{
    CommandExecResult, SessionCreateParams, SessionId, SessionInfo, SessionPolicy,
};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static SHARED: OnceLock<Shared> = OnceLock::new();

fn rt() -> &'static tokio::runtime::Runtime {
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    })
}

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
static PENDING_CLEANUP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Runs a test body on the shared runtime, starting the shared browser first if needed.
/// Panics of the body surface in the calling test thread.
/// Shared tests never overlap (also without `--test-threads=1`), and a test starts only after
/// the cleanup that a failed test spawned (`spawn_shared`) has finished, so a count taken at
/// the start of a test is not changed by the previous test's cleanup.
pub fn run<F: std::future::Future>(f: F) -> F::Output {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    shared();
    rt().block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        while PENDING_CLEANUP.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            assert!(
                tokio::time::Instant::now() < deadline,
                "cleanup of a previous test did not finish"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        f.await
    })
}

/// Spawns cleanup on the shared runtime that must outlive a failing test; the next `run`
/// waits for it.
pub fn spawn_shared<F>(f: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    PENDING_CLEANUP.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    rt().spawn(async move {
        f.await;
        PENDING_CLEANUP.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    });
}

pub struct Shared {
    pub env: Env,
    pub fixture: Fixture,
    /// The same pages on a port Chrome counts as a public address
    /// (`PEGBOARD_TEST_IP_SPACE_OVERRIDES`): serve `PUBLIC_NAME` pages from it.
    pub public_fixture: Fixture,
    pub browser: Arc<Browser>,
    pub proxy: Arc<ProxyServer>,
    pub manager: SessionManager,
    pub runner: Arc<Runner>,
    /// The manager's recorder: it records a session's screen only once a test calls
    /// `begin_session`.
    pub recorder: Arc<Recorder>,
    /// Serves replay pages of recordings under `env.paths` (`grant` gives a link).
    pub replay: Arc<ReplayServer>,
    agent: tokio::sync::OnceCell<(String, Arc<dyn pegboard_core::bridge::TabBridge>)>,
}

/// The binary's browser, started on first use. Call it from inside `run` or a plain test.
pub fn shared() -> &'static Shared {
    SHARED.get_or_init(|| {
        let s = rt().block_on(Shared::start());
        guard_leftovers(&s.env);
        // SAFETY: registers a plain `extern "C"` function without arguments.
        unsafe {
            libc::atexit(shutdown_at_exit);
        }
        s
    })
}

impl Shared {
    async fn start() -> Shared {
        // Read by the browser launched below and by the session manager's guard (same
        // process): `PUBLIC_NAME` is a public address to the guard and the fixture server to
        // the browser; test hooks are on.
        std::env::set_var(
            "PEGBOARD_TEST_HOST_RULES",
            format!("MAP {PUBLIC_NAME} 93.184.216.34"),
        );
        std::env::set_var(
            "PEGBOARD_TEST_BROWSER_HOST_RULES",
            format!("MAP {PUBLIC_NAME} 127.0.0.1"),
        );
        std::env::set_var("PEGBOARD_TEST_HOOKS", "1");
        // 4 MiB a download, 6 MiB a session (and a profile's running downloads), so the
        // limits can be reached by the slow fixture streams.
        std::env::set_var("PEGBOARD_TEST_DOWNLOAD_LIMITS", "4194304,6291456");
        // The link takes messages up to 64 MiB (instead of 256 MiB, which Chrome never goes
        // over), so a page can make one too large for it.
        std::env::set_var(
            "PEGBOARD_TEST_LINK_MAX_MESSAGE",
            LINK_MAX_MESSAGE.to_string(),
        );
        let env = env();
        let public_fixture = fixture().await;
        let fixture = self::fixture().await;
        let public_port = public_fixture
            .origin
            .rsplit(':')
            .next()
            .unwrap()
            .to_string();
        std::env::set_var(
            "PEGBOARD_TEST_IP_SPACE_OVERRIDES",
            format!("127.0.0.1:{public_port}=public"),
        );
        let browser = Arc::new(Browser::launch(&env.paths, &env.cfg).await.unwrap());
        let upstream = Arc::new(LinkUpstream {
            link: browser.link.clone(),
        });
        let proxy = Arc::new(ProxyServer::start(upstream).await.unwrap());
        let profiles = Profiles::load(&env.paths).unwrap();
        let recorder = Recorder::start(RecorderOptions {
            link: browser.link.clone(),
            agents: browser.agents.clone(),
            config: Default::default(),
        });
        // The replay server of this home; its port is one of pegboard's own, as in the daemon.
        let replay = ReplayServer::start(env.paths.clone()).await.unwrap();
        let manager = SessionManager::new(
            browser.clone(),
            proxy.clone(),
            profiles,
            env.paths.clone(),
            recorder.clone(),
            vec![replay.port()],
        );
        let runner = Arc::new(Runner::new(env.paths.clone()).unwrap());
        let scope = proxy.clone();
        runner.set_session_targets(move |id| scope.targets(id));
        Shared {
            env,
            fixture,
            public_fixture,
            browser,
            proxy,
            manager,
            runner,
            recorder,
            replay,
            agent: tokio::sync::OnceCell::new(),
        }
    }

    /// The `PegboardAgent` profile's context and a bridge to its extension, opened on first
    /// use and kept for the binary's life (for suites that talk to the bridge and the proxy
    /// directly instead of through the session manager).
    pub async fn agent(&self) -> (String, Arc<dyn pegboard_core::bridge::TabBridge>) {
        self.agent
            .get_or_init(|| async {
                let ctx = self
                    .browser
                    .open_profile_window("PegboardAgent")
                    .await
                    .unwrap();
                let bridge = self.browser.tab_bridge(&ctx).await.unwrap();
                (ctx, bridge)
            })
            .await
            .clone()
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.fixture.origin)
    }

    /// A new session of the test's own (own tab group, own tabs) on `path`, in the default
    /// agent profile. The test closes it with `close_session`.
    pub async fn session(&self, path: &str) -> (SessionInfo, Endpoint) {
        self.session_with_policy(path, SessionPolicy::default())
            .await
    }

    /// `session`, created with `policy`.
    pub async fn session_with_policy(
        &self,
        path: &str,
        policy: SessionPolicy,
    ) -> (SessionInfo, Endpoint) {
        let info = self
            .manager
            .create(SessionCreateParams {
                name: None,
                url: Some(self.url(path)),
                profile: None,
                policy,
                origin: None,
            })
            .await
            .unwrap();
        let ep = self.manager.endpoint(&info.id).unwrap();
        (info, ep)
    }

    /// Closes a session and its tabs; returns the ids of the targets that belonged to it.
    pub async fn close_session(&self, id: &pegboard_protocol::SessionId) -> Vec<String> {
        let mut targets = self.manager.info(id).map(|i| i.targets).unwrap_or_default();
        if let Ok(info) = self
            .manager
            .close(pegboard_protocol::SessionCloseParams {
                session_id: id.clone(),
                keep_tabs: false,
            })
            .await
        {
            targets.extend(info.targets);
        }
        targets.sort();
        targets.dedup();
        targets
    }
}

extern "C" fn shutdown_at_exit() {
    if let Some(s) = SHARED.get() {
        // The agent-browser daemons of this home's sessions first: a session a test opened
        // without a `Harness` (or one whose test failed) still has its daemon, and nothing
        // else stops it once the home is gone.
        s.runner.cleanup_leftovers();
        rt().block_on(s.browser.close());
        remove_leftovers(&s.env);
    }
}

/// Ends the browser of `udd` (SIGTERM, a short wait, then SIGKILL) by its user data
/// directory, never by anything broader.
fn kill_browser_of(udd: &std::path::Path) {
    let pattern = format!("--user-data-dir={}", udd.display());
    let running = || {
        std::process::Command::new("pgrep")
            .args(["-f", "--", &pattern])
            .output()
            .map(|o| !o.stdout.is_empty())
            .unwrap_or(false)
    };
    let _ = std::process::Command::new("pkill")
        .args(["-f", "--", &pattern])
        .status();
    for _ in 0..30 {
        if !running() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::process::Command::new("pkill")
        .args(["-KILL", "-f", "--", &pattern])
        .status();
}

fn remove_leftovers(env: &Env) {
    kill_browser_of(&env.paths.chrome_udd);
    let _ = std::fs::remove_dir_all(&env.paths.home);
}

/// A detached process that, once this test binary is gone (even killed), stops the
/// agent-browser daemons of the home's sessions (by their pid files, only when the pid is an
/// agent-browser), kills the browser by its user data directory and removes the temp home, as
/// the exit hook would have.
fn guard_leftovers(env: &Env) {
    let _ = std::process::Command::new("sh")
        .arg("-c")
        .arg(
            r#"while kill -0 "$1" 2>/dev/null; do sleep 1; done
for d in "$2"/sessions/s_*; do
  [ -d "$d" ] || continue
  pid=$(cat "$4/peg-${d##*/}.pid" 2>/dev/null) || continue
  case "$(ps -p "$pid" -o comm= 2>/dev/null)" in
    */agent-browser) kill -KILL "$pid" 2>/dev/null ;;
  esac
done
pat="--user-data-dir=$3"
pkill -f -- "$pat"
i=0; while pgrep -f -- "$pat" >/dev/null && [ "$i" -lt 30 ]; do sleep 0.1; i=$((i+1)); done
pkill -KILL -f -- "$pat"
rm -rf -- "$2""#,
        )
        .arg("pegboard-test-guard")
        .arg(std::process::id().to_string())
        .arg(&env.paths.home)
        .arg(&env.paths.chrome_udd)
        .arg(&env.paths.ab_socket_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

// ---- per-test view of the shared state, for suites that drive agent-browser ----

/// A test's view of the binary's shared browser, proxy, session manager and runner: it owns the
/// sessions and agent-browser daemons the test starts. Dropping it (also on test failure) kills
/// those daemons and closes those sessions; `finish` does so and checks that nothing is left.
pub struct Harness {
    pub sh: &'static Shared,
    pub daemons: Daemons,
    pub sessions: Mutex<Vec<SessionId>>,
}

impl std::ops::Deref for Harness {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        self.sh
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let ids = std::mem::take(&mut *self.sessions.lock().unwrap());
        if ids.is_empty() {
            return;
        }
        let sh = self.sh;
        spawn_shared(async move {
            for id in ids {
                sh.close_session(&id).await;
            }
        });
    }
}

/// Sessions attached in a test, with their daemon's pid; kills those daemons when dropped.
pub struct Daemons {
    runner: Arc<Runner>,
    list: Mutex<Vec<(SessionId, i32)>>,
}

impl Daemons {
    pub fn add(&self, id: &SessionId) {
        if let Some(pid) = self.runner.daemon_pid(id) {
            self.list.lock().unwrap().push((id.clone(), pid));
        }
    }

    pub fn get(&self) -> Vec<(SessionId, i32)> {
        self.list.lock().unwrap().clone()
    }
}

impl Drop for Daemons {
    fn drop(&mut self) {
        for (id, _) in self.list.lock().unwrap().iter() {
            self.runner.kill_daemon(id);
        }
    }
}

impl Harness {
    /// Call inside `common::run`.
    pub fn start() -> Harness {
        let sh = shared();
        Harness {
            sh,
            daemons: Daemons {
                runner: sh.runner.clone(),
                list: Mutex::new(Vec::new()),
            },
            sessions: Mutex::new(Vec::new()),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.fixture.origin)
    }

    /// A session on `path`, without agent-browser.
    pub async fn create(&self, path: &str) -> (SessionInfo, Endpoint) {
        let (info, ep) = self.sh.session(path).await;
        self.sessions.lock().unwrap().push(info.id.clone());
        (info, ep)
    }

    /// A session on `path` with agent-browser attached.
    pub async fn session(&self, path: &str) -> (SessionInfo, Endpoint) {
        let (info, ep) = self.create(path).await;
        self.attach(&info.id, &ep).await;
        (info, ep)
    }

    pub async fn attach(&self, id: &SessionId, ep: &Endpoint) {
        let attached = self.runner.attach(id, ep).await;
        self.daemons.add(id);
        attached.unwrap();
    }

    pub async fn exec(
        &self,
        info: &SessionInfo,
        ep: &Endpoint,
        argv: &[&str],
    ) -> CommandExecResult {
        self.runner
            .exec(&info.id, ep, &s(argv), 30_000)
            .await
            .unwrap_or_else(|e| panic!("{argv:?}: {e:?}"))
    }

    /// Evaluates on a fresh session of the test's own (browser-level) connection.
    pub async fn eval(&self, target: &str, expr: &str) -> Value {
        let conn = &self.browser.conn;
        let s = conn.attach(target).await.unwrap();
        let v = conn.evaluate(&s, expr).await.unwrap();
        let _ = conn
            .send("Target.detachFromTarget", json!({ "sessionId": s }), None)
            .await;
        v
    }

    /// Detaches every daemon, closes the test's sessions and checks that no daemon of this
    /// test and no tab of this test's sessions is left.
    pub async fn finish(self) {
        let daemons = self.daemons.get();
        for (id, _) in &daemons {
            self.runner.detach(id).await.unwrap();
        }
        let ids = std::mem::take(&mut *self.sessions.lock().unwrap());
        let mut targets = Vec::new();
        for id in &ids {
            targets.extend(self.sh.close_session(id).await);
        }
        let conn = &self.browser.conn;
        let gone = eventually(5, || async {
            daemons.iter().all(|(_, pid)| !alive(*pid))
                && pegboard_core::cdp::page_targets(conn)
                    .await
                    .unwrap()
                    .iter()
                    .all(|t| !targets.contains(&t.target_id))
        })
        .await;
        assert!(
            gone,
            "left behind: daemons {daemons:?}, tabs {targets:?} of the test's sessions"
        );
    }
}

pub fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

pub fn ok(r: &CommandExecResult) -> bool {
    r.exit_code == 0 && r.output["success"] == json!(true)
}

pub fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks for existence.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Polls `check` every 100 ms for up to `secs` seconds.
pub async fn eventually<F, Fut>(secs: u64, mut check: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        if check().await {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

// ---- page scopes: leave the shared browser with the tabs it had ----

/// The page targets that existed when a test began; `finish` closes every other page target
/// (the test's own tabs, popups and human tabs), so the next test starts from the same state.
pub struct PageScope {
    before: std::collections::HashSet<String>,
}

impl PageScope {
    pub async fn begin(conn: &CdpConn) -> PageScope {
        PageScope {
            before: page_targets(conn)
                .await
                .unwrap()
                .into_iter()
                .map(|t| t.target_id)
                .collect(),
        }
    }

    pub async fn finish(self, conn: &CdpConn) {
        for _ in 0..50 {
            let stray: Vec<String> = page_targets(conn)
                .await
                .unwrap()
                .into_iter()
                .map(|t| t.target_id)
                .filter(|id| !self.before.contains(id))
                .collect();
            if stray.is_empty() {
                return;
            }
            for id in stray {
                let _ = conn
                    .send("Target.closeTarget", json!({ "targetId": id }), None)
                    .await;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("tabs of the test are still open after 5 s");
    }
}

/// The agent profile's context and bridge of the shared browser, with a page scope.
pub struct AgentScope {
    pub sh: &'static Shared,
    pub agent: String,
    pub bridge: Arc<dyn pegboard_core::bridge::TabBridge>,
    scope: PageScope,
}

impl AgentScope {
    pub async fn start() -> AgentScope {
        let sh = shared();
        let (agent, bridge) = sh.agent().await;
        let scope = PageScope::begin(&sh.browser.conn).await;
        AgentScope {
            sh,
            agent,
            bridge,
            scope,
        }
    }

    pub async fn finish(self) {
        self.scope.finish(&self.sh.browser.conn).await;
    }
}

/// Like `SessionFixture`, but on the shared browser: a human page, an agent window, a new
/// bridge group and a proxy of its own (so connection counts and refusals are the test's)
/// with one session registered. No cookie is planted in the human profile. `shutdown` closes
/// every tab the test made and sends the human tab back to `about:blank`.
pub struct SharedSessionFixture {
    pub proxy: pegboard_core::proxy::server::ProxyServer,
    pub bridge: Arc<dyn pegboard_core::bridge::TabBridge>,
    pub browser: Arc<Browser>,
    pub fixture: &'static Fixture,
    pub env: &'static Env,
    pub session: pegboard_protocol::SessionId,
    pub endpoint: pegboard_core::proxy::server::Endpoint,
    pub agent_context: String,
    pub group: pegboard_core::bridge::GroupId,
    pub human_target: String,
    pub first_target: String,
    scope: PageScope,
}

impl SharedSessionFixture {
    pub async fn shutdown(self) {
        let SharedSessionFixture {
            proxy,
            browser,
            human_target,
            scope,
            ..
        } = self;
        drop(proxy);
        scope.finish(&browser.conn).await;
        if let Ok(session) = browser.conn.attach(&human_target).await {
            let _ = browser.conn.navigate(&session, "about:blank").await;
        }
    }
}

pub async fn shared_session_fixture() -> SharedSessionFixture {
    let sh = shared();
    let (agent_context, bridge) = sh.agent().await;
    let browser = sh.browser.clone();
    let scope = PageScope::begin(&browser.conn).await;
    let human_context = human_context(&browser).await;
    let human_target = page_targets(&browser.conn)
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.browser_context_id.as_deref() == Some(human_context.as_str()))
        .expect("no human page")
        .target_id;
    // An http page in the human profile (a cookie-free one), as a person would have open.
    let human_session = browser.conn.attach(&human_target).await.unwrap();
    browser
        .conn
        .navigate(&human_session, &format!("{}/form", sh.fixture.origin))
        .await
        .unwrap();
    let (group, first_target) = bridge.create_group("proxy", "blue").await.unwrap();
    let upstream = Arc::new(LinkUpstream {
        link: browser.link.clone(),
    });
    let proxy = ProxyServer::start(upstream).await.unwrap();
    let session = pegboard_protocol::SessionId::generate();
    let endpoint = proxy.register(
        &session,
        &agent_context,
        group.clone(),
        bridge.clone(),
        vec![first_target.clone()],
    );
    SharedSessionFixture {
        proxy,
        bridge,
        browser,
        fixture: &sh.fixture,
        env: &sh.env,
        session,
        endpoint,
        agent_context,
        group,
        human_target,
        first_target,
        scope,
    }
}

/// An environment variable set (or removed) until this is dropped, also when the test fails,
/// then put back as it was. A browser launched meanwhile inherits it.
pub struct EnvVar {
    name: &'static str,
    before: Option<std::ffi::OsString>,
}

impl EnvVar {
    pub fn set(name: &'static str, value: &str) -> EnvVar {
        let before = std::env::var_os(name);
        std::env::set_var(name, value);
        EnvVar { name, before }
    }
}

impl Drop for EnvVar {
    fn drop(&mut self) {
        match &self.before {
            Some(v) => std::env::set_var(self.name, v),
            None => std::env::remove_var(self.name),
        }
    }
}

/// The browser's confirmation dialog log (`PEGBOARD_TEST_DIALOG_LOG`, the browser's test
/// hook): one JSON object a line.
pub struct DialogLog {
    pub path: PathBuf,
    _dir: TempDir,
}

/// The characters the dialog itself adds around and inside what it shows (isolates around a
/// name, a mark after each `/` of a path); the text it shows without them.
pub fn without_marks(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(*c, '\u{200E}' | '\u{2066}' | '\u{2068}' | '\u{2069}'))
        .collect()
}

impl DialogLog {
    pub fn new() -> DialogLog {
        let dir = tempfile::tempdir().unwrap();
        DialogLog {
            path: dir.path().join("dialogs.jsonl"),
            _dir: dir,
        }
    }

    pub fn entries(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// The confirmation dialogs' entries (`confirm_shown`, `confirm`), without the other
    /// windows' lines the log also has (`window`, the daemon notice's).
    pub fn dialogs(&self) -> Vec<serde_json::Value> {
        self.entries()
            .into_iter()
            .filter(|e| e["kind"] == "confirm" || e["kind"] == "confirm_shown")
            .collect()
    }

    /// The entries of `kind` (`confirm_shown`, `confirm`) for `confirm_id`.
    pub fn of(&self, kind: &str, confirm_id: &str) -> Vec<serde_json::Value> {
        self.entries()
            .into_iter()
            .filter(|e| e["kind"] == kind && e["confirmId"] == confirm_id)
            .collect()
    }

    /// The one entry of `kind` for `confirm_id`, once it is there (within `secs`).
    pub async fn wait(&self, kind: &str, confirm_id: &str, secs: u64) -> serde_json::Value {
        for _ in 0..secs * 10 {
            let mut found = self.of(kind, confirm_id);
            assert!(found.len() <= 1, "{kind} {confirm_id} twice: {found:?}");
            if let Some(e) = found.pop() {
                return e;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!(
            "no {kind} entry for {confirm_id} in {secs} s: {:?}",
            self.entries()
        );
    }

    /// The lines a dialog showed, without the marks it adds itself.
    pub fn lines(entry: &serde_json::Value) -> Vec<String> {
        entry["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| without_marks(l.as_str().unwrap()))
            .collect()
    }
}
