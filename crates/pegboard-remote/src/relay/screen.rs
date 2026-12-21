//! The `screen` channel (design S14-S16, 6.3, 6.6): a device watches, and with
//! `screen.input` controls, a remote session it made through this relay.
//!
//! The device asks (JSON-RPC requests, each answered):
//! - `screen.open {sessionId, targetId?}` (level `screen.view`): the stream shows that
//!   session (its own only: another's is `session_not_found`, design 3a-31), the tab named or
//!   the one the daemon shows. Asked again: another tab of the same session.
//! - `screen.control {on}` and `screen.input {events, targetId?}` (also level
//!   `screen.input`): passed to the daemon for the stream's session, `screen.input` with the
//!   device's ID for the action log. A `sessionId` they carry must be the stream's.
//!   `targetId` is the tab of the frame the device shows: the daemon refuses the input with
//!   `tab_gone` when its screen shows another tab (design 3a-98).
//!
//! The relay sends (notices): `screen.frame {seq, w, h, jpeg, targetId}` only against credit
//! (records `0x10`: the device gives 2, then 1 a frame it drew; without credit only the
//! latest frame is kept), `screen.targets {targetId, targets}` when the session's tabs
//! change, `screen.gone {code}` when the daemon stops showing (the device may open again),
//! `screen.control.off {why}` when control this stream turned on is off (design 3a-100).
//!
//! The relay asks its daemon for frames (`screen.next`, a long wait) for as long as the
//! stream lives, credit or not: that renews a person's control (design 3a-81). When the
//! stream ends, or the device loses `screen.input`, control the stream turned on is turned
//! off at once. Control that ends while the stream lives is told to the device: `revoked`
//! (it lost `screen.input`; told once it is lost, control on or not), `daemon` (a
//! `screen.next` asked after control went on says it is off: the lease ran out, the session
//! ended, or a process of that machine turned it off on the daemon's socket), `gone` (the
//! daemon stopped showing; the relay turns it off). The notice has no way to say "on".

use super::channels::{allowed, audit_call, invalid, own_session, reply, Ctx};
use super::filter::unknown_method;
use pegboard_protocol::{codes, Request, Response, RpcError};
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::log::Level;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// The most frames a device may have asked for and not got (it gives 2, then 1 a frame).
pub const MAX_CREDIT: u32 = 64;
/// The longest `screen.next` waits at the daemon.
const WAIT_MS: u64 = 2000;
/// The largest frame passed on (base64 characters).
const MAX_JPEG_CHARS: usize = 3 << 20;

/// Frames the device will take: added up without overflow, never above `MAX_CREDIT`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Credit(u32);

impl Credit {
    pub fn add(&mut self, n: u32) {
        self.0 = self.0.saturating_add(n).min(MAX_CREDIT);
    }

    /// Takes one frame's credit; false when there is none (the frame is kept, not sent).
    pub fn take(&mut self) -> bool {
        if self.0 == 0 {
            return false;
        }
        self.0 -= 1;
        true
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

/// What a request on the channel asks the stream to do, once its checks passed.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Show `session` (its tab `target`, or the daemon's choice).
    Open {
        session: String,
        target: Option<String>,
    },
    /// Control was turned on or off; the daemon's answer.
    Control { on: bool, answer: Value },
    /// The daemon's answer.
    Answer(Value),
}

fn notice(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// A tab's ID as the browser makes them, never a long or odd value.
fn target_param(p: &Value) -> Result<Option<String>, RpcError> {
    match p.get("targetId") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(t))
            if !t.is_empty() && t.len() <= 64 && t.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            Ok(Some(t.clone()))
        }
        Some(_) => Err(invalid("targetId must be a tab's id")),
    }
}

/// The session `screen.input` and `screen.control` act on: the stream's. One they name is
/// checked for its origin first (another device's is no session), then against the stream's.
fn stream_session(ctx: &Ctx, bound: Option<&str>, p: &Value) -> Result<String, RpcError> {
    let named = match p.get("sessionId") {
        None => None,
        Some(_) => Some(own_session(ctx, p)?),
    };
    let Some(bound) = bound else {
        return Err(invalid("open the screen first (screen.open)"));
    };
    if named.is_some_and(|n| n != bound) {
        return Err(invalid("this stream shows another session"));
    }
    Ok(bound.to_owned())
}

