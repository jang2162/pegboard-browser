//! Tunnel brokering (design 6.6). Filled in by task 6; for now the hub only knows who is
//! connected and can kick a member.

use pegboard_tunnel::MemberId;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
pub struct Hub {
    online: Mutex<HashMap<(i64, MemberId), ()>>,
}

impl Hub {
    pub fn is_online(&self, account: i64, relay: &MemberId) -> bool {
        self.online
            .lock()
            .unwrap()
            .contains_key(&(account, relay.clone()))
    }

    /// Closes everything a removed member has open.
    pub fn kick(&self, account: i64, member: &MemberId) {
        self.online
            .lock()
            .unwrap()
            .remove(&(account, member.clone()));
    }

    /// Tells an account's relays that its log has a new entry.
    pub fn log_updated(&self, _account: i64, _seq: u64) {}
}

pub async fn relay_socket(
    axum::extract::State(_app): axum::extract::State<std::sync::Arc<crate::App>>,
) -> Result<(), crate::http::ApiError> {
    Err(crate::http::ApiError::not_found())
}

pub async fn client_socket(
    axum::extract::State(_app): axum::extract::State<std::sync::Arc<crate::App>>,
) -> Result<(), crate::http::ApiError> {
    Err(crate::http::ApiError::not_found())
}
