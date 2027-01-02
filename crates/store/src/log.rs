//! What happened, in `log.db` beside the game's database: apart from it, so that the backups stay
//! quick and nobody waits for it. Each process has one thread that writes; when it can't keep up,
//! rows are lost and counted, and the game goes on.

use std::collections::HashMap;
use std::fmt::Display;
use std::io::ErrorKind;
use std::net::IpAddr;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use rusqlite::{Connection, params};
use serde_json::{Map, Value};

/// Every `at` is in Unix milliseconds, every `account` an `account.id`; nothing here is an e-mail.
const TABLES: &str = "
-- One thing that happened.
CREATE TABLE IF NOT EXISTS event (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    -- 'server' or 'web'.
    source TEXT NOT NULL,
    -- 'info'; 'warn' is for a person to look at; 'error' is a fault of ours.
    level TEXT NOT NULL,
    -- What happened, in the past tense where it can be: 'joined', 'level_gained', 'save_failed'.
    kind TEXT NOT NULL,
    account INTEGER,
    hero TEXT COLLATE NOCASE,
    -- The other hero in it: who was whispered to, killed, muted, traded with.
    other TEXT COLLATE NOCASE,
    ip TEXT,
    map TEXT,
    x INTEGER,
    y INTEGER,
    -- The rest, a JSON object whose keys go with the kind.
    detail TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS event_at ON event(at);
CREATE INDEX IF NOT EXISTS event_kind ON event(kind, at);
CREATE INDEX IF NOT EXISTS event_hero ON event(hero, at);
CREATE INDEX IF NOT EXISTS event_other ON event(other, at) WHERE other IS NOT NULL;
CREATE INDEX IF NOT EXISTS event_account ON event(account, at);
CREATE INDEX IF NOT EXISTS event_ip ON event(ip, at) WHERE ip IS NOT NULL;
CREATE INDEX IF NOT EXISTS event_level ON event(at) WHERE level <> 'info';
CREATE INDEX IF NOT EXISTS event_forget ON event(at) WHERE ip IS NOT NULL;
-- Silver, honor and items a hero gained or lost. What only moves between its bag, its body and
-- its bank is no row, but for silver, which has a balance in each. Arrows shot are not here.
CREATE TABLE IF NOT EXISTS ledger (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    account INTEGER NOT NULL,
    hero TEXT NOT NULL COLLATE NOCASE,
    -- The order that did it ('shop_buy'), or what it came to ('trade', 'forge', 'pk_loss').
    cause TEXT NOT NULL,
    -- Who it came from or went to, if a hero.
    other TEXT COLLATE NOCASE,
    -- 'silver', 'bank_silver', 'honor' or 'item'.
    what TEXT NOT NULL,
    amount INTEGER NOT NULL,
    -- How much of it there is now; none for items.
    balance INTEGER,
    item INTEGER,
    plus INTEGER,
    bless INTEGER,
    bound INTEGER,
    progress INTEGER,
    points INTEGER,
    -- A steed's, 0xRRGGBB.
    colour INTEGER
);
CREATE INDEX IF NOT EXISTS ledger_at ON ledger(at);
CREATE INDEX IF NOT EXISTS ledger_hero ON ledger(hero, at);
CREATE INDEX IF NOT EXISTS ledger_account ON ledger(account, at);
CREATE INDEX IF NOT EXISTS ledger_item ON ledger(item, at) WHERE item IS NOT NULL;
-- What a hero in the world did in the `seconds` before `at`.
CREATE TABLE IF NOT EXISTS activity (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    seconds INTEGER NOT NULL,
    account INTEGER NOT NULL,
    hero TEXT NOT NULL COLLATE NOCASE,
    level INTEGER NOT NULL,
    map TEXT NOT NULL,
    x INTEGER NOT NULL,
    y INTEGER NOT NULL,
    silver INTEGER NOT NULL,
    bank_silver INTEGER NOT NULL,
    exp INTEGER NOT NULL,
    kills INTEGER NOT NULL,
    -- The mean time between two casts and its standard deviation, in ms: a person's varies.
    cast_gap INTEGER,
    cast_gap_dev INTEGER,
    -- How many of each order its client sent, and of each it was refused: a JSON object.
    counts TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS activity_at ON activity(at);
CREATE INDEX IF NOT EXISTS activity_hero ON activity(hero, at);
-- Each time a hero was in the world, from when it came to when it was last written.
CREATE TABLE IF NOT EXISTS play (
    began INTEGER NOT NULL,
    account INTEGER NOT NULL,
    hero TEXT NOT NULL COLLATE NOCASE,
    seconds INTEGER NOT NULL,
    -- Of those, the ones in which its player did something: a booth left open does nothing.
    active INTEGER NOT NULL,
    level_before INTEGER NOT NULL,
    level INTEGER NOT NULL,
    -- Whether in a browser, not the installed game.
    browser INTEGER NOT NULL,
    ip TEXT,
    PRIMARY KEY (account, hero, began)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS play_began ON play(began);
CREATE INDEX IF NOT EXISTS play_ip ON play(ip, began) WHERE ip IS NOT NULL;
CREATE INDEX IF NOT EXISTS play_forget ON play(began) WHERE ip IS NOT NULL;
-- A number measured each minute, for a graph: 'server.online', 'web.requests'.
CREATE TABLE IF NOT EXISTS sample (
    name TEXT NOT NULL,
    -- Which one of many, as the map of 'server.heroes'.
    label TEXT NOT NULL DEFAULT '',
    at INTEGER NOT NULL,
    value REAL NOT NULL,
    PRIMARY KEY (name, label, at)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS sample_at ON sample(at);
";

/// Which rows go after how many days, a few at a time: the other process writes too. All of `play`
/// and `sample` stays, and the events left out here. The privacy page says so too.
const KEPT: [(i64, &str); 7] = [
    (
        90,
        "DELETE FROM event WHERE id IN (SELECT id FROM event
            WHERE kind IN ('connection_failed', 'form_refused', 'client_fault') AND at < ? LIMIT 5000)",
    ),
    (
        365,
        "DELETE FROM event WHERE id IN (SELECT id FROM event
            WHERE kind = 'chat' AND at < ? LIMIT 5000)",
    ),
    (
        2 * 365,
        "DELETE FROM event WHERE id IN (SELECT id FROM event
            WHERE kind NOT IN ('registered', 'hero_created', 'hero_deleted', 'level_gained',
                'promoted', 'floor_won') AND at < ? LIMIT 5000)",
    ),
    (
        180,
        "DELETE FROM ledger WHERE id IN (SELECT id FROM ledger WHERE at < ? LIMIT 5000)",
    ),
    (
        90,
        "DELETE FROM activity WHERE id IN (SELECT id FROM activity WHERE at < ? LIMIT 5000)",
    ),
    // What stays longer than two years stays without the address.
    (
        2 * 365,
        "UPDATE event SET ip = NULL WHERE id IN (SELECT id FROM event INDEXED BY event_forget
            WHERE ip IS NOT NULL AND at < ? LIMIT 5000)",
    ),
    (
        2 * 365,
        "UPDATE play SET ip = NULL WHERE (account, hero, began) IN (SELECT account, hero, began
            FROM play INDEXED BY play_forget WHERE ip IS NOT NULL AND began < ? LIMIT 5000)",
    ),
];

