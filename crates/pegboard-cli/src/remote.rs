//! Remote-control commands (phase 4): the account (`login`, `logout`, `whoami`,
//! `approve`, `device`), and a person's changes to relays (`relay grant|ungrant|remove|
//! rename`). The work is in `pegboard_remote`; this is the command line around it.

use clap::Subcommand;
use pegboard_core::paths::Paths;
use pegboard_protocol::{codes, RpcError};
use pegboard_remote::account::{self, ApproveRequest, ApproveUi, Approved};
use pegboard_remote::keystore::{default_store, KeyStore};
use pegboard_remote::state;
use pegboard_remote::RemoteError;
use pegboard_tunnel::log::{Level, State};
use pegboard_tunnel::Kind;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum DeviceCmd {
    /// The account's members and what each device may do.
    List,
    /// The account log, as a person reads it.
    Log,
    /// Remove a device from the account (by name or ID). Its streams close at once.
    Remove { device: String },
}

#[derive(Subcommand)]
pub enum RelayAdminCmd {
    /// Let a device use (or manage) a relay.
    Grant {
        relay: String,
        device: String,
        #[arg(long, value_enum, default_value = "use")]
        level: LevelArg,
    },
    /// Take a level back.
    Ungrant {
        relay: String,
        device: String,
        #[arg(long, value_enum, default_value = "use")]
        level: LevelArg,
    },
    /// Remove a relay from the account. It stops and forgets its key.
    Remove { relay: String },
    /// Give a relay another name.
    Rename { relay: String, name: String },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum LevelArg {
    Use,
    Manage,
    RecordingRead,
    ScreenView,
    ScreenInput,
    Confirm,
    CredentialProvide,
    /// recording-read, screen-view and confirm (what approving a relay gives).
    Defaults,
    /// Every level the device holds (ungrant only).
    All,
}

impl LevelArg {
    fn levels(self) -> Vec<Level> {
        match self {
            LevelArg::Use => vec![Level::Use],
            LevelArg::Manage => vec![Level::Manage],
            LevelArg::RecordingRead => vec![Level::RecordingRead],
            LevelArg::ScreenView => vec![Level::ScreenView],
            LevelArg::ScreenInput => vec![Level::ScreenInput],
            LevelArg::Confirm => vec![Level::Confirm],
            LevelArg::CredentialProvide => vec![Level::CredentialProvide],
            LevelArg::Defaults => pegboard_tunnel::log::PHASE5_RELAY_DEFAULTS.to_vec(),
            LevelArg::All => Level::ALL.to_vec(),
        }
    }

    fn shown(self) -> String {
        self.levels()
            .iter()
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn rpc(e: RemoteError) -> RpcError {
    e.into()
}

/// A runtime for one command.
pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(f)
}

/// This machine's name as a member name: the host name without `.local`, with characters
/// a name cannot have replaced.
pub fn default_name() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: gethostname writes at most buf.len() bytes.
    let n = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
    let host = if n == 0 {
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..end]).into_owned()
    } else {
        String::new()
    };
    let host = host.strip_suffix(".local").unwrap_or(&host);
    let name: String = host
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    let name = name.trim_matches('-').to_owned();
    if pegboard_tunnel::log::check_name(&name).is_ok() {
        name
    } else {
        "device".into()
    }
}

/// Prints what changed in the account since this device last looked (design K16).
pub fn tell(notices: &[String]) {
    for n in notices {
        eprintln!("pegboard: account: {n}");
    }
}

/// The verified log, with its notices told.
pub fn synced(
    paths: &Paths,
    store: &dyn KeyStore,
) -> Result<(state::RemoteState, State), RpcError> {
    let mut st = state::require(&paths.home, Kind::Device).map_err(rpc)?;
    let api = account::api_for(&paths.home, store, &st).map_err(rpc)?;
    let (v, notices) = block_on(account::sync_log(&paths.home, &api, &mut st)).map_err(rpc)?;
    tell(&notices);
    Ok((st, v))
}

