//! The `pegboard-server` binary: serve, TLS or plain HTTP, admin commands (task 7).

use pegboard_testkit::{Account, TestCa, TestServer};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_pegboard-server");

fn server(data: &std::path::Path) -> Command {
    let mut c = Command::new(BIN);
    c.arg("--data").arg(data);
    c
}

#[test]
fn serve_refuses_no_tls_without_plain_http() {
    let d = tempfile::tempdir().unwrap();
    let out = server(d.path())
        .args([
            "serve",
            "--listen",
            "127.0.0.1:0",
            "--public-url",
            "https://pegboard.example.invalid",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("--plain-http"),
        "{out:?}"
    );
}

#[test]
fn serve_refuses_an_http_public_url() {
    let d = tempfile::tempdir().unwrap();
    let out = server(d.path())
        .args([
            "serve",
            "--listen",
            "127.0.0.1:0",
            "--plain-http",
            "--public-url",
            "http://pegboard.example.invalid",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("https://"),
        "{out:?}"
    );
}

/// Starts `serve`, returns the child and the first stderr lines (until "listening").
fn start(args: &[&str], data: &std::path::Path) -> (std::process::Child, Vec<String>) {
    let mut child = server(data)
        .arg("serve")
        .args(args)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = Vec::new();
    let mut r = BufReader::new(child.stderr.take().unwrap());
    for _ in 0..5 {
        let mut l = String::new();
        if r.read_line(&mut l).unwrap() == 0 {
            break;
        }
        let done = l.contains("listening on");
        lines.push(l);
        if done {
            break;
        }
    }
    std::thread::spawn(move || {
        let mut sink = String::new();
        while r.read_line(&mut sink).unwrap_or(0) > 0 {
            sink.clear();
        }
    });
    (child, lines)
}

fn port_of(lines: &[String]) -> u16 {
    let l = lines
        .iter()
        .find(|l| l.contains("listening on"))
        .expect("listening");
    let addr = l
        .split("listening on ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap();
    addr.rsplit(':').next().unwrap().parse().unwrap()
}

#[test]
fn plain_http_warns_on_start() {
    let d = tempfile::tempdir().unwrap();
    let (mut child, lines) = start(
        &[
            "--listen",
            "127.0.0.1:0",
            "--plain-http",
            "--trust-proxy",
            "--public-url",
            "https://pegboard.example.invalid",
        ],
        d.path(),
    );
    let all = lines.join("");
    assert!(all.contains("WARNING: serving plain HTTP"), "{all}");
    // The health command answers through plain HTTP.
    let port = port_of(&lines);
    let ok = server(d.path())
        .args(["health", "--url", &format!("http://127.0.0.1:{port}")])
        .status()
        .unwrap();
    assert!(ok.success());
    child.kill().unwrap();
    let _ = child.wait();
    let down = server(d.path())
        .args(["health", "--url", &format!("http://127.0.0.1:{port}")])
        .status()
        .unwrap();
    assert!(!down.success());
}

#[tokio::test]
async fn serve_with_tls_files_and_reload_on_sighup() {
    let d = tempfile::tempdir().unwrap();
    let ca = TestCa::new();
    let (cert, key) = (d.path().join("cert.pem"), d.path().join("key.pem"));
    std::fs::write(&cert, &ca.cert_pem).unwrap();
    std::fs::write(&key, &ca.key_pem).unwrap();
    let data = d.path().join("data");
    let (mut child, lines) = start(
        &[
            "--listen",
            "127.0.0.1:0",
            "--tls-cert",
            cert.to_str().unwrap(),
            "--tls-key",
            key.to_str().unwrap(),
            "--public-url",
            "https://127.0.0.1",
        ],
        &data,
    );
    let port = port_of(&lines);
    let cfg = pegboard_remote::net::client_config(Some(ca.ca_pem.as_bytes())).unwrap();
    let origin = pegboard_remote::net::Origin::parse(&format!("https://127.0.0.1:{port}")).unwrap();
    let (st, body) = pegboard_remote::net::request(&cfg, &origin, "GET", "/v1/health", None, None)
        .await
        .unwrap();
    assert_eq!(st, 200, "{}", String::from_utf8_lossy(&body));
    // A new certificate from another CA, then SIGHUP: the server now shows the new one.
    let ca2 = TestCa::new();
    std::fs::write(&cert, &ca2.cert_pem).unwrap();
    std::fs::write(&key, &ca2.key_pem).unwrap();
    unsafe { libc::kill(child.id() as i32, libc::SIGHUP) };
    let cfg2 = pegboard_remote::net::client_config(Some(ca2.ca_pem.as_bytes())).unwrap();
    let mut ok = false;
    for _ in 0..50 {
        if pegboard_remote::net::request(&cfg2, &origin, "GET", "/v1/health", None, None)
            .await
            .is_ok()
        {
            ok = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(ok, "the reloaded certificate is not served");
    assert!(
        pegboard_remote::net::request(&cfg, &origin, "GET", "/v1/health", None, None)
            .await
            .is_err()
    );
    child.kill().unwrap();
    let _ = child.wait();
}

#[test]
fn account_add_prints_the_code_once_and_stores_its_hash() {
    let d = tempfile::tempdir().unwrap();
    let out = server(d.path())
        .args(["account", "add", "me"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let code = String::from_utf8(out.stdout).unwrap().trim().to_owned();
    assert_eq!(code.len(), 26);
    assert!(code
        .bytes()
        .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b)));
    // Not in the store (any table), not in a listing, not in the audit.
    let db = std::fs::read(d.path().join("pegboard.sqlite3")).unwrap();
    assert!(!db.windows(code.len()).any(|w| w == code.as_bytes()));
    for args in [&["account", "list"][..], &["audit"][..]] {
        let out = server(d.path()).args(args).output().unwrap();
        assert!(out.status.success());
        let all = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(all.contains("me"), "{all}");
        assert!(!all.contains(&code), "{all}");
    }
    // The same name twice is refused; a bad name too.
    assert!(!server(d.path())
        .args(["account", "add", "me"])
        .status()
        .unwrap()
        .success());
    assert!(!server(d.path())
        .args(["account", "add", "Bad Name"])
        .status()
        .unwrap()
        .success());
    // A new code replaces the old one (no log yet).
    let out = server(d.path())
        .args(["account", "bootstrap", "me"])
        .output()
        .unwrap();
    let code2 = String::from_utf8(out.stdout).unwrap().trim().to_owned();
    assert_eq!(code2.len(), 26);
    assert_ne!(code, code2);
}

#[tokio::test]
async fn backup_is_a_consistent_sqlite_file() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "me").await;
    // Keep writing while the backup runs (another process).
    let dir = s.dir.path().to_owned();
    let out = s.dir.path().join("backup.sqlite3");
    let child = server(&dir)
        .args(["backup", out.to_str().unwrap()])
        .spawn()
        .unwrap();
    for i in 0..20 {
        a.add(
            &api,
            None,
            pegboard_tunnel::log::Op::Rename {
                id: a.root_id(),
                name: format!("lap{i}"),
            },
        )
        .await;
    }
    let st = child.wait_with_output().unwrap();
    assert!(st.status.success());
    let conn = rusqlite::Connection::open(&out).unwrap();
    let ok: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, "ok");
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM log", [], |r| r.get(0))
        .unwrap();
    assert!(n >= 1);
    // And the copy's logs verify.
    let out_dir = tempfile::tempdir().unwrap();
    std::fs::copy(&out, out_dir.path().join("pegboard.sqlite3")).unwrap();
    assert!(server(out_dir.path())
        .arg("check")
        .status()
        .unwrap()
        .success());
}

#[tokio::test]
async fn check_reports_a_tampered_log() {
    let s = TestServer::start().await;
    let api = s.api();
    let mut a = Account::new(&s, "me").await;
    a.add_member(&api, pegboard_tunnel::Kind::Device, "d2")
        .await;
    assert!(server(s.dir.path())
        .arg("check")
        .status()
        .unwrap()
        .success());
    // Change one byte of an entry in the store.
    {
        let st = s.app.store.lock().unwrap();
        let entry: Vec<u8> = st
            .conn()
            .query_row("SELECT entry FROM log WHERE seq = 1", [], |r| r.get(0))
            .unwrap();
        let mut e = entry.clone();
        let i = e.iter().position(|&b| b == b'd').unwrap();
        e[i] = b'D';
        st.conn()
            .execute("UPDATE log SET entry = ?1 WHERE seq = 1", [e])
            .unwrap();
    }
    let out = server(s.dir.path()).arg("check").output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("me:"));
}

#[tokio::test]
async fn reset_needs_the_confirmation_string() {
    let s = TestServer::start().await;
    let _a = Account::new(&s, "me").await;
    let dir = s.dir.path().to_owned();
    let run = |answer: &str| {
        let mut c = server(&dir)
            .args(["account", "reset", "me"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        c.stdin
            .take()
            .unwrap()
            .write_all(answer.as_bytes())
            .unwrap();
        c.wait_with_output().unwrap()
    };
    let out = run("yes\n");
    assert!(!out.status.success());
    let log_rows = |dir: &std::path::Path| -> i64 {
        let c = rusqlite::Connection::open(dir.join("pegboard.sqlite3")).unwrap();
        c.query_row("SELECT COUNT(*) FROM log", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(log_rows(&dir), 1);
    let out = run("me\n");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(log_rows(&dir), 0);
    // Now it can have a new first device.
    let out = server(&dir)
        .args(["account", "bootstrap", "me"])
        .output()
        .unwrap();
    assert!(out.status.success());
}
