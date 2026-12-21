//! The live remote screen on the machine that runs the session (phase 5 design 6.6, S12,
//! S14-S16): `screen.next`, `screen.input` and `screen.control` on the daemon's socket, for
//! this machine's relay (its `screen` channel decides which device may use which session).
//!
//! - **The picture** is a screencast on the daemon's own browser connection, never the
//!   agent's (the session proxy refuses one): JPEG quality 60, at most 1280 wide. The tab is
//!   brought to the front first (a background tab draws nothing, gate G7). Each frame is
//!   acknowledged no sooner than `FRAME_GAP` after the one before, so the browser sends at
//!   most 10 a second; only the latest is kept. A screencast nobody asked for in
//!   `CAST_IDLE` stops. The browser sends a frame only when the page draws: a page that
//!   drew before the screencast began and stays still sends none, so while the first frame
//!   has not come the daemon has the tab redrawn (`Page.captureScreenshot`, its picture
//!   dropped) after `FIRST_FRAME_NUDGE`, then every `NUDGE_EVERY`, `MAX_NUDGES` times at
//!   most (design 3a-83).
//! - **Control** (`screen.control {on: true}`): while it is on, every agent command of the
//!   session is refused with `human_control` (`command.exec`, and the session proxy for a
//!   client's own CDP). It is a lease: the session's `screen.next` and `screen.input` renew
//!   it, and it ends by itself `CONTROL_LEASE` after the last one (the viewer's stream is
//!   gone), at `off`, or when the session ends (design 3a-81).
//! - **Input** (`screen.input`): only while control is on; at most `MAX_EVENTS` a call and
//!   as many a second; coordinates in the latest frame's pixels. What a person did is logged
//!   by kind, place and count, never the keys' text; an error never quotes an event.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use pegboard_protocol::{codes, RpcError, SessionId};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::actionlog::{ActionEntry, HumanInput, HumanInputKind, SessionLog};
use crate::cdp::CdpConn;
use crate::link::BrowserLink;
use crate::recording::recorder::Recorder;
use crate::recording::screen::jpeg_size;

/// The longest `screen.next` waits for a frame.
pub const MAX_WAIT: Duration = Duration::from_millis(2000);
/// The least time between two frames the browser sends (10 a second).
pub const FRAME_GAP: Duration = Duration::from_millis(100);
/// A screencast nobody asked for in this long stops.
pub const CAST_IDLE: Duration = Duration::from_secs(10);
/// Control ends this long after the session's last `screen.next` or `screen.input`.
pub const CONTROL_LEASE: Duration = Duration::from_secs(6);
/// Events in one `screen.input`, and a session's events a second.
pub const MAX_EVENTS: usize = 60;
/// The largest frame kept (decoded JPEG bytes).
pub const MAX_FRAME_BYTES: usize = 2 << 20;
/// Without a first frame this long after the screencast started, the tab is redrawn.
pub const FIRST_FRAME_NUDGE: Duration = Duration::from_millis(300);
/// Then again this often, `MAX_NUDGES` times in all.
pub const NUDGE_EVERY: Duration = Duration::from_millis(1000);
pub const MAX_NUDGES: u32 = 3;
/// The screencast's settings (design S14, as the recording's).
fn cast_params() -> Value {
    json!({ "format": "jpeg", "quality": 60, "maxWidth": 1280, "everyNthFrame": 1 })
}

fn rpc(code: &str, message: impl Into<String>) -> RpcError {
    RpcError {
        code: code.into(),
        message: message.into(),
        data: None,
    }
}

fn invalid(message: impl Into<String>) -> RpcError {
    rpc(codes::INVALID_PARAMS, message)
}

fn no_session(id: &str) -> RpcError {
    rpc(codes::SESSION_NOT_FOUND, format!("no session {id}"))
}

fn tab_gone() -> RpcError {
    rpc(
        codes::TAB_GONE,
        "the tab is not open in the session any more",
    )
}

/// What an agent command gets while a person controls its session's tab.
pub fn human_control() -> RpcError {
    rpc(
        codes::HUMAN_CONTROL,
        "a person controls this session's tab from a remote screen: the agent's commands are \
         refused until they hand it back",
    )
}

fn control_off() -> RpcError {
    rpc(
        codes::CONTROL_OFF,
        "control of this session's screen is not on",
    )
}

/// Which sessions a person controls now (leases that end by themselves).
pub struct HumanControl {
    leases: Mutex<HashMap<SessionId, Instant>>,
    lease: Duration,
}

impl Default for HumanControl {
    fn default() -> Self {
        HumanControl::with_lease(CONTROL_LEASE)
    }
}

impl HumanControl {
    pub fn with_lease(lease: Duration) -> HumanControl {
        HumanControl {
            leases: Mutex::new(HashMap::new()),
            lease,
        }
    }

    /// Whether a person controls the session now (a lease that ran out is gone).
    pub fn is_on(&self, id: &SessionId) -> bool {
        let mut leases = self.leases.lock().unwrap();
        match leases.get(id) {
            Some(until) if *until > Instant::now() => true,
            Some(_) => {
                leases.remove(id);
                false
            }
            None => false,
        }
    }

    fn turn_on(&self, id: &SessionId) {
        let until = Instant::now() + self.lease;
        self.leases.lock().unwrap().insert(id.clone(), until);
    }

    /// Whether it was on.
    fn turn_off(&self, id: &SessionId) -> bool {
        self.leases.lock().unwrap().remove(id).is_some()
    }

    /// What an agent command of the session gets: `human_control` while a person controls
    /// it (`command.exec` asks this).
    pub fn check_agent(&self, id: &SessionId) -> Result<(), RpcError> {
        if self.is_on(id) {
            return Err(human_control());
        }
        Ok(())
    }