pub fn login(
    paths: &Paths,
    server: &str,
    bootstrap: Option<String>,
    name: Option<String>,
    ca_file: Option<PathBuf>,
) -> Result<(), RpcError> {
    pegboard_core::paths::ensure_home(paths).map_err(|e| RpcError {
        code: codes::INTERNAL.into(),
        message: e.to_string(),
        data: None,
    })?;
    let store = default_store();
    let name = name.unwrap_or_else(default_name);
    let st = match bootstrap {
        Some(code) => block_on(account::login_bootstrap(
            &paths.home,
            &*store,
            server,
            ca_file.as_deref(),
            &code,
            &name,
        ))
        .map_err(rpc)?,
        None => {
            let mut show = |code: &str| {
                eprintln!("On a device of the account, run:\n\n    pegboard approve {code}\n\nWaiting for the approval (10 minutes)…");
            };
            block_on(account::join(
                &paths.home,
                &*store,
                Kind::Device,
                server,
                ca_file.as_deref(),
                &name,
                pegboard_core::version(),
                &mut show,
            ))
            .map_err(rpc)?
        }
    };
    println!(
        "logged in: {} in account {} on {}",
        name, st.account, st.server
    );
    Ok(())
}

pub fn logout(paths: &Paths) -> Result<(), RpcError> {
    let store = default_store();
    block_on(account::logout(&paths.home, &*store)).map_err(rpc)?;
    println!("logged out");
    Ok(())
}

pub fn whoami(paths: &Paths, json: bool) -> Result<(), RpcError> {
    let store = default_store();
    let (st, v) = synced(paths, &*store)?;
    let name = v
        .member(&st.me)
        .map(|m| account::shown(&m.name, 40))
        .unwrap_or_default();
    if json {
        println!(
            "{}",
            serde_json::json!({ "server": st.server, "account": st.account, "me": st.me, "name": name, "head": st.head.seq })
        );
    } else {
        println!(
            "server   {}\naccount  {}\ndevice   {} ({})\nlog      {} entries",
            st.server,
            st.account,
            name,
            st.me,
            st.head.seq + 1
        );
    }
    Ok(())
}

/// Asks on the terminal (design K22): only at a terminal, and only `y` or `yes`.
struct TtyUi;

