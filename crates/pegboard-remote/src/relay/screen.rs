//! The `screen` channel (design S14, 6.3, 6.6): its level and origin checks, and the
//! flow-control credit the device gives (records `0x10`, on this channel only: the end-to-end
//! session refuses them on any other). Frames and input come in phase 5 task 10; until then
//! a message that passes its checks answers as an unknown method.

use super::channels::{own_session, Ctx};
use super::filter::unknown_method;
use pegboard_protocol::{Request, RpcError};
use pegboard_tunnel::log::Level;
use serde_json::Value;

/// The most frames a device may have asked for and not got (it gives 2, then 1 a frame).
pub const MAX_CREDIT: u32 = 64;

/// Frames the device will take: added up without overflow, never above `MAX_CREDIT`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Credit(u32);

impl Credit {
    pub fn add(&mut self, n: u32) {
        self.0 = self.0.saturating_add(n).min(MAX_CREDIT);
    }

    /// Takes one frame's credit; false when there is none (the frame is dropped).
    pub fn take(&mut self) -> bool {
        if self.0 == 0 {
            return false;
        }
        self.0 -= 1;
        true
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

pub fn decide(ctx: &Ctx, req: &Request) -> Result<Value, RpcError> {
    let m = req.method.as_str();
    if m == "screen.input" && !ctx.peer.levels.contains(&Level::ScreenInput) {
        return Err(unknown_method(m));
    }
    own_session(ctx, &req.params)?;
    Err(unknown_method(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credit_adds_up_to_its_cap_without_overflow() {
        let mut c = Credit::default();
        assert!(!c.take());
        c.add(2);
        assert!(c.take() && c.take() && !c.take());
        c.add(u32::MAX);
        c.add(u32::MAX);
        assert_eq!(c.get(), MAX_CREDIT);
    }
}
