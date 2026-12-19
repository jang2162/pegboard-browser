//! What the replay page is given: one recording's manifest, actions, navigation, screen
//! indexes and (when recorded) network and console lines, where its incidents are, and for
//! every action and every tab the page can show, which screen to show before and after it.
//!
//! Every judgment is made here (`views`); the page only draws what it is given, so the rules
//! below are the ones the unit tests cover.
//!
//! Everything is read as the store reads it: only a real directory named like a recording id,
//! only regular files (a symbolic link is never followed), a line that is not one record is
//! skipped. Frame names that are not `<targetId>/<file>` as the writer makes them are left
//! out, so the page never asks for anything else.
//!
//! `seq` is the order entries were written, `ts` when they happened (a person's action may be
//! written after a later command): actions and incidents are in time order (`ts`, then `seq`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::actionlog::{recording_dir, ActionEntry, EntryKind, Manifest, ScreenStatus};
use crate::paths::Paths;
use crate::recording::format::{
    jsonl_lines, ConsoleLine, FrameKind, IndexLine, NavEvent, NavLine, NetworkLine,
};
use crate::recording::screen::{valid_frame_name, valid_target_id};
use crate::recording::store::{is_denied, is_failed};

/// Something a person reviewing a recording looks for first.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Incident {
    pub seq: u64,
    pub ts: String,
    /// `failed`, `denied` (the policy or the command grammar refused it) or `human` (a
    /// person did, or may have done, something in a session tab).
    pub kind: &'static str,
    pub target_id: Option<String>,
    pub frame_before: Option<String>,
    pub frame_after: Option<String>,
}

/// What the page shows for a tab at some moment.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Screen {
    /// The frame `<targetId>/<file>` (its file is there), taken at `ts` on `url`. `late`: no
    /// capture came right after the command (it left a screen-off page and the screen was
    /// still waiting for the new page to paint); this is the tab's first frame after it
    /// ended ("직후 캡처 없음 · <시각>의 화면").
    Frame {
        name: String,
        ts: String,
        url: Option<String>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        late: bool,
    },
    /// "화면 기록 꺼짐": the tab was on a screen-off domain.
    Off,
    /// "화면 기록 멈춤(녹화 하나 1GB)".
    Capped,
    /// "화면 지워짐": the retention rules deleted the screen.
    Pruned,
    /// "화면 없음".
    Missing,
}

/// One tab around one action.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabView {
    /// The tab's address at the action (its last navigation then), if known.
    pub url: Option<String>,
    /// Its address at the moment "after" stands for, when it went elsewhere (the tab's name
    /// on the screen after a navigation is that page's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_url: Option<String>,
    pub before: Screen,
    /// Only when it differs from `before` (the page shows `before` otherwise).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Screen>,
}

/// What the page shows for one action (same position as in `actions`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionView {
    pub seq: u64,
    /// The moment "after" stands for: the next action's time, else the recording's end
    /// (None while it runs: everything recorded so far).
    pub after_ts: Option<String>,
    /// The tabs of `ReplayModel::tabs` that have appeared by `after_ts`.
    pub tabs: BTreeMap<String, TabView>,
    /// `[from, to)` in `network` / `console`: the lines after the previous action, up to
    /// `after_ts`.
    pub network: [usize; 2],
    pub console: [usize; 2],
}

/// How the page names a tab when it has no address for the moment shown: never by its id.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabInfo {
    pub target_id: String,
    /// The host of the tab's first address in the recording (`127.0.0.1:8765`), `탭 n`
    /// when none is known, `팝업 · ...` for a tab another one opened.
    pub label: String,
    pub first_url: Option<String>,
    /// The tab that opened it.
    pub opener: Option<String>,
}

/// A page a tab went to (navigation.jsonl, addresses as logged: no query, fragment or
/// userinfo).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    pub ts: String,
    pub target_id: String,
    pub url: String,
    /// `human` (a person's intervention entry is this navigation), `command` (during a
    /// command or within `GRACE` after it) or `other`.
    pub by: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayModel {
    pub manifest: Manifest,
    /// In time order.
    pub actions: Vec<ActionEntry>,
    /// In time order. Not sent to the page (`views` holds what it needs).
    #[serde(skip)]
    pub navigation: Vec<NavLine>,
    /// Target id -> its screen index (markers, and lines naming a well-formed frame file).
    /// Not sent to the page.
    #[serde(skip)]
    pub screens: BTreeMap<String, Vec<IndexLine>>,
    /// In time order.
    pub network: Vec<NetworkLine>,
    /// In time order.
    pub console: Vec<ConsoleLine>,
    /// In time order.
    pub incidents: Vec<Incident>,
    /// The first incident, else None (the page starts at the beginning).
    pub start_seq: Option<u64>,
    /// The recording's tabs, in the order they first appear.
    pub tabs: Vec<String>,
    /// Same order as `tabs`.
    pub tab_info: Vec<TabInfo>,
    /// In time order.
    pub visits: Vec<Visit>,
    /// One per action.
    pub views: Vec<ActionView>,
}

/// A time as a string that sorts as the time does: an RFC 3339 UTC time
/// (`2026-11-17T10:00:00.12Z`, a fraction of 1 to 9 digits or none) with its fraction filled
/// to nine digits. Anything else is left as it is.
pub fn ts_key(ts: &str) -> String {
    let normal = (|| {
        let body = ts.strip_suffix('Z')?;
        let (secs, frac) = match body.split_once('.') {
            Some((secs, frac)) if !frac.is_empty() => (secs, frac),
            Some(_) => return None,
            None => (body, ""),
        };
        let ok = secs.len() == 19 && frac.len() <= 9 && frac.bytes().all(|b| b.is_ascii_digit());
        ok.then(|| format!("{secs}.{frac:0<9}"))
    })();
    normal.unwrap_or_else(|| ts.to_string())
}

/// What the screen of a tab was at some time.
#[derive(Debug, PartialEq)]
pub enum FrameAt<'a> {
    Frame(&'a IndexLine),
    /// The tab was on a screen-off domain ("화면 기록 꺼짐").
    Off,
    /// The recording had reached its size limit ("화면 기록 멈춤").
    Capped,
    /// No frame shows it ("화면 없음").
    Missing,
}

/// The frame to show for tab `target` at `ts`: the latest index line with a file at or
/// before `ts`, unless something came after it:
/// - a `capped` marker at or before `ts`: `Capped` (no frame is written after it);
/// - an `off` marker after the frame (or with no frame before it): `Off`, until the next frame;
/// - a navigation of that tab after the frame and before `ts`: `Missing` (the frame shows
///   the page before).
///
/// `ts` stands for "just before" something (an action, or the next action), so a navigation
/// at `ts` itself has not reached the screen yet: the frame before it still shows (a
/// person's navigation is judged at its own time, and its screen before is the page it
/// left). Of two lines with the same time the later one in the index counts; a frame with
/// the same time as a navigation is taken to show the new page. Nothing at or before `ts`:
/// `Missing`.
pub fn frame_at<'a>(
    index: &'a [IndexLine],
    navigation: &[NavLine],
    target: &str,
    ts: &str,
) -> FrameAt<'a> {
    let tab = Tab::new(index, navigation, target, HashSet::new());
    tab.frame_at(&ts_key(ts))
}

/// One tab's index and navigation with their time keys, for many `frame_at` questions.
struct Tab<'a> {
    /// Index lines that count (markers and frames), sorted by time (lines with the same time
    /// in index order).
    lines: Vec<(String, &'a IndexLine)>,
    /// The time of the first `capped` marker.
    capped: Option<String>,
    /// Keys of the tab's navigations, sorted.
    navigated: Vec<String>,
    /// (key, url) of the tab's navigations with an address, sorted.
    urls: Vec<(String, String)>,
    /// The hosts of the addresses its `off` markers name.
    off_hosts: HashSet<String>,
    /// The frame files present in its directory.
    files: HashSet<String>,
}

