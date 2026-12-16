//! The sealed settings blob (phase 5 design S5): one per account, the one the log's last
//! `settings.set` names. The server keeps bytes it cannot read; it takes only the blob
//! whose size and SHA-256 the log names, so a member cannot put another one beside the
//! log, and every reader checks the same against its own verified log.

use crate::auth::Authed;
use crate::http::{ApiError, Client};
use crate::App;
use axum::extract::State;
use axum::Json;
use pegboard_tunnel::log::MAX_SETTINGS;
use serde::Deserialize;
use std::sync::Arc;

/// The kind under which the settings blob is kept.
pub const SETTINGS: &str = "settings";

/// The largest request body on the blob route: the blob in base64url and a little JSON.
pub const MAX_BLOB_BODY: usize = (MAX_SETTINGS as usize) * 4 / 3 + 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutReq {
    blob: String,
}

/// `PUT /v1/blobs/settings {blob}`: only the blob the log's last `settings.set` names.
pub async fn settings_put(
    State(app): State<Arc<App>>,
    who: Authed,
    client: Client,
    Json(req): Json<PutReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !app
        .limits
        .log_append
        .take(&who.account.to_string(), app.clock.unix_f())
    {
        return Err(ApiError::too_many());
    }
    let blob = pegboard_tunnel::unb64_vec(&req.blob)
        .ok_or_else(|| ApiError::bad_request("blob is not base64url"))?;
    let st = app
        .state(who.account)
        .map_err(ApiError::internal)?
        .ok_or_else(ApiError::not_found)?;
    let Some(r) = st.settings() else {
        return Err(ApiError::conflict("the log names no settings"));
    };
    let hash = pegboard_tunnel::sha256(&blob);
    if blob.len() != r.size as usize || hash != r.hash {
        app.audit(
            Some(who.account),
            Some(&who.member),
            &client.ip,
            "blob.reject",
            serde_json::json!({ "kind": SETTINGS, "size": blob.len() }),
        );
        return Err(ApiError::conflict(
            "that is not the blob the log's last settings.set names",
        ));
    }
    {
        // Checked again under the store lock appends hold: a late put of an older blob
        // cannot replace the newer one (security review I5).
        let store = app.store.lock().unwrap();
        if app
            .cached_settings(who.account)
            .flatten()
            .map(|now| now.hash)
            != Some(hash)
        {
            return Err(ApiError::conflict(
                "the log's settings changed meanwhile; fetch it and try again",
            ));
        }
        store
            .blob_put(who.account, SETTINGS, &hash, &blob)
            .map_err(ApiError::internal)?;
    }
    app.audit(
        Some(who.account),
        Some(&who.member),
        &client.ip,
        "blob.put",
        serde_json::json!({ "kind": SETTINGS, "version": r.version, "size": blob.len() }),
    );
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// `GET /v1/blobs/settings` → `{blob}`; not found until a member put the one the log names.
pub async fn settings_get(
    State(app): State<Arc<App>>,
    who: Authed,
) -> Result<Json<serde_json::Value>, ApiError> {
    #[cfg(feature = "hostile-test")]
    if *app.hostile.blob_fail.lock().unwrap() {
        return Err(ApiError::internal("hostile"));
    }
    #[cfg(feature = "hostile-test")]
    if let Some(b) = app.hostile.blob_override.lock().unwrap().clone() {
        return Ok(Json(
            serde_json::json!({ "blob": pegboard_tunnel::b64(&b) }),
        ));
    }
    let got = app
        .store
        .lock()
        .unwrap()
        .blob_get(who.account, SETTINGS)
        .map_err(ApiError::internal)?;
    match got {
        Some((_, blob)) => Ok(Json(
            serde_json::json!({ "blob": pegboard_tunnel::b64(&blob) }),
        )),
        None => Err(ApiError::not_found()),
    }
}
