//! Heroes in SQLite, one row each; each thread opens its own connection.

use anyhow::{Context, Result, bail};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Params, Row, Transaction, params};
use std::fmt::Display;
use std::path::Path;

use crate::world::arena::{Face, Record};
use rules::guild::Kills;

/// Heroes an account may have.
const HEROES: usize = 3;

pub struct Db(pub(crate) Connection);

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self(store::open(path)?))
    }

    fn rows<T>(
        &self,
        sql: &str,
        params: impl Params,
        read: impl FnMut(&Row) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let mut stmt = self.0.prepare(sql)?;
        let rows = stmt.query_map(params, read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn donors(&self) -> Result<Vec<net::Donor>> {
        self.rows(
            "SELECT name, donated, body FROM hero WHERE donated > 0
             ORDER BY donated DESC, name COLLATE BINARY",
            [],
            |row| {
                Ok(net::Donor {
                    name: row.get(0)?,
                    total: row.get(1)?,
                    woman: row.get::<_, u32>(2)? <= 2,
                })
            },
        )
    }

    /// What each hero was given of each present, ever.
    pub fn present_totals(&self) -> Result<Vec<(String, data::Present, u64)>> {
        let sql = "SELECT receiver, kind, sum(amount) FROM present GROUP BY receiver, kind";
        let rows = self.rows(sql, [], |r| {
            let kind = data::Present::by_key(&r.get::<_, String>(1)?);
            Ok(kind.zip(Some((r.get(0)?, r.get(2)?))))
        })?;
        let known = rows.into_iter().flatten();
        Ok(known.map(|(kind, (to, n))| (to, kind, n)).collect())
    }

    /// What was given on `day`: to whom, by whom, what and how many.
    pub fn presents_on(&self, day: i64) -> Result<Vec<(String, String, data::Present, u64)>> {
        let sql = "SELECT receiver, sender, kind, amount FROM present WHERE day = ?1";
        let rows = self.rows(sql, [day], |r| {
            let kind = data::Present::by_key(&r.get::<_, String>(2)?);
            Ok(kind.zip(Some((r.get(0)?, r.get(1)?, r.get(3)?))))
        })?;
        let known = rows.into_iter().flatten();
        Ok(known.map(|(kind, (to, by, n))| (to, by, kind, n)).collect())
    }

    /// Saves `hero`, without what it gave, and the present together.
    pub fn save_present(
        &mut self,
        hero: &net::Hero,
        to: &str,
        what: data::PresentStack,
        day: i64,
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        Self::write_hero(&tx, hero)?;
        tx.execute(
            "INSERT INTO present (receiver, sender, kind, day, amount) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT DO UPDATE SET amount = amount + excluded.amount",
            params![to, hero.name, what.kind.key(), day, what.count],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Everyone in a guild, with its name, those longest in it first.
    pub fn guilds(&self) -> Result<Vec<(String, net::GuildMember)>> {
        self.rows(
            "SELECT guild, name, level, body, face FROM guild_member JOIN hero ON hero = name
             ORDER BY place",
            [],
            |r| {
                let member = net::GuildMember {
                    name: r.get(1)?,
                    level: r.get(2)?,
                    body: r.get(3)?,
                    face: r.get(4)?,
                    online: false,
                };
                Ok((r.get(0)?, member))
            },
        )
    }

    pub fn guild_kills(&self) -> Result<Vec<(String, Kills)>> {
        self.rows(
            "SELECT hero, week, kills, kills_before FROM guild_member",
            [],
            |r| {
                let (week, now, before) = (r.get(1)?, r.get(2)?, r.get(3)?);
                Ok((r.get(0)?, Kills { week, now, before }))
            },
        )
    }

    pub fn guild_of_week(&self, week: i64) -> Result<Option<String>> {
        let sql = "SELECT guild FROM guild_of_week WHERE week = ?1";
        Ok(self.0.query_row(sql, [week], |r| r.get(0)).optional()?)
    }

    pub fn crown_guild(&self, week: i64, guild: Option<&str>) -> Result<()> {
        match guild {
            Some(guild) => self.0.execute(
                "INSERT OR REPLACE INTO guild_of_week VALUES (?1, ?2)",
                params![week, guild],
            )?,
            None => (self.0).execute("DELETE FROM guild_of_week WHERE week = ?1", [week])?,
        };
        Ok(())
    }

    pub fn save_guild_kills(&mut self, kills: &[(&str, Kills)]) -> Result<()> {
        let tx = self.0.transaction()?;
        for (hero, Kills { week, now, before }) in kills {
            tx.execute(
                "UPDATE guild_member SET week = ?, kills = ?, kills_before = ? WHERE hero = ?",
                params![week, now, before, hero],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn join_guild(&self, hero: &str, guild: &str) -> Result<()> {
        let sql = "INSERT INTO guild_member (hero, guild) VALUES (?1, ?2)";
        self.0.execute(sql, [hero, guild])?;
        Ok(())
    }

    pub fn leave_guild(&self, hero: &str) -> Result<()> {
        let sql = "DELETE FROM guild_member WHERE hero = ?1";
        self.0.execute(sql, [hero])?;
        Ok(())
    }

    pub fn broadcasts(&self) -> Result<Vec<net::BroadcastEntry>> {
        self.rows(
            "SELECT id, position, sender, addition, body FROM broadcast ORDER BY position ASC",
            [],
            |row| {
                Ok(net::BroadcastEntry {
                    id: row.get(0)?,
                    position: row.get(1)?,
                    sender: row.get(2)?,
                    addition: row.get(3)?,
                    body: row.get(4)?,
                })
            },
        )
    }

    pub fn replace_broadcasts(&self, rows: &[net::BroadcastEntry]) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute("DELETE FROM broadcast", [])?;
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO broadcast (id, position, sender, body, addition) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (pos, entry) in rows.iter().enumerate() {
                insert.execute(params![
                    entry.id,
                    pos as u32,
                    entry.sender,
                    entry.body,
                    entry.addition
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn arena(&self) -> Result<Vec<(net::ArenaMode, String, Record)>> {
        self.rows(
            "SELECT arena.mode, hero.name, points, wins, losses, honor, day, today_wins, today_fights,
                last_rank, last_points, last_wins, last_losses, profession, level, body, face
             FROM arena JOIN hero ON hero.name = arena.hero",
            [],
            |r| {
                Ok((
                    net::ArenaMode::from_number(r.get(0)?).unwrap_or_default(),
                    r.get(1)?,
                    Record {
                        points: r.get(2)?,
                        wins: r.get(3)?,
                        losses: r.get(4)?,
                        honor: r.get(5)?,
                        day: r.get(6)?,
                        today_wins: r.get(7)?,
                        today_fights: r.get(8)?,
                        last_rank: r.get(9)?,
                        last_points: r.get(10)?,
                        last_wins: r.get(11)?,
                        last_losses: r.get(12)?,
                        face: Face {
                            profession: r.get(13)?,
                            level: r.get(14)?,
                            body: r.get(15)?,
                            face: r.get(16)?,
                        },
                    },
                ))
            },
        )
    }

    pub fn save_arena(&mut self, rows: &[(net::ArenaMode, String, Record)]) -> Result<()> {
        let tx = self.0.transaction()?;
        for (mode, name, r) in rows {
            tx.execute(
                "INSERT OR REPLACE INTO arena (hero, mode, points, wins, losses, honor, day,
                    today_wins, today_fights, last_rank, last_points, last_wins, last_losses)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    name,
                    mode.number(),
                    r.points,
                    r.wins,
                    r.losses,
                    r.honor,
                    r.day,
                    r.today_wins,
                    r.today_fights,
                    r.last_rank,
                    r.last_points,
                    r.last_wins,
                    r.last_losses
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn hunt(&self, account: i64) -> Result<rules::hunt::Pool> {
        let sql = "SELECT hunt_left, hunt_day FROM account WHERE id = ?";
        Ok(self.0.query_row(sql, [account], |r| {
            Ok(rules::hunt::Pool {
                left: r.get(0)?,
                day: r.get(1)?,
            })
        })?)
    }

    pub fn saddles(&self, account: i64) -> Result<rules::saddle::Saddles> {
        let sql = "SELECT saddles_left, saddles_day FROM account WHERE id = ?";
        Ok(self.0.query_row(sql, [account], |r| {
            Ok(rules::saddle::Saddles {
                left: r.get(0)?,
                day: r.get(1)?,
            })
        })?)
    }

    pub fn save_saddles(&self, account: i64, saddles: rules::saddle::Saddles) -> Result<()> {
        if self.0.execute(
            "UPDATE account SET saddles_left = ?, saddles_day = ? WHERE id = ?",
            params![saddles.left, saddles.day, account],
        )? != 1
        {
            bail!("missing account {account}");
        }
        Ok(())
    }

    pub fn publish_status(&self, online: usize) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO game_status VALUES (1, ?, unixepoch())",
            [online],
        )?;
        Ok(())
    }

    pub fn clear_status(&self) -> Result<()> {
        self.0.execute("DELETE FROM game_status WHERE id = 1", [])?;
        Ok(())
    }

    /// The account hero `name` belongs to.
    pub fn account_of(&self, name: &str) -> Result<i64> {
        let mut find = (self.0).prepare_cached("SELECT account FROM hero WHERE name = ?")?;
        Ok(find.query_row([name], |r| r.get(0))?)
    }

    pub fn role(&self, account: i64) -> Result<net::Role> {
        let role = self
            .0
            .prepare_cached("SELECT role FROM account WHERE id = ?")?
            .query_row([account], |r| r.get(0))?;
        Ok(net::Role::from_number(role).unwrap_or_default())
    }

    /// `account`'s heroes on their platforms, as the hero select screen shows them, and how
    /// many it may have.
    pub fn roster(&self, account: i64) -> Result<(Vec<Option<net::Brief>>, u32)> {
        let tx = self.0.unchecked_transaction()?;
        let mut heroes = vec![None; HEROES];
        for (name, platform) in self.platforms(account)? {
            let Some(hero) = self.hero(&name)? else {
                continue;
            };
            let worn = rules::gear::Inventory::from_stacks(&[], &hero.worn, &hero.alt, hero.alt_on);
            heroes[platform] = Some(net::Brief {
                online: false,
                look: rules::hero::effective_look(
                    &worn,
                    hero.body,
                    hero.hair,
                    hero.died_at != 0,
                    false,
                ),
                name: hero.name,
                profession: hero.profession,
                level: hero.level,
                leaves: self.leaves(&name)?,
            });
        }
        tx.commit()?;
        Ok((heroes, HEROES as u32))
    }

    /// In how many days hero `name` is deleted.
    fn leaves(&self, name: &str) -> Result<Option<u32>> {
        let sql = "SELECT (leaves - unixepoch() + 86399) / 86400 FROM hero
                   WHERE name = ? AND leaves != 0";
        let days = self.0.query_row(sql, [name], |r| r.get(0)).optional()?;
        Ok(days.map(|days: i64| days.max(1) as u32))
    }

    /// `account`'s hero `name` is to be deleted in `LEAVE_DAYS`, or stays after all.
    pub fn leave(&self, name: &str, account: i64, leaves: bool) -> Result<()> {
        let days = if leaves { net::LEAVE_DAYS } else { 0 };
        self.0.execute(
            "UPDATE hero SET leaves = CASE ?3 WHEN 0 THEN 0 ELSE unixepoch() + ?3 * 86400 END
             WHERE name = ?1 AND account = ?2",
            params![name, account, days],
        )?;
        Ok(())
    }

    /// Deletes the heroes whose time has come, with all they hold, and names them. What they
    /// gave others stays given.
    pub fn delete_left(&self) -> Result<Vec<String>> {
        let tx = Transaction::new_unchecked(&self.0, rusqlite::TransactionBehavior::Immediate)?;
        let sql = "SELECT name FROM hero WHERE leaves BETWEEN 1 AND unixepoch()";
        let names: Vec<String> = self.rows(sql, [], |r| r.get(0))?;
        for name in &names {
            tx.execute(
                "INSERT INTO present (receiver, sender, kind, day, amount)
                 SELECT receiver, receiver, kind, day, amount FROM present
                 WHERE sender = ?1 AND receiver != ?1
                 ON CONFLICT DO UPDATE SET amount = amount + excluded.amount",
                [name],
            )?;
            for sql in [
                "DELETE FROM present WHERE sender = ?1 OR receiver = ?1",
                "DELETE FROM item WHERE hero = ?1",
                "DELETE FROM arena WHERE hero = ?1",
                "DELETE FROM guild_member WHERE hero = ?1",
                "UPDATE hero SET spouse = '' WHERE spouse = ?1",
                "DELETE FROM hero WHERE name = ?1",
            ] {
                tx.execute(sql, [name])?;
            }
        }
        tx.commit()?;
        Ok(names)
    }

    /// `account`'s heroes and their platforms, oldest first; one on none or on another's
    /// goes to the first free one, and stays there.
    fn platforms(&self, account: i64) -> Result<Vec<(String, usize)>> {
        let sql = "SELECT name, platform FROM hero WHERE account = ? ORDER BY created, rowid";
        let kept: Vec<(String, i64)> = self.rows(sql, [account], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let mut taken = [false; HEROES];
        let mut placed = Vec::new();
        let mut homeless = Vec::new();
        for (name, platform) in kept {
            let platform = usize::try_from(platform).unwrap_or(HEROES);
            match taken.get_mut(platform) {
                Some(t) if !*t => {
                    *t = true;
                    placed.push((name, platform));
                }
                _ => homeless.push(name),
            }
        }
        for name in homeless {
            let Some(free) = taken.iter().position(|t| !t) else {
                break;
            };
            taken[free] = true;
            self.0.execute(
                "UPDATE hero SET platform = ? WHERE name = ?",
                params![free, name],
            )?;
            placed.push((name, free));
        }
        Ok(placed)
    }

    /// The heroes of `account` on platforms `a` and `b` trade places.
    pub fn swap(&self, account: i64, a: u8, b: u8) -> Result<()> {
        if usize::from(a.max(b)) >= HEROES {
            bail!("no platform {}", a.max(b));
        }
        let tx = Transaction::new_unchecked(&self.0, rusqlite::TransactionBehavior::Immediate)?;
        self.platforms(account)?;
        tx.execute(
            "UPDATE hero SET platform = CASE platform WHEN ?2 THEN ?3 ELSE ?2 END
             WHERE account = ?1 AND platform IN (?2, ?3)",
            params![account, a, b],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Hero `name` as it is kept, its level, body and face.
    pub fn card(&self, name: &str) -> Result<Option<(String, u32, u32, u16)>> {
        let sql = "SELECT name, level, body, face FROM hero WHERE name = ?";
        let read = |r: &Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
        Ok(self.0.query_row(sql, [name], read).optional()?)
    }

    /// `name` as kept, if `account` owns it and it isn't to be deleted.
    pub fn owned(&self, name: &str, account: i64) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row(
                "SELECT name FROM hero WHERE name = ? AND account = ? AND leaves = 0",
                params![name, account],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Makes `name` for `account`, of `profession`'s class at its first rank, in `body`, on
    /// `platform` if free, else on the first free one; or says why not, by a key of `text.toml`.
    pub fn create(
        &self,
        name: &str,
        account: i64,
        profession: u8,
        body: u32,
        platform: u8,
    ) -> Result<Result<String, String>> {
        if !(2..=15).contains(&name.chars().count()) || !name.chars().all(net::in_name) {
            return Ok(Err("name_rules".into()));
        }
        if crate::names::poses(name) && self.role(account)? < net::Role::Moderator {
            return Ok(Err("name_reserved".into()));
        }
        if !(1..=4).contains(&body) {
            bail!("no body {body}");
        }
        let data = data::get();
        data.profession(profession).context("no such class")?;
        let ranks = data.class(profession).professions().map(|p| p.id);
        let profession = ranks.min().context("no such class")?;
        let tx = Transaction::new_unchecked(&self.0, rusqlite::TransactionBehavior::Immediate)?;
        let folded = store::fold(name);
        let mut names = tx.prepare("SELECT name FROM hero")?;
        for other in names.query_map([], |r| r.get::<_, String>(0))? {
            if store::fold(&other?) == folded {
                return Ok(Err("name_taken".into()));
            }
        }
        drop(names);
        let kept = self.platforms(account)?.into_iter();
        let taken: Vec<usize> = kept.map(|(_, platform)| platform).collect();
        let platform = Some(usize::from(platform))
            .filter(|p| *p < HEROES && !taken.contains(p))
            .or_else(|| (0..HEROES).find(|p| !taken.contains(p)));
        let Some(platform) = platform else {
            return Ok(Err("hero_limit".into()));
        };
        let start = data::get().birthplace();
        let made = tx.execute(
            "INSERT INTO hero (name, account, profession, body, level, exp, map, x, y, hp, mp, skills, platform)
             VALUES (?1, ?2, ?3, ?8, 1, 0, ?4, ?5, ?6, 0, 0, ?7, ?9)",
            params![
                name,
                account,
                profession,
                start.map.key(),
                start.at[0],
                start.at[1],
                list(rules::skill::starter()),
                body,
                platform,
            ],
        );
        Ok(match made {
            Ok(_) => {
                let (bag, worn, _) = rules::gear::Inventory::starter(profession).stacks();
                for (worn, slots) in [(false, bag), (true, worn)] {
                    for (slot, stack) in slots.into_iter().enumerate() {
                        if let Some([id, amount, bless]) = stack {
                            tx.execute(
                                "INSERT INTO item (hero, worn, slot, type, amount, bless) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                                params![name, worn, slot, id, amount, bless],
                            )?;
                        }
                    }
                }
                tx.commit()?;
                Ok(name.into())
            }
            // Taken, perhaps just now.
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err("name_taken".into())
            }
            Err(e) => return Err(e.into()),
        })
    }

    /// Whether the tree that hero `name` was kept with is no longer its own, so its points are back.
    pub fn tree_returned(&self, hero: &net::Hero) -> Result<bool> {
        let sql = "SELECT tree FROM hero WHERE name = ?1";
        let kept: String = self.0.query_row(sql, [&hero.name], |r| r.get(0))?;
        Ok(store::tree(&kept) != hero.tree)
    }

    pub fn hero(&self, name: &str) -> Result<Option<net::Hero>> {
        self.0
            .query_row(
                "SELECT name, profession, level, exp, map, x, y, hp, mp, silver, died_at, shackled_until, protected_until,
                    (SELECT role FROM account WHERE id = hero.account), skills, pk_points, pk_mode, alt_on,
                    subclasses, study, (SELECT bank FROM account WHERE id = hero.account), body, tree, donated, face, hair, spouse, last_booth, gift_day, market_from,
                    tower, tower_left, tower_day, tower_at, honor_spent,
                    forge_left, forge_day, lessons_left, lessons_day, horses
                 FROM hero WHERE name = ?1",
                [name],
                |r| {
                    // A map no longer in the data puts the hero back at the start.
                    let start = data::get().home();
                    let (map, cell) = match net::MapId::by_key(&r.get::<_, String>(4)?) {
                        Some(map) => (map, [r.get(5)?, r.get(6)?]),
                        None => (start.map, start.at),
                    };
                    let mut hero = net::Hero {
                        name: r.get(0)?,
                        role: net::Role::from_number(r.get(13)?).unwrap_or_default(),
                        profession: r.get(1)?,
                        body: r.get(21)?,
                        face: r.get(24)?,
                        hair: r.get(25)?,
                        guild: None,
                        spouse: {
                            let s: String = r.get(26)?;
                            (!s.is_empty()).then_some(s)
                        },
                        level: r.get(2)?,
                        exp: r.get::<_, i64>(3)? as u64,
                        map,
                        cell,
                        hp: r.get(7)?,
                        mp: r.get(8)?,
                        silver: r.get(9)?,
                        donated: r.get(23)?,
                        gift_day: r.get(28)?,
                        tower: net::Tower {
                            won: r.get(30)?,
                            left: r.get(31)?,
                            day: r.get(32)?,
                        },
                        tower_at: r.get(33)?,
                        honor_spent: r.get(34)?,
                        forge: net::Daily {
                            left: r.get(35)?,
                            day: r.get(36)?,
                        },
                        lessons: net::Daily {
                            left: r.get(37)?,
                            day: r.get(38)?,
                        },
                        market_from: net::MapId::by_key(&r.get::<_, String>(29)?),
                        horses: r.get(39)?,
                        died_at: r.get(10)?,
                        shackled_until: r.get(11)?,
                        protected_until: r.get(12)?,
                        pk_points: r.get(15)?,
                        pk_mode: net::PkMode::from_number(r.get(16)?).unwrap_or_default(),
                        bank: packed(r, 20, |b| postcard::from_bytes(b))?,
                        last_booth: packed(r, 27, |b| postcard::from_bytes(b))?,
                        bag: Vec::new(),
                        worn: Vec::new(),
                        alt: Vec::new(),
                        worn_pos: Vec::new(),
                        alt_pos: Vec::new(),
                        alt_on: r.get(17)?,
                        skills: Vec::new(),
                        subclasses: store::subclasses(
                            &r.get::<_, String>(18)?,
                            r.get::<_, i64>(19)? as u64,
                        ),
                        tree: store::tree(&r.get::<_, String>(22)?),
                    };
                    // A tree changed since keeps what still joins the start.
                    let had = std::mem::take(&mut hero.tree);
                    hero.tree = had.joined(hero.profession, hero.level);
                    for entry in r.get::<_, String>(14)?.split(',') {
                        let mut parts = entry.split(':');
                        if let (Some(Ok(kind)), Some(Ok(level))) = (parts.next().map(str::parse), parts.next().map(str::parse)) {
                            // Once learned by itself, now a form of Twofold Blades.
                            if kind == rules::skill::SUPER_TWOFOLD {
                                continue;
                            }
                            // Nor is one gone from the data kept, or a level past the skill's last.
                            let Some(top) = data::get().skill_of(kind).map(|s| s.ranks.len() - 1) else {
                                continue;
                            };
                            hero.skills.push((kind, usize::min(level, top)));
                        }
                    }
                    // Nor does it know another class's skill, or one whose points came back.
                    let (tree, profession) = (&hero.tree, hero.profession);
                    hero.skills.retain(|&(kind, _)| tree.keeps(&had, profession, kind));
                    rules::skill::lend(&mut hero.skills);
                    Ok(hero)
                },
            )
            .optional()?
            .map(|mut hero| -> Result<_> {
                let mut items = self.0.prepare("SELECT worn, slot, type, amount, bless, col, row FROM item WHERE hero = ?1")?;
                let rows = items.query_map([name], |r| {
                    Ok((
                        r.get::<_, bool>(0)?,
                        r.get::<_, usize>(1)?,
                        [r.get(2)?, r.get(3)?, r.get(4)?],
                        [r.get::<_, u8>(5)?, r.get::<_, u8>(6)?],
                    ))
                })?;
                for row in rows {
                    let (worn, slot, [id, amount, bless], pos) = row?;
                    let id = store::item_id(id);
                    let stack = [id, amount, bless];
                    let (slots, positions, slot) = match (worn, slot.checked_sub(net::WORN_SLOTS)) {
                        (false, _) => (&mut hero.bag, None, slot),
                        (true, None) => (&mut hero.worn, Some(&mut hero.worn_pos), slot),
                        (true, Some(alt)) => (&mut hero.alt, Some(&mut hero.alt_pos), alt),
                    };
                    if slots.len() <= slot {
                        slots.resize(slot + 1, None);
                    }
                    slots[slot] = Some(stack);
                    if let Some(positions) = positions {
                        if positions.len() <= slot {
                            positions.resize(slot + 1, [0, 0]);
                        }
                        positions[slot] = pos;
                    }
                }
                Ok(hero)
            })
            .transpose()
    }

    pub fn save(&mut self, hero: &net::Hero) -> Result<()> {
        self.save_items(&[hero], None)
    }

    /// Saves heroes and the hunting pools of accounts together.
    pub fn save_hunters(
        &mut self,
        heroes: &[&net::Hero],
        pools: &[(i64, rules::hunt::Pool)],
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        for (account, pool) in pools {
            if tx.execute(
                "UPDATE account SET hunt_left = ?, hunt_day = ? WHERE id = ?",
                params![pool.left, pool.day, account],
            )? != 1
            {
                bail!("missing account {account}");
            }
        }
        for hero in heroes {
            Self::write_hero(&tx, hero)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save_items(
        &mut self,
        heroes: &[&net::Hero],
        bank: Option<(i64, &net::Bank)>,
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        if let Some((account, bank)) = bank {
            if tx.execute(
                "UPDATE account SET bank = ? WHERE id = ?",
                params![postcard::to_stdvec(bank)?, account],
            )? != 1
            {
                bail!("missing account {account}");
            }
        }
        for hero in heroes {
            Self::write_hero(&tx, hero)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Saves `hero` and clears `ex`'s spouse in one transaction (for divorcing an offline spouse).
    pub fn save_divorce(&mut self, hero: &net::Hero, ex: &str) -> Result<()> {
        let tx = self.0.transaction()?;
        Self::write_hero(&tx, hero)?;
        tx.execute("UPDATE hero SET spouse = '' WHERE name = ?1", [ex])?;
        tx.commit()?;
        Ok(())
    }

    /// The players' heroes highest in the tower, and their floors.
    pub fn highest(&self) -> Result<Vec<(String, u32)>> {
        let mut heroes = self.0.prepare_cached(
            "SELECT h.name, h.tower FROM hero h JOIN account a ON h.account = a.id
             WHERE h.tower > 0 AND a.role BETWEEN 1 AND 3
             ORDER BY h.tower DESC, h.tower_at LIMIT 10",
        )?;
        let heroes = heroes.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(heroes.collect::<Result<_, _>>()?)
    }

    fn write_hero(tx: &Transaction<'_>, hero: &net::Hero) -> Result<()> {
        let mut update = tx.prepare_cached(
            "UPDATE hero SET level = ?2, exp = ?3, map = ?4, x = ?5, y = ?6, hp = ?7, mp = ?8, silver = ?9,
                died_at = ?10, shackled_until = ?26, protected_until = ?11, profession = ?12, skills = ?13,
                pk_points = ?14, pk_mode = ?15, alt_on = ?16, subclasses = ?17,
                study = ?18, tree = ?19, donated = ?20, face = ?21, hair = ?22, spouse = ?23, last_booth = ?24, gift_day = ?25, market_from = ?27,
                tower = ?28, tower_left = ?29, tower_day = ?30, tower_at = ?31, honor_spent = ?32,
                forge_left = ?33, forge_day = ?34, lessons_left = ?35, lessons_day = ?36, horses = ?37 WHERE name = ?1",
        )?;
        let saved = update.execute(params![
            hero.name,
            hero.level,
            hero.exp as i64,
            hero.map.key(),
            hero.cell[0],
            hero.cell[1],
            hero.hp,
            hero.mp,
            hero.silver,
            hero.died_at,
            hero.protected_until,
            hero.profession,
            list(hero.skills.iter().copied()),
            hero.pk_points,
            hero.pk_mode.number(),
            hero.alt_on,
            list(hero.subclasses.joined.iter().map(|j| (&j.key, j.level))),
            hero.subclasses.study as i64,
            list(&hero.tree.0),
            hero.donated,
            hero.face,
            hero.hair,
            hero.spouse.as_deref().unwrap_or(""),
            postcard::to_stdvec(&hero.last_booth)?,
            hero.gift_day,
            hero.shackled_until,
            hero.market_from.map_or("", |map| map.key()),
            hero.tower.won,
            hero.tower.left,
            hero.tower.day,
            hero.tower_at,
            hero.honor_spent,
            hero.forge.left,
            hero.forge.day,
            hero.lessons.left,
            hero.lessons.day,
            hero.horses
        ])?;
        if saved != 1 {
            bail!("missing hero {}", hero.name);
        }
        // A hero that has yet to say what it carries keeps what it had.
        if !hero.bag.is_empty() || !hero.worn.is_empty() || !hero.alt.is_empty() {
            tx.prepare_cached("DELETE FROM item WHERE hero = ?1")?
                .execute([&hero.name])?;
            let mut add = tx.prepare_cached(
                "INSERT INTO item (hero, worn, slot, type, amount, bless, col, row) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for (worn, first, slots, positions) in [
                (false, 0, &hero.bag, None),
                (true, 0, &hero.worn, Some(&hero.worn_pos)),
                (true, net::WORN_SLOTS, &hero.alt, Some(&hero.alt_pos)),
            ] {
                for (slot, stack) in slots.iter().enumerate() {
                    if let Some([id, amount, bless]) = stack {
                        let [col, row] = positions
                            .and_then(|p| p.get(slot).copied())
                            .unwrap_or([0, 0]);
                        add.execute(params![
                            hero.name,
                            worn,
                            first + slot,
                            id,
                            amount,
                            bless,
                            col,
                            row
                        ])?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// Column `i`, kept with postcard; the default if there's nothing.
fn packed<T: Default>(
    r: &Row,
    i: usize,
    read: impl Fn(&[u8]) -> postcard::Result<T>,
) -> rusqlite::Result<T> {
    let Some(bytes) = r.get::<_, Option<Vec<u8>>>(i)? else {
        return Ok(T::default());
    };
    read(&bytes).map_err(|e| rusqlite::Error::FromSqlConversionFailure(i, Type::Blob, Box::new(e)))
}

/// `key:value` pairs, comma separated, as the hero table keeps what it knows and has joined.
fn list<K: Display, V: Display>(pairs: impl IntoIterator<Item = (K, V)>) -> String {
    let pairs = pairs
        .into_iter()
        .map(|(key, value)| format!("{key}:{value}"));
    pairs.collect::<Vec<_>>().join(",")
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
        let create = |name, platform| db.create(name, accounts[0], 10, 4, platform).unwrap();
        // The last begins with a Cyrillic letter.
        for name in ["", "Bir [GM]", "a\u{202e}b", "\u{410}dmin"] {
            assert_eq!(create(name, 0), Err("name_rules".into()));
        }
        // A platform taken or past the last gives the first free one.
        for (name, platform) in [("Bir", 2), ("Iki", 2), ("Üçğış", 9)] {
            assert_eq!(create(name, platform), Ok(name.to_string()));
        }
        assert_eq!(create("Dort", 0), Err("hero_limit".into()));
        assert_eq!(db.owned("bir", accounts[0])?, Some("Bir".to_string()));
        assert_eq!(db.owned("Bir", accounts[1])?, None);
        let names = |account| -> Result<Vec<Option<String>>> {
            Ok(db
                .roster(account)?
                .0
                .into_iter()
                .map(|h| h.map(|h| h.name))
                .collect())
        };
        let (heroes, slots) = db.roster(accounts[0])?;
        assert_eq!(slots, 3);
        let some = |n: [&str; 3]| n.map(|n| (!n.is_empty()).then(|| n.to_string())).to_vec();
        assert_eq!(names(accounts[0])?, some(["Iki", "Üçğış", "Bir"]));
        let bir = heroes[2].as_ref().unwrap();
        assert_eq!((bir.level, bir.look.body), (1, 4));
        db.swap(accounts[0], 2, 0)?;
        assert_eq!(names(accounts[0])?, some(["Bir", "Üçğış", "Iki"]));
        assert_eq!(names(accounts[1])?, some(["", "", ""]));
        db.create("Bes", accounts[1], 10, 4, 1)?.unwrap();
        let worn = rules::gear::Inventory::starter(10).stacks().1;
        let kept = db.hero("Bes")?.unwrap().worn;
        assert!(kept.iter().any(Option::is_some) && worn.starts_with(&kept));
        db.swap(accounts[1], 1, 2)?;
        assert_eq!(names(accounts[1])?, some(["", "", "Bes"]));
        assert!(db.swap(accounts[1], 0, 3).is_err());
        assert_eq!(
            db.0.execute(
                "INSERT INTO account (email, password) VALUES ('x@example.org', '')",
                []
            )?,
            1
        );
        assert_eq!(
            db.create("Bir", db.0.last_insert_rowid(), 10, 4, 0)?,
            Err("name_taken".into())
        );
        assert_ne!(db.role(accounts[0])?, net::Role::Banned);
        store::set_role(&db.0, "one@example.org", net::Role::Banned)?;
        assert_eq!(db.role(accounts[0])?, net::Role::Banned);
        Ok(())
    }

    fn one_hero() -> Result<Db> {
        let db = Db::open(Path::new(":memory:"))?;
        db.0.execute(
            "INSERT INTO account (id, email, password) VALUES (1, 'a@example.org', '')",
            [],
        )?;
        db.create("Bir", 1, 10, 4, 0)?.unwrap();
        Ok(db)
    }

    #[test]
    fn a_hero_comes_back_as_it_was_saved() -> Result<()> {
        let mut db = one_hero()?;
        let mut hero = db.hero("Bir")?.unwrap();
        (hero.level, hero.exp, hero.hp, hero.mp) = (99, u64::from(u32::MAX) * 8, 1234, 56);
        (hero.silver, hero.donated) = (2_000_000_000, 40_000_000_000);
        (hero.map, hero.cell) = (net::MapId::by_key("desert_city").unwrap(), [549, 654]);
        (hero.died_at, hero.protected_until) = (1, 1_900_000_000_000);
        (hero.pk_points, hero.pk_mode) = (30, net::PkMode::Team);
        (hero.face, hero.hair) = (7, 415);
        hero.spouse = Some("İpek".into());
        hero.subclasses = store::subclasses(&format!("{}:3", data::get().subclasses[0].key), 70);
        assert_eq!(hero.subclasses.joined.len(), 1);
        hero.bag = vec![None; net::BAG_SLOTS];
        hero.bag[0] = Some([130009, 1, 7]);
        hero.bag[net::BAG_SLOTS - 1] = Some([1050000, 321, 0]);
        hero.worn = vec![None; net::WORN_SLOTS];
        hero.worn[net::WORN_SLOTS - 1] = Some([410009, 1, 3]);
        hero.worn_pos = vec![[0, 0]; net::WORN_SLOTS];
        hero.worn_pos[net::WORN_SLOTS - 1] = [1, 2];
        (hero.alt, hero.alt_pos, hero.alt_on) = (hero.worn.clone(), hero.worn_pos.clone(), true);
        hero.bank.silver = 9;
        hero.bank.tabs.push(net::BankTab::new(2));
        hero.bank.tabs[1].slots[99] = Some([1050000, 5, 0]);
        hero.last_booth = vec![net::BoothEntry {
            cell: 3,
            source: net::BankSlot::Tab(1, 99),
            stack: [1050000, 5, 0],
            price: 700,
        }];
        db.save_items(&[&hero], Some((1, &hero.bank)))?;
        assert_eq!(
            format!("{:#?}", db.hero("bir")?.unwrap()),
            format!("{hero:#?}")
        );
        Ok(())
    }

    #[test]
    fn a_hero_whose_map_is_gone_comes_back_at_the_start() -> Result<()> {
        let db = one_hero()?;
        db.0.execute("UPDATE hero SET map = 'atlantis', x = 900, y = 900", [])?;
        let hero = db.hero("Bir")?.unwrap();
        let home = data::get().home();
        assert_eq!((hero.map, hero.cell), (home.map, home.at));
        Ok(())
    }
}
