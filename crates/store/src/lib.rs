use std::path::Path;
use std::time::Duration;

use anyhow::{Result, bail};
use argon2::Argon2;
use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use net::Role;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

pub const DEFAULT_DB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../state/fetih.db");

/// Bumped on each change to the tables below; an older file is refused, not migrated.
const SCHEMA: i64 = 14;

/// How long a website login lasts, in seconds: one the browser forgets when closed, and one
/// it is asked to remember.
pub const SESSION_LIFE: i64 = 24 * 60 * 60;
pub const REMEMBERED_LIFE: i64 = 90 * 24 * 60 * 60;

/// How long the game client has to use a ticket from the website, in seconds.
const TICKET_LIFE: i64 = 60;

/// A subclass no longer in the data is gone.
pub fn subclasses(list: &str, study: u64) -> net::Subclasses {
    let joined: Vec<net::Subclass> = list
        .split(',')
        .filter_map(|entry| {
            let mut parts = entry.split(':');
            let key = parts.next()?;
            data::get().subclass(key)?;
            Some(net::Subclass {
                key: key.into(),
                level: parts.next()?.parse().ok()?,
            })
        })
        .collect();
    net::Subclasses { joined, study }
}

pub fn item_id(id: u32) -> u32 {
    // Normal gear once came in three numbers, ending in 3, 4 and 5.
    let normal = id / 10 * 10 + 3;
    if matches!(id % 10, 4 | 5)
        && data::get().item(id).is_none()
        && data::get().item(normal).is_some()
    {
        normal
    } else {
        id
    }
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let c = connect(path)?;
    c.pragma_update(None, "journal_mode", "wal")?;
    c.pragma_update(None, "synchronous", "NORMAL")?;
    let version: i64 = c.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let tables: i64 = c.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
    if version != SCHEMA && tables > 0 {
        bail!(
            "{} has schema {version}, not {SCHEMA}: delete it to start again",
            path.display()
        );
    }
    c.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS account (
            id INTEGER PRIMARY KEY,
            email TEXT NOT NULL UNIQUE COLLATE NOCASE,
            password TEXT NOT NULL,
            -- net::Role's number: 0 banned, 1 player, 2 verified, 3 moderator, 4 game master.
            role INTEGER NOT NULL DEFAULT 1
        );
        -- Website logins and game tickets, kept by their tokens' SHA-256.
        CREATE TABLE IF NOT EXISTS session (
            digest TEXT PRIMARY KEY,
            account INTEGER NOT NULL REFERENCES account(id),
            expires INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS ticket (
            digest TEXT PRIMARY KEY,
            account INTEGER NOT NULL REFERENCES account(id),
            expires INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS hero (
            name TEXT PRIMARY KEY COLLATE NOCASE,
            account INTEGER NOT NULL REFERENCES account(id),
            profession INTEGER NOT NULL,
            -- rules::hero::Look's body: 1 small and 2 big woman, 3 small and 4 big man.
            body INTEGER NOT NULL DEFAULT 3,
            -- Client playerface ID; 0 means default for body (201 woman, 1 man).
            face INTEGER NOT NULL DEFAULT 0,
            -- Hair style (color * 100 + style); 0 means rules::hero::HAIR (321).
            hair INTEGER NOT NULL DEFAULT 0,
            spouse TEXT NOT NULL DEFAULT '',
            level INTEGER NOT NULL,
            exp INTEGER NOT NULL,
            map TEXT NOT NULL,
            x INTEGER NOT NULL,
            y INTEGER NOT NULL,
            hp INTEGER NOT NULL,
            mp INTEGER NOT NULL,
            silver INTEGER NOT NULL DEFAULT 0,
            donated INTEGER NOT NULL DEFAULT 0,
            -- The day it last sent its free flower or kiss, counted as `present.day` is.
            gift_day INTEGER NOT NULL DEFAULT 0,
            died_at INTEGER NOT NULL DEFAULT 0,
            shackled_until INTEGER NOT NULL DEFAULT 0,
            protected_until INTEGER NOT NULL DEFAULT 0,
            pk_points INTEGER NOT NULL DEFAULT 0,
            -- net::PkMode's number: 0 PK, 1 peace, 2 team, 3 capture.
            pk_mode INTEGER NOT NULL DEFAULT 3,
            -- The skills it knows: magic type:level, comma separated.
            skills TEXT NOT NULL DEFAULT '',
            -- What it holds of the passive tree: node key:rank, comma separated.
            tree TEXT NOT NULL DEFAULT '',
            -- Whether it wears the alternate set: worn slots past net::WORN_SLOTS.
            alt_on INTEGER NOT NULL DEFAULT 0,
            -- Its subclasses: key:level, comma separated.
            subclasses TEXT NOT NULL DEFAULT '',
            bank BLOB,
            last_booth BLOB,
            study INTEGER NOT NULL DEFAULT 0,
            -- Which of the hero select screen's platforms it stands on, from the left.
            platform INTEGER NOT NULL DEFAULT 0,
            created INTEGER NOT NULL DEFAULT (unixepoch())
        );
        CREATE TABLE IF NOT EXISTS item (
            hero TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
            worn INTEGER NOT NULL,
            slot INTEGER NOT NULL,
            type INTEGER NOT NULL,
            amount INTEGER NOT NULL,
            bless INTEGER NOT NULL DEFAULT 0,
            col INTEGER NOT NULL DEFAULT 0,
            row INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (hero, worn, slot)
        );
        CREATE INDEX IF NOT EXISTS hero_account ON hero(account);
        CREATE TABLE IF NOT EXISTS game_status (
            id INTEGER PRIMARY KEY CHECK(id=1),
            online INTEGER NOT NULL,
            updated INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS broadcast (
            id INTEGER PRIMARY KEY,
            position INTEGER NOT NULL,
            sender TEXT NOT NULL,
            body TEXT NOT NULL,
            addition INTEGER NOT NULL DEFAULT 0
        );
        -- Flowers and gifts given: data::Present's key, and the day in Istanbul since 1970.
        CREATE TABLE IF NOT EXISTS present (
            receiver TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
            sender TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
            kind TEXT NOT NULL,
            day INTEGER NOT NULL,
            amount INTEGER NOT NULL,
            PRIMARY KEY (receiver, sender, kind, day)
        );
        CREATE INDEX IF NOT EXISTS present_day ON present(day);
        CREATE TABLE IF NOT EXISTS arena (
            hero TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
            -- net::ArenaMode's number: 0 solo, 1 team.
            mode INTEGER NOT NULL,
            points INTEGER NOT NULL,
            wins INTEGER NOT NULL,
            losses INTEGER NOT NULL,
            honor INTEGER NOT NULL,
            -- The day, since 1970, that today's numbers are of.
            day INTEGER NOT NULL,
            today_wins INTEGER NOT NULL,
            today_fights INTEGER NOT NULL,
            -- How it stood when the day before ended; rank 0 if it didn't fight then.
            last_rank INTEGER NOT NULL,
            last_points INTEGER NOT NULL,
            last_wins INTEGER NOT NULL,
            last_losses INTEGER NOT NULL,
            PRIMARY KEY (hero, mode)
        );
        PRAGMA user_version = {SCHEMA};"
    ))?;
    Ok(c)
}

pub fn connect(path: &Path) -> Result<Connection> {
    let c = Connection::open(path)?;
    c.pragma_update(None, "foreign_keys", true)?;
    c.busy_timeout(Duration::from_secs(5))?;
    Ok(c)
}

pub fn hash_password(password: &str) -> Result<String> {
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .to_string())
}

