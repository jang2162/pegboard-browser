//! The server's SQLite store (phase 4 design, "서버"): accounts, the account logs, a member cache
//! that the logs can always rebuild, token hashes, relay presence and the audit trail. One
//! connection, WAL, `user_version` for the schema. Every query that reads an account's data
//! names that account.

use pegboard_tunnel::log::{SignedEntry, State};
use pegboard_tunnel::{AccountId, Kind, MemberId};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub type Result<T> = std::result::Result<T, rusqlite::Error>;
/// Any SQLite value (for tests that read whole tables).
pub use rusqlite::types::{ToSql, Value};

/// The schema version this build writes.
pub const SCHEMA: i64 = 3;

/// Schema 3 (phase 5): the sealed blob the last `settings.set` names, one per account
/// (design S5). The server cannot read it; the log says which one is current.
const SCHEMA_V3: &str = "
CREATE TABLE IF NOT EXISTS blobs(
  account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  hash BLOB NOT NULL,
  blob BLOB NOT NULL,
  PRIMARY KEY(account, kind)
);
";

/// Schema 2 (phase 5): the log rules each member reports it runs (design S3).
const SCHEMA_V2: &str = "
CREATE TABLE IF NOT EXISTS features(
  account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  member TEXT NOT NULL,
  log_features INTEGER NOT NULL,
  reported_at INTEGER NOT NULL,
  PRIMARY KEY(account, member)
);
";

const SCHEMA_V1: &str = "
CREATE TABLE accounts(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE,
  account_id TEXT UNIQUE,
  created_at INTEGER NOT NULL,
  bootstrap_hash BLOB UNIQUE,
  bootstrap_expires INTEGER
);
CREATE TABLE log(
  account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  seq INTEGER NOT NULL,
  hash BLOB NOT NULL,
  entry BLOB NOT NULL,
  sig BLOB NOT NULL,
  PRIMARY KEY(account, seq)
);
CREATE TABLE members(
  account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  id TEXT NOT NULL,
  kind TEXT NOT NULL,
  ed25519 BLOB NOT NULL,
  removed_seq INTEGER,
  PRIMARY KEY(account, id)
);
CREATE UNIQUE INDEX members_by_id ON members(id);
CREATE TABLE tokens(
  hash BLOB PRIMARY KEY,
  account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  member TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE INDEX tokens_by_member ON tokens(account, member);
CREATE TABLE presence(
  account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  relay TEXT NOT NULL,
  last_seen INTEGER NOT NULL,
  version TEXT NOT NULL,
  os TEXT NOT NULL,
  PRIMARY KEY(account, relay)
);
CREATE TABLE audit(
  ts INTEGER NOT NULL,
  account INTEGER,
  member TEXT,
  ip TEXT NOT NULL,
  event TEXT NOT NULL,
  detail TEXT NOT NULL
);
CREATE INDEX audit_by_ts ON audit(ts);
";

/// A member's account, kind, Ed25519 key and whether it is alive.
pub type MemberRow = (i64, Kind, [u8; 32], bool);

/// An account row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub account_id: Option<AccountId>,
    pub created_at: i64,
    pub bootstrap_pending: bool,
}

/// A relay's last status as the server saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceRow {
    pub relay: MemberId,
    pub last_seen: i64,
    pub version: String,
    pub os: String,
}

