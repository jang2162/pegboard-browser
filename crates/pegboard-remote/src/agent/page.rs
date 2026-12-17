//! The account role as the Pegboard page's backend (phase 5 task 8): what
//! `pegboard_core::ui::remote::RemotePage` asks of the account, done with this device's key,
//! its verified log and its streams. The page's own rules (the person's dialog before
//! anything is signed, `manage` read again, frames in memory only) are the core's; here the
//! log's verifier checks each change once more.

use super::{AccountAgent, AgentStream, LinkPending, RemoteConfirm};
use crate::account::{self, api_for, sync_log};
use crate::{settings, state, RemoteError};
use async_trait::async_trait;
use pegboard_core::sync::SyncedSettings;
use pegboard_core::ui::remote::{
    AccountChange, AccountView, ConfirmLinkView, GrantView, MemberKind, MemberView, PresenceView,
    RelayPending, RemoteBackend, RemoteChannel, RemoteConfirmEvent,
};
use pegboard_protocol::{codes, ConfirmAnswer, RpcError};
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::log::Level;
use pegboard_tunnel::{Kind, MemberId};
use serde_json::Value;
use std::collections::HashMap;
use tokio::sync::{broadcast, mpsc};

/// The `recording` streams kept open between calls (a replay asks for many frames), one per
/// relay.
#[derive(Default)]
pub(super) struct RecordingStreams(tokio::sync::Mutex<HashMap<MemberId, AgentStream>>);

fn rpc(code: &str, message: impl Into<String>) -> RpcError {
    RpcError {
        code: code.into(),
        message: message.into(),
        data: None,
    }
}

/// A remote failure in the core's codes; the settings' 409 is `conflict`.
fn rpc_of(e: RemoteError) -> RpcError {
    match &e {
        RemoteError::Server { status: 409, .. } => rpc("conflict", e.to_string()),
        _ => e.into(),
    }
}

fn relay_id(s: &str) -> Result<MemberId, RpcError> {
    MemberId::parse(s)
        .filter(|m| m.kind() == Kind::Relay)
        .ok_or_else(|| rpc(codes::RELAY_UNKNOWN, "no such relay"))
}

fn levels_of(names: &[String]) -> Result<Vec<Level>, RpcError> {
    names
        .iter()
        .map(|l| Level::parse(l).map_err(|_| rpc(codes::INVALID_PARAMS, "unknown level")))
        .collect()
}

impl AccountAgent {
    async fn call_recording(
        &self,
        relay: &MemberId,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let mut kept = self.recording.0.lock().await;
        if let Some(s) = kept.get_mut(relay) {
            match s.call(method, params.clone()).await {
                Err(e) if e.code == codes::RELAY_DISCONNECTED => {
                    kept.remove(relay);
                }
                r => return r,
            }
        }
        let mut s = self.open(relay, Channel::Recording).await?;
        let r = s.call(method, params).await;
        if !matches!(&r, Err(e) if e.code == codes::RELAY_DISCONNECTED) {
            kept.insert(relay.clone(), s);
        }
        r
    }
}

/// The agent's confirmation events as the page takes them. When some were lost (a slow
/// reader), the page is told what waits now, all of it (`pending`).
fn page_events(
    mut from: broadcast::Receiver<RemoteConfirm>,
    pending: impl Fn() -> Vec<LinkPending> + Send + 'static,
) -> mpsc::UnboundedReceiver<RemoteConfirmEvent> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let e = match from.recv().await {
                Ok(e) => e,
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let relays = pending()
                        .into_iter()
                        .map(|l| RelayPending {
                            relay: l.relay.as_str().to_owned(),
                            relay_name: l.relay_name,
                            pending: l.pending,
                        })
                        .collect();
                    if tx.send(RemoteConfirmEvent::Resync { relays }).is_err() {
                        return;
                    }
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => return,
            };
            let e = match e {
                RemoteConfirm::Pending {
                    relay,
                    relay_name,
                    confirm,
                } => RemoteConfirmEvent::Pending {
                    relay: relay.as_str().to_owned(),
                    relay_name,
                    confirm,
                },
                RemoteConfirm::Gone {
                    relay, confirm_id, ..
                } => RemoteConfirmEvent::Gone {
                    relay: relay.as_str().to_owned(),
                    confirm_id,
                },
                RemoteConfirm::Renamed { relay, relay_name } => RemoteConfirmEvent::Renamed {
                    relay: relay.as_str().to_owned(),
                    relay_name,
                },
            };
            if tx.send(e).is_err() {
                return;
            }
        }
    });
    rx
}

