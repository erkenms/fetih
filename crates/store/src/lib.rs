pub mod log;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use argon2::Argon2;
use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use net::Role;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use sha2::{Digest, Sha256};

pub const DEFAULT_DB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../state/fetih.db");

/// The version of `TABLES`. The deploy script reads this line.
const SCHEMA: i64 = 38;

/// The oldest version players' data may be in.
const OLDEST: i64 = 14;

/// SQL that takes a database from each version to the next, from `OLDEST` on. Never changed once
/// released. All run in one transaction, with foreign keys checked only at its end.
const STEPS: &[&str] = &[
    "UPDATE present SET kind = 'tea' WHERE kind = 'beer'",
    "DELETE FROM item WHERE type / 1000 IN (614, 616)",
    "ALTER TABLE ticket ADD COLUMN key BLOB NOT NULL DEFAULT X''",
    SHARE_BANKS,
    "ALTER TABLE hero ADD COLUMN market_from TEXT NOT NULL DEFAULT ''",
    "ALTER TABLE hero ADD COLUMN leaves INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE account ADD COLUMN hunt_left INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE account ADD COLUMN hunt_day INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE account ADD COLUMN saddles_left INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE account ADD COLUMN saddles_day INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE hero ADD COLUMN tower INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN tower_left INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN tower_day INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN tower_at INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE hero ADD COLUMN honor_spent INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN forge_left INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN forge_day INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN lessons_left INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN lessons_day INTEGER NOT NULL DEFAULT 0;
     CREATE TABLE guild_member (
        place INTEGER PRIMARY KEY AUTOINCREMENT,
        hero TEXT NOT NULL UNIQUE REFERENCES hero (name) COLLATE NOCASE,
        guild TEXT NOT NULL,
        week INTEGER NOT NULL DEFAULT 0,
        kills INTEGER NOT NULL DEFAULT 0,
        kills_before INTEGER NOT NULL DEFAULT 0
     );
     CREATE TABLE guild_of_week (
        week INTEGER PRIMARY KEY,
        guild TEXT NOT NULL
     );
     UPDATE arena SET honor = honor + 1000 * min(today_wins, 5)
        WHERE day = (unixepoch() + 3 * 3600) / 86400;",
    "UPDATE hero SET
        tree = trim(replace(',' || tree, ',cyclone:', ',death_blow:'), ','),
        skills = trim(replace(',' || skills, ',1110:', ',31021:'), ',')",
    "ALTER TABLE hero ADD COLUMN horses INTEGER NOT NULL DEFAULT 0",
    "UPDATE hero SET
        tree = trim(replace(replace(',' || tree, ',reflect:', ',earth_splitter:'), ',fire_of_hell:', ',fire_wall:'), ','),
        skills = trim(replace(replace(',' || skills, ',3060:', ',31022:'), ',1165:', ',31023:'), ',')",
    "DROP TABLE guild_member;
     DROP TABLE guild_of_week",
    "ALTER TABLE hero DROP COLUMN forge_left;
     ALTER TABLE hero DROP COLUMN forge_day",
    // It was counted in sixtieths of a kill.
    "UPDATE account SET hunt_left = (hunt_left + 59) / 60",
    // Of kills it became one of jars.
    "UPDATE account SET hunt_left = min(9, (hunt_left + 50) / 100);
     ALTER TABLE hero ADD COLUMN jar_prey INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN jar_souls INTEGER NOT NULL DEFAULT 0",
    // One jar a day, bigger.
    "UPDATE account SET hunt_left = min(1, hunt_left);
     UPDATE hero SET jar_prey = 0, jar_souls = 0;
     ALTER TABLE hero ADD COLUMN jar_holds INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE hero ADD COLUMN errand INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE hero ADD COLUMN shows_role INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE broadcast ADD COLUMN role INTEGER NOT NULL DEFAULT 1;
     ALTER TABLE account ADD COLUMN muted_until INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE account ADD COLUMN remind_at INTEGER NOT NULL DEFAULT 1;
     CREATE TABLE link (
        digest TEXT PRIMARY KEY,
        account INTEGER NOT NULL REFERENCES account(id),
        email TEXT NOT NULL,
        reset INTEGER NOT NULL,
        made INTEGER NOT NULL
     );",
    "ALTER TABLE hero ADD COLUMN flag TEXT NOT NULL DEFAULT ''",
    // A worn slot more: the alternate set's stand one further. Around zero, as no two may meet.
    "UPDATE item SET slot = -slot - 1 WHERE worn AND slot >= 12;
     UPDATE item SET slot = -slot WHERE slot < 0",
    WARDROBES,
];
const WARDROBES: &str = "ALTER TABLE account ADD COLUMN wardrobe BLOB;
     ALTER TABLE hero ADD COLUMN outfit TEXT NOT NULL DEFAULT ''";

