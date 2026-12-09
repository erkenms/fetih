//! Playing on a server: the connection, the other heroes, and the server's monsters.

use std::collections::HashMap;
use std::io::{BufReader, Write};
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use anyhow::{Context, Result, bail};
use glam::{IVec2, Vec2};
use net::{Down, Step, Up};
use tq::Vfs;

use crate::Game;
use crate::hero::{Hero, Profession};
use crate::hero::GHOST_MS;
use crate::monster::Monster;
use crate::role::{self, Look, Model, RoleDb};
use crate::ui::TradeAct;
use crate::zoomnum::{self, ZoomNum};

/// How often the hero's level, experience and vitals go to the server, when they changed.
const PROGRESS_MS: f64 = 2000.0;
/// The chat channel whispers go by, as the server numbers them.
const WHISPER: u8 = 1;
/// A hero this far from where the server says it went is put there rather than walked.
const LOST: i32 = 20;

pub struct Online {
    stream: TcpStream,
    inbox: Receiver<Down>,
    pub id: u32,
    /// The map the server last said it speaks of; what it says of roles elsewhere is stale.
    entered: Option<u32>,
    pub peers: Vec<Peer>,
    /// The server's monster ids, to where they are in `Game::monsters`.
    monsters: HashMap<u32, usize>,
    sent: Sent,
}

/// What the server last heard of the hero.
#[derive(Default)]
struct Sent {
    cell: IVec2,
    look: Option<net::Look>,
    items: Option<(Vec<Option<net::Stack>>, Vec<Option<net::Stack>>)>,
    swing: f64,
    gesture: u32,
    progress: (u32, u64, u32, u32, u32),
    progress_at: f64,
}

/// Another hero.
pub struct Peer {
    pub id: u32,
    pub name: String,
    pub hero: Hero,
    pub model: Model,
    /// Its triangles as last drawn, in world pixels, for the mouse.
    pub hull: Vec<[Vec2; 3]>,
    pub bubble: Option<(String, f64)>,
    pub level: u32,
    /// What it took, over its head.
    pub numbers: Vec<ZoomNum>,
    /// One-shot effects on it, from when.
    pub fx: Vec<(&'static str, f64)>,
    /// Soul Shackle holds it until then.
    pub shackled: f64,
}

impl Peer {
    pub fn covers(&self, p: Vec2) -> bool {
        role::covers(&self.hull, p)
    }
}

/// `Life.Mesh`: the ghost is a body of its own, 98 for men and 99 for women.
pub fn ghost_look(body: u32) -> Look {
    let ghost = if body % 10 < 3 { 99 } else { 98 };
    Look { body: ghost, armor: 0, head: 0, stance: 0, right: None, left: None }
}

fn is_ghost(look: net::Look) -> bool {
    matches!(look.body, 98 | 99)
}

/// A look whose model loads, the naked hero's if `look`'s won't.
fn model(vfs: &Vfs, db: &RoleDb, look: net::Look) -> Option<Model> {
    let naked = Look { body: 3, armor: 0, head: 119_000 + crate::HAIR, stance: 0, right: None, left: None };
    Model::load(vfs, db, &look.into()).or_else(|_| Model::load(vfs, db, &naked)).ok()
}

impl Online {
    /// Logs in as `name`, made `profession` and looking `look` if new.
    pub fn connect(addr: &str, name: &str, password: &str, profession: u8, look: Look) -> Result<(Self, net::Hero)> {
        let addr = if addr.contains(':') { addr.to_string() } else { format!("{addr}:{}", net::PORT) };
        let mut stream = TcpStream::connect(&addr).with_context(|| format!("connect to {addr}"))?;
        stream.set_nodelay(true)?;
        let login = Up::Login { name: name.into(), password: password.into(), profession, look: look.into() };
        net::send(&mut stream, &login)?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let (id, hero) = match net::recv(&mut reader)? {
            Down::Welcome { id, hero } => (id, hero),
            Down::Refused(why) => bail!("{addr} refused {name}: {why}"),
            other => bail!("{addr} said {other:?} before welcoming"),
        };
        let (tx, inbox) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(msg) = net::recv(&mut reader) {
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        let sent = Sent { cell: IVec2::from_array(hero.cell), ..Sent::default() };
        let online = Self { stream, inbox, id, entered: None, peers: Vec::new(), monsters: HashMap::new(), sent };
        Ok((online, hero))
    }

    fn send(&mut self, msg: Up) {
        // A broken connection shows as the reader's end.
        let _ = net::send(&mut self.stream, &msg).and_then(|()| self.stream.flush());
    }

    pub fn peer_at(&self, p: Vec2) -> Option<usize> {
        self.peers
            .iter()
            .enumerate()
            .filter(|(_, peer)| peer.covers(p))
            .min_by(|a, b| a.1.hero.pos.distance_squared(p).total_cmp(&b.1.hero.pos.distance_squared(p)))
            .map(|(i, _)| i)
    }
}

impl Game {
    /// Forgets the roles of the map left; what the server says of the next one follows.
    pub(crate) fn left_map(&mut self) {
        let o = &mut self.online;
        o.entered = None;
        o.peers.clear();
        o.monsters.clear();
        o.sent.cell = self.hero.cell;
    }

