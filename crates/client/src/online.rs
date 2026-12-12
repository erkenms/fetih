//! Playing on a server: the connection, the other heroes, and the server's monsters.

use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Write};
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use anyhow::{Context, Result, bail};
use glam::{IVec2, Vec2};
use net::{Down, SkillImpact, SlotChange, Step, Up};
use tq::Vfs;

use crate::Game;
use crate::GroundItem;
use crate::hero::{Hero, Profession};
use crate::hero::GHOST_MS;
use crate::monster::Monster;
use crate::role::{self, Look, Model, RoleDb};
use crate::ui::{ShopAct, TradeAct};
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
    /// What the server lets this account do: the developer panel is for game masters.
    pub role: net::Role,
    /// The map the server last said it speaks of; what it says of roles elsewhere is stale.
    entered: Option<net::MapId>,
    pub peers: Vec<Peer>,
    pub npcs: Vec<Npc>,
    /// The server's monster ids, to where they are in `Game::monsters`.
    monsters: HashMap<u32, usize>,
    sent: Sent,
}

/// What the server last heard of the hero.
#[derive(Default)]
struct Sent {
    cell: IVec2,
    look: Option<net::Look>,
    bag: Vec<Option<net::Stack>>,
    worn: Vec<Option<net::Stack>>,
    item_seq: u32,
    item_edits: VecDeque<(u32, Vec<SlotChange>)>,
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
    pub black_spot_until: f64,
    pub poison_until: f64,
    pub fatigue_until: f64,
}

impl Peer {
    pub fn covers(&self, p: Vec2) -> bool {
        role::covers(&self.hull, p)
    }
}

/// An NPC standing on the map.
pub struct Npc {
    pub id: u32,
    pub name: String,
    pub dir: u8,
    pub cell: IVec2,
    pub pos: Vec2,
    pub ground: f32,
    pub model: Model,
    pub hull: Vec<[Vec2; 3]>,
    pub height: f32,
}

impl Npc {
    pub fn covers(&self, p: Vec2) -> bool {
        role::covers(&self.hull, p)
    }