/// The looks that heroes wore go into their accounts' wardrobes, and the slots after theirs move
/// up, around zero, as no two may meet.
fn fill_wardrobes(t: &Connection) -> Result<()> {
    let now = t.query_row("SELECT unixepoch() * 1000.0", [], |r| r.get(0))?;
    let mut worn = t.prepare(
        "SELECT h.account, h.name, i.type, i.amount, i.bless FROM item i JOIN hero h ON i.hero = h.name
         WHERE i.worn AND i.slot IN (7, 8, 11, 12) ORDER BY h.account, h.name",
    )?;
    let rows = worn.query_map([], |r| {
        let stack = [item_id(r.get(2)?), r.get(3)?, r.get(4)?];
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, stack))
    })?;
    let mut wardrobes = BTreeMap::<i64, rules::looks::Wardrobe>::new();
    let mut outfits = BTreeMap::<String, net::Outfit>::new();
    for row in rows {
        let (account, hero, stack) = row?;
        let stack = rules::gear::Stack::from(stack);
        if let Some(part) = rules::looks::Part::of(stack.id) {
            let wardrobe = wardrobes.entry(account).or_default();
            wardrobe.add(stack.id, stack.lease, now);
            outfits.entry(hero).or_default()[part as usize] = Some(stack.id);
        }
    }
    for (account, wardrobe) in wardrobes {
        t.execute(
            "UPDATE account SET wardrobe = ? WHERE id = ?",
            params![postcard::to_stdvec(&wardrobe)?, account],
        )?;
    }
    for (hero, looks) in outfits {
        t.execute(
            "UPDATE hero SET outfit = ? WHERE name = ?",
            params![outfit_list(&looks), hero],
        )?;
    }
    t.execute_batch(
        "DELETE FROM item WHERE worn AND slot IN (7, 8, 11, 12);
         UPDATE item SET slot = -(slot - iif(slot < 13, 2, 4)) WHERE worn AND slot > 8;
         UPDATE item SET slot = -slot WHERE slot < 0",
    )?;
    Ok(())
}
const SHARE_BANKS: &str = "ALTER TABLE account ADD COLUMN bank BLOB";

fn share_banks(t: &Connection) -> Result<()> {
    let mut accounts = t.prepare("SELECT DISTINCT account FROM hero WHERE bank IS NOT NULL")?;
    let mut heroes = t.prepare(
        "SELECT name, bank, last_booth FROM hero WHERE account = ? AND bank IS NOT NULL ORDER BY created, rowid",
    )?;
    for id in accounts.query_map([], |r| r.get::<_, i64>(0))? {
        let id = id?;
        let mut shared = net::Bank {
            silver: 0,
            tabs: Vec::new(),
        };
        let mut rows = heroes.query([id])?;
        while let Some(row) = rows.next()? {
            // Postcard's unsigned varints also read the old u32 balances as u64.
            let mut bank: net::Bank = postcard::from_bytes(row.get_ref(1)?.as_blob()?)?;
            shared.silver += bank.silver;
            // The ultimates' weapons, items no more.
            for slot in bank.tabs.iter_mut().flat_map(|tab| &mut tab.slots) {
                slot.take_if(|[id, ..]| matches!(*id / 1000, 614 | 616));
            }
            if bank.tabs.len() == 1
                && bank.tabs[0].name == "1"
                && bank.tabs[0].slots.iter().all(Option::is_none)
            {
                bank.tabs.clear();
            }
            let offset = shared.tabs.len();
            if (offset > 0 || bank.tabs.is_empty())
                && let Some(bytes) = row.get::<_, Option<Vec<u8>>>(2)?
            {
                let mut entries: Vec<net::BoothEntry> = postcard::from_bytes(&bytes)?;
                entries.retain_mut(|entry| match &mut entry.source {
                    net::BankSlot::Bag(_) => true,
                    net::BankSlot::Tab(tab, _) if *tab < bank.tabs.len() => {
                        *tab += offset;
                        true
                    }
                    _ => false,
                });
                t.execute(
                    "UPDATE hero SET last_booth = ? WHERE name = ?",
                    params![postcard::to_stdvec(&entries)?, row.get::<_, String>(0)?],
                )?;
            }
            for (i, mut tab) in bank.tabs.into_iter().enumerate() {
                if tab.name == (i + 1).to_string() {
                    tab.name = (offset + i + 1).to_string();
                }
                shared.tabs.push(tab);
            }
        }
        if shared.tabs.is_empty() {
            shared.tabs.push(net::BankTab::new(1));
        }
        t.execute(
            "UPDATE account SET bank = ? WHERE id = ?",
            params![postcard::to_stdvec(&shared)?, id],
        )?;
    }
    Ok(())
}

