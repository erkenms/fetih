//! The game server, one process on one port: a connection's first message logs in, its next
//! chooses or makes a hero, and the same connection then plays.

mod db;
mod names;
mod npc;
mod outbox;
mod socket;
mod world;

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use net::{Down, Up};
use tq::Vfs;

use db::Db;
use world::{Event, World};

/// How long a connection has to log in.
const LOGIN_WAIT: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 10 });
/// How long the hero select and creation screens may sit idle.
const LOBBY_WAIT: Duration = Duration::from_secs(30 * 60);
/// A playing client pings every two seconds: one silent for this long is gone, as when its
/// network died or its computer sleeps.
const PLAY_WAIT: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });

/// The messages a second a connection may send for long, and how many at once.
const MESSAGES: f64 = 60.0;
const BURST: f64 = 240.0;

/// Connections one address may hold: providers put hundreds of homes behind one.
const PER_ADDRESS: usize = 256;

/// Connections not logged in yet, from all addresses, so idle ones can't pile up threads.
const MAX_WAITING: usize = 1024;
/// Those of them from one address, so that it can't keep everybody else out.
const WAITING_PER_ADDRESS: usize = 16;

static OPEN: Mutex<BTreeMap<IpAddr, usize>> = Mutex::new(BTreeMap::new());
static WAITING: Mutex<BTreeMap<IpAddr, usize>> = Mutex::new(BTreeMap::new());

/// Set once the server is told to stop: the world saves its heroes first. `kill` lets the players
/// know and gives them `world::CLOSES_MS`; Ctrl-C, or a second `kill`, does not wait.
static STOP: AtomicBool = AtomicBool::new(false);
static AT_ONCE: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn stop(signal: libc::c_int) {
    if STOP.swap(true, Ordering::Relaxed) || signal == libc::SIGINT {
        AT_ONCE.store(true, Ordering::Relaxed);
    }
}

/// Counts a connection as waiting to log in until dropped.
struct Waiting(IpAddr);

impl Drop for Waiting {
    fn drop(&mut self) {
        leave(&WAITING, self.0);
    }
}

/// Counts a connection, if its address and the waiting room have space for it.
fn admit(ip: IpAddr) -> Option<Waiting> {
    let mut open = OPEN.lock().unwrap();
    let mut waiting = WAITING.lock().unwrap();
    if waiting.values().sum::<usize>() >= MAX_WAITING
        || waiting.get(&ip).is_some_and(|&n| n >= WAITING_PER_ADDRESS)
    {
        return None;
    }
    let held = open.entry(ip).or_default();
    if *held >= PER_ADDRESS {
        return None;
    }
    *held += 1;
    *waiting.entry(ip).or_default() += 1;
    Some(Waiting(ip))
}

struct AddressSlot(IpAddr);

impl Drop for AddressSlot {
    fn drop(&mut self) {
        leave(&OPEN, self.0);
    }
}

fn leave(counts: &Mutex<BTreeMap<IpAddr, usize>>, ip: IpAddr) {
    let mut counts = counts.lock().unwrap();
    if let Some(held) = counts.get_mut(&ip) {
        *held -= 1;
        if *held == 0 {
            counts.remove(&ip);
        }
    }
}

