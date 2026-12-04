//! `pegboard relay install` (design K19, 6.8): a per-user LaunchAgent that runs
//! `pegboard relay run` in the login session (Aqua), at load, and again when it exits with a
//! failure (1: a new version, or an error). Removed from its account it exits 0 and stays
//! down. No administrator rights; the executable is the app's own `pegboard`, links resolved.

use std::path::{Path, PathBuf};
use std::process::Command;

pub const LABEL: &str = "app.pegboard.relay";

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// The LaunchAgent's plist. `home` is set as `PEGBOARD_HOME` when given (the relay must use
/// the home it was enrolled in).
pub fn plist_for(exe: &Path, home: Option<&Path>, log: &Path) -> String {
    let env = match home {
        Some(h) => format!(
            "  <key>EnvironmentVariables</key>\n  <dict>\n    <key>PEGBOARD_HOME</key>\n    <string>{}</string>\n  </dict>\n",
            xml(&h.to_string_lossy())
        ),
        None => String::new(),
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>relay</string>
    <string>run</string>
  </array>
{env}  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ThrottleInterval</key>
  <integer>10</integer>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
        exe = xml(&exe.to_string_lossy()),
        log = xml(&log.to_string_lossy()),
    )
}

/// Whether `exe` is inside an app bundle (`….app/Contents/…`): a `cargo` build is not, and
/// would neither follow updates nor keep the keychain's trust between builds.
pub fn in_app_bundle(exe: &Path) -> bool {
    exe.to_string_lossy().contains(".app/Contents/")
}

/// What installing writes: the plist's path and text. Checks first: enrolled, and the
/// executable is the app's (unless `allow_dev_binary`).
pub fn prepare(
    home: &Path,
    home_from_env: bool,
    exe: &Path,
    agents: &Path,
    allow_dev_binary: bool,
) -> Result<(PathBuf, String), String> {
    if !crate::state::state_path(home, pegboard_tunnel::Kind::Relay).exists() {
        return Err(
            "this machine is not enrolled: run `pegboard relay enroll --server <URL>` first".into(),
        );
    }
    if !in_app_bundle(exe) && !allow_dev_binary {
        return Err(format!(
            "{} is not inside Pegboard.app: a relay run from a development build does not follow updates and the keychain asks again after each build; use the app's pegboard, or pass --allow-dev-binary",
            exe.display()
        ));
    }
    let plist = plist_for(exe, home_from_env.then_some(home), &home.join("relay.log"));
    Ok((agents.join(format!("{LABEL}.plist")), plist))
}

/// The user's LaunchAgents folder.
pub fn agents_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/LaunchAgents"))
}

fn domain() -> String {
    // SAFETY: getuid has no preconditions.
    format!("gui/{}", unsafe { libc::getuid() })
}

fn launchctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("launchctl")
        .args(args)
        .output()
        .map_err(|e| format!("launchctl: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "launchctl {}: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Writes the plist (0644) and (re)loads it.
pub fn install(plist_path: &Path, plist: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(d) = plist_path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let _ = launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    std::fs::write(plist_path, plist).map_err(|e| format!("{}: {e}", plist_path.display()))?;
    std::fs::set_permissions(plist_path, std::fs::Permissions::from_mode(0o644))
        .map_err(|e| e.to_string())?;
    launchctl(&["bootstrap", &domain(), &plist_path.to_string_lossy()]).map(|_| ())
}

/// Unloads and deletes the LaunchAgent (no error when it is not there).
pub fn uninstall(plist_path: &Path) -> Result<(), String> {
    let _ = launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    match std::fs::remove_file(plist_path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// launchd's view: `Some((state, last exit))` when loaded.
pub fn launchd_status() -> Option<(String, Option<String>)> {
    let out = launchctl(&["print", &format!("{}/{LABEL}", domain())]).ok()?;
    let field = |k: &str| {
        out.lines().map(str::trim).find_map(|l| {
            l.strip_prefix(k)
                .map(|v| v.trim_start_matches(" = ").trim().to_owned())
        })
    };
    Some((
        field("state").unwrap_or_else(|| "unknown".into()),
        field("last exit code"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plist_has_aqua_keepalive_and_the_real_executable() {
        let exe = Path::new("/Applications/Pegboard.app/Contents/Helpers/pegboard");
        let p = plist_for(
            exe,
            Some(Path::new(
                "/Users/x/Library/Application Support/Pegboard & <co>",
            )),
            Path::new("/tmp/relay.log"),
        );
        assert!(p.contains("<string>app.pegboard.relay</string>"));
        assert!(p.contains("<string>/Applications/Pegboard.app/Contents/Helpers/pegboard</string>\n    <string>relay</string>\n    <string>run</string>"));
        assert!(p.contains("<key>LimitLoadToSessionType</key>\n  <string>Aqua</string>"));
        assert!(p.contains("<key>RunAtLoad</key>\n  <true/>"));
        assert!(p.contains("<key>SuccessfulExit</key>\n    <false/>"));
        assert!(p.contains("Pegboard &amp; &lt;co&gt;"));
        assert!(!p.contains("& <co>"));
        // No home given: no environment.
        assert!(!plist_for(exe, None, Path::new("/tmp/l")).contains("EnvironmentVariables"));
        // It is well formed for plutil.
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.plist");
        std::fs::write(&f, &p).unwrap();
        if let Ok(out) = Command::new("plutil").arg("-lint").arg(&f).output() {
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stdout)
            );
        }
    }

    #[test]
    fn install_refuses_a_cargo_binary_without_the_flag() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("relay.json"), "{}").unwrap();
        let cargo = Path::new("/Users/x/src/pegboard/target/debug/pegboard");
        let e = prepare(&home, false, cargo, d.path(), false).unwrap_err();
        assert!(e.contains("--allow-dev-binary"), "{e}");
        let (path, plist) = prepare(&home, false, cargo, d.path(), true).unwrap();
        assert_eq!(path, d.path().join("app.pegboard.relay.plist"));
        assert!(plist.contains("target/debug/pegboard"));
        let app = Path::new("/Applications/Pegboard.app/Contents/Helpers/pegboard");
        assert!(prepare(&home, true, app, d.path(), false)
            .unwrap()
            .1
            .contains("PEGBOARD_HOME"));
    }

    #[test]
    fn install_needs_enrollment() {
        let d = tempfile::tempdir().unwrap();
        let app = Path::new("/Applications/Pegboard.app/Contents/Helpers/pegboard");
        let e = prepare(d.path(), false, app, d.path(), false).unwrap_err();
        assert!(e.contains("relay enroll"), "{e}");
    }

    /// On the test machine (a person may see a notice about a background item):
    /// `cargo test -p pegboard-remote install_bootstraps -- --ignored`.
    #[test]
    #[ignore]
    fn install_bootstraps_and_uninstall_boots_out() {
        let d = tempfile::tempdir().unwrap();
        let plist_path = agents_dir().unwrap().join(format!("{LABEL}.plist"));
        let plist = plist_for(
            Path::new("/usr/bin/true"),
            Some(d.path()),
            &d.path().join("relay.log"),
        );
        install(&plist_path, &plist).unwrap();
        assert!(launchd_status().is_some());
        uninstall(&plist_path).unwrap();
        assert!(launchd_status().is_none());
        assert!(!plist_path.exists());
    }
}
