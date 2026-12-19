use std::sync::Mutex as StdMutex;

use pegboard_protocol::SessionPolicy;

use super::*;

/// A browser responder whose `show` succeeds or fails as told, and which records what it
/// was asked.
#[derive(Default)]
struct FakeBrowser {
    fail: bool,
    /// `cancel` takes this long.
    slow_cancel: Option<Duration>,
    shown: StdMutex<Vec<String>>,
    cancelled: StdMutex<Vec<String>>,
}

#[async_trait]
impl BrowserResponder for FakeBrowser {
    async fn show(&self, req: &ConfirmRequired, _place: &ConfirmPlace) -> anyhow::Result<()> {
        self.shown.lock().unwrap().push(req.confirm_id.clone());
        if self.fail {
            anyhow::bail!("no window for that profile");
        }
        Ok(())
    }

    async fn cancel(&self, confirm_id: &str) {
        self.cancelled.lock().unwrap().push(confirm_id.to_string());
        if let Some(d) = self.slow_cancel {
            tokio::time::sleep(d).await;
        }
    }
}

fn sid(s: &str) -> SessionId {
    SessionId(format!("s_{s}"))
}

const A: &str = "aaaaaaaa";
const B: &str = "bbbbbbbb";

fn place() -> ConfirmPlace {
    ConfirmPlace {
        browser_context_id: "C1".into(),
        profile_directory: "PegboardAgent".into(),
        target_ids: vec!["T1".into()],
    }
}

fn asking(session: &str, class: ActionClass, with_place: bool) -> ConfirmAsk {
    ConfirmAsk {
        session_id: sid(session),
        session_name: format!("name-{session}"),
        profile: "default".into(),
        class,
        details: vec![ConfirmDetail {
            label: "key".into(),
            value: "value".into(),
        }],
        offer_allow_for_session: true,
        place: with_place.then(place),
    }
}

fn broker() -> Arc<ConfirmBroker> {
    ConfirmBroker::new(CONFIRM_TIMEOUT)
}

fn answer(id: &str, answer: ConfirmAnswer) -> ConfirmRespondParams {
    ConfirmRespondParams {
        confirm_id: id.to_string(),
        answer,
    }
}

/// Asks in a task of its own and returns once the confirmation is in the table.
async fn ask_in_background(
    broker: &Arc<ConfirmBroker>,
    ask: ConfirmAsk,
) -> (String, tokio::task::JoinHandle<ConfirmDecision>) {
    let before: Vec<String> = broker.pending().into_iter().map(|r| r.confirm_id).collect();
    let b = broker.clone();
    let handle = tokio::spawn(async move { b.ask(ask).await });
    loop {
        tokio::task::yield_now().await;
        if let Some(r) = broker
            .pending()
            .into_iter()
            .find(|r| !before.contains(&r.confirm_id))
        {
            return (r.confirm_id, handle);
        }
        assert!(!handle.is_finished(), "the ask ended without waiting");
    }
}

/// Every notice the subscription has now.
fn drain(sub: &mut ConfirmSubscription) -> Vec<ConfirmNotice> {
    let mut out = Vec::new();
    while let Ok(n) = sub.try_recv() {
        out.push(n);
    }
    out
}

#[tokio::test(start_paused = true)]
async fn no_responder_denies_at_once() {
    let b = broker();
    let started = tokio::time::Instant::now();
    let d = b.ask(asking(A, ActionClass::State, false)).await;
    assert_eq!(d.outcome, ConfirmOutcome::NoResponder);
    assert_eq!(d.by, None);
    assert!(d.waited < Duration::from_millis(10), "{:?}", d.waited);
    assert!(started.elapsed() < Duration::from_millis(10));
    assert!(b.pending().is_empty());
    // A browser is no responder for a confirmation it has no place for.
    b.set_browser(Some(Arc::new(FakeBrowser::default())));
    let d = b.ask(asking(A, ActionClass::State, false)).await;
    assert_eq!(d.outcome, ConfirmOutcome::NoResponder);
}

