//! The relay (phase 4 design, "릴레이"): it keeps one outbound connection to the server, answers each
//! client stream over the end-to-end channel, and passes allowed requests to this machine's
//! daemon within its caps. It listens on no port.

pub mod admin;
pub mod audit;
pub mod caps;
pub mod channels;
pub mod claims;
pub mod confirm;
pub mod credential;
pub mod filter;
pub mod install;
pub mod recording;
pub mod run;
pub mod screen;
pub mod stdio;
