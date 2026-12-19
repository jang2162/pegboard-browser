//! The relay machine's limits on remote sessions (design K9, 6.7): `relay.toml`'s
//! `[remote]` table. A client's policy is checked against them and refused when it asks for
//! more (`policy_denied` with `data.relayCap`); only two things narrow silently: the cap's
//! `deny` classes are added, and `no_localhost` is set unless localhost is allowed.

use pegboard_core::paths::Paths;
use pegboard_core::policy::{class_default, ClassDefault};
use pegboard_protocol::{codes, ActionClass, RpcError, SessionCreateParams};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The file, in the pegboard home.
pub fn caps_path(paths: &Paths) -> PathBuf {
    paths.home.join("relay.toml")
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    remote: Caps,
}

/// The limits (defaults: phase 4 design, "만드는 쪽에 맡긴 것과 정한 값").
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Caps {
    /// Agent profiles a remote session may use.
    pub profiles: Vec<String>,
    /// Classes always denied in a remote session.
    pub deny: Vec<ActionClass>,
    /// Classes `--allow` may skip the question for.
    pub allow_skip_confirm: Vec<ActionClass>,
    pub allow_clipboard: bool,
    pub allow_private_network: bool,
    /// False forces `no_localhost`.
    pub allow_localhost: bool,
    /// Folders `--upload-dir` may name (it must be one of them or inside one).
    pub upload_dirs: Vec<PathBuf>,
    /// Remote sessions at once.
    pub max_sessions: usize,
    /// Refuse a session without `--allow-domain`.
    pub require_allow_domain: bool,
    /// Whether `browser stop` may quit the browser (it closes the person's windows too).
    pub allow_quit: bool,
    /// Whether a remote session may ask not to expire when idle.
    pub allow_no_expire: bool,
    /// Whether devices holding `credential.provide` (and `screen.view`) may open the
    /// `credential` channel for login help (phase 5 design, "사용자에게 물은 것", question 5: on with the
    /// level, this machine may turn it off). Like the whole file it is read when the relay starts:
    /// turning it off takes effect once the relay restarts (`pegboard relay uninstall` and
    /// `install`, or a new `relay run`); `credential` streams already open stay until then.
    pub allow_login_help: bool,
    /// Whether a remote session's confirmation also shows on this machine's screen besides
    /// the device that made the session (phase 5 S13). Only `true` is accepted until the
    /// daemon reads it: `false` is refused as a setting error rather than
    /// quietly ignored.
    pub confirm_on_relay_screen: bool,
}

impl Default for Caps {
    fn default() -> Self {
        Caps {
            profiles: vec!["default".into()],
            deny: vec![ActionClass::Upload],
            allow_skip_confirm: Vec::new(),
            allow_clipboard: false,
            allow_private_network: false,
            allow_localhost: false,
            upload_dirs: Vec::new(),
            max_sessions: 8,
            require_allow_domain: false,
            allow_quit: true,
            allow_no_expire: false,
            allow_login_help: true,
            confirm_on_relay_screen: true,
        }
    }
}

/// Reads `relay.toml`: none means the defaults; a file that does not read is an error (the
/// relay does not start on wider defaults).
pub fn load_caps(paths: &Paths) -> Result<Caps, String> {
    load_from(&caps_path(paths))
}

pub fn load_from(path: &Path) -> Result<Caps, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Caps::default()),
        Err(e) => return Err(format!("{}: {}", path.display(), e.kind())),
    };
    let f: File = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let c = f.remote;
    if let Some(class) = c.deny.iter().find(|d| c.allow_skip_confirm.contains(d)) {
        return Err(format!(
            "{}: {} is both denied and allowed",
            path.display(),
            class.as_str()
        ));
    }
    if c.allow_skip_confirm
        .iter()
        .any(|a| class_default(*a) != ClassDefault::Ask)
    {
        return Err(format!(
            "{}: allow_skip_confirm takes only classes that ask (upload, state)",
            path.display()
        ));
    }
    if c.upload_dirs.iter().any(|d| !d.is_absolute()) {
        return Err(format!(
            "{}: upload_dirs are absolute paths",
            path.display()
        ));
    }
    if !c.confirm_on_relay_screen {
        return Err(format!(
            "{}: confirm_on_relay_screen = false is not supported yet (confirmations still \
             show on this machine's screen); remove it",
            path.display()
        ));
    }
    if c.profiles.is_empty() {
        return Err(format!(
            "{}: profiles is empty: no remote session could start",
            path.display()
        ));
    }
    Ok(c)
}

