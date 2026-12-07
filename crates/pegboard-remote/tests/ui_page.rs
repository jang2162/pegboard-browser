//! The account role as the Pegboard page's backend (phase 5 task 8): the page's methods on a
//! loopback server, a real relay and its fake daemon; the browser's dialog is a fake.

mod common;

use async_trait::async_trait;
use common::Rig;
use pegboard_core::confirm::ConfirmAsk;
use pegboard_core::ui::remote::{PersonAsker, Question, RemotePage};
use pegboard_core::ui::{UiAnswer, UiError};
use pegboard_protocol::{ActionClass, ConfirmAnswer, ConfirmBy, ConfirmOutcome, SessionId};
use pegboard_remote::account;
use pegboard_remote::agent::{AccountAgent, AgentOpts};
use pegboard_remote::keystore::FileStore;
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::log::Level;
use pegboard_tunnel::Kind;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// Shows nothing; answers each account question with `answer` (none: no answer).
#[derive(Default)]
struct Dialog {
    shown: Mutex<Vec<Question>>,
    answer: Mutex<Option<ConfirmAnswer>>,
    page: Mutex<Option<Weak<RemotePage>>>,
}

#[async_trait]
impl PersonAsker for Dialog {
    async fn show(&self, q: &Question) -> Result<(), UiError> {
        self.shown.lock().unwrap().push(q.clone());
        if let (Question::Account { confirm_id, .. }, Some(a)) = (q, *self.answer.lock().unwrap()) {
            let page = self.page.lock().unwrap().clone().unwrap();
            let id = confirm_id.clone();
            tokio::spawn(async move {
                if let Some(p) = page.upgrade() {
                    p.on_person_answer(&id, a);
                }
            });
        }
        Ok(())
    }
    async fn cancel(&self, _confirm_id: &str) {}
}

fn page_of(m: &common::Member) -> (Arc<RemotePage>, Arc<Dialog>) {
    let agent = AccountAgent::start_with(
        m.home(),
        Box::new(FileStore::new(m.dir.path().join("keys"))),
        AgentOpts {
            period: Duration::from_millis(100),
            backoff_min: Duration::from_millis(100),
            backoff_max: Duration::from_millis(400),
        },
    )
    .expect("in an account");
    let dialog = Arc::new(Dialog::default());
    // The fake dialog answers at once: no wait before an answer counts.
    let page = Arc::new(RemotePage::with_timings(
        Some(dialog.clone() as Arc<dyn PersonAsker>),
        |_| {},
        Duration::from_secs(2),
        Duration::ZERO,
    ));
    *dialog.page.lock().unwrap() = Some(Arc::downgrade(&page));
    page.set_backend(Arc::new(agent));
    (page, dialog)
}

fn json_of(r: Result<UiAnswer, UiError>) -> Value {
    match r {
        Ok(UiAnswer::Json(v)) => v,
        other => panic!("{other:?}"),
    }
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{what} did not happen");
}

#[tokio::test]
async fn the_page_grants_on_the_real_log_only_after_the_dialog() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    let phone = b.state(Kind::Device).unwrap().me.to_string();
    let relay = rig.relay_id.to_string();
    let (page, dialog) = page_of(&rig.a);
    let v = json_of(page.call("account.members", json!({})).await);
    assert_eq!(v["manages"], json!([relay]));
    let names: Vec<&str> = v["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"office-mac") && names.contains(&"phone"),
        "{v}"
    );
    let v = json_of(page.call("remote.browsers", json!({})).await);
    assert_eq!(v["browsers"][0]["browser"], relay.as_str());
    assert_eq!(v["browsers"][0]["online"], true);
    let grant = json!({ "relay": relay, "device": phone, "levels": ["screen.view"] });
    let levels = || async {
        rig.verified_entries(&rig.a)
            .await
            .0
            .levels(&rig.relay_id, &b.state(Kind::Device).unwrap().me)
    };
    // No: nothing in the log.
    *dialog.answer.lock().unwrap() = Some(ConfirmAnswer::Deny);
    let e = page.call("account.grant", grant.clone()).await.unwrap_err();
    assert_eq!(e.code, "denied");
    assert!(!levels().await.contains(&Level::ScreenView));
    // Yes: signed and logged.
    *dialog.answer.lock().unwrap() = Some(ConfirmAnswer::Approve);
    json_of(page.call("account.grant", grant).await);
    assert!(levels().await.contains(&Level::ScreenView));
    let asked = dialog.shown.lock().unwrap()[1].request_params();
    assert_eq!(asked["kind"], "account");
    assert_eq!(
        asked["summary"],
        "「phone」에게 「office-mac」의 화면 보기 권한을 준다"
    );
    // phone holds no manage: its page refuses, and nothing is asked.
    let (phone_page, phone_dialog) = page_of(&b);
    let mine = rig.a.state(Kind::Device).unwrap().me.to_string();
    let e = phone_page
        .call(
            "account.grant",
            json!({ "relay": relay, "device": mine, "levels": ["screen.input"] }),
        )
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_allowed");
    assert!(phone_dialog.shown.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_remote_confirmation_is_answered_from_the_page_dialog() {
    let rig = Rig::new().await;
    let b = rig.device("phone", true).await;
    account::grant(
        &rig.a.home(),
        &rig.a.store,
        "office-mac",
        "phone",
        vec![Level::Confirm],
        true,
    )
    .await
    .unwrap();
    // A remote session of phone's.
    let mut st = b.state(Kind::Device).unwrap();
    let api = account::api_for(&b.home(), &b.store, &st).unwrap();
    let (mut c, _) = pegboard_remote::client::open_after_sync(
        &b.home(),
        &api,
        &mut st,
        &rig.relay_id,
        Channel::Core,
    )
    .await
    .unwrap();
    let info = c
        .call(
            "session.create",
            json!({ "name": "x<b>", "url": null, "profile": null }),
        )
        .await
        .unwrap();
    c.close().await;
    let sid = info["id"].as_str().unwrap().to_owned();
    let (page, dialog) = page_of(&b);
    let mut connected = false;
    for _ in 0..100 {
        let v = json_of(page.call("remote.browsers", json!({})).await);
        if v["browsers"][0]["confirm"] == "connected" {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(connected, "the confirm stream");
    let broker = rig.fake.confirm.clone();
    let asked = tokio::spawn(async move {
        broker
            .ask(ConfirmAsk {
                session_id: SessionId(sid),
                session_name: "x<b>".into(),
                profile: "default".into(),
                class: ActionClass::Upload,
                details: Vec::new(),
                offer_allow_for_session: false,
                place: None,
            })
            .await
    });
    until("the dialog", || !dialog.shown.lock().unwrap().is_empty()).await;
    let q = dialog.shown.lock().unwrap()[0].request_params();
    assert_eq!(q["remote"]["relayName"], "office-mac");
    assert_eq!(q["sessionName"], "x<b>");
    assert_eq!(q["profileDirectory"], "PegboardAgent");
    assert_eq!(page.pending_cards().len(), 1);
    assert!(page.on_person_answer(q["confirmId"].as_str().unwrap(), ConfirmAnswer::Deny));
    let d = tokio::time::timeout(Duration::from_secs(10), asked)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(d.outcome, ConfirmOutcome::Denied);
    assert_eq!(
        d.by,
        Some(ConfirmBy::Remote(
            b.state(Kind::Device).unwrap().me.to_string()
        ))
    );
    until("the card gone", || page.pending_cards().is_empty()).await;
}
