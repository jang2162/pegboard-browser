//! The Pegboard page's live remote screen on the viewing device (phase 5 design 6.6,
//! S14-S16, S38, S39; task 10b): the `remote.screen.*` methods of the page's channel.
//!
//! - `remote.screen.open {browser, sessionId, targetId?}` opens a `screen` stream to the relay
//!   through the account role (`RemoteBackend::open_screen`, at most `MAX_LIVE` at once) and
//!   gives it `FIRST_CREDIT` credit. Its answer names the stream (`v_` and 16 lowercase hex
//!   digits).
//! - The page reads the frames as images, `chrome://pegboard/live/<stream>/<n>` (the browser's
//!   data source asks `remote.screen.frame {stream, n}`): `n` grows with each image the page
//!   asks for; the answer is the newest frame the relay sent and the page has not had yet,
//!   waited for up to `LIVE_WAIT`. Handing it out gives the relay one more credit (the page
//!   draws what it fetched). With no new frame in that time (a still page sends none) the
//!   last one handed out comes again, without credit; only a stream that ended, or a remote
//!   that shows nothing, answers no image. Frames are kept here in memory only (the newest
//!   and the last handed out): never on this device's disk (failure condition 4), never
//!   logged.
//! - `remote.screen.control {stream}` turns a person's control on (the browser sends it only
//!   from a person's input, failure condition 10), `remote.screen.release {stream?}` off (one
//!   stream, or every one: what the browser sends when its tab loses the focus),
//!   `remote.screen.input {stream, n, events}` passes events on: `n` is the image the page
//!   shows (one of the last `HANDED_KEPT` handed out), the events are checked here first with
//!   the remote daemon's own rules against that image's size, and go with the tab it showed
//!   (`targetId`): the remote refuses them when its picture moved to another tab (3a-98).
//! - A still page sends no frames, so nothing would go to the relay while the page shows it;
//!   the relay closes a `screen` stream it heard nothing on for its idle limit (600 s). While
//!   the page keeps asking for images, an empty credit (`0`) goes every `LIVE_KEEP_ALIVE`
//!   in which nothing else went (design 3a-99).
//! - `remote.screen.close {stream}` closes it, as does a stream nobody touched for `LIVE_IDLE`
//!   (the page went without saying so): the relay then turns off the control that stream
//!   turned on (design 3a-81).
//! - Control can end on the far side too (the relay's `screen.control.off {why}`: this
//!   device lost `screen.input`, the lease ran out, the remote turned it off, the screen is
//!   gone), and the stream can end. Then the open pages are told (`Topic::Screens`, no
//!   content) and read `remote.screen.state {stream}`: `{control, mayInput}` (design
//!   3a-100). That notice only ever turns control off: nothing the relay sends turns it on.
//!
//! What the relay sends is read as this module's types only: a frame that is not a JPEG of the
//! size it says, larger than `MAX_LIVE_FRAME_BYTES` or numbered out of order is dropped.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use pegboard_protocol::{codes, RpcError};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::remote::{from_remote, RemoteBackend};
use super::UiError;
use crate::recording::screen::{jpeg_size, valid_target_id};

/// Live screens open at once (design 3a-32: two `screen` streams in the account role).
pub const MAX_LIVE: usize = 2;
/// The longest a frame request waits for a new frame (design 6.6).
pub const LIVE_WAIT: Duration = Duration::from_millis(2000);
/// A stream nobody asked anything of for this long is closed.
pub const LIVE_IDLE: Duration = Duration::from_secs(5);
/// The credit a new stream gives the relay (design 6.3: two at first, one a frame drawn).
pub const FIRST_CREDIT: u32 = 2;
/// The largest frame taken from a relay (the remote daemon keeps none larger, 3a-83).
pub const MAX_LIVE_FRAME_BYTES: usize = crate::screen::MAX_FRAME_BYTES;
/// The widest and tallest frame taken: the remote makes none wider than 1280; a larger one
/// would only cost the page's renderer memory to decode (4096 x 4096 x 4 = 64 MiB at most).
pub const MAX_FRAME_SIDE: u32 = 4096;
/// With nothing else sent to the relay for this long while the page asks for images, an
/// empty credit goes (the relay's idle limit is 600 s).
pub const LIVE_KEEP_ALIVE: Duration = Duration::from_secs(60);
/// The images handed out last that the page's input may name (it shows one of them).
pub const HANDED_KEPT: usize = 8;
/// The largest image number of a stream (the browser's path holds at most nine digits).
pub const MAX_IMAGE_NUMBER: u64 = 999_999_999;
/// How long a request to the relay may take.
const CALL_LIMIT: Duration = Duration::from_secs(15);