const _: () = assert!(OLDEST + STEPS.len() as i64 == SCHEMA);

/// A new database.
const TABLES: &str = "
CREATE TABLE account (
    id INTEGER PRIMARY KEY,
    email TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password TEXT NOT NULL,
    -- net::Role's number: 0 banned, 1 player, 2 verified, 3 moderator, 4 game master.
    role INTEGER NOT NULL DEFAULT 1,
    bank BLOB,
    -- rules::hunt::Pool, its day counted as `present.day` is.
    hunt_left INTEGER NOT NULL DEFAULT 0,
    hunt_day INTEGER NOT NULL DEFAULT 0,
    -- rules::saddle::Saddles, its day counted the same way.
    saddles_left INTEGER NOT NULL DEFAULT 0,
    saddles_day INTEGER NOT NULL DEFAULT 0,
    -- In Unix milliseconds.
    muted_until INTEGER NOT NULL DEFAULT 0,
    -- When the game next asks to confirm the e-mail address, in Unix seconds; 0 once confirmed.
    remind_at INTEGER NOT NULL DEFAULT 1,
    -- rules::looks::Wardrobe.
    wardrobe BLOB
);
-- Links sent by e-mail, kept by their keys' SHA-256. They work while the account has `email`.
CREATE TABLE link (
    digest TEXT PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account(id),
    email TEXT NOT NULL,
    -- Whether it sets a new password, or only confirms the address.
    reset INTEGER NOT NULL,
    made INTEGER NOT NULL
);
-- Website logins and game tickets, kept by their tokens' SHA-256.
CREATE TABLE session (
    digest TEXT PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account(id),
    expires INTEGER NOT NULL
);
CREATE TABLE ticket (
    digest TEXT PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account(id),
    expires INTEGER NOT NULL,
    key BLOB NOT NULL DEFAULT X''
);
CREATE TABLE hero (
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
    last_booth BLOB,
    study INTEGER NOT NULL DEFAULT 0,
    -- Which of the hero select screen's platforms it stands on, from the left.
    platform INTEGER NOT NULL DEFAULT 0,
    created INTEGER NOT NULL DEFAULT (unixepoch()),
    -- The map it came to the market from.
    market_from TEXT NOT NULL DEFAULT '',
    -- When it is deleted, its player having asked for that; 0 if not.
    leaves INTEGER NOT NULL DEFAULT 0,
    -- rules::tower::Tower, its day counted as `present.day` is, and when it won its highest floor.
    tower INTEGER NOT NULL DEFAULT 0,
    tower_left INTEGER NOT NULL DEFAULT 0,
    tower_day INTEGER NOT NULL DEFAULT 0,
    tower_at INTEGER NOT NULL DEFAULT 0,
    -- Of the honor its arena rows say it earned.
    honor_spent INTEGER NOT NULL DEFAULT 0,
    lessons_left INTEGER NOT NULL DEFAULT 0,
    lessons_day INTEGER NOT NULL DEFAULT 0,
    -- One more than the horses it brought back to the trainer; 0 if it isn't after them.
    horses INTEGER NOT NULL DEFAULT 0,
    -- rules::hunt::Jar.
    jar_prey INTEGER NOT NULL DEFAULT 0,
    jar_souls INTEGER NOT NULL DEFAULT 0,
    jar_holds INTEGER NOT NULL DEFAULT 0,
    -- rules::errand's number; 0 once all are done.
    errand INTEGER NOT NULL DEFAULT 0,
    -- Whether others are told that it is a game master's.
    shows_role INTEGER NOT NULL DEFAULT 0,
    -- Of rules::hero::COUNTRIES; empty for none.
    flag TEXT NOT NULL DEFAULT '',
    -- rules::looks::Outfit: an item type for each part, 0 for none, comma separated.
    outfit TEXT NOT NULL DEFAULT ''
);
CREATE TABLE item (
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
CREATE INDEX hero_account ON hero(account);
CREATE TABLE game_status (
    id INTEGER PRIMARY KEY CHECK(id=1),
    online INTEGER NOT NULL,
    updated INTEGER NOT NULL
);
CREATE TABLE broadcast (
    id INTEGER PRIMARY KEY,
    position INTEGER NOT NULL,
    sender TEXT NOT NULL,
    body TEXT NOT NULL,
    addition INTEGER NOT NULL DEFAULT 0,
    -- The sender's as others saw it then.
    role INTEGER NOT NULL DEFAULT 1
);
-- Flowers and gifts given: data::Present's key, and the day in Istanbul since 1970.
CREATE TABLE present (
    receiver TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
    sender TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
    kind TEXT NOT NULL,
    day INTEGER NOT NULL,
    amount INTEGER NOT NULL,
    PRIMARY KEY (receiver, sender, kind, day)
);
CREATE INDEX present_day ON present(day);
CREATE TABLE arena (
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
";

const BUSY: Duration = Duration::from_secs(5);

/// How long a website login lasts, in seconds: one the browser forgets when closed, and one
/// it is asked to remember.
pub const SESSION_LIFE: i64 = 24 * 60 * 60;
pub const REMEMBERED_LIFE: i64 = 90 * 24 * 60 * 60;

/// How long the game client has to use a ticket from the website, in seconds.
const TICKET_LIFE: i64 = 60;

/// How long the links sent by e-mail work, in seconds.
const CONFIRM_LIFE: i64 = 7 * 24 * 60 * 60;
const RESET_LIFE: i64 = 60 * 60;

/// How many links an account is sent in an hour.
const LINKS: i64 = 5;

/// Seconds between two times the game asks to confirm an address, the first after signing up.
const REMIND_EVERY: i64 = 24 * 60 * 60;

/// What a hero holds of the passive tree, as kept: node key:rank, comma separated.
pub fn tree(list: &str) -> net::Tree {
    let held = list.split(',').filter_map(|entry| {
        let (key, rank) = entry.split_once(':')?;
        Some((key.into(), rank.parse().ok()?))
    });
    net::Tree(held.collect())
}

pub fn outfit(list: &str) -> net::Outfit {
    let mut ids = list.split(',').map(|id| id.parse().ok());
    std::array::from_fn(|_| ids.next().flatten().filter(|&id| id != 0).map(item_id))
}

pub fn outfit_list(outfit: &net::Outfit) -> String {
    outfit.map(|id| id.unwrap_or(0).to_string()).join(",")
}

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

/// `name` with its case and its dotless i's put aside: two heroes' names differ in more.
pub fn fold(name: &str) -> String {
    name.replace(['İ', 'I', 'ı'], "i").to_lowercase()
}

/// What the heroes of an account share in the warehouse, as `account.bank` keeps it.
pub fn bank(bytes: &[u8]) -> Result<net::Bank> {
    Ok(postcard::from_bytes(bytes)?)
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

/// Opens the database, made if there's none and upgraded if it's older. Server and website may
/// do this to one file at the same moment.
pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut c = connect(path)?;
    upgrade(&mut c, STEPS).with_context(|| format!("can't open {}", path.display()))?;
    c.pragma_update(None, "journal_mode", "wal")?;
    c.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(c)
}

fn upgrade(c: &mut Connection, steps: &[&str]) -> Result<()> {
    let newest = OLDEST + steps.len() as i64;
    // Another process may be busy with a long step.
    c.busy_timeout(Duration::from_secs(60))?;
    // Else dropping a table to rebuild it deletes its rows' children; no effect in a transaction.
    c.pragma_update(None, "foreign_keys", false)?;
    let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i64 = t.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let tables: i64 = t.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
    if version == 0 && tables == 0 {
        t.execute_batch(TABLES)?;
    } else if version > newest {
        bail!(
            "its schema {version} is newer than {newest}, the newest this build knows: run a newer build"
        );
    } else if version < OLDEST {
        bail!(
            "its schema {version} is from development, before {OLDEST}, and can't be upgraded: delete it to start again"
        );
    } else {
        for (from, step) in (OLDEST..).zip(steps).skip((version - OLDEST) as usize) {
            t.execute_batch(step)
                .with_context(|| format!("upgrading schema {from} to {}", from + 1))?;
            if *step == SHARE_BANKS {
                share_banks(&t)?;
                t.execute_batch("ALTER TABLE hero DROP COLUMN bank")?;
            }
            if *step == WARDROBES {
                fill_wardrobes(&t)?;
            }
        }
        if version < newest {
            let lost: i64 =
                t.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                    r.get(0)
                })?;
            if lost > 0 {
                bail!(
                    "upgrading schema {version} to {newest} leaves {lost} rows without their parent"
                );
            }
        }
    }
    if version != newest {
        t.pragma_update(None, "user_version", newest)?;
    }
    t.commit()?;
    c.pragma_update(None, "foreign_keys", true)?;
    c.busy_timeout(BUSY)?;
    Ok(())
}

