//! Past decisions: how the confirmations of the recordings still on disk (within the
//! retention period) ended, newest first. Read from each recording's `actions.jsonl` (the
//! entries with a `confirm`), cached per recording by the file's modification time and size.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::SystemTime;

use pegboard_protocol::{ConfirmBy, ConfirmOutcome};
use serde::Serialize;

use crate::actionlog::{read_manifest, valid_recording_id, ActionEntry};
use crate::paths::Paths;
use crate::recording::format::jsonl_lines;
use crate::recording::replay::model::{is_real_dir, open_regular, ts_key};

/// Most decisions listed.
pub const MAX_DECISIONS: usize = 200;

/// One decision, as the page shows it. What the confirmation showed is not kept (it can
/// hold secrets): only the command, how it ended and who answered.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub ts: String,
    pub recording_id: String,
    pub session_id: String,
    pub session_name: String,
    pub seq: u64,
    pub command: String,
    pub outcome: ConfirmOutcome,
    pub by: Option<ConfirmBy>,
    pub wait_ms: u64,
}

struct Cached {
    modified: SystemTime,
    len: u64,
    decisions: Vec<Decision>,
}

#[derive(Default)]
pub struct History {
    cache: Mutex<HashMap<String, Cached>>,
}

fn decisions_of(dir: &std::path::Path, id: &str) -> std::io::Result<Vec<Decision>> {
    let actions: Vec<ActionEntry> = jsonl_lines(open_regular(&dir.join("actions.jsonl"))?)?;
    let mut with_confirm = actions
        .into_iter()
        .filter(|a| a.confirm.is_some())
        .peekable();
    if with_confirm.peek().is_none() {
        return Ok(Vec::new());
    }
    open_regular(&dir.join("manifest.json"))?;
    let manifest = read_manifest(dir)?;
    Ok(with_confirm
        .filter_map(|a| {
            let c = a.confirm?;
            Some(Decision {
                ts: a.ts,
                recording_id: id.to_string(),
                session_id: manifest.session_id.clone(),
                session_name: manifest.session_name.clone(),
                seq: a.seq,
                command: a.command,
                outcome: c.outcome,
                by: c.by,
                wait_ms: c.wait_ms,
            })
        })
        .collect())
}