impl<'a> Tab<'a> {
    fn new(
        index: &'a [IndexLine],
        navigation: &[NavLine],
        target: &str,
        files: HashSet<String>,
    ) -> Tab<'a> {
        let mut lines: Vec<(String, &IndexLine)> = index
            .iter()
            .filter(|l| matches!(l.kind, FrameKind::Off | FrameKind::Capped) || l.file.is_some())
            .map(|l| (ts_key(&l.ts), l))
            .collect();
        // Stable: of lines with the same time the later one in the index stays later.
        lines.sort_by(|a, b| a.0.cmp(&b.0));
        let capped = lines
            .iter()
            .find(|(_, l)| l.kind == FrameKind::Capped)
            .map(|(k, _)| k.clone());
        let mine = || {
            navigation
                .iter()
                .filter(move |n| n.target_id == target && n.event == NavEvent::Navigated)
        };
        let mut navigated: Vec<String> = mine().map(|n| ts_key(&n.ts)).collect();
        navigated.sort();
        let mut urls: Vec<(String, String)> = mine()
            .filter_map(|n| Some((ts_key(&n.ts), n.url.clone()?)))
            .collect();
        urls.sort_by(|a, b| a.0.cmp(&b.0));
        let off_hosts = lines
            .iter()
            .filter(|(_, l)| l.kind == FrameKind::Off)
            .filter_map(|(_, l)| host_of(l.url.as_deref()?))
            .collect();
        Tab {
            lines,
            capped,
            navigated,
            urls,
            off_hosts,
            files,
        }
    }

    fn frame_at(&self, at: &str) -> FrameAt<'a> {
        if self.capped.as_deref().is_some_and(|c| c <= at) {
            return FrameAt::Capped;
        }
        // The last line at or before `at`.
        let n = self.lines.partition_point(|(k, _)| k.as_str() <= at);
        let Some((key, line)) = n.checked_sub(1).map(|i| &self.lines[i]) else {
            return FrameAt::Missing;
        };
        let (key, line) = (key.as_str(), *line);
        if line.kind == FrameKind::Off {
            return FrameAt::Off;
        }
        // The first navigation strictly after the frame, if it is before `at` (one at `at`
        // itself has not reached the screen yet).
        let next = self.navigated.partition_point(|k| k.as_str() <= key);
        match self.navigated.get(next) {
            Some(k) if k.as_str() < at => FrameAt::Missing,
            _ => FrameAt::Frame(line),
        }
    }

    /// The screen "after" a command of this tab that started on a screen-off page and named
    /// no frame after it: the tab's first index line from `from` (the command's end) to
    /// `until`, when that line is a frame whose file is there, not after a `capped` marker,
    /// and not on a host one of the tab's `off` markers names. Anything else (an `off` or
    /// `capped` marker first, nothing in time, a frame of an off host): none.
    fn late_after(&self, target: &str, from: &str, until: &str) -> Option<Screen> {
        let i = self.lines.partition_point(|(k, _)| k.as_str() < from);
        let (key, line) = self.lines.get(i)?;
        if key.as_str() > until || line.kind == FrameKind::Off || line.kind == FrameKind::Capped {
            return None;
        }
        if self.capped.as_deref().is_some_and(|c| c <= key.as_str()) {
            return None;
        }
        let host = host_of(line.url.as_deref()?)?;
        if self.off_hosts.contains(&host) {
            return None;
        }
        let file = line.file.as_ref()?;
        self.files.contains(file).then(|| Screen::Frame {
            name: format!("{target}/{file}"),
            ts: line.ts.clone(),
            url: line.url.clone(),
            late: true,
        })
    }

    /// The tab's address at `at`: its last navigation then.
    fn url_at(&self, at: &str) -> Option<String> {
        let n = self.urls.partition_point(|(k, _)| k.as_str() <= at);
        n.checked_sub(1).map(|i| self.urls[i].1.clone())
    }

    /// The screen at `at` as the page shows it.
    fn screen_at(&self, target: &str, at: &str) -> Screen {
        match self.frame_at(at) {
            FrameAt::Frame(line) => {
                let file = line.file.clone().unwrap_or_default();
                if self.files.contains(&file) {
                    Screen::Frame {
                        name: format!("{target}/{file}"),
                        ts: line.ts.clone(),
                        url: line.url.clone(),
                        late: false,
                    }
                } else {
                    Screen::Missing
                }
            }
            FrameAt::Off => Screen::Off,
            FrameAt::Capped => Screen::Capped,
            FrameAt::Missing => Screen::Missing,
        }
    }

    /// A frame an action names (`<target>/<file>`), when it is of this tab (`target`) and
    /// its file is there.
    fn named(&self, target: &str, name: &str, ts: &str, url: &Option<String>) -> Screen {
        let present = name
            .split_once('/')
            .is_some_and(|(t, file)| t == target && self.files.contains(file));
        if present {
            Screen::Frame {
                name: name.to_string(),
                ts: ts.to_string(),
                url: url.clone(),
                late: false,
            }
        } else {
            Screen::Missing
        }
    }
}

/// Opens a regular file for reading, never through a symbolic link (and without waiting on a
/// FIFO).
pub(crate) fn open_regular(path: &Path) -> std::io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(Error::new(ErrorKind::InvalidInput, "not a regular file"));
    }
    Ok(file)
}

/// Whether `path` is a directory itself (not a link to one).
pub(crate) fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// `<recordings>/<id>`, when `id` is a recording id and that is a real directory.
pub(crate) fn real_recording_dir(paths: &Paths, id: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = recording_dir(paths, id)?;
    if !is_real_dir(&dir) {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!("no recording {id}"),
        ));
    }
    Ok(dir)
}

/// The lines of an optional JSON-lines file (missing: none).
fn optional_lines<T: DeserializeOwned>(path: &Path) -> std::io::Result<Vec<T>> {
    match open_regular(path) {
        Ok(file) => jsonl_lines(file),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Whether frame `<target>/<file>` of the recording in `dir` is one the writer wrote while
/// the screen was recorded (phase 5 S10: what leaves the machine for another device). Its
/// tab's index (a real `screen/<target>/` directory, a regular `index.jsonl`) must name the
/// file in a frame line (not an `off` or `capped` marker), and that line's address must be
/// neither screen-off by `screen_off` (the machine's rules now) nor on a host, or a subdomain
/// of a host, that one of the tab's `off` markers names. A file no index line names, as one
/// left from a screen-off page would be, is never one.
pub(crate) fn frame_recorded(
    dir: &Path,
    target: &str,
    file: &str,
    screen_off: impl Fn(&str) -> bool,
) -> std::io::Result<bool> {
    if !valid_frame_name(&format!("{target}/{file}")) {
        return Ok(false);
    }
    let screen = dir.join("screen");
    let tab = screen.join(target);
    if !is_real_dir(&screen) || !is_real_dir(&tab) {
        return Ok(false);
    }
    let index: Vec<IndexLine> = optional_lines(&tab.join("index.jsonl"))?;
    let off_hosts: Vec<String> = index
        .iter()
        .filter(|l| l.kind == FrameKind::Off)
        .filter_map(|l| bare_host(l.url.as_deref()?))
        .collect();
    let off_host = |url: &str| {
        bare_host(url).is_some_and(|h| {
            off_hosts
                .iter()
                .any(|o| h == *o || h.strip_suffix(o.as_str()).is_some_and(|p| p.ends_with('.')))
        })
    };
    let mut lines = index
        .iter()
        .filter(|l| l.file.as_deref() == Some(file))
        .peekable();
    if lines.peek().is_none() {
        return Ok(false);
    }
    Ok(lines.all(|l| {
        matches!(
            l.kind,
            FrameKind::Change | FrameKind::Before | FrameKind::After
        ) && l
            .url
            .as_deref()
            // A frame line without its address cannot be judged: not served.
            .is_some_and(|u| !screen_off(u) && !off_host(u))
    }))
}

/// The host of an address, lower case, without its port.
fn bare_host(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    u.host_str()
        .filter(|h| !h.is_empty())
        .map(|h| h.to_ascii_lowercase())
}

/// A frame name kept only when it is one the writer makes.
fn checked_frame(name: Option<String>) -> Option<String> {
    name.filter(|n| valid_frame_name(n))
}

/// The screen indexes under `<dir>/screen` (real directories named like a target id), and
/// the frame files present in each (regular files with a frame's name).
// One caller takes the pair apart at once: a named type would say no more than this comment.
#[allow(clippy::type_complexity)]
fn read_screens(
    dir: &Path,
) -> std::io::Result<(
    BTreeMap<String, Vec<IndexLine>>,
    HashMap<String, HashSet<String>>,
)> {
    let mut screens = BTreeMap::new();
    let mut files = HashMap::new();
    let screen = dir.join("screen");
    if !is_real_dir(&screen) {
        return Ok((screens, files));
    }
    for entry in std::fs::read_dir(&screen)? {
        let entry = entry?;
        let Some(target) = entry.file_name().to_str().map(String::from) else {
            continue;
        };
        if !valid_target_id(&target) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let lines: Vec<IndexLine> = optional_lines(&entry.path().join("index.jsonl"))?;
        let lines = lines
            .into_iter()
            .filter(|l| match (&l.kind, &l.file) {
                (FrameKind::Off | FrameKind::Capped, _) => true,
                (_, Some(file)) => valid_frame_name(&format!("{target}/{file}")),
                (_, None) => false,
            })
            .collect();
        let mut present = HashSet::new();
        for f in std::fs::read_dir(entry.path())? {
            let f = f?;
            let Some(name) = f.file_name().to_str().map(String::from) else {
                continue;
            };
            if f.file_type().is_ok_and(|t| t.is_file())
                && valid_frame_name(&format!("{target}/{name}"))
            {
                present.insert(name);
            }
        }
        files.insert(target.clone(), present);
        screens.insert(target, lines);
    }
    Ok((screens, files))
}

fn incident_kind(e: &ActionEntry) -> Option<&'static str> {
    if e.kind == EntryKind::Human {
        Some("human")
    } else if is_denied(e) {
        Some("denied")
    } else if is_failed(e) {
        Some("failed")
    } else {
        None
    }
}

/// The recording's tabs (target ids of actions, navigation and screens) in the order they
/// first appear, with that time's key.
fn tabs_of(
    actions: &[ActionEntry],
    navigation: &[NavLine],
    screens: &BTreeMap<String, Vec<IndexLine>>,
) -> Vec<(String, String)> {
    let mut first: BTreeMap<String, String> = BTreeMap::new();
    let mut see = |target: &str, key: String| {
        if !valid_target_id(target) {
            return;
        }
        let e = first
            .entry(target.to_string())
            .or_insert_with(|| key.clone());
        if key < *e {
            *e = key;
        }
    };
    for a in actions {
        if let Some(t) = &a.target_id {
            see(t, ts_key(&a.ts));
        }
    }
    for n in navigation {
        see(&n.target_id, ts_key(&n.ts));
    }
    for (t, index) in screens {
        if let Some(key) = index.iter().map(|l| ts_key(&l.ts)).min() {
            see(t, key);
        }
    }
    let mut tabs: Vec<(String, String)> = first.into_iter().collect();
    tabs.sort_by(|a, b| (&a.1, &a.0).cmp(&(&b.1, &b.0)));
    tabs
}

/// After every key, so "after" the last action of a running recording is everything so far.
const END: &str = "9999-12-31T23:59:59.999999999";

/// How long after a command's end its tab's first frame still counts as the screen right
/// after it, when no capture came (`Screen::Frame::late`).
const LATE_AFTER_MS: i64 = 3000;

/// How long before a person's navigation entry its navigation line may be (the recorder
/// writes the two from the same event, the line first).
const HUMAN_NAV_MS: i64 = 1000;

/// How long after a command a navigation still counts as the command's (the recorder's
/// own rule for a person's intervention, `events::GRACE`).
const COMMAND_GRACE_MS: i64 = 1000;

/// The host (and port) of `url`, as the page shows it (`127.0.0.1:8765`); none for an
/// address without a host (`about:blank`).
pub fn host_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str().filter(|h| !h.is_empty())?;
    Some(match u.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    })
}

