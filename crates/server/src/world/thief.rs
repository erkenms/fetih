//! The thieves of saddles and the horses that broke out: each is there for one hero, who alone
//! sees it. It hides, and once it sees its hero it runs and leaps. A rope catches it: it bolts, and
//! loses its strength as long as its hero keeps near enough for the rope to hold.

use std::collections::{HashMap, VecDeque};

use glam::{IVec2, Vec2};
use net::Down;
use rules::geo;
use rules::saddle::{
    HORSES, HORSES_FROM_LEVEL, ROPE_CELL_MS, ROPE_EVERY_MS, ROPE_HOLDS, ROPE_REACH, ROPE_THROW_MS,
    ROPE_WIDTH,
};

use super::fight::Pending;
use super::guard::leap_ms;
use super::{Gait, Monster, NEIGHBORS, World, far, npc, record};
use store::log;

/// From a hero's coming, or the last catch, to the next thief.
const COMES_MS: f64 = 3000.0;
/// It hides at least this far from its hero.
const HIDES: i32 = 22;
/// This far off, and for so long, it has got away and hides again.
const LOST: i32 = 20;
const LOST_MS: f64 = 5000.0;
/// It waits for who falls this far behind, to catch its breath.
const WAITS: i32 = 10;
/// How often it glints on the small map: hiding, and running out of sight.
const GLINT_MS: f64 = 8000.0;
const GLINT_RUNNING_MS: f64 = 2500.0;
/// It stands for this long when it sees its hero.
const STARTLE_MS: f64 = 350.0;
/// A rope moves on this often, and a held one takes this much time off the strength left.
const ROPE_FRAME_MS: f64 = 33.0;
const PULL_MS: f64 = 100.0;
/// Horses come only to who is this near their field.
const FIELD: i32 = 60;
/// A cell of its run; a hero on foot runs one in 100 ms.
const RUN_MS: f64 = 112.0;
const STRIDE: u32 = 5;
/// After so many strides it stops to look back: the moment to throw.
const STRIDES: u32 = 3;
const LOOKS_BACK_MS: f64 = 800.0;
const LEAP: (i32, i32) = (7, 12);
/// A rope holds it back.
const LEAP_ROPED: (i32, i32) = (5, 8);
const LEAP_EVERY_MS: (u32, u32) = (2600, 4200);
/// It lands hard: then it is there to be hit.
const LANDS_MS: f64 = 450.0;
/// It leaps from who is this near.
const NEAR: i32 = 5;
/// It throws its net only from farther than this.
const THROWS: i32 = 5;
const LIES_MS: f64 = 2500.0;

pub(super) struct Thief {
    pub hunter: u32,
    runs: bool,
    /// When a rope last pulled at it, if one holds it.
    roped: Option<f64>,
    /// How long its last run or leap takes, and its strides since it stopped.
    strides: f64,
    ran: u32,
    /// When it next glints and can leap, and when its hero was last near.
    glints: f64,
    leaps_at: f64,
    near_at: f64,
}