    /// Renews the session's lease if it is still on.
    fn renew(&self, id: &SessionId) {
        if self.is_on(id) {
            self.turn_on(id);
        }
    }
}

/// One screencast frame as the browser sent it.
pub struct RawFrame {
    /// Base64 JPEG.
    pub data: String,
    /// What acknowledges it (`Page.screencastFrame`'s `sessionId`).
    pub ack: Value,
    /// The page's size in CSS pixels (`metadata.deviceWidth`, `deviceHeight`) and the top
    /// offset of its picture.
    pub device_width: f64,
    pub device_height: f64,
    pub offset_top: f64,
}

/// A target's own CDP session on the daemon's connection.
#[async_trait]
pub trait Caster: Send + Sync {
    async fn send(&self, method: &str, params: Value) -> Result<Value>;
}

/// An attached target: its session, and its screencast frames (the receiver ends when the
/// target or the connection does).
pub struct Opened {
    pub caster: Arc<dyn Caster>,
    pub frames: mpsc::UnboundedReceiver<RawFrame>,
}

/// Attaches the daemon's own connection to a tab (a test puts a fake one behind it).
#[async_trait]
pub trait CastOpener: Send + Sync {
    /// `tab_gone` when the target cannot be attached.
    async fn open(&self, target: &str) -> Result<Opened, RpcError>;
    /// Right before `target` is brought to the front by the screen, not by a person.
    fn bringing_to_front(&self, _target: &str) {}
}

/// A kept frame.
#[derive(Debug)]
struct Frame {
    seq: u64,
    w: u32,
    h: u32,
    jpeg: String,
    device_width: f64,
    device_height: f64,
    offset_top: f64,
}

/// A running screencast of one session's tab.
struct Cast {
    target: String,
    caster: Arc<dyn Caster>,
    latest: watch::Receiver<Option<Arc<Frame>>>,
    asked: Arc<Mutex<Instant>>,
    task: JoinHandle<()>,
}

impl Drop for Cast {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Cast {
    fn alive(&self) -> bool {
        !self.task.is_finished()
    }
}

/// A session's input allowance: at most `MAX_EVENTS` in any one second (a sliding window
/// of the calls let through).
#[derive(Default)]
struct Window {
    sent: VecDeque<(Instant, usize)>,
}

impl Window {
    fn take(&mut self, n: usize, now: Instant) -> bool {
        while self
            .sent
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) >= Duration::from_secs(1))
        {
            self.sent.pop_front();
        }
        let used: usize = self.sent.iter().map(|(_, k)| k).sum();
        if used + n > MAX_EVENTS {
            return false;
        }
        self.sent.push_back((now, n));
        true
    }
}

/// A session's screencast being opened: one at a time a session; `ended` once the session
/// ended (what the open makes is then dropped).
#[derive(Default)]
struct Opening {
    turn: tokio::sync::Mutex<()>,
    ended: AtomicBool,
}

/// The daemon's remote screens: one screencast a session at most.
pub struct Screen {
    pub control: Arc<HumanControl>,
    opener: Arc<dyn CastOpener>,
    /// Held only to look up, put in or take out: never across a browser round trip.
    casts: Mutex<HashMap<SessionId, Arc<Cast>>>,
    opening: Mutex<HashMap<SessionId, Arc<Opening>>>,
    /// Frame numbers, across the daemon's screencasts (a new one goes on counting).
    seq: Arc<AtomicU64>,
    windows: Mutex<HashMap<SessionId, Window>>,
    cast_idle: Duration,
}

/// What `screen.input` did, to be logged in the session's action log.
pub struct Logged {
    pub target: String,
    pub inputs: Vec<HumanInput>,
}

impl Screen {
    pub fn new(control: Arc<HumanControl>, opener: Arc<dyn CastOpener>) -> Screen {
        Screen::with_idle(control, opener, CAST_IDLE)
    }

    pub fn with_idle(
        control: Arc<HumanControl>,
        opener: Arc<dyn CastOpener>,
        cast_idle: Duration,
    ) -> Screen {
        Screen {
            control,
            opener,
            casts: Mutex::new(HashMap::new()),
            opening: Mutex::new(HashMap::new()),
            seq: Arc::new(AtomicU64::new(0)),
            windows: Mutex::new(HashMap::new()),
            cast_idle,
        }
    }

    /// The session ended: its control and its screencast end with it, at once (an open
    /// under way is not waited for: what it makes is dropped).
    pub async fn end_session(&self, id: &SessionId) {
        self.control.turn_off(id);
        self.windows.lock().unwrap().remove(id);
        // First: an open that finishes from here on does not put its screencast in.
        if let Some(o) = self.opening.lock().unwrap().remove(id) {
            o.ended.store(true, Ordering::SeqCst);
        }
        let cast = self.casts.lock().unwrap().remove(id);
        drop(cast);
    }

    /// Forgets the session's screencast if it is still `cast`.
    fn forget(&self, id: &SessionId, cast: &Arc<Cast>) {
        let mut casts = self.casts.lock().unwrap();
        if casts.get(id).is_some_and(|c| Arc::ptr_eq(c, cast)) {
            casts.remove(id);
        }
    }