/// Judges one request and does what it asks of the daemon. Blocking.
pub fn decide(ctx: &Ctx, bound: Option<&str>, req: &Request) -> Result<Step, RpcError> {
    let m = req.method.as_str();
    if !allowed(Channel::Screen, m) || !Channel::Screen.allowed(&ctx.peer.levels) {
        return Err(unknown_method(m));
    }
    let input = ctx.peer.levels.contains(&Level::ScreenInput);
    let p = &req.params;
    match m {
        "screen.open" => {
            let session = own_session(ctx, p)?;
            if bound.is_some_and(|b| b != session) {
                return Err(invalid("a screen stream shows one session"));
            }
            Ok(Step::Open {
                session,
                target: target_param(p)?,
            })
        }
        // Without `screen.input` these are not there at all, whatever the session.
        "screen.control" if input => {
            let session = stream_session(ctx, bound, p)?;
            let on = p
                .get("on")
                .and_then(Value::as_bool)
                .ok_or_else(|| invalid("on must be true or false"))?;
            let answer = ctx
                .link
                .call("screen.control", json!({ "sessionId": session, "on": on }))?;
            Ok(Step::Control { on, answer })
        }
        "screen.input" if input => {
            let session = stream_session(ctx, bound, p)?;
            let target = target_param(p)?;
            // Only the events and the tab (checked) are passed on, with the device the
            // end-to-end channel proved.
            let events = p.get("events").cloned().unwrap_or(Value::Null);
            let mut q =
                json!({ "sessionId": session, "device": ctx.peer.device, "events": events });
            if let Some(t) = target {
                q["targetId"] = t.into();
            }
            ctx.link.call("screen.input", q).map(Step::Answer)
        }
        _ => Err(unknown_method(m)),
    }
}

/// A `screen.next` answer and when it was asked (what it says of control counts only when
/// it was asked after control went on).
pub type Polled = (Instant, Result<Value, RpcError>);

/// The daemon's frames for the stream's session, asked one after the other.
struct Poller {
    rx: mpsc::Receiver<Polled>,
    task: JoinHandle<()>,
}

impl Drop for Poller {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Poller {
    fn start(ctx: &Ctx, session: String, target: Option<String>) -> Poller {
        let (tx, rx) = mpsc::channel(1);
        let link = ctx.link.clone();
        let task = tokio::spawn(async move {
            let mut after = 0u64;
            loop {
                let mut p = json!({ "sessionId": session, "after": after, "maxWaitMs": WAIT_MS });
                if let Some(t) = &target {
                    p["targetId"] = t.clone().into();
                }
                let link = link.clone();
                let asked = Instant::now();
                let r = match tokio::task::spawn_blocking(move || link.call("screen.next", p)).await
                {
                    Ok(r) => r,
                    Err(_) => Err(RpcError {
                        code: codes::INTERNAL.into(),
                        message: "asking for a frame failed".into(),
                        data: None,
                    }),
                };
                let failed = r.is_err();
                if let Ok(v) = &r {
                    if v.get("jpeg").is_some() {
                        after = v["seq"].as_u64().unwrap_or(after);
                    }
                }
                // Waits while the stream has not taken the one before (it keeps the latest).
                if tx.send((asked, r)).await.is_err() || failed {
                    return;
                }
            }
        });
        Poller { rx, task }
    }
}

/// One `screen` stream's state.
pub struct ScreenStream {
    pub ctx: Ctx,
    session: Option<String>,
    poller: Option<Poller>,
    /// The latest frame not sent yet (no credit when it came).
    pending: Option<Value>,
    /// The tabs last told to the device.
    told: Option<Value>,
    /// This stream turned control on (and not off since).
    control: bool,
    /// When the daemon last confirmed control on for this stream.
    control_at: Option<Instant>,
    /// The device held `screen.input` when its levels were last seen.
    input: bool,
}

impl ScreenStream {
    pub fn new(ctx: Ctx) -> ScreenStream {
        let input = ctx.peer.levels.contains(&Level::ScreenInput);
        ScreenStream {
            ctx,
            session: None,
            poller: None,
            pending: None,
            told: None,
            control: false,
            control_at: None,
            input,
        }
    }