/// Rows that may wait for the writer.
const WAITING: usize = 1 << 16;
/// How long the writer gathers rows for one transaction.
const GATHER: Duration = Duration::from_millis(500);
const MINUTE: Duration = Duration::from_secs(60);
/// The events of a kind that a process writes in a minute of nobody we know, so that a stranger
/// can't fill the disk.
const STRANGERS: u32 = 120;

static WRITER: OnceLock<(&str, SyncSender<Told>)> = OnceLock::new();
static LOST: AtomicU32 = AtomicU32::new(0);

enum Told {
    Event(Event),
    Ledger(i64, Entry),
    Activity(i64, Activity),
    Play(Play),
    Sample(&'static str, String, i64, f64),
    Flush(Sender<()>),
    Close(Sender<()>),
}

#[derive(Clone, Copy, PartialEq)]
enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    fn key(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// A row of `event`, written once it is `send`.
#[must_use]
pub struct Event {
    at: i64,
    level: Level,
    kind: &'static str,
    account: Option<i64>,
    hero: Option<String>,
    other: Option<String>,
    ip: Option<String>,
    place: Option<(String, [i32; 2])>,
    detail: Map<String, Value>,
}

fn event(level: Level, kind: &'static str) -> Event {
    Event {
        at: now(),
        level,
        kind,
        account: None,
        hero: None,
        other: None,
        ip: None,
        place: None,
        detail: Map::new(),
    }
}

pub fn info(kind: &'static str) -> Event {
    event(Level::Info, kind)
}

/// For a person to look at.
pub fn warn(kind: &'static str) -> Event {
    event(Level::Warn, kind)
}

/// A fault of ours, and why.
pub fn error(kind: &'static str, why: impl Display) -> Event {
    event(Level::Error, kind).with("error", why.to_string())
}

impl Event {
    pub fn account(mut self, account: i64) -> Self {
        self.account = Some(account);
        self
    }

    pub fn hero(mut self, name: &str) -> Self {
        self.hero = Some(name.into());
        self
    }

    pub fn other(mut self, name: &str) -> Self {
        self.other = Some(name.into());
        self
    }

    pub fn ip(mut self, ip: Option<IpAddr>) -> Self {
        self.ip = ip.map(|ip| ip.to_canonical().to_string());
        self
    }

    pub fn place(mut self, map: impl Display, cell: [i32; 2]) -> Self {
        self.place = Some((map.to_string(), cell));
        self
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.detail.insert(key.into(), value.into());
        self
    }

    pub fn send(self) {
        match WRITER.get() {
            Some(_) => tell(Told::Event(self)),
            None => self.print(),
        }
    }

    /// All but what players say.
    fn print(&self) {
        if self.kind == "chat" {
            return;
        }
        let names = [&self.hero, &self.other].into_iter().flatten();
        let names: String = names.map(|name| format!(" {name}")).collect();
        let detail = match self.detail.is_empty() {
            true => String::new(),
            false => format!(" {}", Value::Object(self.detail.clone())),
        };
        eprintln!("{} {}{names}{detail}", self.level.key(), self.kind);
    }
}

/// A row of `ledger`.
pub struct Entry {
    pub account: i64,
    pub hero: String,
    pub cause: &'static str,
    pub other: Option<String>,
    pub what: What,
    pub amount: i64,
}

pub enum What {
    Silver(u64),
    BankSilver(u64),
    Honor,
    Item {
        id: u32,
        plus: u32,
        bless: u32,
        bound: bool,
        progress: u32,
        points: u32,
        colour: [u8; 3],
    },
}

impl Entry {
    pub fn send(self) {
        tell(Told::Ledger(now(), self));
    }
}

/// A row of `activity`.
pub struct Activity {
    pub seconds: u32,
    pub account: i64,
    pub hero: String,
    pub level: u32,
    pub map: String,
    pub cell: [i32; 2],
    pub silver: u32,
    pub bank_silver: u64,
    pub exp: u64,
    pub kills: u32,
    /// The mean and the standard deviation.
    pub cast_gap: Option<[f64; 2]>,
    pub counts: Map<String, Value>,
}

impl Activity {
    pub fn send(self) {
        tell(Told::Activity(now(), self));
    }
}

/// A row of `play`, written anew each time it is sent.
pub struct Play {
    /// In Unix milliseconds.
    pub began: i64,
    pub account: i64,
    pub hero: String,
    pub seconds: u32,
    pub active: u32,
    pub level_before: u32,
    pub level: u32,
    pub browser: bool,
    pub ip: Option<IpAddr>,
}

impl Play {
    pub fn send(self) {
        tell(Told::Play(self));
    }
}

pub fn sample(name: &'static str, value: f64) {
    sample_of(name, "", value);
}

pub fn sample_of(name: &'static str, label: &str, value: f64) {
    tell(Told::Sample(name, label.into(), now(), value));
}

fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as i64)
}

