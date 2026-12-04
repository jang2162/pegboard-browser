//! Pegboard's remote side (design K23): the key store, the server client, the account, the
//! relay and the remote core API transport.

pub mod account;
pub mod error;
pub mod keystore;
pub mod net;
pub mod server_api;
pub mod state;

pub use error::RemoteError;
