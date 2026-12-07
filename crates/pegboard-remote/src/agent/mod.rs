//! The account role of the daemon (phase 5 design S2, task 5): while the daemon runs, this
//! device keeps the account's synced settings read (`synced.json`), gives the account key
//! to members that joined without it and changes the key after a removal that did not. It is started only when the home has a
//! `remote.json`; the CLI keeps doing the same itself on remote commands.
//!
//! The confirmation streams to relays (design 6.7) join this agent in a later task.

use crate::account::{api_for, sync_log};
use crate::keystore::KeyStore;
use crate::settings;
use crate::state;
use pegboard_tunnel::{acctkey, Kind};
use std::path::PathBuf;
use std::time::Duration;

/// How often the agent reads the log when all is well.
pub const PERIOD: Duration = Duration::from_secs(60);
/// The longest wait after failures (doubling from `PERIOD`).
pub const MAX_BACKOFF: Duration = Duration::from_secs(15 * 60);

pub struct AccountAgent {
    task: tokio::task::JoinHandle<()>,
}

impl Drop for AccountAgent {
    fn drop(&mut self) {
        self.task.abort();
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
    let Some(mut st) = state::load(home, Kind::Device)? else {
        return Ok(());
    };
    let api = api_for(home, store, &st)?;
    let (verified, _) = sync_log(home, &api, &mut st).await?;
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
        if !matches!(state::load(&home, Kind::Device), Ok(Some(_))) {
            return None;
        }
        let task = tokio::spawn(async move {
            let mut failures = 0u32;
            loop {
                match round(&home, &*store).await {
                    Ok(()) => failures = 0,
                    Err(e) => {
                        failures = failures.saturating_add(1);
                        eprintln!("pegboard: account: {e}");
                    }
                }
                tokio::time::sleep(backoff(period, failures)).await;
            }
        });
        Some(AccountAgent { task })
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