fn tell(row: Told) {
    if let Some((_, writer)) = WRITER.get()
        && writer.try_send(row).is_err()
    {
        LOST.fetch_add(1, Relaxed);
    }
}

/// Waits until all that was told is written.
pub fn flush() {
    ask(Told::Flush);
}

/// As `flush`, and closes the file: nothing after it is written.
pub fn close() {
    ask(Told::Close);
}

fn ask(what: fn(Sender<()>) -> Told) {
    let Some((_, writer)) = WRITER.get() else {
        return;
    };
    let end = Instant::now() + Duration::from_secs(5);
    let (done, wait) = mpsc::channel();
    let mut row = what(done);
    while let Err(TrySendError::Full(back)) = writer.try_send(row) {
        if Instant::now() >= end {
            return;
        }
        row = back;
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = wait.recv_timeout(end.saturating_duration_since(Instant::now()));
}

/// Starts to log for this process, which is `source`, beside the game's database `db`, which is
/// there already; a panic is
/// logged too. Until then, and if the file can't be opened, nothing is written.
pub fn open(db: &Path, source: &'static str) {
    let path = db.with_file_name("log.db");
    let c = match own(&path, db).and_then(|()| connect(&path)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("no log in {}: {e:#}", path.display());
            return;
        }
    };
    let (writer, rows) = mpsc::sync_channel(WAITING);
    if WRITER.set((source, writer)).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("log".into())
        .spawn(move || write_all(c, &path, source, &rows));
    if let Err(e) = spawned {
        eprintln!("no log: {e}");
    }
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        hook(panic);
        if std::thread::current().name() != Some("log") {
            error("panicked", panic).send();
            flush();
        }
    }));
}

