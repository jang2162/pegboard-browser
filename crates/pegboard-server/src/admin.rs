//! Administration (the server's shell is where trust starts, design K6).

use crate::App;

/// A bootstrap code's stored form.
pub fn code_hash(code: &str) -> [u8; 32] {
    pegboard_tunnel::sha256(code.as_bytes())
}

/// A new bootstrap code: 128 bits as 26 lowercase base32 characters.
pub fn new_code() -> String {
    data_encoding::BASE32_NOPAD
        .encode(&crate::random::<16>())
        .to_ascii_lowercase()
}

/// Adds an account; returns its bootstrap code (shown once, kept as a hash).
pub fn account_add(app: &App, name: &str) -> Result<String, String> {
    check_account_name(name)?;
    let now = app.clock.unix();
    let code = new_code();
    let s = app.store.lock().unwrap();
    if s.account_by_name(name)
        .map_err(|e| e.to_string())?
        .is_some()
    {
        return Err(format!("there is an account called {name} already"));
    }
    s.account_add(name, now, &code_hash(&code), now + crate::BOOTSTRAP_SECS)
        .map_err(|e| e.to_string())?;
    drop(s);
    app.audit(
        None,
        None,
        "admin",
        "account.add",
        serde_json::json!({ "name": name }),
    );
    Ok(code)
}

/// An account name: 1 to 40 of `a-z 0-9 - _ .`.
pub fn check_account_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 40
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
    {
        return Err("an account name is 1 to 40 of a-z, 0-9, -, _ and .".into());
    }
    Ok(())
}

/// A new bootstrap code for an account that has no log yet.
pub fn account_bootstrap(app: &App, name: &str) -> Result<String, String> {
    let now = app.clock.unix();
    let code = new_code();
    let s = app.store.lock().unwrap();
    let a = s
        .account_by_name(name)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no account called {name}"))?;
    if !s.log(a.id, None).map_err(|e| e.to_string())?.is_empty() {
        return Err(format!(
            "{name} has a log already; to start it again, `account reset {name}` first"
        ));
    }
    s.set_bootstrap(
        a.id,
        Some(&code_hash(&code)),
        Some(now + crate::BOOTSTRAP_SECS),
    )
    .map_err(|e| e.to_string())?;
    drop(s);
    app.audit(
        Some(a.id),
        None,
        "admin",
        "account.bootstrap",
        serde_json::json!({}),
    );
    Ok(code)
}

pub fn account_remove(app: &App, name: &str) -> Result<(), String> {
    let s = app.store.lock().unwrap();
    let a = s
        .account_by_name(name)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no account called {name}"))?;
    s.account_remove(a.id).map_err(|e| e.to_string())?;
    drop(s);
    app.forget_state(a.id);
    app.audit(
        None,
        None,
        "admin",
        "account.remove",
        serde_json::json!({ "name": name }),
    );
    Ok(())
}

pub fn account_reset(app: &App, name: &str) -> Result<(), String> {
    let mut s = app.store.lock().unwrap();
    let a = s
        .account_by_name(name)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no account called {name}"))?;
    s.account_reset(a.id).map_err(|e| e.to_string())?;
    drop(s);
    app.forget_state(a.id);
    app.audit(
        Some(a.id),
        None,
        "admin",
        "account.reset",
        serde_json::json!({}),
    );
    Ok(())
}

/// Verifies every account's log from its root; one line per problem.
pub fn check(app: &App) -> Result<Vec<String>, String> {
    let accounts = app
        .store
        .lock()
        .unwrap()
        .accounts()
        .map_err(|e| e.to_string())?;
    let mut problems = Vec::new();
    for a in accounts {
        let entries = app
            .store
            .lock()
            .unwrap()
            .log(a.id, None)
            .map_err(|e| e.to_string())?;
        let Some(first) = entries.first() else {
            continue;
        };
        let r = pegboard_tunnel::log::claimed_root(first)
            .and_then(|root| pegboard_tunnel::log::replay(&root, &entries));
        match r {
            Ok(st) if Some(&st.account) == a.account_id.as_ref() => {}
            Ok(_) => problems.push(format!("{}: the log's account ID does not match", a.name)),
            Err(e) => problems.push(format!("{}: {e}", a.name)),
        }
    }
    Ok(problems)
}