#[tokio::test(start_paused = true)]
async fn first_answer_wins_and_a_late_one_is_not_found() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    b.respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    let e = b
        .respond(&answer(&id, ConfirmAnswer::Deny), ConfirmBy::Browser)
        .unwrap_err();
    assert_eq!(e.code, codes::CONFIRM_NOT_FOUND);
    let d = handle.await.unwrap();
    assert_eq!(d.confirm_id, id);
    assert_eq!(d.outcome, ConfirmOutcome::Approved);
    assert_eq!(d.by, Some(ConfirmBy::Api));
    // After it ended, too.
    let e = b
        .respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap_err();
    assert_eq!(e.code, codes::CONFIRM_NOT_FOUND);
}

#[tokio::test(start_paused = true)]
async fn an_answer_only_resolves_its_own_confirmation() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let (a, ha) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    let (bid, hb) = ask_in_background(&b, asking(B, ActionClass::State, false)).await;
    b.respond(&answer(&a, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    assert_eq!(ha.await.unwrap().outcome, ConfirmOutcome::Approved);
    let pending = b.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].confirm_id, bid);
    assert_eq!(pending[0].session_id, sid(B));
    assert!(!hb.is_finished());
    b.respond(&answer(&bid, ConfirmAnswer::Deny), ConfirmBy::Api)
        .unwrap();
    assert_eq!(hb.await.unwrap().outcome, ConfirmOutcome::Denied);
}

#[tokio::test(start_paused = true)]
async fn allow_for_session_grants_that_session_and_class_only() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let (a, ha) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    let (bid, hb) = ask_in_background(&b, asking(B, ActionClass::State, false)).await;
    b.respond(&answer(&a, ConfirmAnswer::AllowForSession), ConfirmBy::Api)
        .unwrap();
    let d = ha.await.unwrap();
    assert_eq!(d.outcome, ConfirmOutcome::ApprovedForSession);
    assert_eq!(d.by, Some(ConfirmBy::Api));
    assert_eq!(b.granted(&sid(A)), vec![ActionClass::State]);
    assert_eq!(b.granted(&sid(B)), Vec::<ActionClass>::new());
    // B still waits.
    assert!(!hb.is_finished());
    assert_eq!(b.pending()[0].confirm_id, bid);
    // A second grant of the same class adds nothing; forgetting the session drops it.
    let (a2, ha2) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    b.respond(&answer(&a2, ConfirmAnswer::AllowForSession), ConfirmBy::Api)
        .unwrap();
    ha2.await.unwrap();
    assert_eq!(b.granted(&sid(A)), vec![ActionClass::State]);
    b.forget_session(&sid(A));
    assert!(b.granted(&sid(A)).is_empty());
    b.respond(&answer(&bid, ConfirmAnswer::Deny), ConfirmBy::Api)
        .unwrap();
    hb.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn allow_for_session_needs_the_offer() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let ask = ConfirmAsk {
        offer_allow_for_session: false,
        ..asking(A, ActionClass::State, false)
    };
    let (id, handle) = ask_in_background(&b, ask).await;
    assert!(!b.pending()[0].offer_allow_for_session);
    let e = b
        .respond(&answer(&id, ConfirmAnswer::AllowForSession), ConfirmBy::Api)
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    assert_eq!(b.pending().len(), 1, "still waiting");
    assert!(b.granted(&sid(A)).is_empty());
    b.respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    assert_eq!(handle.await.unwrap().outcome, ConfirmOutcome::Approved);
}