    /// The session's live screencast of `target`, started when there is none (an earlier
    /// one of another tab ends). Other sessions are not held up while it opens.
    async fn cast_for(&self, id: &SessionId, target: &str) -> Result<Arc<Cast>, RpcError> {
        let opening = self
            .opening
            .lock()
            .unwrap()
            .entry(id.clone())
            .or_default()
            .clone();
        let _turn = opening.turn.lock().await;
        if opening.ended.load(Ordering::SeqCst) {
            return Err(no_session(&id.0));
        }
        if let Some(c) = self.live_cast(id).filter(|c| c.target == target) {
            return Ok(c);
        }
        let old = self.casts.lock().unwrap().remove(id);
        drop(old);
        let Opened { caster, frames } = self.opener.open(target).await?;
        // A background tab draws nothing (gate G7).
        self.opener.bringing_to_front(target);
        caster
            .send("Page.bringToFront", json!({}))
            .await
            .map_err(|_| tab_gone())?;
        caster
            .send("Page.startScreencast", cast_params())
            .await
            .map_err(|_| tab_gone())?;
        let (tx, latest) = watch::channel(None);
        let asked = Arc::new(Mutex::new(Instant::now()));
        let task = tokio::spawn(run_cast(
            caster.clone(),
            frames,
            tx,
            self.seq.clone(),
            asked.clone(),
            self.cast_idle,
        ));
        let cast = Arc::new(Cast {
            target: target.to_string(),
            caster,
            latest,
            asked,
            task,
        });
        let mut casts = self.casts.lock().unwrap();
        // The session ended while this opened (checked under the lock `end_session` takes
        // after marking it).
        if opening.ended.load(Ordering::SeqCst) {
            return Err(no_session(&id.0));
        }
        casts.insert(id.clone(), cast.clone());
        Ok(cast)
    }

    fn live_cast(&self, id: &SessionId) -> Option<Arc<Cast>> {
        self.casts
            .lock()
            .unwrap()
            .get(id)
            .filter(|c| c.alive())
            .cloned()
    }

    /// `screen.next`: the session's next frame after `after`, waiting up to `max_wait`.
    /// The screen shows `target` or, without one, the tab it shows already, else the
    /// session's last; a frame is handed out only while its tab is still the session's.
    /// The answer says whether a person controls the session now (`control`).
    pub async fn next(
        &self,
        id: &SessionId,
        sessions: &dyn ScreenSessions,
        target: Option<&str>,
        after: u64,
        max_wait: Duration,
    ) -> Result<Value, RpcError> {
        let targets = sessions.targets(id)?;
        let current = self.live_cast(id).map(|c| c.target.clone());
        let target = match target {
            Some(t) if targets.iter().any(|x| x == t) => t.to_string(),
            Some(_) => return Err(tab_gone()),
            None => match current.filter(|c| targets.contains(c)) {
                Some(c) => c,
                None => targets.last().cloned().ok_or_else(tab_gone)?,
            },
        };
        // Someone is watching: a person's control goes on.
        self.control.renew(id);
        let deadline = Instant::now() + max_wait.min(MAX_WAIT);
        let mut tries = 0;
        let (got, cast) = loop {
            let cast = self.cast_for(id, &target).await?;
            *cast.asked.lock().unwrap() = Instant::now();
            let mut rx = cast.latest.clone();
            let wait = rx.wait_for(|f| f.as_ref().is_some_and(|f| f.seq > after));
            let got = match tokio::time::timeout_at(deadline, wait).await {
                Ok(Ok(f)) => Ok(f.clone()),
                Ok(Err(_)) => Err(()),
                Err(_) => Ok(None),
            };
            match got {
                Ok(f) => break (f, cast),
                // The screencast ended: its tab closed (attaching again fails), or it had
                // stopped for want of asking just as this asked (once more).
                Err(()) => {
                    self.forget(id, &cast);
                    tries += 1;
                    if tries > 1 {
                        return Err(tab_gone());
                    }
                }
            }
        };
        // The tab may have left the session while this waited (another group, closed): its
        // picture is not the session's any more.
        let targets = sessions.targets(id)?;
        if !targets.contains(&target) {
            self.forget(id, &cast);
            return Err(tab_gone());
        }
        let mut out = json!({ "targetId": target, "targets": targets });
        match got {
            Some(f) => {
                out["seq"] = f.seq.into();
                out["w"] = f.w.into();
                out["h"] = f.h.into();
                out["jpeg"] = f.jpeg.clone().into();
            }
            // Nothing new in time: no picture.
            None => out["seq"] = after.into(),
        }
        // Whether a person controls the session now, as it is after the wait: the relay
        // tells the viewer when control it turned on is off here (the lease ran out, a
        // `screen.control {on: false}` on this socket, design 3a-100).
        out["control"] = self.control.is_on(id).into();
        Ok(out)
    }

    /// `screen.control`: on (the session's screen must be open) or off.
    pub async fn set_control(&self, id: &SessionId, on: bool) -> Result<Value, RpcError> {
        if !on {
            let was = self.control.turn_off(id);
            return Ok(json!({ "on": false, "was": was }));
        }
        if self.live_cast(id).is_none() {
            return Err(invalid(
                "the session's screen is not open (screen.next first)",
            ));
        }
        self.control.turn_on(id);
        Ok(json!({ "on": true }))
    }

