//! Where a command goes (design 6.9, K12): this machine's daemon, or a relay's through the
//! end-to-end channel. A session handle names its browser (`@r_…`); `--browser` must agree.

use pegboard_core::api::Client;
use pegboard_core::paths::Paths;
use pegboard_protocol::{codes, RpcError};
pub use pegboard_remote::client::Handle;
use pegboard_remote::client::{self, CoreLink, RemoteCore, Target};
use pegboard_remote::keystore::default_store;
use serde::de::DeserializeOwned;
use serde::Serialize;

pub enum Core {
    Local(Paths),
    Remote(Box<dyn CoreLink>),
}

fn usage_error(m: impl Into<String>) -> RpcError {
    RpcError {
        code: codes::INVALID_PARAMS.into(),
        message: m.into(),
        data: None,
    }
}

impl Core {
    pub fn call<P: Serialize, R: DeserializeOwned>(
        &mut self,
        method: &str,
        params: P,
    ) -> Result<R, RpcError> {
        match self {
            Core::Local(paths) => Client::connect(paths)?.call(method, params),
            Core::Remote(link) => {
                let v = serde_json::to_value(params).map_err(|e| usage_error(e.to_string()))?;
                let out = link.call(method, v)?;
                serde_json::from_value(out).map_err(|e| RpcError {
                    code: codes::INTERNAL.into(),
                    message: format!("the relay's answer is not what was expected: {e}"),
                    data: None,
                })
            }
        }
    }

    /// What this browser's session handles end with (`@r_…`), none for local.
    pub fn suffix(&self) -> Option<String> {
        match self {
            Core::Local(_) => None,
            Core::Remote(l) => l.suffix(),
        }
    }
}

/// A session handle from the command line, or a usage error.
pub fn handle(text: &str) -> Result<Handle, RpcError> {
    client::parse_handle(text).map_err(usage_error)
}

/// The core API for `--browser` (and a session handle's `@…`, which must agree with it).
pub fn core_for(paths: &Paths, browser: Option<&str>, at: Option<&str>) -> Result<Core, RpcError> {
    let flag = match browser {
        Some(b) => Some(client::parse_browser(b).map_err(usage_error)?),
        None => None,
    };
    let (target, from_handle) = match (at, &flag) {
        (Some(a), _) if a.starts_with("ssh-") => (Target::Ssh(a.to_owned()), true),
        (Some(a), _) => (Target::Relay(a.to_owned()), true),
        (None, Some(t)) => (t.clone(), false),
        (None, None) => (Target::Local, false),
    };
    match target {
        Target::Local => Ok(Core::Local(paths.clone())),
        Target::Ssh(s) => ssh_core(paths, &s, flag.as_ref()),
        Target::Relay(spec) => {
            let store = default_store();
            let mut tell = |n: &[String]| crate::remote::tell(n);
            let core = RemoteCore::connect(&paths.home, &*store, &spec, false, &mut tell)?;
            if from_handle {
                match &flag {
                    None => {}
                    Some(Target::Relay(f)) => {
                        let want = client::resolve_relay(core.verified(), f)?;
                        if want != core.relay {
                            return Err(usage_error(format!(
                                "--browser {f} is not the browser of that session ({})",
                                core.relay
                            )));
                        }
                    }
                    Some(_) => return Err(usage_error(
                        "--browser does not agree with the session handle, which names its browser",
                    )),
                }
            }
            Ok(Core::Remote(Box::new(core)))
        }
    }
}

/// `--browser ssh://…` (task 13).
fn ssh_core(_paths: &Paths, _spec: &str, _flag: Option<&Target>) -> Result<Core, RpcError> {
    Err(usage_error("ssh:// browsers are not available yet"))
}
