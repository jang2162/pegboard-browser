//! The SSH path without a server (phase 4 design, "SSH 보조 전송", K20):
//! `ssh -T -o BatchMode=yes [-p port] -- [user@]host <pegboard> relay stdio`, core API lines over
//! its standard input and output. ssh does the authentication and the encryption; the remote
//! `pegboard relay stdio` applies the relay's allow-list and caps all the same.

use crate::client::CoreLink;
use pegboard_protocol::{codes, Request, Response, RpcError};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// The remote `pegboard` when nothing else is said: the app's, by its absolute path (a
/// non-interactive ssh may not have /usr/local/bin on its PATH).
pub const DEFAULT_REMOTE_BIN: &str = "/Applications/Pegboard.app/Contents/Helpers/pegboard";
/// Another remote `pegboard` (an absolute path of plain characters).
pub const REMOTE_BIN_ENV: &str = "PEGBOARD_SSH_REMOTE_BIN";
/// A request line's largest size (the core API's).
pub const MAX_LINE: usize = 4 << 20;
/// An answer line's largest size: `files.get` returns up to 5 MiB in base64 (about 6.7 MiB),
/// so answers get the end-to-end channel's 16 MiB.
pub const MAX_ANSWER: usize = 16 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshTarget {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

fn plain_word(s: &str, extra: &[u8]) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b) || extra.contains(&b))
}

impl SshTarget {
    /// `ssh://[user@]host[:port]`: user and host of plain characters only (nothing a shell
    /// or ssh would read as more than a name).
    pub fn parse(url: &str) -> Result<SshTarget, String> {
        let bad =
            || format!("{url:?} is not ssh://[user@]host[:port] (letters, digits, '.', '-', '_')");
        let rest = url.strip_prefix("ssh://").ok_or_else(bad)?;
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        let (user, hostport) = match rest.split_once('@') {
            Some((u, h)) => (Some(u), h),
            None => (None, rest),
        };
        let (host, port) = if let Some(r) = hostport.strip_prefix('[') {
            let (h, p) = r.split_once(']').ok_or_else(bad)?;
            if !plain_word(h, b":") || !h.contains(':') {
                return Err(bad());
            }
            (h.to_owned(), p.strip_prefix(':'))
        } else {
            match hostport.split_once(':') {
                Some((h, p)) => (h.to_owned(), Some(p)),
                None => (hostport.to_owned(), None),
            }
        };
        if !host.contains(':') && !plain_word(&host, b"") {
            return Err(bad());
        }
        if let Some(u) = user {
            if !plain_word(u, b"") {
                return Err(bad());
            }
        }
        let port = match port {
            None => None,
            Some(p) => Some(p.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(bad)?),
        };
        Ok(SshTarget {
            user: user.map(str::to_owned),
            host,
            port,
        })
    }

    /// The URL in its one form.
    pub fn url(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let user = self
            .user
            .as_ref()
            .map(|u| format!("{u}@"))
            .unwrap_or_default();
        let port = self.port.map(|p| format!(":{p}")).unwrap_or_default();
        format!("ssh://{user}{host}{port}")
    }

    /// The handle suffix: `ssh-` and the first 8 hex digits of the URL's SHA-256.
    pub fn alias(&self) -> String {
        let h = pegboard_tunnel::sha256(self.url().as_bytes());
        format!("ssh-{}", data_encoding::HEXLOWER.encode(&h[..4]))
    }

    /// The `ssh` arguments: no prompts, no shell words.
    pub fn command_line(&self, remote_bin: &str) -> Vec<String> {
        let mut v = vec!["-T".to_owned(), "-o".to_owned(), "BatchMode=yes".to_owned()];
        if let Some(p) = self.port {
            v.push("-p".into());
            v.push(p.to_string());
        }
        v.push("--".into());
        v.push(match &self.user {
            Some(u) => format!("{u}@{}", self.host),
            None => self.host.clone(),
        });
        v.push(remote_bin.to_owned());
        v.push("relay".into());
        v.push("stdio".into());
        v
    }
}

/// The remote `pegboard`: the environment's, if it is an absolute path of plain characters.
pub fn remote_bin() -> Result<String, String> {
    match std::env::var(REMOTE_BIN_ENV) {
        Err(_) => Ok(DEFAULT_REMOTE_BIN.to_owned()),
        Ok(p)
            if p.starts_with('/')
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)) =>
        {
            Ok(p)
        }
        Ok(_) => Err(format!(
            "{REMOTE_BIN_ENV} must be an absolute path of letters, digits, '/', '.', '-' and '_'"
        )),
    }
}

// ---- the aliases a handle names (`@ssh-xxxxxxxx` → URL) ----

fn aliases_path(home: &Path) -> std::path::PathBuf {
    home.join("ssh-aliases.json")
}

pub fn remember(home: &Path, t: &SshTarget) -> Result<(), String> {
    let mut m = aliases(home);
    m.insert(t.alias(), t.url());
    crate::state::write_private(
        &aliases_path(home),
        &serde_json::to_vec_pretty(&m).expect("json"),
    )
    .map_err(|e| e.to_string())
}

