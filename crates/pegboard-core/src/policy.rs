//! Session policy: which classes of command a session may run, and the profile-wide
//! settings that sessions sharing a profile must agree on.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

use pegboard_protocol::{codes, ActionClass, RpcError, SessionPolicy};

fn error(code: &str, message: impl Into<String>) -> RpcError {
    RpcError {
        code: code.to_string(),
        message: message.into(),
        data: None,
    }
}

fn invalid(message: impl Into<String>) -> RpcError {
    error(codes::INVALID_PARAMS, message)
}

/// What a class of command gets when the policy says nothing about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassDefault {
    Allow,
    /// A person is asked, command by command.
    Ask,
    Deny,
}

/// `upload` and `state` ask a person, `clipboard` is denied (it is set per profile, so one
/// command cannot be asked about), everything else is allowed.
pub fn class_default(class: ActionClass) -> ClassDefault {
    match class {
        ActionClass::Upload | ActionClass::State => ClassDefault::Ask,
        ActionClass::Clipboard => ClassDefault::Deny,
        _ => ClassDefault::Allow,
    }
}

/// What the policy says about one command.
#[derive(Debug)]
pub enum Verdict {
    Allow,
    /// Run it only if a person says yes.
    Ask,
    Deny(RpcError),
}

/// Judges a command of `class`. `deny` wins; then `allow`; then `granted` (the classes a
/// person allowed for the rest of the session, which only answer a question: they never
/// open a class that is denied by default); then the class's default.
pub fn judge_action(
    policy: &SessionPolicy,
    granted: &[ActionClass],
    class: ActionClass,
) -> Verdict {
    let name = class.as_str();
    if policy.deny.contains(&class) {
        return Verdict::Deny(error(
            codes::POLICY_DENIED,
            format!("the session's policy denies {name} commands (--deny {name})"),
        ));
    }
    if policy.allow.contains(&class) {
        return Verdict::Allow;
    }
    match class_default(class) {
        ClassDefault::Allow => Verdict::Allow,
        ClassDefault::Ask if granted.contains(&class) => Verdict::Allow,
        ClassDefault::Ask => Verdict::Ask,
        ClassDefault::Deny => Verdict::Deny(error(
            codes::POLICY_DENIED,
            format!(
                "the session's policy does not allow {name} commands; a person can allow it \
                 when creating the session with --allow {name}"
            ),
        )),
    }
}

/// Refuses a policy that contradicts itself or cannot mean what it says (`invalid_params`).
pub fn validate(policy: &SessionPolicy) -> Result<(), RpcError> {
    for class in &policy.allow {
        let name = class.as_str();
        if policy.deny.contains(class) {
            return Err(invalid(format!("{name} is both allowed and denied")));
        }
        if class_default(*class) == ClassDefault::Allow {
            return Err(invalid(format!(
                "--allow {name} has no effect: {name} commands are allowed by default \
                 (did you mean --deny?)"
            )));
        }
    }
    for class in &policy.deny {
        let name = class.as_str();
        if class_default(*class) == ClassDefault::Deny {
            return Err(invalid(format!(
                "--deny {name} has no effect: {name} commands are denied by default \
                 (did you mean --allow?)"
            )));
        }
    }
    for domain in &policy.allow_domains {
        if !is_host(domain) {
            return Err(invalid(format!(
                "{domain:?} is not a host name or IP address (no scheme, path, port or \
                 wildcard) for --allow-domain"
            )));
        }
    }
    match &policy.upload_dir {
        Some(_) if policy.deny.contains(&ActionClass::Upload) => {
            return Err(invalid(
                "--upload-dir has no use with --deny upload: the session uploads nothing",
            ));
        }
        Some(dir) => {
            let path = Path::new(dir);
            if !path.is_absolute() {
                return Err(invalid(format!(
                    "--upload-dir {dir:?} is not an absolute path"
                )));
            }
            if !path.is_dir() {
                return Err(invalid(format!(
                    "--upload-dir {dir:?} is not an existing directory"
                )));
            }
        }
        // An upload that asks nobody is bound to a folder.
        None if policy.allow.contains(&ActionClass::Upload) => {
            return Err(invalid(
                "--allow upload needs --upload-dir (without --allow, an upload asks a person)",
            ));
        }
        None => {}
    }
    Ok(())
}

