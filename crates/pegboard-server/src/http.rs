//! The HTTP API (phase 4 design, "서버"). JSON everywhere; errors are `{"error":{"code","message"}}`;
//! another account's things answer exactly as missing ones do.

use crate::auth::{authed, Authed};
use crate::{App, Peer};
use axum::extract::{FromRequestParts, Query, State};
use axum::http::{request::Parts, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use pegboard_tunnel::log::{self, LogError, Op, SignedEntry};
use serde::Deserialize;
use std::sync::Arc;

/// The largest request body.
pub const MAX_BODY: usize = 64 * 1024;

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    /// More of the answer, beside `error` (the log a removed member is shown).
    pub extra: Option<(&'static str, serde_json::Value)>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: &str) -> ApiError {
        ApiError {
            status,
            code,
            message: message.to_owned(),
            extra: None,
        }
    }
    pub fn unauthorized() -> ApiError {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "not authenticated",
        )
    }
    pub fn forbidden(m: &str) -> ApiError {
        Self::new(StatusCode::FORBIDDEN, "forbidden", m)
    }
    pub fn not_found() -> ApiError {
        Self::new(StatusCode::NOT_FOUND, "not_found", "no such thing")
    }
    pub fn bad_request(m: &str) -> ApiError {
        Self::new(StatusCode::BAD_REQUEST, "bad_request", m)
    }
    pub fn conflict(m: &str) -> ApiError {
        Self::new(StatusCode::CONFLICT, "conflict", m)
    }
    pub fn invalid(m: &str) -> ApiError {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, "invalid", m)
    }
    pub fn too_many() -> ApiError {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "too many requests; try later",
        )
    }
    pub fn internal<E: std::fmt::Display>(_: E) -> ApiError {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the server failed",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body =
            serde_json::json!({ "error": { "code": self.code, "message": self.message } });
        if let Some((k, v)) = self.extra {
            body[k] = v;
        }
        (self.status, Json(body)).into_response()
    }
}

/// The client's address: the socket peer, or with `--trust-proxy` the last address the
/// proxy added to `X-Forwarded-For`.
#[derive(Clone, Debug)]
pub struct Client {
    pub ip: String,
    /// What rate limits count by (`limits::key_of`).
    pub key: String,
}

pub fn client_ip(app: &App, headers: &HeaderMap, peer: Option<Peer>) -> String {
    if app.cfg.trust_proxy {
        if let Some(ip) = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .filter_map(|s| s.trim().parse::<std::net::IpAddr>().ok())
            .next_back()
        {
            return ip.to_string();
        }
    }
    peer.map(|p| p.0.ip().to_string())
        .unwrap_or_else(|| "unknown".into())
}

impl FromRequestParts<Arc<App>> for Client {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        let peer = parts.extensions.get::<Peer>().copied();
        let ip = client_ip(app, &parts.headers, peer);
        Ok(Client {
            key: crate::limits::key_of(&ip),
            ip,
        })
    }
}

impl FromRequestParts<Arc<App>> for Authed {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, ApiError> {
        authed(app, &parts.headers)
    }
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/v1/health", get(health))
        .route("/v1/auth/challenge", post(crate::auth::challenge))
        .route("/v1/auth/token", post(crate::auth::token))
        .route("/v1/bootstrap", post(bootstrap))
        .route("/v1/log", get(log_get).post(log_post))
        .route("/v1/presence", get(presence))
        .route("/v1/features", get(features_get).post(features_post))
        .route(
            "/v1/blobs/settings",
            get(crate::blobs::settings_get)
                .put(crate::blobs::settings_put)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::blobs::MAX_BLOB_BODY,
                )),
        )
        .route("/v1/pair", post(crate::pair::open))
        .route("/v1/pair/{channel}", get(crate::pair::socket))
        .route("/v1/tunnel/relay", get(crate::tunnel::relay_socket))
        .route("/v1/tunnel/client", get(crate::tunnel::client_socket))
        .fallback(|| async { ApiError::not_found() })
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .with_state(app)
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BootstrapReq {
    code: String,
    entry: String,
    sig: String,
}

fn signed(entry: &str, sig: &str) -> Result<SignedEntry, ApiError> {
    let entry = pegboard_tunnel::unb64_vec(entry)
        .ok_or_else(|| ApiError::bad_request("entry is not base64url"))?;
    let sig = pegboard_tunnel::unb64::<64>(sig)
        .ok_or_else(|| ApiError::bad_request("sig is not base64url"))?;
    Ok(SignedEntry { entry, sig })
}