/// The account `email` and `password` open, or the `data::text` key of why not.
pub fn authenticate(
    c: &Connection,
    email: &str,
    password: &str,
) -> Result<Result<i64, &'static str>> {
    let Some((id, hash, role)) = c
        .query_row(
            "SELECT id, password, role FROM account WHERE email = ?",
            [email],
            |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get::<_, u8>(2)?)),
        )
        .optional()?
    else {
        return Ok(Err("no_account"));
    };
    let hash = PasswordHash::new(&hash).map_err(|e| anyhow::anyhow!("{e}"))?;
    if Argon2::default()
        .verify_password(password.as_bytes(), &hash)
        .is_err()
    {
        return Ok(Err("wrong_password"));
    }
    if role == Role::Banned.number() {
        return Ok(Err("banned"));
    }
    Ok(Ok(id))
}

/// Sets the role of the account `email`; false if there's none.
pub fn set_role(c: &Connection, email: &str, role: Role) -> Result<bool> {
    Ok(c.execute(
        "UPDATE account SET role = ? WHERE email = ?",
        params![role.number(), email],
    )? > 0)
}

fn digest(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A new random token for `account` in `table` (`session` or `ticket`).
fn issue(c: &Connection, table: &str, account: i64, life: i64) -> Result<String> {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    c.execute(
        &format!("DELETE FROM {table} WHERE expires <= unixepoch()"),
        [],
    )?;
    c.execute(
        &format!("INSERT INTO {table} VALUES (?, ?, unixepoch() + ?)"),
        params![digest(&token), account, life],
    )?;
    Ok(token)
}

/// A website login lasting `life` seconds.
pub fn new_session(c: &Connection, account: i64, life: i64) -> Result<String> {
    issue(c, "session", account, life)
}

/// The account logged in with the website cookie `token`: its id, e-mail and role.
pub fn session(c: &Connection, token: &str) -> Result<Option<(i64, String, Role)>> {
    Ok(c.query_row(
        "SELECT a.id, a.email, a.role FROM session s JOIN account a ON s.account = a.id
         WHERE s.digest = ? AND s.expires > unixepoch()",
        [digest(token)],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()?
    .map(|(id, email, role)| (id, email, Role::from_number(role).unwrap_or_default())))
}

pub fn end_session(c: &Connection, token: &str) -> Result<()> {
    c.execute("DELETE FROM session WHERE digest = ?", [digest(token)])?;
    Ok(())
}

/// Ends every session of `account` but the one `token` keeps.
pub fn end_other_sessions(c: &Connection, account: i64, token: &str) -> Result<()> {
    c.execute(
        "DELETE FROM session WHERE account = ? AND digest != ?",
        params![account, digest(token)],
    )?;
    Ok(())
}

/// A ticket the game client hands the game server instead of the password.
pub fn new_ticket(c: &Connection, account: i64) -> Result<String> {
    issue(c, "ticket", account, TICKET_LIFE)
}

/// The account a ticket is for, using it up.
pub fn redeem(c: &Connection, ticket: &str) -> Result<Option<i64>> {
    Ok(c.query_row(
        "DELETE FROM ticket WHERE digest = ? AND expires > unixepoch() RETURNING account",
        [digest(ticket)],
        |r| r.get(0),
    )
    .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickets_and_sessions_open_only_their_account() -> Result<()> {
        let c = open(Path::new(":memory:"))?;
        c.execute(
            "INSERT INTO account (email, password) VALUES ('a@b.co', ?)",
            [hash_password("password")?],
        )?;
        assert_eq!(
            authenticate(&c, "x@b.co", "password")?.err(),
            Some("no_account")
        );
        assert_eq!(
            authenticate(&c, "A@B.co", "wrong")?.err(),
            Some("wrong_password")
        );
        let id = authenticate(&c, "A@B.co", "password")?.unwrap();

        let ticket = new_ticket(&c, id)?;
        assert_eq!(redeem(&c, "nonsense")?, None);
        assert_eq!(redeem(&c, &ticket)?, Some(id));
        assert_eq!(redeem(&c, &ticket)?, None);

        let one = new_session(&c, id, SESSION_LIFE)?;
        let two = new_session(&c, id, SESSION_LIFE)?;
        let stored: String = c.query_row("SELECT digest FROM session LIMIT 1", [], |r| r.get(0))?;
        assert!(stored != one && stored != two);
        end_other_sessions(&c, id, &two)?;
        assert!(session(&c, &one)?.is_none());
        assert_eq!(session(&c, &two)?.unwrap().1, "a@b.co");

        assert!(set_role(&c, "a@b.co", Role::Banned)?);
        assert_eq!(
            authenticate(&c, "a@b.co", "password")?.err(),
            Some("banned")
        );
        Ok(())
    }

    #[test]
    fn tickets_and_sessions_run_out() -> Result<()> {
        let c = open(Path::new(":memory:"))?;
        c.execute(
            "INSERT INTO account (id, email, password) VALUES (1, 'a@b.co', '')",
            [],
        )?;
        let (ticket, login) = (new_ticket(&c, 1)?, new_session(&c, 1, SESSION_LIFE)?);
        for table in ["ticket", "session"] {
            c.execute(&format!("UPDATE {table} SET expires = unixepoch()"), [])?;
        }
        assert_eq!(redeem(&c, &ticket)?, None);
        assert!(session(&c, &login)?.is_none());
        // The next one made clears them away.
        new_session(&c, 1, SESSION_LIFE)?;
        let kept: i64 = c.query_row("SELECT count(*) FROM session", [], |r| r.get(0))?;
        assert_eq!(kept, 1);
        Ok(())
    }

    #[test]
    fn a_file_of_another_schema_is_refused_and_left_alone() -> Result<()> {
        let file = std::env::temp_dir().join(format!("fetih-schema-{}.db", std::process::id()));
        let c = Connection::open(&file)?;
        c.execute_batch("CREATE TABLE hero (name TEXT); INSERT INTO hero VALUES ('Eski');")?;
        c.pragma_update(None, "user_version", SCHEMA - 1)?;
        let refused = open(&file).is_err();
        let name: String = c.query_row("SELECT name FROM hero", [], |r| r.get(0))?;
        drop(c);
        std::fs::remove_file(&file)?;
        assert!(refused);
        assert_eq!(name, "Eski");
        Ok(())
    }
}
