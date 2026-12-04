//! The pairing rendezvous (design 6.4). Filled in by task 6.

use crate::http::ApiError;
use crate::App;
use axum::extract::State;
use pegboard_tunnel::MemberId;
use std::sync::Arc;

#[derive(Default)]
pub struct Rendezvous {}

impl Rendezvous {
    pub fn kick(&self, _account: i64, _member: &MemberId) {}
    pub fn expire(&self, _now: i64) {}
}

pub async fn open(State(_app): State<Arc<App>>) -> Result<(), ApiError> {
    Err(ApiError::not_found())
}

pub async fn socket(State(_app): State<Arc<App>>) -> Result<(), ApiError> {
    Err(ApiError::not_found())
}