/// Refuses an upload directory that is pegboard's home (where the sessions' files, the
/// recordings and the browser profile live), inside it, or contains it. Compared by real
/// path. It needs the home, so `SessionManager::create` (the server) does it, right after
/// `validate`.
pub fn check_upload_dir_outside_home(policy: &SessionPolicy, home: &Path) -> Result<(), RpcError> {
    let Some(dir) = policy.upload_dir.as_deref() else {
        return Ok(());
    };
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let (dir, home) = (real(Path::new(dir)), real(home));
    if dir.starts_with(&home) || home.starts_with(&dir) {
        return Err(invalid(
            "--upload-dir must not be pegboard's own data directory or contain it",
        ));
    }
    Ok(())
}

/// The policy as it is kept: domains lower-cased (IP literals in `IpAddr` form), sorted and
/// without duplicates; `allow`, `deny` and `record` without duplicates, in the order given.
pub fn normalized(policy: &SessionPolicy) -> SessionPolicy {
    let mut policy = policy.clone();
    policy.allow_domains = normalized_domains(&policy.allow_domains);
    dedup_keeping_order(&mut policy.allow);
    dedup_keeping_order(&mut policy.deny);
    dedup_keeping_order(&mut policy.record);
    policy
}

fn dedup_keeping_order<T: PartialEq + Copy>(classes: &mut Vec<T>) {
    let mut seen = Vec::new();
    classes.retain(|c| {
        let fresh = !seen.contains(c);
        seen.push(*c);
        fresh
    });
}

pub(crate) fn normalized_domains(domains: &[String]) -> Vec<String> {
    let mut list: Vec<String> = domains
        .iter()
        .map(|d| match d.parse::<IpAddr>() {
            Ok(ip) => ip.to_string(),
            Err(_) => d.to_ascii_lowercase(),
        })
        .collect();
    list.sort();
    list.dedup();
    list
}

/// An allow-list entry: an IP literal `std` parses (no brackets), or a DNS name. A name is
/// dot-separated labels of ASCII letters, digits and hyphens (punycode included), none empty
/// or starting or ending with a hyphen, at most 253 characters in all; its last label is not
/// all digits and does not start with `0x`, because resolvers and URL parsers read such names
/// as numbers (`1`, `127.1`, `2130706433`, `0x7f.0.0.1` are all 127.0.0.1 or near it).
pub(crate) fn is_host(s: &str) -> bool {
    if s.parse::<IpAddr>().is_ok() {
        return true;
    }
    let Some(last) = s.rsplit('.').next() else {
        return false;
    };
    !s.is_empty()
        && s.len() <= 253
        && !last.bytes().all(|b| b.is_ascii_digit())
        && !last.to_ascii_lowercase().starts_with("0x")
        && s.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// The address policy, which Chrome applies to a profile's service and shared workers
/// without telling which session they work for: sessions in one profile share one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressPins {
    /// Sorted, deduplicated, lower-case.
    pub allow_domains: Vec<String>,
    pub allow_private_network: bool,
    pub no_localhost: bool,
}

impl AddressPins {
    /// A policy that carries these address settings and nothing else.
    pub fn as_policy(&self) -> SessionPolicy {
        SessionPolicy {
            allow_domains: self.allow_domains.clone(),
            allow_private_network: self.allow_private_network,
            no_localhost: self.no_localhost,
            ..SessionPolicy::default()
        }
    }
}

