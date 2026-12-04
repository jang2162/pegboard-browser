//! The core API of an MCP server that may drive several browsers (design K13):
//! `pegboard mcp --browser local,office-mac`. A session's calls go to the browser that made
//! it; `session.create` and `browser.status` go to the one the tool names (default: the
//! first of the list). Only browsers a person listed can be reached.

use super::Core;
use pegboard_core::paths::Paths;
use pegboard_protocol::{codes, RpcError, SessionId};
use pegboard_remote::client::{self, CoreLink, RemoteCore, Target};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Which browser each session this server knows is on.
pub type Routes = Arc<Mutex<HashMap<SessionId, usize>>>;

/// A relay's core API for the MCP server: connected on first use, its stream kept while
/// used, the browser started once.
pub struct RelayCore {
    paths: Paths,
    spec: String,
    core: Option<RemoteCore>,
    started: bool,
}

impl RelayCore {
    pub fn new(paths: Paths, spec: &str) -> RelayCore {
        RelayCore {
            paths,
            spec: spec.to_owned(),
            core: None,
            started: false,
        }
    }

    fn connected(&mut self) -> Result<&mut RemoteCore, RpcError> {
        if self.core.is_none() {
            let store = pegboard_remote::keystore::default_store();
            let mut tell = |n: &[String]| {
                for line in n {
                    eprintln!("pegboard mcp: account: {line}");
                }
            };
            self.core = Some(RemoteCore::connect(
                &self.paths.home,
                &*store,
                &self.spec,
                true,
                &mut tell,
            )?);
        }
        Ok(self.core.as_mut().expect("connected"))
    }
}

impl Core for RelayCore {
    fn ensure_running(&mut self) -> Result<(), String> {
        if self.started {
            return Ok(());
        }
        let c = self
            .connected()
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        c.call("browser.start", json!({}))
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        self.started = true;
        Ok(())
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let r = self.connected()?.call(method, params);
        if matches!(&r, Err(e) if e.code == codes::NOT_RUNNING) {
            self.started = false;
        }
        r
    }

    fn relay_id(&mut self) -> Option<String> {
        self.connected().ok().and_then(|c| c.suffix())
    }

    fn files_dir(&self, _id: &SessionId) -> std::path::PathBuf {
        // A remote session's files are on the relay's machine: read with files.get.
        std::path::PathBuf::from("/nonexistent/pegboard-remote-session")
    }
}

pub struct MultiCore {
    names: Vec<String>,
    cores: Vec<Box<dyn Core>>,
    remote: Vec<bool>,
    routes: Routes,
    /// Remote handles adopted from `PEGBOARD_SESSION`, by the browser part of the handle.
    adopted_at: HashMap<SessionId, String>,
    chosen: Option<usize>,
}

fn not_listed(name: &str, names: &[String]) -> RpcError {
    RpcError {
        code: codes::INVALID_PARAMS.into(),
        message: format!(
            "browser {} is not one this server may use ({}); a person chooses them with pegboard mcp --browser",
            super::shown(name),
            names.join(", ")
        ),
        data: None,
    }
}

impl MultiCore {
    /// `names` as given to `--browser` (checked), with a core for each.
    pub fn new(names: Vec<String>, cores: Vec<Box<dyn Core>>, routes: Routes) -> MultiCore {
        let remote = names
            .iter()
            .map(|n| !matches!(client::parse_browser(n), Ok(Target::Local)))
            .collect();
        MultiCore {
            names,
            cores,
            remote,
            routes,
            adopted_at: HashMap::new(),
            chosen: None,
        }
    }

    pub fn adopt_remote(&mut self, id: SessionId, at: String) {
        self.adopted_at.insert(id, at);
    }

    fn index_of(&self, name: Option<&str>) -> Result<usize, RpcError> {
        match name {
            None => Ok(0),
            Some(n) => self
                .names
                .iter()
                .position(|x| x == n)
                .ok_or_else(|| not_listed(n, &self.names)),
        }
    }

    /// The browser a session is on: the one that made it, or for an adopted remote handle
    /// the relay its handle names; else the first local one.
    fn route(&mut self, id: &SessionId) -> usize {
        if let Some(i) = self.routes.lock().unwrap().get(id) {
            return *i;
        }
        if let Some(at) = self.adopted_at.get(id).cloned() {
            for i in 0..self.cores.len() {
                if self.remote[i]
                    && (self.names[i] == at
                        || self.cores[i].relay_id().as_deref() == Some(at.as_str()))
                {
                    return i;
                }
            }
        }
        self.remote.iter().position(|r| !r).unwrap_or(0)
    }

    fn local(&self) -> Option<usize> {
        self.remote.iter().position(|r| !r)
    }
}

impl Core for MultiCore {
    fn ensure_running(&mut self) -> Result<(), String> {
        // The local browser starts with the server (as before); a relay's when first used.
        match self.local() {
            Some(i) => self.cores[i].ensure_running(),
            None => Ok(()),
        }
    }

    fn choose(&mut self, browser: Option<&str>) -> Result<(), RpcError> {
        let i = self.index_of(browser)?;
        if self.remote[i] {
            self.cores[i].ensure_running().map_err(|m| RpcError {
                code: codes::NOT_RUNNING.into(),
                message: m,
                data: None,
            })?;
        }
        self.chosen = Some(i);
        Ok(())
    }

    fn remote_of(&self, id: &SessionId) -> bool {
        let i = self.routes.lock().unwrap().get(id).copied();
        i.is_some_and(|i| self.remote[i]) || self.adopted_at.contains_key(id)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        match method {
            "session.create" => {
                let i = self.chosen.take().unwrap_or(0);
                let r = self.cores[i].call(method, params)?;
                if let Some(id) = r["id"].as_str().and_then(SessionId::parse) {
                    self.routes.lock().unwrap().insert(id, i);
                }
                Ok(r)
            }
            "browser.status" => {
                let i = self.chosen.take().unwrap_or(0);
                self.cores[i].call(method, params)
            }
            // Every browser's list, as one.
            "session.list" => {
                let mut all = Vec::new();
                for i in 0..self.cores.len() {
                    match self.cores[i].call(method, params.clone()) {
                        Ok(Value::Array(a)) => {
                            for s in &a {
                                if let Some(id) = s["id"].as_str().and_then(SessionId::parse) {
                                    self.routes.lock().unwrap().entry(id).or_insert(i);
                                }
                            }
                            all.extend(a);
                        }
                        Ok(_) => {}
                        Err(e) if !self.remote[i] => return Err(e),
                        Err(_) => {}
                    }
                }
                Ok(Value::Array(all))
            }
            _ => {
                let i = match params
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .and_then(SessionId::parse)
                {
                    Some(id) => self.route(&id),
                    None => self.local().unwrap_or(0),
                };
                self.cores[i].call(method, params)
            }
        }
    }

    fn files_dir(&self, id: &SessionId) -> std::path::PathBuf {
        let i = self
            .routes
            .lock()
            .unwrap()
            .get(id)
            .copied()
            .or(self.local())
            .unwrap_or(0);
        self.cores[i].files_dir(id)
    }
}
