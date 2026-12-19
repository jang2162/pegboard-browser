//! `pegboard relay stdio` (phase 4 design, "SSH 보조 전송"): the relay's allow-list and caps between
//! ssh's standard input and output and this machine's daemon. One request line, one answer line;
//! 4 MiB a line; it ends with its input. No account needed.

use super::audit::Audit;
use super::caps::Caps;
use super::filter::{self, DaemonLink, Peer};
use pegboard_protocol::{codes, OriginVia, Request, Response, RpcError};
use pegboard_tunnel::log::Level;
use std::io::{BufRead, Write};

/// Who an ssh client is: the same OS user, so `use` and `manage`; named by `SSH_CLIENT`'s
/// address.
pub fn ssh_peer(ssh_client: Option<&str>) -> Peer {
    let addr = ssh_client
        .and_then(|s| s.split_whitespace().next())
        .filter(|a| a.parse::<std::net::IpAddr>().is_ok())
        .unwrap_or("ssh");
    Peer {
        via: OriginVia::Ssh,
        device: "ssh".into(),
        name: addr.to_owned(),
        levels: vec![Level::Use, Level::Manage],
    }
}

fn answer(id: u64, e: RpcError) -> Response {
    Response {
        jsonrpc: "2.0".into(),
        id,
        result: None,
        error: Some(e),
    }
}

/// Serves requests until the input ends; the exit code (0 at the end of input, 1 on a line
/// that is too long or a write that fails).
pub fn serve(
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    link: &dyn DaemonLink,
    caps: &Caps,
    audit: &Audit,
    peer: &Peer,
) -> i32 {
    loop {
        let mut line = Vec::new();
        let mut limited = std::io::Read::take(&mut *input, crate::ssh::MAX_LINE as u64 + 1);
        let n = match limited.read_until(b'\n', &mut line) {
            Ok(n) => n,
            Err(_) => return 1,
        };
        if n == 0 {
            return 0;
        }
        if line.last() != Some(&b'\n') {
            let resp = answer(
                0,
                RpcError {
                    code: codes::INVALID_PARAMS.into(),
                    message: "request line too long (4 MiB)".into(),
                    data: None,
                },
            );
            let _ = writeln!(output, "{}", serde_json::to_string(&resp).expect("json"));
            return 1;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let resp = match serde_json::from_slice::<Request>(&line) {
            Ok(req) => filter::handle(link, peer, caps, audit, &req),
            Err(_) => answer(
                0,
                RpcError {
                    code: codes::INVALID_PARAMS.into(),
                    message: "not a request".into(),
                    data: None,
                },
            ),
        };
        if writeln!(output, "{}", serde_json::to_string(&resp).expect("json"))
            .and_then(|_| output.flush())
            .is_err()
        {
            return 1;
        }
    }
}
