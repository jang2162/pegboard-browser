//! The `recording` channel (design S10, 6.5): `recording.list`, `recording.model`,
//! `recording.frame` of the remote daemon, for the recordings of sessions the asking device
//! made through this relay; a device with `manage` on the relay reads them all (those made
//! by the person at this machine too).
//!
//! A recording names its session, not who made it: the relay keeps who made each remote
//! session (`relay-sessions.json`, written when it stamps the origin at `session.create`),
//! and asks the daemon for the open ones. A recording neither knows is the asking device's
//! only with `manage`.

use super::channels::{invalid, Ctx};
use pegboard_protocol::{codes, RecordingList, Request, RpcError, SessionInfo};
use pegboard_tunnel::log::Level;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The file, in the pegboard home.
pub const FILE: &str = "relay-sessions.json";
/// Sessions remembered (the oldest are forgotten first).
pub const MAX_ORIGINS: usize = 4096;

/// Which device made which remote session through this relay.
pub struct Origins {
    path: PathBuf,
    held: Mutex<Vec<(String, String)>>,
}

impl Origins {
    pub fn load(home: &Path) -> Origins {
        let path = home.join(FILE);
        let held = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<(String, String)>>(&b).ok())
            .unwrap_or_default();
        Origins {
            path,
            held: Mutex::new(held),
        }
    }

    /// Remembers that `device` made `session`.
    pub fn record(&self, session: &str, device: &str) {
        let mut held = self.held.lock().unwrap();
        held.retain(|(s, _)| s != session);
        held.push((session.to_owned(), device.to_owned()));
        let over = held.len().saturating_sub(MAX_ORIGINS);
        held.drain(..over);
        let bytes = serde_json::to_vec(&*held).expect("origins serialise");
        if let Err(e) = crate::state::write_private(&self.path, &bytes) {
            eprintln!("pegboard relay: could not keep the session origins: {e}");
        }
    }

    /// The device that made `session`, as this relay remembers it.
    pub fn device_of(&self, session: &str) -> Option<String> {
        self.held
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(s, _)| s == session)
            .map(|(_, d)| d.clone())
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

/// A function telling whether a session is the asking device's: the relay's memory first,
/// then the daemon's open sessions.
fn owner_check(ctx: &Ctx) -> impl Fn(&str) -> bool + '_ {
    let open: HashMap<String, SessionInfo> = ctx
        .link
        .call("session.list", json!({}))
        .ok()
        .and_then(|v| serde_json::from_value::<Vec<SessionInfo>>(v).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|s| (s.id.0.clone(), s))
        .collect();
    move |session: &str| match ctx.origins.device_of(session) {
        Some(d) => d == ctx.peer.device,
        None => open.get(session).is_some_and(|s| ctx.peer.owns(s)),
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
            l.recordings.retain(|r| owns(&r.session_id));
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
        let session = list(ctx)?
            .recordings
            .into_iter()
            .find(|r| r.recording_id == id)
            .map(|r| r.session_id)
            .ok_or_else(not_found)?;
        if !owner_check(ctx)(&session) {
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
        o.record("s_a", "d_one");
        o.record("s_b", "d_two");
        o.record("s_a", "d_three");
        assert_eq!(o.device_of("s_a").as_deref(), Some("d_three"));
        let o2 = Origins::load(d.path());
        assert_eq!(o2.device_of("s_b").as_deref(), Some("d_two"));
        for i in 0..MAX_ORIGINS + 5 {
            o2.record(&format!("s_{i}"), "d_x");
        }
        assert_eq!(o2.held.lock().unwrap().len(), MAX_ORIGINS);
        assert_eq!(o2.device_of("s_a"), None);
    }
}