    /// `screen.input`: the events, in order, to the tab the screen shows, while it is one of
    /// the session's `targets` and, when the viewer names the tab its frame showed
    /// (`target`), that tab (another view of the session may have switched the screencast
    /// to another tab: what a person typed never lands in a tab they do not see). What to
    /// log.
    pub async fn input(
        &self,
        id: &SessionId,
        targets: &[String],
        target: Option<&str>,
        device: &str,
        events: &Value,
    ) -> Result<Logged, RpcError> {
        if !self.control.is_on(id) {
            return Err(control_off());
        }
        let list = events
            .as_array()
            .ok_or_else(|| invalid("events must be a list"))?;
        if list.len() > MAX_EVENTS {
            return Err(rpc(
                codes::LIMIT_EXCEEDED,
                format!("at most {MAX_EVENTS} events a call"),
            ));
        }
        let cast = self
            .live_cast(id)
            .ok_or_else(|| invalid("the session's screen is not open"))?;
        // A tab that left the session (another group, closed) gets no input.
        if !targets.contains(&cast.target) {
            self.forget(id, &cast);
            return Err(tab_gone());
        }
        // The screen shows another tab than the one the person sees.
        if target.is_some_and(|t| t != cast.target) {
            return Err(tab_gone());
        }
        let frame = cast
            .latest
            .borrow()
            .clone()
            .ok_or_else(|| invalid("no frame was shown yet"))?;
        let parsed = list
            .iter()
            .enumerate()
            .map(|(i, e)| {
                parse_event(e, &frame).map_err(|why| invalid(format!("event {i}: {why}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let allowed = self
            .windows
            .lock()
            .unwrap()
            .entry(id.clone())
            .or_default()
            .take(parsed.len(), Instant::now());
        if !allowed {
            return Err(rpc(
                codes::LIMIT_EXCEEDED,
                format!("at most {MAX_EVENTS} input events a second"),
            ));
        }
        self.control.renew(id);
        for e in &parsed {
            for (method, params) in e.commands() {
                // The browser's own error is not passed on (it could quote the event).
                cast.caster
                    .send(method, params)
                    .await
                    .map_err(|_| tab_gone())?;
            }
        }
        Ok(Logged {
            target: cast.target.clone(),
            inputs: summary(&parsed, device),
        })
    }
}

/// Has the tab drawn again: a screenshot's forced redraw is a change the screencast sends
/// (its picture is not used). Not waited for.
fn nudge(caster: &Arc<dyn Caster>) {
    let caster = caster.clone();
    tokio::spawn(async move {
        let _ = tokio::time::timeout(
            MAX_WAIT,
            caster.send(
                "Page.captureScreenshot",
                json!({ "format": "jpeg", "quality": 10 }),
            ),
        )
        .await;
    });
}

/// Takes the browser's frames: the latest kept, each acknowledged no sooner than
/// `FRAME_GAP` after the last; ends when the frames do or nobody asked for `idle`. Until
/// the first frame comes, the tab is redrawn now and then (`nudge`).
async fn run_cast(
    caster: Arc<dyn Caster>,
    mut frames: mpsc::UnboundedReceiver<RawFrame>,
    tx: watch::Sender<Option<Arc<Frame>>>,
    seq: Arc<AtomicU64>,
    asked: Arc<Mutex<Instant>>,
    idle: Duration,
) {
    let debug = crate::testenv::hooks();
    let started = Instant::now();
    let mut last_ack: Option<Instant> = None;
    let idle_over = || asked.lock().unwrap().elapsed() >= idle;
    // While the first frame has not come: when to redraw next, and how often it was.
    let mut first = true;
    let mut next_nudge = started + FIRST_FRAME_NUDGE;
    let mut nudges = 0;
    loop {
        let mut tick = Duration::from_millis(250).min(idle);
        if first && nudges < MAX_NUDGES {
            tick = tick.min(next_nudge.saturating_duration_since(Instant::now()));
        }
        let raw = tokio::select! {
            f = frames.recv() => match f {
                Some(f) => f,
                None => return,
            },
            _ = tokio::time::sleep(tick) => {
                if first && nudges < MAX_NUDGES && Instant::now() >= next_nudge {
                    nudges += 1;
                    if debug {
                        eprintln!(
                            "pegboard: screen: no frame {} ms after the screencast began: redraw {nudges}",
                            started.elapsed().as_millis()
                        );
                    }
                    nudge(&caster);
                    next_nudge = Instant::now() + NUDGE_EVERY;
                }
                if idle_over() {
                    break;
                }
                continue;
            }
        };
        if first {
            first = false;
            if debug {
                eprintln!(
                    "pegboard: screen: first frame {} ms after the screencast began ({nudges} redraws)",
                    started.elapsed().as_millis()
                );
            }
        }
        match checked_frame(&raw, &seq) {
            Some(f) => {
                tx.send_replace(Some(Arc::new(f)));
            }
            None if debug => eprintln!(
                "pegboard: screen: a frame was dropped ({} base64 bytes; not a JPEG or too big)",
                raw.data.len()
            ),
            None => {}
        }
        if let Some(at) = last_ack {
            tokio::time::sleep_until(at + FRAME_GAP).await;
        }
        if caster
            .send("Page.screencastFrameAck", json!({ "sessionId": raw.ack }))
            .await
            .is_err()
        {
            return;
        }
        last_ack = Some(Instant::now());
        if idle_over() {
            break;
        }
    }
    let _ = tokio::time::timeout(
        Duration::from_secs(1),
        caster.send("Page.stopScreencast", json!({})),
    )
    .await;
}

/// A frame that is a JPEG within the size limit, numbered; `None` otherwise (dropped).
fn checked_frame(raw: &RawFrame, seq: &AtomicU64) -> Option<Frame> {
    if raw.data.len() > MAX_FRAME_BYTES / 3 * 4 + 4 {
        return None;
    }
    let bytes = data_encoding::BASE64.decode(raw.data.as_bytes()).ok()?;
    if bytes.len() > MAX_FRAME_BYTES {
        return None;
    }
    let (w, h) = jpeg_size(&bytes)?;
    let size = |v: f64, fallback: u32| {
        if v.is_finite() && v > 0.0 {
            v
        } else {
            f64::from(fallback)
        }
    };
    Some(Frame {
        seq: seq.fetch_add(1, Ordering::SeqCst) + 1,
        w,
        h,
        jpeg: data_encoding::BASE64.encode(&bytes),
        device_width: size(raw.device_width, w),
        device_height: size(raw.device_height, h),
        offset_top: if raw.offset_top.is_finite() {
            raw.offset_top.max(0.0)
        } else {
            0.0
        },
    })
}

/// One checked input event, in the page's CSS pixels. `Debug` never shows a key.
#[derive(Clone, PartialEq)]
enum Event {
    Move {
        x: f64,
        y: f64,
        modifiers: u8,
    },
    Down {
        x: f64,
        y: f64,
        button: &'static str,
        clicks: u8,
        modifiers: u8,
    },
    Up {
        x: f64,
        y: f64,
        button: &'static str,
        clicks: u8,
        modifiers: u8,
    },
    Click {
        x: f64,
        y: f64,
        button: &'static str,
        clicks: u8,
        modifiers: u8,
    },
    Wheel {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
        modifiers: u8,
    },
    KeyDown {
        key: String,
        code: String,
        text: Option<String>,
        key_code: u8,
        modifiers: u8,
    },
    KeyUp {
        key: String,
        code: String,
        key_code: u8,
        modifiers: u8,
    },
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Event::Move { x, y, .. } => write!(f, "Move({x}, {y})"),
            Event::Down { x, y, .. } => write!(f, "Down({x}, {y})"),
            Event::Up { x, y, .. } => write!(f, "Up({x}, {y})"),
            Event::Click { x, y, .. } => write!(f, "Click({x}, {y})"),
            Event::Wheel { x, y, .. } => write!(f, "Wheel({x}, {y})"),
            Event::KeyDown { .. } => f.write_str("KeyDown([hidden])"),
            Event::KeyUp { .. } => f.write_str("KeyUp([hidden])"),
        }
    }
}

/// The longest key name and code (`ArrowLeft`, `NumpadDecimal`), and a key's text.
const MAX_KEY_CHARS: usize = 32;
const MAX_TEXT_CHARS: usize = 8;
/// The largest wheel step.
const MAX_DELTA: f64 = 10_000.0;

/// Reads one event. The reason never quotes a value.
fn parse_event(e: &Value, frame: &Frame) -> Result<Event, &'static str> {
    let o = e.as_object().ok_or("not an object")?;
    let kind = o.get("type").and_then(Value::as_str).ok_or("no type")?;
    let allowed: &[&str] = match kind {
        "move" => &["type", "x", "y", "modifiers"],
        "down" | "up" | "click" => &["type", "x", "y", "button", "clickCount", "modifiers"],
        "wheel" => &["type", "x", "y", "deltaX", "deltaY", "modifiers"],
        "keydown" => &["type", "key", "code", "text", "keyCode", "modifiers"],
        "keyup" => &["type", "key", "code", "keyCode", "modifiers"],
        _ => return Err("unknown type"),
    };
    if o.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err("a field that is not of its type");
    }
    let modifiers = small(o, "modifiers", 0, 15, "modifiers")?;
    let point = |o: &Map<String, Value>| -> Result<(f64, f64), &'static str> {
        let x = o.get("x").and_then(Value::as_f64).ok_or("no x")?;
        let y = o.get("y").and_then(Value::as_f64).ok_or("no y")?;
        if !(0.0..=f64::from(frame.w)).contains(&x) || !(0.0..=f64::from(frame.h)).contains(&y) {
            return Err("outside the frame");
        }
        // Frame pixels to the page's CSS pixels.
        Ok((
            x * frame.device_width / f64::from(frame.w),
            y * frame.device_height / f64::from(frame.h) + frame.offset_top,
        ))
    };
    let button = |o: &Map<String, Value>| -> Result<&'static str, &'static str> {
        match o.get("button").map(Value::as_str) {
            None | Some(Some("left")) => Ok("left"),
            Some(Some("middle")) => Ok("middle"),
            Some(Some("right")) => Ok("right"),
            Some(_) => Err("unknown button"),
        }
    };
    let key = |name: &'static str| -> Result<String, &'static str> {
        let v = o
            .get(name)
            .and_then(Value::as_str)
            .ok_or("no key or code")?;
        if v.chars().count() > MAX_KEY_CHARS {
            return Err("key or code too long");
        }
        Ok(v.to_string())
    };
    Ok(match kind {
        "move" => {
            let (x, y) = point(o)?;
            Event::Move { x, y, modifiers }
        }
        "down" | "up" | "click" => {
            let (x, y) = point(o)?;
            let button = button(o)?;
            let clicks = small(o, "clickCount", 1, 3, "clickCount")?.max(1);
            match kind {
                "down" => Event::Down {
                    x,
                    y,
                    button,
                    clicks,
                    modifiers,
                },
                "up" => Event::Up {
                    x,
                    y,
                    button,
                    clicks,
                    modifiers,
                },
                _ => Event::Click {
                    x,
                    y,
                    button,
                    clicks,
                    modifiers,
                },
            }
        }
        "wheel" => {
            let (x, y) = point(o)?;
            let delta = |name| -> Result<f64, &'static str> {
                let d = o
                    .get(name)
                    .map_or(Some(0.0), Value::as_f64)
                    .ok_or("bad delta")?;
                if !d.is_finite() || d.abs() > MAX_DELTA {
                    return Err("delta too large");
                }
                Ok(d)
            };
            Event::Wheel {
                x,
                y,
                dx: delta("deltaX")?,
                dy: delta("deltaY")?,
                modifiers,
            }
        }
        "keydown" => {
            let text = match o.get("text") {
                None => None,
                Some(Value::String(t)) if t.chars().count() <= MAX_TEXT_CHARS => {
                    Some(t.clone()).filter(|t| !t.is_empty())
                }
                Some(_) => return Err("text too long or not text"),
            };
            Event::KeyDown {
                key: key("key")?,
                code: key("code")?,
                text,
                key_code: small(o, "keyCode", 0, 255, "keyCode")?,
                modifiers,
            }
        }
        _ => Event::KeyUp {
            key: key("key")?,
            code: key("code")?,
            key_code: small(o, "keyCode", 0, 255, "keyCode")?,
            modifiers,
        },
    })
}