/// A `screen` stream to a relay, opened by the backend (the account role) for the page.
pub struct ScreenLink {
    /// The relay's notices on it (`screen.frame`, `screen.targets`, `screen.gone`,
    /// `screen.control.off`), as method and params. Ends when the stream does.
    pub notices: mpsc::Receiver<(String, Value)>,
    /// What goes to the relay. Dropping it closes the stream.
    pub send: mpsc::UnboundedSender<ScreenSend>,
}

/// What the page's side sends on a `screen` stream.
pub enum ScreenSend {
    /// Flow-control credit (`0x10` record).
    Credit(u32),
    /// A request (`screen.control`, `screen.input`) and where its answer goes.
    Call {
        method: &'static str,
        params: Value,
        reply: oneshot::Sender<Result<Value, RpcError>>,
    },
}

impl std::fmt::Debug for ScreenSend {
    // An input's keys are a person's typing: never shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScreenSend::Credit(n) => write!(f, "Credit({n})"),
            ScreenSend::Call { method, .. } => write!(f, "Call({method}, [hidden])"),
        }
    }
}

/// Timings (other values for tests).
#[derive(Debug, Clone, Copy)]
pub struct LiveTimings {
    /// `LIVE_WAIT`.
    pub wait: Duration,
    /// `LIVE_IDLE`.
    pub idle: Duration,
    /// `LIVE_KEEP_ALIVE`.
    pub keep_alive: Duration,
}

impl Default for LiveTimings {
    fn default() -> Self {
        LiveTimings {
            wait: LIVE_WAIT,
            idle: LIVE_IDLE,
            keep_alive: LIVE_KEEP_ALIVE,
        }
    }
}

/// A frame from the relay.
#[derive(Clone)]
struct Frame {
    jpeg: Vec<u8>,
    w: u32,
    h: u32,
    /// The remote tab it shows.
    target_id: String,
}

/// An image handed out to the page: what its input is checked against and sent for.
#[derive(Clone)]
struct Handed {
    n: u64,
    w: u32,
    h: u32,
    target_id: String,
}

struct State {
    /// The newest frame the page has not had.
    latest: Option<Frame>,
    /// The relay's number of the newest frame taken.
    last_seq: u64,
    /// The last frame handed out (given again while no new one comes).
    shown: Option<Frame>,
    /// The last `HANDED_KEPT` images handed out, oldest first (the page's input names the
    /// one it shows).
    handed: VecDeque<Handed>,
    /// The page's number of the last image asked for.
    last_image: u64,
    /// The stream ended (closed, idle, broken).
    ended: bool,
    /// The relay said the remote shows no picture any more (`screen.gone`).
    gone: bool,
    /// A person's control is on (as far as this side knows).
    control: bool,
    /// Control was ever asked for on this stream: a release sends it off (only these: a
    /// stream without `screen.input` has no `screen.control` at the relay).
    control_asked: bool,
    /// This device holds `screen.input` on the relay: when the stream opened, and not lost
    /// since (the relay said so, or the log read again).
    may_input: bool,
    /// Grows with every turning off (a release, the relay's off, the screen gone, the level
    /// lost, the remote's `control_off`): a "조작" answered after one does not turn it on.
    off_gen: u64,
    /// Something (credit, a request) last went to the relay.
    sent_at: Instant,
    /// Last asked anything.
    touched: Instant,
    /// Frame requests waiting now.
    fetching: usize,
}

