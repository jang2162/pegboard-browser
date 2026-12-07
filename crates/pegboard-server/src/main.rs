//! `pegboard-server`: serve the API, and administer accounts from the server's shell.

use clap::{Parser, Subcommand};
use pegboard_server::{admin, store::Store, tls::Tls, App, Config};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

#[derive(Parser)]
#[command(
    name = "pegboard-server",
    version,
    about = "The self-hosted Pegboard server"
)]
struct Cli {
    /// The data directory (the SQLite store).
    #[arg(
        long,
        global = true,
        env = "PEGBOARD_SERVER_DATA",
        default_value = "/data"
    )]
    data: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Serve the API.
    Serve {
        /// Address to listen on.
        #[arg(long, default_value = "0.0.0.0:8443")]
        listen: String,
        /// The address members use, https://host[:port]: what signatures bind.
        #[arg(long, env = "PEGBOARD_PUBLIC_URL")]
        public_url: String,
        /// TLS certificate chain (PEM). Reloaded on SIGHUP.
        #[arg(long, requires = "tls_key")]
        tls_cert: Option<PathBuf>,
        /// TLS private key (PEM).
        #[arg(long, requires = "tls_cert")]
        tls_key: Option<PathBuf>,
        /// Serve plain HTTP, for a TLS proxy in front (Caddy). Must be said.
        #[arg(long, conflicts_with_all = ["tls_cert", "tls_key"])]
        plain_http: bool,
        /// Believe X-Forwarded-For (only behind a proxy you run).
        #[arg(long)]
        trust_proxy: bool,
    },
    /// Accounts.
    Account {
        #[command(subcommand)]
        cmd: AccountCmd,
    },
    /// Print the audit trail.
    Audit {
        #[arg(long)]
        account: Option<String>,
        /// RFC 3339 time, e.g. 2026-12-01T00:00:00Z.
        #[arg(long)]
        since: Option<String>,
    },
    /// Copy the store to FILE (SQLite online backup; safe while serving).
    Backup { file: PathBuf },
    /// Verify every account's log from its root.
    Check,
    /// Ask a running server whether it is up (for a container health check).
    Health {
        /// The server's plain-HTTP address inside its network, e.g. http://127.0.0.1:8443.
        #[arg(long, default_value = "http://127.0.0.1:8443")]
        url: String,
    },
}

#[derive(Subcommand)]
enum AccountCmd {
    /// Add an account and print its bootstrap code (once).
    Add { name: String },
    /// List the accounts.
    List,
    /// Remove an account and everything of it.
    Remove { name: String },
    /// A new bootstrap code for an account that has no log yet.
    Bootstrap { name: String },
    /// Forget an account's log and members (asks to type the account name).
    Reset { name: String },
}

fn eprint_line(m: &str) {
    let ts = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    eprintln!("{ts} pegboard-server: {m}");
}

fn admin_app(data: &std::path::Path) -> Result<Arc<App>, String> {
    let store = Store::open(data)
        .map_err(|e| format!("cannot open the store in {}: {e}", data.display()))?;
    Ok(App::new(
        Config {
            public_url: String::new(),
            trust_proxy: false,
            timings: Default::default(),
        },
        store,
        Box::new(eprint_line),
    ))
}