/// Checks a viewer's input events as the remote daemon reads them (their kinds and fields,
/// at most `MAX_EVENTS`, points inside a `w`×`h` frame), on the viewing device before they
/// leave it (phase 5 task 10b). The number of events; the reason never quotes a value.
pub fn check_events(events: &Value, w: u32, h: u32) -> Result<usize, RpcError> {
    let list = events
        .as_array()
        .ok_or_else(|| invalid("events must be a list"))?;
    if list.is_empty() {
        return Err(invalid("no event"));
    }
    if list.len() > MAX_EVENTS {
        return Err(rpc(
            codes::LIMIT_EXCEEDED,
            format!("at most {MAX_EVENTS} events a call"),
        ));
    }
    let frame = Frame {
        seq: 0,
        w,
        h,
        jpeg: String::new(),
        device_width: f64::from(w),
        device_height: f64::from(h),
        offset_top: 0.0,
    };
    for (i, e) in list.iter().enumerate() {
        parse_event(e, &frame).map_err(|why| invalid(format!("event {i}: {why}")))?;
    }
    Ok(list.len())
}

/// An optional small whole number within `lo..=hi` (0 when absent).
fn small(
    o: &Map<String, Value>,
    name: &str,
    lo: u64,
    hi: u64,
    why: &'static str,
) -> Result<u8, &'static str> {
    match o.get(name) {
        None => Ok(0),
        Some(v) => v
            .as_u64()
            .filter(|n| (lo..=hi).contains(n))
            .map(|n| n as u8)
            .ok_or(why),
    }
}