/// An upload allowed for the rest of a session lets every later upload through unasked;
/// without the session's upload directory that would be any file, so the broker itself
/// refuses it, whatever the asker offered (phase 3b design, "업로드").
#[tokio::test(start_paused = true)]
async fn an_upload_grant_needs_the_sessions_upload_dir() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let dirs: Arc<StdMutex<HashMap<SessionId, Option<String>>>> = Default::default();
    {
        let dirs = dirs.clone();
        b.set_policy_lookup(Arc::new(move |id: &SessionId| {
            let dir = dirs.lock().unwrap().get(id).cloned()?;
            Some(SessionPolicy {
                upload_dir: dir,
                ..SessionPolicy::default()
            })
        }));
    }
    dirs.lock().unwrap().insert(sid(A), None);
    dirs.lock().unwrap().insert(sid(B), Some("/tmp/up".into()));

    // The asker (wrongly) offers it for a session without an upload directory: the
    // confirmation does not show the offer, and the answer is refused.
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::Upload, false)).await;
    assert!(!b.pending()[0].offer_allow_for_session);
    let e = b
        .respond(&answer(&id, ConfirmAnswer::AllowForSession), ConfirmBy::Api)
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    assert!(b.granted(&sid(A)).is_empty());
    b.respond(&answer(&id, ConfirmAnswer::Deny), ConfirmBy::Api)
        .unwrap();
    handle.await.unwrap();

    // `respond` checks the session's policy itself, not only the offer made when asking.
    let (id, handle) = ask_in_background(&b, asking(B, ActionClass::Upload, false)).await;
    assert!(b.pending()[0].offer_allow_for_session);
    dirs.lock().unwrap().insert(sid(B), None);
    let e = b
        .respond(&answer(&id, ConfirmAnswer::AllowForSession), ConfirmBy::Api)
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    assert!(b.granted(&sid(B)).is_empty());
    assert_eq!(b.pending().len(), 1, "still waiting");
    // With the directory, the grant goes through.
    dirs.lock().unwrap().insert(sid(B), Some("/tmp/up".into()));
    b.respond(&answer(&id, ConfirmAnswer::AllowForSession), ConfirmBy::Api)
        .unwrap();
    assert_eq!(
        handle.await.unwrap().outcome,
        ConfirmOutcome::ApprovedForSession
    );
    assert_eq!(b.granted(&sid(B)), vec![ActionClass::Upload]);

    // A session the lookup does not know gets no upload grant either.
    let (id, handle) = ask_in_background(&b, asking("cccccccc", ActionClass::Upload, false)).await;
    assert!(!b.pending()[0].offer_allow_for_session);
    let e = b
        .respond(&answer(&id, ConfirmAnswer::AllowForSession), ConfirmBy::Api)
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    b.cancel_all();
    handle.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_upload_grant_is_refused_without_a_policy_lookup() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::Upload, false)).await;
    assert!(!b.pending()[0].offer_allow_for_session);
    let e = b
        .respond(&answer(&id, ConfirmAnswer::AllowForSession), ConfirmBy::Api)
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_PARAMS);
    b.cancel_session(&sid(A));
    assert_eq!(handle.await.unwrap().outcome, ConfirmOutcome::Cancelled);
}

#[tokio::test(start_paused = true)]
async fn timeout_denies() {
    let b = broker();
    let browser = Arc::new(FakeBrowser::default());
    b.set_browser(Some(browser.clone()));
    let mut sub = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    tokio::time::advance(Duration::from_secs(59)).await;
    tokio::task::yield_now().await;
    assert!(!handle.is_finished(), "ended before the time limit");
    tokio::time::advance(Duration::from_secs(2)).await;
    let d = handle.await.unwrap();
    assert_eq!(d.outcome, ConfirmOutcome::TimedOut);
    assert_eq!(d.by, None);
    assert!(d.waited >= CONFIRM_TIMEOUT, "{:?}", d.waited);
    assert_eq!(*browser.shown.lock().unwrap(), vec![id.clone()]);
    assert_eq!(*browser.cancelled.lock().unwrap(), vec![id.clone()]);
    let notices = drain(&mut sub);
    assert!(
        matches!(&notices[..], [ConfirmNotice::Required(r), ConfirmNotice::Resolved(e)]
            if r.confirm_id == id && e.confirm_id == id
                && e.outcome == ConfirmOutcome::TimedOut && e.by.is_none()),
        "{notices:?}"
    );
    assert!(b.pending().is_empty());
}

