//! The relay's audit trail (design 6.7): `relay-audit.jsonl` in the pegboard home, 0600,
//! one JSON object a line, turned over at 10 MiB (one old file kept). Who (device ID and
//! name), what (method, session ID, outcome; `argv[0]` of a command), never arguments,
//! tokens or contents: the remote daemon's action log has those.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_AUDIT: u64 = 10 << 20;

pub struct Audit {
    path: PathBuf,
    lock: Mutex<()>,
}

impl Audit {
    pub fn new(home: &Path) -> Audit {
        Audit {
            path: home.join("relay-audit.jsonl"),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends one event. Failing to write it is reported on stderr (relay.log), never fatal.
    pub fn event(&self, event: &str, mut fields: serde_json::Value) {
        let _g = self.lock.lock().unwrap();
        let ts = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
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