    /// Answers one request of the device.
    pub async fn request(&mut self, req: Request) -> Response {
        let ctx = self.ctx.clone();
        let bound = self.session.clone();
        let r = req.clone();
        let out = tokio::task::spawn_blocking(move || decide(&ctx, bound.as_deref(), &r))
            .await
            .unwrap_or_else(|_| {
                Err(RpcError {
                    code: codes::INTERNAL.into(),
                    message: "the request failed".into(),
                    data: None,
                })
            });
        let out = out.map(|step| match step {
            Step::Open { session, target } => {
                self.poller = Some(Poller::start(&self.ctx, session.clone(), target));
                self.pending = None;
                self.session = Some(session);
                json!({})
            }
            Step::Control { on, answer } => {
                self.control = on;
                self.control_at = on.then(Instant::now);
                answer
            }
            Step::Answer(v) => v,
        });
        audit_call(&self.ctx.audit, Channel::Screen, &self.ctx.peer, &req, &out);
        reply(req.id, out)
    }

    /// The next answer of the daemon (never, while nothing is shown).
    pub async fn polled(&mut self) -> Option<Polled> {
        match self.poller.as_mut() {
            Some(p) => p.rx.recv().await,
            None => std::future::pending().await,
        }
    }

    /// Takes an answer of the daemon: what to tell the device at once (that control this
    /// stream turned on is off, the tabs when they changed, or that the screen is gone); a
    /// frame is kept until there is credit for it.
    pub async fn on_polled(&mut self, r: Option<Polled>) -> Vec<Value> {
        let mut out = Vec::new();
        let (asked, v) = match r {
            Some((asked, Ok(v))) => (asked, v),
            Some((_, Err(e))) => {
                self.poller = None;
                self.pending = None;
                // Nothing renews the lease now: off at once, and the device told so.
                if self.control_off("gone").await {
                    out.push(off_notice("gone"));
                }
                out.push(notice("screen.gone", json!({ "code": e.code })));
                return out;
            }
            None => {
                self.poller = None;
                return out;
            }
        };
        // The daemon has it off (lease, session end, or turned off on its socket): asked
        // after control went on, so an answer from before cannot end what came after it.
        if self.control
            && v.get("control") == Some(&Value::Bool(false))
            && self.control_at.is_some_and(|at| asked >= at)
        {
            self.control = false;
            self.control_at = None;
            self.ctx.audit.event(
                "screen.control.off",
                json!({ "device": self.ctx.peer.device, "sessionId": self.session,
                        "why": "daemon", "ok": true }),
            );
            out.push(off_notice("daemon"));
        }
        if let Some(jpeg) = v.get("jpeg").and_then(Value::as_str) {
            let w = v["w"].as_u64().filter(|n| (1..=16_384).contains(n));
            let h = v["h"].as_u64().filter(|n| (1..=16_384).contains(n));
            if let (Some(w), Some(h), Some(seq), true) =
                (w, h, v["seq"].as_u64(), jpeg.len() <= MAX_JPEG_CHARS)
            {
                // Only the latest is kept.
                self.pending = Some(notice(
                    "screen.frame",
                    json!({ "seq": seq, "w": w, "h": h, "jpeg": jpeg, "targetId": v["targetId"] }),
                ));
            }
        }
        let tabs = json!({ "targetId": v["targetId"], "targets": v["targets"] });
        if self.told.as_ref() != Some(&tabs) {
            self.told = Some(tabs.clone());
            out.push(notice("screen.targets", tabs));
        }
        out
    }

    /// The kept frame, when there is credit for it (the credit is taken).
    pub fn ready(&mut self, credit: &mut Credit) -> Option<Value> {
        if self.pending.is_some() && credit.take() {
            return self.pending.take();
        }
        None
    }

    /// The device's levels now: control it turned on ends when `screen.input` is gone. What
    /// to tell the device: `screen.control.off {why: "revoked"}` once, when it lost the level.
    pub async fn levels(&mut self, levels: Vec<Level>) -> Option<Value> {
        let input = levels.contains(&Level::ScreenInput);
        self.ctx.peer.levels = levels;
        let lost = self.input && !input;
        self.input = input;
        if !input {
            self.control_off("revoked").await;
        }
        lost.then(|| off_notice("revoked"))
    }

    /// The stream ends: control it turned on ends with it.
    pub async fn end(&mut self, why: &str) {
        self.poller = None;
        self.control_off(why).await;
    }

