//! The recording settings as the Pegboard page reads and writes them: the `[recording]`
//! table of `<PEGBOARD_HOME>/config.toml`.
//!
//! A write is checked as the file is at start (`RecordingConfig::checked`), keeps the
//! file's other tables, keys and comments (`toml_edit`), is refused when the file changed
//! since the page read it (`version`) or is a symbolic link, and replaces the file at once
//! (a new owner-only file renamed over it).

use std::hash::{Hash, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};

use super::UiError;
use crate::paths::Paths;
use crate::recording::config::RecordingConfig;
use crate::recording::replay::model::open_regular;

/// Largest config file read.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// What the page sends: every value of the table (the page shows them all).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordingSettings {
    pub max_age_days: u32,
    pub max_total_gb: f64,
    pub max_per_recording_gb: f64,
    pub screen_off_domains: Vec<String>,
}

impl RecordingSettings {
    fn checked(&self) -> Result<RecordingConfig, UiError> {
        RecordingConfig {
            max_age_days: self.max_age_days,
            max_total_gb: self.max_total_gb,
            max_per_recording_gb: self.max_per_recording_gb,
            screen_off_domains: self.screen_off_domains.clone(),
        }
        .checked()
        .map_err(UiError::bad_params)
    }
}

/// The file as it is now: its text (`None`: there is none) and its version.
pub struct SettingsFile {
    pub text: Option<String>,
    pub version: String,
}

/// The version the page sends back with a write: the file's length and a hash of its bytes
/// (`none` without a file). It only tells whether the file changed since it was read.
pub fn version_of(text: Option<&str>) -> String {
    match text {
        None => "none".to_string(),
        Some(t) => {
            // SipHash with fixed keys: the same text has the same version in every run.
            #[allow(deprecated)]
            let mut h = std::hash::SipHasher::new();
            t.hash(&mut h);
            format!("{}-{:016x}", t.len(), h.finish())
        }
    }
}

fn link_refused() -> UiError {
    UiError::bad_params(
        "config.toml is a symbolic link: Pegboard does not write through it (edit the file by hand)",
    )
}

/// Reads `paths.config` (never through a symbolic link).
pub fn read(paths: &Paths) -> Result<SettingsFile, UiError> {
    let path = &paths.config;
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => return Err(link_refused()),
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Ok(SettingsFile {
                text: None,
                version: version_of(None),
            })
        }
        Err(e) => return Err(UiError::internal(format!("config.toml: {e}"))),
    }
    let file = open_regular(path).map_err(|e| UiError::internal(format!("config.toml: {e}")))?;
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|e| UiError::internal(format!("config.toml: {e}")))?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(UiError::internal("config.toml is too large"));
    }
    let version = version_of(Some(&text));
    Ok(SettingsFile {
        text: Some(text),
        version,
    })
}

/// The table as the page shows it.
pub fn recording_json(c: &RecordingConfig) -> Value {
    json!({
        "maxAgeDays": c.max_age_days,
        "maxTotalGb": c.max_total_gb,
        "maxPerRecordingGb": c.max_per_recording_gb,
        "screenOffDomains": c.screen_off_domains,
    })
}

/// `settings.get`: the file's `[recording]` values and its version.
pub fn get(paths: &Paths) -> Result<(RecordingConfig, String), UiError> {
    let file = read(paths)?;
    let config = match &file.text {
        None => RecordingConfig::default(),
        Some(text) => RecordingConfig::parse(text)
            .map_err(|e| UiError::internal(format!("config.toml: {e}")))?,
    };
    Ok((config, file.version))
}

/// Puts `value` where `item` was, keeping the comment after it on its line.
pub(super) fn replace_value(item: &mut toml_edit::Item, mut value: toml_edit::Value) {
    if let Some(old) = item.as_value() {
        *value.decor_mut() = old.decor().clone();
    }
    *item = toml_edit::Item::Value(value);
}