impl std::fmt::Display for AddressPins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.allow_domains.is_empty() {
            write!(f, "no allow-list")?;
        } else {
            write!(f, "allow-domain {}", self.allow_domains.join(","))?;
        }
        if self.allow_private_network {
            write!(f, ", private network allowed")?;
        }
        if self.no_localhost {
            write!(f, ", localhost blocked")?;
        }
        Ok(())
    }
}

/// Settings Chrome enforces per profile (browser context) only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilePins {
    pub clipboard: bool,
    pub address: AddressPins,
}

pub fn pins_of(policy: &SessionPolicy) -> ProfilePins {
    ProfilePins {
        clipboard: policy.allow.contains(&ActionClass::Clipboard),
        address: AddressPins {
            allow_domains: normalized_domains(&policy.allow_domains),
            allow_private_network: policy.allow_private_network,
            no_localhost: policy.no_localhost,
        },
    }
}

type Pinned = HashMap<String, (ProfilePins, usize)>;

/// Profile name -> what it is pinned to and how many live sessions hold the pin.
#[derive(Debug, Clone, Default)]
pub struct PinTable {
    pinned: Arc<Mutex<Pinned>>,
}

impl PinTable {
    /// Joins the profile's pin (the first session sets it), or refuses with
    /// `profile_policy_conflict` when the profile is pinned to other values.
    pub fn acquire(&self, profile: &str, pins: ProfilePins) -> Result<PinGuard, RpcError> {
        let mut table = self.pinned.lock().unwrap();
        match table.get_mut(profile) {
            Some((held, count)) => {
                if *held != pins {
                    return Err(conflict(profile, held, &pins));
                }
                *count += 1;
            }
            None => {
                table.insert(profile.to_string(), (pins, 1));
            }
        }
        Ok(PinGuard {
            pinned: self.pinned.clone(),
            profile: profile.to_string(),
        })
    }

    /// The address policy the profile's sessions hold, or the default one when no session
    /// holds a pin (a tab left in the profile by a closed session).
    pub fn address_policy(&self, profile: &str) -> SessionPolicy {
        let table = self.pinned.lock().unwrap();
        match table.get(profile) {
            Some((pins, _)) => pins.address.as_policy(),
            None => SessionPolicy::default(),
        }
    }
}

impl PinTable {
    /// Whether the profile's sessions allow the clipboard, `None` when no session holds the
    /// profile.
    pub fn clipboard(&self, profile: &str) -> Option<bool> {
        let table = self.pinned.lock().unwrap();
        table.get(profile).map(|(pins, _)| pins.clipboard)
    }
}

fn conflict(profile: &str, held: &ProfilePins, wanted: &ProfilePins) -> RpcError {
    let mut items = Vec::new();
    if held.clipboard != wanted.clipboard {
        let value = if held.clipboard { "allowed" } else { "denied" };
        items.push(format!("clipboard (pinned to: {value})"));
    }
    if held.address != wanted.address {
        items.push(format!("address policy (pinned to: {})", held.address));
    }
    error(
        codes::PROFILE_POLICY_CONFLICT,
        format!(
            "profile {profile:?} is pinned by its open sessions to a different {}; settings \
             Chrome applies to a whole profile are set by its first session. Use another \
             profile (--profile) for this session",
            items.join(" and ")
        ),
    )
}

/// A session's hold on its profile's pin. Dropping it releases the hold; the pin clears
/// when the last one is gone.
#[derive(Debug)]
pub struct PinGuard {
    pinned: Arc<Mutex<Pinned>>,
    profile: String,
}