impl World {
    /// Thieves come for the heroes in their caves, take their turns, and go.
    pub(super) fn tick_thieves(&mut self, now: f64) {
        let day = npc::day(now);
        let mut filled = Vec::new();
        for (&account, saddles) in self.saddles.iter_mut().filter(|(_, s)| s.day < day) {
            saddles.fill(day);
            filled.push(account);
        }
        for account in filled {
            self.count_thieves(account);
        }
        for id in self.thieves.clone() {
            let Some(m) = self.monsters.get(&id) else {
                self.thieves.retain(|&t| t != id);
                continue;
            };
            let hunter = m.thief.as_ref().unwrap().hunter;
            let gone = (self.players.get(&hunter)).is_none_or(|p| p.hero.map != m.map)
                || m.hp == 0 && now > m.died + LIES_MS;
            if gone {
                self.remove_monster(id);
                self.thieves.retain(|&t| t != id);
            } else if m.hp > 0 {
                self.thief_turn(id, hunter, now);
            }
        }
        for spawn in 0..self.spawns.len() {
            let place = &self.spawns[spawn];
            if !place.kind.thief || place.amount == 0 || place.once {
                continue;
            }
            let (map, horse, at, reach) = (place.map, place.kind.steed, place.at, place.spread);
            let saddle = data::get().items["saddle"];
            for hero in self.heroes_where(|p| {
                p.hero.map == map
                    && !p.dead()
                    && p.online()
                    && now >= p.thief_comes
                    && if horse {
                        (1..=HORSES).contains(&p.hero.horses)
                            && far(p.cell(), at) <= reach as i32 + FIELD
                    } else {
                        p.inv().free_spot(saddle).is_some()
                    }
            }) {
                // One for an account, or its heroes could catch the last one several times.
                let account = self.players[&hero].account;
                let taken = self.thieves.iter().any(|t| {
                    let hunter = self.monsters[t].thief.as_ref().unwrap().hunter;
                    (self.players.get(&hunter)).is_some_and(|p| p.account == account)
                });
                if !taken && (horse || self.saddles[&account].left > 0) {
                    self.thief_comes(spawn, hero, now);
                }
            }
        }
    }

    /// Hero `id` came to a map: its thief is on the way, or none is left to come.
    pub(super) fn enters_cave(&mut self, id: u32) {
        let now = self.now();
        let p = self.player(id);
        p.thief_comes = now + COMES_MS;
        let map = p.hero.map;
        if self
            .spawns
            .iter()
            .any(|s| s.map == map && s.kind.thief && !s.kind.steed)
        {
            let p = &self.players[&id];
            p.tell(Down::Notice(self.thieves_left(id)));
            if p.inv().free_spot(data::get().items["saddle"]).is_none() {
                p.notice(super::BAG_FULL);
            }
        }
    }

    fn count_thieves(&self, account: i64) {
        let left = self.saddles[&account].left;
        for p in self.players.values().filter(|p| p.account == account) {
            p.tell(Down::Thieves(left));
        }
    }

    fn thieves_left(&self, id: u32) -> net::Line {
        match self.saddles[&self.players[&id].account].left {
            0 => net::Line::new("thieves_over"),
            left => net::Line::new("thieves_left").with(net::Arg::Number(left)),
        }
    }

    fn thief_comes(&mut self, spawn: usize, hunter: u32, now: f64) {
        let Some(cell) = self.hideout(spawn, hunter) else {
            return;
        };
        let id = self.next_monster;
        self.next_monster += 1;
        let place = &self.spawns[spawn];
        let mut m = Monster::new(spawn, place, cell, f64::INFINITY);
        m.thief = Some(Thief {
            hunter,
            runs: false,
            glints: now,
            roped: None,
            strides: 1.0,
            ran: 0,
            leaps_at: 0.0,
            near_at: 0.0,
        });
        self.monster_blocks.insert(id, place.map, cell);
        self.monsters.insert(id, m);
        self.thieves.push(id);
        self.refresh(hunter);
    }

    /// Where it hides from its hero: far off, on ground a hero can walk to.
    fn hideout(&mut self, spawn: usize, hunter: u32) -> Option<IVec2> {
        let (map, at, spread) = {
            let s = &self.spawns[spawn];
            (s.map, s.at, s.spread)
        };
        let from = self.players[&hunter].cell();
        let side = 2 * spread as u32 + 1;
        let mut best = None;
        for _ in 0..40 {
            let off = IVec2::new(self.below(side) as i32, self.below(side) as i32);
            let c = at + off - spread;
            let ground = self.map(map)?;
            if !ground.walkable(c) || ground.region_at(c) != ground.region_at(at) {
                continue;
            }
            if far(c, from) >= HIDES {
                return Some(c);
            }
            if best.is_none_or(|b| far(b, from) < far(c, from)) {
                best = Some(c);
            }
        }
        best
    }

    fn thief(&mut self, id: u32) -> &mut Thief {
        self.monster(id).thief.as_mut().unwrap()
    }

