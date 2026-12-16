//! Errors of the remote side, and their core API codes.

use pegboard_protocol::{codes, RpcError};
use pegboard_tunnel::log::LogError;

#[derive(Debug, thiserror::Error)]
pub enum RemoteError {
    #[error("this device is not in an account; run `pegboard login --server <URL>`")]
    NotLoggedIn,
    #[error("{0}")]
    Usage(String),
    #[error("cannot reach the server: {0}")]
    Net(#[from] crate::net::NetError),
    /// The server says this member was removed, and shows the log that says so (to be
    /// verified: the server's word alone proves nothing).
    #[error("the server says this member was removed from its account")]
    Removed {
        entries: Vec<pegboard_tunnel::log::SignedEntry>,
    },
    #[error("the server said {status}: {code}: {message}")]
    Server {
        status: u16,
        code: String,
        message: String,
    },
    #[error("{0}")]
    Log(#[from] LogError),
    #[error("{0}")]
    Pair(String),
    #[error("{0}")]
    Relay(&'static str, String),
    #[error("{0}")]
    Io(String),
    /// A member does not run phase 5's log rules yet (the version gate, design S3).
    #[error("{0}")]
    OldMember(String),
    #[error("{0}")]
    Other(String),
}

impl RemoteError {
    pub fn io(what: &str, e: std::io::Error) -> RemoteError {
        RemoteError::Io(format!("{what}: {}", e.kind()))
    }

    /// The server's error code, if it answered with one.
    pub fn server_code(&self) -> Option<&str> {
        match self {
            RemoteError::Server { code, .. } => Some(code),
            RemoteError::Removed { .. } => Some("member_removed"),
            _ => None,
        }
    }
}

impl From<RemoteError> for RpcError {
    fn from(e: RemoteError) -> RpcError {
        let code = match &e {
            RemoteError::NotLoggedIn => codes::NOT_LOGGED_IN,
            RemoteError::Usage(_) => codes::INVALID_PARAMS,
            RemoteError::Log(LogError::Fork { .. }) => codes::LOG_FORK,
            RemoteError::Log(LogError::Rollback { .. }) => codes::LOG_FORK,
            RemoteError::Relay(code, _) => code,
            RemoteError::OldMember(_) => codes::MEMBER_OUTDATED,
            _ => codes::INTERNAL,
        };
        RpcError {
            code: code.to_owned(),
            message: e.to_string(),
            data: None,
        }
    }
}
