//! What a relay answers for a remote recording's replay (`recording.model`) and for its
//! audit (`relay.audit.tail`), taken as types and cleaned as this device's own are before
//! they reach the page: a relay's JSON never goes through as it came.
//!
//! The replay model is `recording::replay::model::ReplayModel` as the remote daemon
//! serialized it (unknown fields refused): its names escaped as the local model's
//! (`display_text`), frame names not made by a recording writer dropped (the page never asks
//! for anything else), its arrays within limits and consistent with each other.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::UiError;
use crate::actionlog::{valid_recording_id, ActionEntry, Manifest};
use crate::confirm::details::{display_text, shows_plainly, NAME_CHARS};
use crate::recording::format::{ConsoleLine, NetworkLine};
use crate::recording::screen::{valid_frame_name, valid_target_id};

/// The most entries of each of a remote model's arrays (actions, network and console lines,
/// incidents, visits, views).
pub const MAX_MODEL_ITEMS: usize = 200_000;
/// The most tabs of a remote model.
pub const MAX_MODEL_TABS: usize = 1_000;
/// The most characters of a tab's label shown (a host is at most 253, and `팝업 · `).
const LABEL_CHARS: usize = 300;
/// The most characters of an address in a remote model (more is cut, with `…`).
const MAX_URL_CHARS: usize = 4096;
/// The most characters of a tab's opener (a target id).
const OPENER_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum IncidentKind {
    Failed,
    Denied,
    Human,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Incident {
    seq: u64,
    ts: String,
    kind: IncidentKind,
    target_id: Option<String>,
    frame_before: Option<String>,
    frame_after: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Screen {
    Frame {
        name: String,
        ts: String,
        url: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        late: bool,
    },
    Off,
    Capped,
    Pruned,
    Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TabView {
    url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after_url: Option<String>,
    before: Screen,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Screen>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ActionView {
    seq: u64,
    after_ts: Option<String>,
    tabs: BTreeMap<String, TabView>,
    network: [usize; 2],
    console: [usize; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TabInfo {
    target_id: String,
    label: String,
    first_url: Option<String>,
    opener: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum VisitBy {
    Human,
    Command,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Visit {
    ts: String,
    target_id: String,
    url: String,
    by: VisitBy,
}

/// One of the recording's own types (`Manifest`, `ActionEntry`, the line types), which take
/// unknown fields when they read the recording's files: here a field it does not write back
/// is refused, as `deny_unknown_fields` would.
#[derive(Debug, Clone)]
struct Strict<T>(T);

impl<T: Serialize> Serialize for Strict<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, T: Serialize + serde::de::DeserializeOwned> Deserialize<'de> for Strict<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let raw = Map::<String, Value>::deserialize(d)?;
        let keys: Vec<String> = raw.keys().cloned().collect();
        let t: T = serde_json::from_value(Value::Object(raw)).map_err(D::Error::custom)?;
        let back = serde_json::to_value(&t).map_err(D::Error::custom)?;
        if let Some(k) = keys.iter().find(|k| back.get(k.as_str()).is_none()) {
            return Err(D::Error::custom(format!("unknown field {k:?}")));
        }
        Ok(Strict(t))
    }
}

/// `ReplayModel` as it is serialized (its `navigation` and `screens` are not).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RemoteModel {
    manifest: Strict<Manifest>,
    actions: Vec<Strict<ActionEntry>>,
    network: Vec<Strict<NetworkLine>>,
    console: Vec<Strict<ConsoleLine>>,
    incidents: Vec<Incident>,
    start_seq: Option<u64>,
    tabs: Vec<String>,
    tab_info: Vec<TabInfo>,
    visits: Vec<Visit>,
    views: Vec<ActionView>,
}

fn malformed(why: &str) -> UiError {
    UiError::new(
        "remote_failed",
        format!("the relay's recording is malformed: {why}"),
    )
}

fn frame(name: Option<String>) -> Option<String> {
    name.filter(|n| valid_frame_name(n))
}

fn screen(s: Screen) -> Screen {
    match s {
        Screen::Frame { name, .. } if !valid_frame_name(&name) => Screen::Missing,
        s => s,
    }
}

/// A name the remote daemon escaped already (`display_text`, as `model::build` does): kept
/// when it holds nothing to escape but its own escapes and is no longer than an escaped name
/// can be, so it is not escaped twice; anything else is escaped here.
fn reshown(s: &str, max: usize) -> String {
    let plain = s.chars().all(|c| c == '\\' || shows_plainly(c));
    if plain && s.chars().count() <= max + 1 {
        s.to_string()
    } else {
        display_text(s, max)
    }
}

/// An address cut to `MAX_URL_CHARS` (the page shows it as text only).
fn cut_url(u: &mut String) {
    if u.chars().count() > MAX_URL_CHARS {
        let mut c: String = u.chars().take(MAX_URL_CHARS).collect();
        c.push('…');
        *u = c;
    }
}

fn cut_url_opt(u: &mut Option<String>) {
    if let Some(u) = u {
        cut_url(u);
    }
}

fn cut_screen_url(s: &mut Screen) {
    if let Screen::Frame { url, .. } = s {
        cut_url_opt(url);
    }
}

fn range_ok(r: [usize; 2], len: usize) -> bool {
    r[0] <= r[1] && r[1] <= len
}

/// The replay model a relay sent for `recording_id`, as the page gets it.
pub fn remote_model(v: Value, recording_id: &str) -> Result<Value, UiError> {
    let mut m: RemoteModel = serde_json::from_value(v).map_err(|e| {
        let why = display_text(&e.to_string(), 200);
        // A field or kind this device does not know is most likely a newer relay's: the code
        // stays `remote_failed`, the message says so.
        if why.starts_with("unknown field") || why.starts_with("unknown variant") {
            malformed(&format!(
                "{why} (the relay is newer than this device, or not what it says: update this device)"
            ))
        } else {
            malformed(&why)
        }
    })?;
    if m.manifest.0.recording_id != recording_id || !valid_recording_id(&m.manifest.0.recording_id)
    {
        return Err(malformed("it names another recording"));
    }
    for n in [
        m.actions.len(),
        m.network.len(),
        m.console.len(),
        m.incidents.len(),
        m.visits.len(),
        m.views.len(),
    ] {
        if n > MAX_MODEL_ITEMS {
            return Err(UiError::new("too_large", "the recording is too large"));
        }
    }
    if m.tabs.len() > MAX_MODEL_TABS {
        return Err(UiError::new("too_large", "the recording has too many tabs"));
    }
    if m.views.len() != m.actions.len() || m.tab_info.len() != m.tabs.len() {
        return Err(malformed("its views do not match its actions and tabs"));
    }
    let tabs: HashSet<&str> = m.tabs.iter().map(String::as_str).collect();
    if tabs.len() != m.tabs.len() || !m.tabs.iter().all(|t| valid_target_id(t)) {
        return Err(malformed("a tab is not a target id"));
    }
    if !m
        .tab_info
        .iter()
        .zip(&m.tabs)
        .all(|(i, t)| &i.target_id == t)
    {
        return Err(malformed("its tab names do not match its tabs"));
    }
    for v in &m.views {
        if !v.tabs.keys().all(|t| tabs.contains(t.as_str()))
            || !range_ok(v.network, m.network.len())
            || !range_ok(v.console, m.console.len())
        {
            return Err(malformed("a view names what the recording does not have"));
        }
    }
    // As the local model (`model::build`): the names escaped, the frames well formed.
    let manifest = &mut m.manifest.0;
    manifest.session_name = reshown(&manifest.session_name, NAME_CHARS);
    manifest.profile = reshown(&manifest.profile, NAME_CHARS);
    if let Some(o) = &mut manifest.origin {
        o.device_name = reshown(&o.device_name, NAME_CHARS);
    }
    for Strict(a) in &mut m.actions {
        a.frame_before = frame(a.frame_before.take());
        a.frame_after = frame(a.frame_after.take());
    }
    for i in &mut m.incidents {
        i.frame_before = frame(i.frame_before.take());
        i.frame_after = frame(i.frame_after.take());
    }
    for v in &mut m.views {
        for t in v.tabs.values_mut() {
            t.before = screen(std::mem::replace(&mut t.before, Screen::Missing));
            t.after = t.after.take().map(screen);
            cut_url_opt(&mut t.url);
            cut_url_opt(&mut t.after_url);
            cut_screen_url(&mut t.before);
            if let Some(a) = &mut t.after {
                cut_screen_url(a);
            }
        }
    }
    // A tab's label is a name (the local model makes it of a host); addresses are cut.
    for i in &mut m.tab_info {
        i.label = display_text(&i.label, LABEL_CHARS);
        cut_url_opt(&mut i.first_url);
        if let Some(o) = &mut i.opener {
            *o = display_text(o, OPENER_CHARS);
        }
    }
    for Strict(a) in &mut m.actions {
        cut_url_opt(&mut a.url);
    }
    for v in &mut m.visits {
        cut_url(&mut v.url);
    }
    for Strict(n) in &mut m.network {
        cut_url(&mut n.url);
    }
    serde_json::to_value(m).map_err(|e| UiError::internal(e.to_string()))
}

/// The audit fields kept (strings), with the most characters each shows.
const AUDIT_TEXT: [(&str, usize); 17] = [
    ("ts", 40),
    ("since", 40),
    ("event", 40),
    ("via", 10),
    ("device", 40),
    ("deviceName", NAME_CHARS),
    ("channel", 20),
    ("method", 60),
    ("outcome", 60),
    ("sessionId", 64),
    ("recordingId", 64),
    ("confirmId", 64),
    ("argv0", 40),
    ("profile", NAME_CHARS),
    ("why", 300),
    ("reason", 300),
    ("error", 300),
];
/// The audit fields kept (counts; `count` is `call.repeated`'s, phase 5 design, item 3a-59).
const AUDIT_NUMBERS: [&str; 3] = ["seq", "theirs", "count"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuditTail {
    events: Vec<Map<String, Value>>,
}

/// The relay's audit tail as the page gets it: at most `limit` events, each with only the
/// fields the relay's audit writes (`relay/audit.rs`), its words escaped and cut, any other
/// field (or one of another type) left out.
pub fn remote_audit(v: Value, limit: usize) -> Result<Value, UiError> {
    let tail: AuditTail = serde_json::from_value(v)
        .map_err(|_| UiError::new("remote_failed", "the relay's audit is malformed"))?;
    if tail.events.len() > limit {
        return Err(UiError::new(
            "remote_failed",
            "the relay sent more audit lines than asked for",
        ));
    }
    let events: Vec<Value> = tail
        .events
        .into_iter()
        .map(|e| {
            let mut out = Map::new();
            for (k, max) in AUDIT_TEXT {
                if let Some(s) = e.get(k).and_then(Value::as_str) {
                    out.insert(k.into(), Value::String(display_text(s, max)));
                }
            }
            for k in AUDIT_NUMBERS {
                if let Some(n) = e.get(k).and_then(Value::as_u64) {
                    out.insert(k.into(), n.into());
                }
            }
            Value::Object(out)
        })
        .collect();
    Ok(serde_json::json!({ "events": events }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::paths_in;
    use crate::recording::replay::model::testkit::{command, frame as index_frame, plant, T1};
    use serde_json::json;

    const ID: &str = "r_aaaaaaaa";

    /// A local recording's model, as a remote daemon sends it.
    fn local_model() -> Value {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let actions = vec![
            command(1, 1, "open", true, None),
            command(2, 2, "click", false, Some("timeout: x")),
        ];
        plant(
            &paths,
            ID,
            &actions,
            &[index_frame(1, 1), index_frame(2, 2), index_frame(2, 3)],
        );
        crate::recording::replay::model_json(&paths, ID).unwrap()
    }

    /// The model a remote daemon makes comes through as it is: the types are the same.
    #[test]
    fn a_remote_model_comes_through_as_the_local_one() {
        let local = local_model();
        assert!(local["views"][0]["tabs"][T1]["before"]["kind"].is_string());
        assert_eq!(remote_model(local.clone(), ID).unwrap(), local);
    }

    #[test]
    fn a_remote_model_is_taken_as_types_and_cleaned() {
        let local = local_model();
        // Unknown fields, anywhere: refused.
        for path in [
            "",
            "/manifest",
            "/actions/0",
            "/incidents/0",
            "/views/0",
            "/views/0/tabs/0123456789ABCDEF0123456789ABCDEF",
            "/views/0/tabs/0123456789ABCDEF0123456789ABCDEF/before",
            "/tabInfo/0",
        ] {
            let mut m = local.clone();
            m.pointer_mut(path).unwrap()["script"] = json!("<b>");
            let e = remote_model(m, ID).unwrap_err();
            assert_eq!(e.code, "remote_failed", "{path}");
            // The code stays; the message says a newer relay may be why.
            assert!(
                e.message.contains("relay is newer"),
                "{path}: {}",
                e.message
            );
        }
        // Another recording, a tab that is no target id, views that do not fit.
        let e = remote_model(local.clone(), "r_bbbbbbbb").unwrap_err();
        assert_eq!(e.code, "remote_failed");
        let mut m = local.clone();
        m["tabs"][0] = json!("../x");
        assert_eq!(remote_model(m, ID).unwrap_err().code, "remote_failed");
        // A tab named so everywhere (its views and names agree): still no target id.
        let m: Value = serde_json::from_str(&local.to_string().replace(T1, "../x")).unwrap();
        assert_eq!(remote_model(m, ID).unwrap_err().code, "remote_failed");
        let mut m = local.clone();
        m["views"][0]["network"] = json!([0, 5]);
        assert_eq!(remote_model(m, ID).unwrap_err().code, "remote_failed");
        let mut m = local.clone();
        m["views"].as_array_mut().unwrap().pop();
        assert_eq!(remote_model(m, ID).unwrap_err().code, "remote_failed");
        // Too many lines.
        let mut m = local.clone();
        let line = json!({ "ts": "t", "targetId": T1, "level": "log", "text": "x" });
        m["console"] = Value::Array(vec![line; MAX_MODEL_ITEMS + 1]);
        assert_eq!(remote_model(m, ID).unwrap_err().code, "too_large");
        // Names escaped (once), frame names a writer does not make dropped.
        let mut m = local.clone();
        m["manifest"]["sessionName"] = json!("세션\u{202e}gpj.exe");
        m["manifest"]["profile"] = json!("already\\u{202e}escaped");
        m["actions"][0]["frameBefore"] = json!("../../etc/passwd");
        m["incidents"][0]["frameAfter"] = json!(format!("{T1}/x.png"));
        m["views"][0]["tabs"][T1]["before"] =
            json!({ "kind": "frame", "name": "/abs.jpg", "ts": "t", "url": null });
        let out = remote_model(m, ID).unwrap();
        assert_eq!(out["manifest"]["sessionName"], "세션\\u{202e}gpj.exe");
        assert_eq!(out["manifest"]["profile"], "already\\u{202e}escaped");
        assert!(out["actions"][0].get("frameBefore").is_none());
        assert_eq!(out["incidents"][0]["frameAfter"], Value::Null);
        assert_eq!(out["views"][0]["tabs"][T1]["before"]["kind"], "missing");
    }

    /// A tab's label is escaped and cut as a name; every address is cut.
    #[test]
    fn a_remote_models_labels_are_escaped_and_addresses_cut() {
        let local = local_model();
        let long = format!("https://x.example/{}", "a".repeat(MAX_URL_CHARS * 2));
        let mut m = local.clone();
        m["tabInfo"][0]["label"] = json!(format!("팝업 · a\u{202e}b{}", "c".repeat(1000)));
        m["tabInfo"][0]["firstUrl"] = json!(long);
        m["tabInfo"][0]["opener"] = json!("o".repeat(500));
        m["actions"][0]["url"] = json!(long);
        m["views"][0]["tabs"][T1]["url"] = json!(long);
        m["views"][0]["tabs"][T1]["before"] =
            json!({ "kind": "frame", "name": format!("{T1}/000001.jpg"), "ts": "t", "url": long });
        m["visits"] = json!([{ "ts": "t", "targetId": T1, "url": long, "by": "human" }]);
        m["network"] = json!([{ "ts": "t", "targetId": T1, "method": "GET", "url": long,
                                "status": 200, "bytes": 1, "durationMs": 1, "error": null }]);
        let out = remote_model(m, ID).unwrap();
        let label = out["tabInfo"][0]["label"].as_str().unwrap();
        assert!(label.starts_with("팝업 · a\\u{202e}b"), "{label}");
        assert!(label.chars().count() <= LABEL_CHARS + 1, "{}", label.len());
        for p in [
            "/tabInfo/0/firstUrl",
            "/actions/0/url",
            &format!("/views/0/tabs/{T1}/url"),
            &format!("/views/0/tabs/{T1}/before/url"),
            "/visits/0/url",
            "/network/0/url",
        ] {
            let u = out
                .pointer(p)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{p}"));
            assert!(u.chars().count() <= MAX_URL_CHARS + 1, "{p}: {}", u.len());
            assert!(u.starts_with("https://x.example/aaa"), "{p}");
        }
        assert!(
            out["tabInfo"][0]["opener"]
                .as_str()
                .unwrap()
                .chars()
                .count()
                <= 65
        );
    }

    #[test]
    fn the_audit_keeps_its_own_fields_as_text() {
        let v = json!({ "events": [
            { "ts": "2026-12-07T00:00:00Z", "event": "call", "deviceName": "x\u{202e}<b>",
              "method": "session.list", "seq": 4, "script": "<img>", "why": ["array"] },
        ]});
        let out = remote_audit(v, 10).unwrap();
        assert_eq!(
            out,
            json!({ "events": [{ "ts": "2026-12-07T00:00:00Z", "event": "call",
                "deviceName": "x\\u{202e}<b>", "method": "session.list", "seq": 4 }] })
        );
        let many = json!({ "events": vec![json!({}); 3] });
        assert_eq!(remote_audit(many, 2).unwrap_err().code, "remote_failed");
        let odd = json!({ "events": [], "more": 1 });
        assert_eq!(remote_audit(odd, 2).unwrap_err().code, "remote_failed");
    }
}
