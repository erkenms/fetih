//! The game server, one process on one port: a connection's first message logs in, its next
//! chooses or makes a hero, and the same connection then plays.

mod db;
mod npc;
mod world;

use std::collections::BTreeMap;
use std::io::{BufReader, BufWriter, Write};
use std::net::{IpAddr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use net::{Down, Up};
use tq::Vfs;

use db::Db;
use world::{Event, World};

/// How long a connection has to log in.
const LOGIN_WAIT: Duration = Duration::from_secs(10);
/// How long the hero select and creation screens may sit idle.
const LOBBY_WAIT: Duration = Duration::from_secs(30 * 60);

/// Connections one address may hold: a household's players.
const PER_ADDRESS: usize = 8;

/// Connections not logged in yet, from all addresses, so idle ones can't pile up threads.
const MAX_WAITING: usize = 32;

static OPEN: Mutex<BTreeMap<IpAddr, usize>> = Mutex::new(BTreeMap::new());
static WAITING: AtomicUsize = AtomicUsize::new(0);

/// Counts a connection as waiting to log in until dropped.
struct Waiting;

impl Drop for Waiting {
    fn drop(&mut self) {
        WAITING.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Counts a connection, if its address and the waiting room have space for it.
fn admit(ip: IpAddr) -> Option<Waiting> {
    let mut open = OPEN.lock().unwrap();
    let held = open.entry(ip).or_default();
    if *held >= PER_ADDRESS || WAITING.load(Ordering::Relaxed) >= MAX_WAITING {
        return None;
    }
    *held += 1;
    WAITING.fetch_add(1, Ordering::Relaxed);
    Some(Waiting)
}

fn release(ip: IpAddr) {
    let mut open = OPEN.lock().unwrap();
    if let Some(held) = open.get_mut(&ip) {
        *held -= 1;
        if *held == 0 {
            open.remove(&ip);
        }
    }
}

fn main() -> Result<()> {
    let mut client = tq::client_dir();
    let mut db = PathBuf::from(store::DEFAULT_DB);
    let mut bind = format!("0.0.0.0:{}", net::PORT);
    // Where game masters' NPC and spawn edits go, to be committed; none when it isn't there.
    let mut data = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"));
    let mut grant = None;
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--client" => client = value()?.into(),
            "--db" => db = value()?.into(),
            "--bind" => bind = value()?,
            "--data" => data = value()?.into(),
            // `--role EMAIL=ROLE` sets an account's role and stops.
            "--role" => grant = Some(value()?),
            other => bail!(
                "unknown flag {other}\nflags: --client DIR --db FILE --data DIR --bind ADDR:PORT --role EMAIL=ROLE"
            ),
        }
    }
    if let Some(grant) = grant {
        let (email, role) = grant.split_once('=').context("--role takes EMAIL=ROLE")?;
        let keys = net::Role::ALL.map(net::Role::key).join(", ");
        let role =
            net::Role::by_key(role).with_context(|| format!("no role {role}; roles: {keys}"))?;
        ensure!(
            store::set_role(&store::open(&db)?, email, role)?,
            "no account {email} in {}",
            db.display()
        );
        eprintln!("{email} is now {}", role.key());
        return Ok(());
    }
    let mut world = World::new(Vfs::open(&client)?, Db::open(&db)?)?;
    if data.join("npcs.toml").is_file() {
        world = world.with_data_dir(data)?;
    }
    let listener = TcpListener::bind(&bind).with_context(|| format!("bind {bind}"))?;
    eprintln!("listening on {}", listener.local_addr()?);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for (conn, stream) in (1..).zip(listener.incoming()) {
            let Ok(stream) = stream else { continue };
            let Ok(ip) = stream.peer_addr().map(|a| a.ip()) else {
                continue;
            };
            let Some(waiting) = admit(ip) else { continue };
            let (tx, db) = (tx.clone(), db.clone());
            thread::spawn(move || {
                if let Err(e) = serve(conn, stream, waiting, &db, &tx) {
                    eprintln!("connection {conn}: {e:#}");
                }
                release(ip);
            });
        }
    });
    world.run(rx)
}

/// Logs the connection in, then hands what it says to the world until it closes.
fn serve(
    conn: u32,
    stream: TcpStream,
    waiting: Waiting,
    db: &Path,
    world: &Sender<Event>,
) -> Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(LOGIN_WAIT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream.try_clone()?;
    let mut waiting = Some(waiting);
    let Up::Login { ticket } = net::recv(&mut reader)? else {
        bail!("spoke before logging in");
    };
    let db = Db(store::connect(db)?);
    let Some(account) = store::redeem(&db.0, &ticket)? else {
        net::send(
            &mut writer,
            &Down::Refused(data::text("ticket_expired").into()),
        )?;
        return Ok(());
    };
    if db.banned(account)? {
        net::send(&mut writer, &Down::Refused(data::text("banned").into()))?;
        return Ok(());
    }
    // Choosing or making a hero takes as long as the player likes; it holds no login slot.
    waiting.take();
    stream.set_read_timeout(Some(LOBBY_WAIT))?;
    let (heroes, slots) = db.roster(account)?;
    net::send(&mut writer, &Down::Roster { heroes, slots })?;
    let name = loop {
        let chosen = match net::recv(&mut reader)? {
            Up::Enter { name } => db
                .owned(name.trim(), account)?
                .ok_or_else(|| data::text("cant_load_hero").to_string()),
            Up::Create {
                name,
                profession,
                body,
                platform,
            } => db.create(name.trim(), account, profession, body, platform)?,
            Up::SwapPlatforms(a, b) => {
                db.swap(account, a, b)?;
                continue;
            }
            _ => bail!("spoke before choosing a hero"),
        };
        match chosen {
            Ok(name) => break name,
            Err(why) => net::send(&mut writer, &Down::Refused(why))?,
        }
    };
    drop(waiting);
    stream.set_read_timeout(None)?;
    let (out, outbox) = mpsc::channel::<Down>();
    thread::spawn(move || {
        let mut w = BufWriter::new(writer);
        'out: while let Ok(first) = outbox.recv() {
            let mut msg = Some(first);
            while let Some(m) = msg {
                if net::send(&mut w, &m).is_err() {
                    break 'out;
                }
                msg = outbox.try_recv().ok();
            }
            if w.flush().is_err() {
                break;
            }
        }
        let _ = w.get_ref().shutdown(Shutdown::Both);
    });
    world.send(Event::Joined {
        conn,
        name,
        out,
        stream,
    })?;
    while let Ok(msg) = net::recv(&mut reader) {
        world.send(Event::Up { conn, msg })?;
    }
    world.send(Event::Left { conn })?;
    Ok(())
}