    fn thief_turn(&mut self, id: u32, hunter: u32, now: f64) {
        let p = &self.players[&hunter];
        let (at, dead) = (p.cell(), p.dead());
        let m = &self.monsters[&id];
        let (cell, kind, ready) = (m.cell, m.kind, now >= m.next_step);
        let t = m.thief.as_ref().unwrap();
        let (runs, d) = (t.runs, far(at, cell));
        if now >= t.glints {
            let every = if runs { GLINT_RUNNING_MS } else { GLINT_MS };
            p.tell(Down::Glint(cell.to_array()));
            self.thief(id).glints = now + every;
        }
        if !runs {
            if d <= kind.sight && !dead {
                if at != cell {
                    self.turn(id, geo::facing(cell, at));
                }
                self.flees(id, now);
                self.monster(id).next_step = now + STARTLE_MS;
            }
            return;
        }
        if self.pulled(id, hunter, d, dead, now) {
            return;
        }
        if d <= LOST && !dead {
            self.thief(id).near_at = now;
        } else if now > self.thief(id).near_at + LOST_MS {
            self.thief(id).runs = false;
            return;
        }
        if !ready || d > WAITS || dead {
            return;
        }
        if d > THROWS && self.marks_blow(id, hunter, now) {
            return;
        }
        self.thief_runs(id, at, now);
    }

    fn flees(&mut self, id: u32, now: f64) {
        let t = self.thief(id);
        (t.runs, t.near_at) = (true, now);
        t.glints = t.glints.min(now + GLINT_RUNNING_MS);
    }

    /// Runs or leaps to where its hero, at `at`, is far and the ground is open. In a corner that
    /// is past the hero.
    fn thief_runs(&mut self, id: u32, at: IVec2, now: f64) {
        let m = &self.monsters[&id];
        let (map_id, cell) = (m.map, m.cell);
        let t = m.thief.as_ref().unwrap();
        let leaps = now >= t.leaps_at && far(at, cell) <= NEAR;
        let (least, most) = if t.roped.is_some() { LEAP_ROPED } else { LEAP };
        let Some(Some(map)) = self.maps.get(&map_id) else {
            return;
        };
        let mut goals: Vec<IVec2> = Vec::new();
        let mut from: HashMap<IVec2, (IVec2, u32)> = HashMap::from([(cell, (cell, 0))]);
        if leaps {
            for y in -most..=most {
                for x in -most..=most {
                    let to = cell + IVec2::new(x, y);
                    let long = Vec2::new(x as f32, y as f32).length();
                    if long >= least as f32
                        && map.region_at(to) == map.region_at(cell)
                        && geo::can_leap(
                            cell.as_vec2(),
                            to.as_vec2(),
                            most as f32,
                            |c| map.walkable(c),
                            |c| map.altitude(c),
                        )
                    {
                        goals.push(to);
                    }
                }
            }
        } else {
            let mut queue = VecDeque::from([cell]);
            while let Some(c) = queue.pop_front() {
                let steps = from[&c].1;
                if steps == STRIDE {
                    goals.push(c);
                    continue;
                }
                for next in NEIGHBORS.map(|d| c + d) {
                    if !from.contains_key(&next) && map.can_step(c, next) {
                        from.insert(next, (c, steps + 1));
                        queue.push_back(next);
                    }
                }
            }
        }
        // Between its hero and a wall is no place to be.
        let open = |c: IVec2| {
            let ways = NEIGHBORS.iter();
            ways.filter(|&&d| (1..=6).all(|n| map.walkable(c + d * n)))
                .count() as f32
        };
        let worth = |c: IVec2| {
            let gap = (c - at).as_vec2().length().min(14.0);
            // It won't run by within reach.
            let mut step = c;
            let mut risk = 0.0f32;
            while !leaps && step != cell {
                risk = risk.max(3.5 - (step - at).as_vec2().length());
                step = from[&step].0;
            }
            gap + 0.8 * open(c) - 3.0 * risk.max(0.0)
        };
        let mut ranked: Vec<(f32, IVec2)> = goals.into_iter().map(|c| (worth(c), c)).collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Any of the good ones, or its way could be told beforehand.
        let good = ranked.iter().take_while(|r| r.0 > ranked[0].0 - 2.0);
        let good = good.count() as u32;
        if good == 0 {
            self.thief(id).leaps_at = now + 500.0;
            return;
        }
        let to = ranked[self.below(good) as usize].1;
        if leaps {
            let ms = leap_ms(cell.as_vec2(), to.as_vec2());
            let rest = self.between(LEAP_EVERY_MS);
            let t = self.thief(id);
            (t.leaps_at, t.strides) = (now + ms + rest, ms);
            self.monster(id).next_step = now + ms + LANDS_MS;
            self.move_monster(id, to, Gait::Leap(ms));
        } else {
            let ms = RUN_MS * f64::from(STRIDE);
            let t = self.thief(id);
            (t.strides, t.ran) = (ms, (t.ran + 1) % STRIDES);
            let rest = if t.ran == 0 { LOOKS_BACK_MS } else { 0.0 };
            let m = self.monster(id);
            // Ticks come late by up to one; its pace holds over many strides.
            m.next_step = m.next_step.max(now - 100.0) + ms + rest;
            self.move_monster(id, to, Gait::Run(ms));
        }
    }

