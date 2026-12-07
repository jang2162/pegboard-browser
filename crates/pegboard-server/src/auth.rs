//! Server authentication (design K7): a member signs a single-use challenge with its
//! Ed25519 key and gets a 15-minute opaque token. The server keeps only the token's hash.

use crate::http::{ApiError, Client};
use crate::App;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use pegboard_tunnel::{Kind, MemberId};
use serde::Deserialize;
use std::sync::Arc;

/// The purpose server-auth signatures are bound to.
pub const AUTH_PURPOSE: &str = "pegboard-auth-v1";

/// What a member signs: `public origin || 0 || member ID || 0 || nonce`.
pub fn auth_message(public_url: &str, member: &MemberId, nonce: &[u8; 32]) -> Vec<u8> {
    let mut m = Vec::with_capacity(public_url.len() + 60);
    m.extend_from_slice(public_url.as_bytes());
    m.push(0);
    m.extend_from_slice(member.as_str().as_bytes());
    m.push(0);
    m.extend_from_slice(nonce);
    m
}

/// The hash a token is kept as.
pub fn token_hash(token: &str) -> [u8; 32] {
    pegboard_tunnel::sha256(token.as_bytes())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeReq {
    member: String,
}

pub async fn challenge(
    State(app): State<Arc<App>>,
    client: Client,
    Json(req): Json<ChallengeReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if app
        .limits
        .auth_failures
        .blocked(&client.key, app.clock.unix())
        || !app.limits.challenge.take(&client.key, app.clock.unix_f())
    {
        return Err(ApiError::too_many());
    }
    let member =
        MemberId::parse(&req.member).ok_or_else(|| ApiError::bad_request("not a member id"))?;
    let nonce = crate::random::<32>();
    if !app.challenge_add(nonce, member) {
        return Err(ApiError::too_many());
    }
    Ok(Json(serde_json::json!({
        "nonce": pegboard_tunnel::b64(&nonce),
        "expiresIn": crate::CHALLENGE_SECS,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenReq {
    member: String,
    nonce: String,
    sig: String,
    /// The head the member verified: a removed member is shown the entries after it, up to
    /// its removal, and nothing else.
    #[serde(default)]
    known: Option<u64>,
}

pub async fn token(
    State(app): State<Arc<App>>,
    client: Client,
    Json(req): Json<TokenReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let now = app.clock.unix();
    if app.limits.auth_failures.blocked(&client.key, now) {
        return Err(ApiError::too_many());
    }
    let fail = |account: Option<i64>, member: Option<&MemberId>, why: &str| {
        app.limits.auth_failures.fail(&client.key, now);
        app.audit(
            account,
            member,
            &client.ip,
            "auth.fail",
            serde_json::json!({ "why": why }),
        );
        ApiError::unauthorized()
    };
    let member = MemberId::parse(&req.member).ok_or_else(|| fail(None, None, "member"))?;
    let nonce = pegboard_tunnel::unb64::<32>(&req.nonce)
        .ok_or_else(|| fail(None, Some(&member), "nonce"))?;
    let sig = pegboard_tunnel::unb64::<64>(&req.sig)
        .ok_or_else(|| fail(None, Some(&member), "signature"))?;
    // Single use: taken out whatever happens next.
    if app.challenge_take(&nonce).as_ref() != Some(&member) {
        return Err(fail(None, Some(&member), "challenge"));
    }
    let row = app
        .store
        .lock()
        .unwrap()
        .member_any(&member)
        .map_err(ApiError::internal)?;
    let Some((account, kind, ed, alive)) = row else {
        return Err(fail(None, Some(&member), "unknown member"));
    };
    let msg = auth_message(&app.cfg.public_url, &member, &nonce);
    if !pegboard_tunnel::verify(&ed, AUTH_PURPOSE, &msg, &sig) {
        return Err(fail(Some(account), Some(&member), "signature"));
    }
    #[cfg(feature = "hostile-test")]
    if app.hostile.say_removed.lock().unwrap().as_ref() == Some(&member) {
        return Err(ApiError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "member_removed",
            "this member was removed from its account",
        ));
    }
    if !alive {
        app.audit(
            Some(account),
            Some(&member),
            &client.ip,
            "auth.fail",
            serde_json::json!({ "why": "removed" }),
        );
        // The proof goes with the answer (a removed member believes only the log): the
        // entries after the head it knows, up to its removal. Nothing when it names no head.
        let entries = match req.known {
            None => Vec::new(),
            Some(k) => {
                let all = app
                    .store
                    .lock()
                    .unwrap()
                    .log(account, Some(k))
                    .map_err(ApiError::internal)?;
                removal_proof(all, &member)
            }
        };
        let mut e = ApiError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "member_removed",
            "this member was removed from its account",
        );
        e.extra = Some(("log", serde_json::json!({ "entries": entries })));
        return Err(e);
    }
    let token = pegboard_tunnel::b64(&crate::random::<32>());
    app.store
        .lock()
        .unwrap()
        .token_add(
            &token_hash(&token),
            account,
            &member,
            now + crate::TOKEN_SECS,
        )
        .map_err(ApiError::internal)?;
    app.audit(
        Some(account),
        Some(&member),
        &client.ip,
        "auth.ok",
        serde_json::json!({ "kind": kind.as_str() }),
    );
    Ok(Json(
        serde_json::json!({ "token": token, "expiresIn": crate::TOKEN_SECS }),
    ))
}

/// The entries up to and including `member`'s removal (none when it is not among them).
fn removal_proof(
    all: Vec<pegboard_tunnel::log::SignedEntry>,
    member: &MemberId,
) -> Vec<pegboard_tunnel::log::SignedEntry> {
    let at = all.iter().position(|e| {
        pegboard_tunnel::log::Entry::parse(&e.entry).is_ok_and(
            |p| matches!(&p.op, pegboard_tunnel::log::Op::Remove { id, .. } if id == member),
        )
    });
    match at {
        Some(i) => all.into_iter().take(i + 1).collect(),
        None => Vec::new(),
    }
}

/// The member a request's bearer token stands for.
#[derive(Clone, Debug)]
pub struct Authed {
    pub account: i64,
    pub member: MemberId,
    pub kind: Kind,
}

/// Reads `Authorization: Bearer <token>` (only there: never a query string).
pub fn authed(app: &App, headers: &HeaderMap) -> Result<Authed, ApiError> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(ApiError::unauthorized)?;
    let now = app.clock.unix();
    let s = app.store.lock().unwrap();
    let (account, member) = s
        .token(&token_hash(token), now)
        .map_err(ApiError::internal)?
        .ok_or_else(ApiError::unauthorized)?;
    let (acct2, kind) = if app.hides_removals() {
        s.member_any(&member)
            .map_err(ApiError::internal)?
            .map(|(a, k, _, _)| (a, k))
    } else {
        s.alive_member(&member)
            .map_err(ApiError::internal)?
            .map(|(a, k, _)| (a, k))
    }
    .ok_or_else(ApiError::unauthorized)?;
    if acct2 != account {
        return Err(ApiError::unauthorized());
    }
    Ok(Authed {
        account,
        member,
        kind,
    })
}