#[async_trait]
impl RemoteBackend for AccountAgent {
    async fn account(&self) -> Result<AccountView, RpcError> {
        let home = &self.inner.home;
        let mut st = state::load(home, Kind::Device)
            .map_err(rpc_of)?
            .ok_or_else(|| rpc_of(RemoteError::NotLoggedIn))?;
        let api = api_for(home, &*self.inner.store, &st).map_err(rpc_of)?;
        let (verified, _) = sync_log(home, &api, &mut st).await.map_err(rpc_of)?;
        let presence = api.presence().await.ok().map(|p| {
            p.into_iter()
                .map(|p| PresenceView {
                    relay: p.relay.as_str().to_owned(),
                    online: p.online,
                    last_seen: p.last_seen,
                    version: p.version,
                })
                .collect()
        });
        let members: Vec<MemberView> = verified
            .members()
            .map(|m| MemberView {
                id: m.id.as_str().to_owned(),
                kind: match m.kind {
                    Kind::Device => MemberKind::Device,
                    Kind::Relay => MemberKind::Relay,
                },
                name: m.name.clone(),
                os: m.os.clone(),
                alive: m.alive,
                added_by: m.added_by.as_ref().map(|a| a.as_str().to_owned()),
                added_seq: m.added_seq,
            })
            .collect();
        let mut grants = Vec::new();
        for r in verified
            .members()
            .filter(|m| m.alive && m.kind == Kind::Relay)
        {
            for d in verified
                .members()
                .filter(|m| m.alive && m.kind == Kind::Device)
            {
                let levels = verified.levels(&r.id, &d.id);
                if !levels.is_empty() {
                    grants.push(GrantView {
                        relay: r.id.as_str().to_owned(),
                        device: d.id.as_str().to_owned(),
                        levels: levels.iter().map(|l| l.as_str().to_owned()).collect(),
                    });
                }
            }
        }
        Ok(AccountView {
            me: st.me.as_str().to_owned(),
            members,
            grants,
            presence,
        })
    }

    fn confirm_links(&self) -> Vec<ConfirmLinkView> {
        AccountAgent::confirm_links(self)
            .into_iter()
            .map(|l| ConfirmLinkView {
                relay: l.relay.as_str().to_owned(),
                connected: l.connected,
                failures: l.failures,
            })
            .collect()
    }

    async fn call(
        &self,
        relay: &str,
        channel: RemoteChannel,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let relay = relay_id(relay)?;
        let ch = match channel {
            RemoteChannel::Core => Channel::Core,
            RemoteChannel::Recording => {
                return self.call_recording(&relay, method, params).await;
            }
            RemoteChannel::Admin => Channel::Admin,
        };
        let mut s = self.open(&relay, ch).await?;
        let r = s.call(method, params).await;
        s.close().await;
        r
    }

