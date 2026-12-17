//! The account role of the daemon (phase 5 design S2, task 5): while the daemon runs, this
//! device keeps the account's synced settings read (`synced.json`), gives the account key
//! to members that joined without it and changes the key after a removal that did not. It is started only when the home has a
//! `remote.json`; the CLI keeps doing the same itself on remote commands.
//!
//! It also keeps one `confirm` stream to each relay where this device holds `confirm`
//! (design S13, 6.2; `streams.rs`), and opens the other channels' streams when asked
//! (`open`). It is the Pegboard page's backend (`page.rs`, `pegboard_core::ui::remote`). Nothing here is reached from the core API socket or MCP (S8): the built-in page's
//! channel (phase 5 task 8) is its only caller.

mod page;
mod screen;
mod streams;

pub use streams::{
    AgentStream, ConfirmLink, LinkPending, RemoteConfirm, MAX_AGENT_STREAMS, MAX_LINK_PENDING,
};

use crate::account::{api_for, sync_log};
use crate::keystore::KeyStore;
use crate::settings;
use crate::state;
use pegboard_protocol::{ConfirmAnswer, RpcError};
use pegboard_tunnel::channel::Channel;
use pegboard_tunnel::log::State;
use pegboard_tunnel::{acctkey, Kind, MemberId};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

/// How often the agent reads the log when all is well.
pub const PERIOD: Duration = Duration::from_secs(60);
/// The longest wait after failures (doubling from `PERIOD`).
pub const MAX_BACKOFF: Duration = Duration::from_secs(15 * 60);

/// The agent's timings.
#[derive(Clone, Debug)]
pub struct AgentOpts {
    /// How often the log is read when all is well (`PERIOD`).
    pub period: Duration,
    /// A confirm stream's first wait after it broke or failed to open; doubling, with up to
    /// half again as jitter (phase 4's relay backoff).
    pub backoff_min: Duration,
    /// Its longest wait.
    pub backoff_max: Duration,
}

impl Default for AgentOpts {
    fn default() -> Self {
        AgentOpts {
            period: PERIOD,
            backoff_min: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
        }
    }
}

pub struct AccountAgent {
    task: tokio::task::JoinHandle<()>,
    inner: Arc<streams::Inner>,
    /// The page's `recording` streams, kept between calls (`page.rs`).
    recording: page::RecordingStreams,
}

impl Drop for AccountAgent {
    fn drop(&mut self) {
        self.task.abort();
        self.inner.stop_links();
    }
}

/// The wait after `failures` failures in a row.
pub fn backoff(period: Duration, failures: u32) -> Duration {
    period
        .saturating_mul(1u32 << failures.min(16))
        .min(MAX_BACKOFF.max(period))
}

/// One round: the log, the settings, the newcomers' keys. Errors are the round's.
pub async fn round(home: &std::path::Path, store: &dyn KeyStore) -> Result<(), crate::RemoteError> {
    round_seen(home, store, &mut None).await
}

/// `round`, telling the verified log through `seen` as soon as it is read.
async fn round_seen(
    home: &std::path::Path,
    store: &dyn KeyStore,
    seen: &mut Option<State>,
) -> Result<(), crate::RemoteError> {
    let Some(mut st) = state::load(home, Kind::Device)? else {
        return Ok(());
    };
    let api = api_for(home, store, &st)?;
    let (verified, _) = sync_log(home, &api, &mut st).await?;
    *seen = Some(verified.clone());
    settings::apply(home, &api, &verified, &st.me).await?;
    // A removal whose key change did not happen (the removing device stopped or failed):
    // done here (security review I6).
    if verified.epoch() > 0 && verified.epoch_stale() {
        settings::rotate_after_remove(home, &api, &mut st).await?;
        return Ok(());
    }
    settings::reseal_old_epoch(home, &api, &mut st).await?;
    if verified.epoch() > 0 && !verified.epoch_stale() && !verified.unwrapped_members().is_empty() {
        if let Ok(Some(key)) = acctkey::current_key(&verified, &st.me, api.keys()) {
            let ready = api
                .features()
                .await
                .map(|f| pegboard_tunnel::log::can_sign_phase5(&verified, &f).is_ok())
                .unwrap_or(false);
            if ready {
                settings::wrap_newcomers(home, &api, &mut st, &key).await?;
            }
        }
    }
    Ok(())
}

