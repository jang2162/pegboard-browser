//! The relay's audit trail (phase 4 design, "릴레이"): `relay-audit.jsonl` in the pegboard home, 0600,
//! one JSON object a line, turned over at 10 MiB (one old file kept). Who (device ID and
//! name), what (method, session ID, outcome; `argv[0]` of a command), never arguments,
//! tokens or contents: the remote daemon's action log has those.

use std::collections::HashMap;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAX_AUDIT: u64 = 10 << 20;

/// Calls of one kind (`Audit::repeated`) written once in this time; the rest are counted.
pub const REPEAT_WINDOW: Duration = Duration::from_secs(60);

/// Calls of one kind in the current window: when it began, how many were not written.
struct Window {
    since: Instant,
    since_text: String,
    unwritten: u64,
    fields: serde_json::Value,
}

pub struct Audit {
    path: PathBuf,
    lock: Mutex<()>,
    windows: Mutex<HashMap<String, Window>>,
    window: Duration,
}

impl Audit {
    pub fn new(home: &Path) -> Audit {
        Audit::with_window(home, REPEAT_WINDOW)
    }

    /// With another repeat window (tests).
    pub fn with_window(home: &Path, window: Duration) -> Audit {
        Audit {
            path: home.join("relay-audit.jsonl"),
            lock: Mutex::new(()),
            windows: Mutex::new(HashMap::new()),
            window,
        }
    }

    /// A call of kind `key` (a device, channel, method and outcome): the first in each window is
    /// written in full, the rest of the window only counted, and the count is written as
    /// one `call.repeated {count, since, ...}` line once the window is over (at the next
    /// event). So a device calling fast cannot turn the audit over and push out what came
    /// before (phase 5 design, item 3a-53).
    pub fn repeated(&self, key: String, event: &str, fields: serde_json::Value) {
        let now = Instant::now();
        {
            let mut w = self.windows.lock().unwrap();
            if let Some(cur) = w.get_mut(&key) {
                if now.duration_since(cur.since) < self.window {
                    cur.unwritten += 1;
                    return;
                }
            }
            let mut f = fields.clone();
            if let Some(o) = f.as_object_mut() {
                // Only who and what, for the count line.
                o.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "via" | "device" | "channel" | "method" | "outcome"
                    )
                });
            }
            let old = w.insert(
                key,
                Window {
                    since: now,
                    since_text: now_text(),
                    unwritten: 0,
                    fields: f,
                },
            );
            drop(w);
            if let Some(old) = old {
                self.write_count(old);
            }
        }
        self.event(event, fields);
    }

    fn write_count(&self, w: Window) {
        if w.unwritten == 0 {
            return;
        }
        let mut f = w.fields;
        f["count"] = w.unwritten.into();
        f["since"] = w.since_text.into();
        self.write("call.repeated", f);
    }

    /// Writes the counts of windows that are over.
    fn flush_over(&self) {
        let now = Instant::now();
        let over: Vec<Window> = {
            let mut w = self.windows.lock().unwrap();
            let keys: Vec<String> = w
                .iter()
                .filter(|(_, v)| now.duration_since(v.since) >= self.window)
                .map(|(k, _)| k.clone())
                .collect();
            keys.into_iter().filter_map(|k| w.remove(&k)).collect()
        };
        for w in over {
            self.write_count(w);
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one event (after the counts of repeated calls whose window is over).
    /// Failing to write it is reported on stderr (relay.log), never fatal.
    pub fn event(&self, event: &str, fields: serde_json::Value) {
        self.flush_over();
        self.write(event, fields);
    }

    fn write(&self, event: &str, mut fields: serde_json::Value) {
        let _g = self.lock.lock().unwrap();
        let ts = now_text();
        if let Some(o) = fields.as_object_mut() {
            o.insert("ts".into(), ts.into());
            o.insert("event".into(), event.into());
        }
        if std::fs::metadata(&self.path).is_ok_and(|m| m.len() > MAX_AUDIT) {
            let _ = std::fs::rename(&self.path, self.path.with_extension("jsonl.1"));
        }
        let r = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.path)
            .and_then(|mut f| writeln!(f, "{fields}"));
        if let Err(e) = r {
            eprintln!("pegboard relay: could not write the audit: {}", e.kind());
        }
    }
}

fn now_text() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(a: &Audit) -> Vec<serde_json::Value> {
        std::fs::read_to_string(a.path())
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn repeated_calls_are_one_line_a_window_and_a_count() {
        let d = tempfile::tempdir().unwrap();
        let a = Audit::with_window(d.path(), Duration::from_millis(200));
        let f = |n: u32| {
            serde_json::json!({ "device": "d_a", "channel": "recording",
                "method": "recording.frame", "recordingId": format!("r_{n}"), "outcome": "ok" })
        };
        for n in 0..1000 {
            a.repeated("d_a recording.frame".into(), "call", f(n));
        }
        // Another kind is written on its own.
        a.repeated(
            "d_b recording.list".into(),
            "call",
            serde_json::json!({ "device": "d_b" }),
        );
        let got = lines(&a);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0]["recordingId"], "r_0");
        std::thread::sleep(Duration::from_millis(250));
        a.event("stream.close", serde_json::json!({}));
        let got = lines(&a);
        let count = got
            .iter()
            .find(|l| l["event"] == "call.repeated" && l["device"] == "d_a")
            .expect("the count is written once the window is over");
        assert_eq!(count["count"], 999);
        assert_eq!(count["method"], "recording.frame");
        assert!(count.get("recordingId").is_none());
        assert_eq!(got.len(), 4, "{got:?}");
    }
}