    /// Turns off control this stream turned on; whether it was on.
    async fn control_off(&mut self, why: &str) -> bool {
        if !self.control {
            return false;
        }
        self.control = false;
        self.control_at = None;
        let Some(session) = self.session.clone() else {
            return true;
        };
        let link = self.ctx.link.clone();
        let s = session.clone();
        let r = tokio::task::spawn_blocking(move || {
            link.call("screen.control", json!({ "sessionId": s, "on": false }))
        })
        .await;
        let ok = matches!(r, Ok(Ok(_)));
        self.ctx.audit.event(
            "screen.control.off",
            json!({ "device": self.ctx.peer.device, "sessionId": session, "why": why, "ok": ok }),
        );
        true
    }
}

/// The notice that control this stream turned on is off (it can say nothing else).
fn off_notice(why: &str) -> Value {
    notice("screen.control.off", json!({ "why": why }))
}

#[cfg(test)]
mod tests {
    use super::super::channels::testing::*;
    use super::*;
    use std::sync::Arc;

    #[test]
    fn credit_adds_up_to_its_cap_without_overflow() {
        let mut c = Credit::default();
        assert!(!c.take());
        c.add(2);
        assert!(c.take() && c.take() && !c.take());
        c.add(u32::MAX);
        c.add(u32::MAX);
        assert_eq!(c.get(), MAX_CREDIT);
    }

    fn frame(seq: u64) -> Option<Polled> {
        Some((
            Instant::now(),
            Ok(json!({
                "seq": seq, "w": 4, "h": 3, "jpeg": format!("frame{seq}"),
                "targetId": "T1", "targets": ["T1"],
            })),
        ))
    }

    /// Without credit nothing is sent and only the latest frame is kept; each credit sends
    /// one frame.
    #[tokio::test]
    async fn frames_go_only_against_credit_and_the_latest_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let c = ctx(
            Arc::new(Link::default()),
            D1,
            vec![Level::ScreenView],
            d.path(),
        );
        let mut s = ScreenStream::new(c);
        let mut credit = Credit::default();
        let told = s.on_polled(frame(1)).await;
        assert_eq!(told.len(), 1);
        assert_eq!(told[0]["method"], "screen.targets");
        assert!(s.on_polled(frame(2)).await.is_empty());
        assert!(s.ready(&mut credit).is_none());
        s.on_polled(frame(3)).await;
        credit.add(2);
        let f = s.ready(&mut credit).unwrap();
        assert_eq!(f["params"]["seq"], 3);
        assert!(
            s.ready(&mut credit).is_none(),
            "one frame was kept, one sent"
        );
        assert_eq!(credit.get(), 1);
        s.on_polled(frame(4)).await;
        assert_eq!(s.ready(&mut credit).unwrap()["params"]["seq"], 4);
        s.on_polled(frame(5)).await;
        assert!(s.ready(&mut credit).is_none());
    }

    /// A stream bound to session `s_aaaaaaaa` (no poller) whose device holds `levels`, the
    /// daemon answering `screen.control`.
    fn bound(link: &Arc<Link>, levels: Vec<Level>, home: &std::path::Path) -> ScreenStream {
        link.answer("session.info_any", Ok(session("s_aaaaaaaa", Some(D1), "t")));
        link.answer("screen.control", Ok(json!({ "on": true })));
        let mut s = ScreenStream::new(ctx(link.clone(), D1, levels, home));
        s.session = Some("s_aaaaaaaa".into());
        s
    }

    fn polled_at(asked: Instant, control: bool) -> Option<Polled> {
        Some((
            asked,
            Ok(json!({ "seq": 0, "targetId": "T1", "targets": ["T1"], "control": control })),
        ))
    }

    fn methods(out: &[Value]) -> Vec<String> {
        out.iter()
            .map(|v| format!("{} {}", v["method"].as_str().unwrap(), v["params"]))
            .collect()
    }