impl AccountAgent {
    /// Starts the agent when this home is a device of an account; `None` otherwise.
    /// `period`: `PERIOD` (a test may give a shorter one).
    pub fn start(
        home: PathBuf,
        store: Box<dyn KeyStore>,
        period: Duration,
    ) -> Option<AccountAgent> {
        Self::start_with(
            home,
            store,
            AgentOpts {
                period,
                ..AgentOpts::default()
            },
        )
    }

    /// [`AccountAgent::start`] with all its timings.
    pub fn start_with(
        home: PathBuf,
        store: Box<dyn KeyStore>,
        opts: AgentOpts,
    ) -> Option<AccountAgent> {
        if !matches!(state::load(&home, Kind::Device), Ok(Some(_))) {
            return None;
        }
        let inner = streams::Inner::new(home, store, opts);
        let task = {
            let inner = inner.clone();
            tokio::spawn(async move {
                let mut failures = 0u32;
                loop {
                    let mut seen = None;
                    match round_seen(&inner.home, &*inner.store, &mut seen).await {
                        Ok(()) => failures = 0,
                        Err(e) => {
                            failures = failures.saturating_add(1);
                            eprintln!("pegboard: account: {e}");
                        }
                    }
                    if let Some(verified) = seen {
                        inner.keep_links(&verified);
                    }
                    tokio::time::sleep(backoff(inner.opts.period, failures)).await;
                }
            })
        };
        Some(AccountAgent {
            task,
            inner,
            recording: page::RecordingStreams::default(),
        })
    }

    /// Opens a stream to `relay` on `ch` (not `confirm`: the agent keeps that one itself),
    /// within this device's stream limits, after reading the log again (a relay kept behind
    /// is brought what it lacks, as the CLI does).
    pub async fn open(&self, relay: &MemberId, ch: Channel) -> Result<AgentStream, RpcError> {
        self.inner.open(relay, ch).await
    }

    /// The confirmations of this device's remote sessions as they come and go, from every
    /// relay's confirm stream.
    pub fn confirm_events(&self) -> broadcast::Receiver<RemoteConfirm> {
        self.inner.events.subscribe()
    }

    /// Answers a confirmation that came from `relay`, through its confirm stream (the relay
    /// passes it on as `remote:<this device>`).
    pub async fn respond_confirm(
        &self,
        relay: &MemberId,
        confirm_id: &str,
        answer: ConfirmAnswer,
    ) -> Result<(), RpcError> {
        self.inner.respond(relay, confirm_id, answer).await
    }

    /// What each confirm stream has pending now (the page reads it again after it missed
    /// events).
    pub fn confirm_pending(&self) -> Vec<LinkPending> {
        self.inner.pending()
    }

    /// The confirm streams: which relays, whether each is connected, its failures in a row.
    pub fn confirm_links(&self) -> Vec<ConfirmLink> {
        self.inner.links()
    }

    /// The streams this agent holds now (confirm streams included).
    pub fn streams_open(&self) -> usize {
        self.inner.streams_open()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_stops_at_the_max() {
        let p = Duration::from_secs(60);
        assert_eq!(backoff(p, 0), p);
        assert_eq!(backoff(p, 1), p * 2);
        assert_eq!(backoff(p, 3), p * 8);
        assert_eq!(backoff(p, 30), MAX_BACKOFF);
        let short = Duration::from_millis(50);
        assert_eq!(backoff(short, 0), short);
    }
}