    /// Tells the server the hero went through a portal.
    pub(crate) fn send_portal(&mut self) {
        let (map, cell) = (self.world.id, self.hero.cell);
        let o = &mut self.online;
        o.sent.cell = cell;
        o.send(Up::Portal { map, cell: cell.to_array() });
    }

    /// Tells the server the developer panel put the hero where it stands.
    pub(crate) fn send_teleport(&mut self) {
        let (map, cell) = (self.world.id, self.hero.cell);
        let o = &mut self.online;
        o.sent.cell = cell;
        o.send(Up::Teleport { map, cell: cell.to_array() });
    }

    /// Hits hero `id` for `damage`, as the server will tell everyone who sees it.
    pub(crate) fn strike_peer(&mut self, id: u32, damage: u32, now: f64) {
        let dx = self.rng.below(2 * zoomnum::SPREAD) as f32 - zoomnum::SPREAD as f32;
        self.online.send(Up::Strike { hero: id, damage });
        if let Some(p) = self.online.peers.iter_mut().find(|p| p.id == id) {
            p.numbers.push(ZoomNum { value: damage, start: now, dx, color: zoomnum::HERO_BLOW });
        }
    }

    pub(crate) fn send_died(&mut self) {
        self.online.send(Up::Died);
    }

    pub(crate) fn send_revive(&mut self, here: bool) {
        self.online.send(Up::Revive { here });
    }

    pub(crate) fn send_raise(&mut self, hero: u32) {
        self.online.send(Up::Raise { hero });
    }

    pub(crate) fn send_shackle(&mut self, hero: u32, secs: u32) {
        self.online.send(Up::Shackle { hero, secs });
    }

    pub(crate) fn send_trade_ask(&mut self, hero: u32) {
        self.online.send(Up::TradeAsk { hero });
    }

    /// Tells the server it hit monster `i` for `damage`.
    pub(crate) fn send_hit(&mut self, i: usize, damage: u32) {
        let id = self.monsters[i].id;
        self.online.send(Up::Hit { monster: id, damage });
    }