/// The file's text with `[recording]` set to `c`; everything else as it was. A key the file
/// does not have is written only when its value is not the default (a save adds no lines
/// that change nothing).
fn edited(text: Option<&str>, c: &RecordingConfig) -> Result<String, UiError> {
    let mut doc: toml_edit::DocumentMut = text
        .unwrap_or("")
        .parse()
        .map_err(|e| UiError::internal(format!("config.toml does not parse: {e}")))?;
    let table = doc
        .entry("recording")
        .or_insert_with(toml_edit::table)
        .as_table_like_mut()
        .ok_or_else(|| UiError::internal("config.toml: recording is not a table"))?;
    let mut domains = toml_edit::Array::new();
    for d in &c.screen_off_domains {
        domains.push(d.as_str());
    }
    let d = RecordingConfig::default();
    let values: [(&str, toml_edit::Value, bool); 4] = [
        (
            "max_age_days",
            i64::from(c.max_age_days).into(),
            c.max_age_days == d.max_age_days,
        ),
        (
            "max_total_gb",
            c.max_total_gb.into(),
            c.max_total_gb == d.max_total_gb,
        ),
        (
            "max_per_recording_gb",
            c.max_per_recording_gb.into(),
            c.max_per_recording_gb == d.max_per_recording_gb,
        ),
        (
            "screen_off_domains",
            domains.into(),
            c.screen_off_domains == d.screen_off_domains,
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

/// Writes `bytes` to `path` as a new owner-only file renamed over it (a reader sees the old
/// file or the new one, never a part), then makes the rename durable (the directory is
/// synced). `still_ours` is asked right before the rename (the file is unchanged since it
/// was read); its error leaves the file alone. A hand edit landing between that look and
/// the rename itself is lost (a window of a few system calls; Pegboard's own writes are one
/// at a time, `save`).
pub(super) fn replace_file(
    path: &Path,
    bytes: &[u8],
    still_ours: impl FnOnce() -> Result<(), UiError>,
) -> Result<(), UiError> {
    let io = |e: std::io::Error| UiError::internal(format!("writing config.toml: {e}"));
    let dir = path
        .parent()
        .ok_or_else(|| io(std::io::Error::other("no directory")))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| io(std::io::Error::other("no file name")))?;
    let tmp = dir.join(format!(".{name}.{}.tmp", random_hex()));
    let result = (|| {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&tmp)
            .map_err(io)?;
        f.write_all(bytes).map_err(io)?;
        f.sync_all().map_err(io)?;
        still_ours()?;
        std::fs::rename(&tmp, path).map_err(io)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return result;
    }
    // The rename itself survives a crash once the directory is synced (best effort).
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

fn random_hex() -> String {
    use rand::RngCore;
    let mut b = [0u8; 8];
    rand::rngs::OsRng.fill_bytes(&mut b);
    data_encoding::HEXLOWER.encode(&b)
}

/// `settings.set`: checks `new` (`bad_params`), refuses a file that is no longer at
/// `expected_version` (`conflict`), writes it. The new settings and the file's new version.
/// The caller makes writes one at a time.
pub fn set(
    paths: &Paths,
    new: &RecordingSettings,
    expected_version: &str,
) -> Result<(RecordingConfig, String), UiError> {
    let config = new.checked()?;
    let file = read(paths)?;
    if file.version != expected_version {
        return Err(UiError::new(
            "conflict",
            "config.toml changed since the page read it",
        ));
    }
    let text = edited(file.text.as_deref(), &config)?;
    // What is written must read back as these settings (and leave the file valid).
    match RecordingConfig::parse(&text) {
        Ok(back) if back == config => {}
        _ => {
            return Err(UiError::internal(
                "the edited config.toml does not read back",
            ))
        }
    }
    let conflict = || UiError::new("conflict", "config.toml changed since the page read it");
    replace_file(&paths.config, text.as_bytes(), || {
        // Looked at again right before the rename.
        match read(paths) {
            Ok(now) if now.version == file.version => Ok(()),
            Ok(_) => Err(conflict()),
            Err(e) => Err(e),
        }
    })?;
    Ok((config, version_of(Some(&text))))
}

/// Writes the settings and puts them in force (`apply`), both under `lock`, so two saves
/// never leave the file saying one thing and the settings in force another. `expected`:
/// the version the page read; `None` takes the file as it is now (the test hook).
pub async fn save(
    lock: &tokio::sync::Mutex<()>,
    paths: &Paths,
    new: RecordingSettings,
    expected: Option<String>,
    apply: impl FnOnce(RecordingConfig),
) -> Result<(RecordingConfig, String), UiError> {
    let _one = lock.lock().await;
    let paths = paths.clone();
    let saved = tokio::task::spawn_blocking(move || {
        let expected = match expected {
            Some(v) => v,
            None => read(&paths)?.version,
        };
        set(&paths, &new, &expected)
    })
    .await
    .map_err(|e| UiError::internal(e.to_string()))??;
    apply(saved.0.clone());
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::paths::paths_in;

    fn settings(days: u32, domains: &[&str]) -> RecordingSettings {
        RecordingSettings {
            max_age_days: days,
            max_total_gb: 2.5,
            max_per_recording_gb: 0.5,
            screen_off_domains: domains.iter().map(|d| d.to_string()).collect(),
        }
    }

    const FILE: &str = "\
# my settings
[browser]
kind = \"fork\"   # the app

[recording]
# keep two weeks
max_age_days = 14 # days
screen_off_domains = [\"bank.test\"]
";

    #[test]
    fn settings_set_keeps_other_tables_and_comments() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        std::fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
        std::fs::write(&paths.config, FILE).unwrap();
        let (_, version) = get(&paths).unwrap();
        let (config, new_version) =
            set(&paths, &settings(3, &["Mail.Test", "bank.test"]), &version).unwrap();
        assert_eq!(config.screen_off_domains, ["bank.test", "mail.test"]);
        let text = std::fs::read_to_string(&paths.config).unwrap();
        for kept in [
            "# my settings",
            "[browser]",
            "kind = \"fork\"   # the app",
            "# keep two weeks",
            "max_age_days = 3 # days",
        ] {
            assert!(text.contains(kept), "{kept:?} in\n{text}");
        }
        // The browser table stays first, the recording keys in their order.
        assert!(text.find("[browser]").unwrap() < text.find("[recording]").unwrap());
        assert!(text.find("max_age_days").unwrap() < text.find("screen_off_domains").unwrap());
        assert_eq!(RecordingConfig::parse(&text).unwrap(), config);
        assert_eq!(new_version, version_of(Some(&text)));
        assert_eq!(get(&paths).unwrap(), (config, new_version));
        // Without a file: one with the table.
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        std::fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
        let (config, _) = set(&paths, &settings(30, &[]), "none").unwrap();
        let text = std::fs::read_to_string(&paths.config).unwrap();
        assert_eq!(RecordingConfig::parse(&text).unwrap(), config);
        assert_eq!(config.max_age_days, 30);
    }

    /// A save writes the keys the file has and the ones that differ from the default; it
    /// adds no line for a default value (3-3 manual check 10).
    #[test]
    fn a_save_adds_no_default_lines() {
        let text = "[recording]\nscreen_off_domains = [\"localhost\"]\n";
        let out = edited(
            Some(text),
            &RecordingConfig {
                screen_off_domains: vec!["localhost".into(), "a.test".into()],
                ..RecordingConfig::default()
            },
        )
        .unwrap();
        assert_eq!(
            out,
            "[recording]\nscreen_off_domains = [\"localhost\", \"a.test\"]\n"
        );
        let out = edited(
            Some(text),
            &RecordingConfig {
                max_age_days: 7,
                screen_off_domains: vec!["localhost".into()],
                ..RecordingConfig::default()
            },
        )
        .unwrap();
        assert!(out.contains("max_age_days = 7"), "{out}");
        assert!(!out.contains("max_total_gb"), "{out}");
    }

    #[test]
    fn settings_set_refuses_a_changed_file() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        std::fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
        std::fs::write(&paths.config, FILE).unwrap();
        let (_, version) = get(&paths).unwrap();
        let edited_by_hand = FILE.replace("14", "15");
        std::fs::write(&paths.config, &edited_by_hand).unwrap();
        let e = set(&paths, &settings(3, &[]), &version).unwrap_err();
        assert_eq!(e.code, "conflict");
        assert_eq!(
            std::fs::read_to_string(&paths.config).unwrap(),
            edited_by_hand
        );
        // A file that appeared since the page read "none".
        let e = set(&paths, &settings(3, &[]), "none").unwrap_err();
        assert_eq!(e.code, "conflict");
        // A file that was there and is gone.
        std::fs::remove_file(&paths.config).unwrap();
        let e = set(&paths, &settings(3, &[]), &version).unwrap_err();
        assert_eq!(e.code, "conflict");
        assert!(!paths.config.exists());
    }

    #[test]
    fn settings_set_checks_like_startup() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        std::fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
        let bad = [
            settings(0, &[]),
            settings(3651, &[]),
            RecordingSettings {
                max_total_gb: -1.0,
                ..settings(3, &[])
            },
            RecordingSettings {
                max_per_recording_gb: f64::NAN,
                ..settings(3, &[])
            },
            settings(3, &["https://bank.test/"]),
            settings(3, &["*.bank.test"]),
            settings(3, &["bank.test:443"]),
            settings(3, &[""]),
        ];
        for s in bad {
            let e = set(&paths, &s, "none").unwrap_err();
            assert_eq!(e.code, "bad_params", "{s:?}");
            // The same words as a file with these values gets at start.
            let file = format!(
                "[recording]\nmax_age_days = {}\nmax_total_gb = {:?}\nmax_per_recording_gb = {:?}\nscreen_off_domains = {:?}\n",
                s.max_age_days, s.max_total_gb, s.max_per_recording_gb, s.screen_off_domains
            )
            .replace("NaN", "nan");
            if let Err(startup) = RecordingConfig::parse(&file) {
                assert_eq!(e.message, startup, "{s:?}");
            }
            assert!(!paths.config.exists());
        }
        // Unknown or missing fields are refused by the page's request itself.
        assert!(serde_json::from_value::<RecordingSettings>(json!({
            "maxAgeDays": 3, "maxTotalGb": 1.0, "maxPerRecordingGb": 1.0,
            "screenOffDomains": [], "record": "all"
        }))
        .is_err());
        assert!(serde_json::from_value::<RecordingSettings>(json!({ "maxAgeDays": 3 })).is_err());
    }

    /// A change landing after the file was read and before the rename: refused, the
    /// change kept.
    #[test]
    fn a_change_right_before_the_rename_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.toml");
        std::fs::write(&path, FILE).unwrap();
        let e = replace_file(&path, b"new", || {
            std::fs::write(&path, "edited").unwrap();
            Err(UiError::new("conflict", "changed"))
        })
        .unwrap_err();
        assert_eq!(e.code, "conflict");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "edited");
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    /// Concurrent saves: the settings in force are always the file's.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_saves_leave_the_file_and_the_settings_in_force_alike() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        std::fs::create_dir_all(paths.config.parent().unwrap()).unwrap();
        let lock = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let live = crate::recording::config::LiveConfig::new(RecordingConfig::default());
        let mut saves = Vec::new();
        for days in 1..=24u32 {
            let (lock, paths, live) = (lock.clone(), paths.clone(), live.clone());
            saves.push(tokio::spawn(async move {
                save(&lock, &paths, settings(days, &[]), None, |c| {
                    // A slow apply: an unlocked one would let a later write pass it.
                    std::thread::sleep(std::time::Duration::from_millis(u64::from(days % 5)));
                    live.set(c);
                })
                .await
                .unwrap();
            }));
        }
        for s in saves {
            s.await.unwrap();
        }
        assert_eq!(*live.get(), get(&paths).unwrap().0);
    }

    #[test]
    fn settings_file_is_written_atomically_and_owner_only() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let dir = paths.config.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&paths.config, FILE).unwrap();
        std::fs::set_permissions(&paths.config, std::fs::Permissions::from_mode(0o644)).unwrap();
        let (_, version) = get(&paths).unwrap();
        let before = std::fs::metadata(&paths.config).unwrap();
        set(&paths, &settings(3, &[]), &version).unwrap();
        let after = std::fs::metadata(&paths.config).unwrap();
        // A new file took its place (renamed over it), owner-only; no temporary is left.
        use std::os::unix::fs::MetadataExt;
        assert_ne!(before.ino(), after.ino());
        assert_eq!(after.permissions().mode() & 0o777, 0o600);
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("config"))
            .collect();
        assert_eq!(names, ["config.toml"]);

        // A link is neither read nor written through.
        let elsewhere = tmp.path().join("elsewhere.toml");
        std::fs::write(&elsewhere, FILE).unwrap();
        std::fs::remove_file(&paths.config).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &paths.config).unwrap();
        assert_eq!(get(&paths).unwrap_err().code, "bad_params");
        let e = set(&paths, &settings(3, &[]), &version_of(Some(FILE))).unwrap_err();
        assert_eq!(e.code, "bad_params");
        assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), FILE);
        assert!(std::fs::symlink_metadata(&paths.config)
            .unwrap()
            .file_type()
            .is_symlink());
    }
}