impl State {
    /// Control off here (and any "조작" still waiting for its answer stays off).
    fn turn_off(&mut self) {
        self.control = false;
        self.off_gen += 1;
    }
}

struct Live {
    /// The relay (`r_…`) and the session it shows.
    relay: String,
    session_id: String,
    send: Mutex<Option<mpsc::UnboundedSender<ScreenSend>>>,
    state: Mutex<State>,
    changed: Notify,
}

impl Live {
    fn touch(&self) {
        self.state.lock().unwrap().touched = Instant::now();
    }

    fn credit(&self, n: u32) {
        if let Some(s) = self.send.lock().unwrap().as_ref() {
            let _ = s.send(ScreenSend::Credit(n));
        }
        self.state.lock().unwrap().sent_at = Instant::now();
    }

    /// Ends the stream here: closed toward the relay (its `send` dropped), waiters woken.
    fn end(&self) {
        self.send.lock().unwrap().take();
        self.state.lock().unwrap().ended = true;
        self.changed.notify_waiters();
    }

    async fn call(&self, method: &'static str, params: Value) -> Result<Value, RpcError> {
        let (reply, answer) = oneshot::channel();
        let send = self.send.lock().unwrap().clone().ok_or_else(ended)?;
        send.send(ScreenSend::Call {
            method,
            params,
            reply,
        })
        .map_err(|_| ended())?;
        self.state.lock().unwrap().sent_at = Instant::now();
        match tokio::time::timeout(CALL_LIMIT, answer).await {
            Ok(Ok(r)) => r,
            _ => Err(ended()),
        }
    }
}

fn ended() -> RpcError {
    RpcError {
        code: codes::RELAY_DISCONNECTED.into(),
        message: "the screen stream ended".into(),
        data: None,
    }
}

#[derive(Default)]
struct Table {
    streams: HashMap<String, Arc<Live>>,
    /// Streams being opened (counted against `MAX_LIVE`).
    opening: usize,
}

/// Tells the open pages that a live screen's state changed (`Topic::Screens`).
pub type ScreensChanged = Arc<dyn Fn() + Send + Sync>;

/// The live screens of the page.
pub struct LiveScreens {
    table: Arc<Mutex<Table>>,
    timings: LiveTimings,
    changed: ScreensChanged,
}

impl Default for LiveScreens {
    fn default() -> Self {
        LiveScreens::new(LiveTimings::default())
    }
}

/// A remote failure of a screen method as the page's code.
fn screen_error(e: RpcError) -> UiError {
    match e.code.as_str() {
        codes::CONTROL_OFF => UiError::new("control_off", "control of the screen is not on"),
        codes::TAB_GONE => UiError::not_found("the tab is not in the session any more"),
        codes::LIMIT_EXCEEDED => UiError::new("busy", "too much input at once"),
        // The relay has no such method for a device without `screen.input` (3a-87).
        codes::UNKNOWN_METHOD => UiError::new("not_allowed", "this device may not do that"),
        _ => from_remote(e),
    }
}

fn no_stream() -> UiError {
    UiError::not_found("no such screen stream")
}

fn control_off() -> UiError {
    UiError::new("control_off", "control of the screen is not on")
}