    /// Takes in what the server said and moves the other heroes on.
    pub(crate) fn hear_server(&mut self, now: f64) {
        let o = &mut self.online;
        let mut said = Vec::new();
        let closed = loop {
            match o.inbox.try_recv() {
                Ok(msg) => said.push(msg),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        for msg in said {
            self.apply(msg, now);
        }
        if self.quit {
            return;
        }
        if closed {
            eprintln!("the server closed the connection");
            self.quit = true;
            return;
        }
        for p in &mut self.online.peers {
            p.numbers.retain(|n| !n.done(now));
            p.fx.retain(|&(name, at)| now < at + crate::hit_fx_ms(name));
            p.hero.update(now, &self.world, None, &self.vfs, &self.db, &mut p.model);
            if p.bubble.as_ref().is_some_and(|(_, at)| now - at > 10_000.0) {
                p.bubble = None;
            }
        }
    }

    fn apply(&mut self, msg: Down, now: f64) {
        if let Down::Place { map, cell } = msg {
            let cell = IVec2::from_array(cell);
            if map != self.world.id {
                if let Err(e) = self.change_map(map, Some(cell), now) {
                    eprintln!("the server put the hero on map {map}, which failed: {e:#}");
                }
            } else {
                let far = (cell - self.hero.cell).abs().max_element() > LOST;
                self.hero.halt();
                self.hero.teleport(&self.world, cell, now);
                if far {
                    // The server shows the roles round where the hero now stands.
                    self.left_map();
                    self.forget_monsters();
                }
            }
            self.online.sent.cell = self.hero.cell;
            return;
        }
        let o = &mut self.online;
        match msg {
            Down::Welcome { .. } | Down::Refused(_) | Down::Place { .. } => {}
            Down::Replaced => {
                eprintln!("{} logged in elsewhere", self.hero.name);
                self.quit = true;
            }
            Down::Entered(map) => o.entered = Some(map),
            Down::Notice { text, name } => self.ui.notice(text, &name),
            Down::Revived(id) if id == o.id => self.revive(now),
            Down::TradeAsked(id) => {
                if let Some(p) = o.peers.iter().find(|p| p.id == id) {
                    self.ui.notice_of(&p.name.clone(), crate::ui::TRADE_ASKED);
                }
            }
            Down::TradeOpen { name, level, .. } => self.ui.open_trade(name, level),
            Down::TradeOffered { mine, stack } => self.ui.trade_offered(mine, stack),
            Down::TradeAgreed { mine } => self.ui.trade_agreed(mine),
            Down::TradeClosed => self.ui.trade = None,
            Down::TradeDone { gave, got } => self.ui.trade_done(&gave, &got),
            Down::Struck { id, damage, .. } if id == o.id => self.take_blow(damage, now),
            Down::Said { channel, from, to, body } => {
                let talk = self.ui.hear(channel, &from, &to, &body);
                if let Some(p) = o.peers.iter_mut().find(|p| p.name == from) {
                    if talk {
                        p.bubble = Some((body, now));
                    } else if channel == WHISPER {
                        self.ui.open_whisper(&from, Some(p.level));
                    }
                }
            }
            // The rest speak of the map the server thinks the hero is on.
            _ if o.entered != Some(self.world.id) => {}
            Down::Shackled { id, by, secs } => {
                let effect = if secs > 0 { crate::SHACKLE_HIT } else { crate::SHACKLE_MISS };
                let until = now + f64::from(secs) * 1000.0;
                if id == o.id {
                    if secs > 0 {
                        self.shackled = until;
                        self.hero.halt();
                    }
                    self.hit_fx.push((None, effect.into(), now));
                } else if let Some(p) = o.peers.iter_mut().find(|p| p.id == id) {
                    if secs > 0 {
                        p.shackled = until;
                        p.hero.halt();
                    }
                    p.fx.push((effect, now));
                }
                if let Some(p) = o.peers.iter_mut().find(|p| p.id == by) {
                    p.fx.push((crate::SHACKLE_CAST, now));
                }
            }
            Down::Appear { id, name, profession, level, look, cell, gesture, dead, shackle_ms } => {
                o.peers.retain(|p| p.id != id);
                let Some(mut model) = model(&self.vfs, &self.db, look) else { return };
                let mut hero = Hero::new(&self.world, IVec2::from_array(cell), Profession(profession), level);
                hero.name = name.clone();
                if dead {
                    // Long dead: lying, or a ghost already.
                    hero.die(now - 2.0 * GHOST_MS);
                    if is_ghost(look) {
                        hero.haunt(now);
                    }
                } else if gesture != 0 {
                    hero.gesture(gesture, now, &self.vfs, &self.db, &mut model);
                }
                o.peers.push(Peer { id, name, hero, model, hull: Vec::new(), bubble: None, level, numbers: Vec::new(), fx: Vec::new(), shackled: now + f64::from(shackle_ms) });
            }
            Down::MonsterAttack { id, hero } => {
                let Some(&i) = o.monsters.get(&id) else { return };
                let target = if hero == o.id {
                    Some(self.hero.pos)
                } else {
                    o.peers.iter().find(|p| p.id == hero).map(|p| p.hero.pos)
                };
                let Some(target) = target else { return };
                let lands = self.monsters[i].strike(now, target, &self.vfs, &self.db);
                if hero == o.id {
                    // `Damage.MonsterMelee`: its attack less the hero's defense, at least 1.
                    let (lo, hi) = self.monsters[i].kind.attack;
                    let defense = self.hero.stats(self.ui.worn_items()).defense;
                    let damage = self.rng.range(lo, hi).saturating_sub(defense).max(1);
                    self.blows.push((lands, damage));
                }
            }
            Down::Struck { id, by, damage } => {
                let dx = self.rng.below(2 * zoomnum::SPREAD) as f32 - zoomnum::SPREAD as f32;
                if by != o.id
                    && let Some(p) = o.peers.iter_mut().find(|p| p.id == id)
                {
                    p.numbers.push(ZoomNum { value: damage, start: now, dx, color: [1.0; 3] });
                    p.hero.flinch(now, &self.vfs, &self.db, &mut p.model);
                }
            }
            Down::Died(id) => {
                if let Some(p) = o.peers.iter_mut().find(|p| p.id == id) {
                    p.shackled = 0.0;
                    p.hero.die(now);
                }
                if self.foe == Some(id) {
                    self.foe = None;
                }
            }
            Down::Revived(id) => {
                if let Some(p) = o.peers.iter_mut().find(|p| p.id == id) {
                    p.shackled = 0.0;
                    p.hero.revive(now);
                }
            }
            Down::Moved { id, cell, step } => {
                let Some(p) = o.peers.iter_mut().find(|p| p.id == id) else { return };
                let cell = IVec2::from_array(cell);
                if (cell - p.hero.cell).abs().max_element() > LOST {
                    p.hero.teleport(&self.world, cell, now);
                } else if step == Step::Jump {
                    p.hero.jump_to(cell);
                } else {
                    p.hero.stop_gesture(now);
                    p.hero.run = step == Step::Run;
                    p.hero.walk_to_point(self.world.cell_to_world(cell));
                }
            }
            Down::Looked { id, look } => {
                if let Some(p) = o.peers.iter_mut().find(|p| p.id == id)
                    && let Some(model) = model(&self.vfs, &self.db, look)
                {
                    p.model = model;
                    if is_ghost(look) {
                        p.hero.haunt(now);
                    }
                }
            }
            Down::Acted { id, action, facing } => {
                if let Some(p) = o.peers.iter_mut().find(|p| p.id == id) {
                    p.hero.play(now, action, facing, &self.vfs, &self.db, &mut p.model);
                }
            }
            Down::Gestured { id, action } => {
                if let Some(p) = o.peers.iter_mut().find(|p| p.id == id) {
                    if action == 0 {
                        p.hero.stop_gesture(now);
                    } else {
                        p.hero.gesture(action, now, &self.vfs, &self.db, &mut p.model);
                    }
                }
            }
            Down::Gone(id) => o.peers.retain(|p| p.id != id),
            Down::MonsterAppear { id, kind, cell, hp } => {
                let cell = IVec2::from_array(cell);
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].appear(&self.world, cell, hp, now);
                    return;
                }
                let Some(kind) = self.kinds.get(&kind) else { return };
                match Monster::new(&self.vfs, &self.db, &self.world, kind, cell) {
                    Ok(mut m) => {
                        m.id = id;
                        m.appear(&self.world, cell, hp, now);
                        o.monsters.insert(id, self.monsters.len());
                        self.monsters.push(m);
                    }
                    Err(e) => eprintln!("{}: {e:#}", kind.name),
                }
            }
            Down::MonsterWalk { id, cell } => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].walk_to(&self.world, IVec2::from_array(cell));
                }
            }
            Down::MonsterHurt { id, by, damage, hp } => {
                let Some(&i) = o.monsters.get(&id) else { return };
                let from = o.peers.iter().find(|p| p.id == by).map(|p| p.hero.pos);
                let mine = by == o.id;
                let m = &mut self.monsters[i];
                if !mine && m.alive() {
                    m.hurt(now, damage, from, &self.world, &self.vfs, &self.db);
                }
                if hp == 0 && m.alive() {
                    // Felled by blows this hero didn't see land.
                    let left = m.hp;
                    m.hurt(now, left, from, &self.world, &self.vfs, &self.db);
                } else if m.alive() {
                    m.hp = hp;
                }
                if !self.monsters[i].alive() && self.target == Some(i) {
                    self.target = None;
                }
            }
            Down::MonsterBorn { id, cell } => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].born(&self.world, IVec2::from_array(cell), now, &self.vfs, &self.db);
                }
            }
            Down::MonsterGone(id) => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].hide();
                    if self.target == Some(i) {
                        self.target = None;
                    }
                }
            }
        }
    }

    /// Tells the server what the hero did since it last heard.
    pub(crate) fn tell_server(&mut self, now: f64) {
        let said = std::mem::take(&mut self.ui.said);
        let trade = std::mem::take(&mut self.ui.trade_acts);
        let look: net::Look = self.hero_look().into();
        let power = self.battle_power();
        let o = &mut self.online;
        let items = self.ui.inv.stacks();
        if o.sent.items.as_ref() != Some(&items) {
            o.send(Up::Items { bag: items.0.clone(), worn: items.1.clone() });
            o.sent.items = Some(items);
        }
        for (channel, to, body) in said {
            o.send(Up::Say { channel, to, body });
        }
        for act in trade {
            o.send(match act {
                TradeAct::Offer(slot) => Up::TradeOffer { slot },
                TradeAct::Agree => Up::TradeAgree,
                TradeAct::Cancel => Up::TradeCancel,
            });
        }
        if o.sent.look != Some(look) {
            o.sent.look = Some(look);
            o.send(Up::Look(look));
        }
        let h = &self.hero;
        if let Some(to) = h.jump_dest() {
            if to != o.sent.cell {
                o.sent.cell = to;
                o.send(Up::Move { cell: to.to_array(), step: Step::Jump });
            }
        } else if h.cell != o.sent.cell {
            o.sent.cell = h.cell;
            let step = if h.run { Step::Run } else { Step::Walk };
            o.send(Up::Move { cell: h.cell.to_array(), step });
        }
        if let Some((action, start)) = h.swing()
            && start != o.sent.swing
        {
            o.sent.swing = start;
            o.send(Up::Act { action, facing: h.facing() });
        }
        if h.posture() != o.sent.gesture {
            o.sent.gesture = h.posture();
            o.send(Up::Gesture(o.sent.gesture));
        }
        let progress = (h.level, h.exp, h.hp, h.mp, power);
        if progress != o.sent.progress && now - o.sent.progress_at >= PROGRESS_MS {
            o.sent.progress = progress;
            o.sent.progress_at = now;
            o.send(Up::Progress { level: h.level, exp: h.exp, hp: h.hp, mp: h.mp, power });
        }
    }
}
