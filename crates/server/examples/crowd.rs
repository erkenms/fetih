//! A crowd of scripted heroes, to see what the server bears. Only for a server of one's own, on a
//! database made for it: `cargo run --release -p server --example crowd -- DB ADDR HEROES SECONDS`.

use anyhow::{Context, Result};
use net::{Down, Step, Target, Up, link};
use rusqlite::params;
use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static MESSAGES: AtomicU64 = AtomicU64::new(0);
static LOST: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Seen {
    cell: net::Cell,
    monsters: HashMap<u32, net::Cell>,
    asked: Option<Instant>,
    waits: Vec<f64>,
}

fn play(k: usize, addr: &str, ticket: &str, end: Instant) -> Result<Vec<f64>> {
    let stream = TcpStream::connect(addr)?;
    stream.set_nodelay(true)?;
    let (mut r, mut w) = link::connect(stream.try_clone()?, stream.try_clone()?, ticket)
        .map_err(|_| anyhow::anyhow!("handshake"))?;
    let (ticket, build) = (ticket.to_string(), net::build());
    net::send(&mut w, &Up::Login { ticket, build })?;
    let name = format!("Kalabalik{k}");
    let made = match net::recv(&mut r)? {
        Down::Roster { heroes, .. } => heroes.iter().flatten().count() > 0,
        _ => anyhow::bail!("no roster"),
    };
    let first = match made {
        true => Up::Enter {
            name,
            replace: true,
        },
        false => Up::Create {
            name,
            profession: 10,
            body: 1 + k as u32 % 4,
            platform: 0,
        },
    };
    net::send(&mut w, &first)?;
    let seen = Arc::new(Mutex::new(Seen::default()));
    let hears = seen.clone();
    let ears = std::thread::spawn(move || {
        while let Ok(msg) = net::recv::<Down>(&mut r) {
            MESSAGES.fetch_add(1, Relaxed);
            let mut s = hears.lock().unwrap();
            match msg {
                Down::Welcome { hero, .. } => s.cell = hero.cell,
                Down::Place { at, .. } => s.cell = at.map(|n| n.round() as i32),
                Down::MonsterAppear { id, cell, .. } | Down::MonsterWalk { id, cell } => {
                    s.monsters.insert(id, cell);
                }
                Down::MonsterGone(id) => {
                    s.monsters.remove(&id);
                }
                Down::MonsterHurt { id, hp: 0, .. } => {
                    s.monsters.remove(&id);
                }
                Down::Pong => {
                    if let Some(at) = s.asked.take() {
                        s.waits.push(at.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                _ => {}
            }
        }
    });
    let mut turn = k;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(350));
        turn += 1;
        let (cell, near) = {
            let s = seen.lock().unwrap();
            let far = |c: &net::Cell| (c[0] - s.cell[0]).abs().max((c[1] - s.cell[1]).abs());
            let near = s.monsters.iter().map(|(&id, &c)| (far(&c), id, c)).min();
            (s.cell, near)
        };
        let msg = match near {
            Some((0..=2, id, _)) => Up::Swing {
                target: Target::Monster(id),
                action: 350,
                from: [cell[0] as f32, cell[1] as f32],
                guards: false,
            },
            _ => {
                let by = match near {
                    Some((d, _, c)) if d < 20 => {
                        [(c[0] - cell[0]).signum(), (c[1] - cell[1]).signum()]
                    }
                    _ => [(turn % 3) as i32 - 1, (turn / 3 % 3) as i32 - 1],
                };
                let cell = [cell[0] + by[0], cell[1] + by[1]];
                seen.lock().unwrap().cell = cell;
                let step = Step::Run;
                Up::Move {
                    at: cell.map(|n| n as f32),
                    step,
                }
            }
        };
        net::send(&mut w, &msg)?;
        if turn.is_multiple_of(6) {
            seen.lock().unwrap().asked = Some(Instant::now());
            net::send(&mut w, &Up::Ping)?;
        }
        if turn.is_multiple_of(60) {
            let (to, body) = (String::new(), "selam".into());
            let (channel, seq) = (0, turn as u32);
            net::send(
                &mut w,
                &Up::Say {
                    channel,
                    to,
                    body,
                    seq,
                },
            )?;
        }
    }
    if ears.is_finished() {
        LOST.fetch_add(1, Relaxed);
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
    let _ = ears.join();
    let waits = std::mem::take(&mut seen.lock().unwrap().waits);
    Ok(waits)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [db, addr, heroes, seconds] = &args[..] else {
        anyhow::bail!("DB ADDR HEROES SECONDS");
    };
    let (heroes, seconds): (usize, u64) = (heroes.parse()?, seconds.parse()?);
    let c = store::connect(db.as_ref())?;
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut all = Vec::new();
    for k in 0..heroes {
        let email = format!("crowd{k}@example.invalid");
        c.execute(
            "INSERT INTO account (email, password) VALUES (?, '') ON CONFLICT (email) DO NOTHING",
            params![email],
        )?;
        let of = "SELECT id FROM account WHERE email = ?";
        let account = c.query_row(of, [&email], |r| r.get(0)).context("account")?;
        let (ticket, addr) = (store::new_ticket(&c, account)?, addr.clone());
        all.push(std::thread::spawn(move || play(k, &addr, &ticket, end)));
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut waits = Vec::new();
    let mut failed = 0;
    for one in all {
        match one.join().unwrap() {
            Ok(w) => waits.extend(w),
            Err(e) => {
                failed += 1;
                eprintln!("{e:#}");
            }
        }
    }
    waits.sort_by(f64::total_cmp);
    let at = |share: f64| waits.get((waits.len() as f64 * share) as usize).copied();
    println!(
        "{heroes} heroes, {failed} failed, {} lost; answers {}: half {:.1?} ms, 95% {:.1?}, 99% {:.1?}, worst {:.1?}; {} messages a second",
        LOST.load(Relaxed),
        waits.len(),
        at(0.5),
        at(0.95),
        at(0.99),
        waits.last(),
        MESSAGES.load(Relaxed) / seconds
    );
    Ok(())
}