    /// Hero `by` struck at thief `id`: it only runs from that.
    pub(super) fn hit_thief(&mut self, by: u32, id: u32) {
        let now = self.now();
        let m = &self.monsters[&id];
        if m.hp > 0 && m.thief.as_ref().unwrap().hunter == by {
            self.flees(id, now);
        }
    }

    /// The thief or horse that is there for hero `id`.
    fn quarry(&self, id: u32) -> Option<u32> {
        self.thieves.iter().copied().find(|t| {
            let m = &self.monsters[t];
            m.hp > 0 && m.thief.as_ref().unwrap().hunter == id
        })
    }

    pub(super) fn throw_rope(&mut self, id: u32, aim: Vec2) {
        let now = self.now();
        let p = &self.players[&id];
        let from = p.cell().as_vec2();
        let way = (aim - from).normalize_or_zero();
        if p.dead()
            || p.fight.status.held(now)
            || now + super::fight::SLACK_MS < p.fight.next_cast
            || way == Vec2::ZERO
            || self.quarry(id).is_none()
        {
            return;
        }
        self.player(id).fight.next_cast = now + ROPE_EVERY_MS;
        self.tell_watchers(
            id,
            Down::Rope {
                by: id,
                at: aim.to_array(),
            },
        );
        let rope = Pending::Rope {
            by: id,
            from,
            way,
            flown: 0.0,
        };
        self.schedule(now + ROPE_THROW_MS + ROPE_FRAME_MS, rope);
    }

    /// Hero `by`'s rope flies on for a frame that ends at `due`, and catches what it meets.
    pub(super) fn rope_flies(&mut self, by: u32, from: Vec2, way: Vec2, flown: f32, due: f64) {
        let Some(id) = self.quarry(by) else { return };
        let m = &self.monsters[&id];
        let t = m.thief.as_ref().unwrap();
        if t.roped.is_some() {
            return;
        }
        let gone = ((due - m.stepped) / t.strides).clamp(0.0, 1.0) as f32;
        let at = m.left.as_vec2().lerp(m.cell.as_vec2(), gone);
        let to = flown + (ROPE_FRAME_MS / ROPE_CELL_MS) as f32;
        let along = (at - from).dot(way).clamp(flown, to);
        if at.distance(from + way * along) <= ROPE_WIDTH {
            self.flees(id, due);
            let t = self.thief(id);
            t.roped = Some(due);
            t.leaps_at = t.leaps_at.max(due + 600.0);
            self.players[&by].tell(Down::Roped(Some(id)));
        } else if to < ROPE_REACH {
            let rope = Pending::Rope {
                by,
                from,
                way,
                flown: to,
            };
            self.schedule(due + ROPE_FRAME_MS, rope);
        }
    }

