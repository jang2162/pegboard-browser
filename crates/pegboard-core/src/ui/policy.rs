//! The machine's own rules as the Pegboard page reads and writes them (phase 5 S17, "this
//! device"): the `[policy]` table of `<PEGBOARD_HOME>/config.toml` (`sync::LocalPolicy`).
//!
//! A write goes as `settings.set` does (`super::settings`): checked as the daemon reads the
//! file (`LocalPolicy::parse`), the file's other tables, keys and comments kept
//! (`toml_edit`), refused when the file changed since the page read it (`conflict`) or is a
//! symbolic link, and the file replaced at once. The synced settings still tighten what is
//! written here (S7): this table is only the machine's floor.

use pegboard_protocol::{ActionClass, RecordExtra};
use serde::Deserialize;
use serde_json::{json, Value};

use super::settings::{read, replace_file, replace_value, version_of};
use super::UiError;
use crate::paths::Paths;
use crate::sync::{LocalPolicy, MAX_LIST};

/// What the page sends: every value of the table.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PolicyEdit {
    pub deny: Vec<ActionClass>,
    pub never_skip_confirm: Vec<ActionClass>,
    pub force_no_localhost: bool,
    pub forbid_private_network: bool,
    pub forbid_clipboard: bool,
    pub require_allow_domain: bool,
    pub forbid_record_extras: Vec<RecordExtra>,
}

fn sorted<T: Copy + PartialEq + serde::Serialize>(v: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for x in v {
        if !out.contains(x) {
            out.push(*x);
        }
    }
    out.sort_by_key(|x| name_of(x));
    out
}

