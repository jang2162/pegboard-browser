//! The `credential` channel (phase 5 design, "원격 로그인 도움"): login help. It needs
//! `credential.provide` and `screen.view`, and this machine may turn it off
//! (`allow_login_help = false` in relay.toml: the channel does not open). Its messages are not made
//! yet (phase 5c); until then `assist.begin` checks its session's origin and, like the rest,
//! answers as an unknown method.

use super::channels::{own_session, Ctx};
use super::filter::unknown_method;
use pegboard_protocol::{Request, RpcError};
use serde_json::Value;

pub fn decide(ctx: &Ctx, req: &Request) -> Result<Value, RpcError> {
    let m = req.method.as_str();
    if !ctx.caps.allow_login_help {
        return Err(unknown_method(m));
    }
    if m == "assist.begin" {
        own_session(ctx, &req.params)?;
    }
    Err(unknown_method(m))
}