pub fn aliases(home: &Path) -> BTreeMap<String, String> {
    std::fs::read(aliases_path(home))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// The target of a handle's `ssh-…` suffix.
pub fn lookup(home: &Path, alias: &str) -> Result<SshTarget, String> {
    let url = aliases(home)
        .get(alias)
        .cloned()
        .ok_or_else(|| format!("{alias} is not a known ssh browser here; use --browser ssh://…"))?;
    SshTarget::parse(&url)
}

/// The core API over one `ssh` process.
pub struct SshCore {
    target: SshTarget,
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

fn rpc(code: &str, m: impl Into<String>) -> RpcError {
    RpcError {
        code: code.into(),
        message: m.into(),
        data: None,
    }
}

impl SshCore {
    pub fn connect(target: &SshTarget) -> Result<SshCore, RpcError> {
        let bin = remote_bin().map_err(|m| rpc(codes::INVALID_PARAMS, m))?;
        let child = Command::new("ssh")
            .args(target.command_line(&bin))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| rpc(codes::RELAY_OFFLINE, format!("cannot run ssh: {e}")))?;
        Ok(SshCore::over(target, child))
    }

    /// Over a child that speaks the core API on its stdin and stdout.
    fn over(target: &SshTarget, mut child: Child) -> SshCore {
        let stdin = child.stdin.take().expect("piped");
        let stdout = BufReader::new(child.stdout.take().expect("piped"));
        SshCore {
            target: target.clone(),
            child,
            stdin,
            stdout,
            next_id: 1,
        }
    }
}

impl Drop for SshCore {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl CoreLink for SshCore {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let id = self.next_id;
        self.next_id += 1;
        let req = Request {
            jsonrpc: "2.0".into(),
            id,
            method: method.into(),
            params,
        };
        let mut line =
            serde_json::to_vec(&req).map_err(|e| rpc(codes::INVALID_PARAMS, e.to_string()))?;
        line.push(b'\n');
        let gone = || {
            rpc(
                codes::RELAY_DISCONNECTED,
                "the ssh connection ended before its answer: the command may still have run",
            )
        };
        self.stdin
            .write_all(&line)
            .and_then(|_| self.stdin.flush())
            .map_err(|_| gone())?;
        let mut answer = Vec::new();
        let mut limited = std::io::Read::take(&mut self.stdout, MAX_ANSWER as u64 + 1);
        let n = limited.read_until(b'\n', &mut answer).map_err(|_| gone())?;
        if n == 0 || answer.last() != Some(&b'\n') {
            return Err(gone());
        }
        let resp: Response = serde_json::from_slice(&answer).map_err(|_| gone())?;
        if resp.id != id {
            return Err(gone());
        }
        match (resp.result, resp.error) {
            (_, Some(e)) => Err(e),
            (Some(v), None) => Ok(v),
            (None, None) => Ok(Value::Null),
        }
    }

    fn suffix(&self) -> Option<String> {
        Some(self.target.alias())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_url_parsing_and_alias() {
        let t = SshTarget::parse("ssh://me@office.example.invalid:2222").unwrap();
        assert_eq!(t.user.as_deref(), Some("me"));
        assert_eq!(t.host, "office.example.invalid");
        assert_eq!(t.port, Some(2222));
        assert_eq!(t.url(), "ssh://me@office.example.invalid:2222");
        let a = t.alias();
        assert!(a.starts_with("ssh-") && a.len() == 12);
        assert_eq!(
            a,
            SshTarget::parse("ssh://me@office.example.invalid:2222/")
                .unwrap()
                .alias()
        );
        assert_ne!(
            a,
            SshTarget::parse("ssh://office.example.invalid:2222")
                .unwrap()
                .alias()
        );
        assert_eq!(
            SshTarget::parse("ssh://[::1]").unwrap().url(),
            "ssh://[::1]"
        );
        // Kept for handles.
        let d = tempfile::tempdir().unwrap();
        remember(d.path(), &t).unwrap();
        assert_eq!(lookup(d.path(), &a).unwrap(), t);
        assert!(lookup(d.path(), "ssh-00000000").is_err());
        assert!(crate::keystore::is_private_file(
            &d.path().join("ssh-aliases.json")
        ));
    }

    #[test]
    fn ssh_command_line_has_batchmode_and_no_shell_words() {
        let t = SshTarget::parse("ssh://me@office.example.invalid:2222").unwrap();
        assert_eq!(
            t.command_line(DEFAULT_REMOTE_BIN),
            [
                "-T",
                "-o",
                "BatchMode=yes",
                "-p",
                "2222",
                "--",
                "me@office.example.invalid",
                DEFAULT_REMOTE_BIN,
                "relay",
                "stdio"
            ]
        );
        for bad in [
            "ssh://me@host;rm",
            "ssh://me@host$(x)",
            "ssh://me @host",
            "ssh://-oProxyCommand=x",
            "ssh://me@-oProxyCommand=x",
            "ssh://-me@host",
            "ssh://me@host:0",
            "ssh://me@host:22x",
            "ssh://me@ho`st",
            "ssh://me@host/path",
            "ssh://",
            "http://host",
            "ssh://me@host|x",
        ] {
            assert!(SshTarget::parse(bad).is_err(), "{bad}");
        }
    }

    /// A `files.get` answer (5 MiB in base64, over the 4 MiB request limit) comes through.
    #[test]
    fn answers_over_the_request_limit_come_through() {
        let script = r#"read l; printf '{"jsonrpc":"2.0","id":1,"result":"'; head -c 7000000 /dev/zero | tr '\0' a; printf '"}\n'"#;
        let child = Command::new("sh")
            .args(["-c", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let t = SshTarget::parse("ssh://host.example.invalid").unwrap();
        let mut core = SshCore::over(&t, child);
        let v = core.call("files.get", serde_json::json!({})).unwrap();
        assert_eq!(v.as_str().unwrap().len(), 7_000_000);
    }
}