impl History {
    /// The decisions of every recording on disk, newest first, at most `MAX_DECISIONS`.
    pub fn list(&self, paths: &Paths) -> std::io::Result<Vec<Decision>> {
        let mut all = Vec::new();
        let mut seen = Vec::new();
        let entries = match std::fs::read_dir(&paths.recordings) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.lock().clear();
                return Ok(all);
            }
            Err(e) => return Err(e),
        };
        for entry in entries {
            let entry = entry?;
            let Some(id) = entry.file_name().to_str().map(String::from) else {
                continue;
            };
            let dir = entry.path();
            if !valid_recording_id(&id) || !is_real_dir(&dir) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(dir.join("actions.jsonl")) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let (modified, len) = (meta.modified()?, meta.len());
            seen.push(id.clone());
            let fresh = self
                .lock()
                .get(&id)
                .filter(|c| c.modified == modified && c.len == len)
                .map(|c| c.decisions.clone());
            let decisions = match fresh {
                Some(d) => d,
                None => {
                    // A recording being deleted or written right now: skipped this time.
                    let Ok(d) = decisions_of(&dir, &id) else {
                        continue;
                    };
                    self.lock().insert(
                        id.clone(),
                        Cached {
                            modified,
                            len,
                            decisions: d.clone(),
                        },
                    );
                    d
                }
            };
            all.extend(decisions);
        }
        // Recordings that are gone leave the cache.
        self.lock().retain(|id, _| seen.contains(id));
        all.sort_by_cached_key(|d| std::cmp::Reverse((ts_key(&d.ts), d.seq)));
        all.truncate(MAX_DECISIONS);
        Ok(all)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Cached>> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    fn cached(&self) -> usize {
        self.lock().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actionlog::ConfirmLog;
    use crate::paths::paths_in;
    use crate::recording::replay::model::testkit::{command, plant};

    fn confirmed(
        seq: u64,
        sec: u32,
        outcome: ConfirmOutcome,
        by: Option<ConfirmBy>,
    ) -> ActionEntry {
        ActionEntry {
            confirm: Some(ConfirmLog {
                outcome,
                by,
                wait_ms: 1200,
            }),
            ..command(seq, sec, "upload", true, None)
        }
    }

    #[test]
    fn history_lists_confirm_outcomes_newest_first() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        plant(
            &paths,
            "r_aaaaaaaa",
            &[
                confirmed(1, 10, ConfirmOutcome::Approved, Some(ConfirmBy::Browser)),
                command(2, 11, "click", true, None),
                confirmed(3, 30, ConfirmOutcome::Denied, Some(ConfirmBy::Ui)),
            ],
            &[],
        );
        plant(
            &paths,
            "r_bbbbbbbb",
            &[confirmed(1, 20, ConfirmOutcome::TimedOut, None)],
            &[],
        );
        // No confirmation at all.
        plant(
            &paths,
            "r_cccccccc",
            &[command(1, 40, "get", true, None)],
            &[],
        );
        let h = History::default();
        let got: Vec<(String, u64, ConfirmOutcome)> = h
            .list(&paths)
            .unwrap()
            .into_iter()
            .map(|d| (d.recording_id, d.seq, d.outcome))
            .collect();
        assert_eq!(
            got,
            vec![
                ("r_aaaaaaaa".into(), 3, ConfirmOutcome::Denied),
                ("r_bbbbbbbb".into(), 1, ConfirmOutcome::TimedOut),
                ("r_aaaaaaaa".into(), 1, ConfirmOutcome::Approved),
            ]
        );
        let first = &h.list(&paths).unwrap()[0];
        assert_eq!(first.by, Some(ConfirmBy::Ui));
        assert_eq!(first.session_name, "조사");
        assert_eq!(
            serde_json::to_value(first).unwrap()["by"],
            serde_json::json!("ui")
        );

        // The cache follows the file: an appended decision is read again.
        let dir = paths.recordings.join("r_bbbbbbbb");
        let mut text = std::fs::read_to_string(dir.join("actions.jsonl")).unwrap();
        text.push_str(
            &(serde_json::to_string(&confirmed(
                2,
                50,
                ConfirmOutcome::ApprovedForSession,
                Some(ConfirmBy::Api),
            ))
            .unwrap()
                + "\n"),
        );
        std::fs::write(dir.join("actions.jsonl"), text).unwrap();
        let list = h.list(&paths).unwrap();
        assert_eq!(list[0].outcome, ConfirmOutcome::ApprovedForSession);
        // A deleted recording leaves the list and the cache.
        std::fs::remove_dir_all(&dir).unwrap();
        let list = h.list(&paths).unwrap();
        assert!(list.iter().all(|d| d.recording_id != "r_bbbbbbbb"));
        assert_eq!(h.cached(), 2);

        // At most 200, the newest.
        let many: Vec<ActionEntry> = (1..=250)
            .map(|n| ActionEntry {
                ts: format!("2026-11-18T10:{:02}:{:02}Z", n / 60, n % 60),
                ..confirmed(n, 0, ConfirmOutcome::Approved, Some(ConfirmBy::Browser))
            })
            .collect();
        plant(&paths, "r_dddddddd", &many, &[]);
        let list = h.list(&paths).unwrap();
        assert_eq!(list.len(), MAX_DECISIONS);
        assert_eq!(list[0].seq, 250);
        assert_eq!(list[MAX_DECISIONS - 1].seq, 51);
    }

    #[test]
    fn links_and_odd_names_are_not_read() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let dir = plant(
            &paths,
            "r_aaaaaaaa",
            &[confirmed(1, 10, ConfirmOutcome::Approved, None)],
            &[],
        );
        std::os::unix::fs::symlink(&dir, paths.recordings.join("r_bbbbbbbb")).unwrap();
        std::fs::create_dir(paths.recordings.join("notes")).unwrap();
        let list = History::default().list(&paths).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].recording_id, "r_aaaaaaaa");
    }
}
