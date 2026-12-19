//! The `recording` channel (design S10, 6.5): `recording.list`, `recording.model`,
//! `recording.frame` of the remote daemon, for the recordings of sessions the asking device
//! made through this relay; a device with `manage` on the relay reads them all (those made
//! by the person at this machine too).
//!
//! A recording names its session, not who made it. For a recording whose session is open,
//! the daemon's word decides (the session's origin, the same session by its recording ID
//! and creation time). For the rest the relay remembers who made each remote recording
//! (`relay-sessions.json`, written when it stamps the origin at `session.create`), by its
//! recording ID and the session's creation time (a session ID, and so its recording ID, may
//! come again). A recording neither knows is the asking device's only with `manage`.

use super::channels::{invalid, Ctx};
use pegboard_protocol::{codes, RecordingList, RecordingSummary, Request, RpcError, SessionInfo};
use pegboard_tunnel::log::Level;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The file, in the pegboard home.
pub const FILE: &str = "relay-sessions.json";
/// Recordings remembered (the oldest are forgotten first).
pub const MAX_ORIGINS: usize = 4096;
/// Recordings remembered for one device: its newest. 20 members of an account at most
/// (phase 5 design, item 3a-16) stay within `MAX_ORIGINS`, so one device's sessions never push out
/// another's (only those of devices gone from the account can be).
pub const MAX_PER_DEVICE: usize = 200;
/// The largest file read; a bigger one is not read (nothing remembered).
const MAX_FILE: u64 = 2 << 20;

/// One remembered recording: its ID, its session's creation time, the device.
type Remembered = (String, String, String);

/// Which device made which remote recording through this relay.
pub struct Origins {
    path: PathBuf,
    held: Mutex<Vec<Remembered>>,
}

/// Keeps the newest `MAX_PER_DEVICE` of each device and `MAX_ORIGINS` in all.
fn trim(held: &mut Vec<Remembered>) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut keep = vec![false; held.len()];
    for (i, (_, _, d)) in held.iter().enumerate().rev() {
        let n = seen.entry(d.clone()).or_insert(0);
        *n += 1;
        keep[i] = *n <= MAX_PER_DEVICE;
    }
    let mut i = 0;
    held.retain(|_| {
        i += 1;
        keep[i - 1]
    });
    let over = held.len().saturating_sub(MAX_ORIGINS);
    held.drain(..over);
}

impl Origins {
    pub fn load(home: &Path) -> Origins {
        let path = home.join(FILE);
        let mut held = std::fs::metadata(&path)
            .ok()
            .filter(|m| m.len() <= MAX_FILE)
            .and_then(|_| std::fs::read(&path).ok())
            .and_then(|b| serde_json::from_slice::<Vec<Remembered>>(&b).ok())
            .unwrap_or_default();
        trim(&mut held);
        Origins {
            path,
            held: Mutex::new(held),
        }
    }

    /// Remembers that `device` made the recording `recording` of a session created at
    /// `created`.
    pub fn record(&self, recording: &str, created: &str, device: &str) {
        let mut held = self.held.lock().unwrap();
        held.retain(|(r, c, _)| !(r == recording && c == created));
        held.push((recording.to_owned(), created.to_owned(), device.to_owned()));
        trim(&mut held);
        let bytes = serde_json::to_vec(&*held).expect("origins serialise");
        if let Err(e) = crate::state::write_private(&self.path, &bytes) {
            eprintln!("pegboard relay: could not keep the session origins: {e}");
        }
    }

    /// The device that made the recording `recording` of a session created at `created`, as
    /// this relay remembers it.
    pub fn device_of(&self, recording: &str, created: &str) -> Option<String> {
        self.held
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(r, c, _)| r == recording && c == created)
            .map(|(_, _, d)| d.clone())
    }
}

fn no_recording() -> RpcError {
    RpcError {
        code: codes::RECORDING_NOT_FOUND.into(),
        message: "no such recording".into(),
        data: None,
    }
}

fn no_frame() -> RpcError {
    RpcError {
        code: codes::FILE_NOT_FOUND.into(),
        message: "no such frame".into(),
        data: None,
    }
}