impl Event {
    /// The CDP commands that do it, in order.
    fn commands(&self) -> Vec<(&'static str, Value)> {
        let mouse = |kind: &str, x: f64, y: f64, button: &str, clicks: u8, modifiers: u8| {
            (
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": x, "y": y, "button": button,
                        "clickCount": clicks, "modifiers": modifiers }),
            )
        };
        match self {
            Event::Move { x, y, modifiers } => vec![(
                "Input.dispatchMouseEvent",
                json!({ "type": "mouseMoved", "x": x, "y": y, "modifiers": modifiers }),
            )],
            Event::Down {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => vec![mouse("mousePressed", *x, *y, button, *clicks, *modifiers)],
            Event::Up {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => vec![mouse("mouseReleased", *x, *y, button, *clicks, *modifiers)],
            Event::Click {
                x,
                y,
                button,
                clicks,
                modifiers,
            } => vec![
                mouse("mousePressed", *x, *y, button, *clicks, *modifiers),
                mouse("mouseReleased", *x, *y, button, *clicks, *modifiers),
            ],
            Event::Wheel {
                x,
                y,
                dx,
                dy,
                modifiers,
            } => vec![(
                "Input.dispatchMouseEvent",
                json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy,
                        "modifiers": modifiers }),
            )],
            Event::KeyDown {
                key,
                code,
                text,
                key_code,
                modifiers,
            } => {
                let mut p = json!({
                    "type": if text.is_some() { "keyDown" } else { "rawKeyDown" },
                    "key": key, "code": code, "modifiers": modifiers,
                    "windowsVirtualKeyCode": key_code,
                });
                if let Some(t) = text {
                    p["text"] = t.clone().into();
                    p["unmodifiedText"] = t.clone().into();
                }
                vec![("Input.dispatchKeyEvent", p)]
            }
            Event::KeyUp {
                key,
                code,
                key_code,
                modifiers,
            } => vec![(
                "Input.dispatchKeyEvent",
                json!({ "type": "keyUp", "key": key, "code": code, "modifiers": modifiers,
                        "windowsVirtualKeyCode": key_code }),
            )],
        }
    }
}

/// What the log keeps of a call's events: each press (a click or a button going down) with
/// its place; the wheel steps and the key presses counted, one entry each.
fn summary(events: &[Event], device: &str) -> Vec<HumanInput> {
    let entry = |kind, x: Option<f64>, y: Option<f64>, count| HumanInput {
        via: "remote".into(),
        device: device.to_string(),
        kind,
        x: x.map(|v| v.round() as i64),
        y: y.map(|v| v.round() as i64),
        count,
    };
    let mut out = Vec::new();
    let (mut wheels, mut keys) = (0u32, 0u32);
    for e in events {
        match e {
            Event::Click { x, y, .. } | Event::Down { x, y, .. } => {
                out.push(entry(HumanInputKind::Click, Some(*x), Some(*y), None))
            }
            Event::Wheel { .. } => wheels += 1,
            Event::KeyDown { .. } => keys += 1,
            Event::Move { .. } | Event::Up { .. } | Event::KeyUp { .. } => {}
        }
    }
    if wheels > 0 {
        out.push(entry(HumanInputKind::Scroll, None, None, Some(wheels)));
    }
    if keys > 0 {
        out.push(entry(HumanInputKind::Keys, None, None, Some(keys)));
    }
    out
}

/// A device ID as the relay names one (`d_…`), never a long or odd value.
fn device_param(o: &Map<String, Value>) -> Result<String, RpcError> {
    o.get("device")
        .and_then(Value::as_str)
        .filter(|d| {
            d.len() <= 64
                && d.starts_with("d_")
                && d.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .map(str::to_owned)
        .ok_or_else(|| invalid("screen.input needs the device (d_…)"))
}

/// The params object, with only the fields named (none of their values quoted).
fn object<'a>(p: &'a Value, fields: &[&str]) -> Result<&'a Map<String, Value>, RpcError> {
    let o = p
        .as_object()
        .ok_or_else(|| invalid("params must be an object"))?;
    if let Some(k) = o.keys().find(|k| !fields.contains(&k.as_str())) {
        // A field's name is not secret (a value is).
        let k: String = k.chars().take(32).collect();
        return Err(invalid(format!("unknown field {k:?}")));
    }
    Ok(o)
}