fn main() -> Result<()> {
    let mut pack = tq::pack_dir();
    let mut db = PathBuf::from(store::DEFAULT_DB);
    let mut bind = format!("0.0.0.0:{}", net::PORT);
    // Where game masters' NPC and spawn edits go, to be committed; none when it isn't there.
    let mut data = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"));
    let mut grant = None;
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--pack" => pack = value()?.into(),
            "--db" => db = value()?.into(),
            "--bind" => bind = value()?,
            "--data" => data = value()?.into(),
            // `--role EMAIL=ROLE` sets an account's role and stops.
            "--role" => grant = Some(value()?),
            other => bail!(
                "unknown flag {other}\nflags: --pack DIR --db FILE --data DIR --bind ADDR:PORT --role EMAIL=ROLE"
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
    let mut world = World::new(Vfs::pack(&pack)?, Db::open(&db)?)?;
    if data.join("npcs.toml").is_file() {
        world = world.with_data_dir(data)?;
    }
    let listener = TcpListener::bind(&bind).with_context(|| format!("bind {bind}"))?;
    eprintln!("listening on {}", listener.local_addr()?);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let incoming = listener.incoming().filter_map(|result| {
            if let Err(e) = &result
                && !matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted
                )
            {
                eprintln!("accepting connections: {e}");
                thread::sleep(Duration::from_millis(250));
            }
            result.ok()
        });
        for (conn, stream) in (1..).zip(incoming) {
            let Ok(ip) = stream.peer_addr().map(|a| a.ip()) else {
                continue;
            };
            // Whose a browser's is, the proxy on this machine says.
            let admitted = if ip.is_loopback() {
                None
            } else {
                let Some(waiting) = admit(ip) else { continue };
                Some((waiting, AddressSlot(ip)))
            };
            let (tx, db) = (tx.clone(), db.clone());
            if let Err(e) = thread::Builder::new().spawn(move || {
                let served = match admitted {
                    Some((waiting, _slot)) => serve(conn, stream, None, waiting, &db, &tx),
                    None => serve_near(conn, stream, ip, &db, &tx),
                };
                if let Err(e) = served {
                    eprintln!("connection {conn}: {e:#}");
                }
            }) {
                eprintln!("starting connection {conn}: {e}");
            }
        }
    });
    #[cfg(unix)]
    for signal in [libc::SIGINT, libc::SIGTERM] {
        // SAFETY: the handler only stores to atomics.
        unsafe { libc::signal(signal, stop as *const () as libc::sighandler_t) };
    }
    world.run(rx)
}

/// What a connection sends, heard no longer than until `end`, however slowly it comes.
struct Heard {
    stream: TcpStream,
    end: Option<Instant>,
}

impl Read for Heard {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(end) = self.end {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left))?;
        }
        self.stream.read(buf)
    }
}

/// Holds a connection to `MESSAGES`: one that sends more is read no faster.
struct Pace {
    left: f64,
    at: Instant,
}

impl Pace {
    fn new() -> Self {
        Self {
            left: BURST,
            at: Instant::now(),
        }
    }

    /// How long to wait before the next message.
    fn wait(&mut self, now: Instant) -> Duration {
        let gained = (now - self.at).as_secs_f64() * MESSAGES;
        (self.left, self.at) = ((self.left + gained).min(BURST) - 1.0, now);
        Duration::from_secs_f64((-self.left / MESSAGES).max(0.0))
    }
}

/// `account`'s heroes, those in the world marked so, and how many it may have.
fn roster(db: &Db, account: i64, world: &Sender<Event>) -> Result<(Vec<Option<net::Brief>>, u32)> {
    let (heroes, slots) = db.roster(account)?;
    let (reply, rx) = mpsc::channel();
    world.send(Event::Roster { heroes, reply })?;
    Ok((rx.recv()?, slots))
}

/// What a connection is heard and spoken to through: our encryption, or a browser's WebSocket.
enum Ear {
    Game(net::link::Reader<Heard>),
    Browser(socket::Reader<Heard>),
}

impl Ear {
    fn heard(&mut self) -> &mut Heard {
        match self {
            Self::Game(r) => r.get_mut(),
            Self::Browser(r) => r.get_mut(),
        }
    }
}

impl Read for Ear {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Game(r) => r.read(buf),
            Self::Browser(r) => r.read(buf),
        }
    }
}

enum Mouth {
    Game(net::link::Writer<TcpStream>),
    Browser(socket::Writer<TcpStream>),
}

impl Write for Mouth {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Game(w) => w.write(buf),
            Self::Browser(w) => w.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Game(w) => w.flush(),
            Self::Browser(w) => w.flush(),
        }
    }
}

/// Serves a connection from this machine: a game, or a browser brought by the proxy, which
/// speaks first as HTTP does.
fn serve_near(
    conn: u32,
    stream: TcpStream,
    mut ip: IpAddr,
    db: &Path,
    world: &Sender<Event>,
) -> Result<()> {
    stream.set_read_timeout(Some(LOGIN_WAIT))?;
    let mut first = [0];
    let browser = stream.peek(&mut first)? == 1 && first == *b"G";
    let mut ear = None;
    if browser {
        let heard = Heard {
            stream: stream.try_clone()?,
            end: Some(Instant::now() + LOGIN_WAIT),
        };
        let (reader, named) = socket::accept(heard, &stream)?;
        ip = named.unwrap_or(ip);
        ear = Some(reader);
    }
    let Some(waiting) = admit(ip) else {
        return Ok(());
    };
    let _slot = AddressSlot(ip);
    serve(conn, stream, ear, waiting, db, world)
}