/// The daemon's recordings.
fn list(ctx: &Ctx) -> Result<RecordingList, RpcError> {
    let v = ctx.link.call("recording.list", json!({}))?;
    serde_json::from_value(v).map_err(|_| RpcError {
        code: codes::INTERNAL.into(),
        message: "the daemon's recording list did not read".into(),
        data: None,
    })
}

/// A function telling whether a recording is the asking device's: by the daemon's open
/// session when its session is open (the same one: recording ID and creation time), else by
/// the relay's memory.
fn owner_check(ctx: &Ctx) -> impl Fn(&RecordingSummary) -> bool + '_ {
    let open: HashMap<String, SessionInfo> = ctx
        .link
        .call("session.list", json!({}))
        .ok()
        .and_then(|v| serde_json::from_value::<Vec<SessionInfo>>(v).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|s| (s.id.0.clone(), s))
        .collect();
    move |r: &RecordingSummary| match open.get(&r.session_id) {
        Some(s) if s.recording_id == r.recording_id && s.created_at == r.started_at => {
            ctx.peer.owns(s)
        }
        _ => ctx.origins.device_of(&r.recording_id, &r.started_at) == Some(ctx.peer.device.clone()),
    }
}

pub fn decide(ctx: &Ctx, req: &Request) -> Result<Value, RpcError> {
    let m = req.method.as_str();
    let p = &req.params;
    let manage = ctx.peer.levels.contains(&Level::Manage);
    if m == "recording.list" {
        let mut l = list(ctx)?;
        if !manage {
            let owns = owner_check(ctx);
            l.recordings.retain(|r| owns(r));
        }
        // The totals of what is shown, not of the machine.
        l.total_bytes = l.recordings.iter().map(|r| r.total_bytes).sum();
        l.kept_bytes = l
            .recordings
            .iter()
            .filter(|r| r.keep)
            .map(|r| r.total_bytes)
            .sum();
        return serde_json::to_value(l).map_err(|e| invalid(&e.to_string()));
    }
    let not_found = if m == "recording.frame" {
        no_frame
    } else {
        no_recording
    };
    let id = p
        .get("recordingId")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("a recording method needs its recordingId"))?;
    if !manage {
        let r = list(ctx)?
            .recordings
            .into_iter()
            .find(|r| r.recording_id == id)
            .ok_or_else(not_found)?;
        if !owner_check(ctx)(&r) {
            return Err(not_found());
        }
    }
    // The params the daemon gets are made here: nothing else rides along.
    let params = match m {
        "recording.model" => json!({ "recordingId": id }),
        "recording.frame" => {
            let name = p
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("recording.frame needs the frame's name"))?;
            json!({ "recordingId": id, "name": name })
        }
        _ => p.clone(),
    };
    ctx.link.call(m, params)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_are_kept_newest_and_capped() {
        let d = tempfile::tempdir().unwrap();
        let o = Origins::load(d.path());
        o.record("r_a", "t1", "d_one");
        o.record("r_b", "t1", "d_two");
        o.record("r_a", "t1", "d_three");
        assert_eq!(o.device_of("r_a", "t1").as_deref(), Some("d_three"));
        // The same recording ID of a session created at another time is another recording.
        assert_eq!(o.device_of("r_a", "t2"), None);
        let o2 = Origins::load(d.path());
        assert_eq!(o2.device_of("r_b", "t1").as_deref(), Some("d_two"));
        // Many devices: each keeps its newest, none pushes out another's.
        for dev in 0..19 {
            for i in 0..MAX_PER_DEVICE + 3 {
                o2.record(&format!("r_{dev}_{i}"), "t", &format!("d_{dev}"));
            }
        }
        let held = o2.held.lock().unwrap().clone();
        assert!(held.len() <= MAX_ORIGINS);
        for dev in 0..19 {
            let n = held
                .iter()
                .filter(|(_, _, d)| *d == format!("d_{dev}"))
                .count();
            assert_eq!(n, MAX_PER_DEVICE, "device {dev}");
        }
        assert_eq!(o2.device_of("r_3_0", "t"), None);
        assert_eq!(
            o2.device_of(&format!("r_3_{}", MAX_PER_DEVICE + 2), "t")
                .as_deref(),
            Some("d_3")
        );
        // One device's sessions never push out another's.
        drop(held);
        let o3 = Origins::load(tempfile::tempdir().unwrap().path());
        o3.record("r_other", "t", "d_other");
        for i in 0..MAX_ORIGINS + 5 {
            o3.record(&format!("r_{i}"), "t", "d_x");
        }
        assert_eq!(o3.device_of("r_other", "t").as_deref(), Some("d_other"));
    }

    #[test]
    fn origins_load_caps_what_it_reads() {
        let d = tempfile::tempdir().unwrap();
        // More than kept: the newest are kept.
        let many: Vec<Remembered> = (0..MAX_ORIGINS + 10)
            .map(|i| (format!("r_{i}"), "t".into(), format!("d_{}", i % 25)))
            .collect();
        std::fs::write(d.path().join(FILE), serde_json::to_vec(&many).unwrap()).unwrap();
        let o = Origins::load(d.path());
        let n = o.held.lock().unwrap().len();
        assert!(n <= MAX_ORIGINS, "{n}");
        assert!(o
            .device_of(&format!("r_{}", MAX_ORIGINS + 9), "t")
            .is_some());
        // A file over the size cap is not read.
        let mut big = br#"[["r_a","t","d_a"]"#.to_vec();
        big.resize(MAX_FILE as usize, b' ');
        big.push(b']');
        assert!(serde_json::from_slice::<Vec<Remembered>>(&big).is_ok());
        std::fs::write(d.path().join(FILE), big).unwrap();
        assert!(Origins::load(d.path()).held.lock().unwrap().is_empty());
    }
}