/// Makes a new log the game database's owner's: root may be first, with `--role`. SQLite gives the
/// files beside it the same owner.
fn own(path: &Path, db: &Path) -> Result<()> {
    // The server and the website may start together.
    match std::fs::File::create_new(path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(()),
        made => drop(made?),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, chown};
        let owner = std::fs::metadata(db)?;
        chown(path, Some(owner.uid()), Some(owner.gid()))?;
    }
    Ok(())
}

fn connect(path: &Path) -> Result<Connection> {
    let c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(30))?;
    c.pragma_update(None, "journal_mode", "wal")?;
    c.pragma_update(None, "synchronous", "NORMAL")?;
    c.execute_batch(TABLES)?;
    Ok(c)
}

fn write_all(mut c: Connection, path: &Path, source: &str, rows: &Receiver<Told>) {
    let mut strangers = HashMap::new();
    let mut minute = Instant::now();
    // The next time to delete what is old, and the rule of `KEPT` it is at.
    let (mut due, mut step) = (Instant::now() + MINUTE, 0);
    let mut batch = Vec::new();
    loop {
        let mut flushed = Vec::new();
        let mut closes = false;
        let end = Instant::now() + GATHER;
        loop {
            match rows.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Told::Flush(done)) => {
                    flushed.push(done);
                    break;
                }
                Ok(Told::Close(done)) => {
                    flushed.push(done);
                    closes = true;
                    break;
                }
                Ok(Told::Event(e)) if e.account.is_none() && e.level != Level::Error => {
                    let seen: &mut u32 = strangers.entry(e.kind).or_default();
                    *seen += 1;
                    if *seen <= STRANGERS {
                        batch.push(Told::Event(e));
                    }
                }
                Ok(row) => batch.push(row),
                Err(RecvTimeoutError::Timeout) => break,
                // The sender is never dropped.
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if batch.len() >= WAITING || Instant::now() >= end {
                break;
            }
        }
        if minute.elapsed() >= MINUTE {
            minute = Instant::now();
            let over = strangers.drain().map(|(_, n)| n.saturating_sub(STRANGERS));
            let lost = LOST.swap(0, Relaxed) + over.sum::<u32>();
            if source == "server" {
                let files = [path, &path.with_extension("db-wal")];
                let sizes = files.map(|path| std::fs::metadata(path).map_or(0, |file| file.len()));
                let size: u64 = sizes.iter().sum();
                let size = size as f64 / f64::from(1 << 20);
                batch.push(Told::Sample("log.mb", String::new(), now(), size));
            }
            if lost > 0 {
                batch.push(Told::Sample("log.lost", source.into(), now(), lost.into()));
            }
        }
        for row in &batch {
            if let Told::Event(e) = row {
                e.print();
            }
        }
        if !batch.is_empty()
            && let Err(e) = write(&mut c, source, &batch)
        {
            eprintln!("{} rows of the log are lost: {e:#}", batch.len());
            LOST.fetch_add(batch.len() as u32, Relaxed);
        }
        batch.clear();
        if closes {
            drop(c);
            for done in flushed {
                let _ = done.send(());
            }
            return;
        }
        for done in flushed {
            let _ = done.send(());
        }
        // One process is enough, and a little each time: what is told waits meanwhile.
        if source == "server" && Instant::now() >= due {
            let more = forget(&c, step).unwrap_or_else(|e| {
                eprintln!("deleting the old log: {e:#}");
                false
            });
            step += usize::from(!more);
            if step == KEPT.len() {
                (due, step) = (Instant::now() + 60 * MINUTE, 0);
            }
        }
    }
}