#[tokio::test(start_paused = true)]
async fn cancel_session_ends_its_wait_and_no_other() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let (_, ha) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    let (bid, hb) = ask_in_background(&b, asking(B, ActionClass::Upload, false)).await;
    b.cancel_session(&sid(A));
    assert_eq!(ha.await.unwrap().outcome, ConfirmOutcome::Cancelled);
    assert_eq!(b.pending().len(), 1);
    assert_eq!(b.pending()[0].confirm_id, bid);
    assert!(!hb.is_finished());
    // While it closes, a question of the session ends at once: nothing of a closing
    // session waits, or is approved.
    let d = b.ask(asking(A, ActionClass::State, false)).await;
    assert_eq!(d.outcome, ConfirmOutcome::Cancelled);
    assert_eq!(d.waited, Duration::ZERO);
    assert_eq!(b.pending().len(), 1);
    // Its close failed and it stays open: it can be asked again.
    b.reopen_session(&sid(A));
    let (a2, ha2) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    b.respond(&answer(&a2, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    assert_eq!(ha2.await.unwrap().outcome, ConfirmOutcome::Approved);
    b.respond(&answer(&bid, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    hb.await.unwrap();
    // A session that closed for good: the mark goes with it (ids are not reused, but the
    // table does not grow).
    b.cancel_session(&sid(B));
    b.forget_session(&sid(B));
    let (bid, hb) = ask_in_background(&b, asking(B, ActionClass::State, false)).await;
    b.respond(&answer(&bid, ConfirmAnswer::Deny), ConfirmBy::Api)
        .unwrap();
    assert_eq!(hb.await.unwrap().outcome, ConfirmOutcome::Denied);
}

#[tokio::test(start_paused = true)]
async fn cancel_all_ends_every_wait() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let (_, ha) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    let (_, hb) = ask_in_background(&b, asking(B, ActionClass::Upload, false)).await;
    b.cancel_all();
    assert_eq!(ha.await.unwrap().outcome, ConfirmOutcome::Cancelled);
    assert_eq!(hb.await.unwrap().outcome, ConfirmOutcome::Cancelled);
    assert!(b.pending().is_empty());
    // The daemon is stopping: a later question is cancelled at once.
    let d = b.ask(asking(A, ActionClass::State, false)).await;
    assert_eq!(d.outcome, ConfirmOutcome::Cancelled);
}

#[tokio::test(start_paused = true)]
async fn a_browser_that_cannot_show_drops_out() {
    let b = broker();
    let browser = Arc::new(FakeBrowser {
        fail: true,
        ..FakeBrowser::default()
    });
    b.set_browser(Some(browser.clone()));
    // Nobody else: no responder, at once.
    let d = b.ask(asking(A, ActionClass::State, true)).await;
    assert_eq!(d.outcome, ConfirmOutcome::NoResponder);
    assert_eq!(browser.shown.lock().unwrap().len(), 1);
    // It may have shown one all the same: it is told to close it, once.
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(browser.cancelled.lock().unwrap().len(), 1);
    // With a subscriber, the confirmation waits for it.
    let _sub = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert!(!handle.is_finished());
    assert_eq!(b.pending()[0].confirm_id, id);
    // The browser dropped out of it: an answer from it is not taken.
    let e = b
        .respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Browser)
        .unwrap_err();
    assert_eq!(e.code, codes::CONFIRM_NOT_FOUND);
    b.respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    assert_eq!(handle.await.unwrap().outcome, ConfirmOutcome::Approved);
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        browser.cancelled.lock().unwrap().len(),
        2,
        "once per failed show, not again when it ends"
    );
}