/// An audit row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditRow {
    pub ts: i64,
    pub account: Option<String>,
    pub member: Option<String>,
    pub ip: String,
    pub event: String,
    pub detail: String,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (or creates) the store in `dir` (`pegboard.sqlite3`, 0600).
    pub fn open(dir: &Path) -> Result<Store> {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let _ = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir);
        let path = dir.join("pegboard.sqlite3");
        let conn = Connection::open(&path)?;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        Self::init(conn)
    }

    /// An in-memory store (tests).
    pub fn memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let v: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if v == 0 {
            conn.execute_batch(SCHEMA_V1)?;
            conn.execute_batch(SCHEMA_V2)?;
            conn.execute_batch(SCHEMA_V3)?;
            conn.pragma_update(None, "user_version", SCHEMA)?;
        } else if v < SCHEMA {
            // In one transaction with the version, so a stop halfway leaves the old schema.
            let v2 = if v < 2 { SCHEMA_V2 } else { "" };
            conn.execute_batch(&format!(
                "BEGIN; {v2} {SCHEMA_V3} PRAGMA user_version = {SCHEMA}; COMMIT;"
            ))?;
        } else if v > SCHEMA {
            return Err(rusqlite::Error::InvalidParameterName(format!(
                "the store's schema {v} is newer than this server ({SCHEMA})"
            )));
        }
        Ok(Store { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    // ---- accounts ----

    pub fn account_add(
        &self,
        name: &str,
        now: i64,
        code_hash: &[u8; 32],
        expires: i64,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO accounts(name, created_at, bootstrap_hash, bootstrap_expires) VALUES(?1, ?2, ?3, ?4)",
            params![name, now, &code_hash[..], expires],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    fn account_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
        let aid: Option<String> = r.get(2)?;
        Ok(Account {
            id: r.get(0)?,
            name: r.get(1)?,
            account_id: aid.and_then(|s| AccountId::parse(&s)),
            created_at: r.get(3)?,
            bootstrap_pending: r.get::<_, Option<Vec<u8>>>(4)?.is_some(),
        })
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut st = self.conn.prepare(
            "SELECT id, name, account_id, created_at, bootstrap_hash FROM accounts ORDER BY name",
        )?;
        let rows = st.query_map([], Self::account_row)?;
        rows.collect()
    }

    pub fn account_by_name(&self, name: &str) -> Result<Option<Account>> {
        self.conn
            .query_row(
                "SELECT id, name, account_id, created_at, bootstrap_hash FROM accounts WHERE name = ?1",
                [name],
                Self::account_row,
            )
            .optional()
    }

    pub fn account(&self, id: i64) -> Result<Option<Account>> {
        self.conn
            .query_row(
                "SELECT id, name, account_id, created_at, bootstrap_hash FROM accounts WHERE id = ?1",
                [id],
                Self::account_row,
            )
            .optional()
    }

    /// The account a live bootstrap code (by its hash) belongs to.
    pub fn bootstrap_account(&self, code_hash: &[u8; 32], now: i64) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT id FROM accounts WHERE bootstrap_hash = ?1 AND bootstrap_expires > ?2",
                params![&code_hash[..], now],
                |r| r.get(0),
            )
            .optional()
    }

    pub fn set_bootstrap(
        &self,
        account: i64,
        code_hash: Option<&[u8; 32]>,
        expires: Option<i64>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE accounts SET bootstrap_hash = ?2, bootstrap_expires = ?3 WHERE id = ?1",
            params![account, code_hash.map(|h| h.to_vec()), expires],
        )?;
        Ok(())
    }

    /// Deletes an account and everything of it.
    pub fn account_remove(&self, account: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM accounts WHERE id = ?1", [account])?;
        Ok(())
    }

    /// Forgets an account's log, members, tokens and presence (keeps the account).
    pub fn account_reset(&mut self, account: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        for t in ["log", "members", "tokens", "presence", "features", "blobs"] {
            tx.execute(&format!("DELETE FROM {t} WHERE account = ?1"), [account])?;
        }
        tx.execute(
            "UPDATE accounts SET account_id = NULL, bootstrap_hash = NULL, bootstrap_expires = NULL WHERE id = ?1",
            [account],
        )?;
        tx.commit()
    }

    // ---- the log ----

    /// Stores the first entry, the account ID and the members, and spends the bootstrap code,
    /// in one transaction. Fails if the account has a log already.
    pub fn bootstrap(&mut self, account: i64, entry: &SignedEntry, st: &State) -> Result<bool> {
        let tx = self.conn.transaction()?;
        let n: i64 = tx.query_row(
            "SELECT COUNT(*) FROM log WHERE account = ?1",
            [account],
            |r| r.get(0),
        )?;
        if n > 0 {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO log(account, seq, hash, entry, sig) VALUES(?1, 0, ?2, ?3, ?4)",
            params![account, &entry.hash()[..], &entry.entry, &entry.sig[..]],
        )?;
        tx.execute(
            "UPDATE accounts SET account_id = ?2, bootstrap_hash = NULL, bootstrap_expires = NULL WHERE id = ?1",
            params![account, st.account.as_str()],
        )?;
        Self::write_members(&tx, account, st)?;
        tx.commit()?;
        Ok(true)
    }

    /// Appends the next entry and refreshes the member cache, in one transaction.
    pub fn append(&mut self, account: i64, entry: &SignedEntry, st: &State) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO log(account, seq, hash, entry, sig) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                account,
                st.head.seq as i64,
                &entry.hash()[..],
                &entry.entry,
                &entry.sig[..]
            ],
        )?;
        Self::write_members(&tx, account, st)?;
        tx.commit()
    }

    fn write_members(tx: &rusqlite::Transaction<'_>, account: i64, st: &State) -> Result<()> {
        for m in st.members() {
            tx.execute(
                "INSERT INTO members(account, id, kind, ed25519, removed_seq) VALUES(?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(account, id) DO UPDATE SET removed_seq = excluded.removed_seq",
                params![
                    account,
                    m.id.as_str(),
                    m.kind.as_str(),
                    &m.keys.ed25519[..],
                    if m.alive { None } else { Some(st.head.seq as i64) }
                ],
            )?;
        }
        Ok(())
    }

    /// The entries of an account's log after `after` (all when `None`), in order.
    pub fn log(&self, account: i64, after: Option<u64>) -> Result<Vec<SignedEntry>> {
        let after = after.map(|a| a as i64).unwrap_or(-1);
        let mut st = self
            .conn
            .prepare("SELECT entry, sig FROM log WHERE account = ?1 AND seq > ?2 ORDER BY seq")?;
        let rows = st.query_map(params![account, after], |r| {
            let entry: Vec<u8> = r.get(0)?;
            let sig: Vec<u8> = r.get(1)?;
            Ok((entry, sig))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (entry, sig) = row?;
            let sig: [u8; 64] = sig.try_into().map_err(|_| {
                rusqlite::Error::InvalidColumnType(1, "sig".into(), rusqlite::types::Type::Blob)
            })?;
            out.push(SignedEntry { entry, sig });
        }
        Ok(out)
    }

    /// Whether a member ID is a member of any account (IDs are unique on a server).
    pub fn member_exists(&self, id: &MemberId) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM members WHERE id = ?1", [id.as_str()], |_| {
                Ok(())
            })
            .optional()?
            .is_some())
    }

    /// An alive member's account and Ed25519 key.
    pub fn alive_member(&self, id: &MemberId) -> Result<Option<(i64, Kind, [u8; 32])>> {
        let row: Option<(i64, String, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT account, kind, ed25519 FROM members WHERE id = ?1 AND removed_seq IS NULL",
                [id.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(row.and_then(|(a, k, e)| {
            let kind = match k.as_str() {
                "device" => Kind::Device,
                "relay" => Kind::Relay,
                _ => return None,
            };
            Some((a, kind, e.try_into().ok()?))
        }))
    }

    /// A member's account, kind, Ed25519 key and whether it is alive (removed members too).
    pub fn member_any(&self, id: &MemberId) -> Result<Option<MemberRow>> {
        let row: Option<(i64, String, Vec<u8>, Option<i64>)> = self
            .conn
            .query_row(
                "SELECT account, kind, ed25519, removed_seq FROM members WHERE id = ?1",
                [id.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        Ok(row.and_then(|(a, k, e, removed)| {
            let kind = match k.as_str() {
                "device" => Kind::Device,
                "relay" => Kind::Relay,
                _ => return None,
            };
            Some((a, kind, e.try_into().ok()?, removed.is_none()))
        }))
    }

    // ---- tokens ----

    pub fn token_add(
        &self,
        hash: &[u8; 32],
        account: i64,
        member: &MemberId,
        expires: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO tokens(hash, account, member, expires_at) VALUES(?1, ?2, ?3, ?4)",
            params![&hash[..], account, member.as_str(), expires],
        )?;
        Ok(())
    }

    /// The account and member of a live token (by its hash).
    pub fn token(&self, hash: &[u8; 32], now: i64) -> Result<Option<(i64, MemberId)>> {
        let row: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT account, member FROM tokens WHERE hash = ?1 AND expires_at > ?2",
                params![&hash[..], now],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.and_then(|(a, m)| Some((a, MemberId::parse(&m)?))))
    }

    pub fn tokens_drop_member(&self, account: i64, member: &MemberId) -> Result<usize> {
        self.conn.execute(
            "DELETE FROM tokens WHERE account = ?1 AND member = ?2",
            params![account, member.as_str()],
        )
    }

    pub fn tokens_purge(&self, now: i64) -> Result<usize> {
        self.conn
            .execute("DELETE FROM tokens WHERE expires_at <= ?1", [now])
    }

    // ---- presence ----

    pub fn presence_set(
        &self,
        account: i64,
        relay: &MemberId,
        now: i64,
        version: &str,
        os: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO presence(account, relay, last_seen, version, os) VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(account, relay) DO UPDATE SET last_seen = excluded.last_seen,
               version = excluded.version, os = excluded.os",
            params![account, relay.as_str(), now, version, os],
        )?;
        Ok(())
    }

    pub fn presence_seen(&self, account: i64, relay: &MemberId, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE presence SET last_seen = ?3 WHERE account = ?1 AND relay = ?2",
            params![account, relay.as_str(), now],
        )?;
        Ok(())
    }

    pub fn presence(&self, account: i64) -> Result<Vec<PresenceRow>> {
        let mut st = self.conn.prepare(
            "SELECT relay, last_seen, version, os FROM presence WHERE account = ?1 ORDER BY relay",
        )?;
        let rows = st.query_map([account], |r| {
            Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (relay, last_seen, version, os) = row?;
            if let Some(relay) = MemberId::parse(&relay) {
                out.push(PresenceRow {
                    relay,
                    last_seen,
                    version,
                    os,
                });
            }
        }
        Ok(out)
    }

    // ---- features ----

    pub fn features_set(
        &self,
        account: i64,
        member: &MemberId,
        log_features: u32,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO features(account, member, log_features, reported_at) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(account, member) DO UPDATE SET log_features = excluded.log_features,
               reported_at = excluded.reported_at",
            params![account, member.as_str(), log_features, now],
        )?;
        Ok(())
    }

    /// What each member of `account` last reported: (member, log features, reported at).
    pub fn features(&self, account: i64) -> Result<Vec<(MemberId, u32, i64)>> {
        let mut st = self.conn.prepare(
            "SELECT member, log_features, reported_at FROM features WHERE account = ?1 ORDER BY member",
        )?;
        let rows = st.query_map([account], |r| {
            Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (m, f, at) = row?;
            if let Some(m) = MemberId::parse(&m) {
                out.push((m, f, at));
            }
        }
        Ok(out)
    }

    // ---- blobs ----

    /// Keeps `blob` as the account's `kind` blob (replacing the one before).
    pub fn blob_put(&self, account: i64, kind: &str, hash: &[u8; 32], blob: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT INTO blobs(account, kind, hash, blob) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(account, kind) DO UPDATE SET hash = excluded.hash, blob = excluded.blob",
            params![account, kind, &hash[..], blob],
        )?;
        Ok(())
    }

    /// The account's `kind` blob and its SHA-256.
    pub fn blob_get(&self, account: i64, kind: &str) -> Result<Option<([u8; 32], Vec<u8>)>> {
        self.conn
            .query_row(
                "SELECT hash, blob FROM blobs WHERE account = ?1 AND kind = ?2",
                params![account, kind],
                |r| {
                    let h: Vec<u8> = r.get(0)?;
                    Ok((h, r.get::<_, Vec<u8>>(1)?))
                },
            )
            .optional()
            .map(|o| o.and_then(|(h, b)| Some((<[u8; 32]>::try_from(h.as_slice()).ok()?, b))))
    }

    // ---- audit ----

    pub fn audit(
        &self,
        ts: i64,
        account: Option<i64>,
        member: Option<&str>,
        ip: &str,
        event: &str,
        detail: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO audit(ts, account, member, ip, event, detail) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![ts, account, member, ip, event, detail],
        )?;
        Ok(())
    }

    pub fn audit_purge(&self, before: i64) -> Result<usize> {
        self.conn
            .execute("DELETE FROM audit WHERE ts < ?1", [before])
    }

    /// Audit rows since `since`, optionally of one account (by its name).
    pub fn audit_rows(&self, account: Option<i64>, since: i64) -> Result<Vec<AuditRow>> {
        let mut st = self.conn.prepare(
            "SELECT a.ts, acc.name, a.member, a.ip, a.event, a.detail FROM audit a
             LEFT JOIN accounts acc ON acc.id = a.account
             WHERE a.ts >= ?1 AND (?2 IS NULL OR a.account = ?2) ORDER BY a.ts, a.rowid",
        )?;
        let rows = st.query_map(params![since, account], |r| {
            Ok(AuditRow {
                ts: r.get(0)?,
                account: r.get(1)?,
                member: r.get(2)?,
                ip: r.get(3)?,
                event: r.get(4)?,
                detail: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    /// A consistent copy of the store in `path` (SQLite's online backup).
    pub fn backup(&self, path: &Path) -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let mut dst = Connection::open(path)?;
        {
            let b = rusqlite::backup::Backup::new(&self.conn, &mut dst)?;
            b.run_to_completion(256, std::time::Duration::from_millis(5), None)?;
        }
        drop(dst);
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        Ok(())
    }
}