fn write(c: &mut Connection, source: &str, rows: &[Told]) -> Result<()> {
    let t = c.transaction()?;
    for row in rows {
        match row {
            Told::Event(e) => {
                let (map, cell) = e.place.as_ref().map(|(map, cell)| (map, cell)).unzip();
                t.prepare_cached(
                    "INSERT INTO event (at, source, level, kind, account, hero, other, ip, map, x, y, detail)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )?
                .execute(params![
                    e.at,
                    source,
                    e.level.key(),
                    e.kind,
                    e.account,
                    e.hero,
                    e.other,
                    e.ip,
                    map,
                    cell.map(|c| c[0]),
                    cell.map(|c| c[1]),
                    serde_json::to_string(&e.detail)?,
                ])?;
            }
            Told::Ledger(at, e) => {
                let (what, balance, item) = match e.what {
                    What::Silver(now) => ("silver", Some(now as i64), None),
                    What::BankSilver(now) => ("bank_silver", Some(now as i64), None),
                    What::Honor => ("honor", None, None),
                    What::Item {
                        id,
                        plus,
                        bless,
                        bound,
                        progress,
                        points,
                        colour: [r, g, b],
                    } => {
                        let colour = u32::from_be_bytes([0, r, g, b]);
                        let item = (id, plus, bless, bound, progress, points, colour);
                        ("item", None, Some(item))
                    }
                };
                t.prepare_cached(
                    "INSERT INTO ledger (at, account, hero, cause, other, what, amount, balance,
                        item, plus, bless, bound, progress, points, colour)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )?
                .execute(params![
                    at,
                    e.account,
                    e.hero,
                    e.cause,
                    e.other,
                    what,
                    e.amount,
                    balance,
                    item.map(|i| i.0),
                    item.map(|i| i.1),
                    item.map(|i| i.2),
                    item.map(|i| i.3),
                    item.map(|i| i.4),
                    item.map(|i| i.5),
                    item.map(|i| i.6),
                ])?;
            }
            Told::Activity(at, a) => {
                t.prepare_cached(
                    "INSERT INTO activity (at, seconds, account, hero, level, map, x, y, silver,
                        bank_silver, exp, kills, cast_gap, cast_gap_dev, counts)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )?
                .execute(params![
                    at,
                    a.seconds,
                    a.account,
                    a.hero,
                    a.level,
                    a.map,
                    a.cell[0],
                    a.cell[1],
                    a.silver,
                    a.bank_silver as i64,
                    a.exp as i64,
                    a.kills,
                    a.cast_gap.map(|g| g[0].round() as i64),
                    a.cast_gap.map(|g| g[1].round() as i64),
                    serde_json::to_string(&a.counts)?,
                ])?;
            }
            Told::Play(p) => {
                t.prepare_cached(
                    "INSERT INTO play (began, account, hero, seconds, active, level_before, level,
                        browser, ip)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT DO UPDATE SET seconds = excluded.seconds,
                        active = excluded.active, level = excluded.level",
                )?
                .execute(params![
                    p.began,
                    p.account,
                    p.hero,
                    p.seconds,
                    p.active,
                    p.level_before,
                    p.level,
                    p.browser,
                    p.ip.map(|ip| ip.to_canonical().to_string()),
                ])?;
            }
            Told::Sample(name, label, at, value) => {
                t.prepare_cached(
                    "INSERT OR REPLACE INTO sample (name, label, at, value) VALUES (?, ?, ?, ?)",
                )?
                .execute(params![name, label, at, value])?;
            }
            Told::Flush(_) | Told::Close(_) => {}
        }
    }
    t.commit()?;
    Ok(())
}

/// Deletes some of what is too old by the rule `step` of `KEPT`; whether there may be more.
fn forget(c: &Connection, step: usize) -> Result<bool> {
    let (days, sql) = KEPT[step];
    let before = now() - days * 24 * 60 * 60 * 1000;
    Ok(c.execute(sql, [before])? > 0)
}