    /// The rope that holds thief `id`, its hero `d` cells off, takes its strength, or snaps.
    /// Whether it is caught.
    fn pulled(&mut self, id: u32, hunter: u32, d: i32, dead: bool, now: f64) -> bool {
        let Some(since) = self.thief(id).roped else {
            return false;
        };
        if d > ROPE_HOLDS || dead {
            self.thief(id).roped = None;
            self.players[&hunter].tell(Down::Roped(None));
            return false;
        }
        let pulls = ((now - since) / PULL_MS) as u32;
        if pulls == 0 {
            return false;
        }
        self.thief(id).roped = Some(since + f64::from(pulls) * PULL_MS);
        let m = self.monster(id);
        m.hp = m.hp.saturating_sub(pulls);
        let (hp, horse) = (m.hp, m.kind.steed);
        if hp > 0 {
            self.tell_monster_watchers(id, Down::MonsterHealed { id, hp });
            return false;
        }
        self.unmark(id);
        self.players[&hunter].tell(Down::Roped(None));
        if horse {
            self.remove_monster(id);
            self.thieves.retain(|&t| t != id);
            self.brought_back(hunter, now);
            return true;
        }
        self.monster(id).died = now;
        self.tell_monster_watchers(
            id,
            Down::MonsterHurt {
                id,
                by: hunter,
                damage: 1,
                dealt: 1,
                hp,
                from: None,
                harm: net::Harm::Blow,
                fatal: false,
            },
        );
        self.caught(hunter, now);
        true
    }

    /// Hero `id` caught a horse of the trainer's.
    fn brought_back(&mut self, id: u32, now: f64) {
        let p = self.player(id);
        p.thief_comes = now + COMES_MS;
        p.hero.horses += 1;
        p.dirty = true;
        let left = HORSES + 1 - p.hero.horses;
        p.tell(Down::Notice(match left {
            0 => net::Line::new("horses_all"),
            _ => net::Line::new("horses_left").with(net::Arg::Number(left.into())),
        }));
    }

    pub(super) fn horse_trainer(&mut self, id: u32, npc_id: u32, option: u8) {
        let p = &self.players[&id];
        let data = data::get();
        let crop = data.items["riding_crop"];
        let has = (p.hero.bag.iter())
            .chain(&p.hero.worn)
            .chain(&p.hero.alt)
            .flatten()
            .any(|&[item, ..]| rules::gear::Gear::of(item) == Some(rules::gear::Gear::Crop));
        let told = |line: &str| npc::told(net::Line::new(line));
        if p.hero.level < HORSES_FROM_LEVEL || has {
            return self.npc_says(id, npc_id, told("horses_ride"));
        }
        if p.hero.horses > HORSES {
            record::cause("horse_trainer", None);
            let given = self.edit_items(id, |hero| {
                let bag = rules::gear::Inventory::from_stacks(&hero.bag, &[], &[], false);
                let Some(slot) = bag.free_spot(crop) else {
                    return false;
                };
                let stack = rules::gear::Stack {
                    bound: true,
                    ..rules::gear::Stack::new(crop, 1)
                };
                hero.bag[slot] = Some(stack.into());
                hero.horses = 0;
                true
            });
            if !given {
                return self.players[&id].refuse(super::BAG_FULL);
            }
            return self.npc_says(id, npc_id, told("horses_done"));
        }
        if option == 1 {
            let p = self.player(id);
            if p.hero.horses == 0 {
                (p.hero.horses, p.dirty) = (1, true);
            }
            if let Some(s) = (data.spawns.iter()).find(|s| data.monsters[&s.monster].steed) {
                self.players[&id].tell(Down::Lead(net::Way::Ground {
                    map: s.map,
                    monster: s.monster.clone(),
                }));
            }
            return Self::close_npc(&self.npcs, self.players.get_mut(&id).unwrap());
        }
        let (story, go) = match p.hero.horses {
            0 => ("horses_story", "horses_yes"),
            _ => ("horses_wait", "saddle_lead"),
        };
        let dialog = npc::DialogBuilder::new().text(story).option(1, go);
        self.npc_says(id, npc_id, dialog.close("not_yet").build());
    }