async fn bootstrap(
    State(app): State<Arc<App>>,
    client: Client,
    Json(req): Json<BootstrapReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let now = app.clock.unix();
    if app.limits.auth_failures.blocked(&client.key, now) {
        return Err(ApiError::too_many());
    }
    let code = req.code.trim().to_ascii_lowercase();
    let account = app
        .store
        .lock()
        .unwrap()
        .bootstrap_account(&crate::admin::code_hash(&code), now)
        .map_err(ApiError::internal)?;
    let Some(account) = account else {
        app.limits.auth_failures.fail(&client.key, now);
        app.audit(
            None,
            None,
            &client.ip,
            "bootstrap.fail",
            serde_json::json!({ "why": "code" }),
        );
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "the bootstrap code is wrong, spent or expired",
        ));
    };
    let e = signed(&req.entry, &req.sig)?;
    let root = log::claimed_root(&e).map_err(|err| ApiError::invalid(&err.to_string()))?;
    let st = log::replay(&root, std::slice::from_ref(&e))
        .map_err(|err| ApiError::invalid(&err.to_string()))?;
    let me = st
        .members()
        .next()
        .expect("a root has its member")
        .id
        .clone();
    let mut s = app.store.lock().unwrap();
    if s.member_exists(&me).map_err(ApiError::internal)? {
        return Err(ApiError::conflict("that key is a member already"));
    }
    if !s.bootstrap(account, &e, &st).map_err(ApiError::internal)? {
        return Err(ApiError::conflict("the account has a log already"));
    }
    app.set_state(account, st.clone());
    drop(s);
    app.audit(
        Some(account),
        Some(&me),
        &client.ip,
        "bootstrap",
        serde_json::json!({}),
    );
    let id = st.account.clone();
    Ok(Json(serde_json::json!({ "account": id })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LogQuery {
    after: Option<u64>,
}

fn log_json(entries: &[SignedEntry], head: &log::Head) -> serde_json::Value {
    serde_json::json!({ "entries": entries, "head": head })
}

async fn log_get(
    State(app): State<Arc<App>>,
    who: Authed,
    Query(q): Query<LogQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let st = app
        .state(who.account)
        .map_err(ApiError::internal)?
        .ok_or_else(ApiError::not_found)?;
    #[allow(unused_mut)]
    let mut entries = app
        .store
        .lock()
        .unwrap()
        .log(who.account, q.after)
        .map_err(ApiError::internal)?;
    #[allow(unused_mut)]
    let mut head = st.head;
    #[cfg(feature = "hostile-test")]
    {
        let mut changed = false;
        if let Some(forged) = app.hostile.log_override.lock().unwrap().clone() {
            entries = forged;
            changed = true;
        }
        let hide = app.hostile.hide_tail.lock().unwrap().clone();
        if let Some((m, seq)) = hide {
            if m == who.member {
                entries.retain(|e| log::Entry::parse(&e.entry).is_ok_and(|p| p.seq <= seq));
                changed = true;
            }
        }
        if let (true, Some(last)) = (changed, entries.last()) {
            head = log::Head {
                seq: entries.len() as u64 - 1,
                hash: last.hash(),
            };
        }
    }
    Ok(Json(log_json(&entries, &head)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppendReq {
    entry: String,
    sig: String,
}

async fn log_post(
    State(app): State<Arc<App>>,
    who: Authed,
    client: Client,
    Json(req): Json<AppendReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !app
        .limits
        .log_append
        .take(&who.account.to_string(), app.clock.unix_f())
    {
        return Err(ApiError::too_many());
    }
    let e = signed(&req.entry, &req.sig)?;
    let parsed = log::Entry::parse(&e.entry).map_err(|err| ApiError::invalid(&err.to_string()))?;
    if parsed.by != who.member {
        return Err(ApiError::forbidden(
            "an entry is posted by the member that signed it",
        ));
    }
    let st = app
        .state(who.account)
        .map_err(ApiError::internal)?
        .ok_or_else(ApiError::not_found)?;
    let mut next = st.clone();
    if let Err(err) = st.check_new(&parsed.op).and_then(|_| next.apply(&e)) {
        let (status, event) = match err {
            LogError::Seq { .. } | LogError::Prev { .. } => (
                ApiError::conflict("the log has moved on; fetch it and sign again"),
                "log.conflict",
            ),
            _ => (ApiError::invalid(&err.to_string()), "log.reject"),
        };
        app.audit(
            Some(who.account),
            Some(&who.member),
            &client.ip,
            event,
            serde_json::json!({ "seq": parsed.seq, "op": parsed.op.name() }),
        );
        return Err(status);
    }
    {
        let mut s = app.store.lock().unwrap();
        // A new member's key must not be a member of another account on this server.
        if let Op::DeviceAdd { member } | Op::RelayAdd { member } = &parsed.op {
            if s.member_exists(&member.id).map_err(ApiError::internal)? {
                return Err(ApiError::conflict("that key is a member already"));
            }
        }
        s.append(who.account, &e, &next)
            .map_err(|_| ApiError::conflict("the log has moved on; fetch it and sign again"))?;
        // Under the store lock, so a blob put (which checks the cached state under the same
        // lock) never sees the log ahead of the cache.
        app.set_state(who.account, next.clone());
    }
    let seq = next.head.seq;
    app.audit(
        Some(who.account),
        Some(&who.member),
        &client.ip,
        "log.append",
        serde_json::json!({ "seq": seq, "op": parsed.op.name() }),
    );
    if let Op::Remove { id, .. } = &parsed.op {
        app.kick(who.account, id, &client.ip);
    }
    app.hub.log_updated(who.account, seq);
    Ok(Json(serde_json::json!({ "seq": seq })))
}

fn rfc3339(ts: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp(ts)
        .ok()
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FeaturesReq {
    log_features: u32,
}

/// A member says which log rules it runs (phase 5 design S3). Only about itself; only a
/// convenience for the version gate (a member on old rules still fails closed).
async fn features_post(
    State(app): State<Arc<App>>,
    who: Authed,
    Json(req): Json<FeaturesReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if req.log_features == 0 || req.log_features > 1000 {
        return Err(ApiError::bad_request("logFeatures is out of range"));
    }
    app.store
        .lock()
        .unwrap()
        .features_set(who.account, &who.member, req.log_features, app.clock.unix())
        .map_err(ApiError::internal)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// A report older than this counts as phase 4: a member that went back to an older version
/// stops reporting (members report again at least daily).
pub const FEATURES_FRESH_SECS: i64 = 7 * 24 * 3600;

async fn features_get(
    State(app): State<Arc<App>>,
    who: Authed,
) -> Result<axum::response::Response, ApiError> {
    use axum::response::IntoResponse;
    #[cfg(feature = "hostile-test")]
    if let Some(lie) = app.hostile.features_lie.lock().unwrap().clone() {
        return Ok(match lie {
            Ok(v) => Json(v).into_response(),
            Err(st) => ApiError {
                status: axum::http::StatusCode::from_u16(st).unwrap(),
                code: "not_found",
                message: "no".into(),
                extra: None,
            }
            .into_response(),
        });
    }
    let st = app
        .state(who.account)
        .map_err(ApiError::internal)?
        .ok_or_else(ApiError::not_found)?;
    let rows = app
        .store
        .lock()
        .unwrap()
        .features(who.account)
        .map_err(ApiError::internal)?;
    let now = app.clock.unix();
    let out: Vec<_> = rows
        .into_iter()
        .filter(|(m, _, _)| st.alive(m))
        .map(|(m, f, at)| {
            let f = if now - at > FEATURES_FRESH_SECS { 1 } else { f };
            serde_json::json!({ "member": m, "logFeatures": f })
        })
        .collect();
    Ok(Json(serde_json::Value::Array(out)).into_response())
}

async fn presence(
    State(app): State<Arc<App>>,
    who: Authed,
) -> Result<Json<serde_json::Value>, ApiError> {
    let st = app
        .state(who.account)
        .map_err(ApiError::internal)?
        .ok_or_else(ApiError::not_found)?;
    let rows = app
        .store
        .lock()
        .unwrap()
        .presence(who.account)
        .map_err(ApiError::internal)?;
    #[allow(unused_mut)]
    let mut out: Vec<_> = rows
        .into_iter()
        .filter(|r| st.alive(&r.relay))
        .map(|r| {
            serde_json::json!({
                "relay": r.relay,
                "online": app.hub.is_online(who.account, &r.relay),
                "lastSeen": rfc3339(r.last_seen),
                "version": r.version,
                "os": r.os,
            })
        })
        .collect();
    #[cfg(feature = "hostile-test")]
    for (relay, version) in app.hostile.presence_lie.lock().unwrap().iter() {
        out.push(serde_json::json!({ "relay": relay, "online": true, "lastSeen": "", "version": version, "os": "macos-arm64" }));
    }
    Ok(Json(serde_json::Value::Array(out)))
}