    /// A `screen.next` asked after control went on that says it is off (the lease ran out,
    /// the session ended, or a process of that machine turned it off) is told to the device
    /// once; one asked before control went on says nothing of it (design 3a-100).
    #[tokio::test]
    async fn control_the_daemon_has_off_is_told_once() {
        let d = tempfile::tempdir().unwrap();
        let link = Arc::new(Link::default());
        let mut s = bound(&link, vec![Level::ScreenView, Level::ScreenInput], d.path());
        let before = Instant::now();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        s.request(request("screen.control", json!({ "on": true })))
            .await;
        assert!(s.control);
        // Asked before control went on: an answer about the time before.
        let out = s.on_polled(polled_at(before, false)).await;
        assert!(
            methods(&out).iter().all(|m| !m.contains("control")),
            "{out:?}"
        );
        assert!(s.control);
        // On: nothing to tell.
        let out = s.on_polled(polled_at(Instant::now(), true)).await;
        assert!(out.is_empty(), "{out:?}");
        let out = s.on_polled(polled_at(Instant::now(), false)).await;
        assert_eq!(methods(&out), [r#"screen.control.off {"why":"daemon"}"#]);
        assert!(!s.control);
        let out = s.on_polled(polled_at(Instant::now(), false)).await;
        assert!(out.is_empty(), "told once: {out:?}");
        let audit = std::fs::read_to_string(s.ctx.audit.path()).unwrap();
        assert!(audit.contains(r#""why":"daemon""#), "{audit}");
    }

    /// Losing `screen.input` turns control off at the daemon and is told to the device once,
    /// control on or not; keeping it tells nothing.
    #[tokio::test]
    async fn losing_screen_input_is_told_once() {
        let d = tempfile::tempdir().unwrap();
        let link = Arc::new(Link::default());
        let both = vec![Level::ScreenView, Level::ScreenInput];
        let mut s = bound(&link, both.clone(), d.path());
        assert!(s.levels(both.clone()).await.is_none());
        s.request(request("screen.control", json!({ "on": true })))
            .await;
        assert_eq!(link.calls_of("screen.control"), 1);
        let told = s.levels(vec![Level::ScreenView]).await.unwrap();
        assert_eq!(told, off_notice("revoked"));
        assert_eq!(
            link.calls_of("screen.control"),
            2,
            "turned off at the daemon"
        );
        assert!(s.levels(vec![Level::ScreenView]).await.is_none());
        // Without control on, losing it again is told again.
        assert!(s.levels(both).await.is_none());
        assert_eq!(
            s.levels(vec![Level::ScreenView]).await,
            Some(off_notice("revoked"))
        );
        assert_eq!(link.calls_of("screen.control"), 2);
    }

    /// The daemon stops showing while control is on: the relay turns it off (nothing renews
    /// the lease) and says so before the screen is gone.
    #[tokio::test]
    async fn a_gone_screen_turns_control_off() {
        let d = tempfile::tempdir().unwrap();
        let link = Arc::new(Link::default());
        let mut s = bound(&link, vec![Level::ScreenView, Level::ScreenInput], d.path());
        s.request(request("screen.control", json!({ "on": true })))
            .await;
        let gone = RpcError {
            code: codes::TAB_GONE.into(),
            message: "gone".into(),
            data: None,
        };
        let out = s.on_polled(Some((Instant::now(), Err(gone)))).await;
        assert_eq!(
            methods(&out),
            [
                r#"screen.control.off {"why":"gone"}"#.to_string(),
                format!(r#"screen.gone {{"code":"{}"}}"#, codes::TAB_GONE),
            ]
        );
        assert_eq!(link.calls_of("screen.control"), 2);
        assert!(!s.control);
    }

    #[test]
    fn input_and_control_need_the_level_and_the_streams_session() {
        let d = tempfile::tempdir().unwrap();
        let link = Arc::new(Link::default());
        link.answer("session.info_any", Ok(session("s_aaaaaaaa", Some(D1), "t")));
        link.answer("screen.input", Ok(json!({ "logged": 1 })));
        link.answer("screen.control", Ok(json!({ "on": true })));
        let view = ctx(link.clone(), D1, vec![Level::ScreenView], d.path());
        for m in ["screen.input", "screen.control"] {
            let r = request(
                m,
                json!({ "sessionId": "s_aaaaaaaa", "on": true, "events": [] }),
            );
            assert_eq!(
                decide(&view, Some("s_aaaaaaaa"), &r).unwrap_err(),
                unknown_method(m),
                "{m}"
            );
        }
        let both = ctx(
            link.clone(),
            D1,
            vec![Level::ScreenView, Level::ScreenInput],
            d.path(),
        );
        let input = request("screen.input", json!({ "events": [] }));
        // Not opened yet.
        assert_eq!(
            decide(&both, None, &input).unwrap_err().code,
            codes::INVALID_PARAMS
        );
        assert_eq!(
            decide(&both, Some("s_aaaaaaaa"), &input).unwrap(),
            Step::Answer(json!({ "logged": 1 }))
        );
        assert_eq!(link.calls_of("screen.input"), 1);
        let on = request("screen.control", json!({ "on": true }));
        assert!(matches!(
            decide(&both, Some("s_aaaaaaaa"), &on).unwrap(),
            Step::Control { on: true, .. }
        ));
    }
}