#[cfg(test)]
mod owner_tests {
    use super::super::channels::testing::*;
    use super::*;
    use std::sync::Arc;

    fn summary(id: &str, session: &str, started: &str) -> Value {
        json!({
            "recordingId": id, "sessionId": session, "sessionName": "x",
            "profile": "default", "startedAt": started, "endedAt": null,
            "running": false, "keep": false, "screen": "recorded", "screenBytes": 1,
            "totalBytes": 10, "commands": 1, "failed": 0, "denied": 0, "human": 0,
        })
    }

    /// The daemon's word for an open session comes before the relay's memory, which only
    /// speaks for the same recording (ID and creation time).
    #[test]
    fn an_open_session_is_judged_by_the_daemon_and_memory_only_by_its_own_recording() {
        let d = tempfile::tempdir().unwrap();
        let link = Arc::new(Link::default());
        // Open s_aaaaaaaa: d2's by the daemon. The relay remembers its recording as d1's.
        link.answer(
            "session.list",
            Ok(json!([session("s_aaaaaaaa", Some(D2), "t2")])),
        );
        link.answer(
            "recording.list",
            Ok(json!({ "recordings": [
                summary("r_aaaaaaaa", "s_aaaaaaaa", "t2"),
                // A closed recording of the same session ID from before (created at t1).
                summary("r_aaaaaaaa", "s_aaaaaaaa", "t1"),
            ], "totalBytes": 20, "keptBytes": 0 })),
        );
        let c1 = ctx(link.clone(), D1, vec![Level::RecordingRead], d.path());
        c1.origins.record("r_aaaaaaaa", "t2", D1);
        c1.origins.record("r_aaaaaaaa", "t1", D1);
        let req = request("recording.list", json!({}));
        let seen = |c: &Ctx| -> Vec<String> {
            let v = decide(c, &req).unwrap();
            v["recordings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["startedAt"].as_str().unwrap().to_owned())
                .collect()
        };
        // d1 sees only the closed one it made; the open one is d2's.
        assert_eq!(seen(&c1), vec!["t1".to_owned()]);
        let c2 = ctx(link.clone(), D2, vec![Level::RecordingRead], d.path());
        assert_eq!(seen(&c2), vec!["t2".to_owned()]);
        // The memory of another time's recording says nothing about this one.
        let fresh = tempfile::tempdir().unwrap();
        let c3 = ctx(link, D1, vec![Level::RecordingRead], fresh.path());
        c3.origins.record("r_aaaaaaaa", "t0", D1);
        assert!(seen(&c3).is_empty());
    }
}