    pub fn pose(&mut self, now: f64, vfs: &Vfs, db: &RoleDb) -> role::Pose {
        let frames = self.model.frames(vfs, db, 100);
        let frame = ((now / 66.0) as u32 % frames.max(1)) as f32;
        role::Pose {
            feet: self.pos,
            lift: 0.0,
            ground: self.ground,
            facing_deg: f32::from(self.dir) * 45.0,
            action: 100,
            frame,
            scale: role::ROLE_SCALE,
            r_weapon_scale: 1.0,
        }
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
    #[cfg(test)]
    pub fn knows_monster(&self, id: u32) -> bool {
        self.monsters.contains_key(&id)
    }

    /// Logs in as `name`, made `profession` and looking `look` if new.
    pub fn connect(addr: &str, name: &str, password: &str, profession: u8, look: Look) -> Result<(Self, net::Hero, u64)> {
        let addr = if addr.contains(':') { addr.to_string() } else { format!("{addr}:{}", net::PORT) };
        let mut stream = TcpStream::connect(&addr).with_context(|| format!("connect to {addr}"))?;
        stream.set_nodelay(true)?;
        let login = Up::Login { name: name.into(), password: password.into(), profession, look: look.into() };
        net::send(&mut stream, &login)?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let (id, hero, now_ms) = match net::recv(&mut reader)? {
            Down::Welcome { id, hero, now_ms } => (id, hero, now_ms),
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
        let mut sent = Sent { cell: IVec2::from_array(hero.cell), bag: hero.bag.clone(), worn: hero.worn.clone(), ..Sent::default() };
        sent.bag.resize(net::BAG_SLOTS, None);
        sent.worn.resize(net::WORN_SLOTS, None);
        let online = Self { stream, inbox, id, role: hero.role, entered: None, peers: Vec::new(), npcs: Vec::new(), monsters: HashMap::new(), sent };
        Ok((online, hero, now_ms))
    }

    fn send(&mut self, msg: Up) {
        // A broken connection shows as the reader's end.
        let _ = net::send(&mut self.stream, &msg).and_then(|()| self.stream.flush());
    }

    fn sync_items(&mut self, inv: &crate::ui::Inventory) {
        let mut changes = Vec::new();
        for (slot, (&before, after)) in self.sent.bag.iter().chain(&self.sent.worn)
            .zip(inv.bag.iter().chain(&inv.worn).map(|s| s.map(|s| [s.id, s.amount])))
            .enumerate()
        {
            if before != after {
                changes.push(SlotChange { slot, before, after });
            }
        }
        if !changes.is_empty() {
            self.sent.item_seq += 1;
            let seq = self.sent.item_seq;
            self.send(Up::Items { seq, changes: changes.clone() });
            self.sent.item_edits.push_back((seq, changes));
            (self.sent.bag, self.sent.worn) = inv.stacks();
        }
    }

    fn sync_move(&mut self, h: &Hero) {
        let (to, step) = match h.jump_dest() {
            Some(to) => (to, Step::Jump),
            None => (h.cell, if h.run && h.defensive_stance.is_none() { Step::Run } else { Step::Walk }),
        };
        if to != self.sent.cell {
            self.sent.cell = to;
            self.send(Up::Move { cell: to.to_array(), step });
        }
    }

    pub fn peer_at(&self, p: Vec2) -> Option<usize> {
        self.peers
            .iter()
            .enumerate()
            .filter(|(_, peer)| peer.covers(p))
            .min_by(|a, b| a.1.hero.pos.distance_squared(p).total_cmp(&b.1.hero.pos.distance_squared(p)))
            .map(|(i, _)| i)
    }

    pub fn npc_at(&self, p: Vec2) -> Option<usize> {
        self.npcs
            .iter()
            .enumerate()
            .filter(|(_, npc)| npc.covers(p))
            .min_by(|a, b| a.1.pos.distance_squared(p).total_cmp(&b.1.pos.distance_squared(p)))
            .map(|(i, _)| i)
    }
}

impl Game {
    /// Forgets the roles of the map left; what the server says of the next one follows.
    pub(crate) fn left_map(&mut self) {
        let o = &mut self.online;
        o.entered = None;
        o.peers.clear();
        o.npcs.clear();
        o.monsters.clear();
        self.ui.close_npc_dialog();
        self.ui.close_shop();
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

    pub(crate) fn send_blink(&mut self) {
        let o = &mut self.online;
        o.sent.cell = self.hero.cell;
        o.send(Up::Move { cell: self.hero.cell.to_array(), step: Step::Blink });
    }

    /// Hits hero `id` for `damage`, as the server will tell everyone who sees it.
    pub(crate) fn strike_peer(&mut self, id: u32, damage: u32) {
        self.online.sync_move(&self.hero);
        self.online.send(Up::Strike { hero: id, damage });
    }

    pub(crate) fn send_skill_impact(&mut self, hero: u32, spell: Option<(u32, usize)>, impact: SkillImpact) {
        self.online.sync_move(&self.hero);
        self.online.send(Up::SkillImpact { hero, spell, impact });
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

    pub(crate) fn send_team(&mut self, action: net::TeamAction) {
        self.online.send(Up::Team(action));
    }

    pub(crate) fn send_trade_ask(&mut self, hero: u32) {
        self.online.send(Up::TradeAsk { hero });
    }

    pub(crate) fn send_drop(&mut self, slot: usize, stack: net::Stack, near: IVec2) {
        self.online.sync_items(&self.ui.inv);
        self.online.sync_move(&self.hero);
        self.online.send(Up::Drop { slot, stack, near: near.to_array() });
    }

    pub(crate) fn send_pickup(&mut self, id: u32) {
        self.online.sync_items(&self.ui.inv);
        self.online.sync_move(&self.hero);
        self.online.send(Up::PickUp(id));
    }

    pub(crate) fn send_spawn_item(&mut self, stack: net::Stack, cell: IVec2) {
        self.online.send(Up::SpawnItem { stack, cell: cell.to_array() });
    }

    pub(crate) fn send_npc_talk(&mut self, id: u32) {
        self.online.sync_move(&self.hero);
        self.online.send(Up::NpcTalk(id));
    }

    /// Tells the server it hit monster `i` for `damage`.
    pub(crate) fn send_hit(&mut self, i: usize, damage: u32, from: Option<Vec2>, poison: bool, fatal: bool) {
        let id = self.monsters[i].id;
        self.online.send(Up::Hit { monster: id, damage, from: from.map(|p| p.to_array()), poison, fatal });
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

    fn peer_hit(&mut self, id: u32, by: u32, damage: u32, now: f64) {
        let dx = self.rng.below(2 * zoomnum::SPREAD) as f32 - zoomnum::SPREAD as f32;
        let me = self.online.id;
        if let Some(p) = self.online.peers.iter_mut().find(|p| p.id == id) {
            let color = if by == me { zoomnum::HERO_BLOW } else { [1.0; 3] };
            p.numbers.push(ZoomNum { value: damage, start: now, dx, color });
            p.hero.flinch(now, &self.vfs, &self.db, &mut p.model);
        }
    }

    fn apply_skill_impact(&mut self, id: u32, by: u32, spell: Option<(u32, usize)>, impact: SkillImpact, now: f64) {
        use SkillImpact::*;
        let until = |secs| now + 1000.0 * f64::from(secs);
        let mine = id == self.online.id;
        if by != self.online.id
            && let Some((spell, level)) = spell
            && let Some(rank) = self.ui.magics.get(&spell).and_then(|m| m.ranks.get(level))
        {
            if !rank.art.target_effect.is_empty() {
                let target = (!mine).then_some(crate::Target::Peer(id));
                self.hit_fx.push((target, rank.art.target_effect.clone(), now));
            }
            self.sound.play(&self.vfs, &rank.art.sound);
        }
        if mine {
            if (self.hero.dead() || self.hero.hp == 0) && !matches!(impact, Cleanse { .. } | Displace { .. }) {
                return;
            }
            let share_of_life = |share| (u64::from(self.hero.hp) * u64::from(share) / 100).max(1) as u32;
            match impact {
                Damage(damage) => {
                    let physical = spell.is_none_or(|(id, level)| self.ui.magics.get(&id)
                        .and_then(|m| m.ranks.get(level)).is_some_and(|r| r.weapon_share().is_some()));
                    self.take_pvp_blow(damage, physical, now);
                }
                LifeShare(share) => self.take_blow(share_of_life(share), now),
                DispelFly { share, chance: 100 } if self.hero.flying(now) => {
                    self.take_blow(share_of_life(share), now);
                    self.hero.fly_until = 0.0;
                    if self.active_xp.is_some_and(|xp| xp.id == crate::skill::FLY) {
                        self.active_xp = None;
                    }
                }
                DispelFly { .. } => {}
                Heal(amount) => {
                    let max = self.hero.stats(self.ui.worn_items()).max_hp;
                    self.hero.hp = self.hero.hp.saturating_add(amount).min(max);
                }
                Poison { share, step, times, .. } => {
                    self.poison = Some(crate::Poison { share, every: f64::from(step) * 1000.0, next: until(step), left: times });
                }
                PoisonStar { secs, .. } if secs > 0 => self.no_potion_until = until(secs),
                PoisonStar { .. } => {}
                Fatigue { secs, stamina } => self.fatigue = (stamina, until(secs)),
                Mark(secs) => self.black_spot_until = until(secs),
                Buff { share, secs } => {
                    let value = Some((share, until(secs)));
                    match spell.map(|(id, _)| id) {
                        Some(crate::skill::STIGMA) => self.stigma = value,
                        Some(crate::skill::MAGIC_SHIELD) => self.defense_buff = value,
                        Some(crate::skill::STAR_ACCURACY) => self.accuracy_buff = value,
                        _ => {}
                    }
                }
                Roar => self.hero.add_xp(100, now),
                Cleanse { shackle } => {
                    self.cleanse();
                    if shackle { self.shackled = 0.0; }
                }
                Displace { cell, motion } => {
                    self.online.sent.cell = IVec2::from_array(cell);
                    if self.hero.hp == 0 && !self.hero.dead() {
                        self.hero.teleport(&self.world, IVec2::from_array(cell), now);
                    } else if !self.hero.dead() {
                        self.hero.displace(IVec2::from_array(cell), motion, now, &self.world, &self.vfs, &self.db, &mut self.model);
                    }
                }
            }
        } else if let Damage(damage) = impact {
            self.peer_hit(id, by, damage, now);
        } else if let Some(p) = self.online.peers.iter_mut().find(|p| p.id == id) {
            match impact {
                Mark(secs) => p.black_spot_until = until(secs),
                Poison { step, times, .. } => p.poison_until = until(step * times),
                Fatigue { secs, .. } => p.fatigue_until = until(secs),
                Cleanse { shackle } => {
                    p.poison_until = 0.0;
                    p.fatigue_until = 0.0;
                    p.black_spot_until = 0.0;
                    if shackle { p.shackled = 0.0; }
                }
                Displace { cell, motion } => {
                    p.hero.displace(IVec2::from_array(cell), motion, now, &self.world, &self.vfs, &self.db, &mut p.model);
                }
                _ => {}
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
                self.hero.halt();
                self.hero.teleport(&self.world, cell, now);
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
            Down::Entered(map) => {
                let reset = o.entered.is_some();
                o.entered = Some(map);
                self.ground.clear();
                self.pickup = None;
                if reset {
                    o.peers.clear();
                    o.npcs.clear();
                    o.monsters.clear();
                    self.forget_monsters();
                }
            }
            Down::NpcDialog(dialog) => self.ui.open_npc_dialog(dialog),
            Down::NpcDialogClose => self.ui.close_npc_dialog(),
            Down::ShopOpen { npc, items } => self.ui.open_shop(npc, items),
            Down::ShopClose => self.ui.close_shop(),
            Down::NpcAppear { id, name, look, dir, cell } => {
                if o.entered != Some(self.world.id) {
                    return;
                }
                let cell = IVec2::from_array(cell);
                let pos = self.world.cell_to_world(cell);
                let ground = self.world.stacked(cell) as f32;
                let Ok(mut model) = Model::npc(&self.vfs, &self.db, look) else {
                    eprintln!("failed to load NPC {id} ({name}) look {look}");
                    return;
                };
                model.frames(&self.vfs, &self.db, 100);
                let pose = role::Pose {
                    feet: pos,
                    lift: 0.0,
                    ground,
                    facing_deg: f32::from(dir) * 45.0,
                    action: 100,
                    frame: 0.0,
                    scale: role::ROLE_SCALE,
                    r_weapon_scale: 1.0,
                };
                let mut verts = Vec::new();
                let mut idx = Vec::new();
                let mut batches = Vec::new();
                model.build(&pose, &crate::gfx::Graphics { smoothing: 0, ..Default::default() }, &mut verts, &mut idx, &mut batches);
                let height = verts.iter().map(|v| pos.y - ground - v.pos[1]).fold(80.0f32, f32::max);
                o.npcs.retain(|n| n.id != id);
                o.npcs.push(Npc { id, name, dir, cell, pos, ground, model, hull: Vec::new(), height });
            }
            Down::NpcGone(id) => o.npcs.retain(|n| n.id != id),
            Down::Notice { text, name } => self.ui.notice(&text, &name),
            Down::Revived(id) if id == o.id => self.revive(now),
            Down::TradeAsked(id) => {
                if let Some(p) = o.peers.iter().find(|p| p.id == id) {
                    self.ui.notice("trade_asked", &p.name.clone());
                }
            }
            Down::TradeOpen { name, level, revision, .. } => self.ui.open_trade(name, level, revision),
            Down::TradeOffered { slot, stack, revision } => self.ui.trade_offered(slot, stack, revision),
            Down::TradeSilver { mine, amount, revision } => self.ui.trade_silver(mine, amount, revision),
            Down::TeamRoster { members, rules } => self.ui.team_roster(members, rules, o.id),
            Down::TeamRequest { from, name, invite } => self.ui.team_request(from, name, invite),
            Down::TeamRequestGone(from) => self.ui.team_request_gone(from),
            Down::TeamExperience(amount) => self.hero.gain_exp(u64::from(amount), self.ui.worn_items()),
            Down::TradeAgreed { mine } => self.ui.trade_agreed(mine),
            Down::TradeClosed | Down::TradeDone => self.ui.close_trade(),
            Down::Inventory { seq, mut bag, mut worn, silver } => {
                o.sync_items(&self.ui.inv);
                while o.sent.item_edits.front().is_some_and(|(n, _)| *n <= seq) {
                    o.sent.item_edits.pop_front();
                }
                // The ground or a trade can change a slot while an edit to it is in flight.
                for (_, changes) in &o.sent.item_edits {
                    net::edit_items(&mut bag, &mut worn, changes);
                }
                let before = self.ui.inv.worn;
                self.ui.inv.restore(&bag, &worn);
                self.ui.silver = silver;
                (o.sent.bag, o.sent.worn) = (bag, worn);
                if before != self.ui.inv.worn {
                    self.refresh_model();
                }
            }
            Down::Struck { id, by, damage } if id == o.id => {
                if !self.hero.flying(now) && !self.try_counter_kill(by, now) {
                    self.take_pvp_blow(damage, true, now);
                }
            }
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
            Down::SkillImpact { id, by, spell, impact } => self.apply_skill_impact(id, by, spell, impact, now),
            Down::GroundItem { id, type_id, cell } => {
                self.ground.push(GroundItem { id, type_id, cell: IVec2::from_array(cell) });
            }
            Down::GroundGone(id) => self.ground.retain(|item| item.id != id),
            Down::Dropped(id) => self.sound.drop_item(&self.vfs, id),
            Down::PickedUp => {
                if !self.hero.dead() && !self.hero.busy() {
                    self.hero.start_pick(now, &self.vfs, &self.db, &mut self.model);
                }
            }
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
            Down::Appear { id, name, role, profession, level, look, cell, gesture, dead, shackle_ms } => {
                o.peers.retain(|p| p.id != id);
                let Some(mut model) = model(&self.vfs, &self.db, look) else { return };
                let mut hero = Hero::new(&self.world, IVec2::from_array(cell), Profession(profession), level);
                hero.name = format!("{name}{}", role.tag());
                if dead {
                    // Long dead: lying, or a ghost already.
                    hero.die(now - 2.0 * GHOST_MS);
                    if is_ghost(look) {
                        hero.haunt(now);
                    }
                } else if gesture != 0 {
                    hero.gesture(gesture, now, &self.vfs, &self.db, &mut model);
                }
                o.peers.push(Peer { id, name, hero, model, hull: Vec::new(), bubble: None, level, numbers: Vec::new(), fx: Vec::new(), shackled: now + f64::from(shackle_ms), black_spot_until: 0.0, poison_until: 0.0, fatigue_until: 0.0 });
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
                if hero == o.id && !self.hero.flying(now) {
                    // `Damage.MonsterMelee`: its attack less the hero's defense (with Shield / Magic Shield), at least 1.
                    let (lo, hi) = self.monsters[i].kind.attack;
                    let defense = self.effective_defense(now);
                    let damage = self.rng.range(lo, hi).saturating_sub(defense).max(1);
                    self.blows.push((lands, damage));
                }
            }
            Down::Struck { id, by, damage } => self.peer_hit(id, by, damage, now),
            Down::Died(id) => {
                if let Some(p) = o.peers.iter_mut().find(|p| p.id == id) {
                    p.shackled = 0.0;
                    p.black_spot_until = 0.0;
                    p.poison_until = 0.0;
                    p.fatigue_until = 0.0;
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
                } else if step == Step::Blink {
                    p.hero.blink(&self.world, cell, now);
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
            Down::Gone(id) => {
                o.peers.retain(|p| p.id != id);
                if self.foe == Some(id) {
                    self.foe = None;
                }
            }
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
            Down::MonsterHurt { id, by, damage, dealt, hp, from, poison, fatal } => {
                let Some(&i) = o.monsters.get(&id) else { return };
                let mine = by == o.id;
                if poison {
                    self.monsters[i].hp = hp;
                    if mine {
                        self.monster_number(i, dealt, now);
                    }
                    return;
                }
                let from = if mine { from.map(Vec2::from_array) } else { o.peers.iter().find(|p| p.id == by).map(|p| p.hero.pos) };
                self.monster_hurt(i, hp, from, now);
                if mine {
                    self.monster_credit(i, damage, dealt, hp == 0, fatal, now);
                } else if fatal {
                    self.fatal_fx(i, hp == 0, now);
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
        o.sync_items(&self.ui.inv);
        for (channel, to, body) in said {
            o.send(Up::Say { channel, to, body });
        }
        for action in self.ui.team_acts.drain(..) {
            o.send(Up::Team(action));
        }
        for (option, input) in self.ui.npc_replies.drain(..) {
            o.send(Up::NpcReply { option, input });
        }
        for act in self.ui.shop_acts.drain(..) {
            o.send(match act {
                ShopAct::Buy { npc, item } => Up::ShopBuy { npc, item },
                ShopAct::Sell { npc, slot } => Up::ShopSell { npc, slot },
            });
        }
        for act in trade {
            o.send(match act {
                TradeAct::Offer(slot) => Up::TradeOffer { slot },
                TradeAct::Silver(amount) => Up::TradeSilver(amount),
                TradeAct::Agree(revision) => Up::TradeAgree(revision),
                TradeAct::Cancel => Up::TradeCancel,
            });
        }
        if o.sent.look != Some(look) {
            o.sent.look = Some(look);
            o.send(Up::Look(look));
        }
        let h = &self.hero;
        o.sync_move(h);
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
        if progress != o.sent.progress && (now - o.sent.progress_at >= PROGRESS_MS
            || (h.level, h.exp) != (o.sent.progress.0, o.sent.progress.1))
        {
            o.sent.progress = progress;
            o.sent.progress_at = now;
            o.send(Up::Progress { level: h.level, exp: h.exp, hp: h.hp, mp: h.mp, power });
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn player_targets_share_spell_geometry_and_status_effects() {
        use crate::{Aim, Poison, Target, test_game};
        let Some(mut game) = test_game() else { return };
        let origin = game.hero.cell;
        let cell = origin + IVec2::new(5, 0);
        let pos = game.world.cell_to_world(cell);
        game.apply(Down::Entered(game.world.id), 0.0);
        game.apply(Down::Appear {
            id: 2, name: "Rival".into(), role: net::Role::Player, profession: 10, level: 1, look: game.hero_look().into(),
            cell: cell.to_array(), gesture: 0, dead: false, shackle_ms: 0,
        }, 0.0);
        game.online.peers[0].hull = vec![[pos - Vec2::splat(10.0), pos + Vec2::new(10.0, -10.0), pos + Vec2::Y * 20.0]];
        assert!(!game.aim_spell(1000, pos, 0.0));
        game.world.id = net::MapId::by_key("phoenix_castle").unwrap();
        assert!(game.aim_spell(1000, pos, 0.0));
        assert!(matches!(game.spell, Some((1000, Aim::Role(Target::Peer(2))))));
        assert!(game.in_fan(origin, cell, 6, 45.0).contains(&Target::Peer(2)));
        assert!(!game.in_fan(origin, cell, 4, 45.0).contains(&Target::Peer(2)));
        assert!(game.in_line(origin, cell, 1.5).contains(&Target::Peer(2)));
        assert!(game.around(cell, 1, 28, None).contains(&Target::Peer(2)));

        game.apply(Down::Entered(net::MapId::by_key("phoenix_castle").unwrap()), 0.0);
        game.hero.hp = 12;
        let impact = |impact| Down::SkillImpact { by: 2, id: 1, spell: None, impact };
        game.apply(impact(SkillImpact::Poison { share: 100, step: 3, times: 2, chance: 100 }), 0.0);
        assert_eq!(Poison::tick(&mut game.poison, game.hero.hp, 2999.0), None);
        assert_eq!(Poison::tick(&mut game.poison, game.hero.hp, 3000.0), Some(11));
        game.apply(impact(SkillImpact::Cleanse { shackle: false }), 3100.0);
        assert!(game.poison.is_none());
        game.apply(impact(SkillImpact::Damage(7)), 3200.0);
        assert_eq!(game.hero.hp, 5);
        game.apply(impact(SkillImpact::Heal(10)), 3300.0);
        assert_eq!(game.hero.hp, 15);
    }

    use super::*;

    #[test]
    fn monster_credit_follows_the_confirmed_hit_and_killer() {
        let Some(mut game) = crate::test_game_on(crate::test_server(Vec::new(), false)) else { return };
        game.apply(Down::Entered(game.world.id), 0.0);
        game.apply(Down::MonsterAppear { id: 10, kind: "pheasant".into(), cell: game.hero.cell.to_array(), hp: 8 }, 0.0);
        let mine = game.online.id;
        game.hit_monster(0, 99, None, 10.0);
        assert_eq!((game.monsters[0].hp, game.hero.exp, game.hunted), (8, 0, 0));
        game.apply(Down::MonsterHurt { id: 10, by: mine, damage: 5, dealt: 5, hp: 3, from: None, poison: false, fatal: false }, 20.0);
        assert_eq!((game.monsters[0].hp, game.hero.exp, game.hunted), (3, 5, 0));
        game.apply(Down::MonsterHurt { id: 10, by: mine + 1, damage: 99, dealt: 3, hp: 0, from: None, poison: false, fatal: false }, 30.0);
        assert_eq!((game.monsters[0].hp, game.hero.exp, game.hunted), (0, 5, 0));

        game.apply(Down::MonsterBorn { id: 10, cell: game.hero.cell.to_array() }, 8000.0);
        let life = game.monsters[0].hp;
        game.apply(Down::MonsterHurt { id: 10, by: mine, damage: 999, dealt: life, hp: 0, from: None, poison: false, fatal: false }, 8020.0);
        assert_eq!(game.hunted, 1);
    }
}
