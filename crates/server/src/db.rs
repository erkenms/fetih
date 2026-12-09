//! Heroes in SQLite, one row each; each thread opens its own connection.

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use rusqlite::{Connection, OptionalExtension, params};

/// Where a new hero starts: where the client starts offline.
pub const START: (u32, [i32; 2]) = (1002, [300, 278]);

pub struct Db(Connection);

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let c = Connection::open(path)?;
        c.busy_timeout(Duration::from_secs(5))?;
        c.pragma_update(None, "journal_mode", "wal")?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS hero (
                name TEXT PRIMARY KEY COLLATE NOCASE,
                password TEXT NOT NULL,
                profession INTEGER NOT NULL,
                level INTEGER NOT NULL,
                exp INTEGER NOT NULL,
                map INTEGER NOT NULL,
                x INTEGER NOT NULL,
                y INTEGER NOT NULL,
                hp INTEGER NOT NULL,
                mp INTEGER NOT NULL,
                created INTEGER NOT NULL DEFAULT (unixepoch())
            )",
        )?;
        Ok(Self(c))
    }

    /// `name`'s hero if `password` is theirs, or a new one with `profession` if there's none.
    pub fn login(&self, name: &str, password: &str, profession: u8) -> Result<Result<net::Hero, String>> {
        if !(2..=15).contains(&name.chars().count()) || !name.chars().all(char::is_alphanumeric) {
            return Ok(Err("A name is 2 to 15 letters or digits.".into()));
        }
        if password.is_empty() {
            return Ok(Err("No password.".into()));
        }
        let found = self.find(name)?;
        if let Some((hash, hero)) = found {
            let hash = PasswordHash::new(&hash).map_err(|e| anyhow::anyhow!("{e}"))?;
            return Ok(match Argon2::default().verify_password(password.as_bytes(), &hash) {
                Ok(()) => Ok(hero),
                Err(_) => Err("Wrong password.".into()),
            });
        }
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .to_string();
        let hero = net::Hero {
            name: name.into(),
            profession,
            level: 1,
            exp: 0,
            map: START.0,
            cell: START.1,
            hp: 0,
            mp: 0,
        };
        let made = self.0.execute(
            "INSERT INTO hero (name, password, profession, level, exp, map, x, y, hp, mp)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![name, hash, profession, hero.level, hero.exp as i64, hero.map, hero.cell[0], hero.cell[1], 0, 0],
        );
        Ok(match made {
            Ok(_) => Ok(hero),
            // Someone made it meanwhile.
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => {
                Err("That name was just taken.".into())
            }
            Err(e) => return Err(e.into()),
        })
    }

    fn find(&self, name: &str) -> Result<Option<(String, net::Hero)>> {
        Ok(self
            .0
            .query_row(
                "SELECT password, name, profession, level, exp, map, x, y, hp, mp FROM hero WHERE name = ?1",
                [name],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        net::Hero {
                            name: r.get(1)?,
                            profession: r.get(2)?,
                            level: r.get(3)?,
                            exp: r.get::<_, i64>(4)? as u64,
                            map: r.get(5)?,
                            cell: [r.get(6)?, r.get(7)?],
                            hp: r.get(8)?,
                            mp: r.get(9)?,
                        },
                    ))
                },
            )
            .optional()?)
    }

    pub fn hero(&self, name: &str) -> Result<Option<net::Hero>> {
        Ok(self.find(name)?.map(|(_, hero)| hero))
    }

    pub fn save(&self, hero: &net::Hero) -> Result<()> {
        self.0.execute(
            "UPDATE hero SET level = ?2, exp = ?3, map = ?4, x = ?5, y = ?6, hp = ?7, mp = ?8 WHERE name = ?1",
            params![hero.name, hero.level, hero.exp as i64, hero.map, hero.cell[0], hero.cell[1], hero.hp, hero.mp],
        )?;
        Ok(())
    }
}
