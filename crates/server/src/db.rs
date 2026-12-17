//! Heroes in SQLite, one row each; each thread opens its own connection.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::path::Path;

/// Heroes an account may have.
const HEROES: usize = 3;

pub struct Db(pub(crate) Connection);

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self(store::open(path)?))
    }

    pub fn publish_status(&self, online: usize) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO game_status VALUES (1, ?, unixepoch())",
            [online],
        )?;
        Ok(())
    }

    pub fn banned(&self, account: i64) -> Result<bool> {
        let role: u8 =
            self.0
                .query_row("SELECT role FROM account WHERE id = ?", [account], |r| {
                    r.get(0)
                })?;
        Ok(role == net::Role::Banned.number())
    }

    /// `account`'s heroes as the hero select screen shows them, oldest first, and how many it
    /// may have.
    pub fn roster(&self, account: i64) -> Result<(Vec<net::Brief>, u32)> {
        let names = self
            .0
            .prepare("SELECT name FROM hero WHERE account = ? ORDER BY created, rowid")?
            .query_map([account], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut heroes = Vec::new();
        for name in names {
            let hero = self.hero(&name)?.context("hero vanished")?;
            let worn = rules::gear::Inventory::from_stacks(&[], &hero.worn, &hero.alt, hero.alt_on);
            heroes.push(net::Brief {
                look: rules::hero::look(&worn, hero.body),
                name: hero.name,
                profession: hero.profession,
                level: hero.level,
            });
        }
        Ok((heroes, HEROES as u32))
    }

    /// `name` as kept, if `account` owns it.
    pub fn owned(&self, name: &str, account: i64) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row(
                "SELECT name FROM hero WHERE name = ? AND account = ?",
                params![name, account],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Makes `name` for `account`, of `profession`'s class at its first rank, in `body`.
    pub fn create(
        &self,
        name: &str,
        account: i64,
        profession: u8,
        body: u32,
    ) -> Result<Result<String, String>> {
        if !(2..=15).contains(&name.chars().count()) || !name.chars().all(char::is_alphanumeric) {
            return Ok(Err(data::text("name_rules").into()));
        }
        if !(1..=4).contains(&body) {
            bail!("no body {body}");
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
            .context("no such class")?;
        let tx = Transaction::new_unchecked(&self.0, rusqlite::TransactionBehavior::Immediate)?;
        let count: usize = tx.query_row(
            "SELECT count(*) FROM hero WHERE account = ?",
            [account],
            |r| r.get(0),
        )?;
        if count >= HEROES {
            return Ok(Err(data::text("hero_limit").into()));
        }
        let start = data::get().start;
        let made = tx.execute(
            "INSERT INTO hero (name, account, profession, body, level, exp, map, x, y, hp, mp, skills)
             VALUES (?1, ?2, ?3, ?8, 1, 0, ?4, ?5, ?6, 0, 0, ?7)",
            params![
                name,
                account,
                profession,
                start.map.key(),
                start.at[0],
                start.at[1],
                skill_list(&rules::skill::starter()),
                body,
            ],
        );
        Ok(match made {
            Ok(_) => {
                tx.commit()?;
                Ok(name.into())
            }
            // Taken, perhaps just now.
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(data::text("name_taken").into())
            }
            Err(e) => return Err(e.into()),
        })
    }

    pub fn hero(&self, name: &str) -> Result<Option<net::Hero>> {
        self.0
            .query_row(
                "SELECT name, profession, level, exp, map, x, y, hp, mp, silver, died_at, shackled_until, protected_until,
                    (SELECT role FROM account WHERE id = hero.account), skills, pk_points, pk_mode, alt_on,
                    subclasses, study, bank, body, tree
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
                        body: r.get(21)?,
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
                        skills: Vec::new(),
                        subclasses: store::subclasses(
                            &r.get::<_, String>(18)?,
                            r.get::<_, i64>(19)? as u64,
                        ),
                        tree: net::Tree::default(),
                    };
                    for entry in r.get::<_, String>(22)?.split(',') {
                        if let Some((key, Ok(rank))) = entry.split_once(':').map(|(k, r)| (k, r.parse())) {
                            hero.tree.0.insert(key.into(), rank);
                        }
                    }
                    // A tree changed since keeps what still joins the start.
                    hero.tree = hero.tree.joined(&data::get().class(hero.profession).key);
                    for entry in r.get::<_, String>(14)?.split(',') {
                        let mut parts = entry.split(':');
                        if let (Some(Ok(kind)), Some(Ok(level))) = (parts.next().map(str::parse), parts.next().map(str::parse)) {
                            // A level past the skill's last, from when it had more.
                            let top = data::get().skill_of(kind).map_or(0, |s| s.ranks.len().saturating_sub(1));
                            hero.skills.push((kind, usize::min(level, top)));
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
                    let id = store::item_id(id);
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
                study = ?19, bank = ?20, tree = ?21 WHERE name = ?1",
            params![hero.name, hero.level, hero.exp as i64, hero.map.key(), hero.cell[0], hero.cell[1], hero.hp, hero.mp, hero.silver,
                hero.died_at, hero.shackled_until, hero.protected_until, hero.profession,
                skill_list(&hero.skills), hero.pk_points, hero.pk_mode.number(), hero.alt_on,
                subclass_list(&hero.subclasses),
                hero.subclasses.study as i64, postcard::to_stdvec(&hero.bank)?, tree_list(&hero.tree)],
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

/// Skills as the hero table keeps them: `kind:level`, comma separated.
fn skill_list(skills: &[(u32, usize)]) -> String {
    skills
        .iter()
        .map(|(kind, level)| format!("{kind}:{level}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// The passive tree as the hero table keeps it: `key:rank`, comma separated.
fn tree_list(tree: &net::Tree) -> String {
    tree.0
        .iter()
        .map(|(key, rank)| format!("{key}:{rank}"))
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod account_tests {
    use super::*;

    #[test]
    fn account_owns_up_to_three_heroes() -> Result<()> {
        let db = Db::open(Path::new(":memory:"))?;
        let mut accounts = Vec::new();
        for email in ["one@example.org", "two@example.org"] {
            db.0.execute(
                "INSERT INTO account (email, password) VALUES (?, '')",
                [email],
            )?;
            accounts.push(db.0.last_insert_rowid());
        }
        let create = |name| db.create(name, accounts[0], 10, 4).unwrap();
        assert_eq!(create(""), Err(data::text("name_rules").into()));
        for name in ["Bir", "Iki", "Uc"] {
            assert_eq!(create(name), Ok(name.to_string()));
        }
        assert_eq!(create("Dort"), Err(data::text("hero_limit").into()));
        assert_eq!(db.owned("bir", accounts[0])?, Some("Bir".to_string()));
        assert_eq!(db.owned("Bir", accounts[1])?, None);
        let (heroes, slots) = db.roster(accounts[0])?;
        assert_eq!(slots, 3);
        assert_eq!(
            heroes.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
            ["Bir", "Iki", "Uc"]
        );
        assert_eq!((heroes[0].level, heroes[0].look.body), (1, 4));
        assert!(db.roster(accounts[1])?.0.is_empty());
        assert_eq!(
            db.0.execute(
                "INSERT INTO account (email, password) VALUES ('x@example.org', '')",
                []
            )?,
            1
        );
        assert_eq!(
            db.create("Bir", db.0.last_insert_rowid(), 10, 4)?,
            Err(data::text("name_taken").into())
        );
        assert!(!db.banned(accounts[0])?);
        store::set_role(&db.0, "one@example.org", net::Role::Banned)?;
        assert!(db.banned(accounts[0])?);
        Ok(())
    }
}