pub fn connect(path: &Path) -> Result<Connection> {
    let c = Connection::open(path)?;
    c.pragma_update(None, "foreign_keys", true)?;
    c.busy_timeout(BUSY)?;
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
        // As slow as a wrong password: no telling who has an account.
        hash_password(password)?;
        return Ok(Err("wrong_password"));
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

/// The account of `email`, if it has one.
pub fn account(c: &Connection, email: &str) -> Result<Option<i64>> {
    let sql = "SELECT id FROM account WHERE email = ?";
    Ok(c.query_row(sql, [email], |r| r.get(0)).optional()?)
}

/// Makes an account; none if `email` has one.
pub fn register(c: &Connection, email: &str, password: &str) -> Result<Option<i64>> {
    Ok(c.query_row(
        "INSERT INTO account (email, password, remind_at) VALUES (?, ?, unixepoch() + ?)
         ON CONFLICT (email) DO NOTHING RETURNING id",
        params![email, hash_password(password)?, REMIND_EVERY],
        |r| r.get(0),
    )
    .optional()?)
}

pub fn confirmed(c: &Connection, account: i64) -> Result<bool> {
    let sql = "SELECT remind_at = 0 FROM account WHERE id = ?";
    Ok(c.query_row(sql, [account], |r| r.get(0))?)
}

/// Whether to ask `account` now to confirm its address: at most once in [`REMIND_EVERY`].
pub fn remind(c: &Connection, account: i64) -> Result<bool> {
    Ok(c.execute(
        "UPDATE account SET remind_at = unixepoch() + ?
         WHERE id = ? AND remind_at BETWEEN 1 AND unixepoch()",
        params![REMIND_EVERY, account],
    )? > 0)
}

/// Gives an account that hasn't confirmed its address another; false if that one is taken.
pub fn change_email(c: &Connection, account: i64, email: &str) -> Result<bool> {
    Ok(c.execute(
        "UPDATE OR IGNORE account SET email = ? WHERE id = ? AND remind_at > 0",
        params![email, account],
    )? > 0)
}

/// Gives `account` another address, which it then has to confirm, and ends its links; false if that
/// one is taken.
pub fn give_email(c: &Connection, account: i64, email: &str) -> Result<bool> {
    let given = c.execute(
        "UPDATE OR IGNORE account SET email = ?, remind_at = unixepoch() + ? WHERE id = ?",
        params![email, REMIND_EVERY, account],
    )? > 0;
    if given {
        c.execute("DELETE FROM link WHERE account = ?", [account])?;
    }
    Ok(given)
}

/// The key of a new link for `email`, to set a new password or only to confirm the address.
/// None if it has no account, a banned one, or was sent [`LINKS`] in the last hour.
pub fn new_link(c: &Connection, email: &str, reset: bool) -> Result<Option<String>> {
    let key = random_token();
    c.execute(
        "DELETE FROM link WHERE made <= unixepoch() - ?",
        [CONFIRM_LIFE],
    )?;
    let made = c.execute(
        "INSERT INTO link SELECT ?1, id, email, ?2, unixepoch() FROM account
         WHERE email = ?3 AND role != ?4 AND ?5 >
            (SELECT count(*) FROM link WHERE account = account.id AND made > unixepoch() - 3600)",
        params![digest(&key), reset, email, Role::Banned.number(), LINKS],
    )?;
    Ok((made > 0).then_some(key))
}

/// The account whose link has `key`, if it still works.
pub fn link(c: &Connection, key: &str, reset: bool) -> Result<Option<i64>> {
    let life = if reset { RESET_LIFE } else { CONFIRM_LIFE };
    Ok(c.query_row(
        "SELECT a.id FROM link l JOIN account a ON a.id = l.account AND a.email = l.email
         WHERE l.digest = ? AND l.reset = ? AND l.made > unixepoch() - ?",
        params![digest(key), reset, life],
        |r| r.get(0),
    )
    .optional()?)
}

pub fn confirm(c: &Connection, key: &str) -> Result<Option<i64>> {
    let Some(account) = link(c, key, false)? else {
        return Ok(None);
    };
    c.execute("UPDATE account SET remind_at = 0 WHERE id = ?", [account])?;
    Ok(Some(account))
}

/// Gives the account of a reset link to who reads its e-mail: a new password, a confirmed
/// address, and no login or link from before.
pub fn reset_password(c: &Connection, key: &str, password: &str) -> Result<Option<i64>> {
    let hash = hash_password(password)?;
    let t = Transaction::new_unchecked(c, TransactionBehavior::Immediate)?;
    let Some(account) = link(&t, key, true)? else {
        return Ok(None);
    };
    t.execute(
        "UPDATE account SET password = ?, remind_at = 0 WHERE id = ?",
        params![hash, account],
    )?;
    t.execute("DELETE FROM link WHERE account = ?", [account])?;
    end_other_sessions(&t, account, "")?;
    t.commit()?;
    Ok(Some(account))
}

/// Sets the role of the account `email`; false if there's none.
pub fn set_role(c: &Connection, email: &str, role: Role) -> Result<bool> {
    Ok(c.execute(
        "UPDATE account SET role = ? WHERE email = ?",
        params![role.number(), email],
    )? > 0)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex(&bytes)
}

/// A website login lasting `life` seconds.
pub fn new_session(c: &Connection, account: i64, life: i64) -> Result<String> {
    let token = random_token();
    c.execute("DELETE FROM session WHERE expires <= unixepoch()", [])?;
    c.execute(
        "INSERT INTO session VALUES (?, ?, unixepoch() + ?)",
        params![digest(&token), account, life],
    )?;
    Ok(token)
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

/// Ends every session of `account` but the one `token` keeps, and its unused tickets.
pub fn end_other_sessions(c: &Connection, account: i64, token: &str) -> Result<()> {
    c.execute(
        "DELETE FROM session WHERE account = ? AND digest != ?",
        params![account, digest(token)],
    )?;
    c.execute("DELETE FROM ticket WHERE account = ?", [account])?;
    Ok(())
}

/// A ticket the game client hands the game server instead of the password.
pub fn new_ticket(c: &Connection, account: i64) -> Result<String> {
    let token = random_token();
    let id = hex(&net::link::ticket_id(&token));
    let key = net::link::ticket_key(&token);
    c.execute("DELETE FROM ticket WHERE expires <= unixepoch()", [])?;
    c.execute(
        "INSERT INTO ticket VALUES (?, ?, unixepoch() + ?, ?)",
        params![id, account, TICKET_LIFE, key.as_slice()],
    )?;
    Ok(token)
}

/// The handshake key for an unexpired ticket, without consuming it.
pub fn ticket_key(c: &Connection, id: &[u8; 32]) -> Result<Option<[u8; 32]>> {
    let bytes: Option<Vec<u8>> = c
        .query_row(
            "SELECT key FROM ticket WHERE digest = ? AND expires > unixepoch()",
            [hex(id)],
            |r| r.get(0),
        )
        .optional()?;
    Ok(bytes.and_then(|b| b.try_into().ok()))
}

/// The account a ticket is for, using it up.
pub fn redeem(c: &Connection, ticket: &str) -> Result<Option<i64>> {
    Ok(c.query_row(
        "DELETE FROM ticket WHERE digest = ? AND expires > unixepoch() RETURNING account",
        [hex(&net::link::ticket_id(ticket))],
        |r| r.get(0),
    )
    .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Barrier;

    #[test]
    fn tickets_and_sessions_open_only_their_account() -> Result<()> {
        let c = open(Path::new(":memory:"))?;
        c.execute(
            "INSERT INTO account (email, password) VALUES ('a@b.co', ?)",
            [hash_password("password")?],
        )?;
        assert_eq!(
            authenticate(&c, "x@b.co", "password")?.err(),
            Some("wrong_password")
        );
        assert_eq!(
            authenticate(&c, "A@B.co", "wrong")?.err(),
            Some("wrong_password")
        );
        let id = authenticate(&c, "A@B.co", "password")?.unwrap();

        let ticket = new_ticket(&c, id)?;
        assert_eq!(ticket_key(&c, &net::link::ticket_id("nonsense"))?, None);
        assert_eq!(
            ticket_key(&c, &net::link::ticket_id(&ticket))?,
            Some(net::link::ticket_key(&ticket))
        );
        assert_eq!(redeem(&c, "nonsense")?, None);
        assert_eq!(redeem(&c, &ticket)?, Some(id));
        assert_eq!(ticket_key(&c, &net::link::ticket_id(&ticket))?, None);
        assert_eq!(redeem(&c, &ticket)?, None);

        let one = new_session(&c, id, SESSION_LIFE)?;
        let two = new_session(&c, id, SESSION_LIFE)?;
        let stored: String = c.query_row("SELECT digest FROM session LIMIT 1", [], |r| r.get(0))?;
        assert!(stored != one && stored != two);
        let ticket = new_ticket(&c, id)?;
        end_other_sessions(&c, id, &two)?;
        assert_eq!(redeem(&c, &ticket)?, None);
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

    /// A database file of version 14 with a hero and an item, deleted at the end.
    struct Old(PathBuf);

    impl Old {
        fn new(test: &str) -> Result<Self> {
            let name = format!("fetih-store-{test}-{}.db", std::process::id());
            let old = Self(std::env::temp_dir().join(name));
            old.delete();
            let c = connect(&old.0)?;
            c.pragma_update(None, "journal_mode", "wal")?;
            c.execute_batch(include_str!("schema_14.sql"))?;
            c.execute_batch(
                "INSERT INTO account (id, email, password) VALUES (1, 'a@b.co', '');
                 INSERT INTO hero (name, account, profession, level, exp, map, x, y, hp, mp)
                 VALUES ('Eski', 1, 10, 42, 7, 'twin_city', 1, 2, 3, 4);
                 INSERT INTO item (hero, worn, slot, type, amount) VALUES ('Eski', 0, 1, 5, 6);
                 INSERT INTO present (receiver, sender, kind, day, amount)
                 VALUES ('Eski', 'Eski', 'beer', 1, 9);
                 PRAGMA user_version = 14;",
            )?;
            Ok(old)
        }

        fn upgrade(&self, steps: &[&str]) -> Result<Connection> {
            let mut c = connect(&self.0)?;
            upgrade(&mut c, steps)?;
            Ok(c)
        }

        fn delete(&self) {
            for end in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{end}", self.0.display()));
            }
        }
    }

    impl Drop for Old {
        fn drop(&mut self) {
            self.delete();
        }
    }

    fn version(c: &Connection) -> Result<i64> {
        Ok(c.pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    fn count(c: &Connection, from: &str) -> Result<i64> {
        Ok(c.query_row(&format!("SELECT count(*) FROM {from}"), [], |r| r.get(0))?)
    }

    /// Every table and index as it was made, without comments, spaces and the quotes a rename adds.
    fn schema(c: &Connection) -> Result<Vec<String>> {
        let mut stmt = c.prepare("SELECT sql FROM sqlite_schema WHERE sql NOT NULL")?;
        let made = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut all = Vec::new();
        for sql in made {
            let bare = sql?
                .lines()
                .map(|l| l.split("--").next().unwrap())
                .collect::<String>();
            all.push(bare.replace([' ', '\t', '"'], ""));
        }
        all.sort();
        Ok(all)
    }

    const ADD: &str = "ALTER TABLE hero ADD COLUMN title TEXT NOT NULL DEFAULT 'yok'";
    const REBUILD: &str = "
        CREATE TABLE account_new (
            id INTEGER PRIMARY KEY,
            email TEXT NOT NULL UNIQUE COLLATE NOCASE,
            password TEXT NOT NULL,
            role INTEGER NOT NULL DEFAULT 1 CHECK (role < 5)
        );
        INSERT INTO account_new SELECT * FROM account;
        DROP TABLE account;
        ALTER TABLE account_new RENAME TO account;";

    #[test]
    fn an_upgraded_database_has_the_tables_of_a_new_one() -> Result<()> {
        let old = Old::new("same")?;
        let upgraded = open(&old.0)?;
        let new = open(Path::new(":memory:"))?;
        assert_eq!(schema(&upgraded)?, schema(&new)?);
        assert_eq!((version(&upgraded)?, version(&new)?), (SCHEMA, SCHEMA));
        assert_eq!(count(&upgraded, "hero JOIN item ON hero = name")?, 1);
        assert_eq!(
            count(&upgraded, "present WHERE kind = 'tea' AND amount = 9")?,
            1
        );
        Ok(())
    }

    #[test]
    fn an_upgrade_keeps_the_rows() -> Result<()> {
        let old = Old::new("keeps")?;
        assert_eq!(version(&old.upgrade(&[ADD])?)?, 15);
        // Only the second step is missing now.
        let c = old.upgrade(&[ADD, REBUILD])?;
        assert_eq!(version(&c)?, 16);
        let kept = "account a JOIN hero h ON h.account = a.id JOIN item i ON i.hero = h.name
                    WHERE email = 'a@b.co' AND level = 42 AND title = 'yok' AND amount = 6";
        assert_eq!(count(&c, kept)?, 1);
        assert!(c.execute("DELETE FROM account", []).is_err());

        let like_new = Connection::open_in_memory()?;
        like_new.execute_batch(
            &include_str!("schema_14.sql")
                .replace("DEFAULT 1\n", "DEFAULT 1 CHECK (role < 5)\n")
                .replace(
                    "DEFAULT (unixepoch())\n",
                    "DEFAULT (unixepoch()),\ntitle TEXT NOT NULL DEFAULT 'yok'\n",
                ),
        )?;
        assert_eq!(schema(&c)?, schema(&like_new)?);
        Ok(())
    }

    #[test]
    fn a_failed_upgrade_changes_nothing() -> Result<()> {
        let old = Old::new("fails")?;
        let c = connect(&old.0)?;
        let before = schema(&c)?;
        for broken in [
            "DELETE FROM item; INSERT INTO nowhere VALUES (1)",
            "DELETE FROM item; DELETE FROM account",
        ] {
            assert!(old.upgrade(&[ADD, broken]).is_err());
            assert_eq!(version(&c)?, 14);
            assert_eq!(schema(&c)?, before);
            assert_eq!((count(&c, "item")?, count(&c, "account")?), (1, 1));
        }
        Ok(())
    }

    #[test]
    fn a_file_of_an_unknown_schema_is_refused_and_left_alone() -> Result<()> {
        for (other, delete) in [(SCHEMA + 1, false), (OLDEST - 1, true), (0, true)] {
            let old = Old::new("unknown")?;
            let c = connect(&old.0)?;
            c.pragma_update(None, "journal_mode", "delete")?;
            c.pragma_update(None, "user_version", other)?;
            drop(c);
            let before = std::fs::read(&old.0)?;
            let refused = format!("{:#}", open(&old.0).unwrap_err());
            assert_eq!(refused.contains("delete it"), delete, "{refused}");
            assert!(std::fs::read(&old.0)? == before);
        }
        Ok(())
    }

    #[test]
    fn two_may_open_it_at_once() -> Result<()> {
        // Twice the same step would fail, so each upgrade ran once.
        let slow = "CREATE TABLE slow AS WITH RECURSIVE n(i) AS
                    (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 300000) SELECT i FROM n";
        for _ in 0..10 {
            let old = Old::new("twice")?;
            let both = Barrier::new(2);
            let one = || {
                both.wait();
                let c = old.upgrade(&[ADD, slow])?;
                anyhow::Ok((version(&c)?, count(&c, "slow")?))
            };
            std::thread::scope(|s| {
                let (a, b) = (s.spawn(one), s.spawn(one));
                for done in [a, b] {
                    assert_eq!(done.join().unwrap().unwrap(), (16, 300000));
                }
            });

            old.delete();
            let one = || {
                both.wait();
                version(&open(&old.0)?)
            };
            std::thread::scope(|s| {
                let (a, b) = (s.spawn(one), s.spawn(one));
                for done in [a, b] {
                    assert_eq!(done.join().unwrap().unwrap(), SCHEMA);
                }
            });
        }
        Ok(())
    }
}