/// The key of `ts` moved by `ms` milliseconds; none when `ts` is not an RFC 3339 time.
fn shifted_key(ts: &str, ms: i64) -> Option<String> {
    use time::format_description::well_known::Rfc3339;
    let t = time::OffsetDateTime::parse(ts, &Rfc3339).ok()?;
    let moved = (t + time::Duration::milliseconds(ms)).to_offset(time::UtcOffset::UTC);
    moved.format(&Rfc3339).ok().map(|s| ts_key(&s))
}

/// For each action, the moment its screen "before" is judged at (and the previous action's
/// "after"): its time, except for a person's navigation, which is judged at its navigation
/// line's time (written just before the entry, from the same event). Also which navigation
/// lines are a person's.
fn moments(actions: &[ActionEntry], navigation: &[NavLine]) -> (Vec<String>, HashSet<usize>) {
    let nav_keys: Vec<String> = navigation.iter().map(|n| ts_key(&n.ts)).collect();
    let mut human_navs = HashSet::new();
    let keys = actions
        .iter()
        .map(|a| {
            let key = ts_key(&a.ts);
            if a.kind != EntryKind::Human {
                return key;
            }
            let (Some(target), Some(url)) = (a.target_id.as_deref(), a.url.as_deref()) else {
                return key;
            };
            let Some(earliest) = shifted_key(&a.ts, -HUMAN_NAV_MS) else {
                return key;
            };
            // The latest navigation of that tab to that address, at or before the entry.
            let found = (0..navigation.len()).rev().find(|&i| {
                let n = &navigation[i];
                nav_keys[i] <= key
                    && nav_keys[i] >= earliest
                    && n.event == NavEvent::Navigated
                    && n.target_id == target
                    && n.url.as_deref() == Some(url)
            });
            match found {
                Some(i) => {
                    human_navs.insert(i);
                    nav_keys[i].clone()
                }
                None => key,
            }
        })
        .collect();
    (keys, human_navs)
}

/// How each tab is named when the page has no address for it at the moment shown.
fn tab_info(
    tabs: &[(String, String)],
    actions: &[ActionEntry],
    navigation: &[NavLine],
    screens: &BTreeMap<String, Vec<IndexLine>>,
) -> Vec<TabInfo> {
    tabs.iter()
        .enumerate()
        .map(|(n, (target, _))| {
            let with_host = |u: &Option<String>| u.clone().filter(|u| host_of(u).is_some());
            let from_nav = navigation
                .iter()
                .filter(|l| &l.target_id == target && l.event != NavEvent::Closed)
                .find_map(|l| with_host(&l.url));
            let from_screen = || {
                let mut lines: Vec<&IndexLine> = screens.get(target)?.iter().collect();
                lines.sort_by_cached_key(|l| ts_key(&l.ts));
                lines.into_iter().find_map(|l| with_host(&l.url))
            };
            let from_actions = || {
                actions
                    .iter()
                    .filter(|a| a.target_id.as_deref() == Some(target.as_str()))
                    .find_map(|a| with_host(&a.url))
            };
            let first_url = from_nav.or_else(from_screen).or_else(from_actions);
            let opener = navigation
                .iter()
                .find(|l| &l.target_id == target && l.opener.is_some())
                .and_then(|l| l.opener.clone());
            let base = first_url
                .as_deref()
                .and_then(host_of)
                .unwrap_or_else(|| format!("탭 {}", n + 1));
            TabInfo {
                target_id: target.clone(),
                label: if opener.is_some() {
                    format!("팝업 · {base}")
                } else {
                    base
                },
                first_url,
                opener,
            }
        })
        .collect()
}

/// The pages the tabs went to, and who took them there.
fn visits(
    actions: &[ActionEntry],
    navigation: &[NavLine],
    human_navs: &HashSet<usize>,
) -> Vec<Visit> {
    let windows: Vec<(String, String)> = actions
        .iter()
        .filter(|a| a.kind != EntryKind::Human)
        .filter_map(|a| {
            let end = shifted_key(&a.ts, a.duration_ms as i64 + COMMAND_GRACE_MS)?;
            Some((ts_key(&a.ts), end))
        })
        .collect();
    navigation
        .iter()
        .enumerate()
        .filter(|(_, n)| n.event == NavEvent::Navigated && valid_target_id(&n.target_id))
        .filter_map(|(i, n)| {
            let url = n.url.clone()?;
            let key = ts_key(&n.ts);
            let by = if human_navs.contains(&i) {
                "human"
            } else if windows.iter().any(|(from, to)| *from <= key && key <= *to) {
                "command"
            } else {
                "other"
            };
            Some(Visit {
                ts: n.ts.clone(),
                target_id: n.target_id.clone(),
                url,
                by,
            })
        })
        .collect()
}

/// What the page shows around each action, for every tab. `moments[i]` is the moment
/// action `i` is judged at (see `moments`).
// Every argument is a part of the recording already read; one caller passes them all.
#[allow(clippy::too_many_arguments)]
fn views(
    manifest: &Manifest,
    actions: &[ActionEntry],
    moments: &[String],
    tabs: &[(String, String)],
    tab: &HashMap<&str, Tab<'_>>,
    network: &[NetworkLine],
    console: &[ConsoleLine],
) -> Vec<ActionView> {
    let pruned = manifest.screen == ScreenStatus::Pruned;
    let net_keys: Vec<String> = network.iter().map(|l| ts_key(&l.ts)).collect();
    let con_keys: Vec<String> = console.iter().map(|l| ts_key(&l.ts)).collect();
    let range = |keys: &[String], from: Option<&str>, to: &str| {
        let start = from.map_or(0, |f| keys.partition_point(|k| k.as_str() <= f));
        let end = keys.partition_point(|k| k.as_str() <= to).max(start);
        [start, end]
    };
    let mut out = Vec::with_capacity(actions.len());
    for (i, a) in actions.iter().enumerate() {
        let after_ts = match actions.get(i + 1) {
            Some(next) => Some(next.ts.clone()),
            None => manifest.ended_at.clone(),
        };
        let before_key = moments[i].clone();
        let after_key = match moments.get(i + 1) {
            Some(next) => next.clone(),
            None => manifest.ended_at.as_deref().map_or(END.to_string(), ts_key),
        };
        // A command's end, for the screen right after it when no capture came.
        let end_key = (a.kind != EntryKind::Human)
            .then(|| shifted_key(&a.ts, a.duration_ms as i64))
            .flatten();
        let mut by_tab = BTreeMap::new();
        for (t, first) in tabs {
            // Not there yet (a tab opened later): nothing to show.
            if *first > after_key {
                continue;
            }
            let Some(view) = tab.get(t.as_str()) else {
                continue;
            };
            let own = a.target_id.as_deref() == Some(t.as_str());
            let (before, after) = if pruned {
                (Screen::Pruned, Screen::Pruned)
            } else {
                let before = match (&a.frame_before, own) {
                    (Some(name), true) => view.named(t, name, &a.ts, &a.url),
                    _ => view.screen_at(t, &before_key),
                };
                let started_off = own
                    && a.frame_before.is_none()
                    && matches!(view.frame_at(&before_key), FrameAt::Off);
                let after = match (&a.frame_after, own, &end_key) {
                    (Some(name), true, _) => view.named(t, name, &a.ts, &a.url),
                    // It left a screen-off page and no capture came: the first frame after
                    // it, if one came soon enough; never a frame of a later moment.
                    (None, true, Some(end)) if started_off => {
                        let soon = shifted_key(&a.ts, a.duration_ms as i64 + LATE_AFTER_MS)
                            .unwrap_or_else(|| end.clone());
                        let until = soon.min(after_key.clone());
                        match view.late_after(t, end, &until) {
                            Some(late) => late,
                            None => match view.screen_at(t, &after_key) {
                                Screen::Frame { .. } => Screen::Missing,
                                other => other,
                            },
                        }
                    }
                    _ => view.screen_at(t, &after_key),
                };
                (before, after)
            };
            by_tab.insert(
                t.clone(),
                TabView {
                    url: view.url_at(&before_key),
                    after_url: Some(view.url_at(&after_key))
                        .filter(|u| *u != view.url_at(&before_key))
                        .flatten(),
                    after: (after != before).then_some(after),
                    before,
                },
            );
        }
        let from = i.checked_sub(1).map(|p| moments[p].clone());
        out.push(ActionView {
            seq: a.seq,
            after_ts,
            tabs: by_tab,
            network: range(&net_keys, from.as_deref(), &after_key),
            console: range(&con_keys, from.as_deref(), &after_key),
        });
    }
    out
}