/// Logs the connection in, then hands what it says to the world until it closes.
fn serve(
    conn: u32,
    stream: TcpStream,
    browser: Option<socket::Reader<Heard>>,
    waiting: Waiting,
    db: &Path,
    world: &Sender<Event>,
) -> Result<()> {
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(PLAY_WAIT))?;
    let raw_writer = stream.try_clone()?;
    let mut waiting = Some(waiting);
    let (db, mut reader, mut writer, ticket_id) = if let Some(reader) = browser {
        let writer = Mouth::Browser(socket::Writer(raw_writer));
        (Db(store::connect(db)?), Ear::Browser(reader), writer, None)
    } else {
        let raw_reader = Heard {
            stream: stream.try_clone()?,
            end: Some(Instant::now() + LOGIN_WAIT),
        };
        let mut db_conn = None;
        let Some((reader, writer, ticket_id)) = net::link::accept(raw_reader, raw_writer, |id| {
            let db = Db(store::connect(db).map_err(io::Error::other)?);
            let key = store::ticket_key(&db.0, id).map_err(io::Error::other)?;
            db_conn = Some(db);
            Ok(key)
        })?
        else {
            return Ok(());
        };
        let (reader, writer) = (Ear::Game(reader), Mouth::Game(writer));
        (db_conn.unwrap(), reader, writer, Some(ticket_id))
    };
    let Up::Login { ticket, build } = net::recv(&mut reader)? else {
        bail!("spoke before logging in");
    };
    if build != net::build() {
        net::send(&mut writer, &Down::Refused("game_outdated".into()))?;
        return Ok(());
    }
    ensure!(
        ticket_id.is_none_or(|id| net::link::ticket_id(&ticket) == id),
        "login ticket differs from handshake"
    );
    let Some(account) = store::redeem(&db.0, &ticket)? else {
        net::send(&mut writer, &Down::Refused("ticket_expired".into()))?;
        return Ok(());
    };
    if db.role(account)? == net::Role::Banned {
        net::send(&mut writer, &Down::Refused("banned".into()))?;
        return Ok(());
    }
    // Choosing or making a hero takes as long as the player likes; it holds no login slot.
    waiting.take();
    reader.heard().end = None;
    stream.set_read_timeout(Some(LOBBY_WAIT))?;
    let (heroes, slots) = roster(&db, account, world)?;
    net::send(&mut writer, &Down::Roster { heroes, slots })?;
    let mut pace = Pace::new();
    let waiting = loop {
        thread::sleep(pace.wait(Instant::now()));
        let msg = net::recv(&mut reader)?;
        let replace = matches!(msg, Up::Enter { replace: true, .. });
        let chosen = match msg {
            Up::Enter { name, .. } => db
                .owned(name.trim(), account)?
                .ok_or_else(|| "cant_load_hero".to_string()),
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
            Up::Leave { name, leaves } => {
                let (reply, rx) = mpsc::channel();
                world.send(Event::Leave {
                    account,
                    name,
                    leaves,
                    reply,
                })?;
                rx.recv()?;
                let (heroes, slots) = roster(&db, account, world)?;
                net::send(&mut writer, &Down::Roster { heroes, slots })?;
                continue;
            }
            _ => bail!("spoke before choosing a hero"),
        };
        let name = match chosen {
            Ok(name) => name,
            Err(why) => {
                net::send(&mut writer, &Down::Refused(why))?;
                continue;
            }
        };
        let (out, frames) = outbox::outbox();
        let (reply, rx) = mpsc::channel();
        world.send(Event::Joined {
            conn,
            account,
            name,
            replace,
            reply,
            out,
            stream: stream.try_clone()?,
        })?;
        match rx.recv()? {
            Ok(()) => break frames,
            Err(why) => net::send(&mut writer, &Down::Refused(why.into()))?,
        }
    };
    drop(db);
    let started = stream.set_read_timeout(Some(PLAY_WAIT)).and_then(|()| {
        let stream = stream.try_clone()?;
        thread::Builder::new().spawn(move || {
            let mut frames = Vec::new();
            while waiting.next(&mut frames) && writer.write_all(&frames).is_ok() {}
            let _ = stream.shutdown(Shutdown::Both);
        })
    });
    if let Err(e) = started {
        world.send(Event::Left { conn })?;
        return Err(e.into());
    }
    while let Ok(msg) = net::recv(&mut reader) {
        world.send(Event::Up { conn, msg })?;
        thread::sleep(pace.wait(Instant::now()));
    }
    world.send(Event::Left { conn })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    /// A database file of its own with one account, gone with the test.
    struct Accounts(PathBuf);

    impl Accounts {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("fetih-{test}-{}", std::process::id()));
            let kept = Self(dir);
            let c = store::open(&kept.file()).unwrap();
            c.execute(
                "INSERT INTO account (id, email, password) VALUES (1, 'a@example.org', '')",
                [],
            )
            .unwrap();
            kept
        }

        fn file(&self) -> PathBuf {
            self.0.join("fetih.db")
        }

        fn ticket(&self) -> String {
            store::new_ticket(&store::connect(&self.file()).unwrap(), 1).unwrap()
        }
    }

    impl Drop for Accounts {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Link {
        r: net::link::Reader<TcpStream>,
        w: net::link::Writer<TcpStream>,
    }

    impl Link {
        fn send(&mut self, msg: &Up) {
            net::send(&mut self.w, msg).unwrap();
        }

        fn recv(&mut self) -> io::Result<Down> {
            net::recv(&mut self.r)
        }
    }

    /// A client's end of a connection `serve` listens to, and what the world hears of it.
    fn connect_raw(db: &Path) -> (TcpStream, Receiver<Event>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client.set_read_timeout(Some(LOGIN_WAIT)).unwrap();
        let (stream, peer) = listener.accept().unwrap();
        let (tx, rx) = mpsc::channel();
        let db = db.to_owned();
        thread::spawn(move || {
            let waiting = admit(peer.ip()).unwrap();
            let _ = serve(7, stream, None, waiting, &db, &tx);
            leave(&OPEN, peer.ip());
        });
        (client, rx)
    }

    fn handshake(
        db: &Path,
        ticket: &str,
    ) -> (Result<Link, net::link::ConnectError>, Receiver<Event>) {
        let (raw, rx) = connect_raw(db);
        let link =
            net::link::connect(raw.try_clone().unwrap(), raw, ticket).map(|(r, w)| Link { r, w });
        (link, rx)
    }

    fn login(client: &mut Link, ticket: String) -> Down {
        let build = net::build();
        client.send(&Up::Login { ticket, build });
        client.recv().unwrap()
    }

    fn refused(msg: Down) -> String {
        match msg {
            Down::Refused(why) => why,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn a_ticket_lets_in_once_and_only_to_its_accounts_heroes() {
        let kept = Accounts::new("login");
        let ticket = kept.ticket();
        let (client, world) = handshake(&kept.file(), &ticket);
        let mut client = client.unwrap();
        let Down::Roster { heroes, slots } = login(&mut client, ticket.clone()) else {
            panic!("no roster");
        };
        assert_eq!((heroes.iter().flatten().count(), slots), (0, 3));

        // Refused a hero, it may try again on the same connection.
        let enter = Up::Enter {
            name: "Baskasi".into(),
            replace: false,
        };
        client.send(&enter);
        assert_eq!(refused(client.recv().unwrap()), "cant_load_hero");
        let create = |name: &str| Up::Create {
            name: name.into(),
            profession: 10,
            body: 3,
            platform: 0,
        };
        client.send(&create("!"));
        assert_eq!(refused(client.recv().unwrap()), "name_rules");
        client.send(&create("Bir"));
        let joined = world.recv_timeout(LOGIN_WAIT).unwrap();
        let Event::Joined {
            conn: 7,
            name,
            out,
            reply,
            ..
        } = joined
        else {
            panic!("it never joined");
        };
        reply.send(Ok(())).unwrap();
        assert_eq!(name, "Bir");
        for key in ["one", "two"] {
            out.tell(&Down::Refused(key.into()));
        }
        out.flush();
        assert_eq!(refused(client.recv().unwrap()), "one");
        assert_eq!(refused(client.recv().unwrap()), "two");

        // Now it plays: the world hears it until it goes.
        client.send(&Up::Ping);
        let heard = world.recv_timeout(LOGIN_WAIT).unwrap();
        assert!(matches!(
            heard,
            Event::Up {
                conn: 7,
                msg: Up::Ping
            }
        ));
        // It goes silent, its network gone.
        let left = world.recv_timeout(LOGIN_WAIT).unwrap();
        assert!(matches!(left, Event::Left { conn: 7 }));
        // Told why it's cut off, then it is.
        out.tell(&Down::Replaced);
        drop(out);
        assert!(matches!(client.recv().unwrap(), Down::Replaced));
        assert!(client.recv().is_err());
        drop(client);

        let (again, _world) = handshake(&kept.file(), &ticket);
        assert!(matches!(again, Err(net::link::ConnectError::Refused)));
    }

    #[test]
    fn strangers_and_the_banned_are_turned_away() {
        let kept = Accounts::new("strangers");
        let (client, world) = handshake(&kept.file(), "guess");
        assert!(matches!(client, Err(net::link::ConnectError::Refused)));
        assert!(world.recv().is_err(), "the world never hears of it");

        // A game of another build is told so, and its ticket still lets in the right one.
        let ticket = kept.ticket();
        let (client, _world) = handshake(&kept.file(), &ticket);
        let mut client = client.unwrap();
        let old = Up::Login {
            ticket: ticket.clone(),
            build: net::build() ^ 1,
        };
        client.send(&old);
        let answer = client.recv().unwrap();
        assert_eq!(refused(answer), "game_outdated");
        let (client, _world) = handshake(&kept.file(), &ticket);
        assert!(matches!(
            login(&mut client.unwrap(), ticket),
            Down::Roster { .. }
        ));

        // Anything but a login first closes the connection.
        let ticket = kept.ticket();
        let (client, _world) = handshake(&kept.file(), &ticket);
        let mut client = client.unwrap();
        client.send(&Up::Ping);
        assert!(client.recv().is_err());

        let c = store::connect(&kept.file()).unwrap();
        store::set_role(&c, "a@example.org", net::Role::Banned).unwrap();
        let ticket = kept.ticket();
        let (client, _world) = handshake(&kept.file(), &ticket);
        assert_eq!(refused(login(&mut client.unwrap(), ticket)), "banned");
    }

    #[test]
    fn a_login_sent_byte_by_byte_runs_out_of_time() {
        let kept = Accounts::new("trickle");
        let (mut client, _world) = connect_raw(&kept.file());
        let start = Instant::now();
        let slow = Duration::from_millis(100);
        client.write_all(b"FT01").unwrap();
        while client.write_all(&[0]).is_ok() && start.elapsed() < LOGIN_WAIT * 2 {
            thread::sleep(slow);
        }
        assert!(start.elapsed() < LOGIN_WAIT * 2);
    }

    #[test]
    fn a_flood_of_messages_is_read_at_a_steady_pace() {
        let mut pace = Pace::new();
        let now = pace.at;
        let held = (0..BURST as u32 + 60).map(|_| pace.wait(now)).last();
        assert_eq!(held, Some(Duration::from_secs(1)));
        assert!(pace.wait(now + Duration::from_secs(10)).is_zero());
    }

    #[test]
    fn an_address_holds_only_so_many_connections() {
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        for _ in 0..PER_ADDRESS {
            assert!(admit(ip).is_some());
        }
        assert!(admit(ip).is_none());
        leave(&OPEN, ip);
        assert!(admit(ip).is_some());
        for _ in 0..PER_ADDRESS {
            leave(&OPEN, ip);
        }
        assert!(!OPEN.lock().unwrap().contains_key(&ip));
    }

    #[test]
    fn an_address_cant_fill_the_waiting_room() {
        let [ip, other]: [IpAddr; 2] = ["192.0.2.2", "192.0.2.3"].map(|ip| ip.parse().unwrap());
        let mut waiting: Vec<_> = (0..WAITING_PER_ADDRESS).map(|_| admit(ip)).collect();
        assert!(waiting.iter().all(Option::is_some));
        assert!(admit(ip).is_none());
        assert!(admit(other).is_some());
        waiting.pop();
        assert!(admit(ip).is_some());
    }
}