fn ask(question: &str) -> bool {
    eprint!("{question}");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

impl ApproveUi for TtyUi {
    fn confirm(&mut self, r: &ApproveRequest) -> bool {
        eprintln!(
            "\nA new {} asks to join the account:\n  name           {}\n  OS             {}\n  version        {}\n  fingerprint    {}\n  connects from  {} (as the server saw it)\n\nApprove only what you are adding yourself, right now. The name and fingerprint must match\nthe other machine's screen.",
            r.kind.as_str(),
            r.name,
            r.os,
            r.version,
            r.fingerprint,
            if r.ip.is_empty() { "-" } else { &r.ip }
        );
        ask("Approve? [y/N] ")
    }

    fn grant_use(&mut self, relay: &str) -> bool {
        ask(&format!("Let it use the relay {relay}? [y/N] "))
    }
}

/// Whether approving may ask a person: stdin and stderr are terminals.
pub fn at_a_terminal() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

pub fn approve(paths: &Paths, code: &str) -> Result<(), RpcError> {
    if !at_a_terminal() {
        return Err(RpcError {
            code: codes::INVALID_PARAMS.into(),
            message: "pegboard approve asks a person: run it at a terminal".into(),
            data: None,
        });
    }
    let store = default_store();
    synced(paths, &*store)?;
    match block_on(account::approve(&paths.home, &*store, code, &mut TtyUi)).map_err(rpc)? {
        Approved::Added {
            kind,
            id,
            name,
            granted,
            defaults,
        } => {
            println!(
                "added {} {} ({id})",
                kind.as_str(),
                account::shown(&name, 40)
            );
            for r in granted {
                println!("it may use relay {}", account::shown(&r, 40));
            }
            if kind == Kind::Relay && !defaults {
                println!(
                    "remote viewing, recordings and confirmations on it wait until every member \
                     runs this version: then `pegboard relay grant {} <this device> --level defaults`",
                    account::shown(&name, 40)
                );
            }
        }
        Approved::Declined => println!("not approved"),
    }
    Ok(())
}

pub fn device(paths: &Paths, cmd: DeviceCmd, json: bool) -> Result<(), RpcError> {
    let store = default_store();
    match cmd {
        DeviceCmd::List => {
            let (st, v) = synced(paths, &*store)?;
            let relays: Vec<_> = v
                .members()
                .filter(|m| m.alive && m.kind == Kind::Relay)
                .collect();
            let rows: Vec<serde_json::Value> = v
                .members()
                .filter(|m| m.alive)
                .map(|m| {
                    let access: Vec<String> = if m.kind == Kind::Device {
                        relays
                            .iter()
                            .filter_map(|r| {
                                let l = v.levels(&r.id, &m.id);
                                (!l.is_empty()).then(|| {
                                    format!(
                                        "{}:{}",
                                        account::shown(&r.name, 40),
                                        l.iter().map(|x| x.as_str()).collect::<Vec<_>>().join("+")
                                    )
                                })
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    serde_json::json!({
                        "name": account::shown(&m.name, 40), "kind": m.kind.as_str(), "id": m.id,
                        "os": account::shown(&m.os, 40), "me": m.id == st.me, "access": access,
                    })
                })
                .collect();
            if json {
                println!("{}", serde_json::Value::Array(rows));
            } else {
                println!("{:<24} {:<7} {:<20} ACCESS", "NAME", "KIND", "ID");
                for r in rows {
                    let name = format!(
                        "{}{}",
                        r["name"].as_str().unwrap_or(""),
                        if r["me"] == true { " *" } else { "" }
                    );
                    let access: Vec<&str> = r["access"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|a| a.as_str())
                        .collect();
                    println!(
                        "{:<24} {:<7} {:<20} {}",
                        name,
                        r["kind"].as_str().unwrap_or(""),
                        r["id"].as_str().unwrap_or(""),
                        if access.is_empty() {
                            "-".into()
                        } else {
                            access.join(", ")
                        }
                    );
                }
            }
            Ok(())
        }
        DeviceCmd::Log => {
            let st = state::require(&paths.home, Kind::Device).map_err(rpc)?;
            let api = account::api_for(&paths.home, &*store, &st).map_err(rpc)?;
            let mut st = st;
            let (v, notices) =
                block_on(account::sync_log(&paths.home, &api, &mut st)).map_err(rpc)?;
            tell(&notices);
            let (entries, _) = block_on(api.log()).map_err(rpc)?;
            for line in account::describe(&v, &entries, None)
                .into_iter()
                .enumerate()
            {
                println!("{:>4}  {}", line.0, line.1);
            }
            Ok(())
        }
        DeviceCmd::Remove { device } => {
            synced(paths, &*store)?;
            let id = block_on(account::remove(
                &paths.home,
                &*store,
                &device,
                Kind::Device,
                "removed",
            ))
            .map_err(rpc)?;
            println!("removed device {id}");
            Ok(())
        }
    }
}

pub fn relay_admin(paths: &Paths, cmd: RelayAdminCmd) -> Result<(), RpcError> {
    let store = default_store();
    synced(paths, &*store)?;
    match cmd {
        RelayAdminCmd::Grant {
            relay,
            device,
            level,
        } => {
            // Screen input and providing credentials are only ever given by name (S4, S9).
            if matches!(level, LevelArg::All) {
                return Err(RpcError {
                    code: codes::INVALID_PARAMS.into(),
                    message: "--level all is only for ungrant; name the level to give".into(),
                    data: None,
                });
            }
            let (r, d) = block_on(account::grant(
                &paths.home,
                &*store,
                &relay,
                &device,
                level.levels(),
                true,
            ))
            .map_err(rpc)?;
            println!("{d} may {} {r}", level.shown());
        }
        RelayAdminCmd::Ungrant {
            relay,
            device,
            level,
        } => {
            let (r, d) = block_on(account::grant(
                &paths.home,
                &*store,
                &relay,
                &device,
                level.levels(),
                false,
            ))
            .map_err(rpc)?;
            println!("{d} may no longer {} {r}", level.shown());
        }
        RelayAdminCmd::Remove { relay } => {
            let id = block_on(account::remove(
                &paths.home,
                &*store,
                &relay,
                Kind::Relay,
                "removed",
            ))
            .map_err(rpc)?;
            println!("removed relay {id}");
        }
        RelayAdminCmd::Rename { relay, name } => {
            let id = block_on(account::rename(
                &paths.home,
                &*store,
                &relay,
                Kind::Relay,
                &name,
            ))
            .map_err(rpc)?;
            println!("renamed {id}");
        }
    }
    Ok(())
}

pub fn relay_enroll(
    paths: &Paths,
    server: &str,
    name: Option<String>,
    ca_file: Option<PathBuf>,
) -> Result<(), RpcError> {
    pegboard_core::paths::ensure_home(paths).map_err(|e| RpcError {
        code: codes::INTERNAL.into(),
        message: e.to_string(),
        data: None,
    })?;
    let store = default_store();
    let name = name.unwrap_or_else(default_name);
    let mut show = |code: &str| {
        eprintln!("On a device of the account, run:\n\n    pegboard approve {code}\n\nWaiting for the approval (10 minutes)…");
    };
    let st = block_on(account::join(
        &paths.home,
        &*store,
        Kind::Relay,
        server,
        ca_file.as_deref(),
        &name,
        pegboard_core::version(),
        &mut show,
    ))
    .map_err(rpc)?;
    println!(
        "enrolled: relay {name} ({}) in account {}",
        st.me, st.account
    );
    eprintln!("Next: open Pegboard on this machine once and answer its keychain question, then\n    pegboard relay install");
    Ok(())
}

/// Runs the relay; its exit code (0 removed, 1 restart or fatal, 2 not enrolled).
pub fn relay_run(paths: &Paths) -> i32 {
    use pegboard_remote::relay::{filter::LocalDaemon, run};
    let store = default_store();
    let rt = tokio::runtime::Runtime::new().expect("a runtime");
    let link = std::sync::Arc::new(LocalDaemon {
        paths: paths.clone(),
    });
    rt.block_on(run::run(paths, &*store, link, run::Opts::default()))
}

pub fn relay_status(paths: &Paths, json: bool) -> Result<(), RpcError> {
    let st = state::load(&paths.home, Kind::Relay).map_err(rpc)?;
    let last: serde_json::Value = std::fs::read(paths.home.join("relay-state.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let caps = pegboard_remote::relay::caps::load_caps(paths);
    if json {
        println!(
            "{}",
            serde_json::json!({
                "enrolled": st.is_some(),
                "server": st.as_ref().map(|s| s.server.clone()),
                "relay": st.as_ref().map(|s| s.me.to_string()),
                "account": st.as_ref().map(|s| s.account.to_string()),
                "lastConnected": last["lastConnected"],
                "lastError": last["lastError"],
                "capsError": caps.as_ref().err(),
            })
        );
        return Ok(());
    }
    match &st {
        None => println!("not enrolled (pegboard relay enroll --server <URL>)"),
        Some(s) => println!("relay {} in account {} on {}", s.me, s.account, s.server),
    }
    println!(
        "last connected  {}",
        last["lastConnected"].as_str().unwrap_or("-")
    );
    if let Some(e) = last["lastError"]["error"].as_str() {
        println!(
            "last error      {} ({})",
            e,
            last["lastError"]["at"].as_str().unwrap_or("-")
        );
    }
    if let Err(e) = caps {
        println!("relay.toml      cannot be used: {e}");
    }
    println!("note            keep this Mac awake while it serves (System Settings > Energy), and open\n                Pegboard here once so that its keychain question is answered");
    Ok(())
}

pub fn relay_forget(paths: &Paths) -> Result<(), RpcError> {
    // Not run at login any more.
    let _ = relay_uninstall();
    let st = state::require(&paths.home, Kind::Relay).map_err(|_| RpcError {
        code: codes::INVALID_PARAMS.into(),
        message: "this machine is not enrolled as a relay".into(),
        data: None,
    })?;
    let store = default_store();
    store
        .delete(Kind::Relay, &st.server)
        .map_err(|e| rpc(RemoteError::io("forgetting the key", e)))?;
    state::forget(&paths.home, Kind::Relay);
    println!(
        "forgot relay {} (remove it from the account on a device: pegboard relay remove {})",
        st.me, st.me
    );
    Ok(())
}

/// `pegboard browser list` (phase 4 design, "클라이언트"): this machine's browser, then the account's
/// relays. Names, kinds and access come from the verified log; online, version and last seen are
/// the server's word.
pub fn browser_list(paths: &Paths, json: bool, details: bool) -> Result<(), RpcError> {
    let mut rows: Vec<serde_json::Value> = Vec::new();
    let local = pegboard_core::api::Client::connect(paths).and_then(|mut c| {
        c.call::<_, pegboard_protocol::BrowserStatus>("browser.status", serde_json::json!({}))
    });
    let (state, version) = match &local {
        Ok(s) if s.stopping => ("stopping", s.version.clone()),
        Ok(s) if s.running => ("running", s.version.clone()),
        Ok(s) => ("stopped", s.version.clone()),
        Err(_) => ("stopped", String::new()),
    };
    rows.push(serde_json::json!({ "name": "local", "kind": "local", "state": state, "seen": null, "version": version, "access": [] }));
    if state::load(&paths.home, Kind::Device)
        .map_err(rpc)?
        .is_some()
    {
        let store = default_store();
        let (st, v) = synced(paths, &*store)?;
        let api = account::api_for(&paths.home, &*store, &st).map_err(rpc)?;
        let presence = block_on(api.presence()).unwrap_or_default();
        for m in v.members().filter(|m| m.alive && m.kind == Kind::Relay) {
            let p = presence.iter().find(|p| p.relay == m.id);
            let online = p.is_some_and(|p| p.online);
            let access: Vec<&str> = v.levels(&m.id, &st.me).iter().map(|l| l.as_str()).collect();
            let mut row = serde_json::json!({
                "name": account::shown(&m.name, 40), "kind": "relay", "id": m.id,
                "state": if online { "online" } else { "offline" },
                "seen": p.filter(|_| !online).map(|p| p.last_seen.clone()),
                "version": p.map(|p| account::shown(&p.version, 40)).unwrap_or_default(),
                "access": access,
            });
            if details && online && access.contains(&"use") {
                let (tx, rx) = std::sync::mpsc::channel();
                let (home, id) = (paths.home.clone(), m.id.to_string());
                std::thread::spawn(move || {
                    let store = default_store();
                    let r = pegboard_remote::client::RemoteCore::connect(
                        &home,
                        &*store,
                        &id,
                        true,
                        &mut |_| {},
                    )
                    .map(|mut c| {
                        use pegboard_remote::client::CoreLink;
                        let s = c.call("browser.status", serde_json::json!({}));
                        let n = c.call("session.list", serde_json::json!({}));
                        (s, n)
                    });
                    let _ = tx.send(r);
                });
                match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                    Ok(Ok((s, n))) => {
                        row["browser"] = match s {
                            Ok(s) if s["running"] == true => "running".into(),
                            Ok(_) | Err(_) => "stopped".into(),
                        };
                        row["sessions"] = n.ok().and_then(|n| n.as_array().map(|a| a.len())).into();
                    }
                    Ok(Err(e)) => row["detailsError"] = e.code.into(),
                    Err(_) => row["detailsError"] = "timeout".into(),
                }
            }
            rows.push(row);
        }
    }
    if json {
        println!("{}", serde_json::Value::Array(rows));
        return Ok(());
    }
    println!(
        "{:<16} {:<6} {:<9} {:<20} {:<22} ACCESS{}",
        "NAME",
        "KIND",
        "STATE",
        "SEEN",
        "VERSION",
        if details { "  DETAILS" } else { "" }
    );
    for r in rows {
        let access: Vec<&str> = r["access"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();
        let det = if details {
            match (
                r["browser"].as_str(),
                r["sessions"].as_u64(),
                r["detailsError"].as_str(),
            ) {
                (Some(b), n, _) => format!("  browser {b}, {} of my sessions", n.unwrap_or(0)),
                (_, _, Some(e)) => format!("  ({e})"),
                _ => String::new(),
            }
        } else {
            String::new()
        };
        println!(
            "{:<16} {:<6} {:<9} {:<20} {:<22} {}{det}",
            r["name"].as_str().unwrap_or(""),
            r["kind"].as_str().unwrap_or(""),
            r["state"].as_str().unwrap_or(""),
            r["seen"].as_str().unwrap_or("-"),
            if r["version"].as_str().unwrap_or("").is_empty() {
                "-"
            } else {
                r["version"].as_str().unwrap()
            },
            if access.is_empty() {
                "-".to_owned()
            } else {
                access.join(",")
            },
        );
    }
    Ok(())
}

pub fn relay_install(paths: &Paths, allow_dev_binary: bool) -> Result<(), RpcError> {
    use pegboard_remote::relay::install;
    let fail = |m: String| RpcError {
        code: codes::INVALID_PARAMS.into(),
        message: m,
        data: None,
    };
    let exe = pegboard_core::launcher::self_exe().map_err(|e| fail(e.to_string()))?;
    let agents = install::agents_dir().ok_or_else(|| fail("HOME is not set".into()))?;
    let from_env = std::env::var_os("PEGBOARD_HOME").is_some();
    let (path, plist) =
        install::prepare(&paths.home, from_env, &exe, &agents, allow_dev_binary).map_err(fail)?;
    install::install(&path, &plist).map_err(|m| RpcError {
        code: codes::INTERNAL.into(),
        message: m,
        data: None,
    })?;
    println!("installed {} ({})", install::LABEL, path.display());
    eprintln!(
        "macOS may say a background item was added; keep it on in System Settings > Login Items."
    );
    Ok(())
}

pub fn relay_uninstall() -> Result<(), RpcError> {
    use pegboard_remote::relay::install;
    let agents = install::agents_dir().ok_or_else(|| RpcError {
        code: codes::INVALID_PARAMS.into(),
        message: "HOME is not set".into(),
        data: None,
    })?;
    install::uninstall(&agents.join(format!("{}.plist", install::LABEL))).map_err(|m| {
        RpcError {
            code: codes::INTERNAL.into(),
            message: m,
            data: None,
        }
    })?;
    println!("uninstalled {}", install::LABEL);
    Ok(())
}

/// `pegboard relay stdio`: serves ssh's standard input and output; the exit code.
pub fn relay_stdio(paths: &Paths) -> i32 {
    use pegboard_remote::relay::{audit::Audit, caps, filter::LocalDaemon, stdio};
    let caps = match caps::load_caps(paths) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("pegboard relay stdio: relay.toml cannot be used: {e}");
            return 1;
        }
    };
    let _ = pegboard_core::paths::ensure_home(paths);
    let link = LocalDaemon {
        paths: paths.clone(),
    };
    let audit = Audit::new(&paths.home);
    let peer = stdio::ssh_peer(std::env::var("SSH_CLIENT").ok().as_deref());
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut output = std::io::stdout().lock();
    stdio::serve(&mut input, &mut output, &link, &caps, &audit, &peer)
}