/// The replay data of recording `recording_id`. A missing or unreadable recording is an
/// error (`NotFound` when it is not there).
pub fn build(paths: &Paths, recording_id: &str) -> std::io::Result<ReplayModel> {
    let dir = real_recording_dir(paths, recording_id)?;
    let mut manifest: Manifest =
        serde_json::from_reader(open_regular(&dir.join("manifest.json"))?).map_err(Error::other)?;
    if manifest.recording_id != recording_id {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "the manifest names another recording",
        ));
    }
    // The name an agent chose and the profile, as the confirmation dialog shows them: no
    // control, format or invisible character reaches a page.
    manifest.session_name = crate::confirm::details::display_text(
        &manifest.session_name,
        crate::confirm::details::NAME_CHARS,
    );
    manifest.profile = crate::confirm::details::display_text(
        &manifest.profile,
        crate::confirm::details::NAME_CHARS,
    );
    let mut actions: Vec<ActionEntry> = jsonl_lines(open_regular(&dir.join("actions.jsonl"))?)?;
    for a in &mut actions {
        a.frame_before = checked_frame(a.frame_before.take());
        a.frame_after = checked_frame(a.frame_after.take());
    }
    actions.sort_by_cached_key(|a| (ts_key(&a.ts), a.seq));
    let incidents: Vec<Incident> = actions
        .iter()
        .filter_map(|a| {
            Some(Incident {
                seq: a.seq,
                ts: a.ts.clone(),
                kind: incident_kind(a)?,
                target_id: a.target_id.clone(),
                frame_before: a.frame_before.clone(),
                frame_after: a.frame_after.clone(),
            })
        })
        .collect();
    let mut navigation: Vec<NavLine> = optional_lines(&dir.join("navigation.jsonl"))?;
    navigation.sort_by_cached_key(|n| ts_key(&n.ts));
    let mut network: Vec<NetworkLine> = optional_lines(&dir.join("network.jsonl"))?;
    network.sort_by_cached_key(|n| ts_key(&n.ts));
    let mut console: Vec<ConsoleLine> = optional_lines(&dir.join("console.jsonl"))?;
    console.sort_by_cached_key(|n| ts_key(&n.ts));
    let (screens, mut files) = read_screens(&dir)?;
    let tabs = tabs_of(&actions, &navigation, &screens);
    let empty: Vec<IndexLine> = Vec::new();
    let per_tab: HashMap<&str, Tab<'_>> = tabs
        .iter()
        .map(|(t, _)| {
            let index = screens.get(t).unwrap_or(&empty);
            let present = files.remove(t).unwrap_or_default();
            (t.as_str(), Tab::new(index, &navigation, t, present))
        })
        .collect();
    let (moments, human_navs) = moments(&actions, &navigation);
    let views = views(
        &manifest, &actions, &moments, &tabs, &per_tab, &network, &console,
    );
    drop(per_tab);
    let tab_info = tab_info(&tabs, &actions, &navigation, &screens);
    let visits = visits(&actions, &navigation, &human_navs);
    Ok(ReplayModel {
        start_seq: incidents.first().map(|i| i.seq),
        incidents,
        tabs: tabs.into_iter().map(|(t, _)| t).collect(),
        tab_info,
        visits,
        views,
        network,
        console,
        navigation,
        actions,
        manifest,
        screens,
    })
}

/// Recordings on disk for the replay tests.
#[cfg(test)]
pub(crate) mod testkit {
    use std::path::PathBuf;

    use crate::actionlog::{write_manifest_file, ActionEntry, Manifest, ScreenStatus};
    use crate::paths::Paths;
    use crate::recording::format::{FrameKind, IndexLine};

    pub const T1: &str = "0123456789ABCDEF0123456789ABCDEF";
    pub const T2: &str = "FEDCBA9876543210FEDCBA9876543210";

    pub fn ts(sec: u32) -> String {
        format!("2026-11-17T10:00:{sec:02}Z")
    }

    pub fn command(
        seq: u64,
        sec: u32,
        command: &str,
        ok: bool,
        error: Option<&str>,
    ) -> ActionEntry {
        ActionEntry {
            seq,
            ts: ts(sec),
            session_id: "s_abcdefgh".into(),
            target_id: Some(T1.into()),
            command: command.into(),
            ok,
            error: error.map(String::from),
            frame_before: Some(format!("{T1}/{:06}.jpg", seq * 2 - 1)),
            frame_after: Some(format!("{T1}/{:06}.jpg", seq * 2)),
            ..ActionEntry::default()
        }
    }

    pub fn frame(sec: u32, n: u32) -> IndexLine {
        IndexLine {
            ts: ts(sec),
            file: Some(format!("{n:06}.jpg")),
            url: Some("https://example.test/".into()),
            width: Some(10),
            height: Some(10),
            kind: FrameKind::Change,
        }
    }

    pub fn marker(sec: u32, kind: FrameKind) -> IndexLine {
        IndexLine {
            ts: ts(sec),
            file: None,
            url: None,
            width: None,
            height: None,
            kind,
        }
    }

    /// A finished recording `id` with these actions and, for tab `T1`, these index lines
    /// (each frame file is written with a few bytes naming it).
    pub fn plant(paths: &Paths, id: &str, actions: &[ActionEntry], index: &[IndexLine]) -> PathBuf {
        let dir = paths.recordings.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = Manifest::new(id, "s_abcdefgh", "조사", "PegboardAgent", &ts(0), "c", "a");
        m.ended_at = Some(ts(59));
        m.screen = ScreenStatus::Recorded;
        write_manifest_file(&dir, &m).unwrap();
        let lines: String = actions
            .iter()
            .map(|a| serde_json::to_string(a).unwrap() + "\n")
            .collect();
        std::fs::write(dir.join("actions.jsonl"), lines).unwrap();
        let t = dir.join("screen").join(T1);
        std::fs::create_dir_all(&t).unwrap();
        let lines: String = index
            .iter()
            .map(|l| serde_json::to_string(l).unwrap() + "\n")
            .collect();
        std::fs::write(t.join("index.jsonl"), lines).unwrap();
        for l in index {
            if let Some(f) = l.file.as_ref().filter(|f| !f.contains('/')) {
                std::fs::write(t.join(f), format!("jpeg {id} {f}")).unwrap();
            }
        }
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::*;
    use super::*;
    use crate::actionlog::ScreenStatus;
    use crate::actionlog::REDACTED;
    use crate::paths::paths_in;

    const RA_ID: &str = "r_aaaaaaaa";

    fn nav(sec: u32, target: &str) -> NavLine {
        NavLine {
            ts: ts(sec),
            target_id: target.into(),
            event: NavEvent::Navigated,
            url: Some("https://example.test/next".into()),
            opener: None,
        }
    }

    #[test]
    fn model_finds_the_first_incident() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let human = ActionEntry {
            seq: 7,
            ..ActionEntry::human("s_abcdefgh", &ts(7), T1, None, "clicked", false)
        };
        let actions = vec![
            command(1, 1, "open", true, None),
            command(2, 2, "click", true, None),
            command(3, 3, "click", false, Some("timeout: no such element")),
            command(4, 4, "get", true, None),
            command(5, 5, "open", false, Some("policy_denied: not allowed")),
            command(6, 6, "eval", false, Some("argv_rejected: bad")),
            human,
        ];
        plant(&paths, "r_aaaaaaaa", &actions, &[]);
        let m = build(&paths, "r_aaaaaaaa").unwrap();
        let got: Vec<(u64, &str)> = m.incidents.iter().map(|i| (i.seq, i.kind)).collect();
        assert_eq!(
            got,
            vec![(3, "failed"), (5, "denied"), (6, "denied"), (7, "human")]
        );
        assert_eq!(m.start_seq, Some(3));
        assert_eq!(
            m.incidents[0].frame_before.as_deref(),
            Some(format!("{T1}/000005.jpg").as_str())
        );

        let fine = vec![
            command(1, 1, "open", true, None),
            command(2, 2, "click", true, None),
        ];
        plant(&paths, "r_bbbbbbbb", &fine, &[]);
        let m = build(&paths, "r_bbbbbbbb").unwrap();
        assert!(m.incidents.is_empty());
        assert_eq!(m.start_seq, None);
    }

