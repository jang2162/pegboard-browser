//! The `admin` channel (design S19): a device with `manage` on this relay reads its audit's
//! tail (`relay.audit.tail {limit ≤ 500}`) and its status (`relay.status`). The audit holds
//! no tokens, arguments or contents (audit.rs), so neither does its tail.

use super::channels::{invalid, Ctx};
use pegboard_protocol::{Request, RpcError};
use pegboard_tunnel::log::Level;
use serde::Deserialize;
use serde_json::{json, Value};

/// The most events one `relay.audit.tail` gives.
pub const MAX_TAIL: usize = 500;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TailParams {
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_limit() -> usize {
    100
}

pub fn decide(ctx: &Ctx, req: &Request) -> Result<Value, RpcError> {
    if !ctx.peer.levels.contains(&Level::Manage) {
        return Err(super::filter::unknown_method(&req.method));
    }
    match req.method.as_str() {
        "relay.audit.tail" => {
            let p: TailParams = serde_json::from_value(if req.params.is_null() {
                json!({})
            } else {
                req.params.clone()
            })
            .map_err(|e| invalid(&format!("invalid params: {e}")))?;
            if p.limit == 0 || p.limit > MAX_TAIL {
                return Err(invalid("limit is 1 to 500"));
            }
            let text = std::fs::read_to_string(ctx.audit.path()).unwrap_or_default();
            let lines: Vec<&str> = text.lines().collect();
            let events: Vec<Value> = lines[lines.len().saturating_sub(p.limit)..]
                .iter()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect();
            Ok(json!({ "events": events }))
        }
        "relay.status" => Ok(ctx.status.clone()),
        m => Err(super::filter::unknown_method(m)),
    }
}