/// `v_` and 16 lowercase hexadecimal digits, as the browser's `live/` path takes it.
pub fn valid_stream_id(s: &str) -> bool {
    s.strip_prefix("v_").is_some_and(|rest| {
        rest.len() == 16 && rest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn new_stream_id() -> String {
    use rand::RngCore;
    let mut b = [0u8; 8];
    rand::rngs::OsRng.fill_bytes(&mut b);
    format!("v_{}", data_encoding::HEXLOWER.encode(&b))
}

/// A `screen.frame` notice as the relay sends it (unknown fields: not a frame).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FrameNotice {
    seq: u64,
    w: u32,
    h: u32,
    jpeg: String,
    target_id: String,
}

/// Why control ended on the far side (`screen.control.off`).
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum OffWhy {
    /// This device lost `screen.input` on the relay.
    Revoked,
    /// The remote daemon has it off (lease, session end, turned off there).
    Daemon,
    /// The remote stopped showing the screen.
    Gone,
}

/// A `screen.control.off` notice: why, and nothing else (no field can turn control on).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OffNotice {
    why: OffWhy,
}

/// The frame of a `screen.frame` notice: a JPEG of the size it says, within the limits;
/// `None` for anything else (dropped).
fn checked_frame(params: &Value) -> Option<(u64, Frame)> {
    let n = FrameNotice::deserialize(params).ok()?;
    if !valid_target_id(&n.target_id)
        || !(1..=MAX_FRAME_SIDE).contains(&n.w)
        || !(1..=MAX_FRAME_SIDE).contains(&n.h)
        || n.jpeg.len() > MAX_LIVE_FRAME_BYTES / 3 * 4 + 4
    {
        return None;
    }
    let jpeg = data_encoding::BASE64.decode(n.jpeg.as_bytes()).ok()?;
    if jpeg.len() > MAX_LIVE_FRAME_BYTES || !jpeg.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    if jpeg_size(&jpeg)? != (n.w, n.h) {
        return None;
    }
    Some((
        n.seq,
        Frame {
            jpeg,
            w: n.w,
            h: n.h,
            target_id: n.target_id,
        },
    ))
}

/// Takes the relay's notices for `live` until the stream ends or nobody asked anything of
/// it for `idle`; then it is taken out of `table`. A change of what the page shows (control
/// off, the screen gone, the stream ended) is told with `changed`.
async fn read_notices(
    live: Weak<Live>,
    id: String,
    table: Weak<Mutex<Table>>,
    mut notices: mpsc::Receiver<(String, Value)>,
    idle: Duration,
    changed: ScreensChanged,
) {
    let tick = (idle / 4).max(Duration::from_millis(50));
    loop {
        let notice = tokio::select! {
            n = notices.recv() => n,
            () = tokio::time::sleep(tick) => {
                let Some(l) = live.upgrade() else { break };
                let st = l.state.lock().unwrap();
                if st.ended || (st.fetching == 0 && st.touched.elapsed() >= idle) {
                    break;
                }
                continue;
            }
        };
        let Some((method, params)) = notice else {
            break;
        };
        let Some(l) = live.upgrade() else { break };
        match method.as_str() {
            "screen.frame" => {
                let Some((seq, frame)) = checked_frame(&params) else {
                    continue;
                };
                let mut st = l.state.lock().unwrap();
                if seq <= st.last_seq {
                    continue;
                }
                st.last_seq = seq;
                st.latest = Some(frame);
                drop(st);
                l.changed.notify_waiters();
            }
            "screen.gone" => {
                {
                    let mut st = l.state.lock().unwrap();
                    st.gone = true;
                    st.turn_off();
                }
                l.changed.notify_waiters();
                changed();
            }
            // Only ever off, whatever else it says: its form decides only whether the level
            // went (one this side cannot read is taken as `daemon`: a relay that adds a field
            // does not leave control on here).
            "screen.control.off" => {
                let why = OffNotice::deserialize(&params)
                    .map(|o| o.why)
                    .unwrap_or(OffWhy::Daemon);
                let release = {
                    let mut st = l.state.lock().unwrap();
                    st.turn_off();
                    if why == OffWhy::Revoked {
                        // No `screen.control` at the relay any more: a release sends nothing.
                        st.may_input = false;
                        st.control_asked = false;
                    }
                    st.control_asked
                };
                // Off at the relay as well: a person's "조작" answered just before this
                // notice was read would otherwise be on there and off here.
                if release {
                    tokio::spawn(async move {
                        if l.call("screen.control", json!({ "on": false }))
                            .await
                            .is_err()
                        {
                            l.end();
                        }
                    });
                }
                changed();
            }
            // The session's tabs: the page reads them from `remote.sessions`.
            _ => {}
        }
    }
    if let Some(l) = live.upgrade() {
        l.end();
        changed();
    }
    if let Some(t) = table.upgrade() {
        let mut t = t.lock().unwrap();
        if t.streams
            .get(&id)
            .is_some_and(|l| live.ptr_eq(&Arc::downgrade(l)))
        {
            t.streams.remove(&id);
        }
    }
}

/// Image `n` was handed out with the frame shown now: remembered for the page's input.
fn hand(st: &mut State, n: u64) {
    let Some(f) = st.shown.as_ref() else {
        return;
    };
    let h = Handed {
        n,
        w: f.w,
        h: f.h,
        target_id: f.target_id.clone(),
    };
    if st.handed.len() == HANDED_KEPT {
        st.handed.pop_front();
    }
    st.handed.push_back(h);
}

/// Counts a frame request while it waits; the stream is touched when it ends.
struct Fetching(Arc<Live>);

impl Drop for Fetching {
    fn drop(&mut self) {
        let mut st = self.0.state.lock().unwrap();
        st.fetching -= 1;
        st.touched = Instant::now();
    }
}

impl LiveScreens {
    pub fn new(timings: LiveTimings) -> LiveScreens {
        LiveScreens {
            table: Arc::default(),
            timings,
            changed: Arc::new(|| {}),
        }
    }

    /// Tells the open pages with `changed` when a live screen's state changes.
    pub fn with_changed(mut self, changed: ScreensChanged) -> LiveScreens {
        self.changed = changed;
        self
    }

    /// The streams open now.
    pub fn open_count(&self) -> usize {
        self.table.lock().unwrap().streams.len()
    }

    fn get(&self, stream: &str) -> Result<Arc<Live>, UiError> {
        if !valid_stream_id(stream) {
            return Err(UiError::bad_params("not a screen stream id"));
        }
        self.table
            .lock()
            .unwrap()
            .streams
            .get(stream)
            .cloned()
            .ok_or_else(no_stream)
    }

    /// `remote.screen.open`: a stream showing `session_id` of `relay` (the caller checked
    /// this device holds `screen.view` there; `may_input`: it holds `screen.input` too).
    pub async fn open(
        &self,
        backend: &dyn RemoteBackend,
        relay: &str,
        session_id: &str,
        target_id: Option<&str>,
        may_input: bool,
    ) -> Result<Value, UiError> {
        {
            let mut t = self.table.lock().unwrap();
            if t.streams.len() + t.opening >= MAX_LIVE {
                return Err(UiError::new(
                    "busy",
                    format!("at most {MAX_LIVE} remote screens are open at once"),
                ));
            }
            t.opening += 1;
        }
        let opened = backend.open_screen(relay, session_id, target_id).await;
        let mut t = self.table.lock().unwrap();
        t.opening -= 1;
        let link = opened.map_err(screen_error)?;
        let id = new_stream_id();
        let live = Arc::new(Live {
            relay: relay.to_string(),
            session_id: session_id.to_string(),
            send: Mutex::new(Some(link.send)),
            state: Mutex::new(State {
                latest: None,
                last_seq: 0,
                shown: None,
                handed: VecDeque::new(),
                last_image: 0,
                ended: false,
                gone: false,
                control: false,
                control_asked: false,
                may_input,
                off_gen: 0,
                sent_at: Instant::now(),
                touched: Instant::now(),
                fetching: 0,
            }),
            changed: Notify::new(),
        });
        live.credit(FIRST_CREDIT);
        t.streams.insert(id.clone(), live.clone());
        drop(t);
        let _reader: JoinHandle<()> = tokio::spawn(read_notices(
            Arc::downgrade(&live),
            id.clone(),
            Arc::downgrade(&self.table),
            link.notices,
            self.timings.idle,
            self.changed.clone(),
        ));
        Ok(json!({ "stream": id }))
    }

    /// `remote.screen.frame {stream, n}`: the newest frame the page has not had, waited for
    /// up to `LIVE_WAIT`; one more credit for the relay when it is handed out. None came:
    /// the last one handed out again. Each `n` is answered once, and only while no later one
    /// was asked.
    pub async fn frame(&self, stream: &str, n: u64) -> Result<Vec<u8>, UiError> {
        let live = self.get(stream)?;
        if n == 0 || n > MAX_IMAGE_NUMBER {
            return Err(UiError::bad_params("not an image number"));
        }
        {
            let mut st = live.state.lock().unwrap();
            if n <= st.last_image {
                return Err(UiError::not_found("that image was asked for already"));
            }
            st.last_image = n;
            st.fetching += 1;
            st.touched = Instant::now();
        }
        let _fetching = Fetching(live.clone());
        let deadline = Instant::now() + self.timings.wait;
        loop {
            let changed = live.changed.notified();
            {
                let mut st = live.state.lock().unwrap();
                if st.ended {
                    return Err(UiError::not_found("the screen stream ended"));
                }
                if st.gone {
                    return Err(UiError::not_found("the remote shows no screen now"));
                }
                if st.last_image != n {
                    return Err(UiError::not_found("a later image was asked for"));
                }
                if let Some(f) = st.latest.take() {
                    let jpeg = f.jpeg.clone();
                    st.shown = Some(f);
                    hand(&mut st, n);
                    drop(st);
                    live.credit(1);
                    return Ok(jpeg);
                }
            }
            if tokio::time::timeout_at(deadline, changed).await.is_err() {
                // A still page: the same picture again (no credit: none was drawn anew; an
                // empty one when nothing went to the relay for `keep_alive`).
                let (jpeg, quiet) = {
                    let mut st = live.state.lock().unwrap();
                    let jpeg = st.shown.as_ref().map(|f| f.jpeg.clone());
                    if jpeg.is_some() {
                        hand(&mut st, n);
                    }
                    (jpeg, st.sent_at.elapsed() >= self.timings.keep_alive)
                };
                if quiet {
                    live.credit(0);
                }
                return jpeg.ok_or_else(|| UiError::not_found("no frame yet"));
            }
        }
    }

    /// `remote.screen.control {stream}`: a person's control on (the browser sends this only
    /// from a person's input).
    pub async fn control(&self, stream: &str) -> Result<Value, UiError> {
        let live = self.get(stream)?;
        live.touch();
        let gen = {
            let mut st = live.state.lock().unwrap();
            if !st.may_input {
                return Err(UiError::new(
                    "not_allowed",
                    "this device may not control that screen (screen.input)",
                ));
            }
            if st.shown.is_none() {
                return Err(UiError::bad_params("no frame was shown yet"));
            }
            st.control_asked = true;
            st.off_gen
        };
        live.call("screen.control", json!({ "on": true }))
            .await
            .map_err(screen_error)?;
        {
            let mut st = live.state.lock().unwrap();
            // Turned off while the relay answered (its off notice and this answer come on
            // separate ways and may be read in either order): it stays off, there too.
            if !st.may_input {
                // The level went meanwhile: the relay turned control off with it and has no
                // `screen.control` for this device any more.
                return Err(UiError::new(
                    "not_allowed",
                    "this device may not control that screen (screen.input)",
                ));
            }
            if st.off_gen == gen {
                st.control = true;
                return Ok(json!({ "on": true }));
            }
        }
        if live
            .call("screen.control", json!({ "on": false }))
            .await
            .is_err()
        {
            live.end();
        }
        Err(control_off())
    }

    /// `remote.screen.state {stream}`: what the page shows of it, `{control, mayInput}`
    /// (read when the pages are told a screen changed). A stream that ended: `not_found`.
    pub fn state(&self, stream: &str) -> Result<Value, UiError> {
        let live = self.get(stream)?;
        let st = live.state.lock().unwrap();
        if st.ended {
            return Err(no_stream());
        }
        Ok(json!({ "control": st.control, "mayInput": st.may_input }))
    }

    /// This device no longer holds `screen.input` on `relay` (the log read again): its
    /// streams there may not control any more (the relay turns control off itself).
    pub fn lose_input(&self, relay: &str) {
        let mut told = false;
        for l in self.table.lock().unwrap().streams.values() {
            if l.relay != relay {
                continue;
            }
            let mut st = l.state.lock().unwrap();
            if st.may_input || st.control {
                told = true;
            }
            st.may_input = false;
            st.turn_off();
            st.control_asked = false;
        }
        if told {
            (self.changed)();
        }
    }

    /// `remote.screen.release {stream?}`: control off on that stream, or on every one; sent
    /// only to the streams control was asked for on (a view-only stream has no
    /// `screen.control` at the relay), all at once (a relay that does not answer delays no
    /// other). A stream whose relay does not confirm it is closed (the relay then turns it
    /// off).
    pub async fn release(&self, stream: Option<&str>) -> Result<Value, UiError> {
        let lives: Vec<Arc<Live>> = match stream {
            Some(s) => {
                let live = self.get(s)?;
                live.touch();
                vec![live]
            }
            None => self
                .table
                .lock()
                .unwrap()
                .streams
                .values()
                .cloned()
                .collect(),
        };
        let asked: Vec<Arc<Live>> = lives
            .into_iter()
            .filter(|l| {
                let mut st = l.state.lock().unwrap();
                st.turn_off();
                st.control_asked
            })
            .collect();
        futures_util::future::join_all(asked.iter().map(|live| async move {
            if live
                .call("screen.control", json!({ "on": false }))
                .await
                .is_err()
            {
                live.end();
            }
        }))
        .await;
        Ok(json!({ "on": false }))
    }

    /// `remote.screen.input {stream, n, events}`: the events, checked as the remote daemon
    /// reads them against image `n` (one of the last handed out: the one the page shows), to
    /// the relay with the tab that image showed. Only while control is on.
    pub async fn input(&self, stream: &str, n: u64, events: Value) -> Result<Value, UiError> {
        let live = self.get(stream)?;
        live.touch();
        let shown = {
            let st = live.state.lock().unwrap();
            if !st.control {
                return Err(control_off());
            }
            st.handed
                .iter()
                .find(|h| h.n == n)
                .cloned()
                .ok_or_else(|| UiError::not_found("that image is not on the screen any more"))?
        };
        crate::screen::check_events(&events, shown.w, shown.h).map_err(|e| {
            match e.code.as_str() {
                codes::LIMIT_EXCEEDED => UiError::new("busy", e.message),
                _ => UiError::bad_params(e.message),
            }
        })?;
        let params = json!({ "events": events, "targetId": shown.target_id });
        match live.call("screen.input", params).await {
            Ok(v) => Ok(json!({ "logged": v.get("logged").and_then(Value::as_u64) })),
            Err(e) => {
                if e.code == codes::CONTROL_OFF {
                    live.state.lock().unwrap().turn_off();
                }
                Err(screen_error(e))
            }
        }
    }

    /// `remote.screen.close {stream}`: closed (an unknown one too: it is closed already).
    pub fn close(&self, stream: &str) -> Result<Value, UiError> {
        if !valid_stream_id(stream) {
            return Err(UiError::bad_params("not a screen stream id"));
        }
        let live = self.table.lock().unwrap().streams.remove(stream);
        if let Some(l) = live {
            l.end();
        }
        Ok(json!({}))
    }

    /// Every stream of `relay` (`None`: all) closed: the device lost its level, or the
    /// account is gone.
    pub fn close_all(&self, relay: Option<&str>) {
        let gone: Vec<Arc<Live>> = {
            let mut t = self.table.lock().unwrap();
            let ids: Vec<String> = t
                .streams
                .iter()
                .filter(|(_, l)| relay.is_none_or(|r| l.relay == r))
                .map(|(id, _)| id.clone())
                .collect();
            ids.iter().filter_map(|id| t.streams.remove(id)).collect()
        };
        for l in gone {
            l.end();
        }
    }

    /// The relays of the streams open now.
    pub fn relays(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .table
            .lock()
            .unwrap()
            .streams
            .values()
            .map(|l| l.relay.clone())
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// The session a stream shows (tests).
    pub fn session_of(&self, stream: &str) -> Option<(String, String)> {
        self.table
            .lock()
            .unwrap()
            .streams
            .get(stream)
            .map(|l| (l.relay.clone(), l.session_id.clone()))
    }
}

#[cfg(test)]
mod tests;