    /// A tab that went elsewhere between an action and the next one is named by where it
    /// went on the screen after (3-3 manual check 1).
    #[test]
    fn the_screen_after_knows_where_the_tab_went() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let actions = vec![
            command(1, 1, "open", true, None),
            command(2, 5, "click", true, None),
        ];
        let dir = plant(&paths, RA_ID, &actions, &[]);
        let line = serde_json::to_string(&nav(3, T1)).unwrap() + "\n";
        std::fs::write(dir.join("navigation.jsonl"), line).unwrap();
        let m = build(&paths, RA_ID).unwrap();
        let first = &m.views[0].tabs[T1];
        assert_eq!(
            first.after_url.as_deref(),
            Some("https://example.test/next")
        );
        assert_eq!(first.url, None);
        // The second one stays there: nothing to say.
        assert_eq!(m.views[1].tabs[T1].after_url, None);
    }

    /// The session name an agent chose reaches the replay pages escaped (3-3 review).
    #[test]
    fn the_session_name_is_escaped() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let dir = plant(&paths, RA_ID, &[command(1, 1, "open", true, None)], &[]);
        let mut m: Manifest =
            serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        m.session_name = "세션\u{202e}gpj.exe\n".into();
        crate::actionlog::write_manifest_file(&dir, &m).unwrap();
        let model = build(&paths, RA_ID).unwrap();
        assert_eq!(model.manifest.session_name, "세션\\u{202e}gpj.exe\\u{a}");
    }

    #[test]
    fn incidents_follow_the_time_not_the_write_order() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        // A person's switch, written (seq 3) after a later failed command (seq 2).
        let human = ActionEntry {
            seq: 3,
            ..ActionEntry::human("s_abcdefgh", "2026-11-17T10:00:01.5Z", T1, None, "x", false)
        };
        let actions = vec![
            command(1, 1, "open", true, None),
            command(2, 2, "click", false, Some("timeout: x")),
            human,
        ];
        plant(&paths, "r_aaaaaaaa", &actions, &[]);
        let m = build(&paths, "r_aaaaaaaa").unwrap();
        let seqs: Vec<u64> = m.actions.iter().map(|a| a.seq).collect();
        assert_eq!(seqs, vec![1, 3, 2]);
        assert_eq!(m.start_seq, Some(3));
    }

    #[test]
    fn ts_keys_sort_as_times() {
        assert!(ts_key("2026-11-17T10:00:01.5Z") > ts_key("2026-11-17T10:00:01.123456Z"));
        assert!(ts_key("2026-11-17T10:00:01Z") < ts_key("2026-11-17T10:00:01.000001Z"));
        assert_eq!(
            ts_key("2026-11-17T10:00:01Z"),
            ts_key("2026-11-17T10:00:01.000Z")
        );
        assert_eq!(ts_key("garbage"), "garbage");
    }

    #[test]
    fn frame_at_rules() {
        let index = vec![
            frame(1, 1),
            frame(3, 2),
            marker(5, FrameKind::Off),
            frame(7, 3),
        ];
        let none: Vec<NavLine> = Vec::new();
        // Nothing at or before the time.
        assert_eq!(frame_at(&index, &none, T1, &ts(0)), FrameAt::Missing);
        assert_eq!(frame_at(&[], &none, T1, &ts(9)), FrameAt::Missing);
        // The latest frame at or before it.
        assert_eq!(
            frame_at(&index, &none, T1, &ts(1)),
            FrameAt::Frame(&index[0])
        );
        assert_eq!(
            frame_at(&index, &none, T1, &ts(4)),
            FrameAt::Frame(&index[1])
        );
        // An off marker after it, until the next frame.
        assert_eq!(frame_at(&index, &none, T1, &ts(5)), FrameAt::Off);
        assert_eq!(frame_at(&index, &none, T1, &ts(6)), FrameAt::Off);
        assert_eq!(
            frame_at(&index, &none, T1, &ts(8)),
            FrameAt::Frame(&index[3])
        );
        // A navigation of that tab after the frame and before the time: the frame shows the
        // page before.
        let navs = vec![nav(2, T1)];
        assert_eq!(
            frame_at(&index, &navs, T1, "2026-11-17T10:00:02.5Z"),
            FrameAt::Missing
        );
        // Changed in 3-3 (was Missing): a navigation at the time itself has not reached the
        // screen yet, so the frame before it still shows (P1: a person's link click showed
        // "화면 없음" before it).
        assert_eq!(
            frame_at(&index, &navs, T1, &ts(2)),
            FrameAt::Frame(&index[0])
        );
        assert_eq!(
            frame_at(&index, &navs, T1, &ts(3)),
            FrameAt::Frame(&index[1])
        );
        // Another tab's navigation does not count; neither does one after the time.
        let other = vec![nav(2, T2)];
        assert_eq!(
            frame_at(&index, &other, T1, &ts(2)),
            FrameAt::Frame(&index[0])
        );
        let later = vec![nav(9, T1)];
        assert_eq!(
            frame_at(&index, &later, T1, &ts(2)),
            FrameAt::Frame(&index[0])
        );
        // A frame at the navigation's time shows the new page.
        let same = vec![nav(3, T1)];
        assert_eq!(
            frame_at(&index, &same, T1, &ts(3)),
            FrameAt::Frame(&index[1])
        );
        // An index written out of time order is read by time.
        let shuffled = vec![frame(5, 3), frame(3, 2), frame(1, 1)];
        assert_eq!(
            frame_at(&shuffled, &none, T1, &ts(4)),
            FrameAt::Frame(&shuffled[1])
        );
        assert_eq!(
            frame_at(&shuffled, &none, T1, &ts(2)),
            FrameAt::Frame(&shuffled[2])
        );
        // Capped: nothing after it.
        let capped = vec![frame(1, 1), marker(2, FrameKind::Capped)];
        assert_eq!(
            frame_at(&capped, &none, T1, &ts(1)),
            FrameAt::Frame(&capped[0])
        );
        assert_eq!(frame_at(&capped, &none, T1, &ts(3)), FrameAt::Capped);
        // Times with and without a fraction compare as times.
        let fine = vec![IndexLine {
            ts: "2026-11-17T10:00:01.5Z".into(),
            ..frame(0, 9)
        }];
        assert_eq!(frame_at(&fine, &none, T1, &ts(1)), FrameAt::Missing);
        assert_eq!(frame_at(&fine, &none, T1, &ts(2)), FrameAt::Frame(&fine[0]));
    }

    #[test]
    fn data_keeps_redacted_values_redacted() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let fill = ActionEntry {
            command: "fill".into(),
            args: vec!["@e1".into(), REDACTED.into()],
            redacted: true,
            ..command(1, 1, "fill", true, None)
        };
        plant(&paths, "r_aaaaaaaa", &[fill], &[]);
        let json = serde_json::to_value(build(&paths, "r_aaaaaaaa").unwrap()).unwrap();
        assert_eq!(
            json["actions"][0]["args"],
            serde_json::json!(["@e1", REDACTED])
        );
        assert_eq!(json["actions"][0]["redacted"], true);
    }

    #[test]
    fn malformed_frame_names_and_links_are_left_out() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let bad = ActionEntry {
            frame_before: Some("../manifest.json".into()),
            frame_after: Some(format!("{T1}/../../x.jpg")),
            ..command(1, 1, "open", true, None)
        };
        let mut odd = frame(2, 2);
        odd.file = Some("../../manifest.json".into());
        let dir = plant(&paths, "r_aaaaaaaa", &[bad], &[frame(1, 1), odd]);
        // A target directory that is a link, and one not named like a target.
        std::os::unix::fs::symlink(dir.join("screen").join(T1), dir.join("screen").join(T2))
            .unwrap();
        std::fs::create_dir(dir.join("screen").join("notes")).unwrap();
        let m = build(&paths, "r_aaaaaaaa").unwrap();
        assert_eq!(m.actions[0].frame_before, None);
        assert_eq!(m.actions[0].frame_after, None);
        assert_eq!(m.screens.keys().collect::<Vec<_>>(), vec![T1]);
        assert_eq!(m.screens[T1].len(), 1);
    }

    #[test]
    fn a_recording_that_is_a_link_or_names_another_is_not_read() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let dir = plant(
            &paths,
            "r_aaaaaaaa",
            &[command(1, 1, "open", true, None)],
            &[],
        );
        std::os::unix::fs::symlink(&dir, paths.recordings.join("r_bbbbbbbb")).unwrap();
        assert_eq!(
            build(&paths, "r_bbbbbbbb").unwrap_err().kind(),
            ErrorKind::NotFound
        );
        assert!(build(&paths, "r_cccccccc").is_err());
        assert!(build(&paths, "../r_aaaaaaaa").is_err());
        // A copy whose manifest names the first recording.
        let copy = paths.recordings.join("r_dddddddd");
        std::fs::create_dir(&copy).unwrap();
        std::fs::copy(dir.join("manifest.json"), copy.join("manifest.json")).unwrap();
        std::fs::copy(dir.join("actions.jsonl"), copy.join("actions.jsonl")).unwrap();
        assert!(build(&paths, "r_dddddddd").is_err());
        // actions.jsonl that is a link.
        std::fs::remove_file(dir.join("actions.jsonl")).unwrap();
        std::os::unix::fs::symlink(copy.join("actions.jsonl"), dir.join("actions.jsonl")).unwrap();
        assert!(build(&paths, "r_aaaaaaaa").is_err());
    }

    fn at(t: &str) -> String {
        format!("2026-11-17T10:00:{t}Z")
    }

    fn lines<T: Serialize>(v: &[T]) -> String {
        v.iter()
            .map(|l| serde_json::to_string(l).unwrap() + "\n")
            .collect()
    }

    /// `frame:<name>`, `off`, `capped`, `pruned` or `missing`.
    fn word(s: &Screen) -> String {
        match s {
            Screen::Frame { name, .. } => format!("frame:{name}"),
            Screen::Off => "off".into(),
            Screen::Capped => "capped".into(),
            Screen::Pruned => "pruned".into(),
            Screen::Missing => "missing".into(),
        }
    }

    #[test]
    fn views_judge_every_tab_before_and_after() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let human = |seq: u64, ts: &str, target: &str| ActionEntry {
            seq,
            ..ActionEntry::human("s_abcdefgh", ts, target, None, "x", false)
        };
        let actions = vec![
            // Names its frames; 000002 never reached the disk.
            command(1, 2, "click", true, None),
            human(2, &at("03"), T1),
            human(3, &at("04"), T1),
            // Written last, happened first.
            human(4, &at("01"), T2),
        ];
        let mut f3 = frame(0, 3);
        f3.ts = at("03.5");
        let dir = plant(&paths, RA_ID, &actions, &[frame(1, 1), f3]);
        let t2 = dir.join("screen").join(T2);
        std::fs::create_dir_all(&t2).unwrap();
        let mut early = frame(0, 1);
        early.ts = at("01.5");
        std::fs::write(t2.join("index.jsonl"), lines(&[early, frame(3, 2)])).unwrap();
        std::fs::write(t2.join("000001.jpg"), "a").unwrap();
        std::fs::write(t2.join("000002.jpg"), "b").unwrap();
        let nav = |ts: String, target: &str, url: &str| NavLine {
            ts,
            target_id: target.into(),
            event: NavEvent::Navigated,
            url: Some(url.into()),
            opener: None,
        };
        // Out of time order in the file.
        std::fs::write(
            dir.join("navigation.jsonl"),
            lines(&[
                nav(at("03"), T1, "https://one.test/next"),
                nav(at("03"), T2, "https://two.test/"),
                nav(at("00.5"), T1, "https://one.test/"),
            ]),
        )
        .unwrap();
        let net = |ts: String| NetworkLine {
            ts,
            target_id: T1.into(),
            method: "GET".into(),
            url: "https://one.test/x".into(),
            status: Some(200),
            bytes: None,
            duration_ms: None,
            error: None,
        };
        std::fs::write(
            dir.join("network.jsonl"),
            lines(&[net(at("03.5")), net(at("01")), net(at("03"))]),
        )
        .unwrap();

        let m = build(&paths, RA_ID).unwrap();
        let nav_ts: Vec<&str> = m.navigation.iter().map(|n| n.ts.as_str()).collect();
        assert_eq!(nav_ts, vec![at("00.5"), at("03"), at("03")]);
        let net_ts: Vec<&str> = m.network.iter().map(|n| n.ts.as_str()).collect();
        assert_eq!(net_ts, vec![at("01"), at("03"), at("03.5")]);
        // T1 appears first (its navigation at 00.5).
        assert_eq!(m.tabs, vec![T1.to_string(), T2.to_string()]);
        let seqs: Vec<u64> = m.views.iter().map(|v| v.seq).collect();
        assert_eq!(seqs, vec![4, 1, 2, 3]);
        let judged = |i: usize, t: &str| {
            let v = &m.views[i].tabs[t];
            (word(&v.before), word(v.after.as_ref().unwrap_or(&v.before)))
        };
        let f = |t: &str, n: u32| format!("frame:{t}/{n:06}.jpg");
        // seq 4 at :01, tab T2: its first frame is at :01.5 (a fraction after a whole
        // second): nothing before; after (at :02, the next action) that frame.
        assert_eq!(judged(0, T2), ("missing".into(), f(T2, 1)));
        assert_eq!(judged(0, T1), (f(T1, 1), f(T1, 1)));
        assert_eq!(m.views[0].after_ts.as_deref(), Some(ts(2).as_str()));
        // seq 1 names its frames: the one on disk is shown, the one that never came is missing.
        assert_eq!(judged(1, T1), (f(T1, 1), "missing".into()));
        // seq 2 at :03, a person's action in T1: T1 navigated at :03 after its :01 frame.
        // Changed in 3-3 (was "missing"): that navigation is at the action's own moment, so
        // the :01 frame (the page it left) is the screen before; after (:04) the :03.5 frame.
        // T2: a frame and a navigation both at :03: the frame counts as the new page.
        assert_eq!(judged(2, T1), (f(T1, 1), f(T1, 3)));
        assert_eq!(judged(2, T2), (f(T2, 2), f(T2, 2)));
        assert_eq!(
            m.views[2].tabs[T1].url.as_deref(),
            Some("https://one.test/next")
        );
        assert_eq!(
            m.views[0].tabs[T1].url.as_deref(),
            Some("https://one.test/")
        );
        assert_eq!(m.views[0].tabs[T2].url, None);
        // The last action: "after" is the recording's end.
        assert_eq!(m.views[3].after_ts.as_deref(), Some(ts(59).as_str()));
        assert_eq!(judged(3, T1), (f(T1, 3), f(T1, 3)));
        // Network lines after the previous action, up to "after".
        let ranges: Vec<[usize; 2]> = m.views.iter().map(|v| v.network).collect();
        assert_eq!(ranges, vec![[0, 1], [1, 2], [1, 3], [2, 3]]);
        assert!(m.views.iter().all(|v| v.console == [0, 0]));
        // As the page gets it.
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(
            json["views"][2]["tabs"][T1]["after"],
            serde_json::json!({ "kind": "frame", "name": format!("{T1}/000003.jpg"), "ts": at("03.5"), "url": "https://example.test/" })
        );
        // `late` is sent only when true.
        assert_eq!(
            json["views"][2]["tabs"][T1]["before"],
            serde_json::json!({ "kind": "frame", "name": format!("{T1}/000001.jpg"), "ts": ts(1), "url": "https://example.test/" })
        );
        assert_eq!(json["views"][1]["afterTs"], ts(3).to_string());
    }

    #[test]
    fn views_tell_off_capped_and_pruned() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let actions = vec![
            command(1, 3, "get", true, None),
            command(2, 11, "get", true, None),
        ];
        // Commands that name no frames.
        let actions: Vec<ActionEntry> = actions
            .into_iter()
            .map(|a| ActionEntry {
                frame_before: None,
                frame_after: None,
                ..a
            })
            .collect();
        plant(
            &paths,
            RA_ID,
            &actions,
            &[
                frame(1, 1),
                marker(2, FrameKind::Off),
                marker(10, FrameKind::Capped),
            ],
        );
        let m = build(&paths, RA_ID).unwrap();
        assert_eq!(m.views[0].tabs[T1].before, Screen::Off);
        assert_eq!(m.views[0].tabs[T1].after, Some(Screen::Capped));
        assert_eq!(m.views[1].tabs[T1].before, Screen::Capped);
        // An index line whose file is not on disk (not written, or removed): no frame.
        let dir = plant(
            &paths,
            "r_cccccccc",
            &actions[..1],
            &[frame(1, 1), frame(2, 2)],
        );
        std::fs::remove_file(dir.join("screen").join(T1).join("000002.jpg")).unwrap();
        let m = build(&paths, "r_cccccccc").unwrap();
        assert_eq!(m.views[0].tabs[T1].before, Screen::Missing);
        // Pruned: nothing is shown, whatever the actions name.
        let dir = plant(
            &paths,
            "r_bbbbbbbb",
            &[command(1, 1, "get", true, None)],
            &[frame(1, 1)],
        );
        let mut manifest = crate::actionlog::read_manifest(&dir).unwrap();
        manifest.screen = ScreenStatus::Pruned;
        crate::actionlog::write_manifest_file(&dir, &manifest).unwrap();
        let m = build(&paths, "r_bbbbbbbb").unwrap();
        assert_eq!(m.views[0].tabs[T1].before, Screen::Pruned);
        // The same before and after: after is left out.
        assert_eq!(m.views[0].tabs[T1].after, None);
    }

    #[test]
    fn a_running_recording_shows_everything_so_far_after_its_last_action() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let mut last = command(1, 1, "get", true, None);
        last.frame_after = None;
        let dir = plant(&paths, RA_ID, &[last], &[frame(1, 1), frame(30, 3)]);
        let mut manifest = crate::actionlog::read_manifest(&dir).unwrap();
        manifest.ended_at = None;
        crate::actionlog::write_manifest_file(&dir, &manifest).unwrap();
        let m = build(&paths, RA_ID).unwrap();
        assert_eq!(m.views[0].after_ts, None);
        assert_eq!(
            word(m.views[0].tabs[T1].after.as_ref().unwrap()),
            format!("frame:{T1}/000003.jpg")
        );
    }

    #[test]
    fn a_fraction_that_is_not_one_is_left_as_written() {
        assert_eq!(ts_key("2026-11-17T10:00:01.Z"), "2026-11-17T10:00:01.Z");
        assert_eq!(
            ts_key("2026-11-17T10:00:01.1234567890Z"),
            "2026-11-17T10:00:01.1234567890Z"
        );
        assert_eq!(
            ts_key("2026-11-17T10:00:01.1x3Z"),
            "2026-11-17T10:00:01.1x3Z"
        );
        assert_eq!(
            ts_key("2026-11-17T10:00:01.5Z"),
            "2026-11-17T10:00:01.500000000"
        );
    }

    #[test]
    fn views_leave_out_later_tabs_unchanged_afters_and_other_tabs_frames() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let human = |seq: u64, sec: u32, target: &str| ActionEntry {
            seq,
            ..ActionEntry::human("s_abcdefgh", &ts(sec), target, None, "x", false)
        };
        // seq 1 names, for its tab T1, a frame of T2 (T1 has a file of that number too).
        let odd = ActionEntry {
            frame_before: Some(format!("{T2}/000001.jpg")),
            frame_after: None,
            ..command(1, 1, "get", true, None)
        };
        let dir = plant(
            &paths,
            RA_ID,
            &[odd, human(2, 5, T1), human(3, 9, T2)],
            &[frame(1, 1)],
        );
        // T2 is opened at :07.
        let nav = NavLine {
            ts: ts(7),
            target_id: T2.into(),
            event: NavEvent::Created,
            url: None,
            opener: Some(T1.into()),
        };
        std::fs::write(dir.join("navigation.jsonl"), lines(&[nav])).unwrap();
        let m = build(&paths, RA_ID).unwrap();
        assert_eq!(m.views[0].tabs[T1].before, Screen::Missing);
        // Not there yet at seq 1 (after = :05); there at seq 2 (after = :09).
        assert_eq!(m.views[0].tabs.keys().collect::<Vec<_>>(), vec![T1]);
        assert_eq!(m.views[1].tabs.keys().count(), 2);
        // seq 2: the :01 frame before (:05) and after (:09): after is not repeated.
        assert_eq!(
            word(&m.views[1].tabs[T1].before),
            format!("frame:{T1}/000001.jpg")
        );
        assert_eq!(m.views[1].tabs[T1].after, None);
        let json = serde_json::to_value(&m).unwrap();
        assert!(
            json["views"][1]["tabs"][T1].get("after").is_none(),
            "{json}"
        );
        // The page gets the views, not the raw index and navigation.
        assert!(json.get("screens").is_none() && json.get("navigation").is_none());
    }

    // ---- 3-3: the five replay problems of the 2b manual check P1 ----

    const T3: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const ANIM: &str = "http://127.0.0.1:8765/anim.html";
    const COUNTER: &str = "http://127.0.0.1:8765/counter.html";
    const OFF: &str = "http://localhost:8765/off.html";

    /// A command at `ts` taking `ms`, naming no frames (none was taken).
    fn bare(seq: u64, ts: &str, ms: u64) -> ActionEntry {
        ActionEntry {
            ts: ts.into(),
            duration_ms: ms,
            frame_before: None,
            frame_after: None,
            url: Some(ANIM.into()),
            ..command(seq, 0, "open", true, None)
        }
    }

    /// A person's navigation of T1 to `url`, as the recorder writes it: the navigation line
    /// at `nav_ts`, the entry a moment later (`entry_ts`) from the same event.
    fn person(seq: u64, nav_ts: &str, entry_ts: &str, url: &str) -> (ActionEntry, NavLine) {
        let entry = ActionEntry {
            seq,
            ..ActionEntry::human(
                "s_abcdefgh",
                entry_ts,
                T1,
                Some(url.into()),
                "followed a link or form outside a command",
                false,
            )
        };
        let line = NavLine {
            ts: nav_ts.into(),
            target_id: T1.into(),
            event: NavEvent::Navigated,
            url: Some(url.into()),
            opener: None,
        };
        (entry, line)
    }

    fn page(ts: &str, n: u32, url: &str) -> IndexLine {
        IndexLine {
            ts: ts.into(),
            url: Some(url.into()),
            ..frame(0, n)
        }
    }

    fn off_mark(ts: &str, url: &str) -> IndexLine {
        IndexLine {
            ts: ts.into(),
            url: Some(url.into()),
            ..marker(0, FrameKind::Off)
        }
    }

    fn with_navigation(dir: &Path, navs: &[NavLine]) {
        std::fs::write(dir.join("navigation.jsonl"), lines(navs)).unwrap();
    }

    fn own(m: &ReplayModel, seq: u64) -> (&Screen, &Screen) {
        let i = m.actions.iter().position(|a| a.seq == seq).unwrap();
        let v = &m.views[i].tabs[T1];
        (&v.before, v.after.as_ref().unwrap_or(&v.before))
    }

    #[test]
    fn a_human_navigation_shows_the_page_before_it() {
        // R-e. The entry is written a moment after its navigation line: judged at the
        // line's time, the frame of the page it left shows.
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let (entry, line) = person(2, &at("05.000100"), &at("05.000150"), COUNTER);
        let dir = plant(
            &paths,
            RA_ID,
            &[bare(1, &at("01"), 100), entry],
            &[page(&at("01.5"), 1, ANIM), page(&at("06"), 2, COUNTER)],
        );
        with_navigation(&dir, &[line]);
        let m = build(&paths, RA_ID).unwrap();
        let (before, after) = own(&m, 2);
        assert_eq!(word(before), format!("frame:{T1}/000001.jpg"));
        assert_eq!(word(after), format!("frame:{T1}/000002.jpg"));
        // Its tab's address at the entry is the page it went to.
        assert_eq!(m.views[1].tabs[T1].url.as_deref(), Some(COUNTER));
        // An entry with another address, or one too long after the line, is judged at its
        // own time: the navigation is before it.
        let (far, far_line) = person(2, &at("05.000100"), &at("06.5"), COUNTER);
        let dir = plant(
            &paths,
            "r_bbbbbbbb",
            &[bare(1, &at("01"), 100), far],
            &[page(&at("01.5"), 1, ANIM)],
        );
        with_navigation(&dir, &[far_line]);
        let m = build(&paths, "r_bbbbbbbb").unwrap();
        assert_eq!(word(own(&m, 2).0), "missing");
    }

    #[test]
    fn after_ending_at_a_human_navigation_is_the_page_before() {
        // R-d (2), and any command followed by a person's navigation: "after" is judged just
        // before that navigation.
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let (entry, line) = person(2, &at("05.000100"), &at("05.000150"), COUNTER);
        let dir = plant(
            &paths,
            RA_ID,
            &[bare(1, &at("02"), 100), entry],
            &[
                page(&at("01"), 1, ANIM),
                page(&at("03"), 2, ANIM),
                page(&at("06"), 3, COUNTER),
            ],
        );
        with_navigation(&dir, &[line]);
        let m = build(&paths, RA_ID).unwrap();
        assert_eq!(word(own(&m, 1).1), format!("frame:{T1}/000002.jpg"));
    }

    /// P1 step 6 and 7: `open` of the off page, `open` back to anim (leaving the off page:
    /// no capture while the new page had not painted), a person's link click.
    fn p1_off_steps(paths: &Paths, id: &str, after_frames: &[IndexLine]) -> ReplayModel {
        let (entry, line) = person(3, &at("12.000100"), &at("12.000150"), COUNTER);
        let mut leave = bare(2, &at("06"), 500);
        leave.frame_before = None;
        let mut enter = bare(1, &at("03"), 300);
        enter.frame_before = Some(format!("{T1}/000001.jpg"));
        enter.url = Some(OFF.into());
        let mut index = vec![page(&at("01"), 1, ANIM), off_mark(&at("03.1"), OFF)];
        index.extend_from_slice(after_frames);
        let dir = plant(paths, id, &[enter, leave, entry], &index);
        with_navigation(
            &dir,
            &[
                NavLine {
                    ts: at("03.1"),
                    target_id: T1.into(),
                    event: NavEvent::Navigated,
                    url: Some(OFF.into()),
                    opener: None,
                },
                NavLine {
                    ts: at("06.2"),
                    target_id: T1.into(),
                    event: NavEvent::Navigated,
                    url: Some(ANIM.into()),
                    opener: None,
                },
                line,
            ],
        );
        build(paths, id).unwrap()
    }

    #[test]
    fn leaving_an_off_page_takes_the_first_frame_after() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        // The new page painted at :06.8, after the command ended (:06.5).
        let m = p1_off_steps(
            &paths,
            RA_ID,
            &[page(&at("06.8"), 2, ANIM), page(&at("09"), 3, ANIM)],
        );
        let (before, after) = own(&m, 2);
        assert_eq!(*before, Screen::Off);
        assert_eq!(
            *after,
            Screen::Frame {
                name: format!("{T1}/000002.jpg"),
                ts: at("06.8"),
                url: Some(ANIM.into()),
                late: true,
            }
        );
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(json["views"][1]["tabs"][T1]["after"]["late"], true);
        // The command that went to the off page: after it the screen is off.
        assert_eq!(*own(&m, 1).1, Screen::Off);

        // The first frame more than 3 s after the end: not the screen right after it.
        let m = p1_off_steps(&paths, "r_bbbbbbbb", &[page(&at("10"), 2, ANIM)]);
        assert_eq!(*own(&m, 2).1, Screen::Missing);
        // No frame at all before the next action: still off then.
        let m = p1_off_steps(&paths, "r_cccccccc", &[]);
        assert_eq!(*own(&m, 2).1, Screen::Off);
    }

    #[test]
    fn a_command_staying_on_an_off_page_is_off_both_sides() {
        // R-d (1): nothing of an off page is recorded; both sides say so ("화면 기록 꺼짐"),
        // never "화면 없음", whether the next action is a command or a person's navigation.
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let mut get = bare(2, &at("04"), 50);
        get.command = "get".into();
        let next = bare(3, &at("06"), 50);
        plant(
            &paths,
            RA_ID,
            &[bare(1, &at("02"), 300), get.clone(), next],
            &[page(&at("01"), 1, ANIM), off_mark(&at("02.1"), OFF)],
        );
        let m = build(&paths, RA_ID).unwrap();
        assert_eq!(own(&m, 2), (&Screen::Off, &Screen::Off));
        let (entry, line) = person(3, &at("07.000100"), &at("07.000150"), OFF);
        let dir = plant(
            &paths,
            "r_bbbbbbbb",
            &[bare(1, &at("02"), 300), get, entry],
            &[page(&at("01"), 1, ANIM), off_mark(&at("02.1"), OFF)],
        );
        with_navigation(&dir, &[line]);
        let m = build(&paths, "r_bbbbbbbb").unwrap();
        assert_eq!(own(&m, 2), (&Screen::Off, &Screen::Off));
        assert_eq!(*own(&m, 3).0, Screen::Off);
    }

    #[test]
    fn the_late_frame_is_never_from_an_off_page() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        // An off marker first after the end (it went to another off page): no frame.
        let m = p1_off_steps(
            &paths,
            RA_ID,
            &[off_mark(&at("06.6"), OFF), page(&at("07"), 2, ANIM)],
        );
        assert_eq!(*own(&m, 2).1, Screen::Missing);
        // A frame on a host the tab was off on: not shown (whatever wrote it).
        let m = p1_off_steps(
            &paths,
            "r_bbbbbbbb",
            &[page(&at("06.8"), 2, "http://localhost:8765/other.html")],
        );
        assert_eq!(*own(&m, 2).1, Screen::Missing);
        // A frame with no address: not shown.
        let mut nameless = page(&at("06.8"), 2, ANIM);
        nameless.url = None;
        let m = p1_off_steps(&paths, "r_cccccccc", &[nameless]);
        assert_eq!(*own(&m, 2).1, Screen::Missing);
        // After the recording was capped: capped.
        let m = p1_off_steps(
            &paths,
            "r_dddddddd",
            &[marker(6, FrameKind::Capped), page(&at("06.8"), 2, ANIM)],
        );
        assert_eq!(*own(&m, 2).1, Screen::Capped);
        // Never anything before the command ended.
        let m = p1_off_steps(&paths, "r_eeeeeeee", &[page(&at("06.3"), 2, ANIM)]);
        assert_eq!(*own(&m, 2).1, Screen::Missing);
    }

    #[test]
    fn every_tab_has_a_label_that_is_not_its_id() {
        // R-a. T1: attached before its first navigation, named by its frames' address; T2:
        // a popup T1 opened that went somewhere later; T3: nothing with a host.
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let mut in_t3 = bare(2, &at("05"), 10);
        in_t3.target_id = Some(T3.into());
        in_t3.url = Some("about:blank".into());
        let dir = plant(
            &paths,
            RA_ID,
            &[bare(1, &at("01"), 10), in_t3],
            &[page(&at("00.5"), 1, ANIM)],
        );
        let line = |ts: &str, target: &str, event: NavEvent, url: Option<&str>| NavLine {
            ts: ts.into(),
            target_id: target.into(),
            event,
            url: url.map(String::from),
            opener: (event == NavEvent::Created && target == T2).then(|| T1.to_string()),
        };
        with_navigation(
            &dir,
            &[
                line(&at("02"), T2, NavEvent::Created, None),
                line(&at("02.1"), T2, NavEvent::Navigated, Some("about:blank")),
                line(
                    &at("03"),
                    T2,
                    NavEvent::Navigated,
                    Some("https://pop.test:8443/x"),
                ),
                line(&at("04"), T3, NavEvent::Created, Some("about:blank")),
            ],
        );
        let m = build(&paths, RA_ID).unwrap();
        let labels: Vec<(&str, &str)> = m
            .tab_info
            .iter()
            .map(|t| (t.target_id.as_str(), t.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            vec![
                (T1, "127.0.0.1:8765"),
                (T2, "팝업 · pop.test:8443"),
                (T3, "탭 3"),
            ]
        );
        assert_eq!(m.tab_info[1].opener.as_deref(), Some(T1));
        assert_eq!(m.tab_info[0].first_url.as_deref(), Some(ANIM));
        let json = serde_json::to_string(&m.tab_info).unwrap();
        for t in &m.tab_info {
            assert!(!t.label.contains(&t.target_id[..8]), "{json}");
        }
        // Only from what was recorded: actions name T1's address when nothing else does.
        let dir = plant(&paths, "r_bbbbbbbb", &[bare(1, &at("01"), 10)], &[]);
        std::fs::remove_dir_all(dir.join("screen")).unwrap();
        let m = build(&paths, "r_bbbbbbbb").unwrap();
        assert_eq!(m.tab_info[0].label, "127.0.0.1:8765");
    }

    #[test]
    fn visits_list_navigations_with_who() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = paths_in(tmp.path());
        let (entry, human_line) = person(2, &at("05.000100"), &at("05.000150"), COUNTER);
        let dir = plant(&paths, RA_ID, &[bare(1, &at("02"), 500), entry], &[]);
        let nav = |ts: &str, url: &str| NavLine {
            ts: ts.into(),
            target_id: T1.into(),
            event: NavEvent::Navigated,
            url: Some(url.into()),
            opener: None,
        };
        with_navigation(
            &dir,
            &[
                nav(&at("09"), "https://later.test/"),
                human_line,
                nav(&at("02.3"), ANIM),
                // Within the second after the command ended.
                nav(&at("03.2"), "https://redirected.test/"),
                // Not a navigation.
                NavLine {
                    event: NavEvent::Closed,
                    url: None,
                    ..nav(&at("10"), "")
                },
            ],
        );
        let m = build(&paths, RA_ID).unwrap();
        let got: Vec<(&str, &str, &str)> = m
            .visits
            .iter()
            .map(|v| (v.ts.as_str(), v.url.as_str(), v.by))
            .collect();
        assert_eq!(
            got,
            vec![
                (at("02.3").as_str(), ANIM, "command"),
                (at("03.2").as_str(), "https://redirected.test/", "command"),
                (at("05.000100").as_str(), COUNTER, "human"),
                (at("09").as_str(), "https://later.test/", "other"),
            ]
        );
    }
}
