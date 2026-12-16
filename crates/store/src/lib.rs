use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use rusqlite::{Connection, OptionalExtension};

pub const DEFAULT_DB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../state/fetih.db");

pub fn hash_password(password: &str) -> Result<String> {
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .to_string())
}

fn verifies(hash: &str, password: &str) -> Result<bool> {
    let hash = PasswordHash::new(hash).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &hash)
        .is_ok())
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let c = connect(path)?;
    c.pragma_update(None, "journal_mode", "wal")?;
    c.pragma_update(None, "synchronous", "NORMAL")?;
    c.execute_batch(
            "CREATE TABLE IF NOT EXISTS account (
                id INTEGER PRIMARY KEY,
                email TEXT NOT NULL UNIQUE COLLATE NOCASE,
                password TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS session (
                token TEXT PRIMARY KEY,
                account INTEGER NOT NULL REFERENCES account(id),
                expires INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS hero (
                name TEXT PRIMARY KEY COLLATE NOCASE,
                account INTEGER NOT NULL REFERENCES account(id),
                profession INTEGER NOT NULL,
                level INTEGER NOT NULL,
                exp INTEGER NOT NULL,
                map TEXT NOT NULL,
                x INTEGER NOT NULL,
                y INTEGER NOT NULL,
                hp INTEGER NOT NULL,
                mp INTEGER NOT NULL,
                silver INTEGER NOT NULL DEFAULT 0,
                died_at INTEGER NOT NULL DEFAULT 0,
                shackled_until INTEGER NOT NULL DEFAULT 0,
                protected_until INTEGER NOT NULL DEFAULT 0,
                pk_points INTEGER NOT NULL DEFAULT 0,
                -- net::PkMode's number: 0 PK, 1 peace, 2 team, 3 capture.
                pk_mode INTEGER NOT NULL DEFAULT 3,
                -- net::Role's number: 0 banned, 1 player, 2 verified, 3 moderator, 4 game master, 5 admin.
                role INTEGER NOT NULL DEFAULT 1,
                -- The skills it knows: magic type:level[:experience], comma separated.
                skills TEXT NOT NULL DEFAULT '',
                -- Whether it wears the alternate set: worn slots past net::WORN_SLOTS.
                alt_on INTEGER NOT NULL DEFAULT 0,
                -- Its subclasses: key:level, comma separated.
                subclasses TEXT NOT NULL DEFAULT '',
                bank BLOB,
                study INTEGER NOT NULL DEFAULT 0,
                created INTEGER NOT NULL DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS item (
                hero TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
                worn INTEGER NOT NULL,
                slot INTEGER NOT NULL,
                type INTEGER NOT NULL,
                amount INTEGER NOT NULL,
                PRIMARY KEY (hero, worn, slot)
            );
            CREATE INDEX IF NOT EXISTS hero_account ON hero(account);
            CREATE TABLE IF NOT EXISTS game_status (
                id INTEGER PRIMARY KEY CHECK(id=1),
                online INTEGER NOT NULL,
                updated INTEGER NOT NULL
            )",
        )?;
    Ok(c)
}

pub fn connect(path: &Path) -> Result<Connection> {
    let c = Connection::open(path)?;
    c.pragma_update(None, "foreign_keys", true)?;
    c.busy_timeout(Duration::from_secs(5))?;
    Ok(c)
}

pub fn authenticate(c: &Connection, email: &str, password: &str) -> Result<Option<i64>> {
    let row = c
        .query_row(
            "SELECT id, password FROM account WHERE email = ?1",
            [email],
            |r| Ok((r.get(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    if let Some((id, hash)) = row
        && verifies(&hash, password)?
    {
        return Ok(Some(id));
    }
    Ok(None)
}
