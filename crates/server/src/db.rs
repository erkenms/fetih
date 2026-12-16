//! Heroes in SQLite, one row each; each thread opens its own connection.

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

pub struct Db(Connection);

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Self::connect(path)?;
        let c = &db.0;
        c.pragma_update(None, "journal_mode", "wal")?;
        c.pragma_update(None, "synchronous", "NORMAL")?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS hero (
                name TEXT PRIMARY KEY COLLATE NOCASE,
                password TEXT NOT NULL,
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
            )",
        )?;
        for (column, spec) in [
            ("silver", "INTEGER NOT NULL DEFAULT 0"),
            ("died_at", "INTEGER NOT NULL DEFAULT 0"),
            ("shackled_until", "INTEGER NOT NULL DEFAULT 0"),
            ("protected_until", "INTEGER NOT NULL DEFAULT 0"),
            ("role", "INTEGER NOT NULL DEFAULT 1"),
            ("skills", "TEXT NOT NULL DEFAULT ''"),
            ("pk_points", "INTEGER NOT NULL DEFAULT 0"),
            ("pk_mode", "INTEGER NOT NULL DEFAULT 3"),
            ("alt_on", "INTEGER NOT NULL DEFAULT 0"),
            ("subclasses", "TEXT NOT NULL DEFAULT ''"),
            ("bank", "BLOB"),
            ("study", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            let exists: bool = c.query_row(
                "SELECT EXISTS (SELECT 1 FROM pragma_table_info('hero') WHERE name = ?1)",
                [column],
                |r| r.get(0),
            )?;
            if !exists {
                c.execute(&format!("ALTER TABLE hero ADD COLUMN {column} {spec}"), [])?;
            }
        }
        // Version 1 put the garment at worn slot 11: the alternate set moved one slot on.
        if c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 1 {
            c.execute_batch(
                "UPDATE item SET slot = slot + 1000 WHERE worn = 1 AND slot >= 11;
                 UPDATE item SET slot = slot - 999 WHERE worn = 1 AND slot >= 1000;
                 PRAGMA user_version = 1;",
            )?;
        }
        Ok(db)
    }

    pub fn connect(path: &Path) -> Result<Self> {
        let c = Connection::open(path)?;
        c.busy_timeout(Duration::from_secs(5))?;
        Ok(Self(c))
    }

    /// `name`'s hero if `password` is theirs, or a new one with `profession` if there's none.
    pub fn login(
        &self,
        name: &str,
        password: &str,
        profession: u8,
    ) -> Result<Result<String, String>> {
        if !(2..=15).contains(&name.chars().count()) || !name.chars().all(char::is_alphanumeric) {
            return Ok(Err(data::text("name_rules").into()));
        }
        if password.is_empty() {
            return Ok(Err(data::text("no_password").into()));
        }
        let found = self
            .0
            .query_row(
                "SELECT name, password, role FROM hero WHERE name = ?1",
                [name],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, u8>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((name, hash, role)) = found {
            let hash = PasswordHash::new(&hash).map_err(|e| anyhow::anyhow!("{e}"))?;
            return Ok(
                match Argon2::default().verify_password(password.as_bytes(), &hash) {
                    Ok(()) if role == net::Role::Banned.number() => {
                        Err(data::text("banned").into())
                    }
                    Ok(()) => Ok(name),
                    Err(_) => Err(data::text("wrong_password").into()),
                },
            );
        }
        let profession = data::get()
            .profession(profession)
            .and_then(|_| {
                data::get()
                    .class(profession)
                    .professions()
                    .map(|p| p.id)
                    .min()
            })
            .unwrap_or(10);
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .to_string();
        let start = data::get().start;
        let made = self.0.execute(
            "INSERT INTO hero (name, password, profession, level, exp, map, x, y, hp, mp, skills)
             VALUES (?1, ?2, ?3, 1, 0, ?4, ?5, ?6, 0, 0, ?7)",
            params![
                name,
                hash,
                profession,
                start.map.key(),
                start.at[0],
                start.at[1],
                skill_list(&rules::skill::starter(profession), &[])
            ],
        );
        Ok(match made {
            Ok(_) => Ok(name.into()),
            // Someone made it meanwhile.
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(data::text("name_taken").into())
            }
            Err(e) => return Err(e.into()),
        })
    }

    /// Sets `name`'s role; false if there's no such hero.
    pub fn set_role(&self, name: &str, role: net::Role) -> Result<bool> {
        Ok(self.0.execute(
            "UPDATE hero SET role = ?2 WHERE name = ?1",
            params![name, role.number()],
        )? > 0)
    }

    pub fn hero(&self, name: &str) -> Result<Option<net::Hero>> {
        self.0
            .query_row(
                "SELECT name, profession, level, exp, map, x, y, hp, mp, silver, died_at, shackled_until, protected_until, role, skills, pk_points, pk_mode, alt_on,
                    subclasses, study, bank
                 FROM hero WHERE name = ?1",
                [name],
                |r| {
                    // A map no longer in the data puts the hero back at the start.
                    let start = data::get().start;
                    let (map, cell) = match net::MapId::by_key(&r.get::<_, String>(4)?) {
                        Some(map) => (map, [r.get(5)?, r.get(6)?]),
                        None => (start.map, start.at),
                    };
                    let mut hero = net::Hero {
                        name: r.get(0)?,
                        role: net::Role::from_number(r.get(13)?).unwrap_or_default(),
                        profession: r.get(1)?,
                        level: r.get(2)?,
                        exp: r.get::<_, i64>(3)? as u64,
                        map,
                        cell,
                        hp: r.get(7)?,
                        mp: r.get(8)?,
                        silver: r.get(9)?,
                        died_at: r.get(10)?,
                        shackled_until: r.get(11)?,
                        protected_until: r.get(12)?,
                        pk_points: r.get(15)?,
                        pk_mode: net::PkMode::from_number(r.get(16)?).unwrap_or_default(),
                        bank: match r.get::<_, Option<Vec<u8>>>(20)? {
                            None => net::Bank::default(),
                            Some(bytes) => postcard::from_bytes(&bytes).map_err(|e| {
                                rusqlite::Error::FromSqlConversionFailure(20, rusqlite::types::Type::Blob, Box::new(e))
                            })?,
                        },
                        bag: Vec::new(),
                        worn: Vec::new(),
                        alt: Vec::new(),
                        alt_on: r.get(17)?,
                        practice: Vec::new(),
                        skills: Vec::new(),
                        subclasses: subclasses(
                            &r.get::<_, String>(18)?,
                            r.get::<_, i64>(19)? as u64,
                        ),
                    };
                    for entry in r.get::<_, String>(14)?.split(',') {
                        let mut parts = entry.split(':');
                        if let (Some(Ok(kind)), Some(Ok(level))) = (parts.next().map(str::parse), parts.next().map(str::parse)) {
                            // A level past the skill's last, from when it had more.
                            let top = data::get().skill_of(kind).map_or(0, |s| s.ranks.len().saturating_sub(1));
                            hero.skills.push((kind, usize::min(level, top)));
                            if let Some(Ok(exp)) = parts.next().map(str::parse) {
                                hero.practice.push((kind, exp));
                            }
                        }
                    }
                    Ok(hero)
                },
            )
            .optional()?
            .map(|mut hero| -> Result<_> {
                let mut items = self.0.prepare("SELECT worn, slot, type, amount FROM item WHERE hero = ?1")?;
                let rows = items.query_map([name], |r| Ok((r.get::<_, bool>(0)?, r.get::<_, usize>(1)?, [r.get(2)?, r.get(3)?])))?;
                for row in rows {
                    let (worn, slot, [id, amount]) = row?;
                    // Normal gear once came in three numbers, ending in 3, 4 and 5.
                    let normal = id / 10 * 10 + 3;
                    let id = if matches!(id % 10, 4 | 5) && data::get().item(id).is_none() && data::get().item(normal).is_some() { normal } else { id };
                    let stack = [id, amount];
                    let (slots, slot) = match (worn, slot.checked_sub(net::WORN_SLOTS)) {
                        (false, _) => (&mut hero.bag, slot),
                        (true, None) => (&mut hero.worn, slot),
                        (true, Some(alt)) => (&mut hero.alt, alt),
                    };
                    if slots.len() <= slot {
                        slots.resize(slot + 1, None);
                    }
                    slots[slot] = Some(stack);
                }
                Ok(hero)
            })
            .transpose()
    }

    pub fn save(&mut self, hero: &net::Hero) -> Result<()> {
        self.save_heroes(&[hero])
    }

    pub fn save_heroes(&mut self, heroes: &[&net::Hero]) -> Result<()> {
        let tx = self.0.transaction()?;
        for hero in heroes {
            Self::write_hero(&tx, hero)?;
        }
        tx.commit()?;
        Ok(())
    }

    fn write_hero(tx: &Transaction<'_>, hero: &net::Hero) -> Result<()> {
        tx.execute(
            "UPDATE hero SET level = ?2, exp = ?3, map = ?4, x = ?5, y = ?6, hp = ?7, mp = ?8, silver = ?9,
                died_at = ?10, shackled_until = ?11, protected_until = ?12, profession = ?13, skills = ?14,
                pk_points = ?15, pk_mode = ?16, alt_on = ?17, subclasses = ?18,
                study = ?19, bank = ?20 WHERE name = ?1",
            params![hero.name, hero.level, hero.exp as i64, hero.map.key(), hero.cell[0], hero.cell[1], hero.hp, hero.mp, hero.silver,
                hero.died_at, hero.shackled_until, hero.protected_until, hero.profession,
                skill_list(&hero.skills, &hero.practice), hero.pk_points, hero.pk_mode.number(), hero.alt_on,
                subclass_list(&hero.subclasses),
                hero.subclasses.study as i64, postcard::to_stdvec(&hero.bank)?],
        )?;
        // A hero that has yet to say what it carries keeps what it had.
        if !hero.bag.is_empty() || !hero.worn.is_empty() || !hero.alt.is_empty() {
            tx.execute("DELETE FROM item WHERE hero = ?1", [&hero.name])?;
            let mut add = tx.prepare_cached(
                "INSERT INTO item (hero, worn, slot, type, amount) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (worn, first, slots) in [
                (false, 0, &hero.bag),
                (true, 0, &hero.worn),
                (true, net::WORN_SLOTS, &hero.alt),
            ] {
                for (slot, stack) in slots.iter().enumerate() {
                    if let Some([id, amount]) = stack {
                        add.execute(params![hero.name, worn, first + slot, id, amount])?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Subclasses as the hero table keeps them: `key:level`, comma separated.
fn subclass_list(s: &net::Subclasses) -> String {
    s.joined
        .iter()
        .map(|j| format!("{}:{}", j.key, j.level))
        .collect::<Vec<_>>()
        .join(",")
}

/// A subclass no longer in the data is gone.
fn subclasses(list: &str, study: u64) -> net::Subclasses {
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

/// Skills as the hero table keeps them: `kind:level`, comma separated.
fn skill_list(skills: &[(u32, usize)], practice: &[(u32, u32)]) -> String {
    use std::fmt::Write;
    skills
        .iter()
        .map(|(kind, level)| {
            let mut entry = format!("{kind}:{level}");
            if let Some((_, exp)) = practice.iter().find(|(id, exp)| id == kind && *exp > 0) {
                let _ = write!(entry, ":{exp}");
            }
            entry
        })
        .collect::<Vec<_>>()
        .join(",")
}