#[tokio::test(start_paused = true)]
async fn the_browser_answers_only_what_it_was_asked() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    b.set_browser(Some(Arc::new(FakeBrowser::default())));
    // No place: the browser was never asked.
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    let e = b
        .respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Browser)
        .unwrap_err();
    assert_eq!(e.code, codes::CONFIRM_NOT_FOUND);
    assert_eq!(b.pending().len(), 1, "still waiting");
    b.respond(&answer(&id, ConfirmAnswer::Deny), ConfirmBy::Api)
        .unwrap();
    assert_eq!(handle.await.unwrap().outcome, ConfirmOutcome::Denied);
}

#[tokio::test(start_paused = true)]
async fn replacing_the_browser_closes_the_old_windows() {
    let b = broker();
    let _sub = b.subscribe().unwrap();
    let old = Arc::new(FakeBrowser::default());
    let new = Arc::new(FakeBrowser::default());
    b.set_browser(Some(old.clone()));
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(*old.shown.lock().unwrap(), vec![id.clone()]);
    b.set_browser(Some(new.clone()));
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(*old.cancelled.lock().unwrap(), vec![id.clone()]);
    // The confirmation waits on for the subscriber; no browser answers it now.
    assert!(!handle.is_finished());
    let e = b
        .respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Browser)
        .unwrap_err();
    assert_eq!(e.code, codes::CONFIRM_NOT_FOUND);
    b.respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    handle.await.unwrap();
    assert_eq!(old.cancelled.lock().unwrap().len(), 1, "closed once");
    assert!(new.shown.lock().unwrap().is_empty());
    assert!(new.cancelled.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn subscribers_are_told_before_the_window_closes() {
    let b = broker();
    let browser = Arc::new(FakeBrowser {
        slow_cancel: Some(Duration::from_secs(4)),
        ..FakeBrowser::default()
    });
    b.set_browser(Some(browser.clone()));
    let mut sub = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    b.respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    // Told at once, while the window is still closing.
    let notices = drain(&mut sub);
    assert!(
        matches!(notices.last(), Some(ConfirmNotice::Resolved(r)) if r.confirm_id == id),
        "{notices:?}"
    );
    assert!(!handle.is_finished());
    handle.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_abandoned_question_ends_and_is_announced() {
    let b = broker();
    let browser = Arc::new(FakeBrowser::default());
    b.set_browser(Some(browser.clone()));
    let mut sub = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    handle.abort();
    assert!(handle.await.unwrap_err().is_cancelled());
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert!(b.pending().is_empty());
    let notices = drain(&mut sub);
    assert!(
        matches!(notices.last(), Some(ConfirmNotice::Resolved(r))
            if r.confirm_id == id && r.outcome == ConfirmOutcome::Cancelled && r.by.is_none()),
        "{notices:?}"
    );
    assert_eq!(*browser.cancelled.lock().unwrap(), vec![id.clone()]);
    let e = b
        .respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap_err();
    assert_eq!(e.code, codes::CONFIRM_NOT_FOUND);
}

#[tokio::test(start_paused = true)]
async fn subscribers_are_capped() {
    let b = broker();
    let subs: Vec<ConfirmSubscription> = (0..MAX_SUBSCRIBERS)
        .map(|_| b.subscribe().unwrap())
        .collect();
    let e = b.subscribe().err().expect("over the cap");
    assert_eq!(e.code, codes::LIMIT_EXCEEDED);
    drop(subs);
    assert!(b.subscribe().is_ok());
}

#[tokio::test(start_paused = true)]
async fn losing_every_responder_ends_the_wait() {
    let b = broker();
    b.set_browser(Some(Arc::new(FakeBrowser::default())));
    let (_, handle) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    b.set_browser(None);
    let d = handle.await.unwrap();
    assert_eq!(d.outcome, ConfirmOutcome::NoResponder);
    assert!(d.waited < CONFIRM_TIMEOUT);
    // The last subscriber going away ends a wait nobody else can answer.
    let sub = b.subscribe().unwrap();
    let (_, handle) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    drop(sub);
    assert_eq!(handle.await.unwrap().outcome, ConfirmOutcome::NoResponder);
    // But not while another subscriber is there.
    let (s1, s2) = (b.subscribe().unwrap(), b.subscribe().unwrap());
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    drop(s1);
    tokio::task::yield_now().await;
    assert!(!handle.is_finished());
    b.respond(&answer(&id, ConfirmAnswer::Deny), ConfirmBy::Api)
        .unwrap();
    assert_eq!(handle.await.unwrap().outcome, ConfirmOutcome::Denied);
    drop(s2);
}

#[tokio::test(start_paused = true)]
async fn resolution_cancels_the_browser_window() {
    let b = broker();
    let browser = Arc::new(FakeBrowser::default());
    b.set_browser(Some(browser.clone()));
    let mut sub = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    b.respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    let d = handle.await.unwrap();
    assert_eq!(
        (d.outcome, d.by),
        (ConfirmOutcome::Approved, Some(ConfirmBy::Api))
    );
    assert_eq!(*browser.cancelled.lock().unwrap(), vec![id.clone()]);
    // And when the browser itself answered.
    let (id2, handle) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    b.respond(&answer(&id2, ConfirmAnswer::Deny), ConfirmBy::Browser)
        .unwrap();
    let d = handle.await.unwrap();
    assert_eq!(
        (d.outcome, d.by),
        (ConfirmOutcome::Denied, Some(ConfirmBy::Browser))
    );
    assert_eq!(
        *browser.cancelled.lock().unwrap(),
        vec![id.clone(), id2.clone()]
    );
    let resolved: Vec<ConfirmResolved> = drain(&mut sub)
        .into_iter()
        .filter_map(|n| match n {
            ConfirmNotice::Resolved(r) => Some(r),
            ConfirmNotice::Required(_) => None,
        })
        .collect();
    assert_eq!(
        resolved,
        vec![
            ConfirmResolved {
                confirm_id: id,
                outcome: ConfirmOutcome::Approved,
                by: Some(ConfirmBy::Api)
            },
            ConfirmResolved {
                confirm_id: id2,
                outcome: ConfirmOutcome::Denied,
                by: Some(ConfirmBy::Browser)
            },
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn the_required_notice_carries_what_is_shown() {
    let b = broker();
    let mut sub = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    let notices = drain(&mut sub);
    let [ConfirmNotice::Required(r)] = &notices[..] else {
        panic!("{notices:?}")
    };
    assert_eq!(r.confirm_id, id);
    assert_eq!(r.session_id, sid(A));
    assert_eq!(r.session_name, "name-aaaaaaaa");
    assert_eq!(r.class, ActionClass::State);
    assert_eq!(r.details.len(), 1);
    assert!(r.offer_allow_for_session);
    let expires = time::OffsetDateTime::parse(
        &r.expires_at,
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    let ahead = expires - time::OffsetDateTime::now_utc();
    assert!(
        ahead > time::Duration::seconds(55) && ahead <= time::Duration::seconds(61),
        "{ahead}"
    );
    assert_eq!(b.pending(), vec![r.clone()]);
    b.cancel_all();
    handle.await.unwrap();
}

#[test]
fn confirm_ids_are_32_lowercase_hex() {
    let a = new_confirm_id();
    assert_eq!(a.len(), 32);
    assert!(
        a.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
        "{a}"
    );
    assert_ne!(a, new_confirm_id());
}

#[test]
fn the_timeout_hook_needs_test_hooks() {
    assert_eq!(CONFIRM_TIMEOUT, Duration::from_secs(60));
    assert_eq!(timeout_with(false, Some("2000")), CONFIRM_TIMEOUT);
    assert_eq!(
        timeout_with(true, Some("2000")),
        Duration::from_millis(2000)
    );
    assert_eq!(timeout_with(true, None), CONFIRM_TIMEOUT);
    // It only shortens the wait (a client waits CONFIRM_TIMEOUT).
    assert_eq!(timeout_with(true, Some("120000")), CONFIRM_TIMEOUT);
    for bad in ["", "0", "-1", "soon"] {
        assert_eq!(timeout_with(true, Some(bad)), CONFIRM_TIMEOUT, "{bad}");
    }
}

#[tokio::test(start_paused = true)]
async fn until_closing_ends_when_that_session_closes_or_the_daemon_stops() {
    let b = broker();
    let wait_a = {
        let b = b.clone();
        tokio::spawn(async move { b.until_closing(&sid(A)).await })
    };
    let wait_b = {
        let b = b.clone();
        tokio::spawn(async move { b.until_closing(&sid(B)).await })
    };
    tokio::task::yield_now().await;
    assert!(!wait_a.is_finished() && !wait_b.is_finished());
    // Another session's close wakes nothing of A.
    b.cancel_session(&sid(B));
    wait_b.await.unwrap();
    tokio::task::yield_now().await;
    assert!(!wait_a.is_finished());
    // Already closing: ends at once.
    tokio::time::timeout(Duration::from_millis(1), b.until_closing(&sid(B)))
        .await
        .expect("a closing session ends the wait at once");
    b.cancel_all();
    tokio::time::timeout(Duration::from_millis(1), wait_a)
        .await
        .expect("the daemon stopping ends every wait")
        .unwrap();
}

const D1: &str = "d_aaaaaaaaaaaaaaaa";
const D2: &str = "d_bbbbbbbbbbbbbbbb";

/// A broker where session A was made through the relay by D1, B by D2; any other is local.
fn broker_with_origins() -> Arc<ConfirmBroker> {
    let b = broker();
    b.set_origin_lookup(Arc::new(|s: &SessionId| {
        if *s == sid(A) {
            Some(D1.to_string())
        } else if *s == sid(B) {
            Some(D2.to_string())
        } else {
            None
        }
    }));
    b
}

fn scoped(b: &ConfirmBroker, d: &str) -> ConfirmSubscription {
    b.subscribe_to(ConfirmScope::Origin(d.to_string())).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_scoped_subscriber_answers_only_its_origins_sessions() {
    let b = broker_with_origins();
    let mut d1 = scoped(&b, D1);
    // D2's session and a local one: nobody can answer, at once (not after the time limit).
    for s in [B, "cccccccc"] {
        let started = tokio::time::Instant::now();
        let d = b.ask(asking(s, ActionClass::State, false)).await;
        assert_eq!(d.outcome, ConfirmOutcome::NoResponder, "{s}");
        assert!(started.elapsed() < Duration::from_millis(10));
        // What an upload looks at before it copies anything.
        assert!(!b.has_responder(&sid(s), false), "{s}");
    }
    assert!(b.has_responder(&sid(A), false));
    // D1 is told of its session's question only, and of how it ended.
    let (id, handle) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    let got = drain(&mut d1);
    assert!(
        matches!(&got[..], [ConfirmNotice::Required(r)] if r.confirm_id == id),
        "{got:?}"
    );
    b.respond(&answer(&id, ConfirmAnswer::Approve), ConfirmBy::Api)
        .unwrap();
    assert_eq!(handle.await.unwrap().outcome, ConfirmOutcome::Approved);
    let got = drain(&mut d1);
    assert!(
        matches!(&got[..], [ConfirmNotice::Resolved(r)] if r.confirm_id == id),
        "{got:?}"
    );
    // A subscriber for every session still answers them all, and hears all.
    let mut all = b.subscribe().unwrap();
    let (id, handle) = ask_in_background(&b, asking(B, ActionClass::State, false)).await;
    assert!(drain(&mut d1).is_empty(), "D1 heard of D2's question");
    assert_eq!(drain(&mut all).len(), 1);
    drop(all);
    // The last one who could answer B left: it ends, D1's subscription notwithstanding.
    let d = handle.await.unwrap();
    assert_eq!((d.confirm_id, d.outcome), (id, ConfirmOutcome::NoResponder));
}

#[tokio::test(start_paused = true)]
async fn a_scoped_subscriber_leaving_ends_only_its_origins_questions() {
    let b = broker_with_origins();
    let d1 = scoped(&b, D1);
    let d2 = scoped(&b, D2);
    let (_, ha) = ask_in_background(&b, asking(A, ActionClass::State, false)).await;
    let (_, hb) = ask_in_background(&b, asking(B, ActionClass::State, false)).await;
    drop(d1);
    assert_eq!(ha.await.unwrap().outcome, ConfirmOutcome::NoResponder);
    assert!(!hb.is_finished());
    // The browser dropping out of a question of D2's session leaves D2 answering it.
    drop(d2);
    assert_eq!(hb.await.unwrap().outcome, ConfirmOutcome::NoResponder);
}

#[tokio::test(start_paused = true)]
async fn the_browser_dropping_out_keeps_a_question_its_origin_answers() {
    let b = broker_with_origins();
    b.set_browser(Some(Arc::new(FakeBrowser {
        fail: true,
        ..FakeBrowser::default()
    })));
    let _d1 = scoped(&b, D1);
    // D1's session: the browser fails to show it, D1 still answers.
    let (id, ha) = ask_in_background(&b, asking(A, ActionClass::State, true)).await;
    // D2's session: once the browser fails, nobody is left.
    let hb = {
        let b = b.clone();
        tokio::spawn(async move { b.ask(asking(B, ActionClass::State, true)).await })
    };
    assert_eq!(hb.await.unwrap().outcome, ConfirmOutcome::NoResponder);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!ha.is_finished());
    b.respond(&answer(&id, ConfirmAnswer::Deny), ConfirmBy::Api)
        .unwrap();
    assert_eq!(ha.await.unwrap().outcome, ConfirmOutcome::Denied);
}

#[tokio::test(start_paused = true)]
async fn scoped_subscribers_never_take_the_places_of_others() {
    let b = broker_with_origins();
    let mut held = Vec::new();
    for _ in 0..MAX_PER_ORIGIN {
        held.push(scoped(&b, D1));
    }
    let e = b
        .subscribe_to(ConfirmScope::Origin(D1.into()))
        .err()
        .expect("over one origin's cap");
    assert_eq!(e.code, codes::LIMIT_EXCEEDED);
    // Another origin and the machine's own subscribers still get theirs.
    held.push(scoped(&b, D2));
    let all: Vec<ConfirmSubscription> = (0..MAX_SUBSCRIBERS)
        .map(|_| b.subscribe().unwrap())
        .collect();
    // Scoped ones in all are capped too.
    let mut n = 0;
    while let Ok(s) = b.subscribe_to(ConfirmScope::Origin(format!("d_{n:0>16}"))) {
        held.push(s);
        n += 1;
        assert!(n <= MAX_SCOPED_SUBSCRIBERS);
    }
    assert_eq!(held.len(), MAX_SCOPED_SUBSCRIBERS);
    drop(all);
    drop(held);
    assert!(b.subscribe_to(ConfirmScope::Origin(D1.into())).is_ok());
}

#[test]
fn only_a_relay_origin_names_a_device() {
    use pegboard_protocol::{OriginVia, SessionOrigin};
    let o = |via, device: &str| SessionOrigin {
        via,
        device: device.into(),
        device_name: "x".into(),
    };
    assert_eq!(
        relay_device(Some(o(OriginVia::Relay, D1))).as_deref(),
        Some(D1)
    );
    assert_eq!(relay_device(Some(o(OriginVia::Ssh, "ssh"))), None);
    assert_eq!(relay_device(None), None);
}
