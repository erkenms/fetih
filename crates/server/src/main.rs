//! The game server, one process on one port: a connection's first message logs in, making the
//! hero if its name is new, and the same connection then plays.

mod db;
mod npc;
mod world;

use std::io::{BufReader, BufWriter, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use net::{Down, Up};
use tq::Vfs;

use db::Db;
use world::{Event, World};

/// How long a connection has to log in.
const LOGIN_WAIT: Duration = Duration::from_secs(30);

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
        world = world.with_data_dir(data);
    }
    let listener = TcpListener::bind(&bind).with_context(|| format!("bind {bind}"))?;
    eprintln!("listening on {}", listener.local_addr()?);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for (conn, stream) in (1..).zip(listener.incoming()) {
            let Ok(stream) = stream else { continue };
            let (tx, db) = (tx.clone(), db.clone());
            thread::spawn(move || {
                if let Err(e) = serve(conn, stream, &db, &tx) {
                    eprintln!("connection {conn}: {e:#}");
                }
            });
        }
    });
    world.run(rx)
}

/// Logs the connection in, then hands what it says to the world until it closes.
fn serve(conn: u32, stream: TcpStream, db: &Path, world: &Sender<Event>) -> Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(LOGIN_WAIT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream.try_clone()?;
    let Up::Login {
        ticket,
        name,
        profession,
    } = net::recv(&mut reader)?
    else {
        bail!("spoke before logging in");
    };
    let db = Db(store::connect(db)?);
    let login = match store::redeem(&db.0, &ticket)? {
        Some(account) => db.login(name.trim(), account, profession)?,
        None => Err(data::text("ticket_expired").into()),
    };
    let name = match login {
        Ok(name) => name,
        Err(why) => {
            net::send(&mut writer, &Down::Refused(why))?;
            return Ok(());
        }
    };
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