    /// Hero `id` caught its thief and has its saddle; it falls beside a hero whose bag has filled.
    fn caught(&mut self, id: u32, now: f64) {
        let p = self.player(id);
        p.thief_comes = now + LIES_MS + COMES_MS;
        let saddle = data::get().items["saddle"];
        let slot = p.inv().free_spot(saddle);
        let account = p.account;
        let mut left = self.saddles[&account];
        let Some(rest) = left.left.checked_sub(1) else {
            return;
        };
        left.left = rest;
        // Counted first: a saddle lost to a crash is better than one too many.
        if let Err(e) = self.db.save_saddles(account, left) {
            self.players[&id]
                .logs(log::error("save_failed", format!("{e:#}")))
                .with("what", "saddles")
                .send();
            return;
        }
        self.saddles.insert(account, left);
        self.count_thieves(account);
        record::cause("thief", None);
        let stack = rules::gear::Stack {
            bound: true,
            ..rules::gear::Stack::new(saddle, 1)
        };
        if let Some(slot) = slot {
            self.edit_items(id, |hero| {
                hero.bag[slot] = Some(stack.into());
                true
            });
        } else {
            let hero = &self.players[&id].hero;
            let (map, name) = (hero.map, hero.name.clone());
            let cell = IVec2::from_array(hero.cell);
            let cell = self.ground_cell(map, cell).unwrap_or(cell);
            self.put_ground(map, cell, stack.into(), Some(name), None, now);
        }
        self.players[&id].tell(Down::Notice(self.thieves_left(id)));
    }

    pub(super) fn mount_officer(&mut self, id: u32, npc_id: u32, option: u8) {
        let p = &self.players[&id];
        let data = data::get();
        let saddle = data.items["saddle"];
        let has = (p.hero.bag.iter())
            .flatten()
            .any(|&[item, ..]| item == saddle);
        if option == 1 && has {
            return self.change_saddle(id, npc_id);
        }
        let hunting = self.saddles[&p.account].left > 0;
        let mut dialog = npc::DialogBuilder::new();
        if hunting || has {
            dialog = dialog.text("saddle_story");
        } else {
            dialog = dialog.text(self.thieves_left(id));
        }
        if has {
            dialog = dialog.option(1, "saddle_give");
        }
        if hunting
            && let Some(s) = data
                .spawns
                .iter()
                .find(|s| data.monsters[&s.monster].thief && !data.monsters[&s.monster].steed)
        {
            if option == 2 {
                p.tell(Down::Lead(net::Way::Ground {
                    map: s.map,
                    monster: s.monster.clone(),
                }));
                return Self::close_npc(&self.npcs, self.players.get_mut(&id).unwrap());
            }
            dialog = dialog.option(2, "saddle_lead");
        }
        self.npc_says(id, npc_id, dialog.close("understood").build());
    }

    /// Takes a saddle of hero `id` and gives a steed for it.
    fn change_saddle(&mut self, id: u32, npc_id: u32) {
        if self.players[&id].trade.is_some() {
            return self.npc_says(id, npc_id, npc::told("trade_first"));
        }
        let steed = rules::steed::for_saddle(self.below(1000) as usize);
        let saddle = data::get().items["saddle"];
        record::cause("saddle", None);
        let changed = self.edit_items(id, |hero| {
            let slot = (hero.bag.iter()).position(|s| s.is_some_and(|[id, ..]| id == saddle));
            let Some(slot) = slot else { return false };
            hero.bag[slot] = Some(steed.into());
            true
        });
        if changed {
            let line = net::Line::new("saddle_done").with(net::Arg::Item(steed.id));
            self.npc_says(id, npc_id, npc::told(line));
        }
    }
}