/// `relay.toml`'s caps narrowed by what the account's synced settings say about this relay
/// (phase 5 design, "조이는 방향"): profiles both allow, classes either denies, the fewer sessions.
pub fn with_synced(caps: &Caps, synced: Option<&pegboard_core::sync::SyncCaps>) -> Caps {
    let mut c = caps.clone();
    let Some(s) = synced else { return c };
    if let Some(p) = &s.profiles {
        c.profiles.retain(|x| p.contains(x));
    }
    for d in &s.deny {
        if !c.deny.contains(d) {
            c.deny.push(*d);
        }
    }
    c.allow_skip_confirm.retain(|a| !c.deny.contains(a));
    if let Some(n) = s.max_sessions {
        c.max_sessions = c.max_sessions.min(n as usize);
    }
    c
}

/// The caps in force on the relay `me` of the machine whose home is `home`: an unreadable
/// synced file allows no session (the daemon refuses them too).
pub fn effective(caps: &Caps, home: &Path, me: &str) -> Caps {
    use pegboard_core::sync::{Synced, SYNCED_RELAY_FILE};
    match Synced::load_from(&home.join(SYNCED_RELAY_FILE)) {
        Synced::None => caps.clone(),
        Synced::Known(s) => with_synced(caps, s.relays.get(me)),
        Synced::Unreadable { last } => Caps {
            max_sessions: 0,
            ..with_synced(caps, last.as_ref().and_then(|s| s.relays.get(me)))
        },
    }
}

/// The refusal for a request beyond a cap: `policy_denied`, naming the cap.
pub fn denied(cap: &str, message: &str) -> RpcError {
    RpcError {
        code: codes::POLICY_DENIED.into(),
        message: format!("the relay does not allow {message}"),
        data: Some(serde_json::json!({ "relayCap": cap })),
    }
}

/// `path` resolved for comparison (links and `..` out): the same test the daemon makes.
fn real(p: &Path) -> Option<PathBuf> {
    p.canonicalize().ok()
}