    async fn change(&self, change: &AccountChange) -> Result<(), RpcError> {
        let (home, store) = (&self.inner.home, &*self.inner.store);
        match change {
            AccountChange::Grant {
                relay,
                device,
                levels,
            }
            | AccountChange::Ungrant {
                relay,
                device,
                levels,
            } => {
                let give = matches!(change, AccountChange::Grant { .. });
                account::grant(home, store, relay, device, levels_of(levels)?, give)
                    .await
                    .map(|_| ())
                    .map_err(rpc_of)
            }
            AccountChange::Rename { member, name } => {
                let id = MemberId::parse(member)
                    .ok_or_else(|| rpc(codes::INVALID_PARAMS, "not a member id"))?;
                account::rename(home, store, member, id.kind(), name)
                    .await
                    .map(|_| ())
                    .map_err(rpc_of)
            }
            AccountChange::Remove { member } => {
                let id = MemberId::parse(member)
                    .ok_or_else(|| rpc(codes::INVALID_PARAMS, "not a member id"))?;
                account::remove(
                    home,
                    store,
                    member,
                    id.kind(),
                    "removed on the Pegboard page",
                )
                .await
                .map(|_| ())
                .map_err(rpc_of)
            }
        }
    }

    async fn sync_get(&self) -> Result<Option<SyncedSettings>, RpcError> {
        let home = &self.inner.home;
        let mut st = state::require(home, Kind::Device).map_err(rpc_of)?;
        let api = api_for(home, &*self.inner.store, &st).map_err(rpc_of)?;
        settings::current(home, &api, &mut st).await.map_err(rpc_of)
    }

    async fn sync_set(
        &self,
        new: SyncedSettings,
        based_on: Option<u64>,
    ) -> Result<SyncedSettings, RpcError> {
        let home = &self.inner.home;
        let mut st = state::require(home, Kind::Device).map_err(rpc_of)?;
        let api = api_for(home, &*self.inner.store, &st).map_err(rpc_of)?;
        settings::publish(home, &api, &mut st, new, based_on)
            .await
            .map_err(rpc_of)
    }

    fn confirm_events(&self) -> mpsc::UnboundedReceiver<RemoteConfirmEvent> {
        let inner = self.inner.clone();
        page_events(AccountAgent::confirm_events(self), move || inner.pending())
    }

    async fn respond_confirm(
        &self,
        relay: &str,
        confirm_id: &str,
        answer: ConfirmAnswer,
    ) -> Result<(), RpcError> {
        AccountAgent::respond_confirm(self, &relay_id(relay)?, confirm_id, answer).await
    }

    async fn open_screen(
        &self,
        relay: &str,
        session_id: &str,
        target_id: Option<&str>,
    ) -> Result<pegboard_core::ui::live::ScreenLink, RpcError> {
        AccountAgent::open_screen(self, &relay_id(relay)?, session_id, target_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Events lost to a slow reader: the page is told what waits now instead.
    #[tokio::test]
    async fn lost_events_become_a_resync() {
        let (tx, from) = broadcast::channel(2);
        let relay = MemberId::parse("r_cccccccccccccccc").unwrap();
        for n in 0..5 {
            tx.send(RemoteConfirm::Gone {
                relay: relay.clone(),
                confirm_id: format!("{n}"),
                outcome: None,
            })
            .unwrap();
        }
        let r = relay.clone();
        let mut rx = page_events(from, move || {
            vec![LinkPending {
                relay: r.clone(),
                relay_name: "office-mac".into(),
                pending: Vec::new(),
            }]
        });
        let first = rx.recv().await.unwrap();
        assert_eq!(
            first,
            RemoteConfirmEvent::Resync {
                relays: vec![RelayPending {
                    relay: relay.as_str().into(),
                    relay_name: "office-mac".into(),
                    pending: Vec::new(),
                }]
            }
        );
        // Then the ones still kept, as they were.
        assert!(matches!(
            rx.recv().await.unwrap(),
            RemoteConfirmEvent::Gone { confirm_id, .. } if confirm_id == "3"
        ));
        tx.send(RemoteConfirm::Renamed {
            relay: relay.clone(),
            relay_name: "x".into(),
        })
        .unwrap();
        assert!(matches!(
            rx.recv().await.unwrap(),
            RemoteConfirmEvent::Gone { confirm_id, .. } if confirm_id == "4"
        ));
        assert_eq!(
            rx.recv().await.unwrap(),
            RemoteConfirmEvent::Renamed {
                relay: relay.as_str().into(),
                relay_name: "x".into()
            }
        );
    }
}