fn session_param(o: &Map<String, Value>) -> Result<SessionId, RpcError> {
    o.get("sessionId")
        .and_then(Value::as_str)
        .and_then(SessionId::parse)
        .ok_or_else(|| invalid("a screen method needs its sessionId"))
}

/// How the screen methods reach the daemon: the session's tabs (`session_not_found` when it
/// is not open), and the action log.
pub trait ScreenSessions: Send + Sync {
    fn targets(&self, id: &SessionId) -> Result<Vec<String>, RpcError>;
    /// What a person did in `target`, for the session's action log.
    fn log_input(&self, id: &SessionId, target: &str, inputs: Vec<HumanInput>);
}

/// Writes what a person did to the session's action log, in a task of its own: a command
/// that holds the log does not hold up the person's input. Nothing is written once the log
/// has ended.
pub fn write_inputs(
    log: SessionLog,
    id: &SessionId,
    target: &str,
    inputs: Vec<HumanInput>,
) -> JoinHandle<()> {
    let ts = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let (id, target) = (id.0.clone(), target.to_string());
    tokio::spawn(async move {
        let mut log = log.lock().await;
        if log.manifest().ended_at.is_some() {
            return;
        }
        for input in inputs {
            if let Err(e) = log.append(ActionEntry::remote_input(&id, &ts, &target, input)) {
                eprintln!("pegboard: session {id}: a person's input was not logged: {e}");
                return;
            }
        }
    })
}

/// Answers `screen.next`, `screen.input` and `screen.control`; `None` for other methods.
pub async fn screen_method(
    screen: &Screen,
    sessions: &dyn ScreenSessions,
    method: &str,
    p: &Value,
) -> Option<Result<Value, RpcError>> {
    let run = async {
        match method {
            "screen.next" => {
                let o = object(p, &["sessionId", "targetId", "after", "maxWaitMs"])?;
                let id = session_param(o)?;
                let target = match o.get("targetId") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(t)) => Some(t.as_str()),
                    Some(_) => return Err(invalid("targetId must be a tab's id")),
                };
                let after = match o.get("after") {
                    None => 0,
                    Some(v) => v
                        .as_u64()
                        .ok_or_else(|| invalid("after must be a frame number"))?,
                };
                let wait = match o.get("maxWaitMs") {
                    None => MAX_WAIT,
                    Some(v) => Duration::from_millis(
                        v.as_u64()
                            .filter(|ms| *ms <= MAX_WAIT.as_millis() as u64)
                            .ok_or_else(|| invalid("maxWaitMs must be 0 to 2000"))?,
                    ),
                };
                screen.next(&id, sessions, target, after, wait).await
            }
            "screen.control" => {
                let o = object(p, &["sessionId", "on"])?;
                let id = session_param(o)?;
                let on = o
                    .get("on")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| invalid("on must be true or false"))?;
                if !on {
                    // Off is always taken, even for a session that just ended.
                    return screen.set_control(&id, false).await;
                }
                sessions.targets(&id)?;
                screen.set_control(&id, true).await
            }
            "screen.input" => {
                let o = object(p, &["sessionId", "device", "events", "targetId"])?;
                let id = session_param(o)?;
                let device = device_param(o)?;
                let target = match o.get("targetId") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(t)) => Some(t.as_str()),
                    Some(_) => return Err(invalid("targetId must be a tab's id")),
                };
                let Ok(targets) = sessions.targets(&id) else {
                    return Err(no_session(&id.0));
                };
                let events = o.get("events").unwrap_or(&Value::Null);
                let logged = screen.input(&id, &targets, target, &device, events).await?;
                let n = logged.inputs.len();
                if n > 0 {
                    sessions.log_input(&id, &logged.target, logged.inputs);
                }
                Ok(json!({ "logged": n }))
            }
            _ => Err(invalid("not a screen method")),
        }
    };
    match method {
        "screen.next" | "screen.input" | "screen.control" => Some(run.await),
        _ => None,
    }
}

/// The daemon's screencasts: a virtual connection of its browser link a tab, never the
/// session proxy's.
pub struct LinkCasts {
    pub link: BrowserLink,
    pub recorder: Arc<Recorder>,
}

struct LinkCaster {
    conn: CdpConn,
    session: String,
}

impl Drop for LinkCaster {
    fn drop(&mut self) {
        // Its sessions are detached, which ends the screencast.
        self.conn.close();
    }
}

#[async_trait]
impl Caster for LinkCaster {
    async fn send(&self, method: &str, params: Value) -> Result<Value> {
        self.conn.send(method, params, Some(&self.session)).await
    }
}

