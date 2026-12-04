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