fn name_of<T: serde::Serialize>(x: &T) -> String {
    serde_json::to_value(x)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

impl PolicyEdit {
    fn policy(&self) -> Result<LocalPolicy, UiError> {
        if [self.deny.len(), self.never_skip_confirm.len()]
            .iter()
            .any(|n| *n > MAX_LIST)
        {
            return Err(UiError::bad_params("a list is too long"));
        }
        Ok(LocalPolicy {
            deny: sorted(&self.deny),
            never_skip_confirm: sorted(&self.never_skip_confirm),
            force_no_localhost: self.force_no_localhost,
            forbid_private_network: self.forbid_private_network,
            forbid_clipboard: self.forbid_clipboard,
            require_allow_domain: self.require_allow_domain,
            forbid_record_extras: sorted(&self.forbid_record_extras),
        })
    }
}

/// The table as the page shows it.
pub fn policy_json(p: &LocalPolicy) -> Value {
    json!({
        "deny": p.deny,
        "neverSkipConfirm": p.never_skip_confirm,
        "forceNoLocalhost": p.force_no_localhost,
        "forbidPrivateNetwork": p.forbid_private_network,
        "forbidClipboard": p.forbid_clipboard,
        "requireAllowDomain": p.require_allow_domain,
        "forbidRecordExtras": p.forbid_record_extras,
    })
}

/// `policy.local.get`: the file's `[policy]` and its version.
pub fn get(paths: &Paths) -> Result<(LocalPolicy, String), UiError> {
    let file = read(paths)?;
    let policy = match &file.text {
        None => LocalPolicy::default(),
        Some(text) => {
            LocalPolicy::parse(text).map_err(|e| UiError::internal(format!("config.toml: {e}")))?
        }
    };
    Ok((policy, file.version))
}

fn names<T: serde::Serialize>(v: &[T]) -> toml_edit::Value {
    let mut a = toml_edit::Array::new();
    for x in v {
        a.push(name_of(x));
    }
    a.into()
}

/// The file's text with `[policy]` set to `p`; everything else as it was. A key the file
/// does not have is written only when its value is not the default.
fn edited(text: Option<&str>, p: &LocalPolicy) -> Result<String, UiError> {
    let mut doc: toml_edit::DocumentMut = text
        .unwrap_or("")
        .parse()
        .map_err(|e| UiError::internal(format!("config.toml does not parse: {e}")))?;
    let table = doc
        .entry("policy")
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .ok_or_else(|| UiError::internal("config.toml: policy is not a table"))?;
    let values: [(&str, toml_edit::Value, bool); 7] = [
        ("deny", names(&p.deny), p.deny.is_empty()),
        (
            "never_skip_confirm",
            names(&p.never_skip_confirm),
            p.never_skip_confirm.is_empty(),
        ),
        (
            "force_no_localhost",
            p.force_no_localhost.into(),
            !p.force_no_localhost,
        ),
        (
            "forbid_private_network",
            p.forbid_private_network.into(),
            !p.forbid_private_network,
        ),
        (
            "forbid_clipboard",
            p.forbid_clipboard.into(),
            !p.forbid_clipboard,
        ),
        (
            "require_allow_domain",
            p.require_allow_domain.into(),
            !p.require_allow_domain,
        ),
        (
            "forbid_record_extras",
            names(&p.forbid_record_extras),
            p.forbid_record_extras.is_empty(),
        ),
    ];
    for (key, value, is_default) in values {
        match table.get_mut(key) {
            Some(item) => replace_value(item, value),
            None if is_default => {}
            None => {
                table.insert(key, toml_edit::Item::Value(value));
            }
        }
    }
    Ok(doc.to_string())
}

/// `policy.local.set`: checks `new` (`bad_params`), refuses a file that is no longer at
/// `expected_version` (`conflict`), writes it. The caller makes writes one at a time (with
/// `settings.set`: the same file).
pub fn set(
    paths: &Paths,
    new: &PolicyEdit,
    expected_version: &str,
) -> Result<(LocalPolicy, String), UiError> {
    let policy = new.policy()?;
    let file = read(paths)?;
    if file.version != expected_version {
        return Err(UiError::new(
            "conflict",
            "config.toml changed since the page read it",
        ));
    }
    let text = edited(file.text.as_deref(), &policy)?;
    // What is written must read back as this table (the daemon's own checks), and leave the
    // recording settings readable.
    match LocalPolicy::parse(&text) {
        Ok(back) if back == policy => {}
        Ok(_) => {
            return Err(UiError::internal(
                "the edited config.toml does not read back",
            ))
        }
        Err(e) => return Err(UiError::bad_params(e)),
    }
    if crate::recording::config::RecordingConfig::parse(&text).is_err() {
        return Err(UiError::internal(
            "the edited config.toml does not read back",
        ));
    }
    let conflict = || UiError::new("conflict", "config.toml changed since the page read it");
    replace_file(&paths.config, text.as_bytes(), || match read(paths) {
        Ok(now) if now.version == file.version => Ok(()),
        Ok(_) => Err(conflict()),
        Err(e) => Err(e),
    })?;
    Ok((policy, version_of(Some(&text))))
}

/// Writes the table and puts it in force (`apply`), both under `lock` (the lock of
/// `settings.set`).
pub async fn save(
    lock: &tokio::sync::Mutex<()>,
    paths: &Paths,
    new: PolicyEdit,
    expected: String,
    apply: impl FnOnce(),
) -> Result<(LocalPolicy, String), UiError> {
    let _one = lock.lock().await;
    let paths = paths.clone();
    let saved = tokio::task::spawn_blocking(move || set(&paths, &new, &expected))
        .await
        .map_err(|e| UiError::internal(e.to_string()))??;
    apply();
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::paths_in;

    const FILE: &str = "\
# mine
[recording]
max_age_days = 14 # two weeks

[policy]
# no eval here
deny = [\"eval\"] # really
";

    fn edit(deny: &[ActionClass], clipboard: bool) -> PolicyEdit {
        PolicyEdit {
            deny: deny.to_vec(),
            never_skip_confirm: vec![ActionClass::Upload],
            force_no_localhost: false,
            forbid_private_network: true,
            forbid_clipboard: clipboard,
            require_allow_domain: false,
            forbid_record_extras: vec![RecordExtra::Network],
        }
    }

    fn home() -> (tempfile::TempDir, Paths) {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        std::fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
        (tmp, paths)
    }

    #[test]
    fn policy_set_keeps_other_tables_and_comments() {
        let (_tmp, paths) = home();
        std::fs::write(&paths.config, FILE).unwrap();
        let (_, version) = get(&paths).unwrap();
        let (p, v2) = set(
            &paths,
            &edit(&[ActionClass::Eval, ActionClass::Clipboard], true),
            &version,
        )
        .unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert!(text.contains("# mine"), "{text}");
        assert!(text.contains("max_age_days = 14 # two weeks"), "{text}");
        assert!(text.contains("# no eval here"), "{text}");
        assert!(text.contains("# really"), "{text}");
        assert!(text.contains("forbid_clipboard = true"), "{text}");
        assert!(
            !text.contains("force_no_localhost"),
            "defaults add no line: {text}"
        );
        assert_eq!(LocalPolicy::parse(&text).unwrap(), p);
        assert_eq!(get(&paths).unwrap(), (p, v2));
    }

    #[test]
    fn policy_set_refuses_a_changed_file_and_bad_tables() {
        let (_tmp, paths) = home();
        std::fs::write(&paths.config, FILE).unwrap();
        let e = set(&paths, &edit(&[], false), "none").unwrap_err();
        assert_eq!(e.code, "conflict");
        let (_, version) = get(&paths).unwrap();
        let mut bad = edit(&[], false);
        bad.never_skip_confirm = vec![ActionClass::Click];
        assert_eq!(set(&paths, &bad, &version).unwrap_err().code, "bad_params");
        assert_eq!(std::fs::read_to_string(&paths.config).unwrap(), FILE);
        let text = r#"{"deny":[],"neverSkipConfirm":[],"forceNoLocalhost":false,
            "forbidPrivateNetwork":false,"forbidClipboard":false,"requireAllowDomain":false,
            "forbidRecordExtras":[],"allow":["eval"]}"#;
        assert!(serde_json::from_str::<PolicyEdit>(text).is_err());
    }

    #[test]
    fn policy_set_writes_no_file_through_a_link() {
        let (tmp, paths) = home();
        let elsewhere = tmp.path().join("elsewhere.toml");
        std::fs::write(&elsewhere, FILE).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &paths.config).unwrap();
        let e = set(&paths, &edit(&[], true), "x").unwrap_err();
        assert_eq!(e.code, "bad_params");
        assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), FILE);
    }
}