#[async_trait]
impl CastOpener for LinkCasts {
    async fn open(&self, target: &str) -> Result<Opened, RpcError> {
        let (conn, mut queue) = CdpConn::over_queued(&self.link)
            .await
            .map_err(|_| rpc(codes::NOT_RUNNING, "the browser connection is gone"))?;
        let session = match conn.attach(target).await {
            Ok(s) => s,
            Err(_) => {
                conn.close();
                return Err(tab_gone());
            }
        };
        let (tx, frames) = mpsc::unbounded_channel();
        let mine = session.clone();
        tokio::spawn(async move {
            while let Some(e) = queue.recv().await {
                let p = &e.params;
                match (e.method.as_str(), e.session_id.as_deref()) {
                    ("Page.screencastFrame", Some(s)) if s == mine => {
                        let m = &p["metadata"];
                        let f = |k: &str| m[k].as_f64().unwrap_or(0.0);
                        let raw = RawFrame {
                            data: p["data"].as_str().unwrap_or_default().to_string(),
                            ack: p["sessionId"].clone(),
                            device_width: f("deviceWidth"),
                            device_height: f("deviceHeight"),
                            offset_top: f("offsetTop"),
                        };
                        if tx.send(raw).is_err() {
                            return;
                        }
                    }
                    ("Target.detachedFromTarget", None) if p["sessionId"] == mine.as_str() => {
                        return
                    }
                    ("Inspector.detached", Some(s)) if s == mine => return,
                    ("Page.screencastVisibilityChanged", Some(s))
                        if s == mine && crate::testenv::hooks() =>
                    {
                        eprintln!(
                            "pegboard: screen: the browser says the tab is {}",
                            if p["visible"] == true {
                                "visible"
                            } else {
                                "hidden"
                            }
                        );
                    }
                    _ => {}
                }
            }
        });
        Ok(Opened {
            caster: Arc::new(LinkCaster { conn, session }),
            frames,
        })
    }

    fn bringing_to_front(&self, target: &str) {
        // Not a person's switch of tabs.
        self.recorder.expect_activation(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Frame {
        Frame {
            seq: 1,
            w: 1280,
            h: 800,
            jpeg: String::new(),
            device_width: 640.0,
            device_height: 400.0,
            offset_top: 0.0,
        }
    }

    #[test]
    fn events_map_frame_pixels_to_css_pixels() {
        let f = frame();
        let e = parse_event(&json!({ "type": "click", "x": 640, "y": 400 }), &f).unwrap();
        assert_eq!(
            e,
            Event::Click {
                x: 320.0,
                y: 200.0,
                button: "left",
                clicks: 1,
                modifiers: 0
            }
        );
        let c = e.commands();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].1["type"], "mousePressed");
        assert_eq!(c[1].1["type"], "mouseReleased");
    }

    #[test]
    fn bad_events_are_refused_without_quoting_them() {
        let f = frame();
        let secret = "hunter2-correct-horse";
        for e in [
            json!({ "type": "keydown", "key": "a", "code": "KeyA", "text": secret }),
            json!({ "type": "keydown", "key": secret.repeat(3), "code": "KeyA" }),
            json!({ "type": secret }),
            json!({ "type": "click", "x": 2000, "y": 1, "note": secret }),
            json!({ "type": "click", "x": secret, "y": 1 }),
            json!({ "type": "wheel", "x": 1, "y": 1, "deltaY": 1e9 }),
        ] {
            let why = parse_event(&e, &f).unwrap_err();
            assert!(!why.contains("hunter2"), "{why}");
        }
    }

    #[test]
    fn a_key_event_does_not_show_its_key() {
        let e = parse_event(
            &json!({ "type": "keydown", "key": "q", "code": "KeyQ", "text": "q" }),
            &frame(),
        )
        .unwrap();
        assert_eq!(format!("{e:?}"), "KeyDown([hidden])");
    }

    #[test]
    fn the_log_keeps_counts_and_places_never_text() {
        let f = frame();
        let events: Vec<Event> = [
            json!({ "type": "click", "x": 10, "y": 20 }),
            json!({ "type": "keydown", "key": "s", "code": "KeyS", "text": "s" }),
            json!({ "type": "keyup", "key": "s", "code": "KeyS" }),
            json!({ "type": "keydown", "key": "3", "code": "Digit3", "text": "3" }),
            json!({ "type": "wheel", "x": 1, "y": 1, "deltaY": 100 }),
            json!({ "type": "move", "x": 1, "y": 1 }),
        ]
        .iter()
        .map(|e| parse_event(e, &f).unwrap())
        .collect();
        let s = summary(&events, "d_abc");
        assert_eq!(s.len(), 3);
        assert_eq!(
            (s[0].kind, s[0].x, s[0].y),
            (HumanInputKind::Click, Some(5), Some(10))
        );
        assert_eq!((s[1].kind, s[1].count), (HumanInputKind::Scroll, Some(1)));
        assert_eq!((s[2].kind, s[2].count), (HumanInputKind::Keys, Some(2)));
    }

    #[test]
    fn the_input_allowance_is_sixty_in_any_second() {
        let ms = Duration::from_millis;
        let t0 = Instant::now();
        let mut w = Window::default();
        assert!(w.take(30, t0));
        assert!(w.take(30, t0 + ms(600)));
        // Within the first second all 60 count; at 1 s the first 30 drop out.
        assert!(!w.take(1, t0 + ms(999)));
        assert!(w.take(30, t0 + ms(1000)));
        assert!(!w.take(1, t0 + ms(1599)));
        // Never more than 60 in any one second, however the calls fall.
        let mut w = Window::default();
        let mut sent: Vec<Instant> = Vec::new();
        for step in 0..400u64 {
            let now = t0 + ms(step * 13);
            if w.take(7, now) {
                sent.extend(std::iter::repeat_n(now, 7));
            }
        }
        for (i, a) in sent.iter().enumerate() {
            let in_window = sent[i..]
                .iter()
                .take_while(|b| b.saturating_duration_since(*a) < ms(1000))
                .count();
            assert!(in_window <= MAX_EVENTS, "{in_window} in a second");
        }
    }

    #[test]
    fn a_control_lease_ends_by_itself() {
        let c = HumanControl::with_lease(Duration::from_millis(30));
        let id = SessionId("s_aaaaaaaa".into());
        assert!(!c.is_on(&id));
        c.turn_on(&id);
        assert!(c.is_on(&id));
        std::thread::sleep(Duration::from_millis(40));
        assert!(!c.is_on(&id));
        // A lease that ran out is not renewed.
        c.renew(&id);
        assert!(!c.is_on(&id));
    }
}