/// Checks a client's `session.create` against the caps; the params to forward (still
/// without an origin: the relay stamps it).
pub fn check_create(
    caps: &Caps,
    p: &SessionCreateParams,
    open_remote: usize,
) -> Result<SessionCreateParams, RpcError> {
    if p.origin.is_some() {
        return Err(RpcError {
            code: codes::INVALID_PARAMS.into(),
            message: "origin is set by the relay, not by its clients".into(),
            data: None,
        });
    }
    if open_remote >= caps.max_sessions {
        return Err(denied(
            "max_sessions",
            &format!("more than {} remote sessions", caps.max_sessions),
        ));
    }
    let profile = p.profile.as_deref().unwrap_or("default");
    if !caps.profiles.iter().any(|x| x == profile) {
        return Err(denied("profiles", &format!("the profile {profile:?}")));
    }
    let mut policy = p.policy.clone();
    for class in &policy.allow {
        let ok = match class {
            ActionClass::Clipboard => caps.allow_clipboard,
            c => caps.allow_skip_confirm.contains(c),
        };
        if !ok {
            return Err(denied(
                if *class == ActionClass::Clipboard {
                    "allow_clipboard"
                } else {
                    "allow_skip_confirm"
                },
                &format!("--allow {}", class.as_str()),
            ));
        }
    }
    if policy.allow_private_network && !caps.allow_private_network {
        return Err(denied("allow_private_network", "--allow-private-network"));
    }
    if policy.no_expire && !caps.allow_no_expire {
        return Err(denied("allow_no_expire", "--no-expire"));
    }
    if caps.require_allow_domain && policy.allow_domains.is_empty() {
        return Err(denied(
            "require_allow_domain",
            "a session without --allow-domain",
        ));
    }
    if let Some(dir) = &policy.upload_dir {
        let want = real(Path::new(dir))
            .ok_or_else(|| denied("upload_dirs", "an --upload-dir that does not exist"))?;
        let inside = caps
            .upload_dirs
            .iter()
            .filter_map(|d| real(d))
            .any(|allowed| want.starts_with(&allowed));
        if !inside {
            return Err(denied("upload_dirs", "that --upload-dir"));
        }
    }
    // The two silent narrowings.
    for class in &caps.deny {
        if class_default(*class) != ClassDefault::Deny && !policy.deny.contains(class) {
            policy.deny.push(*class);
        }
    }
    if !caps.allow_localhost {
        policy.no_localhost = true;
    }
    Ok(SessionCreateParams {
        name: p.name.clone(),
        url: p.url.clone(),
        profile: p.profile.clone(),
        policy,
        origin: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pegboard_protocol::SessionPolicy;

    fn params(v: serde_json::Value) -> Result<SessionCreateParams, serde_json::Error> {
        serde_json::from_value(v)
    }

    fn base() -> SessionCreateParams {
        params(serde_json::json!({ "name": "x", "url": null, "profile": null })).unwrap()
    }

    fn with(policy: serde_json::Value) -> SessionCreateParams {
        let mut p = base();
        p.policy = serde_json::from_value::<SessionPolicy>(policy).unwrap();
        p
    }

    fn cap_of(e: RpcError) -> String {
        assert_eq!(e.code, codes::POLICY_DENIED, "{e:?}");
        e.data.unwrap()["relayCap"].as_str().unwrap().to_owned()
    }

    #[test]
    fn cap_profiles_private_network_localhost_clipboard_upload() {
        let caps = Caps::default();
        // Defaults narrow: upload denied, no localhost.
        let ok = check_create(&caps, &base(), 0).unwrap();
        assert!(ok.policy.deny.contains(&ActionClass::Upload));
        assert!(ok.policy.no_localhost);
        // Profiles: only the listed ones, by exact name.
        for prof in ["work", "Default", "DEFAULT", "default ", "../default"] {
            let mut p = base();
            p.profile = Some(prof.into());
            assert_eq!(
                cap_of(check_create(&caps, &p, 0).unwrap_err()),
                "profiles",
                "{prof}"
            );
        }
        let mut p = base();
        p.profile = Some("default".into());
        assert!(check_create(&caps, &p, 0).is_ok());
        assert_eq!(
            cap_of(
                check_create(
                    &caps,
                    &with(serde_json::json!({ "allowPrivateNetwork": true })),
                    0
                )
                .unwrap_err()
            ),
            "allow_private_network"
        );
        assert_eq!(
            cap_of(
                check_create(
                    &caps,
                    &with(serde_json::json!({ "allow": ["clipboard"] })),
                    0
                )
                .unwrap_err()
            ),
            "allow_clipboard"
        );
        assert_eq!(
            cap_of(
                check_create(&caps, &with(serde_json::json!({ "allow": ["upload"] })), 0)
                    .unwrap_err()
            ),
            "allow_skip_confirm"
        );
        // Opened by the caps.
        let open = Caps {
            allow_clipboard: true,
            allow_private_network: true,
            allow_localhost: true,
            deny: vec![],
            allow_skip_confirm: vec![ActionClass::Upload],
            profiles: vec!["default".into(), "work".into()],
            ..Caps::default()
        };
        let p = with(
            serde_json::json!({ "allow": ["clipboard", "upload"], "allowPrivateNetwork": true }),
        );
        let got = check_create(&open, &p, 0).unwrap();
        assert!(!got.policy.no_localhost);
        assert_eq!(
            got.policy.allow,
            vec![ActionClass::Clipboard, ActionClass::Upload]
        );
    }

    #[test]
    fn cap_skip_confirm_and_upload_dirs_with_dotdot_and_symlinks() {
        let d = tempfile::tempdir().unwrap();
        let allowed = d.path().join("shared");
        let other = d.path().join("other");
        std::fs::create_dir_all(allowed.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::os::unix::fs::symlink(&other, allowed.join("link")).unwrap();
        let caps = Caps {
            upload_dirs: vec![allowed.clone()],
            ..Caps::default()
        };
        let dir = |p: &Path| with(serde_json::json!({ "uploadDir": p }));
        assert!(check_create(&caps, &dir(&allowed), 0).is_ok());
        assert!(check_create(&caps, &dir(&allowed.join("sub")), 0).is_ok());
        for bad in [
            other.clone(),
            allowed.join("../other"),
            allowed.join("link"),
            allowed.join("sub/../../other"),
            allowed.join("missing"),
        ] {
            assert_eq!(
                cap_of(check_create(&caps, &dir(&bad), 0).unwrap_err()),
                "upload_dirs",
                "{bad:?}"
            );
        }
        // --allow state needs the cap; with it, fine.
        assert_eq!(
            cap_of(
                check_create(&caps, &with(serde_json::json!({ "allow": ["state"] })), 0)
                    .unwrap_err()
            ),
            "allow_skip_confirm"
        );
        let caps = Caps {
            allow_skip_confirm: vec![ActionClass::State],
            ..Caps::default()
        };
        assert!(check_create(&caps, &with(serde_json::json!({ "allow": ["state"] })), 0).is_ok());
        // A file that allows and denies the same class does not load.
        let f = d.path().join("relay.toml");
        std::fs::write(
            &f,
            "[remote]\ndeny = [\"upload\"]\nallow_skip_confirm = [\"upload\"]\n",
        )
        .unwrap();
        assert!(load_from(&f).is_err());
        std::fs::write(&f, "[remote]\nallow_skip_confirm = [\"eval\"]\n").unwrap();
        assert!(load_from(&f).is_err());
    }

    #[test]
    fn confirm_on_relay_screen_false_is_refused_until_it_is_applied() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("relay.toml");
        std::fs::write(&f, "[remote]\nconfirm_on_relay_screen = false\n").unwrap();
        let e = load_from(&f).unwrap_err();
        assert!(e.contains("confirm_on_relay_screen"), "{e}");
        std::fs::write(&f, "[remote]\nconfirm_on_relay_screen = true\n").unwrap();
        assert!(load_from(&f).unwrap().confirm_on_relay_screen);
    }

    #[test]
    fn cap_policy_field_spellings_and_unknown_fields() {
        // Another spelling or an unknown field: the params do not even parse.
        for v in [
            serde_json::json!({ "name": null, "url": null, "profile": null, "policy": { "allow_private_network": true } }),
            serde_json::json!({ "name": null, "url": null, "profile": null, "policy": { "allowPrivateNetworks": true } }),
            serde_json::json!({ "name": null, "url": null, "profile": null, "policy": { "noLocalhost": false, "extra": 1 } }),
            serde_json::json!({ "name": null, "url": null, "profile": null, "polcy": {} }),
            serde_json::json!({ "name": null, "url": null, "profile": null, "policy": { "allow": ["Clipboard"] } }),
        ] {
            assert!(params(v).is_err());
        }
        // A client that says no_localhost false still gets it (the cap forces it).
        let got = check_create(
            &Caps::default(),
            &with(serde_json::json!({ "noLocalhost": false })),
            0,
        )
        .unwrap();
        assert!(got.policy.no_localhost);
        // --no-expire and a missing --allow-domain when required.
        assert_eq!(
            cap_of(
                check_create(
                    &Caps::default(),
                    &with(serde_json::json!({ "noExpire": true })),
                    0
                )
                .unwrap_err()
            ),
            "allow_no_expire"
        );
        let strict = Caps {
            require_allow_domain: true,
            ..Caps::default()
        };
        assert_eq!(
            cap_of(check_create(&strict, &base(), 0).unwrap_err()),
            "require_allow_domain"
        );
        assert!(check_create(
            &strict,
            &with(serde_json::json!({ "allowDomains": ["example.invalid"] })),
            0
        )
        .is_ok());
        // The file's own unknown fields stop the relay.
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("relay.toml");
        std::fs::write(&f, "[remote]\nallow_privat_network = true\n").unwrap();
        assert!(load_from(&f).is_err());
        std::fs::write(&f, "[other]\n").unwrap();
        assert!(load_from(&f).is_err());
        std::fs::write(&f, "[remote]\nallow_localhost = \"yes\"\n").unwrap();
        assert!(load_from(&f).is_err());
        assert_eq!(
            load_from(&d.path().join("none.toml")).unwrap(),
            Caps::default()
        );
    }

    #[test]
    fn cap_max_sessions() {
        let caps = Caps {
            max_sessions: 2,
            ..Caps::default()
        };
        assert!(check_create(&caps, &base(), 1).is_ok());
        assert_eq!(
            cap_of(check_create(&caps, &base(), 2).unwrap_err()),
            "max_sessions"
        );
    }

    #[test]
    fn origin_from_client_is_refused() {
        let mut p = base();
        p.origin = Some(pegboard_protocol::SessionOrigin {
            via: pegboard_protocol::OriginVia::Relay,
            device: "d_aaaaaaaaaaaaaaaa".into(),
            device_name: "someone else".into(),
        });
        assert_eq!(
            check_create(&Caps::default(), &p, 0).unwrap_err().code,
            codes::INVALID_PARAMS
        );
    }
}

#[cfg(test)]
mod prop {
    use super::*;
    use pegboard_core::sync::SyncCaps;
    use proptest::prelude::*;

    fn classes() -> impl Strategy<Value = Vec<ActionClass>> {
        proptest::sample::subsequence(ActionClass::ALL.to_vec(), 0..=ActionClass::ALL.len())
    }

    fn names() -> impl Strategy<Value = Vec<String>> {
        proptest::sample::subsequence(vec!["default".to_string(), "work".to_string()], 0..=2)
    }

    proptest! {
        /// The relay's caps with the synced ones are never wider than either (security
        /// review, minor).
        #[test]
        fn with_synced_is_never_wider(profiles in names(), deny in classes(),
                                      skip in proptest::sample::subsequence(
                                          vec![ActionClass::Upload, ActionClass::State], 0..=2),
                                      max in 0usize..10,
                                      sp in proptest::option::of(names()), sd in classes(),
                                      sm in proptest::option::of(0u32..10)) {
            let caps = Caps { profiles: profiles.clone(), deny: deny.clone(),
                              allow_skip_confirm: skip, max_sessions: max, ..Caps::default() };
            let s = SyncCaps { profiles: sp.clone(), deny: sd.clone(), max_sessions: sm };
            let out = with_synced(&caps, Some(&s));
            prop_assert!(out.profiles.iter().all(|p| profiles.contains(p)));
            if let Some(sp) = &sp { prop_assert!(out.profiles.iter().all(|p| sp.contains(p))); }
            prop_assert!(deny.iter().chain(sd.iter()).all(|d| out.deny.contains(d)));
            prop_assert!(out.allow_skip_confirm.iter().all(|a| caps.allow_skip_confirm.contains(a) && !out.deny.contains(a)));
            prop_assert!(out.max_sessions <= max);
            if let Some(m) = sm { prop_assert!(out.max_sessions <= m as usize); }
        }
    }
}

#[cfg(test)]
mod effective_tests {
    use super::*;
    use pegboard_core::sync::{SyncCaps, SyncedFile, SyncedSettings, SYNCED_RELAY_FILE};

    /// An unreadable synced file allows no new session, and what the relay knew before keeps
    /// narrowing its caps (security review C1).
    #[test]
    fn unreadable_settings_allow_no_session_and_keep_what_was_known() {
        let dir = tempfile::tempdir().unwrap();
        let caps = Caps::default();
        assert_eq!(effective(&caps, dir.path(), "r1"), caps);
        let mut last = SyncedSettings::new(1);
        last.relays.insert(
            "r1".into(),
            SyncCaps {
                profiles: None,
                deny: vec![ActionClass::Eval],
                max_sessions: Some(2),
            },
        );
        let f = SyncedFile::Unreadable {
            version: 2,
            last: Some(last),
        };
        std::fs::write(
            dir.path().join(SYNCED_RELAY_FILE),
            serde_json::to_vec(&f).unwrap(),
        )
        .unwrap();
        let got = effective(&caps, dir.path(), "r1");
        assert_eq!(got.max_sessions, 0);
        assert!(got.deny.contains(&ActionClass::Eval));
    }
}