/// The public URL must be https (http only for a loopback address, in tests), with no path;
/// it is written in one form (lower case, no :443) because signatures bind it.
fn check_public_url(u: &str) -> Result<String, String> {
    let bad = || format!("--public-url must be https://host[:port] (got {u:?})");
    let (scheme, rest) = u.split_once("://").ok_or_else(bad)?;
    let rest = rest.strip_suffix('/').unwrap_or(rest).to_ascii_lowercase();
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
        return Err(bad());
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || rest.starts_with('[') => {
            if h.contains(':') && !h.starts_with('[') {
                (rest.as_str(), None)
            } else {
                (h, Some(p.parse::<u16>().map_err(|_| bad())?))
            }
        }
        _ => (rest.as_str(), None),
    };
    if host.is_empty() || port == Some(0) {
        return Err(bad());
    }
    match scheme {
        "https" => Ok(match port {
            None | Some(443) => format!("https://{host}"),
            Some(p) => format!("https://{host}:{p}"),
        }),
        "http" if ["127.0.0.1", "localhost", "[::1]"].contains(&host) => {
            Ok(format!("http://{rest}"))
        }
        _ => Err(bad()),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("pegboard-server: {e}");
            ExitCode::from(1)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.cmd {
        Cmd::Serve {
            listen,
            public_url,
            tls_cert,
            tls_key,
            plain_http,
            trust_proxy,
        } => {
            let public_url = check_public_url(&public_url)?;
            let tls = match (tls_cert, tls_key, plain_http) {
                (Some(c), Some(k), false) => Some(Arc::new(Tls::from_files(&c, &k)?)),
                (None, None, true) => None,
                _ => {
                    return Err(
                        "give --tls-cert and --tls-key, or say --plain-http to serve behind a TLS proxy"
                            .into(),
                    )
                }
            };
            let store = Store::open(&cli.data)
                .map_err(|e| format!("cannot open the store in {}: {e}", cli.data.display()))?;
            let app = App::new(
                Config {
                    public_url: public_url.clone(),
                    trust_proxy,
                    timings: Default::default(),
                },
                store,
                Box::new(eprint_line),
            );
            let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::bind(&listen)
                    .await
                    .map_err(|e| format!("cannot listen on {listen}: {e}"))?;
                let addr = listener.local_addr().map_err(|e| e.to_string())?;
                if tls.is_none() {
                    app.log("WARNING: serving plain HTTP (--plain-http): put a TLS proxy in front, and do not expose this port");
                }
                app.log(&format!(
                    "listening on {addr} ({}) for {public_url}{}",
                    if tls.is_some() { "TLS" } else { "plain HTTP" },
                    if trust_proxy { ", trusting X-Forwarded-For" } else { "" }
                ));
                if let Some(t) = tls.clone() {
                    let app = app.clone();
                    tokio::spawn(async move {
                        let Ok(mut hup) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup()) else {
                            return;
                        };
                        while hup.recv().await.is_some() {
                            match t.reload() {
                                Ok(()) => app.log("SIGHUP: reloaded the certificate"),
                                Err(e) => app.log(&format!("SIGHUP: kept the old certificate: {e}")),
                            }
                        }
                    });
                }
                let serve = pegboard_server::serve(app.clone(), listener, tls);
                tokio::select! {
                    _ = serve => {}
                    _ = tokio::signal::ctrl_c() => app.log("stopping"),
                    _ = async {
                        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                            Ok(mut t) => { t.recv().await; }
                            Err(_) => std::future::pending::<()>().await,
                        }
                    } => app.log("stopping"),
                }
                Ok::<(), String>(())
            })?;
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Account { cmd } => {
            let app = admin_app(&cli.data)?;
            match cmd {
                AccountCmd::Add { name } => {
                    let code = admin::account_add(&app, &name)?;
                    eprintln!("Account {name} added. Its bootstrap code (24 hours, once; it is not shown again):");
                    println!("{code}");
                    eprintln!("On the first device: pegboard login --server <public URL> --bootstrap <code>");
                }
                AccountCmd::Bootstrap { name } => {
                    let code = admin::account_bootstrap(&app, &name)?;
                    eprintln!("A new bootstrap code for {name} (24 hours, once):");
                    println!("{code}");
                }
                AccountCmd::List => {
                    let s = app.store.lock().unwrap();
                    println!("{:<24} {:<20} {:>7}  STATE", "NAME", "ACCOUNT", "MEMBERS");
                    for a in s.accounts().map_err(|e| e.to_string())? {
                        let members: i64 = s
                            .conn()
                            .query_row(
                                "SELECT COUNT(*) FROM members WHERE account = ?1 AND removed_seq IS NULL",
                                [a.id],
                                |r| r.get(0),
                            )
                            .map_err(|e| e.to_string())?;
                        let state = match (&a.account_id, a.bootstrap_pending) {
                            (Some(_), _) => "active",
                            (None, true) => "waiting for its first device",
                            (None, false) => "no log, no code",
                        };
                        println!(
                            "{:<24} {:<20} {:>7}  {state}",
                            a.name,
                            a.account_id.as_ref().map(|i| i.as_str()).unwrap_or("-"),
                            members
                        );
                    }
                }
                AccountCmd::Remove { name } => {
                    admin::account_remove(&app, &name)?;
                    eprintln!("Removed {name}. Restart the server so that it forgets the account.");
                }
                AccountCmd::Reset { name } => {
                    eprintln!(
                        "This forgets {name}'s log and every member: each device and relay must join again.\nType the account name to go on:"
                    );
                    let mut line = String::new();
                    std::io::stdin()
                        .read_line(&mut line)
                        .map_err(|e| e.to_string())?;
                    if line.trim() != name {
                        return Err("not confirmed; nothing changed".into());
                    }
                    admin::account_reset(&app, &name)?;
                    eprintln!("Reset {name}. Restart the server, then `account bootstrap {name}` for a new first device.");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Audit { account, since } => {
            let app = admin_app(&cli.data)?;
            let since = match since {
                Some(s) => {
                    time::OffsetDateTime::parse(&s, &time::format_description::well_known::Rfc3339)
                        .map_err(|_| "--since takes an RFC 3339 time".to_owned())?
                        .unix_timestamp()
                }
                None => 0,
            };
            let s = app.store.lock().unwrap();
            let acct = match account {
                Some(n) => Some(
                    s.account_by_name(&n)
                        .map_err(|e| e.to_string())?
                        .ok_or_else(|| format!("no account called {n}"))?
                        .id,
                ),
                None => None,
            };
            for r in s.audit_rows(acct, since).map_err(|e| e.to_string())? {
                let ts = time::OffsetDateTime::from_unix_timestamp(r.ts)
                    .ok()
                    .and_then(|t| {
                        t.format(&time::format_description::well_known::Rfc3339)
                            .ok()
                    })
                    .unwrap_or_default();
                println!(
                    "{ts} {} {} {} {} {}",
                    r.account.as_deref().unwrap_or("-"),
                    r.member.as_deref().unwrap_or("-"),
                    r.ip,
                    r.event,
                    r.detail
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Backup { file } => {
            let app = admin_app(&cli.data)?;
            app.store
                .lock()
                .unwrap()
                .backup(&file)
                .map_err(|e| format!("backup failed: {e}"))?;
            eprintln!("Backed up to {}", file.display());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Check => {
            let app = admin_app(&cli.data)?;
            let problems = admin::check(&app)?;
            if problems.is_empty() {
                eprintln!("Every account log verifies.");
                Ok(ExitCode::SUCCESS)
            } else {
                for p in problems {
                    println!("{p}");
                }
                Ok(ExitCode::from(2))
            }
        }
        Cmd::Health { url } => Ok(if health(&url) {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        }),
    }
}

/// `GET /v1/health` over plain HTTP (inside the container network).
fn health(url: &str) -> bool {
    use std::io::{Read, Write};
    let Some(rest) = url.strip_prefix("http://") else {
        eprintln!("pegboard-server health: give an http:// address inside the server's network");
        return false;
    };
    let host = rest.trim_end_matches('/');
    let Ok(mut s) = std::net::TcpStream::connect(host) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    if write!(
        s,
        "GET /v1/health HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .is_err()
    {
        return false;
    }
    let mut buf = Vec::new();
    let _ = s.take(64 * 1024).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    text.starts_with("HTTP/1.1 200") && text.contains("\"ok\":true")
}

#[cfg(test)]
mod tests {
    use super::check_public_url as c;

    #[test]
    fn public_url_forms() {
        assert_eq!(
            c("https://Pegboard.Example.invalid/").unwrap(),
            "https://pegboard.example.invalid"
        );
        assert_eq!(
            c("https://x.example.invalid:443").unwrap(),
            "https://x.example.invalid"
        );
        assert_eq!(
            c("https://x.example.invalid:4430").unwrap(),
            "https://x.example.invalid:4430"
        );
        assert_eq!(c("http://127.0.0.1:9").unwrap(), "http://127.0.0.1:9");
        for bad in [
            "http://x.example.invalid",
            "https://x/a",
            "https://",
            "x",
            "https://x:0",
            "https://u@x",
            "https://x:port",
        ] {
            assert!(c(bad).is_err(), "{bad}");
        }
    }
}
