//! Pegboard's remote side (design K23): the key store, the server client, the account, the
//! relay and the remote core API transport.

pub mod account;
pub mod agent;
pub mod client;
pub mod error;
pub mod keystore;
pub mod net;
pub mod relay;
pub mod server_api;
pub mod settings;
pub mod ssh;
pub mod state;

pub use error::RemoteError;