impl Drop for PinGuard {
    fn drop(&mut self) {
        let mut table = self.pinned.lock().unwrap();
        if let Some((_, count)) = table.get_mut(&self.profile) {
            *count -= 1;
            if *count == 0 {
                table.remove(&self.profile);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pegboard_protocol::{codes, ActionClass, SessionPolicy};

    fn policy(allow: &[ActionClass], deny: &[ActionClass]) -> SessionPolicy {
        SessionPolicy {
            allow: allow.to_vec(),
            deny: deny.to_vec(),
            ..SessionPolicy::default()
        }
    }

    fn domains(list: &[&str]) -> SessionPolicy {
        SessionPolicy {
            allow_domains: list.iter().map(|d| d.to_string()).collect(),
            ..SessionPolicy::default()
        }
    }

    fn ask(v: Verdict) -> bool {
        matches!(v, Verdict::Ask)
    }

    fn allowed(v: Verdict) -> bool {
        matches!(v, Verdict::Allow)
    }

    fn denial(v: Verdict) -> RpcError {
        match v {
            Verdict::Deny(e) => e,
            other => panic!("expected a denial, got {other:?}"),
        }
    }

    fn with_dir(allow: &[ActionClass], deny: &[ActionClass]) -> SessionPolicy {
        SessionPolicy {
            upload_dir: Some(std::env::temp_dir().display().to_string()),
            ..policy(allow, deny)
        }
    }

    #[test]
    fn defaults() {
        for c in ActionClass::ALL {
            let expect = match c {
                ActionClass::Upload | ActionClass::State => ClassDefault::Ask,
                ActionClass::Clipboard => ClassDefault::Deny,
                _ => ClassDefault::Allow,
            };
            assert_eq!(class_default(c), expect, "{c:?}");
        }
    }

    #[test]
    fn upload_and_state_ask_by_default() {
        let p = SessionPolicy::default();
        assert!(ask(judge_action(&p, &[], ActionClass::Upload)));
        assert!(ask(judge_action(&p, &[], ActionClass::State)));
        let e = denial(judge_action(&p, &[], ActionClass::Clipboard));
        assert_eq!(e.code, codes::POLICY_DENIED);
        assert!(allowed(judge_action(&p, &[], ActionClass::Eval)));
        assert!(allowed(judge_action(&p, &[], ActionClass::Navigate)));
    }

    #[test]
    fn allow_and_deny_skip_the_question() {
        let p = policy(&[ActionClass::State], &[ActionClass::Upload]);
        assert!(allowed(judge_action(&p, &[], ActionClass::State)));
        let e = denial(judge_action(&p, &[], ActionClass::Upload));
        assert_eq!(e.code, codes::POLICY_DENIED);
        assert_eq!(
            e.message,
            "the session's policy denies upload commands (--deny upload)"
        );
    }

    #[test]
    fn allow_and_deny_change_one_class_only() {
        let p = policy(&[ActionClass::State], &[ActionClass::Eval]);
        for c in ActionClass::ALL {
            let v = judge_action(&p, &[], c);
            match c {
                ActionClass::State => assert!(allowed(v), "{c:?}"),
                ActionClass::Eval => assert!(matches!(v, Verdict::Deny(_)), "{c:?}"),
                ActionClass::Upload => assert!(ask(v), "{c:?}"),
                ActionClass::Clipboard => assert!(matches!(v, Verdict::Deny(_)), "{c:?}"),
                _ => assert!(allowed(v), "{c:?}"),
            }
        }
    }

    #[test]
    fn a_grant_turns_ask_into_allow_for_that_class_only() {
        let p = SessionPolicy::default();
        let granted = [ActionClass::State];
        assert!(allowed(judge_action(&p, &granted, ActionClass::State)));
        assert!(ask(judge_action(&p, &granted, ActionClass::Upload)));
        // Only a question can be answered for the session: a grant does not open a class
        // that is denied by default (the clipboard is pinned per profile).
        let e = denial(judge_action(
            &p,
            &[ActionClass::Clipboard],
            ActionClass::Clipboard,
        ));
        assert_eq!(e.code, codes::POLICY_DENIED);
    }

    #[test]
    fn a_grant_does_not_beat_deny() {
        let p = policy(&[], &[ActionClass::State]);
        let e = denial(judge_action(&p, &[ActionClass::State], ActionClass::State));
        assert_eq!(e.code, codes::POLICY_DENIED);
    }

    #[test]
    fn denial_messages() {
        let e = denial(judge_action(
            &SessionPolicy::default(),
            &[],
            ActionClass::Clipboard,
        ));
        assert_eq!(e.code, codes::POLICY_DENIED);
        assert_eq!(
            e.message,
            "the session's policy does not allow clipboard commands; a person can allow it \
             when creating the session with --allow clipboard"
        );
        let e = denial(judge_action(
            &policy(&[], &[ActionClass::Eval]),
            &[],
            ActionClass::Eval,
        ));
        assert_eq!(e.code, codes::POLICY_DENIED);
        assert_eq!(
            e.message,
            "the session's policy denies eval commands (--deny eval)"
        );
    }

    #[test]
    fn deny_upload_and_deny_state_are_valid_now() {
        assert!(validate(&policy(&[], &[ActionClass::Upload])).is_ok());
        assert!(validate(&policy(&[], &[ActionClass::State])).is_ok());
        assert!(validate(&policy(&[], &[ActionClass::Upload, ActionClass::State])).is_ok());
    }

    #[test]
    fn deny_clipboard_and_allow_eval_still_have_no_effect() {
        let e = validate(&policy(&[], &[ActionClass::Clipboard])).unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        assert_eq!(
            e.message,
            "--deny clipboard has no effect: clipboard commands are denied by default \
             (did you mean --allow?)"
        );
        let e = validate(&policy(&[ActionClass::Eval], &[])).unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        assert_eq!(
            e.message,
            "--allow eval has no effect: eval commands are allowed by default \
             (did you mean --deny?)"
        );
    }

    #[test]
    fn upload_dir_without_allow_upload_is_valid() {
        // Asking, bound to the folder.
        assert!(validate(&with_dir(&[], &[])).is_ok());
        assert!(validate(&with_dir(&[], &[ActionClass::State])).is_ok());
        // It is still checked.
        for d in ["relative/dir", "/no/such/pegboard-dir", "/etc/hosts"] {
            let p = SessionPolicy {
                upload_dir: Some(d.into()),
                ..SessionPolicy::default()
            };
            let e = validate(&p).unwrap_err();
            assert_eq!(e.code, codes::INVALID_PARAMS, "{d}");
        }
    }

    #[test]
    fn allow_upload_still_needs_upload_dir() {
        let e = validate(&policy(&[ActionClass::Upload], &[])).unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        assert_eq!(
            e.message,
            "--allow upload needs --upload-dir (without --allow, an upload asks a person)"
        );
        assert!(validate(&with_dir(&[ActionClass::Upload], &[])).is_ok());
    }

    #[test]
    fn upload_dir_with_deny_upload_is_refused() {
        let e = validate(&with_dir(&[], &[ActionClass::Upload])).unwrap_err();
        assert_eq!(e.code, codes::INVALID_PARAMS);
        assert!(e.message.contains("--deny upload"), "{}", e.message);
        assert!(e.message.contains("--upload-dir"), "{}", e.message);
    }

    #[test]
    fn validate_accepts_sensible_policies() {
        assert!(validate(&SessionPolicy::default()).is_ok());
        assert!(validate(&policy(&[ActionClass::State], &[ActionClass::Eval])).is_ok());
        assert!(validate(&policy(&[ActionClass::Clipboard], &[ActionClass::Download])).is_ok());
        assert!(validate(&domains(&["a.test", "Sub.B.Test", "10.0.0.1", "::1"])).is_ok());
        let dir = std::env::temp_dir().display().to_string();
        let upload = SessionPolicy {
            allow: vec![ActionClass::Upload],
            upload_dir: Some(dir),
            ..SessionPolicy::default()
        };
        assert!(validate(&upload).is_ok());
    }

    #[test]
    fn the_upload_dir_stays_out_of_the_home() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let home = root.join("home");
        let other = root.join("other");
        let inside = home.join("sessions");
        for d in [&home, &other, &inside] {
            std::fs::create_dir_all(d).unwrap();
        }
        let link = root.join("link-to-home");
        std::os::unix::fs::symlink(&home, &link).unwrap();
        let with = |d: &Path| SessionPolicy {
            allow: vec![ActionClass::Upload],
            upload_dir: Some(d.display().to_string()),
            ..SessionPolicy::default()
        };
        assert!(check_upload_dir_outside_home(&with(&other), &home).is_ok());
        assert!(check_upload_dir_outside_home(&SessionPolicy::default(), &home).is_ok());
        // The home itself, inside it, containing it, and a link to it.
        for bad in [&home, &inside, root, &link] {
            let e = check_upload_dir_outside_home(&with(bad), &home).unwrap_err();
            assert_eq!(e.code, codes::INVALID_PARAMS, "{bad:?}");
            assert_eq!(
                e.message,
                "--upload-dir must not be pegboard's own data directory or contain it"
            );
        }
        // A sibling whose name starts like the home's is outside it.
        let sibling = root.join("home2");
        std::fs::create_dir(&sibling).unwrap();
        assert!(check_upload_dir_outside_home(&with(&sibling), &home).is_ok());
    }

    #[test]
    fn validate_rejects_contradictions() {
        let bad = |p: SessionPolicy| {
            let e = validate(&p).expect_err(&format!("{p:?} was accepted"));
            assert_eq!(e.code, codes::INVALID_PARAMS, "{p:?}");
        };
        bad(policy(&[ActionClass::State], &[ActionClass::State]));
        bad(policy(&[ActionClass::Navigate], &[]));
        bad(policy(&[], &[ActionClass::Clipboard]));
        // allow upload without upload_dir; upload_dir with deny upload
        bad(policy(&[ActionClass::Upload], &[]));
        bad(with_dir(&[], &[ActionClass::Upload]));
        // upload_dir must be an absolute, existing directory
        for d in ["relative/dir", "/no/such/pegboard-dir", "/etc/hosts"] {
            bad(SessionPolicy {
                allow: vec![ActionClass::Upload],
                upload_dir: Some(d.into()),
                ..SessionPolicy::default()
            });
        }
        for d in [
            "https://a.test",
            "a.test/x",
            "*.a.test",
            "a.test:80",
            "",
            "a b",
            "user@a.test",
        ] {
            bad(domains(&[d]));
        }
    }

    #[test]
    fn host_rules() {
        for ok in [
            "a.test",
            "xn--bcher-kva.example",
            "localhost",
            "10.0.0.1",
            "::1",
            "0:0:0:0:0:0:0:1",
            "A.Test",
        ] {
            assert!(validate(&domains(&[ok])).is_ok(), "{ok:?} was refused");
        }
        for bad in [
            "1",
            "127.1",
            "2130706433",
            "0x7f.0.0.1",
            "a.0x1",
            "a.test.",
            "-a.test",
            "a-.test",
            "a..test",
            "[::1]",
            "a.test:80",
            "https://a.test",
            "*.a.test",
            "bücher.example",
            "",
        ] {
            let e = validate(&domains(&[bad])).expect_err(&format!("{bad:?} was accepted"));
            assert_eq!(e.code, codes::INVALID_PARAMS, "{bad:?}");
        }
        assert_eq!(
            normalized(&domains(&["0:0:0:0:0:0:0:1"])).allow_domains,
            ["::1"]
        );
        assert_eq!(
            pins_of(&domains(&["0:0:0:0:0:0:0:1"])),
            pins_of(&domains(&["::1"]))
        );
        assert!(validate(&domains(&[&"a".repeat(64)])).is_err());
        assert!(validate(&domains(&[&format!("{}.test", "a.".repeat(130))])).is_err());
    }

    /// The page writes an agent's `--allow-domain` by the same rule (hosts.ts), on these.
    #[test]
    fn the_page_and_the_policy_take_the_same_hosts() {
        let hosts: serde_json::Value =
            serde_json::from_str(include_str!("../../../browser/webui/test/hosts.json")).unwrap();
        for (list, takes) in [("ok", true), ("bad", false)] {
            let all = hosts[list].as_array().unwrap();
            assert!(all.len() > 15);
            for h in all {
                let h = h.as_str().unwrap();
                assert_eq!(is_host(h), takes, "{h:?}");
            }
        }
    }

    #[test]
    fn normalized_dedups_classes_in_order() {
        let p = normalized(&policy(
            &[
                ActionClass::State,
                ActionClass::Clipboard,
                ActionClass::State,
            ],
            &[ActionClass::Eval, ActionClass::Eval, ActionClass::Download],
        ));
        assert_eq!(p.allow, [ActionClass::State, ActionClass::Clipboard]);
        assert_eq!(p.deny, [ActionClass::Eval, ActionClass::Download]);
    }

    #[test]
    fn normalized_lowers_sorts_and_dedups_domains() {
        let p = normalized(&domains(&["B.test", "a.test", "b.TEST"]));
        assert_eq!(p.allow_domains, ["a.test", "b.test"]);
    }

    fn pins(clipboard: bool, allow: &[&str], private: bool, no_localhost: bool) -> ProfilePins {
        ProfilePins {
            clipboard,
            address: AddressPins {
                allow_domains: allow.iter().map(|d| d.to_string()).collect(),
                allow_private_network: private,
                no_localhost,
            },
        }
    }

    #[test]
    fn pins_of_reads_the_pinned_items() {
        assert_eq!(
            pins_of(&SessionPolicy::default()),
            pins(false, &[], false, false)
        );
        let p = SessionPolicy {
            allow: vec![ActionClass::Clipboard],
            allow_domains: vec!["B.test".into(), "a.test".into(), "b.test".into()],
            allow_private_network: true,
            no_localhost: true,
            ..SessionPolicy::default()
        };
        assert_eq!(pins_of(&p), pins(true, &["a.test", "b.test"], true, true));
        // Unrelated fields do not pin anything.
        let q = SessionPolicy {
            deny: vec![ActionClass::Eval],
            no_expire: true,
            ..SessionPolicy::default()
        };
        assert_eq!(pins_of(&q), pins_of(&SessionPolicy::default()));
    }

    #[test]
    fn record_is_deduplicated_and_not_pinned() {
        use pegboard_protocol::RecordExtra::{Console, Network};
        let p = SessionPolicy {
            record: vec![Console, Network, Console, Network],
            ..SessionPolicy::default()
        };
        assert_eq!(normalized(&p).record, vec![Console, Network]);
        // Two sessions of one profile may record differently.
        assert_eq!(pins_of(&p), pins_of(&SessionPolicy::default()));
        let table = PinTable::default();
        let _a = table.acquire("p", pins_of(&p)).unwrap();
        assert!(table
            .acquire("p", pins_of(&SessionPolicy::default()))
            .is_ok());
        // Unknown names are refused on the wire.
        assert!(serde_json::from_value::<SessionPolicy>(
            serde_json::json!({ "record": ["video"] })
        )
        .is_err());
        let v = serde_json::to_value(normalized(&p)).unwrap();
        assert_eq!(v["record"], serde_json::json!(["console", "network"]));
    }

    #[test]
    fn pins_conflict_and_release() {
        let table = PinTable::default();
        let a = pins(false, &[], false, false);
        let b = pins(true, &[], false, false);
        let g1 = table.acquire("p", a.clone()).unwrap();
        let g2 = table.acquire("p", a.clone()).unwrap();
        let e = table.acquire("p", b.clone()).unwrap_err();
        assert_eq!(e.code, codes::PROFILE_POLICY_CONFLICT);
        assert!(e.message.contains("clipboard"), "{}", e.message);
        assert!(e.message.contains("denied"), "{}", e.message);
        assert!(e.message.contains("--profile"), "{}", e.message);
        // Another profile is independent.
        let other = table.acquire("q", b.clone()).unwrap();
        drop(g1);
        assert!(
            table.acquire("p", b.clone()).is_err(),
            "one session still holds it"
        );
        drop(g2);
        let g3 = table.acquire("p", b.clone()).unwrap();
        drop((other, g3));
        assert!(table.acquire("p", a).is_ok());
    }

    #[test]
    fn the_guard_reads_the_address_policy_a_profile_is_pinned_to() {
        let table = PinTable::default();
        assert_eq!(table.address_policy("p"), SessionPolicy::default());
        let g = table
            .acquire("p", pins(true, &["a.test"], true, true))
            .unwrap();
        let p = table.address_policy("p");
        assert_eq!(p.allow_domains, ["a.test"]);
        assert!(p.allow_private_network && p.no_localhost);
        // Only the address settings: nothing else is carried.
        assert!(p.allow.is_empty() && p.deny.is_empty() && p.upload_dir.is_none());
        assert_eq!(table.address_policy("q"), SessionPolicy::default());
        drop(g);
        assert_eq!(table.address_policy("p"), SessionPolicy::default());
    }

    #[test]
    fn address_conflict_names_the_item_and_its_value() {
        let table = PinTable::default();
        let _g = table
            .acquire("p", pins(false, &["a.test"], false, false))
            .unwrap();
        let e = table
            .acquire("p", pins(false, &[], false, false))
            .unwrap_err();
        assert_eq!(e.code, codes::PROFILE_POLICY_CONFLICT);
        assert!(e.message.contains("address policy"), "{}", e.message);
        assert!(!e.message.contains("clipboard"), "{}", e.message);
        assert!(e.message.contains("a.test"), "{}", e.message);
        // both differ: both named
        let e = table
            .acquire("p", pins(true, &[], true, false))
            .unwrap_err();
        assert!(e.message.contains("clipboard") && e.message.contains("address policy"));
    }

    #[test]
    fn a_pin_is_released_when_the_record_holding_it_goes() {
        // The session record owns its guard, so removing the record (close, discard of a
        // failed create, shutdown) is what releases the pin. Same shape as `session.rs`.
        struct Record {
            _pin: PinGuard,
        }
        let table = PinTable::default();
        let a = pins(false, &[], false, false);
        let b = pins(true, &[], false, false);
        let mut records = HashMap::new();
        records.insert(
            1,
            Record {
                _pin: table.acquire("p", a.clone()).unwrap(),
            },
        );
        records.insert(
            2,
            Record {
                _pin: table.acquire("p", a).unwrap(),
            },
        );
        assert!(table.acquire("p", b.clone()).is_err());
        records.remove(&1);
        assert!(table.acquire("p", b.clone()).is_err());
        records.remove(&2);
        assert!(table.acquire("p", b).is_ok());
    }

    #[test]
    fn the_guard_reads_whether_a_profile_allows_the_clipboard() {
        let table = PinTable::default();
        assert_eq!(table.clipboard("p"), None);
        let denied = table.acquire("p", pins(false, &[], false, false)).unwrap();
        let allowed = table.acquire("q", pins(true, &[], false, false)).unwrap();
        assert_eq!(table.clipboard("p"), Some(false));
        assert_eq!(table.clipboard("q"), Some(true));
        drop(denied);
        drop(allowed);
        assert_eq!(table.clipboard("p"), None);
        assert_eq!(table.clipboard("q"), None);
    }

    #[test]
    fn a_failed_acquire_holds_nothing() {
        let table = PinTable::default();
        let a = pins(false, &[], false, false);
        let b = pins(true, &[], false, false);
        let g = table.acquire("p", a).unwrap();
        for _ in 0..3 {
            assert!(table.acquire("p", b.clone()).is_err());
        }
        drop(g);
        assert!(table.acquire("p", b).is_ok());
    }
}
