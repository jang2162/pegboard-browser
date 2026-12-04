//! The relay (design 6.7): it keeps one outbound connection to the server, answers each
//! client stream over the end-to-end channel, and passes allowed requests to this machine's
//! daemon within its caps. It listens on no port.

pub mod audit;
pub mod caps;
pub mod claims;
pub mod filter;
pub mod install;
pub mod run;
pub mod stdio;
