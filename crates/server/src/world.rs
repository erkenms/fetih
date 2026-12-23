//! Who is where: heroes, what each of them sees, and the monsters they hunt.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use glam::IVec2;
use net::{Down, Look, MapId, TeamAction, TeamRule, TeamRules, Up};
use rules::geo::{Ground, paces as far};
use rules::hero::{GHOST_CELL_MS, GHOST_MS};
use tq::Vfs;
use tq::map::DMap;

use crate::db::Db;

pub(crate) mod arena;
mod booth;
mod broadcast;
mod edit;
mod fight;
mod gift;
mod guard;
mod sense;
use crate::npc::{self, Npc, Reply};

/// How far a hero sees, in cells either way: roles farther off leave its screen, and an NPC,
/// booth or trade window it has open closes. The client shows 900 world pixels top to bottom
/// at zoom 1 and 1440 across on a 16:10 screen, a cell being 64 × 32, so up to 25 cells off;
/// the rest is room for big, sharp screens, to zoom out and to walk without roles popping in
/// at the edge.
pub(crate) const VIEW: i32 = 48;
/// How far a guard or monster keeps after a hero it already sees: the view's old 36 cells,
/// kept apart so a wider view doesn't change how they fight.
pub(super) const KEEP_SIGHT: i32 = 36;
/// The farthest a hero gets in one move: a jump's 16 cells, Fatal Strike's 18-cell blink, a
/// dash; anything more is put back.
const STRIDE: i32 = 20;
/// The quickest a hero runs a cell, and the least a jump takes, in ms; what it saved up by
/// standing may be spent at once, as a client's steps come in bursts.
const RUN_CELL_MS: f64 = 100.0;
const JUMP_MS: f64 = 400.0;
/// `Movement::jump_ms`, and how late word of a jump's end may come.
const JUMP_FRAME_MS: f32 = 33.0;
const AIR_SLACK_MS: f64 = 250.0;
const MOVE_SAVINGS_MS: f64 = 2000.0;
/// How far from a portal a hero may be when it goes through, and land from where it leads.
const LANDING: i32 = 3;
/// How far from where it's put a hero coming into the world looks for a cell no one stands on.
const ARRIVAL: i32 = 3;
const TICK: Duration = Duration::from_millis(100);
const SAVE_MS: f64 = 30_000.0;
/// A step within 5 cells of home every 2.5 to 7 s.
const WANDER: i32 = 5;
const WANDER_MS: (u32, u32) = (2500, 7000);
const NEIGHBORS: [IVec2; 8] = [
    IVec2::new(-1, -1),
    IVec2::NEG_Y,
    IVec2::new(1, -1),
    IVec2::X,
    IVec2::new(1, 1),
    IVec2::Y,
    IVec2::new(-1, 1),
    IVec2::NEG_X,
];
/// fetih-legacy's monster brain: a monster swings at most every 1.5 s, steps every 500 ms
/// (`moveSpeed`), and gives up 20 cells from home or when its hero is out of sight. How it
/// notices one and how long it looks first is `sense`'s.
const SWING_MS: f64 = 1500.0;
const STEP_MS: f64 = 500.0;
/// Just arrived, it takes a moment before it swings.
const LANDING_MS: f64 = 200.0;
const LEASH: i32 = 20;
/// How far around it a messenger calls, one monster with each bolt.
const CALL: i32 = 12;
/// How many aides must fall on a map before their king comes, how long after the last, and how
/// long it stays with no one to fight.
const AIDES: u32 = 6;
const KING_COMES_MS: f64 = 2500.0;
const KING_STAYS_MS: f64 = 300_000.0;
/// The risen can't be hurt for 5 s (fetih-legacy's `Death.Protection`).
const PROTECTION_MS: u64 = 5000;
const SHACKLE_SECS: u32 = 90;
/// How near another hero must be to ask it to trade; the trade stays open while it's in view.
const TRADE_REACH: i32 = 18;
const TEAM_SIZE: usize = 5;
const TEAM_REQUEST_MS: f64 = 30_000.0;
const MARRY_LEVEL: u32 = 20;
const METEOR_ID: u32 = 1088001;
const DIVORCE_METEORS: u32 = 3;
const MARRY_REQUEST_MS: f64 = 30_000.0;
const OPT_MARRY_ASK: u8 = 1;
const OPT_DIVORCE_ASK: u8 = 2;
const OPT_DIVORCE_YES: u8 = 3;
const OPT_CANDIDATE_BASE: u8 = 10;
const MAX_MARRY_CANDIDATES: usize = 10;
/// The ground-item lifetime and killer's pickup window in fetih-legacy.
const GROUND_MS: f64 = 60_000.0;
const LOOT_OWNER_MS: f64 = 20_000.0;
/// `data/text.toml` lines the server says.
const CANT_REVIVE: &str = "cant_revive";
const NO_TEAM_IN_JAIL: &str = "no_team_in_jail";
const TRADE_CANCELLED: &str = "trade_cancelled";
/// How often a team hears how its members are.
const TEAM_STATES_MS: f64 = 400.0;
const TRADE_FULL: &str = "trade_full";
const TRADE_BUSY: &str = "trade_busy";
const TEAM_FULL: &str = "team_full";
const BAG_FULL: &str = "bag_full";
const NO_SILVER: &str = "no_silver";

pub enum Event {
    Joined {
        conn: u32,
        name: String,
        out: Sender<Down>,
        stream: TcpStream,
    },
    Up {
        conn: u32,
        msg: Up,
    },
    Left {
        conn: u32,
    },
}

#[derive(Clone)]
struct Spawn {
    map: MapId,
    at: IVec2,
    spread: i32,
    amount: u32,
    respawn_ms: f64,
    kind: String,
    /// The way a guard stands here, 0-7.
    dir: u8,
    /// Its place among its map's in `data/spawns.toml`.
    toml: Option<usize>,
    /// A game master's one monster, or a king, gone once dead.
    once: bool,
}

struct Map {
    width: i32,
    height: i32,
    blocked: Vec<bool>,
    /// Per cell, for dashes: its height and water, and its `geo::regions` region.
    altitude: Vec<i16>,
    water: Vec<bool>,
    region: Vec<u32>,
}

impl Map {
    fn new(dmap: &DMap, changes: &mut BTreeMap<net::Cell, bool>) -> Self {
        let (width, height) = (dmap.width as i32, dmap.height as i32);
        let mut map = Map {
            width,
            height,
            blocked: dmap.cells.iter().map(|c| c.access != 0).collect(),
            altitude: dmap.cells.iter().map(|c| c.altitude).collect(),
            water: dmap.cells.iter().map(|c| c.surface == 1).collect(),
            region: Vec::new(),
        };
        changes.retain(|&cell, blocked| {
            let Some(i) = map.at(IVec2::from_array(cell)) else {
                return false;
            };
            std::mem::replace(&mut map.blocked[i], *blocked) != *blocked
        });
        map.rebuild_regions();
        map
    }

    fn rebuild_regions(&mut self) {
        self.region = rules::geo::regions(self.width, self.height, |c| {
            let i = (c.y * self.width + c.x) as usize;
            (!self.blocked[i]).then_some(i32::from(self.altitude[i]))
        });
    }

    fn at(&self, c: IVec2) -> Option<usize> {
        ((0..self.width).contains(&c.x) && (0..self.height).contains(&c.y))
            .then(|| (c.y * self.width + c.x) as usize)
    }

    fn walkable(&self, c: IVec2) -> bool {
        self.at(c).is_some_and(|i| !self.blocked[i])
    }

    fn altitude(&self, c: IVec2) -> i32 {
        self.at(c)
            .and_then(|i| self.altitude.get(i))
            .map_or(0, |&h| i32::from(h))
    }

    fn can_step(&self, from: IVec2, to: IVec2) -> bool {
        rules::geo::can_step(from, to, |c| self.walkable(c), |c| self.altitude(c))
    }

    fn can_jump(&self, from: IVec2, to: IVec2) -> bool {
        rules::geo::can_jump(from, to, |c| self.walkable(c), |c| self.altitude(c))
    }

    /// Whether a walk/run/charge from `from` to `to` (within `STRIDE`) crosses only walkable cells
    /// climbing or dropping at most `rules::geo::STEP` per cell.
    fn can_walk(&self, from: IVec2, to: IVec2) -> bool {
        let d = far(from, to);
        if d == 0 {
            return self.walkable(to);
        }
        if d == 1 {
            return self.can_step(from, to);
        }
        if d > STRIDE || !self.walkable(to) {
            return false;
        }
        let mut prev = from;
        if rules::geo::line(from, to).into_iter().all(|c| {
            let ok = self.can_step(prev, c);
            prev = c;
            ok
        }) {
            return true;
        }
        let same_region = self
            .at(from)
            .and_then(|a| self.region.get(a).copied())
            .zip(self.at(to).and_then(|b| self.region.get(b).copied()))
            .is_some_and(|(a, b)| a != 0 && a == b);
        if !same_region {
            return false;
        }
        let limit = d + 1;
        let mut seen = HashSet::from([from]);
        let mut queue = VecDeque::from([(from, 0)]);
        while let Some((cell, dist)) = queue.pop_front() {
            if dist >= limit {
                continue;
            }
            for offset in NEIGHBORS {
                let next = cell + offset;
                if !self.can_step(cell, next) || !seen.insert(next) {
                    continue;
                }
                if next == to {
                    return true;
                }
                queue.push_back((next, dist + 1));
            }
        }
        false
    }

    fn ground(&self, c: IVec2) -> Ground {
        if !(0..self.width).contains(&c.x) || !(0..self.height).contains(&c.y) {
            return Ground::Obstacle;
        }
        let i = (c.y * self.width + c.x) as usize;
        if !self.blocked[i] {
            Ground::Open {
                height: self.altitude.get(i).copied().map_or(0, i32::from),
            }
        } else if self.water.get(i) == Some(&true) {
            Ground::Water
        } else {
            Ground::Obstacle
        }
    }

    /// The cell a monster at `from` steps to on its way to within `reach` of `to`, keeping
    /// within its leash of `home` and off the cells others hold (`taken`). Where every cell in
    /// reach is held, it steps as near as it can and waits there, as a crowd forms a ring.
    fn monster_step(
        &self,
        from: IVec2,
        to: IVec2,
        reach: i32,
        home: IVec2,
        taken: &HashSet<IVec2>,
    ) -> Option<IVec2> {
        if far(from, to) <= reach || far(home, to) > LEASH + reach {
            return None;
        }
        let open = |from: IVec2, next: IVec2| {
            self.can_step(from, next) && !taken.contains(&next) && !squeezes(from, next, taken)
        };
        // A displaced monster outside its leash walks straight back toward home so it cannot lock.
        if far(home, from) > LEASH {
            return NEIGHBORS
                .into_iter()
                .map(|d| from + d)
                .filter(|&next| far(home, next) < far(home, from) && open(from, next))
                .min_by_key(|&next| (next - home).length_squared());
        }
        let can_step = |from, next| far(home, next) <= LEASH && open(from, next);
        // A clear direct route takes the minimum number of steps without a search.
        let first = from + (to - from).signum();
        let (mut prev, mut cell) = (from, first);
        while can_step(prev, cell) {
            if far(cell, to) <= reach {
                return Some(first);
            }
            prev = cell;
            cell += (to - cell).signum();
        }

        match self.leash_search(from, to, reach, home, can_step) {
            Ok(first) => Some(first),
            // Others are in the way: up as near as it gets, if a way past them is there at all.
            Err(Some((best, first)))
                if far(best, to) < far(from, to)
                    && self
                        .leash_search(from, to, reach, home, |a, b| {
                            far(home, b) <= LEASH && self.can_step(a, b)
                        })
                        .is_ok() =>
            {
                Some(first)
            }
            Err(_) => None,
        }
    }

    /// A breadth-first search within the leash: the first step toward a cell within `reach` of
    /// `to`, else the cell nearest `to` it found, and the first step toward that.
    fn leash_search(
        &self,
        from: IVec2,
        to: IVec2,
        reach: i32,
        home: IVec2,
        can_step: impl Fn(IVec2, IVec2) -> bool,
    ) -> Result<IVec2, Option<(IVec2, IVec2)>> {
        const SIDE: usize = (LEASH as usize) * 2 + 1;
        let idx =
            |c: IVec2| (c.y - home.y + LEASH) as usize * SIDE + (c.x - home.x + LEASH) as usize;
        let mut seen = [false; SIDE * SIDE];
        if far(home, from) <= LEASH {
            seen[idx(from)] = true;
        }
        let gap = |c: IVec2| ((c - to).length_squared(), far(c, to));
        let mut best: Option<(IVec2, IVec2)> = None;
        let mut queue = VecDeque::from([(from, from)]);
        while let Some((cell, first)) = queue.pop_front() {
            for offset in NEIGHBORS {
                let next = cell + offset;
                if !can_step(cell, next) {
                    continue;
                }
                let slot = &mut seen[idx(next)];
                if *slot {
                    continue;
                }
                *slot = true;
                let first = if cell == from { next } else { first };
                if far(next, to) <= reach {
                    return Ok(first);
                }
                if best.is_none_or(|(b, _)| gap(next) < gap(b)) {
                    best = Some((next, first));
                }
                queue.push_back((next, first));
            }
        }
        Err(best)
    }
}

/// Whether a diagonal step from `from` to `to` squeezes between two held cells.
fn squeezes(from: IVec2, to: IVec2, taken: &HashSet<IVec2>) -> bool {
    let d = to - from;
    d.x != 0
        && d.y != 0
        && taken.contains(&(from + IVec2::new(d.x, 0)))
        && taken.contains(&(from + IVec2::new(0, d.y)))
}

#[derive(Default)]
struct Blocks(HashMap<(MapId, IVec2), HashSet<u32>>);

impl Blocks {
    fn key(map: MapId, cell: IVec2) -> (MapId, IVec2) {
        (map, cell.div_euclid(IVec2::splat(VIEW)))
    }

    fn insert(&mut self, id: u32, map: MapId, cell: IVec2) {
        self.0.entry(Self::key(map, cell)).or_default().insert(id);
    }

    fn remove(&mut self, id: u32, map: MapId, cell: IVec2) {
        let key = Self::key(map, cell);
        if let std::collections::hash_map::Entry::Occupied(mut block) = self.0.entry(key) {
            block.get_mut().remove(&id);
            if block.get().is_empty() {
                block.remove();
            }
        }
    }

    fn move_role(&mut self, id: u32, from: (MapId, IVec2), to: (MapId, IVec2)) {
        if Self::key(from.0, from.1) != Self::key(to.0, to.1) {
            self.remove(id, from.0, from.1);
            self.insert(id, to.0, to.1);
        }
    }

    fn near(&self, map: MapId, cell: IVec2, reach: i32) -> impl Iterator<Item = u32> + '_ {
        let (_, min) = Self::key(map, cell - IVec2::splat(reach));
        let (_, max) = Self::key(map, cell + IVec2::splat(reach));
        (min.y..=max.y)
            .flat_map(move |y| (min.x..=max.x).map(move |x| (map, IVec2::new(x, y))))
            .filter_map(|key| self.0.get(&key))
            .flatten()
            .copied()
    }
}

struct Monster {
    map: MapId,
    spawn: usize,
    life: u32,
    hp: u32,
    home: IVec2,
    cell: IVec2,
    /// The cell it last stepped from, and when: its client draws it walking between them.
    left: IVec2,
    stepped: f64,
    next_wander: f64,
    died: f64,
    /// The hero it's after, the one it's watching, when it turns to it and makes up its mind,
    /// and the last it fought and until when it remembers.
    target: Option<u32>,
    noticed: Option<u32>,
    turns_at: f64,
    decides: f64,
    fought: Option<(u32, f64)>,
    next_swing: f64,
    next_step: f64,
    returning: bool,
    /// When it leaves, if no one fights it till then.
    leaves: f64,
    marks: fight::Marks,
    duty: guard::Duty,
}

impl Monster {
    /// Moves to `cell`, facing the way it went unless born there.
    fn go(&mut self, cell: IVec2, gait: Gait, now: f64) {
        if matches!(gait, Gait::Born) {
            self.left = cell;
        } else {
            self.left = self.cell;
            if cell != self.cell {
                self.duty.facing = rules::geo::facing(self.cell, cell);
            }
        }
        (self.cell, self.stepped) = (cell, now);
    }

    /// Where one who first sees it at `now` sees it walk from: still on its last step, or
    /// standing.
    fn seen_from(&self, now: f64) -> IVec2 {
        if now - self.stepped < STEP_MS {
            self.left
        } else {
            self.cell
        }
    }
}

/// How a monster gets to a cell.
#[derive(Clone, Copy)]
enum Gait {
    Walk,
    /// Running or leaping, there in so many ms.
    Run(f64),
    Leap(f64),
    /// Born there.
    Born,
}

struct Trade {
    with: u32,
    /// Bag slots and what was in them when offered.
    offered: Vec<(usize, net::Stack)>,
    /// Where each lies in the trade's grid.
    cells: Vec<usize>,
    agreed: bool,
    silver: u32,
    revision: u64,
}

struct GroundItem {
    stack: net::Stack,
    map: MapId,
    cell: IVec2,
    expires: f64,
    owner: Option<u32>,
}

impl GroundItem {
    fn appearance(&self, id: u32) -> Down {
        Down::GroundItem {
            id,
            type_id: self.stack[0],
            cell: self.cell.to_array(),
        }
    }
}

struct Player {
    history: edit::History,
    hero: net::Hero,
    look: Look,
    gesture: u32,
    out: Sender<Down>,
    stream: TcpStream,
    heroes: HashSet<u32>,
    monsters: HashSet<u32>,
    npcs: HashSet<u32>,
    ground: HashSet<u32>,
    steeds: HashSet<u32>,
    talking_npc: Option<u32>,
    /// The map this hero came to the market from, so MarketController can send it back.
    market_from: Option<MapId>,
    displaced_until: f64,
    /// When it last moved, and how far ahead of time it may move again (ms).
    moved_at: f64,
    move_savings: f64,
    /// The walk it is on, to charge a step only for the ground it covers.
    walk: rules::geo::Walk,
    /// Its last jump: from where, to where, and until when it's in the air.
    jump: Option<(IVec2, IVec2, f64)>,
    speed_preview: bool,
    editing: bool,
    dirty: bool,
    fight: fight::Fighter,
    trade: Option<Trade>,
    booth: Option<booth::Booth>,
    /// Owner conn ID of the booth this hero is currently viewing.
    viewing_booth: Option<u32>,
    /// The hero it asked to trade.
    asked: Option<u32>,
    /// The arena match it's fighting.
    bout: Option<arena::Bout>,
    team: Option<u32>,
    team_rules: TeamRules,
    /// What a leader's team was last told of its members.
    team_states: Vec<net::TeamState>,
    /// One outgoing invitation or application, and when it expires.
    team_request: Option<(u32, f64)>,
    /// One outgoing marriage proposal: target hero, officiating NPC, and expiry time.
    marry_request: Option<(u32, u32, f64)>,
    /// Candidates shown on the open marriage NPC dialog, matched by option index.
    marry_candidates: Vec<u32>,
    /// Its name is blue until then.
    crime_until: f64,
    /// When it next loses PK points.
    pk_decay_at: f64,
}

impl Player {
    fn cell(&self) -> IVec2 {
        IVec2::from_array(self.hero.cell)
    }

    fn tell(&self, msg: Down) {
        // A hero whose connection broke is removed once its reader notices.
        let _ = self.out.send(msg);
    }

    fn notice(&self, key: &str) {
        self.tell(Down::Notice(key.into()));
    }

    fn hurtable(&self, now: f64) -> bool {
        !self.dead() && !self.editing && now >= self.hero.protected_until as f64
    }

    /// Whether others walk round it: alive, on the ground, and not at the editor.
    fn body(&self, now: f64) -> bool {
        !self.dead() && !self.editing && !self.fight.status.flying(now)
    }

    fn dead(&self) -> bool {
        self.hero.died_at != 0
    }

    fn jailed(&self) -> bool {
        self.hero.map == jail().map
    }

    fn infamy(&self, now: f64) -> net::Infamy {
        net::Infamy {
            points: self.hero.pk_points,
            crime: now < self.crime_until,
        }
    }

    /// Whether it fought or jumped so lately that monsters hear it all round: its next blow or
    /// spell comes a swing after its last.
    fn noisy(&self, now: f64) -> bool {
        let ready = self.fight.next_swing.max(self.fight.next_cast);
        self.jump
            .is_some_and(|(_, _, lands)| now - lands < sense::NOISE_MS)
            || now - ready < sense::NOISE_MS / 2.0
    }

    fn shackled(&self, now: f64) -> bool {
        now < self.hero.shackled_until as f64
    }

    fn inventory(&self) {
        self.tell(Down::Inventory {
            bag: self.hero.bag.clone(),
            worn: self.hero.worn.clone(),
            alt: self.hero.alt.clone(),
            worn_pos: self.hero.worn_pos.clone(),
            alt_pos: self.hero.alt_pos.clone(),
            alt_on: self.hero.alt_on,
            silver: self.hero.silver,
        });
    }

    fn apply_inv(&mut self, inv: &rules::gear::Inventory) {
        self.set_inv(inv);
        self.inventory();
    }

    fn is_offered(&self, slot: usize) -> bool {
        self.trade
            .as_ref()
            .is_some_and(|t| t.offered.iter().any(|&(i, _)| i == slot))
            || self.booth_locks_bag(slot)
    }

    fn spot_offered(&self, spot: net::Spot) -> bool {
        matches!(spot, net::Spot::Bag(slot) if self.is_offered(slot))
    }

    fn reset_skills(&mut self, skills: Vec<(u32, usize)>) {
        self.hero.skills = skills;
        self.fight.status.reset();
        self.tell(Down::Skills(self.hero.skills.clone()));
    }
}

/// A steed sitting where its rider got off.
#[derive(Clone)]
struct ParkedSteed {
    owner: u32,
    name: String,
    map: MapId,
    cell: IVec2,
    mount: u32,
    facing: f32,
    expires_at: f64,
}

impl ParkedSteed {
    fn appearance(&self) -> Down {
        Down::SteedAppear {
            owner: self.owner,
            name: self.name.clone(),
            mount: self.mount,
            cell: self.cell.to_array(),
            facing: self.facing,
        }
    }
}

pub struct World {
    vfs: Vfs,
    db: Db,
    donors: Vec<net::Donor>,
    broadcasts: broadcast::Broadcasts,
    gifts: gift::Board,
    arena: arena::Arena,
    kinds: &'static HashMap<String, data::Monster>,
    spawns: Vec<Spawn>,
    exits: HashMap<MapId, Vec<data::Exit>>,
    cells: HashMap<MapId, BTreeMap<net::Cell, bool>>,
    map_revives: HashMap<MapId, Option<data::Place>>,
    maps: HashMap<MapId, Option<Map>>,
    players: HashMap<u32, Player>,
    /// Lucky Time left to heroes that went, ms, by name.
    luck: HashMap<String, f64>,
    player_blocks: Blocks,
    monsters: HashMap<u32, Monster>,
    monster_blocks: Blocks,
    npcs: HashMap<u32, Npc>,
    npc_blocks: Blocks,
    /// Occupied booth carpet NPC ID -> (owner connection ID, hawk message).
    booth_by_npc: HashMap<u32, (u32, String)>,
    ground: HashMap<u32, GroundItem>,
    ground_blocks: Blocks,
    steeds: HashMap<u32, ParkedSteed>,
    steed_blocks: Blocks,
    next_ground: u32,
    trade_revision: u64,
    next_monster: u32,
    rng: u32,
    /// Blows and spells on their way, and when they land.
    pending: Vec<(f64, fight::Pending)>,
    /// When teams next hear how their members are.
    teams_due: f64,
    /// Aides fallen on a map since their king last came.
    fallen: HashMap<(MapId, &'static str), u32>,
    start: Instant,
    epoch_ms: f64,
    /// Where a game master's world edits are written.
    data_dir: Option<std::path::PathBuf>,
}

/// Where the jailed rise: the jail's own revive point.
fn jail() -> data::Place {
    MapId::by_key("jail")
        .and_then(|map| map.get().revive)
        .expect("maps.toml: the jail needs a revive point")
}

fn monster_appear(spawns: &[Spawn], m: &Monster, id: u32, now: f64) -> Down {
    Down::MonsterAppear {
        id,
        kind: spawns[m.spawn].kind.clone(),
        from: m.seen_from(now).to_array(),
        cell: m.cell.to_array(),
        hp: m.hp,
        facing: m.duty.facing,
    }
}

impl World {
    pub fn new(vfs: Vfs, db: Db) -> Result<Self> {
        let kinds = &data::get().monsters;
        let spawns = data::get()
            .spawns
            .iter()
            .enumerate()
            .map(|(i, s)| Spawn {
                map: s.map,
                at: IVec2::from_array(s.at),
                spread: s.spread,
                amount: s.amount,
                respawn_ms: f64::from(s.respawn_secs) * 1000.0,
                kind: s.monster.clone(),
                dir: s.dir,
                toml: Some(
                    data::get().spawns[..i]
                        .iter()
                        .filter(|o| o.map == s.map)
                        .count(),
                ),
                once: false,
            })
            .collect::<Vec<_>>();
        let exits = data::get()
            .maps()
            .map(|(id, m)| (id, m.exits.clone()))
            .collect();
        let map_revives = data::get().maps().map(|(id, m)| (id, m.revive)).collect();
        let epoch_ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64() * 1000.0;
        let mut world = Self {
            vfs,
            donors: db.donors()?,
            broadcasts: broadcast::Broadcasts::load(db.broadcasts()?),
            gifts: gift::Board::load(&db, crate::npc::day(epoch_ms))?,
            arena: arena::Arena::load(db.arena()?, epoch_ms),
            db,
            kinds,
            spawns,
            exits,
            cells: data::get()
                .maps()
                .map(|(id, m)| (id, m.cells.clone()))
                .collect(),
            map_revives,
            maps: HashMap::new(),
            players: HashMap::new(),
            luck: HashMap::new(),
            player_blocks: Blocks::default(),
            monsters: HashMap::new(),
            monster_blocks: Blocks::default(),
            npcs: HashMap::new(),
            npc_blocks: Blocks::default(),
            booth_by_npc: HashMap::new(),
            ground: HashMap::new(),
            ground_blocks: Blocks::default(),
            steeds: HashMap::new(),
            steed_blocks: Blocks::default(),
            next_ground: 1,
            trade_revision: 0,
            next_monster: 1,
            rng: 0x2537,
            pending: Vec::new(),
            teams_due: 0.0,
            fallen: HashMap::new(),
            start: Instant::now(),
            epoch_ms,
            data_dir: None,
        };
        for npc in npc::from_data() {
            world.add_npc(npc);
        }
        Ok(world)
    }

    fn now(&self) -> f64 {
        self.epoch_ms + self.start.elapsed().as_secs_f64() * 1000.0
    }

    fn below(&mut self, n: u32) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng % n.max(1)
    }

    pub fn run(mut self, events: Receiver<Event>) -> Result<()> {
        let mut next_tick = Instant::now();
        let mut next_status = Instant::now();
        let mut next_save = self.now() + SAVE_MS;
        loop {
            match events.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
                Ok(Event::Joined {
                    conn,
                    name,
                    out,
                    stream,
                }) => self.joined(conn, &name, out, stream),
                Ok(Event::Up { conn, msg }) => self.handle(conn, msg),
                Ok(Event::Left { conn }) => self.left(conn),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            if Instant::now() >= next_tick {
                next_tick = (next_tick + TICK).max(Instant::now());
                let now = self.now();
                // The wall clock: `now` stands still while the computer sleeps.
                if let Ok(time) = SystemTime::now().duration_since(UNIX_EPOCH) {
                    self.turn_archer_master(npc::assassin_hours(time.as_secs_f64() * 1000.0));
                }
                self.tick(now);
                if Instant::now() >= next_status {
                    next_status = Instant::now() + Duration::from_secs(5);
                    if let Err(e) = self.db.publish_status(self.players.len()) {
                        eprintln!("publishing game status: {e}");
                    }
                }
                if now >= next_save {
                    next_save = now + SAVE_MS;
                    self.save_all();
                }
                if crate::STOP.load(Ordering::Relaxed) {
                    self.save_all();
                    return Ok(());
                }
            }
        }
    }

    /// Map `id`, loaded and peopled with its monsters the first time it's asked for.
    fn map(&mut self, id: MapId) -> Option<&Map> {
        if !self.maps.contains_key(&id) {
            let map = match DMap::find(&self.vfs, &id.get().art) {
                Ok((_, mut dmap)) => {
                    dmap.stamp_scenes(&self.vfs);
                    Some(Map::new(&dmap, self.cells.get_mut(&id).unwrap()))
                }
                Err(e) => {
                    eprintln!("map {id}: {e:#}");
                    None
                }
            };
            let loaded = map.is_some();
            self.maps.insert(id, map);
            if loaded {
                self.populate(id);
            }
        }
        self.maps[&id].as_ref()
    }

    fn walkable(&mut self, map: MapId, cell: IVec2) -> bool {
        self.map(map).is_some_and(|m| m.walkable(cell))
    }

    fn can_step(&mut self, map: MapId, from: IVec2, to: IVec2) -> bool {
        self.map(map).is_some_and(|m| m.can_step(from, to))
    }

    fn can_move(&mut self, map: MapId, from: IVec2, to: IVec2, step: net::Step) -> bool {
        self.map(map).is_some_and(|m| match step {
            net::Step::Jump => m.can_jump(from, to),
            net::Step::Walk | net::Step::Run | net::Step::Charge => m.can_walk(from, to),
        })
    }

    fn populate(&mut self, map: MapId) {
        let now = self.now();
        for spawn in 0..self.spawns.len() {
            if self.spawns[spawn].map != map {
                continue;
            }
            for _ in 0..self.spawns[spawn].amount {
                self.add_monster(spawn, now);
            }
        }
    }

    fn add_monster(&mut self, spawn: usize, now: f64) -> Option<u32> {
        let home = self.spawn_cell(spawn)?;
        let (map, dir, life) = (
            self.spawns[spawn].map,
            self.spawns[spawn].dir,
            self.kinds[&self.spawns[spawn].kind].life,
        );
        let id = self.next_monster;
        self.next_monster += 1;
        let next_wander = now + self.below(WANDER_MS.1) as f64;
        self.monster_blocks.insert(id, map, home);
        self.monsters.insert(
            id,
            Monster {
                map,
                spawn,
                life,
                hp: life,
                home,
                cell: home,
                left: home,
                stepped: 0.0,
                next_wander,
                died: 0.0,
                target: None,
                noticed: None,
                turns_at: 0.0,
                decides: 0.0,
                fought: None,
                next_swing: 0.0,
                next_step: 0.0,
                returning: false,
                leaves: f64::INFINITY,
                marks: fight::Marks::default(),
                duty: guard::Duty::facing(dir),
            },
        );
        Some(id)
    }

    /// Monster `id` fell: the last of enough aides brings their king to where it stood.
    fn mourn(&mut self, id: u32, now: f64) {
        let m = &self.monsters[&id];
        let (map, cell) = (m.map, m.cell);
        let Some(king) = &self.kinds[&self.spawns[m.spawn].kind].king else {
            return;
        };
        if self
            .monsters
            .values()
            .any(|m| m.hp > 0 && m.map == map && self.spawns[m.spawn].kind == *king)
        {
            return;
        }
        let fallen = self.fallen.entry((map, king)).or_default();
        *fallen += 1;
        if *fallen == AIDES {
            *fallen = 0;
            self.schedule(
                now + KING_COMES_MS,
                fight::Pending::King { king, map, cell },
            );
        }
    }

    fn king_comes(&mut self, king: &str, map: MapId, at: IVec2, now: f64) {
        let place = Spawn {
            map,
            at,
            spread: 2,
            amount: 1,
            respawn_ms: 5000.0,
            kind: king.to_string(),
            dir: 0,
            toml: None,
            once: true,
        };
        let spawn = self
            .spawns
            .iter()
            .position(|s| s.once && s.map == map && s.kind == king)
            .unwrap_or(self.spawns.len());
        if spawn == self.spawns.len() {
            self.spawns.push(place);
        } else {
            self.spawns[spawn] = place;
        }
        let Some(id) = self.add_monster(spawn, now) else {
            return;
        };
        self.monsters.get_mut(&id).unwrap().leaves = now + KING_STAYS_MS;
        let heroes: Vec<u32> = self
            .players
            .iter()
            .filter(|(_, p)| p.hero.map == map)
            .map(|(&hero, _)| hero)
            .collect();
        let cell = self.monsters[&id].cell.to_array();
        for hero in heroes {
            self.refresh(hero);
            self.players[&hero].tell(Down::KingCame {
                king: king.into(),
                cell,
            });
        }
        self.tell_monster_watchers(id, Down::MonsterBorn { id, cell });
        self.say(id, "king_comes", 100, now);
    }

    /// Messenger `id` sends the nearest idle monster around it after `hero`.
    fn send_one(&mut self, id: u32, hero: u32, now: f64) {
        let (map, cell) = (self.monsters[&id].map, self.monsters[&id].cell);
        let nearest = self
            .monster_blocks
            .near(map, cell, CALL)
            .filter_map(|id| {
                let m = &self.monsters[&id];
                let kind = &self.kinds[&self.spawns[m.spawn].kind];
                let distance = far(m.cell, cell);
                (m.hp > 0 && m.target.is_none() && distance <= CALL && !kind.guard && !kind.passive)
                    .then_some((distance, id))
            })
            .min();
        if let Some((_, called)) = nearest {
            let m = self.monsters.get_mut(&called).unwrap();
            (m.target, m.returning) = (Some(hero), false);
            self.say(id, "messenger_calls", 100, now);
        }
    }

    /// A walkable cell within the spawn's spread.
    fn spawn_cell(&mut self, spawn: usize) -> Option<IVec2> {
        let (map, at, spread) = (
            self.spawns[spawn].map,
            self.spawns[spawn].at,
            self.spawns[spawn].spread,
        );
        let taken = self.taken(map, at, spread + 1, u32::MAX);
        let r = (2 * spread + 1) as u32;
        let mut held = None;
        for _ in 0..20 {
            let c = at + IVec2::new(self.below(r) as i32 - spread, self.below(r) as i32 - spread);
            if self.maps.get(&map)?.as_ref()?.walkable(c) {
                if !taken.contains(&c) {
                    return Some(c);
                }
                held.get_or_insert(c);
            }
        }
        // Its post or its ground all held: beside it, else on one who'll step off.
        let m = self.maps.get(&map)?.as_ref()?;
        NEIGHBORS
            .into_iter()
            .map(|d| at + d)
            .find(|&c| m.walkable(c) && !taken.contains(&c))
            .or(held)
    }

    fn appearance(&self, id: u32) -> Down {
        let p = &self.players[&id];
        Down::Appear {
            id,
            donated: p.hero.donated,
            flower_mark: self.gifts.mark(&p.hero),
            name: p.hero.name.clone(),
            role: p.hero.role,
            profession: p.hero.profession,
            level: p.hero.level,
            look: p.look,
            face: p.hero.face,
            spouse: p.hero.spouse.clone(),
            cell: p.hero.cell,
            gesture: p.gesture,
            dead: p.dead(),
            effects: p.effects(self.now()),
            infamy: p.infamy(self.now()),
            shackle_ms: (p.hero.shackled_until as f64 - self.now()).ceil() as u32,
        }
    }

    fn monster_appearance(&self, id: u32) -> Down {
        monster_appear(&self.spawns, &self.monsters[&id], id, self.now())
    }

    /// Tells everyone who sees hero `id` (not the hero).
    fn tell_watchers(&self, id: u32, msg: Down) {
        for q in &self.players[&id].heroes {
            self.players[q].tell(msg.clone());
        }
    }

    /// Tells hero `id` and everyone who sees it.
    fn tell_near(&self, id: u32, msg: Down) {
        self.players[&id].tell(msg.clone());
        self.tell_watchers(id, msg);
    }

    fn tell_monster_watchers(&self, id: u32, msg: Down) {
        for p in self.monster_watchers(id) {
            p.tell(msg.clone());
        }
    }

    fn close_npc(npcs: &HashMap<u32, Npc>, p: &mut Player) {
        if let Some(npc_id) = p.talking_npc.take() {
            let is_shop = npcs
                .get(&npc_id)
                .is_some_and(|n| n.bank || n.blesses || !n.shop.is_empty());
            p.tell(if is_shop {
                Down::ShopClose
            } else {
                Down::NpcDialogClose
            });
        }
    }

    fn cancel_trade_if_far(&mut self, id: u32, at: IVec2) {
        if let Some(with) = self.players[&id].trade.as_ref().map(|trade| trade.with)
            && far(at, self.players[&with].cell()) > VIEW
        {
            self.cancel_trade(id);
        }
    }

    fn edit_items(&mut self, id: u32, edit: impl FnOnce(&mut net::Hero) -> bool) -> bool {
        let mut hero = self.players[&id].hero.clone();
        if !edit(&mut hero) || !self.save_items(&[&hero]) {
            return false;
        }
        self.set_items(id, hero);
        true
    }

    fn joined(&mut self, conn: u32, name: &str, out: Sender<Down>, stream: TcpStream) {
        // The same hero again, say after a dropped connection: the newer one plays.
        let old = self
            .players
            .iter()
            .find(|(_, p)| p.hero.name == name)
            .map(|(&id, _)| id);
        let mut hero = if let Some(old) = old {
            self.leave_match(old);
            let hero = self.players[&old].hero.clone();
            // Told why, and cut off once its writer has sent that.
            self.players[&old].tell(Down::Replaced);
            self.left(old);
            hero
        } else {
            match self.db.hero(name) {
                Ok(Some(hero)) => hero,
                result => {
                    eprintln!("loading {name}: {result:?}");
                    let _ = out.send(Down::Refused("cant_load_hero".into()));
                    return;
                }
            }
        };
        if !self.walkable(hero.map, IVec2::from_array(hero.cell)) {
            let start = self.home();
            (hero.map, hero.cell) = (start.map, start.at);
        }
        // The server stopped in the middle of its match, which costs it nothing.
        if Self::left_in_arena(&hero) {
            let start = self.home();
            (hero.map, hero.cell) = (start.map, start.at);
            (hero.hp, hero.died_at) = (0, 0);
        }
        // Not into one who stands where it left off.
        hero.cell = self
            .open_cell(conn, hero.map, IVec2::from_array(hero.cell), ARRIVAL)
            .to_array();
        eprintln!(
            "{} joined on map {} at {:?}",
            hero.name, hero.map, hero.cell
        );
        let map = hero.map;
        let mut player = Player {
            history: edit::History::default(),
            hero,
            look: Look::default(),
            gesture: 0,
            out,
            stream,
            heroes: HashSet::new(),
            monsters: HashSet::new(),
            npcs: HashSet::new(),
            ground: HashSet::new(),
            steeds: HashSet::new(),
            talking_npc: None,
            market_from: None,
            displaced_until: 0.0,
            moved_at: self.now(),
            move_savings: MOVE_SAVINGS_MS,
            walk: rules::geo::Walk::default(),
            jump: None,
            speed_preview: false,
            editing: false,
            dirty: false,
            fight: fight::Fighter::new(self.now()),
            trade: None,
            booth: None,
            viewing_booth: None,
            asked: None,
            bout: None,
            team: None,
            team_rules: TeamRules::default(),
            team_states: Vec::new(),
            team_request: None,
            marry_request: None,
            marry_candidates: Vec::new(),
            crime_until: 0.0,
            pk_decay_at: self.now() + rules::pk::DECAY_MS,
        };
        player.hero.worn.resize(net::WORN_SLOTS, None);
        player.hero.alt.resize(net::WORN_SLOTS, None);
        player.hero.worn_pos.resize(net::WORN_SLOTS, [0, 0]);
        player.hero.alt_pos.resize(net::WORN_SLOTS, [0, 0]);
        let inv = player.inv();
        player.hero.bag = inv.stacks().0;
        for (skill, level) in rules::skill::starter() {
            if !player.hero.skills.iter().any(|&(kind, _)| kind == skill) {
                player.hero.skills.push((skill, level));
            }
        }
        if let Some(&luck) = self.luck.get(&player.hero.name) {
            player.fight.status.luck = rules::status::Luck::new(luck, self.now());
        }
        player.fight.status.vigor = player.inv().max_vigor().max(1000);
        // A new or newly risen hero comes in whole.
        let stats = player.stats();
        if !player.dead() && player.hero.hp == 0 {
            (player.hero.hp, player.hero.mp) = (stats.max_hp, stats.max_mp);
        }
        (player.hero.hp, player.hero.mp) = (
            player.hero.hp.min(stats.max_hp),
            player.hero.mp.min(stats.max_mp),
        );
        player.fight.status.shackled_until = player.hero.shackled_until as f64;
        player.look = player.derived_look(self.now());
        let hero = Box::new(player.hero.clone());
        player.tell(Down::Welcome {
            id: conn,
            hero,
            now_ms: self.now() as u64,
        });
        for (&map, cells) in &self.cells {
            let changes: Vec<_> = cells.iter().map(|(&at, &blocked)| (at, blocked)).collect();
            // A frame has a 16-bit length. Two i32 coordinates and a bool take at most 11 bytes.
            for chunk in changes.chunks(4096) {
                player.tell(Down::Cells {
                    map,
                    changes: chunk.to_vec(),
                });
            }
        }
        player.tell(Down::Entered(map));
        player.tell(Down::Portals(self.portals(map)));
        self.send_nobility(&player);
        self.send_gifts(&player);
        player.tell(Down::FlowerMark(conn, self.gifts.mark(&player.hero)));
        self.send_last_broadcast(&player);
        if player.hero.role.commands() {
            player.tell(self.editable(map));
        }
        self.player_blocks.insert(conn, map, player.cell());
        self.players.insert(conn, player);
        self.refresh(conn);
    }

    fn left(&mut self, conn: u32) {
        if !self.players.contains_key(&conn) {
            return;
        }
        self.arena_withdraw(conn);
        self.leave_match(conn);
        self.cancel_trade(conn);
        self.close_booth(conn);
        self.clear_marry_requests(conn);
        self.leave_team(conn, false);
        for p in self.players.values_mut().filter(|p| p.asked == Some(conn)) {
            p.asked = None;
        }
        let p = &self.players[&conn];
        eprintln!("{} left", p.hero.name);
        let luck = p.fight.status.luck.left(self.now());
        self.luck.insert(p.hero.name.clone(), luck);
        if let Err(e) = self.db.save(&p.hero) {
            eprintln!("saving {}: {e:#}", p.hero.name);
        }
        self.remove_steed(conn, false);
        self.tell_watchers(conn, Down::Gone(conn));
        let p = self.players.remove(&conn).expect("checked above");
        self.player_blocks.remove(conn, p.hero.map, p.cell());
        // Its writer sends what's left to say, then closes the connection.
        drop(p.out);
        let _ = p.stream.shutdown(Shutdown::Read);
        for q in p.heroes {
            if let Some(q) = self.players.get_mut(&q) {
                q.heroes.remove(&conn);
            }
        }
    }

    fn save_all(&mut self) {
        let dirty: Vec<u32> = self
            .players
            .iter()
            .filter(|(_, p)| p.dirty)
            .map(|(&id, _)| id)
            .collect();
        if dirty.is_empty() {
            return;
        }
        let heroes: Vec<&net::Hero> = dirty.iter().map(|id| &self.players[id].hero).collect();
        if let Err(e) = self.db.save_heroes(&heroes) {
            eprintln!("saving {} heroes: {e:#}", heroes.len());
            return;
        }
        for id in dirty {
            self.players.get_mut(&id).unwrap().dirty = false;
        }
    }

    fn save_player(db: &mut Db, p: &mut Player) {
        p.dirty = false;
        if let Err(e) = db.save(&p.hero) {
            p.dirty = true;
            eprintln!("saving {}: {e:#}", p.hero.name);
        }
    }

    /// Shows hero `id` the roles that came into view and hides those that left it, and shows
    /// it to the heroes it came near.
    fn refresh(&mut self, id: u32) {
        let p = &self.players[&id];
        let (map, cell) = (p.hero.map, p.cell());
        let others: Vec<_> = p
            .heroes
            .iter()
            .copied()
            .chain(
                self.player_blocks
                    .near(map, cell, VIEW)
                    .filter(|q| *q != id && !p.heroes.contains(q)),
            )
            .collect();
        for q in others {
            let near = self.players[&q].hero.map == map
                && self.players[&q].room() == self.players[&id].room()
                && far(self.players[&q].cell(), cell) <= VIEW;
            let seen = self.players[&id].heroes.contains(&q);
            if near && !seen {
                self.players.get_mut(&id).unwrap().heroes.insert(q);
                self.players.get_mut(&q).unwrap().heroes.insert(id);
                self.players[&id].tell(self.appearance(q));
                self.players[&q].tell(self.appearance(id));
            } else if seen && !near {
                self.players.get_mut(&id).unwrap().heroes.remove(&q);
                self.players.get_mut(&q).unwrap().heroes.remove(&id);
                self.players[&id].tell(Down::Gone(q));
                self.players[&q].tell(Down::Gone(id));
            }
        }
        fn sync_seen(
            seen: &mut HashSet<u32>,
            blocks: &Blocks,
            map: MapId,
            cell: IVec2,
            out: &Sender<Down>,
            near: impl Fn(u32) -> bool,
            gone: impl Fn(u32) -> Down,
            appear: impl Fn(u32) -> Option<Down>,
        ) {
            seen.retain(|&k| {
                let keep = near(k);
                if !keep {
                    let _ = out.send(gone(k));
                }
                keep
            });
            for k in blocks.near(map, cell, VIEW) {
                if !seen.contains(&k)
                    && near(k)
                    && let Some(msg) = appear(k)
                {
                    seen.insert(k);
                    let _ = out.send(msg);
                }
            }
        }
        let now = self.now();
        let p = self.players.get_mut(&id).unwrap();
        let out = &p.out;
        sync_seen(
            &mut p.monsters,
            &self.monster_blocks,
            map,
            cell,
            out,
            |m| self.monsters[&m].map == map && far(self.monsters[&m].cell, cell) <= VIEW,
            Down::MonsterGone,
            |m| {
                (self.monsters[&m].hp > 0)
                    .then(|| monster_appear(&self.spawns, &self.monsters[&m], m, now))
            },
        );
        let npcs_map = &self.npcs;
        let booth_by_npc = &self.booth_by_npc;
        sync_seen(
            &mut p.npcs,
            &self.npc_blocks,
            map,
            cell,
            out,
            |n| npcs_map[&n].map == map && far(npcs_map[&n].cell, cell) <= VIEW,
            Down::NpcGone,
            |n| {
                let msg = npcs_map[&n].appearance();
                if let Some((owner, hawk)) = booth_by_npc.get(&n) {
                    let _ = out.send(msg);
                    return Some(Down::BoothSign {
                        npc: n,
                        sign: Some((*owner, hawk.clone())),
                    });
                }
                Some(msg)
            },
        );
        if let Some(npc_id) = p.talking_npc
            && self.npcs.get(&npc_id).is_none_or(|n| !n.in_view(map, cell))
        {
            Self::close_npc(&self.npcs, p);
        }
        let out = &p.out;
        sync_seen(
            &mut p.ground,
            &self.ground_blocks,
            map,
            cell,
            out,
            |g| self.ground[&g].map == map && far(self.ground[&g].cell, cell) <= VIEW,
            Down::GroundGone,
            |g| Some(self.ground[&g].appearance(g)),
        );
        sync_seen(
            &mut p.steeds,
            &self.steed_blocks,
            map,
            cell,
            out,
            |s| {
                let steed = &self.steeds[&s];
                steed.map == map && far(steed.cell, cell) <= VIEW
            },
            |s| Down::SteedGone {
                owner: s,
                mounted: false,
            },
            |s| Some(self.steeds[&s].appearance()),
        );
    }

    fn move_monster(&mut self, id: u32, cell: IVec2, gait: Gait) {
        let now = self.now();
        let m = self.monsters.get_mut(&id).unwrap();
        let (map, from) = (m.map, m.cell);
        m.go(cell, gait, now);
        self.monster_blocks.move_role(id, (map, from), (map, cell));
        for hero in self.player_blocks.near(map, from, VIEW) {
            let p = self.players.get_mut(&hero).unwrap();
            if far(p.cell(), cell) > VIEW && p.monsters.remove(&id) {
                p.tell(Down::MonsterGone(id));
            }
        }
        for hero in self.player_blocks.near(map, cell, VIEW) {
            let p = self.players.get_mut(&hero).unwrap();
            if far(p.cell(), cell) > VIEW {
                continue;
            }
            let msg = if p.monsters.insert(id) {
                monster_appear(&self.spawns, m, id, now)
            } else {
                let cell = cell.to_array();
                match gait {
                    Gait::Born => Down::MonsterBorn { id, cell },
                    Gait::Walk => Down::MonsterWalk { id, cell },
                    Gait::Run(ms) | Gait::Leap(ms) => Down::MonsterRush {
                        id,
                        cell,
                        ms: ms as u32,
                        leap: matches!(gait, Gait::Leap(_)),
                    },
                }
            };
            p.tell(msg);
        }
    }

    /// Has the archer master cast himself into or out of his assassin form.
    fn turn_archer_master(&mut self, assassin: bool) {
        let mut npcs = self.npcs.values_mut();
        let Some(npc) = npcs.find(|n| n.is_archer_master() && n.assassin != assassin) else {
            return;
        };
        npc.assassin = assassin;
        let (id, look) = (npc.id, npc.shown_look());
        for p in self.players.values().filter(|p| p.npcs.contains(&id)) {
            p.tell(Down::NpcShadow { id, look });
        }
    }

    fn tick(&mut self, now: f64) {
        self.fight_tick(now);
        self.tick_steeds(now);
        self.tick_broadcasts(now);
        self.tick_gifts(now);
        self.tick_arena(now);
        self.tick_teams(now);
        let expired: Vec<_> = self
            .players
            .iter()
            .filter_map(|(&id, p)| {
                p.team_request
                    .filter(|&(_, until)| now >= until)
                    .map(|_| id)
            })
            .collect();
        for id in expired {
            self.clear_team_request(id);
        }
        let expired: Vec<_> = self
            .players
            .iter()
            .filter_map(|(&id, p)| {
                p.marry_request
                    .filter(|&(_, _, until)| now >= until)
                    .map(|_| id)
            })
            .collect();
        for id in expired {
            self.clear_marry_request(id);
        }
        let expired: Vec<_> = self
            .ground
            .iter()
            .filter_map(|(&id, item)| (now >= item.expires).then_some(id))
            .collect();
        for id in expired {
            self.remove_ground(id);
        }
        let peopled: HashSet<MapId> = self.players.values().map(|p| p.hero.map).collect();
        let ids: Vec<u32> = self
            .monsters
            .iter()
            .filter_map(|(&id, m)| {
                ((m.hp == 0 && now - m.died >= self.spawns[m.spawn].respawn_ms)
                    || (m.hp > 0
                        && peopled.contains(&m.map)
                        && !self.kinds[&self.spawns[m.spawn].kind].passive))
                    .then_some(id)
            })
            .collect();
        for id in ids {
            let m = &self.monsters[&id];
            if (m.hp == 0 && self.spawns[m.spawn].once) || now >= m.leaves {
                self.remove_monster(id);
            } else if m.hp == 0 {
                let (spawn, fallback) = (m.spawn, m.home);
                let dir = self.spawns[spawn].dir;
                let home = self.spawn_cell(spawn).unwrap_or(fallback);
                let m = self.monsters.get_mut(&id).unwrap();
                (m.hp, m.home) = (m.life, home);
                m.duty = guard::Duty::facing(dir);
                m.next_wander = now + WANDER_MS.1 as f64;
                self.move_monster(id, home, Gait::Born);
            } else if self.kinds[&self.spawns[self.monsters[&id].spawn].kind].guard {
                self.keep_watch(id, now);
            } else if !self.think(id, now) && now >= self.monsters[&id].next_wander {
                let m = &self.monsters[&id];
                let (map, home, cell) = (m.map, m.home, m.cell);
                let wait = WANDER_MS.0 + self.below(WANDER_MS.1 - WANDER_MS.0);
                let goal = cell + NEIGHBORS[self.below(NEIGHBORS.len() as u32) as usize];
                self.monsters.get_mut(&id).unwrap().next_wander = now + wait as f64;
                if far(home, goal) <= WANDER
                    && self.can_step(map, cell, goal)
                    && !self.taken(map, goal, 0, id).contains(&goal)
                {
                    self.move_monster(id, goal, Gait::Walk);
                }
            }
        }
    }

    /// Hunts: goes for the nearest hero it sees, swings when in reach, else steps closer.
    /// False when it has no one to go for and may wander.
    fn think(&mut self, id: u32, now: f64) -> bool {
        let m = &self.monsters[&id];
        let kind = &self.kinds[&self.spawns[m.spawn].kind];
        let (map, cell, home, reach, sight) = (m.map, m.cell, m.home, kind.reach, kind.sight);
        if m.returning {
            if cell == home {
                self.monsters.get_mut(&id).unwrap().returning = false;
                return false;
            }
            // Back among its own, it's home, even should another stand on its very cell.
            if now >= m.next_step && !self.step(id, home, 0, now) && far(cell, home) <= WANDER {
                self.monsters.get_mut(&id).unwrap().returning = false;
                return false;
            }
            return true;
        }
        let keeps = m
            .target
            .and_then(|t| self.players.get(&t))
            .is_some_and(|p| {
                p.hero.map == map
                    && p.hurtable(now)
                    && now >= p.fight.status.invisible_until
                    && far(p.cell(), cell) <= KEEP_SIGHT
                    && far(p.cell(), home) <= LEASH + reach
            });
        if !keeps {
            let (facing, fought) = (m.duty.facing, m.fought);
            let bent = sense::bent(kind.temper);
            let knows = |q: u32| fought.is_some_and(|(f, until)| f == q && now < until);
            let nearest = self
                .player_blocks
                .near(map, cell, sight + sense::NOISE_CELLS)
                .filter_map(|id| {
                    let p = &self.players[&id];
                    let distance = far(p.cell(), cell);
                    let noisy = p.noisy(now).then_some(bent.noise);
                    // One it fought it looks out for all round.
                    let range = if knows(id) {
                        sight as f32
                    } else {
                        sense::range(sight, facing, cell, p.cell(), noisy)
                    };
                    (p.hurtable(now)
                        && now >= p.fight.status.invisible_until
                        && distance as f32 <= range
                        && far(p.cell(), home) <= LEASH + reach)
                        .then_some((distance, id))
                })
                .min()
                .map(|(_, id)| id);
            let m = self.monsters.get_mut(&id).unwrap();
            m.target = None;
            let Some(q) = nearest else {
                m.noticed = None;
                m.returning = far(cell, home) > WANDER;
                return m.returning;
            };
            let at = self.players[&q].cell();
            if m.noticed != Some(q) {
                // It starts at one behind it and turns, then looks it over; one it fought it
                // goes for at once.
                let mut wait = |(lo, hi): (u32, u32)| f64::from(lo + self.below(hi - lo));
                let (startle, look) = if knows(q) {
                    (0.0, 0.0)
                } else if sense::behind(facing, cell, at) {
                    (wait(sense::STARTLE_MS), wait(bent.look_ms))
                } else {
                    (0.0, wait(bent.look_ms))
                };
                let m = self.monsters.get_mut(&id).unwrap();
                m.noticed = Some(q);
                (m.turns_at, m.decides) = (now + startle, now + startle + look);
            }
            let m = &self.monsters[&id];
            let (turns_at, decides, facing) = (m.turns_at, m.decides, m.duty.facing);
            let way = rules::geo::facing(cell, at);
            if now >= turns_at && at != cell && sense::off(facing, way).abs() > sense::TRACK_DEG {
                self.turn(id, way);
            }
            if now < decides {
                return true;
            }
            // Who keeps its distance it only watches, a wary one longest.
            let noisy = self.players[&q].noisy(now).then_some(bent.noise);
            let range = sense::range(sight, way, cell, at, noisy);
            if !knows(q) && far(at, cell) as f32 > bent.commit * range {
                return true;
            }
            self.monsters.get_mut(&id).unwrap().target = Some(q);
        }
        let m = self.monsters.get_mut(&id).unwrap();
        m.leaves = m.leaves.max(now + KING_STAYS_MS);
        let hero = m.target.expect("chosen above");
        let at = self.players[&hero].cell();
        if far(at, cell) <= reach {
            if now >= m.next_swing {
                let m = self.monsters.get_mut(&id).unwrap();
                m.next_swing = now + SWING_MS;
                m.fought = Some((hero, now + sense::FOUGHT_MS));
                if at != cell {
                    m.duty.facing = rules::geo::facing(cell, at);
                }
                self.monster_swings(id, net::Target::Hero(hero), rules::skill::BLOW_MS, now);
                if kind.messenger {
                    self.send_one(id, hero, now);
                }
            }
        } else if now >= m.next_step {
            self.step(id, at, reach, now);
        }
        true
    }

    /// Steps toward `to`; false when it has nowhere to step.
    fn step(&mut self, id: u32, to: IVec2, reach: i32, now: f64) -> bool {
        let m = &self.monsters[&id];
        let taken = self.taken(m.map, m.cell, 2 * LEASH + 1, id);
        let next = self.maps[&m.map]
            .as_ref()
            .and_then(|map| map.monster_step(m.cell, to, reach, m.home, &taken));
        let m = self.monsters.get_mut(&id).unwrap();
        m.next_step = now
            + if now < m.marks.slow_until {
                STEP_MS * rules::status::SLOW_STEP
            } else {
                STEP_MS
            };
        if let Some(next) = next {
            m.next_swing = m.next_swing.max(now + LANDING_MS);
            self.move_monster(id, next, Gait::Walk);
        }
        next.is_some()
    }

    fn monster_watchers(&self, id: u32) -> impl Iterator<Item = &Player> {
        let m = &self.monsters[&id];
        self.player_blocks
            .near(m.map, m.cell, VIEW)
            .map(|hero| &self.players[&hero])
            .filter(move |p| p.monsters.contains(&id))
    }

    fn spiral_walkable(
        &mut self,
        map: MapId,
        near: IVec2,
        max_r: i32,
        free_ground: bool,
    ) -> Option<IVec2> {
        self.map(map)?;
        let m = self.maps[&map].as_ref()?;
        for r in 0i32..=max_r {
            for y in -r..=r {
                for x in -r..=r {
                    let cell = near + IVec2::new(x, y);
                    if x.abs().max(y.abs()) == r
                        && m.walkable(cell)
                        && (!free_ground || !self.ground_occupied(map, cell))
                    {
                        return Some(cell);
                    }
                }
            }
        }
        None
    }

    fn ground_cell(&mut self, map: MapId, near: IVec2) -> Option<IVec2> {
        self.spiral_walkable(map, near, 4, true)
    }

    fn ground_occupied(&self, map: MapId, cell: IVec2) -> bool {
        self.ground_blocks
            .near(map, cell, 0)
            .any(|id| self.ground[&id].cell == cell)
    }

    /// The cells of `map` within `reach` of `around` that a role stands on with its body:
    /// heroes alive on the ground (not flying, nor a game master at the editor), living
    /// monsters and NPCs; but hero `hero` and monster `monster`.
    fn holders(
        &self,
        map: MapId,
        around: IVec2,
        reach: i32,
        hero: Option<u32>,
        monster: Option<u32>,
    ) -> HashSet<IVec2> {
        let now = self.now();
        let room = hero.and_then(|id| self.players.get(&id)?.room());
        let near = |c: IVec2| far(c, around) <= reach;
        let heroes = self
            .player_blocks
            .near(map, around, reach)
            .filter(|&id| Some(id) != hero)
            .map(|id| &self.players[&id])
            .filter(|p| p.hero.map == map && p.room() == room && p.body(now))
            .map(Player::cell);
        let monsters = self
            .monster_blocks
            .near(map, around, reach)
            .filter(|&id| Some(id) != monster)
            .map(|id| &self.monsters[&id])
            .filter(|m| m.map == map && m.hp > 0)
            .map(|m| m.cell);
        let npcs = self
            .npc_blocks
            .near(map, around, reach)
            .map(|id| &self.npcs[&id])
            .filter(|n| n.map == map)
            .map(|n| n.cell);
        heroes
            .chain(monsters)
            .chain(npcs)
            .filter(|&c| near(c))
            .collect()
    }

    /// What monster `me` keeps off near `around`: the cells others hold, and the map's portals
    /// and where they land, so it never stands in a door or on one who comes through.
    fn taken(&self, map: MapId, around: IVec2, reach: i32, me: u32) -> HashSet<IVec2> {
        let mut taken = self.holders(map, around, reach, None, Some(me));
        for (&from, exits) in &self.exits {
            for e in exits {
                let doors = [(from == map, e.at), (e.to == map, e.land)];
                for (here, cell) in doors {
                    let cell = IVec2::from_array(cell);
                    if here && far(cell, around) <= reach {
                        taken.insert(cell);
                    }
                }
            }
        }
        taken
    }

    /// A walkable cell no role stands on, nearest `near` within `reach`, for hero `hero` to
    /// come into the world on, beside the others on the screen rather than behind them;
    /// `near` itself when there's none.
    fn open_cell(&mut self, hero: u32, map: MapId, near: IVec2, reach: i32) -> IVec2 {
        if self.map(map).is_none() {
            return near;
        }
        let held = self.holders(map, near, reach + 1, Some(hero), None);
        let Some(m) = self.maps[&map].as_ref() else {
            return near;
        };
        (-reach..=reach)
            .flat_map(|y| (-reach..=reach).map(move |x| IVec2::new(x, y)))
            .filter(|&d| m.walkable(near + d) && !held.contains(&(near + d)))
            .min_by_key(|&d| (far(d, IVec2::ZERO), (d.x + d.y).abs()))
            .map(|d| near + d)
            .unwrap_or(near)
    }

    fn put_ground(
        &mut self,
        map: MapId,
        cell: IVec2,
        stack: net::Stack,
        owner: Option<u32>,
        now: f64,
    ) {
        let id = self.next_ground;
        self.next_ground += 1;
        let ground = GroundItem {
            stack,
            map,
            cell,
            expires: now + GROUND_MS,
            owner,
        };
        for hero in self.player_blocks.near(map, cell, VIEW) {
            let p = self.players.get_mut(&hero).unwrap();
            if far(p.cell(), cell) <= VIEW {
                p.ground.insert(id);
                p.tell(ground.appearance(id));
            }
        }
        self.ground_blocks.insert(id, map, cell);
        self.ground.insert(id, ground);
    }

    fn remove_ground(&mut self, id: u32) {
        let item = self.ground.remove(&id).unwrap();
        self.ground_blocks.remove(id, item.map, item.cell);
        for hero in self.player_blocks.near(item.map, item.cell, VIEW) {
            let p = self.players.get_mut(&hero).unwrap();
            if p.ground.remove(&id) {
                p.tell(Down::GroundGone(id));
            }
        }
    }

    fn drop_item(&mut self, id: u32, slot: usize, near: IVec2) {
        let p = &self.players[&id];
        let Some(&Some(stack)) = p.hero.bag.get(slot) else {
            return;
        };
        if p.dead() || p.is_offered(slot) || p.bout.is_some() {
            return;
        }
        let map = p.hero.map;
        let near = if far(near, p.cell()) <= 8 {
            near
        } else {
            p.cell()
        };
        // A bound one is gone, or another could pick it up.
        let cell = if rules::gear::is_bound(stack) {
            None
        } else {
            let Some(cell) = self.ground_cell(map, near) else {
                return;
            };
            Some(cell)
        };
        if !self.edit_items(id, |hero| {
            hero.bag[slot] = None;
            true
        }) {
            return;
        }
        if let Some(cell) = cell {
            self.put_ground(map, cell, stack, None, self.now());
        }
        self.players[&id].tell(Down::Dropped(stack[0]));
    }

    fn pick_up(&mut self, id: u32, ground: u32) {
        let p = &self.players[&id];
        let Some(item) = self.ground.get(&ground) else {
            return;
        };
        let now = self.now();
        if p.dead() || item.map != p.hero.map || far(item.cell, p.cell()) > 1 || now >= item.expires
        {
            return;
        }
        if now < item.expires - GROUND_MS + LOOT_OWNER_MS
            && item
                .owner
                .is_some_and(|owner| owner != id && !self.shares_loot(p, owner, item.stack))
        {
            p.notice("loot_not_yours");
            return;
        }
        let stack = item.stack;
        if p.inv().free_spot(stack[0]).is_none() {
            p.notice(BAG_FULL);
            return;
        }
        if !self.edit_items(id, |hero| {
            let inv =
                rules::gear::Inventory::from_stacks(&hero.bag, &hero.worn, &hero.alt, hero.alt_on);
            let Some(cell) = inv.free_spot(stack[0]) else {
                return false;
            };
            hero.bag[cell] = Some(stack);
            true
        }) {
            return;
        }
        self.remove_ground(ground);
        self.players[&id].tell(Down::PickedUp);
    }

    fn shares_loot(&self, player: &Player, owner: u32, stack: net::Stack) -> bool {
        let Some(leader) = player.team else {
            return false;
        };
        if !self
            .players
            .get(&owner)
            .is_some_and(|p| p.team == Some(leader))
        {
            return false;
        }
        let rules = self.players[&leader].team_rules;
        let items = &data::get().items;
        let (dragon_ball, meteor) = (items["dragon_ball"], items["meteor"]);
        rules.items && stack[0] != dragon_ball && stack[0] != meteor
    }

    fn monster_loot(&mut self, id: u32, killer: u32, now: f64) {
        let m = &self.monsters[&id];
        let (map, cell) = (m.map, m.cell);
        let kind = &self.kinds[&self.spawns[m.spawn].kind];
        for drop in &kind.drops {
            if self.below(drop.denominator) < drop.numerator
                && let Some(at) = self.ground_cell(map, cell)
            {
                self.put_ground(map, at, [drop.item, 1, 0], Some(killer), now);
            }
        }
    }

    fn restore_place(&self, id: u32) {
        let p = &self.players[&id];
        let map = p.hero.map;
        p.tell(Down::Place {
            map,
            cell: p.hero.cell,
            scroll: false,
        });
        p.tell(Down::Entered(map));
        p.tell(Down::Portals(self.portals(map)));
        if p.hero.role.commands() {
            p.tell(self.editable(map));
        }
        for &hero in &p.heroes {
            p.tell(self.appearance(hero));
        }
        for &monster in &p.monsters {
            p.tell(self.monster_appearance(monster));
        }
        for &npc_id in &p.npcs {
            p.tell(self.npcs[&npc_id].appearance());
        }
        for &item in &p.ground {
            p.tell(self.ground[&item].appearance(item));
        }
    }

    fn save_items(&mut self, heroes: &[&net::Hero]) -> bool {
        match self.db.save_heroes(heroes) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("saving item transfer: {e:#}");
                false
            }
        }
    }

    fn set_items(&mut self, id: u32, hero: net::Hero) {
        let p = self.players.get_mut(&id).unwrap();
        (p.hero, p.dirty) = (hero, false);
        p.inventory();
    }

    // Equal totals sort by exact hero name, including after a restart.
    fn donor_index(&self, hero: &net::Hero) -> usize {
        self.donors.partition_point(|d| {
            d.total > hero.donated || (d.total == hero.donated && d.name < hero.name)
        })
    }

    fn send_nobility(&self, p: &Player) {
        let rank = if p.hero.donated == 0 {
            0
        } else {
            self.donor_index(&p.hero) + 1
        };
        p.tell(Down::Nobility {
            top: self.donors.iter().take(net::TOP_DONORS).cloned().collect(),
            rank,
            total: p.hero.donated,
        });
    }

    fn whisper_details(&self, id: u32) -> net::WhisperDetails {
        let p = &self.players[&id];
        let nobility_rank = if p.hero.donated == 0 {
            0
        } else {
            self.donor_index(&p.hero) + 1
        };
        net::WhisperDetails {
            id,
            name: p.hero.name.clone(),
            online: true,
            level: p.hero.level,
            body: p.hero.body,
            face: p.hero.face,
            donated: p.hero.donated,
            nobility_rank,
        }
    }

    fn offline_whisper_details(name: String) -> net::WhisperDetails {
        net::WhisperDetails {
            id: 0,
            name,
            online: false,
            level: 0,
            body: 0,
            face: 0,
            donated: 0,
            nobility_rank: 0,
        }
    }

    fn donate(&mut self, id: u32, amount: u32) {
        let p = &self.players[&id];
        if p.trade.is_some() || p.dead() {
            return;
        }
        if amount < net::MIN_DONATION {
            p.notice("donation_min");
            return;
        }
        if amount > p.hero.silver {
            p.notice(NO_SILVER);
            return;
        }
        let previous = (p.hero.donated > 0).then(|| self.donor_index(&p.hero));
        if !self.edit_items(id, |hero| {
            hero.silver -= amount;
            hero.donated += u64::from(amount);
            true
        }) {
            return;
        }
        if let Some(i) = previous {
            self.donors.remove(i);
        }
        let hero = &self.players[&id].hero;
        let index = self.donor_index(hero);
        self.donors.insert(
            index,
            net::Donor {
                name: hero.name.clone(),
                total: hero.donated,
                woman: hero.body <= 2,
            },
        );
        self.tell_watchers(id, Down::Donated(id, hero.donated));
        for player in self.players.values() {
            self.send_nobility(player);
        }
    }

    fn team_members(&self, leader: u32) -> Vec<u32> {
        let mut members: Vec<_> = self
            .players
            .iter()
            .filter_map(|(&id, p)| (p.team == Some(leader)).then_some(id))
            .collect();
        members.sort_unstable_by_key(|&id| (id != leader, id));
        members
    }

    fn tick_teams(&mut self, now: f64) {
        if now < self.teams_due {
            return;
        }
        self.teams_due = now + TEAM_STATES_MS;
        let leaders: Vec<u32> = self
            .players
            .iter()
            .filter_map(|(&id, p)| (p.team == Some(id)).then_some(id))
            .collect();
        for leader in leaders {
            let members = self.team_members(leader);
            let states: Vec<_> = members
                .iter()
                .map(|&id| {
                    let p = &self.players[&id];
                    let life = (p.hero.hp * 100).div_ceil(p.stats().max_hp.max(1));
                    net::TeamState {
                        id,
                        life: life.min(100) as u8,
                        map: p.hero.map,
                        cell: p.cell().to_array(),
                    }
                })
                .collect();
            if self.players[&leader].team_states == states {
                continue;
            }
            for id in members {
                self.players[&id].tell(Down::TeamStates(states.clone()));
            }
            self.players.get_mut(&leader).unwrap().team_states = states;
        }
    }

    fn send_team(&mut self, leader: u32) {
        self.players.get_mut(&leader).unwrap().team_states.clear();
        let members = self.team_members(leader);
        let roster: Vec<_> = members
            .iter()
            .map(|&id| {
                let p = &self.players[&id];
                net::TeamMember {
                    id,
                    name: p.hero.name.clone(),
                    body: p.look.body,
                    face: p.hero.face,
                }
            })
            .collect();
        let rules = self.players[&leader].team_rules;
        for id in members {
            self.players[&id].tell(Down::TeamRoster {
                members: roster.clone(),
                rules,
            });
        }
    }

    fn leave_team(&mut self, id: u32, dismiss: bool) {
        self.clear_team_requests(id);
        let p = self.players.get_mut(&id).unwrap();
        let Some(leader) = p.team.take() else { return };
        p.tell(Down::TeamRoster {
            members: Vec::new(),
            rules: TeamRules::default(),
        });
        self.arena_team_changed(id);
        let members = self.team_members(leader);
        if dismiss {
            for &member in &members {
                self.clear_team_requests(member);
            }
        }
        if let Some(&first) = members.first() {
            let next = if id == leader { first } else { leader };
            for member in members {
                let p = self.players.get_mut(&member).unwrap();
                p.team = (!dismiss).then_some(next);
                if dismiss {
                    p.tell(Down::TeamRoster {
                        members: Vec::new(),
                        rules: TeamRules::default(),
                    });
                }
            }
            if !dismiss {
                if leader != next {
                    let rules = self.players[&leader].team_rules;
                    self.players.get_mut(&next).unwrap().team_rules = rules;
                }
                self.send_team(next);
            }
        }
    }

    fn clear_team_requests(&mut self, id: u32) {
        self.clear_team_request(id);
        let senders: Vec<u32> = self
            .players
            .iter_mut()
            .filter_map(|(&from, p)| {
                if p.team_request.is_some_and(|(to, _)| to == id) {
                    p.team_request = None;
                    Some(from)
                } else {
                    None
                }
            })
            .collect();
        if let Some(p) = self.players.get(&id) {
            for from in senders {
                p.tell(Down::TeamRequestGone(from));
            }
        }
    }

    fn clear_team_request(&mut self, from: u32) {
        if let Some((to, _)) = self.players.get_mut(&from).unwrap().team_request.take()
            && let Some(p) = self.players.get(&to)
        {
            p.tell(Down::TeamRequestGone(from));
        }
    }

    fn team_action(&mut self, id: u32, action: TeamAction) {
        let p = &self.players[&id];
        if p.jailed()
            && matches!(
                action,
                TeamAction::Create
                    | TeamAction::Invite(_)
                    | TeamAction::Join(_)
                    | TeamAction::Accept(_)
            )
        {
            p.notice(NO_TEAM_IN_JAIL);
            return;
        }
        if self.arena_called(id)
            && !matches!(action, TeamAction::Decline(_) | TeamAction::Toggle(_))
        {
            p.notice("arena_team_stays");
            return;
        }
        match action {
            TeamAction::Create if p.team.is_none() && !p.dead() => {
                self.clear_team_requests(id);
                let p = self.players.get_mut(&id).unwrap();
                (p.team, p.team_rules) = (Some(id), TeamRules::default());
                self.send_team(id);
            }
            TeamAction::Leave => self.leave_team(id, false),
            TeamAction::Dismiss if p.team == Some(id) => self.leave_team(id, true),
            TeamAction::Kick(member)
                if member != id
                    && p.team == Some(id)
                    && self
                        .players
                        .get(&member)
                        .is_some_and(|p| p.team == Some(id)) =>
            {
                self.leave_team(member, false);
            }
            TeamAction::Toggle(rule) if p.team == Some(id) => {
                let rules = &mut self.players.get_mut(&id).unwrap().team_rules;
                let enabled = match rule {
                    TeamRule::Recruiting => &mut rules.recruiting,
                    TeamRule::Silver => &mut rules.silver,
                    TeamRule::Items => &mut rules.items,
                };
                *enabled = !*enabled;
                if matches!(rule, TeamRule::Recruiting) && !*enabled {
                    self.clear_team_requests(id);
                }
                self.send_team(id);
            }
            TeamAction::Decline(from) => {
                if self
                    .players
                    .get(&from)
                    .is_some_and(|p| p.team_request.is_some_and(|(to, _)| to == id))
                {
                    self.clear_team_request(from);
                }
            }
            TeamAction::Invite(other) | TeamAction::Join(other) | TeamAction::Accept(other) => {
                let Some(q) = self.players.get(&other) else {
                    return;
                };
                if id == other || p.dead() || q.dead() || !p.heroes.contains(&other) {
                    return;
                }
                let (leader, member) = match action {
                    TeamAction::Invite(_) if p.team == Some(id) && q.team.is_none() => (id, other),
                    TeamAction::Join(_) if p.team.is_none() && q.team == Some(other) => (other, id),
                    TeamAction::Accept(_)
                        if q.team_request
                            .is_some_and(|(to, until)| to == id && self.now() < until) =>
                    {
                        match (p.team, q.team) {
                            (Some(leader), None) if leader == id => (id, other),
                            (None, Some(leader)) if leader == other => (other, id),
                            _ => return,
                        }
                    }
                    _ => return,
                };
                if !self.players[&leader].team_rules.recruiting
                    || self.team_members(leader).len() >= TEAM_SIZE
                {
                    p.notice(TEAM_FULL);
                    return;
                }
                if matches!(action, TeamAction::Accept(_)) {
                    self.clear_team_request(other);
                    self.clear_team_requests(member);
                    self.players.get_mut(&member).unwrap().team = Some(leader);
                    self.arena_team_changed(leader);
                    self.send_team(leader);
                } else {
                    let request = Down::TeamRequest {
                        from: id,
                        name: p.hero.name.clone(),
                        invite: leader == id,
                    };
                    self.clear_team_request(id);
                    self.players[&other].tell(request);
                    let until = self.now() + TEAM_REQUEST_MS;
                    self.players.get_mut(&id).unwrap().team_request = Some((other, until));
                }
            }
            _ => {}
        }
    }

    fn next_trade_revision(&mut self) -> u64 {
        self.trade_revision += 1;
        self.trade_revision
    }

    /// Ends hero `id`'s trade, if it has one, for both.
    fn cancel_trade(&mut self, id: u32) {
        let Some(trade) = self.players.get_mut(&id).and_then(|p| p.trade.take()) else {
            return;
        };
        self.players[&id].tell(Down::TradeClosed);
        if let Some(q) = self.players.get_mut(&trade.with) {
            q.trade = None;
            q.tell(Down::TradeClosed);
            q.notice(TRADE_CANCELLED);
        }
    }

    /// Both agreed: each gets the other's stacks where they first fit in its bag, if it has
    /// room once its own are gone.
    fn finish_trade(&mut self, a: u32, b: u32) {
        let give = |w: &World, id: u32| -> Option<Vec<(usize, net::Stack)>> {
            let p = &w.players[&id];
            let offered = &p.trade.as_ref()?.offered;
            offered
                .iter()
                .all(|&(slot, stack)| p.hero.bag.get(slot) == Some(&Some(stack)))
                .then(|| offered.clone())
        };
        let (Some(from_a), Some(from_b)) = (give(self, a), give(self, b)) else {
            self.cancel_trade(a);
            return;
        };
        let room =
            |w: &World, id: u32, gave: &[(usize, net::Stack)], got: &[(usize, net::Stack)]| {
                let taken: Vec<usize> = gave.iter().map(|&(slot, _)| slot).collect();
                let stacks: Vec<_> = got.iter().map(|&(_, stack)| stack.into()).collect();
                w.players[&id].inv().room_for(&taken, &stacks)
            };
        let (Some(to_a), Some(to_b)) = (
            room(self, a, &from_a, &from_b),
            room(self, b, &from_b, &from_a),
        ) else {
            self.players[&a].notice(TRADE_FULL);
            self.players[&b].notice(TRADE_FULL);
            self.cancel_trade(a);
            return;
        };
        let a_silver = self.players[&a].trade.as_ref().unwrap().silver;
        let b_silver = self.players[&b].trade.as_ref().unwrap().silver;
        let balance = |id, gives, gets| {
            self.players[&id]
                .hero
                .silver
                .checked_sub(gives)?
                .checked_add(gets)
        };
        let (Some(balance_a), Some(balance_b)) = (
            balance(a, a_silver, b_silver),
            balance(b, b_silver, a_silver),
        ) else {
            self.cancel_trade(a);
            return;
        };
        let transfer = |id,
                        silver,
                        gave: &[(usize, net::Stack)],
                        got: &[(usize, net::Stack)],
                        to: &[usize]| {
            let mut hero = self.players[&id].hero.clone();
            hero.silver = silver;
            for &(slot, _) in gave {
                hero.bag[slot] = None;
            }
            for (&cell, &(_, stack)) in to.iter().zip(got) {
                hero.bag[cell] = Some(stack);
            }
            hero
        };
        let hero_a = transfer(a, balance_a, &from_a, &from_b, &to_a);
        let hero_b = transfer(b, balance_b, &from_b, &from_a, &to_b);
        if !self.save_items(&[&hero_a, &hero_b]) {
            self.cancel_trade(a);
            return;
        }
        for (id, hero) in [(a, hero_a), (b, hero_b)] {
            self.set_items(id, hero);
            let p = self.players.get_mut(&id).unwrap();
            p.trade = None;
            p.tell(Down::TradeDone);
        }
        eprintln!(
            "{} and {} traded",
            self.players[&a].hero.name, self.players[&b].hero.name
        );
    }

    /// Hero `id` lives again where it stands.
    fn rise(&mut self, id: u32, now: f64) {
        let p = self.players.get_mut(&id).unwrap();
        (
            p.hero.died_at,
            p.hero.shackled_until,
            p.hero.protected_until,
        ) = (0, 0, now as u64 + PROTECTION_MS);
        let max = p.stats();
        (p.hero.hp, p.hero.mp) = (max.max_hp, max.max_mp);
        p.fight.status.reset();
        p.fight.xp_at = now;
        Self::save_player(&mut self.db, p);
        self.tell_near(id, Down::Revived(id));
        self.refresh_look(id);
        self.send_me(id);
    }

    /// Puts hero `id` in jail, alive.
    fn send_to_jail(&mut self, id: u32, now: f64) {
        let jail = jail();
        self.players[&id].tell(Down::Place {
            map: jail.map,
            cell: jail.at,
            scroll: false,
        });
        self.relocate(id, jail.map, jail.at);
        self.rise(id, now);
    }

    fn place_player(&mut self, id: u32, map: MapId, cell: net::Cell) -> &mut Player {
        let p = self.players.get_mut(&id).unwrap();
        if p.hero.cell != cell || p.hero.map != map {
            p.fight.status.defender_until = 0.0;
        }
        self.player_blocks
            .move_role(id, (p.hero.map, p.cell()), (map, IVec2::from_array(cell)));
        (p.hero.map, p.hero.cell, p.gesture, p.dirty) = (map, cell, 0, true);
        p
    }

    /// Twin City's revive point: where new heroes start, fallback revives land, and scrolls go.
    fn home(&self) -> data::Place {
        MapId::by_key("twin_city")
            .and_then(|tc| self.map_revives.get(&tc).copied().flatten())
            .expect("twin_city keeps a revive point")
    }

    /// Takes hero `id` off where it was and shows it the roles around `cell` of `map`, as if
    /// it had just come in.
    fn relocate(&mut self, id: u32, map: MapId, cell: net::Cell) {
        // Out of its match by a game master's hand.
        if self.players[&id].room().is_some()
            && self.players[&id].hero.map != map
            && map != arena::map()
        {
            self.drop_fighter(id);
        }
        self.cancel_trade(id);
        self.close_booth(id);
        self.close_booth_view(id);
        self.clear_marry_requests(id);
        self.clear_team_requests(id);
        self.cancel_pending(id);
        if map == jail().map {
            self.leave_team(id, false);
        }
        self.tell_watchers(id, Down::Gone(id));
        let old_map = self.players[&id].hero.map;
        if old_map != map {
            self.remove_steed(id, false);
        }
        let p = self.place_player(id, map, cell);
        let seen: Vec<u32> = p.heroes.drain().collect();
        p.monsters.clear();
        p.npcs.clear();
        p.ground.clear();
        p.steeds.clear();
        p.displaced_until = 0.0;
        if map.key() != "market" {
            p.market_from = None;
        }
        let p = self.players.get_mut(&id).unwrap();
        Self::close_npc(&self.npcs, p);
        p.tell(Down::Entered(map));
        let portals = Down::Portals(self.portals(map));
        self.players[&id].tell(portals);
        if self.players[&id].hero.role.commands() {
            let editable = self.editable(map);
            self.players[&id].tell(editable);
        }
        for q in seen {
            self.players.get_mut(&q).unwrap().heroes.remove(&id);
        }
        self.refresh(id);
    }

    fn add_npc(&mut self, npc: Npc) {
        self.npc_blocks.insert(npc.id, npc.map, npc.cell);
        self.npcs.insert(npc.id, npc);
    }

    fn nearest_walkable(&mut self, map: MapId, at: IVec2) -> Option<IVec2> {
        self.spiral_walkable(map, at, 3, false)
    }

    fn run_npc(&mut self, conn: u32, npc_id: u32, option: u8, input: &str) {
        let reply = self.npcs[&npc_id].talk(&self.players[&conn].hero, option, input);
        match reply {
            Reply::Show(dialog) => self.players[&conn].tell(Down::NpcDialog(dialog)),
            Reply::Close => {
                let p = self.players.get_mut(&conn).unwrap();
                Self::close_npc(&self.npcs, p);
            }
            Reply::OpenBank => {
                let p = &self.players[&conn];
                p.tell(Down::BankOpen(p.hero.bank.clone()));
            }
            Reply::OpenFace => {
                self.players[&conn].tell(Down::FaceOpen);
            }
            Reply::OpenBless => self.players[&conn].tell(Down::BlessOpen),
            Reply::OpenBooth => {
                self.open_booth_npc(conn, npc_id);
            }
            Reply::ChangeHair(hair) => self.change_hair(conn, npc_id, hair),
            Reply::Marriage(option) => self.handle_marriage(conn, npc_id, option),
            Reply::OpenShop => {
                let items = self.npcs[&npc_id].shop.clone();
                self.players[&conn].tell(Down::ShopOpen { npc: npc_id, items });
            }
            Reply::Promote { to, item } => self.promote(conn, npc_id, to, item),
            Reply::Join(sub) => self.join_subclass(conn, npc_id, sub),
            Reply::Teleport { map, cell, fare } => {
                let now = self.now();
                let p = &self.players[&conn];
                if p.dead() || p.shackled(now) || p.hero.silver < fare {
                    return;
                }
                let from = p.hero.map;
                let (map, cell) = if self.npcs[&npc_id].key == "market_controller" {
                    let back = p
                        .market_from
                        .and_then(|city| self.map_revives.get(&city).copied().flatten())
                        .unwrap_or_else(|| self.home());
                    (back.map, back.at)
                } else {
                    (map, cell)
                };
                let Some(to) = self.nearest_walkable(map, IVec2::from_array(cell)) else {
                    return;
                };
                let to = self.open_cell(conn, map, to, ARRIVAL);
                if fare > 0
                    && !self.edit_items(conn, |hero| {
                        hero.silver -= fare;
                        true
                    })
                {
                    return;
                }
                if map.key() == "market" && from.key() != "market" {
                    self.players.get_mut(&conn).unwrap().market_from = Some(from);
                }
                let to = to.to_array();
                self.players[&conn].tell(Down::Place {
                    map,
                    cell: to,
                    scroll: false,
                });
                self.relocate(conn, map, to);
            }
        }
    }

    fn join_subclass(&mut self, conn: u32, npc_id: u32, sub: &data::Subclass) {
        let p = &self.players[&conn];
        if p.dead() {
            return;
        }
        let mut s = p.hero.subclasses.clone();
        s.study -= sub.study_from(0).unwrap_or(0);
        s.joined.push(net::Subclass {
            key: sub.key.clone(),
            level: 1,
        });
        self.set_subclasses(conn, s);
        self.players[&conn].tell(Down::NpcDialog(net::NpcDialog {
            face: self.npcs[&npc_id].face,
            ..npc::joined(sub)
        }));
        self.tell_near(conn, Down::Rose(conn));
    }

    fn promote(&mut self, conn: u32, npc_id: u32, to: u8, item: Option<u32>) {
        let Some(rank) = data::get().profession(to) else {
            return;
        };
        if self.players[&conn].trade.is_some() {
            return;
        }
        let done = self.edit_items(conn, |hero| {
            if let Some(item) = item {
                let Some(slot) = hero
                    .bag
                    .iter_mut()
                    .find(|s| s.is_some_and(|[id, ..]| id == item))
                else {
                    return false;
                };
                *slot = slot
                    .filter(|&[_, amount, _]| amount > 1)
                    .map(|[id, amount, bless]| [id, amount - 1, bless]);
            }
            hero.profession = to;
            true
        });
        if !done {
            return;
        }
        let p = &self.players[&conn];
        p.tell(Down::Profession(to));
        p.tell(Down::NpcDialog(net::NpcDialog {
            face: self.npcs[&npc_id].face,
            ..npc::promoted(rank)
        }));
        self.tell_near(conn, Down::Rose(conn));
        self.send_me(conn);
    }

    fn change_hair(&mut self, conn: u32, npc_id: u32, hair: u32) {
        use rules::hero::Look;
        let p = &self.players[&conn];
        if p.dead()
            || !self
                .npcs
                .get(&npc_id)
                .is_some_and(|n| n.barber && n.in_view(p.hero.map, p.cell()))
            || !Look::valid_hair(hair)
        {
            return;
        }
        if Look::resolved_hair(p.hero.hair) != hair {
            if p.hero.silver < Look::HAIR_PRICE {
                p.notice(NO_SILVER);
                return;
            }
            if !self.edit_items(conn, |hero| {
                hero.silver -= Look::HAIR_PRICE;
                true
            }) {
                return;
            }
            self.players.get_mut(&conn).unwrap().hero.hair = hair;
            self.refresh_look(conn);
            self.players[&conn].tell(Down::HairChanged { id: conn, hair });
        }
        self.players[&conn].tell(Down::NpcDialog(net::NpcDialog {
            face: self.npcs[&npc_id].face,
            text: vec![net::Line::new("barber_done")],
            options: vec![net::DialogOption {
                id: npc::CLOSE_OPTION,
                text: net::Line::new("understood"),
            }],
            input: None,
        }));
    }

    fn clear_marry_requests(&mut self, id: u32) {
        self.clear_marry_request(id);
        let senders: Vec<u32> = self
            .players
            .iter_mut()
            .filter_map(|(&from, p)| {
                if p.marry_request.is_some_and(|(to, _, _)| to == id) {
                    p.marry_request = None;
                    Some(from)
                } else {
                    None
                }
            })
            .collect();
        if let Some(p) = self.players.get(&id) {
            for from in senders {
                p.tell(Down::MarryRequestGone(from));
            }
        }
    }

    fn clear_marry_request(&mut self, from: u32) {
        if let Some((to, _, _)) = self.players.get_mut(&from).unwrap().marry_request.take()
            && let Some(p) = self.players.get(&to)
        {
            p.tell(Down::MarryRequestGone(from));
        }
    }

    fn can_marry_pair(&self, a: u32, b: u32, npc_id: u32) -> bool {
        let Some(npc) = self.npcs.get(&npc_id).filter(|n| n.marry) else {
            return false;
        };
        let (Some(pa), Some(pb)) = (self.players.get(&a), self.players.get(&b)) else {
            return false;
        };
        a != b
            && !pa.dead()
            && !pb.dead()
            && pa.trade.is_none()
            && pb.trade.is_none()
            && npc.in_reach(pa.hero.map, pa.cell())
            && npc.in_reach(pb.hero.map, pb.cell())
            && pa.hero.level >= MARRY_LEVEL
            && pb.hero.level >= MARRY_LEVEL
            && pa.hero.spouse.is_none()
            && pb.hero.spouse.is_none()
            && (pa.hero.body <= 2) != (pb.hero.body <= 2)
    }

    fn handle_marriage(&mut self, conn: u32, npc_id: u32, option: u8) {
        use net::{Arg, DialogOption, Line};
        let Some(npc) = self.npcs.get(&npc_id).filter(|n| n.marry) else {
            return;
        };
        let (face, divorce_allowed) = (npc.face, npc.divorce);
        let p = &self.players[&conn];
        if p.dead() || !npc.in_view(p.hero.map, p.cell()) {
            return;
        }
        let show = |this: &Self, dlg: npc::DialogBuilder| {
            let mut dialog = dlg.build();
            dialog.face = face;
            this.players[&conn].tell(Down::NpcDialog(dialog));
        };
        match option {
            0 => {
                self.players
                    .get_mut(&conn)
                    .unwrap()
                    .marry_candidates
                    .clear();
                let mut dlg = npc::DialogBuilder::new();
                if let Some(spouse) = self.players[&conn].hero.spouse.clone() {
                    dlg = dlg.text(Line::new("marry_already").with(Arg::Name(spouse)));
                    if divorce_allowed {
                        dlg = dlg.option(OPT_DIVORCE_ASK, Line::new("divorce_ask"));
                    }
                    dlg = dlg.close(Line::new("marry_leave"));
                } else {
                    let welcome = if divorce_allowed {
                        Line::new("love_stone_welcome")
                            .with(Arg::Number(MARRY_LEVEL))
                            .with(Arg::Number(DIVORCE_METEORS))
                    } else {
                        Line::new("marry_welcome").with(Arg::Number(MARRY_LEVEL))
                    };
                    dlg = dlg
                        .text(welcome)
                        .option(OPT_MARRY_ASK, Line::new("marry_ask"))
                        .close(Line::new("marry_leave"));
                }
                show(self, dlg);
            }
            OPT_MARRY_ASK => {
                if let Some(spouse) = self.players[&conn].hero.spouse.clone() {
                    show(
                        self,
                        npc::DialogBuilder::new()
                            .text(Line::new("marry_already").with(Arg::Name(spouse)))
                            .close(Line::new("understood")),
                    );
                    return;
                }
                if self.players[&conn].hero.level < MARRY_LEVEL {
                    show(
                        self,
                        npc::DialogBuilder::new()
                            .text(Line::new("marry_level").with(Arg::Number(MARRY_LEVEL)))
                            .close(Line::new("understood")),
                    );
                    return;
                }
                let mut candidates: Vec<(u32, String)> = self
                    .players
                    .keys()
                    .copied()
                    .filter(|&other| self.can_marry_pair(conn, other, npc_id))
                    .map(|other| (other, self.players[&other].hero.name.clone()))
                    .collect();
                candidates.sort_by(|a, b| a.1.cmp(&b.1));
                candidates.truncate(MAX_MARRY_CANDIDATES);
                let ids: Vec<u32> = candidates.iter().map(|(id, _)| *id).collect();
                self.players.get_mut(&conn).unwrap().marry_candidates = ids;
                if candidates.is_empty() {
                    show(
                        self,
                        npc::DialogBuilder::new()
                            .text(Line::new("marry_none_near"))
                            .close(Line::new("understood")),
                    );
                    return;
                }
                let mut dlg = npc::DialogBuilder::new().text(Line::new("marry_pick"));
                for (i, (_, name)) in candidates.into_iter().enumerate() {
                    dlg = dlg.option(
                        OPT_CANDIDATE_BASE + i as u8,
                        Line::new("marry_candidate").with(Arg::Name(name)),
                    );
                }
                show(self, dlg.close(Line::new("marry_leave")));
            }
            opt if (OPT_CANDIDATE_BASE..OPT_CANDIDATE_BASE + MAX_MARRY_CANDIDATES as u8)
                .contains(&opt) =>
            {
                let idx = usize::from(opt - OPT_CANDIDATE_BASE);
                let Some(target) = self.players[&conn].marry_candidates.get(idx).copied() else {
                    return;
                };
                self.players
                    .get_mut(&conn)
                    .unwrap()
                    .marry_candidates
                    .clear();
                if !self.can_marry_pair(conn, target, npc_id) {
                    show(
                        self,
                        npc::DialogBuilder::new()
                            .text(Line::new("marry_failed"))
                            .close(Line::new("understood")),
                    );
                    return;
                }
                self.clear_marry_request(conn);
                let until = self.now() + MARRY_REQUEST_MS;
                let (from_name, target_name) = (
                    self.players[&conn].hero.name.clone(),
                    self.players[&target].hero.name.clone(),
                );
                self.players.get_mut(&conn).unwrap().marry_request = Some((target, npc_id, until));
                self.players[&target].tell(Down::MarryRequest {
                    from: conn,
                    name: from_name,
                });
                show(
                    self,
                    npc::DialogBuilder::new()
                        .text(Line::new("marry_sent").with(Arg::Name(target_name)))
                        .close(Line::new("understood")),
                );
            }
            OPT_DIVORCE_ASK if divorce_allowed => {
                let Some(spouse) = self.players[&conn].hero.spouse.clone() else {
                    return;
                };
                show(
                    self,
                    npc::DialogBuilder::new()
                        .text(
                            Line::new("divorce_confirm")
                                .with(Arg::Name(spouse))
                                .with(Arg::Number(DIVORCE_METEORS)),
                        )
                        .option(OPT_DIVORCE_YES, Line::new("divorce_yes"))
                        .close(Line::new("divorce_no")),
                );
            }
            OPT_DIVORCE_YES if divorce_allowed => {
                if self.players[&conn].trade.is_some() {
                    return;
                }
                let Some(ex_name) = self.players[&conn].hero.spouse.clone() else {
                    return;
                };
                let mut hero = self.players[&conn].hero.clone();
                if !take_items(&mut hero.bag, METEOR_ID, DIVORCE_METEORS) {
                    show(
                        self,
                        npc::DialogBuilder::new()
                            .text(Line::new("divorce_meteors").with(Arg::Number(DIVORCE_METEORS)))
                            .close(Line::new("understood")),
                    );
                    return;
                }
                hero.spouse = None;
                let ex_conn = self
                    .players
                    .iter()
                    .find(|(_, q)| q.hero.name.eq_ignore_ascii_case(&ex_name))
                    .map(|(&id, _)| id);
                let saved = if let Some(ex_id) = ex_conn {
                    let mut ex_hero = self.players[&ex_id].hero.clone();
                    ex_hero.spouse = None;
                    let ok = self.save_items(&[&hero, &ex_hero]);
                    if ok {
                        let ex = self.players.get_mut(&ex_id).unwrap();
                        (ex.hero.spouse, ex.dirty) = (None, false);
                    }
                    ok
                } else {
                    match self.db.save_divorce(&hero, &ex_name) {
                        Ok(()) => true,
                        Err(e) => {
                            eprintln!("saving divorce: {e:#}");
                            false
                        }
                    }
                };
                if !saved {
                    return;
                }
                let my_name = hero.name.clone();
                self.set_items(conn, hero);
                self.tell_near(
                    conn,
                    Down::Spouse {
                        id: conn,
                        spouse: None,
                    },
                );
                if let Some(ex_id) = ex_conn {
                    self.tell_near(
                        ex_id,
                        Down::Spouse {
                            id: ex_id,
                            spouse: None,
                        },
                    );
                    self.players[&ex_id].tell(Down::Notice(
                        Line::new("divorce_told").with(Arg::Name(my_name)),
                    ));
                }
                self.players[&conn].tell(Down::NpcDialog(net::NpcDialog {
                    face,
                    text: vec![Line::new("divorce_done")],
                    options: vec![DialogOption {
                        id: npc::CLOSE_OPTION,
                        text: Line::new("understood"),
                    }],
                    input: None,
                }));
            }
            _ => {}
        }
    }

    fn handle_marry_reply(&mut self, conn: u32, from: u32, accept: bool) {
        use net::{Arg, Line};
        let Some((to, npc_id, until)) = self.players.get(&from).and_then(|p| p.marry_request)
        else {
            return;
        };
        if to != conn {
            return;
        }
        self.clear_marry_request(from);
        let now = self.now();
        if !accept {
            if now < until {
                let name = self.players[&conn].hero.name.clone();
                self.players[&from].tell(Down::Notice(
                    Line::new("marry_declined").with(Arg::Name(name)),
                ));
            }
            return;
        }
        if now >= until || !self.can_marry_pair(from, conn, npc_id) {
            let line = Line::new("marry_failed");
            self.players[&from].tell(Down::Notice(line.clone()));
            self.players[&conn].tell(Down::Notice(line));
            return;
        }
        let mut a = self.players[&from].hero.clone();
        let mut b = self.players[&conn].hero.clone();
        let (a_name, b_name) = (a.name.clone(), b.name.clone());
        a.spouse = Some(b_name.clone());
        b.spouse = Some(a_name.clone());
        if !self.save_items(&[&a, &b]) {
            return;
        }
        let pa = self.players.get_mut(&from).unwrap();
        (pa.hero.spouse, pa.dirty) = (Some(b_name.clone()), false);
        Self::close_npc(&self.npcs, pa);
        let pb = self.players.get_mut(&conn).unwrap();
        (pb.hero.spouse, pb.dirty) = (Some(a_name.clone()), false);
        Self::close_npc(&self.npcs, pb);
        self.clear_marry_requests(from);
        self.clear_marry_requests(conn);
        self.tell_near(
            from,
            Down::Spouse {
                id: from,
                spouse: Some(b_name.clone()),
            },
        );
        self.tell_near(
            conn,
            Down::Spouse {
                id: conn,
                spouse: Some(a_name.clone()),
            },
        );
        let note = Down::Notice(
            Line::new("marry_done")
                .with(Arg::Name(a_name))
                .with(Arg::Name(b_name)),
        );
        for p in self.players.values() {
            p.tell(note.clone());
        }
    }

    fn shop_buy(&mut self, conn: u32, npc_id: u32, type_id: u32) {
        let Some(npc) = self.npcs.get(&npc_id) else {
            return;
        };
        let p = &self.players[&conn];
        if p.dead() || !npc.in_view(p.hero.map, p.cell()) || !npc.shop.contains(&type_id) {
            return;
        }
        let Some(price) = data::get()
            .item(type_id)
            .map(|i| i.price)
            .filter(|&pr| pr > 0)
        else {
            return;
        };
        if p.hero.silver < price {
            p.notice(NO_SILVER);
            return;
        }
        let Some(slot) = p.inv().free_spot(type_id) else {
            p.notice(BAG_FULL);
            return;
        };
        let amount = rules::gear::bundle(type_id);
        self.edit_items(conn, |hero| {
            hero.silver -= price;
            hero.bag[slot] = Some([type_id, amount, 0]);
            true
        });
    }

    fn shop_sell(&mut self, conn: u32, npc_id: u32, slot: usize) {
        let Some(npc) = self.npcs.get(&npc_id) else {
            return;
        };
        let p = &self.players[&conn];
        if p.dead()
            || p.trade.is_some()
            || npc.shop.is_empty()
            || !npc.in_view(p.hero.map, p.cell())
        {
            return;
        }
        let Some(stack @ [type_id, ..]) = p.hero.bag.get(slot).and_then(|s| *s) else {
            return;
        };
        if rules::gear::is_bound(stack) {
            return;
        }
        let price = data::get().item(type_id).map_or(0, |i| i.price) / 3;
        self.edit_items(conn, |hero| {
            hero.bag[slot] = None;
            hero.silver = hero.silver.saturating_add(price);
            true
        });
    }

    fn handle(&mut self, conn: u32, msg: Up) {
        if !self.players.contains_key(&conn) {
            return;
        }
        match msg {
            Up::Login { .. } | Up::Enter { .. } | Up::Create { .. } | Up::SwapPlatforms(..) => {}
            Up::Ping => self.players[&conn].tell(Down::Pong),
            Up::Move { cell, step } => {
                let now = self.now();
                let p = &self.players[&conn];
                if now < p.displaced_until {
                    return;
                }
                let (map, from) = (p.hero.map, p.cell());
                let to = IVec2::from_array(cell);
                let d = far(from, to);
                let st = &p.fight.status;
                let haste = if st.hasted(now) {
                    f64::from(st.haste_scale.max(1.0))
                } else {
                    1.0
                };
                let worn = p.worn_inv();
                let mount_speed = if st.mounted {
                    f64::from(worn.mount_speed(&p.hero.subclasses))
                } else {
                    1.0
                };
                // A steed jumps no faster than its rider.
                // The tree's pace and a slow are to steps, not jumps.
                let pace = p.hero.tree.pace(worn.worn_items()) * st.slow(now);
                // Allow two cell crossings to arrive together.
                let limit = if p.dead() {
                    2.0 * GHOST_CELL_MS
                } else {
                    MOVE_SAVINGS_MS
                };
                let savings = (p.move_savings + now - p.moved_at).min(limit);
                let cell_ms = match step {
                    _ if p.dead() => GHOST_CELL_MS,
                    net::Step::Charge => {
                        RUN_CELL_MS
                            / f64::from(rules::gear::CHARGE_PACE)
                            / haste.max(mount_speed)
                            / pace
                    }
                    _ => RUN_CELL_MS / haste.max(mount_speed) / pace,
                };
                let (cost, walk) = match step {
                    _ if p.speed_preview && !p.dead() => (0.0, rules::geo::Walk::default()),
                    net::Step::Jump if !p.dead() => (JUMP_MS / haste, rules::geo::Walk::default()),
                    _ => p.walk.step(from, to, cell_ms),
                };
                let shackled = p.shackled(now) || st.stunned(now);
                // The client learns its steed is winded a round trip late: charge on for a second.
                let balked = match step {
                    _ if p.dead() => {
                        step != net::Step::Walk || now < p.hero.died_at as f64 + GHOST_MS
                    }
                    net::Step::Charge => {
                        !st.mounted || st.winded && now - p.fight.winded_at >= 1000.0
                    }
                    _ => false,
                };
                // A shackled soul can't move (`StatusTips.ini`).
                if !self.can_move(map, from, to, step) || savings < cost || shackled || balked {
                    let p = self.players.get_mut(&conn).unwrap();
                    (p.moved_at, p.move_savings) = (now, savings);
                    self.players[&conn].tell(Down::Place {
                        map,
                        cell: from.to_array(),
                        scroll: false,
                    });
                    return;
                }
                let p = self.place_player(conn, map, cell);
                p.walk = walk;
                p.jump = (step == net::Step::Jump).then(|| {
                    let frame =
                        rules::geo::jump_frame_ms(JUMP_FRAME_MS, rules::geo::pixels(from, to));
                    let air = f64::from(rules::geo::JUMP_FRAMES * frame) / haste;
                    (from, to, now + air + AIR_SLACK_MS)
                });
                // A step back is given back, but never past what may be saved.
                (p.moved_at, p.move_savings) = (now, (savings - cost).min(limit));
                if step == net::Step::Charge {
                    p.fight
                        .spend_vigor(d as u32 * rules::gear::CHARGE_VIGOR, now);
                }
                self.cancel_trade_if_far(conn, to);
                self.close_booth(conn);
                if let Some(owner) = self.players[&conn].viewing_booth {
                    let too_far = self
                        .players
                        .get(&owner)
                        .and_then(|o| o.booth.as_ref())
                        .and_then(|b| self.npcs.get(&b.npc))
                        .is_none_or(|n| far(to, n.cell) > VIEW);
                    if too_far {
                        self.close_booth_view(conn);
                    }
                }
                self.tell_watchers(
                    conn,
                    Down::Moved {
                        id: conn,
                        cell,
                        step,
                    },
                );
                self.refresh(conn);
            }
            Up::CutJump(cell) => {
                let now = self.now();
                let p = &self.players[&conn];
                let (map, at) = (p.hero.map, IVec2::from_array(cell));
                let over = p.jump.is_some_and(|(from, to, lands)| {
                    let (way, off) = ((to - from).as_vec2(), (at - from).as_vec2());
                    let along = (off.dot(way) / way.length_squared()).clamp(0.0, 1.0);
                    p.cell() == to && now < lands && off.distance(way * along) <= 1.0
                });
                if !over
                    || p.dead()
                    || now < p.displaced_until
                    || p.shackled(now)
                    || p.fight.status.stunned(now)
                    || !self.walkable(map, at)
                {
                    return;
                }
                self.place_player(conn, map, cell).jump = None;
                self.tell_watchers(conn, Down::JumpCut { id: conn, cell });
                self.refresh(conn);
            }
            Up::Portal { map, cell } => {
                // The client goes through within a cell of a portal, before telling of its
                // last step, and lands on the nearest walkable cell to where it leads.
                let (from, at) = (self.players[&conn].hero.map, self.players[&conn].cell());
                let to = IVec2::from_array(cell);
                let through = self.exits.get(&from).is_some_and(|exits| {
                    exits.iter().any(|e| {
                        e.to == map
                            && far(at, IVec2::from_array(e.at)) <= LANDING
                            && far(to, IVec2::from_array(e.land)) <= LANDING
                    })
                });
                if !through || self.players[&conn].shackled(self.now()) || !self.walkable(map, to) {
                    self.restore_place(conn);
                    return;
                }
                self.relocate(conn, map, cell);
            }
            Up::Swing {
                target,
                action,
                guards,
            } => {
                self.close_booth(conn);
                let f = &mut self.players.get_mut(&conn).unwrap().fight;
                f.guards = guards;
                self.swing(conn, target, action);
            }
            Up::Cast {
                skill,
                aim,
                from,
                guards,
            } => {
                self.close_booth(conn);
                let f = &mut self.players.get_mut(&conn).unwrap().fight;
                f.guards = guards;
                self.cast(conn, skill, aim, from);
            }
            Up::Dismount { facing } => self.get_off(conn, facing),
            Up::Command(command) => self.command(conn, command),
            Up::Swap { from, to } => self.swap(conn, from, to),
            Up::PlaceGear { spot, pos } => self.place_gear(conn, spot, pos),
            Up::Use(spot) => self.use_item(conn, spot),
            Up::WearAlt(on) => self.wear_alt(conn, on),
            Up::Tidy => self.tidy(conn),
            Up::PkMode(mode) => {
                let p = self.players.get_mut(&conn).unwrap();
                p.hero.pk_mode = mode;
                p.dirty = true;
            }
            Up::Subclass(act) => self.subclass(conn, act),
            Up::Tree(act) => self.tree(conn, act),
            Up::Gesture(action) => {
                let now = self.now();
                let p = self.players.get_mut(&conn).unwrap();
                // A subclass's dance is its own while it may do it.
                let dance = data::get()
                    .subclasses
                    .iter()
                    .flat_map(|s| &s.dances)
                    .any(|d| d.action == action);
                if (p.fight.status.mounted && action != 0 && action != rules::hero::SIT)
                    || (p.fight.status.vortex(now) && action != 0)
                    || (dance && !p.hero.subclasses.dances().any(|d| d.action == action))
                {
                    return;
                }
                p.gesture = action;
                self.tell_watchers(conn, Down::Gestured { id: conn, action });
            }
            Up::Say { channel, to, body } => {
                let body: String = body
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(net::SAY_LIMIT)
                    .collect();
                if body.trim().is_empty() {
                    return;
                }
                let to: String = to.chars().filter(|c| !c.is_control()).take(32).collect();
                let p = &self.players[&conn];
                let channel = match channel {
                    net::TALK_CHAT | net::GHOST_CHAT if p.dead() && to.is_empty() => {
                        net::GHOST_CHAT
                    }
                    _ if p.dead() => return,
                    net::GHOST_CHAT if !p.dead() => return,
                    _ => channel,
                };
                let said = Down::Said {
                    channel,
                    from: p.hero.name.clone(),
                    to: to.clone(),
                    body,
                };
                match channel {
                    net::TALK_CHAT => self.tell_watchers(conn, said),
                    net::GHOST_CHAT => {
                        for id in &p.heroes {
                            let q = &self.players[id];
                            if q.dead()
                                || matches!(
                                    data::get().class(q.hero.profession).key.as_str(),
                                    "taoist" | "monk"
                                )
                            {
                                q.tell(said.clone());
                            }
                        }
                    }
                    net::WHISPER_CHAT => {
                        if let Some((&q_id, q)) = self
                            .players
                            .iter()
                            .find(|&(id, q)| *id != conn && q.hero.name.eq_ignore_ascii_case(&to))
                        {
                            let mut said = said;
                            if let Down::Said { ref mut to, .. } = said {
                                *to = q.hero.name.clone();
                            }
                            q.tell(said);
                            q.tell(Down::WhisperDetails(self.whisper_details(conn)));
                            p.tell(Down::WhisperDetails(self.whisper_details(q_id)));
                        } else {
                            p.tell(Down::WhisperDetails(Self::offline_whisper_details(
                                to.clone(),
                            )));
                            p.tell(Down::Notice(
                                net::Line::new("whisper_offline").with(net::Arg::Name(to)),
                            ));
                        }
                    }
                    net::WORLD_CHAT => {
                        for (_, q) in self.players.iter().filter(|(q, _)| **q != conn) {
                            q.tell(said.clone());
                        }
                    }
                    net::TEAM_CHAT => {
                        if let Some(leader) = p.team {
                            for id in self
                                .team_members(leader)
                                .into_iter()
                                .filter(|&id| id != conn)
                            {
                                self.players[&id].tell(said.clone());
                            }
                        }
                    }
                    _ => {}
                }
            }
            Up::WhisperDetails { name } => {
                if let Some((&q_id, _)) = self
                    .players
                    .iter()
                    .find(|&(id, q)| *id != conn && q.hero.name.eq_ignore_ascii_case(&name))
                {
                    self.players[&conn].tell(Down::WhisperDetails(self.whisper_details(q_id)));
                } else {
                    self.players[&conn]
                        .tell(Down::WhisperDetails(Self::offline_whisper_details(name)));
                }
            }
            Up::Broadcast(act) => self.handle_broadcast(conn, act),
            Up::NpcTalk(npc_id) => {
                let Some(npc) = self.npcs.get(&npc_id) else {
                    return;
                };
                let p = &self.players[&conn];
                if p.dead() || !npc.in_reach(p.hero.map, p.cell()) {
                    return;
                }
                if npc.booth.is_some() {
                    self.open_booth_npc(conn, npc_id);
                    return;
                }
                if p.talking_npc != Some(npc_id)
                    && p.talking_npc
                        .and_then(|id| self.npcs.get(&id))
                        .is_some_and(|n| n.bank)
                {
                    p.tell(Down::ShopClose);
                }
                let toward = p.cell().to_array();
                for viewer in self.players.values_mut() {
                    if viewer.npcs.contains(&npc_id) {
                        viewer.tell(Down::NpcGreet { id: npc_id, toward });
                    }
                }
                self.players.get_mut(&conn).unwrap().talking_npc = Some(npc_id);
                self.run_npc(conn, npc_id, 0, "");
            }
            Up::NpcReply { option, input } => {
                let p = &self.players[&conn];
                let Some(npc_id) = p.talking_npc else { return };
                let Some(npc) = self.npcs.get(&npc_id) else {
                    self.players.get_mut(&conn).unwrap().talking_npc = None;
                    return;
                };
                if p.dead() || !npc.in_view(p.hero.map, p.cell()) {
                    let p = self.players.get_mut(&conn).unwrap();
                    Self::close_npc(&self.npcs, p);
                    return;
                }
                let clean: String = input
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(256)
                    .collect();
                self.run_npc(conn, npc_id, option, &clean);
            }
            Up::Donate(amount) => self.donate(conn, amount),
            Up::Gift { to, slot } => self.give(conn, to, slot),
            Up::GiftRanks(present) => self.players[&conn].tell(Down::GiftRanks {
                present,
                top: self.gifts.top(present),
            }),
            Up::Bank(action) => {
                let p = &self.players[&conn];
                let at_bank = p
                    .talking_npc
                    .and_then(|id| self.npcs.get(&id))
                    .is_some_and(|n| n.bank && n.in_view(p.hero.map, p.cell()));
                if p.dead()
                    || p.trade.is_some()
                    || (!at_bank && p.booth.is_none())
                    || p.bank_action_locked(&action)
                {
                    // The client has shown it done.
                    p.inventory();
                    p.tell(Down::BankUpdate(p.hero.bank.clone()));
                    return;
                }
                if matches!(action, net::BankAction::Buy { .. })
                    && p.hero.silver < net::TAB_PRICE
                    && p.hero.bank.silver < net::TAB_PRICE
                {
                    p.notice(NO_SILVER);
                    return;
                }
                let done = self.edit_items(conn, |hero| bank_action(hero, action));
                let p = &self.players[&conn];
                if !done {
                    p.inventory();
                }
                p.tell(Down::BankUpdate(p.hero.bank.clone()));
            }
            Up::Booth(action) => self.booth_action(conn, action),
            Up::MarryReply { from, accept } => self.handle_marry_reply(conn, from, accept),
            Up::SetFace(face) => {
                let p = &self.players[&conn];
                if p.dead()
                    || !p
                        .talking_npc
                        .and_then(|id| self.npcs.get(&id))
                        .is_some_and(|n| n.beautician && n.in_view(p.hero.map, p.cell()))
                    || !rules::hero::Look::valid_face(p.hero.body, face)
                {
                    return;
                }
                if rules::hero::Look::resolved_face(p.hero.body, p.hero.face) == face {
                    return;
                }
                if p.hero.silver < rules::hero::Look::FACE_PRICE {
                    p.notice(NO_SILVER);
                    return;
                }
                if !self.edit_items(conn, |hero| {
                    hero.silver -= rules::hero::Look::FACE_PRICE;
                    true
                }) {
                    return;
                }
                let p = self.players.get_mut(&conn).unwrap();
                p.hero.face = face;
                let team = p.team;
                self.tell_near(conn, Down::FaceChanged { id: conn, face });
                if let Some(leader) = team {
                    self.send_team(leader);
                }
            }
            Up::Bless { slot, stack } => {
                let p = &self.players[&conn];
                if p.dead()
                    || p.trade.is_some()
                    || p.booth.is_some()
                    || !p
                        .talking_npc
                        .and_then(|id| self.npcs.get(&id))
                        .is_some_and(|n| n.blesses && n.in_view(p.hero.map, p.cell()))
                {
                    return;
                }
                let gem = data::get().items["super_tortoise_gem"];
                if self.edit_items(conn, |hero| bless(hero, slot, stack, gem)) {
                    self.players[&conn].tell(Down::Blessed);
                }
            }
            Up::ShopBuy {
                npc: npc_id,
                item: type_id,
            } => self.shop_buy(conn, npc_id, type_id),
            Up::ShopSell { npc: npc_id, slot } => self.shop_sell(conn, npc_id, slot),
            Up::Revive => {
                let now = self.now();
                let p = &self.players[&conn];
                if !p.dead()
                    || p.bout.is_some()
                    || now < (p.hero.died_at + u64::from(net::REVIVE_MS)) as f64
                {
                    return;
                }
                if p.shackled(now) {
                    p.notice(CANT_REVIVE);
                    return;
                }
                let fallback = self.home();
                let rise = self
                    .map_revives
                    .get(&p.hero.map)
                    .copied()
                    .flatten()
                    .unwrap_or(fallback);
                let rise = if self.walkable(rise.map, IVec2::from_array(rise.at)) {
                    rise
                } else {
                    fallback
                };
                let at = IVec2::from_array(rise.at);
                let (map, to) = (
                    rise.map,
                    self.open_cell(conn, rise.map, at, ARRIVAL).to_array(),
                );
                self.players[&conn].tell(Down::Place {
                    map,
                    cell: to,
                    scroll: false,
                });
                self.relocate(conn, map, to);
                self.rise(conn, now);
            }
            Up::ViewEquip { hero } => {
                use rules::gear::Gear;
                let now = self.now();
                let (p, Some(q)) = (&self.players[&conn], self.players.get(&hero)) else {
                    return;
                };
                if hero == conn {
                    return;
                }
                if now < q.fight.status.invisible_until {
                    p.notice("cannot_view_equip");
                    return;
                }
                let inv = rules::gear::Inventory::from_stacks(
                    &[],
                    &q.hero.worn,
                    &q.hero.alt,
                    q.hero.alt_on,
                );
                let hands_alt = q.hero.alt_on
                    && (q
                        .hero
                        .alt
                        .get(Gear::Right as usize)
                        .and_then(|s| *s)
                        .is_some()
                        || q.hero
                            .alt
                            .get(Gear::Left as usize)
                            .and_then(|s| *s)
                            .is_some());
                let mut worn = Vec::with_capacity(net::WORN_SLOTS);
                let mut worn_pos = Vec::with_capacity(net::WORN_SLOTS);
                for g in Gear::ALL {
                    let i = g as usize;
                    let use_alt = if matches!(g, Gear::Right | Gear::Left) {
                        hands_alt
                    } else {
                        q.hero.alt_on && q.hero.alt.get(i).and_then(|s| *s).is_some()
                    };
                    worn.push(inv.wearing(g).map(Into::into));
                    let pos = if use_alt {
                        q.hero.alt_pos.get(i)
                    } else {
                        q.hero.worn_pos.get(i)
                    };
                    worn_pos.push(pos.copied().unwrap_or([0, 0]));
                }
                p.tell(Down::PeerEquip(net::PeerEquip {
                    id: hero,
                    name: q.hero.name.clone(),
                    profession: q.hero.profession,
                    level: q.hero.level,
                    body: q.hero.body,
                    face: q.hero.face,
                    hair: q.hero.hair,
                    spouse: q.hero.spouse.clone(),
                    donated: q.hero.donated,
                    worn,
                    worn_pos,
                }));
            }
            Up::TradeAsk { hero } => {
                let (p, Some(q)) = (&self.players[&conn], self.players.get(&hero)) else {
                    return;
                };
                if p.trade.is_some() || p.booth.is_some() || p.bout.is_some() {
                    p.notice(TRADE_BUSY);
                    return;
                }
                if hero == conn || p.dead() || q.dead() || q.hero.map != p.hero.map {
                    return;
                }
                if q.trade.is_some() || q.booth.is_some() {
                    p.notice("trade_other_busy");
                    return;
                }
                if far(q.cell(), p.cell()) > TRADE_REACH {
                    p.notice("trade_far");
                    return;
                }
                if q.asked != Some(conn) {
                    p.notice("trade_sent");
                    self.players.get_mut(&conn).unwrap().asked = Some(hero);
                    self.players[&hero].tell(Down::TradeAsked(conn));
                    return;
                }
                let revision = self.next_trade_revision();
                for (a, b) in [(conn, hero), (hero, conn)] {
                    let other = &self.players[&b];
                    let open = Down::TradeOpen {
                        name: other.hero.name.clone(),
                        level: other.hero.level,
                        revision,
                    };
                    let p = self.players.get_mut(&a).unwrap();
                    (p.asked, p.trade) = (
                        None,
                        Some(Trade {
                            with: b,
                            offered: Vec::new(),
                            cells: Vec::new(),
                            agreed: false,
                            silver: 0,
                            revision,
                        }),
                    );
                    p.tell(open);
                }
            }
            Up::TradeOffer { slot, cell } => {
                let p = &self.players[&conn];
                let Some(trade) = &p.trade else { return };
                let Some(&Some(stack)) = p.hero.bag.get(slot) else {
                    return;
                };
                let placed = trade.offered.iter().map(|&(_, stack)| stack[0]);
                let placed = trade.cells.iter().copied().zip(placed);
                let (columns, rows) = (net::TRADE_COLUMNS, net::TRADE_ROWS);
                if rules::gear::is_bound(stack)
                    || p.is_offered(slot)
                    || !rules::gear::fits(placed, cell, stack[0], columns, rows)
                {
                    return;
                }
                let with = trade.with;
                let revision = self.next_trade_revision();
                for (id, mine) in [(conn, true), (with, false)] {
                    let p = self.players.get_mut(&id).unwrap();
                    let trade = p.trade.as_mut().unwrap();
                    if mine {
                        trade.offered.push((slot, stack));
                        trade.cells.push(cell);
                    }
                    (trade.agreed, trade.revision) = (false, revision);
                    p.tell(Down::TradeOffered {
                        slot: mine.then_some(slot),
                        cell,
                        stack,
                        revision,
                    });
                }
            }
            Up::TradeSilver(amount) => {
                let p = &self.players[&conn];
                let Some(trade) = &p.trade else { return };
                let amount = if amount > p.hero.silver {
                    p.notice(NO_SILVER);
                    trade.silver
                } else {
                    amount
                };
                let changed = amount != trade.silver;
                let with = trade.with;
                let revision = if changed {
                    self.next_trade_revision()
                } else {
                    trade.revision
                };
                for (id, mine) in [(conn, true), (with, false)] {
                    let p = self.players.get_mut(&id).unwrap();
                    let trade = p.trade.as_mut().unwrap();
                    if mine {
                        trade.silver = amount;
                    }
                    if changed {
                        (trade.agreed, trade.revision) = (false, revision);
                    }
                    if changed || mine {
                        p.tell(Down::TradeSilver {
                            mine,
                            amount,
                            revision,
                        });
                    }
                }
            }
            Up::Team(action) => self.team_action(conn, action),
            Up::Arena(act) => self.arena_act(conn, act),
            Up::TradeAgree(revision) => {
                let p = &self.players[&conn];
                let Some(trade) = &p.trade else { return };
                let with = trade.with;
                if revision != trade.revision || far(p.cell(), self.players[&with].cell()) > VIEW {
                    return;
                }
                let p = self.players.get_mut(&conn).unwrap();
                p.trade.as_mut().unwrap().agreed = true;
                p.tell(Down::TradeAgreed { mine: true });
                self.players[&with].tell(Down::TradeAgreed { mine: false });
                if self.players[&with].trade.as_ref().is_some_and(|t| t.agreed) {
                    self.finish_trade(conn, with);
                }
            }
            Up::TradeCancel => self.cancel_trade(conn),
            Up::Drop { slot, near } => self.drop_item(conn, slot, IVec2::from_array(near)),
            Up::PickUp(id) => self.pick_up(conn, id),
        }
    }
}

/// What a hero does with its own things, and what a game master may make so.
impl World {
    /// Moves a thing between bag and body, if the body may wear it and no trade holds it.
    fn swap(&mut self, id: u32, from: net::Spot, to: net::Spot) {
        let p = &self.players[&id];
        let mut inv = p.inv();
        if p.dead()
            || p.spot_offered(from)
            || p.spot_offered(to)
            || !inv.swap(p.profession(), p.hero.level, p.hero.body, from, to)
        {
            p.inventory();
            return;
        }
        self.dressed(id, &inv);
    }

    fn sync_gear_pos(&mut self, id: u32, inv: &rules::gear::Inventory) {
        let p = self.players.get_mut(&id).unwrap();
        p.hero.worn_pos.resize(net::WORN_SLOTS, [0, 0]);
        p.hero.alt_pos.resize(net::WORN_SLOTS, [0, 0]);
        for gear in rules::gear::Gear::ALL {
            let i = gear as usize;
            let old_worn = p.hero.worn.get(i).copied().flatten().map(|s| s[0]);
            let new_worn = inv.worn[i].map(|s| s.id);
            if new_worn != old_worn {
                p.hero.worn_pos[i] = new_worn
                    .map(|item_id| rules::gear::default_gear_pos(gear, item_id))
                    .unwrap_or([0, 0]);
            }
            let old_alt = p.hero.alt.get(i).copied().flatten().map(|s| s[0]);
            let new_alt = inv.alt[i].map(|s| s.id);
            if new_alt != old_alt {
                p.hero.alt_pos[i] = new_alt
                    .map(|item_id| rules::gear::default_gear_pos(gear, item_id))
                    .unwrap_or([0, 0]);
            }
        }
    }

    fn place_gear(&mut self, id: u32, spot: net::Spot, pos: [u8; 2]) {
        let p = self.players.get_mut(&id).unwrap();
        if p.dead() || p.spot_offered(spot) {
            p.inventory();
            return;
        }
        let Some((gear, stack, slot_pos)) = (match spot {
            net::Spot::Worn(gear) => {
                let i = gear as usize;
                p.hero.worn_pos.resize(net::WORN_SLOTS, [0, 0]);
                p.hero
                    .worn
                    .get(i)
                    .copied()
                    .flatten()
                    .map(|s| (gear, s, &mut p.hero.worn_pos[i]))
            }
            net::Spot::Alt(gear) => {
                let i = gear as usize;
                p.hero.alt_pos.resize(net::WORN_SLOTS, [0, 0]);
                p.hero
                    .alt
                    .get(i)
                    .copied()
                    .flatten()
                    .map(|s| (gear, s, &mut p.hero.alt_pos[i]))
            }
            net::Spot::Bag(_) => None,
        }) else {
            return;
        };
        *slot_pos = rules::gear::clamp_gear_pos(gear, stack[0], pos);
        p.dirty = true;
        p.inventory();
    }

    fn tidy(&mut self, id: u32) {
        let p = &self.players[&id];
        let mut inv = p.inv();
        if p.dead() || (0..inv.bag.len()).any(|slot| p.is_offered(slot)) || !inv.tidy() {
            p.inventory();
            return;
        }
        self.dressed(id, &inv);
    }

    fn wear_alt(&mut self, id: u32, on: bool) {
        let p = &self.players[&id];
        let mut inv = p.inv();
        if p.dead() {
            p.inventory();
            return;
        }
        inv.alt_on = on;
        self.dressed(id, &inv);
    }

    /// Drinks a potion, or puts on or takes off what is in `spot`.
    fn use_item(&mut self, id: u32, spot: net::Spot) {
        let now = self.now();
        let p = &self.players[&id];
        let mut inv = p.inv();
        let Some(stack) = inv.get(spot) else { return };
        if p.dead() || p.spot_offered(spot) {
            p.inventory();
            return;
        }
        if let net::Spot::Bag(slot) = spot
            && let Some(city) = data::get().item(stack.id).and_then(|item| item.teleport)
        {
            if p.jailed() || p.shackled(now) || p.bout.is_some() {
                p.inventory();
                p.notice("cannot_use");
                return;
            }
            let Some(data::Place { map, at }) = self.map_revives[&city] else {
                return;
            };
            if !self.walkable(map, IVec2::from_array(at)) {
                return;
            }
            inv.spend(slot);
            let p = self.players.get_mut(&id).unwrap();
            p.apply_inv(&inv);
            p.tell(Down::Place {
                map,
                cell: at,
                scroll: true,
            });
            self.relocate(id, map, at);
            return;
        }
        if let net::Spot::Bag(slot) = spot
            && data::get()
                .item(stack.id)
                .is_some_and(|i| i.firework.is_some())
        {
            let cell = p.cell().to_array();
            inv.spend(slot);
            self.players.get_mut(&id).unwrap().apply_inv(&inv);
            let item = stack.id;
            self.tell_near(id, Down::Firework { item, cell });
            return;
        }
        if let (Some(color), net::Spot::Bag(slot)) = (rules::hero::Look::dye_color(stack.id), spot)
        {
            let current = rules::hero::Look::resolved_hair(p.hero.hair);
            let hair = color * 100 + (current % 100);
            if hair == current || !rules::hero::Look::valid_hair(hair) {
                p.inventory();
                p.notice("dye_same");
                return;
            }
            inv.spend(slot);
            let p = self.players.get_mut(&id).unwrap();
            p.hero.hair = hair;
            p.apply_inv(&inv);
            self.refresh_look(id);
            self.players[&id].tell(Down::HairChanged { id, hair });
            return;
        }
        if let (Some((hp, mp)), net::Spot::Bag(slot)) = (rules::gear::potion(stack.id), spot) {
            // Poison Star keeps potions from working.
            let wait = rules::gear::potion_cooldown(stack.id);
            if now < p.fight.status.no_potion_until
                || now + fight::SLACK_MS < p.fight.status.cooldown(wait)
            {
                p.inventory();
                return;
            }
            inv.spend(slot);
            let p = self.players.get_mut(&id).unwrap();
            let parts = rules::gear::POTION_PARTS;
            p.fight.potions[wait as usize - 1] = Some((
                hp.div_ceil(parts),
                mp.div_ceil(parts),
                parts,
                now + rules::gear::POTION_EVERY_MS,
            ));
            p.fight
                .status
                .cool(wait, now + rules::gear::POTION_COOLDOWN_MS);
            p.apply_inv(&inv);
            self.send_me(id);
            return;
        }
        let Some(to) = inv.use_spot(p.profession(), spot, false) else {
            p.inventory();
            return;
        };
        self.swap(id, spot, to);
    }

    /// Hero `id` now wears `inv`: its life and mana fit, and it looks it.
    fn dressed(&mut self, id: u32, inv: &rules::gear::Inventory) {
        self.sync_gear_pos(id, inv);
        let p = self.players.get_mut(&id).unwrap();
        let prev_steed = p.worn_inv().steed();
        p.set_inv(inv);
        let steed = inv.steed();
        if steed.is_none() {
            p.fight.status.mounted = false;
        }
        let max_vigor = inv.max_vigor().max(rules::gear::BASE_VIGOR);
        if steed != prev_steed {
            p.fight.status.vigor = max_vigor;
        } else {
            p.fight.status.vigor = p.fight.status.vigor.min(max_vigor);
        }
        let st = &mut p.fight.status;
        st.winded = rules::gear::winded(st.winded, st.vigor, max_vigor);
        let max = p.stats();
        (p.hero.hp, p.hero.mp) = (p.hero.hp.min(max.max_hp), p.hero.mp.min(max.max_mp));
        p.inventory();
        self.refresh_look(id);
        self.send_me(id);
        if steed != prev_steed {
            self.remove_steed(id, false);
        }
    }

    /// The steed hero `owner` left on the map goes: under it again when `mounted`.
    fn remove_steed(&mut self, owner: u32, mounted: bool) {
        let Some(steed) = self.steeds.remove(&owner) else {
            return;
        };
        self.steed_blocks.remove(owner, steed.map, steed.cell);
        for p in self.players.values_mut() {
            if p.steeds.remove(&owner) {
                p.tell(Down::SteedGone { owner, mounted });
            }
        }
    }

    /// Hero `id` gets off its steed, which sits down there. No steed waits in an arena room.
    fn get_off(&mut self, id: u32, facing: f32) {
        let now = self.now();
        let Some(p) = self.players.get(&id) else {
            return;
        };
        let st = &p.fight.status;
        let Some(item) = p.inv().steed().filter(|_| st.mounted && !st.held(now)) else {
            // Its client took it off already.
            p.tell(Down::Status(Box::new(st.shifted(-now))));
            return;
        };
        let steed = p.bout.is_none().then(|| ParkedSteed {
            owner: id,
            name: p.hero.name.clone(),
            map: p.hero.map,
            cell: p.cell(),
            mount: rules::gear::steed_mount_id(item),
            facing,
            expires_at: now + rules::gear::STEED_PARK_MS,
        });
        self.players.get_mut(&id).unwrap().gesture = 0;
        if let Some(steed) = steed {
            let (map, cell) = (steed.map, steed.cell);
            let appear = steed.appearance();
            self.steed_blocks.insert(id, map, cell);
            self.steeds.insert(id, steed);
            for viewer in self.player_blocks.near(map, cell, VIEW) {
                let vp = self.players.get_mut(&viewer).unwrap();
                if vp.hero.map == map && far(vp.cell(), cell) <= VIEW {
                    vp.steeds.insert(id);
                    vp.tell(appear.clone());
                }
            }
        }
        self.dismount(id, 0.0);
    }

    fn tick_steeds(&mut self, now: f64) {
        let gone: Vec<u32> = self
            .steeds
            .values()
            .filter(|s| {
                now >= s.expires_at
                    || self.players.get(&s.owner).is_none_or(|p| {
                        p.dead()
                            || p.hero.map != s.map
                            || far(p.cell(), s.cell) > rules::gear::STEED_LEAVE_CELLS
                    })
            })
            .map(|s| s.owner)
            .collect();
        for owner in gone {
            self.remove_steed(owner, false);
        }
    }

    /// `CMsgSubPro`: what the subclass window asks.
    fn subclass(&mut self, id: u32, act: net::SubclassAct) {
        let p = &self.players[&id];
        if p.dead() {
            return;
        }
        let mut s = p.hero.subclasses.clone();
        match act {
            net::SubclassAct::Raise(key) => {
                let Some(cost) = s.raise_cost(&key) else {
                    return;
                };
                s.study -= cost;
                if let Some(joined) = s.joined.iter_mut().find(|j| j.key == key) {
                    joined.level += 1;
                }
            }
        }
        self.set_subclasses(id, s);
        self.tell_near(id, Down::Rose(id));
    }

    /// What the passive tree window asks: a rank more or less of a node, or every point back.
    /// A skill node's skill comes, goes or changes level with it.
    fn tree(&mut self, id: u32, act: net::TreeAct) {
        let p = &self.players[&id];
        if p.dead() {
            return;
        }
        let profession = p.hero.profession;
        let class = &data::get().class(profession).key;
        let tree = &data::get().tree;
        let mut t = p.hero.tree.clone();
        let mut skills = p.hero.skills.clone();
        let mut set = |node: usize, rank: u8| {
            if let Some(kind) = rules::tree::skill_of(node) {
                skills.retain(|&(k, _)| k != kind);
                if rank > 0 {
                    skills.push((kind, usize::from(rank) - 1));
                }
            }
        };
        match act {
            net::TreeAct::Raise(key) | net::TreeAct::Lower(key) if tree.index(&key).is_none() => {
                return;
            }
            net::TreeAct::Raise(key) => {
                let node = tree.index(&key).unwrap();
                if !t.raise(profession, node) {
                    return;
                }
                set(node, t.rank(node));
            }
            net::TreeAct::Lower(key) => {
                let node = tree.index(&key).unwrap();
                if !t.lower(class, node) {
                    return;
                }
                set(node, t.rank(node));
            }
            net::TreeAct::Reset => {
                for node in 0..tree.nodes.len() {
                    if t.rank(node) > 0 {
                        set(node, 0);
                    }
                }
                t = net::Tree::default();
            }
        }
        self.set_tree(id, t, skills);
    }

    fn set_tree(&mut self, id: u32, tree: net::Tree, skills: Vec<(u32, usize)>) {
        let p = self.players.get_mut(&id).unwrap();
        let mut inv = p.inv();
        if inv.perseveres
            && !skills
                .iter()
                .any(|&(k, _)| k == rules::skill::PERSEVERANCE_ID)
        {
            inv.perseveres = false;
            if !inv.part_shields() {
                p.notice("bag_full");
                return;
            }
            p.apply_inv(&inv);
            self.refresh_look(id);
        }
        let p = self.players.get_mut(&id).unwrap();
        p.hero.tree = tree.clone();
        p.dirty = true;
        if skills != p.hero.skills {
            p.hero.skills = skills;
            p.tell(Down::Skills(p.hero.skills.clone()));
        }
        let max = p.stats();
        (p.hero.hp, p.hero.mp) = (p.hero.hp.min(max.max_hp), p.hero.mp.min(max.max_mp));
        p.tell(Down::Tree(tree));
        self.send_me(id);
    }

    fn set_subclasses(&mut self, id: u32, s: net::Subclasses) {
        let p = self.players.get_mut(&id).unwrap();
        if p.hero.subclasses == s {
            return;
        }
        p.hero.subclasses = s.clone();
        p.dirty = true;
        let max = p.stats();
        p.hero.hp = p.hero.hp.min(max.max_hp);
        p.tell(Down::Subclasses(s));
        self.refresh_look(id);
        self.send_me(id);
    }

    fn command(&mut self, id: u32, command: net::Command) {
        use net::Command::*;
        let p = &self.players[&id];
        if !p.hero.role.commands() {
            eprintln!("{} may not give commands (not a game master)", p.hero.name);
            if matches!(command, Teleport { .. }) {
                self.restore_place(id);
            }
            return;
        }
        let now = self.now();
        let fits = |&stack: &net::Stack| {
            let rules::gear::Stack {
                id, amount, bless, ..
            } = stack.into();
            amount > 0 && data::get().item(id).is_some() && rules::gear::valid_bless(id, bless)
        };
        match command {
            SpeedPreview(active) => self.players.get_mut(&id).unwrap().speed_preview = active,
            Editing(active) => self.players.get_mut(&id).unwrap().editing = active,
            Teleport { map, cell } => {
                if self.walkable(map, IVec2::from_array(cell)) {
                    self.relocate(id, map, cell);
                } else {
                    self.restore_place(id);
                }
            }
            SpawnItem { stack, cell } => {
                let map = p.hero.map;
                let cell = IVec2::from_array(cell);
                if fits(&stack)
                    && !rules::gear::is_bound(stack)
                    && self.walkable(map, cell)
                    && !self.ground_occupied(map, cell)
                {
                    self.put_ground(map, cell, stack, None, now);
                }
            }
            Give(stack) => {
                if !fits(&stack) {
                    return;
                }
                let mut inv = p.inv();
                let Some(slot) = inv.free_spot(stack[0]) else {
                    p.notice(BAG_FULL);
                    return;
                };
                inv.bag[slot] = Some(stack.into());
                self.players.get_mut(&id).unwrap().apply_inv(&inv);
            }
            Become {
                profession,
                level,
                exp,
                hp,
                mp,
                xp,
            } => {
                if data::get().profession(profession).is_none() {
                    return;
                }
                let changed = profession != p.hero.profession;
                let other_class =
                    data::get().class(profession).key != data::get().class(p.hero.profession).key;
                let p = self.players.get_mut(&id).unwrap();
                if other_class || p.hero.tree.spent() > rules::tree::points(profession) {
                    p.hero.tree = net::Tree::default();
                    p.tell(Down::Tree(net::Tree::default()));
                    p.reset_skills(rules::skill::starter());
                }
                let st = &mut p.fight.status;
                (st.xp, st.xp_ready_until) = (0, 0.0);
                st.add_xp(xp, now);
                p.hero.profession = profession;
                p.hero.level = level.clamp(1, rules::hero::MAX_LEVEL);
                p.hero.exp = exp.min(rules::hero::level_exp(p.hero.level).saturating_sub(1));
                let max = p.stats();
                if !p.dead() {
                    (p.hero.hp, p.hero.mp) = (hp.clamp(1, max.max_hp), mp.min(max.max_mp));
                }
                p.dirty = true;
                if changed {
                    p.tell(Down::Profession(profession));
                }
                let level = p.hero.level;
                self.tell_watchers(id, Down::Leveled { id, level });
                self.refresh_look(id);
                self.send_me(id);
            }
            Refill => {
                let p = self.players.get_mut(&id).unwrap();
                if !p.dead() {
                    let max = p.stats();
                    let max_vigor = p.worn_inv().max_vigor().max(rules::gear::BASE_VIGOR);
                    (p.hero.hp, p.hero.mp) = (max.max_hp, max.max_mp);
                    (p.fight.status.vigor, p.fight.status.winded) = (max_vigor, false);
                    p.dirty = true;
                }
                self.send_me(id);
            }
            Outfit {
                bag,
                worn,
                alt,
                alt_on,
                skills,
            } => {
                let fits = |slots: &[Option<net::Stack>], len| {
                    slots.len() <= len && slots.iter().flatten().all(fits)
                };
                let skills_known = skills.iter().all(|&(kind, level)| {
                    data::get()
                        .skill_of(kind)
                        .is_some_and(|s| level < s.ranks.len())
                });
                if !fits(&bag, net::BAG_SLOTS)
                    || !fits(&worn, net::WORN_SLOTS)
                    || !fits(&alt, net::WORN_SLOTS)
                    || !skills_known
                {
                    return;
                }
                let inv = rules::gear::Inventory::from_stacks(&bag, &worn, &alt, alt_on);
                self.players.get_mut(&id).unwrap().reset_skills(skills);
                self.dressed(id, &inv);
            }
            Subclasses(s) => {
                let top = data::SUBCLASS_TOP;
                let fits = s.joined.iter().all(|j| {
                    data::get().subclass(&j.key).is_some() && (1..=top).contains(&j.level)
                });
                if fits {
                    self.set_subclasses(id, s);
                }
            }
            PlaceNpc {
                id: npc,
                npc: edit,
                cell,
            } => self.edited(id, |w| w.place_npc(id, npc, edit, cell)),
            AddNpc { npc, cell } => self.edited(id, |w| w.add_editor_npc(id, npc, cell)),
            RemoveNpc(npc) => self.edited(id, |w| w.remove_npc(id, npc)),
            PlaceSpawn {
                id: spawn,
                spawn: area,
            } => self.edited(id, |w| w.place_spawn(id, spawn, area)),
            RemoveSpawn(spawn) => self.edited(id, |w| w.remove_spawn(id, spawn)),
            SpawnMonster { monster, cell } => {
                self.edited(id, |w| w.spawn_monster(id, monster, cell))
            }
            PlacePortal {
                id: portal,
                portal: edit,
            } => self.edited(id, |w| w.place_portal(id, portal, edit)),
            RemovePortal(portal) => self.edited(id, |w| w.remove_portal(id, portal)),
            SetRevive(place) => self.edited(id, |w| w.set_revive(id, place)),
            SetBlocked {
                map,
                cells,
                blocked,
            } => self.edited(id, |w| w.set_blocked(id, map, cells, blocked)),
            Undo => self.edited(id, |w| w.history(id, false)),
            Redo => self.edited(id, |w| w.history(id, true)),
        }
    }

    fn edited(&mut self, id: u32, edit: impl FnOnce(&mut Self) -> Result<()>) {
        if let Err(e) = edit(self) {
            self.players[&id].tell(Down::EditError(e.to_string()));
            // The editor shows an edit before it is made.
            self.players[&id].tell(self.editable(self.players[&id].hero.map));
            eprintln!("{}'s edit: {e:#}", self.players[&id].hero.name);
        }
    }

    pub fn with_data_dir(mut self, dir: std::path::PathBuf) -> Result<Self> {
        let path = dir.join("maps.toml");
        if path.is_file() {
            self.cells.extend(
                data::map_cells(&std::fs::read_to_string(path)?).map_err(anyhow::Error::msg)?,
            );
        }
        self.data_dir = Some(dir);
        Ok(self)
    }
}

fn bank_action(hero: &mut net::Hero, action: net::BankAction) -> bool {
    use net::{BankAction::*, BankSlot::*};
    let bank = &mut hero.bank;
    match action {
        Deposit(amount) | Withdraw(amount) => {
            let (src, dst) = if matches!(action, Deposit(_)) {
                (&mut hero.silver, &mut bank.silver)
            } else {
                (&mut bank.silver, &mut hero.silver)
            };
            let Some(total) = dst.checked_add(amount) else {
                return false;
            };
            if amount == 0 || *src < amount {
                return false;
            }
            *src -= amount;
            *dst = total;
        }
        Buy { number } => {
            let funds = if hero.silver >= net::TAB_PRICE {
                &mut hero.silver
            } else {
                &mut bank.silver
            };
            if number != bank.tabs.len() + 1 || number > net::BANK_TABS || *funds < net::TAB_PRICE {
                return false;
            }
            *funds -= net::TAB_PRICE;
            bank.tabs.push(net::BankTab::new(number));
        }
        Rename(tab, name) => {
            let Some(t) = bank.tabs.get_mut(tab) else {
                return false;
            };
            let name = name.trim();
            if name.is_empty()
                || name.chars().count() > net::TAB_NAME
                || name.chars().any(char::is_control)
            {
                return false;
            }
            t.name = name.into();
        }
        Tidy(tab) => return bank.tabs.get_mut(tab).is_some_and(net::BankTab::tidy),
        Move { from, to, stack } => {
            if matches!((from, to), (Bag(_), Bag(_))) {
                return false;
            }
            let src = match from {
                Bag(i) => hero.bag.get_mut(i),
                Tab(t, i) => bank.tabs.get_mut(t).and_then(|t| t.slots.get_mut(i)),
            };
            let Some(src) = src else { return false };
            if *src != Some(stack) {
                return false;
            }
            // edit_items discards the working copy if placement fails.
            *src = None;
            match to {
                Bag(i) => {
                    if i >= hero.bag.len()
                        || !rules::gear::Inventory::from_stacks(&hero.bag, &[], &[], false)
                            .fits(i, stack[0])
                    {
                        return false;
                    }
                    hero.bag[i] = Some(stack);
                }
                Tab(t, i) => {
                    let Some(t) = bank.tabs.get_mut(t) else {
                        return false;
                    };
                    if !t.fits(i, stack[0], None) {
                        return false;
                    }
                    t.slots[i] = Some(stack);
                }
            }
        }
    }
    true
}

/// Takes `count` of item `id` out of `bag`; false, and nothing taken, if it holds fewer.
fn take_items(bag: &mut [Option<net::Stack>], id: u32, count: u32) -> bool {
    let held = bag.iter().flatten().filter(|s| s[0] == id);
    if held.map(|s| s[1]).sum::<u32>() < count {
        return false;
    }
    let mut left = count;
    for slot in bag {
        if let Some([_, amount, _]) = slot.as_mut().filter(|s| s[0] == id) {
            let take = left.min(*amount);
            left -= take;
            *amount -= take;
            if *amount == 0 {
                *slot = None;
            }
        }
    }
    true
}

/// Raises the blessing of `stack`, if it still lies in bag slot `slot`, for its gems.
fn bless(hero: &mut net::Hero, slot: usize, stack: net::Stack, gem: u32) -> bool {
    let mut item = rules::gear::Stack::from(stack);
    if !rules::gear::can_bless(item.id) || hero.bag.get(slot) != Some(&Some(stack)) {
        return false;
    }
    let Some((next, gems)) = rules::gear::next_bless(item.bless) else {
        return false;
    };
    item.bless = next;
    hero.bag[slot] = Some(item.into());
    take_items(&mut hero.bag, gem, gems)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::path::Path;
    use std::sync::mpsc;

    /// Too far off to be true: a caster is taken to stand in the middle of its cell.
    const HERE: net::Point = [-9.0; 2];

    fn map(key: &str) -> MapId {
        MapId::by_key(key).unwrap()
    }

    fn start() -> data::Place {
        data::get().home()
    }

    /// The id of the NPC `data/npcs.toml` names `key`.
    fn npc(world: &World, key: &str) -> u32 {
        world.npcs.values().find(|n| n.key == key).unwrap().id
    }

    fn join(world: &mut World, id: u32, name: &str) -> Receiver<Down> {
        join_as(world, id, name, net::Role::Player)
    }

    fn join_as(world: &mut World, id: u32, name: &str, role: net::Role) -> Receiver<Down> {
        join_class(world, id, name, role, 10)
    }

    fn join_class(
        world: &mut World,
        id: u32,
        name: &str,
        role: net::Role,
        profession: u8,
    ) -> Receiver<Down> {
        let email = format!("{name}@example.org");
        let account = world
            .db
            .0
            .query_row(
                "INSERT INTO account (email, password, role) VALUES (?, '', ?)
                 ON CONFLICT (email) DO UPDATE SET role = excluded.role RETURNING id",
                rusqlite::params![email, role.number()],
                |r| r.get(0),
            )
            .unwrap();
        let name = match world.db.owned(name, account).unwrap() {
            Some(name) => name,
            None => world
                .db
                .create(name, account, profession, 3, 0)
                .unwrap()
                .unwrap(),
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        let (out, inbox) = mpsc::channel();
        world.joined(id, &name, out, stream);
        // As if it had taken its own region's skills.
        let p = world.players.get_mut(&id).unwrap();
        for kind in rules::tree::class_skills(&data::get().class(p.hero.profession).key) {
            if !p.hero.skills.iter().any(|&(k, _)| k == kind) {
                p.hero.skills.push((kind, 0));
            }
        }
        inbox
    }

    fn test_world() -> Option<World> {
        let path = tq::pack_dir();
        if !path.exists() {
            return None;
        }
        let db = Db::open(Path::new(":memory:")).unwrap();
        Some(World::new(Vfs::pack(&path).unwrap(), db).unwrap())
    }

    #[test]
    fn monster_steps_around_a_wall_to_attack_range() {
        let mut map = Map {
            width: 9,
            height: 9,
            blocked: vec![false; 81],
            altitude: Vec::new(),
            water: Vec::new(),
            region: Vec::new(),
        };
        for row in 1..map.height {
            map.blocked[(row * map.width + 4) as usize] = true;
        }
        let home = IVec2::new(2, 4);
        let hero = IVec2::new(6, 4);
        let mut cell = home;
        for _ in 0..7 {
            let next = map
                .monster_step(cell, hero, 1, home, &HashSet::new())
                .unwrap();
            assert_eq!(far(cell, next), 1);
            assert!(map.walkable(next));
            cell = next;
        }
        assert_eq!(far(cell, hero), 1);
        assert_eq!(map.monster_step(cell, hero, 1, home, &HashSet::new()), None);
        assert_eq!(
            map.monster_step(
                home,
                home + IVec2::X * (LEASH + 2),
                1,
                home,
                &HashSet::new()
            ),
            None
        );

        map.blocked[4] = true;
        assert_eq!(map.monster_step(home, hero, 1, home, &HashSet::new()), None);
    }

    fn lone_monster(cell: IVec2) -> (Vec<Spawn>, Monster) {
        let spawn = Spawn {
            map: start().map,
            at: cell,
            spread: 2,
            amount: 1,
            respawn_ms: 1000.0,
            kind: "pheasant".into(),
            dir: 0,
            toml: None,
            once: false,
        };
        let monster = Monster {
            map: spawn.map,
            spawn: 0,
            life: 10,
            hp: 10,
            home: cell,
            cell,
            left: cell,
            stepped: 0.0,
            next_wander: 0.0,
            died: 0.0,
            target: None,
            noticed: None,
            turns_at: 0.0,
            decides: 0.0,
            fought: None,
            next_swing: 0.0,
            next_step: 0.0,
            returning: false,
            leaves: f64::INFINITY,
            marks: fight::Marks::default(),
            duty: guard::Duty::facing(0),
        };
        (vec![spawn], monster)
    }

    fn shown(spawns: &[Spawn], m: &Monster, now: f64) -> ([i32; 2], [i32; 2], f32) {
        match monster_appear(spawns, m, 7, now) {
            Down::MonsterAppear {
                from, cell, facing, ..
            } => (from, cell, facing),
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_monster_comes_into_sight_facing_and_walking_the_way_it_went() {
        let (spawns, mut m) = lone_monster(IVec2::new(10, 10));
        let east = rules::geo::facing(IVec2::new(10, 10), IVec2::new(11, 10));
        assert_ne!(east, 0.0);

        m.go(IVec2::new(11, 10), Gait::Walk, 5_000.0);
        assert_eq!(shown(&spawns, &m, 5_000.0), ([10, 10], [11, 10], east));
        assert_eq!(
            shown(&spawns, &m, 5_000.0 + STEP_MS - 1.0),
            ([10, 10], [11, 10], east)
        );
        // Its step done, it stands where it got to, still facing that way.
        assert_eq!(
            shown(&spawns, &m, 5_000.0 + STEP_MS + 2_000.0),
            ([11, 10], [11, 10], east)
        );

        m.go(IVec2::new(13, 12), Gait::Run(300.0), 9_000.0);
        let (from, _, facing) = shown(&spawns, &m, 9_100.0);
        assert_eq!(from, [11, 10]);
        assert_eq!(
            facing,
            rules::geo::facing(IVec2::new(11, 10), IVec2::new(13, 12))
        );

        // Born again, it stands where it rose, facing as it was.
        m.go(IVec2::new(10, 10), Gait::Born, 12_000.0);
        assert_eq!(shown(&spawns, &m, 12_000.0).0, [10, 10]);
    }

    fn open_map(width: i32, height: i32) -> Map {
        Map {
            width,
            height,
            blocked: vec![false; (width * height) as usize],
            altitude: Vec::new(),
            water: Vec::new(),
            region: Vec::new(),
        }
    }

    /// Steps each of `monsters` toward `hero` in turn, as the tick does, until none moves.
    fn crowd(map: &Map, hero: IVec2, monsters: &mut [(IVec2, IVec2)]) -> usize {
        for round in 0..60 {
            let mut moved = false;
            for i in 0..monsters.len() {
                let (cell, home) = monsters[i];
                let taken: HashSet<IVec2> = std::iter::once(hero)
                    .chain(
                        monsters
                            .iter()
                            .enumerate()
                            .filter(|&(j, _)| j != i)
                            .map(|(_, m)| m.0),
                    )
                    .collect();
                if let Some(next) = map.monster_step(cell, hero, 1, home, &taken) {
                    assert_eq!(far(cell, next), 1);
                    assert!(!taken.contains(&next), "{next} is held");
                    assert!(!squeezes(cell, next, &taken), "{cell} squeezes to {next}");
                    monsters[i].0 = next;
                    moved = true;
                }
            }
            if !moved {
                return round;
            }
        }
        panic!("the crowd never settles");
    }

    #[test]
    fn monsters_ring_a_hero_and_wait_behind_when_the_ring_is_full() {
        let map = open_map(25, 25);
        let hero = IVec2::new(12, 12);
        let mut monsters: Vec<_> = (0..12)
            .map(|i| {
                let at = IVec2::new(6 + i, 3 + i % 3);
                (at, at)
            })
            .collect();
        crowd(&map, hero, &mut monsters);
        let cells: HashSet<IVec2> = monsters.iter().map(|m| m.0).collect();
        assert_eq!(
            cells.len(),
            monsters.len(),
            "two share a cell: {monsters:?}"
        );
        assert!(!cells.contains(&hero));
        let ring = cells.iter().filter(|&&c| far(c, hero) == 1).count();
        assert_eq!(ring, 8, "every cell round the hero is taken");
        assert!(cells.iter().all(|&c| far(c, hero) <= 2), "{cells:?}");
    }

    #[test]
    fn monsters_queue_through_a_doorway_one_at_a_time() {
        // A wall down x = 8 with a door at y = 6; the hero waits past it.
        let mut map = open_map(17, 13);
        for y in 0..13 {
            if y != 6 {
                map.blocked[(y * 17 + 8) as usize] = true;
            }
        }
        let hero = IVec2::new(12, 6);
        let mut monsters: Vec<_> = [IVec2::new(2, 5), IVec2::new(2, 6), IVec2::new(2, 7)]
            .map(|at| (at, at))
            .to_vec();
        crowd(&map, hero, &mut monsters);
        let cells: HashSet<IVec2> = monsters.iter().map(|m| m.0).collect();
        assert_eq!(cells.len(), 3);
        assert!(cells.iter().all(|&c| far(c, hero) == 1), "{cells:?}");
    }

    #[test]
    fn a_monster_never_squeezes_between_two_others() {
        let map = open_map(9, 9);
        let from = IVec2::new(4, 4);
        let taken = HashSet::from([IVec2::new(5, 4), IVec2::new(4, 5)]);
        let next = map
            .monster_step(from, IVec2::new(8, 8), 1, from, &taken)
            .unwrap();
        assert!(!taken.contains(&next) && next != IVec2::new(5, 5), "{next}");
        // Walled in by others, it waits.
        let around: HashSet<IVec2> = NEIGHBORS.map(|d| from + d).into();
        assert_eq!(
            map.monster_step(from, IVec2::new(8, 8), 1, from, &around),
            None
        );
    }

    #[test]
    fn heroes_come_in_beside_one_who_stands_where_they_left_off() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _first = join(&mut world, 1, "First");
        let _second = join(&mut world, 2, "Second");
        let (a, b) = (world.players[&1].cell(), world.players[&2].cell());
        assert_eq!(world.players[&1].hero.map, world.players[&2].hero.map);
        assert_ne!(a, b, "both came in on {a}");
        assert!(far(a, b) <= ARRIVAL);
        assert!(world.walkable(world.players[&2].hero.map, b));
    }

    #[test]
    fn a_thrown_role_lands_short_of_one_in_the_way() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _a = join(&mut world, 1, "Thrown");
        let _b = join(&mut world, 2, "Standing");
        let map = world.players[&1].hero.map;
        let from = world.players[&1].cell();
        let Some(to) = (2..6)
            .map(|d| from + IVec2::X * d)
            .take_while(|&c| world.walkable(map, c))
            .last()
        else {
            return;
        };
        world.place_player(2, map, to.to_array());
        let landed = world.landing(map, net::Target::Hero(1), from, to);
        assert_ne!(landed, to);
        assert!(world.walkable(map, landed));
        assert!(far(landed, from) < far(to, from));
    }

    #[test]
    fn game_masters_edit_cells_and_place_npcs_on_blocked_ground() {
        let Some(mut world) = test_world() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("fetih-cells-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("maps.toml");
        let original = include_str!("../../../data/maps.toml");
        std::fs::write(&path, original).unwrap();
        std::fs::write(dir.join("npcs.toml"), "").unwrap();
        for lang in data::Lang::ALL {
            let dir = dir.join("lang").join(lang.code());
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("npcs.toml"), "").unwrap();
        }
        let names = || {
            data::Lang::ALL.map(|lang| {
                let file = dir.join("lang").join(lang.code()).join("npcs.toml");
                std::fs::read_to_string(file).unwrap()
            })
        };
        world = world.with_data_dir(dir.clone()).unwrap();
        let gm = join_as(&mut world, 1, "Editor", net::Role::GameMaster);
        let player = join(&mut world, 2, "Observer");
        let map = world.players[&1].hero.map;
        let at = world.players[&1].cell();
        let mut nearby = NEIGHBORS
            .into_iter()
            .map(|d| at + d)
            .filter(|&c| world.walkable(map, c) && !world.cells[&map].contains_key(&c.to_array()));
        let near = nearby.next().unwrap();
        let other = nearby.next().unwrap();
        let cell = near.to_array();
        let block = || {
            Up::Command(net::Command::SetBlocked {
                map,
                cells: vec![cell, other.to_array(), cell],
                blocked: true,
            })
        };
        world.handle(2, block());
        assert!(world.walkable(map, near));
        world.handle(1, block());
        assert!(!world.walkable(map, near));
        let grid = world.map(map).unwrap();
        assert_eq!(grid.region[grid.at(near).unwrap()], 0);
        assert!(
            player.try_iter().any(
                |m| matches!(m, Down::Cells { changes, .. } if changes.contains(&(cell, true)))
            )
        );
        world.handle(2, Up::Command(net::Command::Undo));
        assert!(!world.walkable(map, other));
        world.handle(1, Up::Command(net::Command::Undo));
        assert!(world.walkable(map, other) && world.walkable(map, near));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        world.handle(1, Up::Command(net::Command::Redo));
        assert!(!world.walkable(map, other) && !world.walkable(map, near));
        assert!(world.set_blocked(1, map, vec![[-1, 0]], false).is_err());
        let edit = net::NpcEdit {
            key: String::new(),
            name: " Guide ".into(),
            look: 1,
            dir: 9,
            face: Some(3),
            shop: false,
        };
        assert!(world.add_editor_npc(1, edit.clone(), [-1, 0]).is_err());
        world.add_editor_npc(1, edit.clone(), cell).unwrap();
        let id = *world.npcs.keys().max().unwrap();
        let npc = &world.npcs[&id];
        assert_eq!((npc.cell, npc.dir, npc.face), (near, 1, Some(3)));
        assert_eq!(npc.name, "Guide");
        // A copy can't share its key.
        let key = npc.key.clone();
        let line = format!("{key} = \"Guide\"\n");
        assert_eq!(names(), [line.clone(), format!("# {line}")]);
        let copy = net::NpcEdit {
            key: key.clone(),
            ..edit
        };
        world.add_editor_npc(1, copy, cell).unwrap();
        assert_ne!(world.npcs[&(id + 1)].key, key);
        world.history(1, false).unwrap();
        assert_eq!(names(), [line.clone(), format!("# {line}")]);
        let (_, edit, _) = gm
            .try_iter()
            .filter_map(|m| match m {
                Down::Editable { npcs, .. } => npcs.into_iter().find(|n| n.0 == id),
                _ => None,
            })
            .last()
            .unwrap();
        assert!(world.place_npc(1, id, edit.clone(), [-1, 0]).is_err());
        world.place_npc(1, id, edit.clone(), at.to_array()).unwrap();
        world.place_npc(1, id, edit, cell).unwrap();
        let mut reloaded = test_world().unwrap().with_data_dir(dir.clone()).unwrap();
        assert!(!reloaded.walkable(map, near));
        world.remove_npc(1, id).unwrap();
        assert_eq!(names(), ["", ""]);
        world.history(1, false).unwrap();
        assert_eq!(names()[0], line);
        assert_eq!(world.npcs[&id].cell, near);
        world.history(1, false).unwrap();
        assert_eq!(world.npcs[&id].cell, at);
        world.history(1, true).unwrap();
        assert_eq!(world.npcs[&id].cell, near);
        world
            .set_blocked(1, map, vec![cell, other.to_array()], false)
            .unwrap();
        assert!(world.history(1, true).is_err());
        assert!(world.walkable(map, near));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::write(&path, "# external edit").unwrap();
        assert!(world.history(1, false).is_err());
        assert!(world.walkable(map, near));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "# external edit");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn undo_redo_restores_spawn_indices_portals_and_points() {
        let Some(mut world) = test_world() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("fetih-history-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let maps = include_str!("../../../data/maps.toml");
        let spawns = include_str!("../../../data/spawns.toml");
        std::fs::write(dir.join("maps.toml"), maps).unwrap();
        std::fs::write(dir.join("spawns.toml"), spawns).unwrap();
        world = world.with_data_dir(dir.clone()).unwrap();
        let _gm = join_as(&mut world, 1, "Mapper", net::Role::GameMaster);
        let start = world.home();
        let map = start.map;
        let revive = world.map_revives[&map];
        let portals = world.portals(map);
        let first = world
            .spawns
            .iter()
            .position(|s| s.map == map && s.toml == Some(0))
            .unwrap();
        let second = world
            .spawns
            .iter()
            .position(|s| s.map == map && s.toml == Some(1))
            .unwrap();
        let to = self::map("job_center");
        let land = [51, 70];
        world.remove_spawn(1, first as u32).unwrap();
        world
            .place_portal(
                1,
                None,
                net::PortalEdit {
                    at: start.at,
                    to,
                    land,
                },
            )
            .unwrap();
        world.set_revive(1, Some((to, land))).unwrap();
        for _ in 0..3 {
            world.history(1, false).unwrap();
        }
        assert_eq!(world.map_revives[&map], revive);
        assert_eq!(world.portals(map), portals);
        assert_eq!(world.spawns[first].toml, Some(0));
        assert_eq!(world.spawns[second].toml, Some(1));
        assert_eq!(
            std::fs::read_to_string(dir.join("spawns.toml")).unwrap(),
            spawns
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("maps.toml")).unwrap(),
            maps
        );
        for _ in 0..3 {
            world.history(1, true).unwrap();
        }
        assert_eq!(world.spawns[first].toml, None);
        assert_eq!(world.spawns[second].toml, Some(0));
        assert_eq!(world.portals(map).len(), portals.len() + 1);
        assert_eq!(
            world.map_revives[&map],
            Some(data::Place { map: to, at: land })
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn game_masters_move_npcs_and_change_spawns() {
        let Some(mut world) = test_world() else {
            return;
        };
        let gm = join_as(&mut world, 1, "Placer", net::Role::GameMaster);
        let Some(Down::Editable { npcs, spawns, .. }) = gm
            .try_iter()
            .filter(|m| matches!(m, Down::Editable { .. }))
            .last()
        else {
            panic!("a game master is told what it can edit");
        };
        let (id, mut edit, _) = npcs[0].clone();
        edit.key = "moved".into();
        let cell = world.players[&1].hero.cell;
        world.handle(
            1,
            Up::Command(net::Command::PlaceNpc {
                id,
                npc: edit,
                cell,
            }),
        );
        assert_eq!(
            (world.npcs[&id].key.as_str(), world.npcs[&id].cell),
            ("moved", IVec2::from_array(cell))
        );
        assert!(
            gm.try_iter()
                .any(|m| matches!(m, Down::NpcAppear { id: n, .. } if n == id))
        );

        let (first, (second, area)) = (spawns[0].0 as usize, spawns[1].clone());
        world.handle(1, Up::Command(net::Command::RemoveSpawn(first as u32)));
        assert_eq!(
            world.spawns[second as usize].toml,
            Some(0),
            "the spawns after it move up in the file"
        );
        assert!(world.monsters.values().all(|m| m.spawn != first));
        world.handle(
            1,
            Up::Command(net::Command::PlaceSpawn {
                id: Some(second),
                spawn: net::SpawnArea { amount: 2, ..area },
            }),
        );
        assert_eq!(
            world
                .monsters
                .values()
                .filter(|m| m.spawn == second as usize)
                .count(),
            2
        );

        let monster = world.monsters.len();
        world.handle(
            1,
            Up::Command(net::Command::SpawnMonster {
                monster: "pheasant".into(),
                cell,
            }),
        );
        assert_eq!(world.monsters.len(), monster + 1);
        let (&one, _) = world.monsters.iter().max_by_key(|(id, _)| **id).unwrap();
        world.monsters.get_mut(&one).unwrap().hp = 0;
        world.tick(world.now() + 6000.0);
        assert!(
            !world.monsters.contains_key(&one),
            "a game master's one monster doesn't come back"
        );
    }

    #[test]
    fn game_masters_edit_portals_and_map_spawn_points() {
        let Some(mut world) = test_world() else {
            return;
        };
        let gm = join_as(&mut world, 1, "Portaler", net::Role::GameMaster);
        let player = join_as(&mut world, 2, "Walker", net::Role::Player);
        let _ = (gm.try_iter().count(), player.try_iter().count());

        let from = world.players[&1].hero.cell;
        let dest = MapId::by_key("job_center").unwrap();
        let added = net::PortalEdit {
            at: from,
            to: dest,
            land: [51, 70],
        };
        world.handle(
            1,
            Up::Command(net::Command::PlacePortal {
                id: None,
                portal: added,
            }),
        );
        assert!(
            player
                .try_iter()
                .any(|m| matches!(m, Down::Portals(ref l) if l.contains(&added)))
        );
        let Some(Down::Editable { portals, .. }) = gm
            .try_iter()
            .filter(|m| matches!(m, Down::Editable { .. }))
            .last()
        else {
            panic!("expected Editable");
        };
        let (portal_id, _) = *portals.last().unwrap();

        world.handle(
            2,
            Up::Portal {
                map: dest,
                cell: [51, 70],
            },
        );
        assert_eq!(world.players[&2].hero.map, dest);

        world.handle(
            1,
            Up::Command(net::Command::SetRevive(Some((dest, [51, 70])))),
        );
        world.handle(1, Up::Command(net::Command::RemovePortal(portal_id)));
        let Some(Down::Editable {
            portals, revive, ..
        }) = gm
            .try_iter()
            .filter(|m| matches!(m, Down::Editable { .. }))
            .last()
        else {
            panic!("expected Editable");
        };
        assert_eq!(revive, Some((dest, [51, 70])));
        assert!(portals.iter().all(|(id, _)| *id != portal_id));
    }

    #[test]
    fn visibility_crosses_blocks_and_clears_when_roles_leave() {
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join(&mut world, 1, "Walker");
        let two = join(&mut world, 2, "Neighbor");
        one.try_iter().for_each(drop);
        let map = start().map;
        world.maps.insert(
            map,
            Some(Map {
                width: 100,
                height: 100,
                blocked: vec![false; 10_000],
                altitude: Vec::new(),
                water: Vec::new(),
                region: Vec::new(),
            }),
        );
        let outside = [VIEW - 1, VIEW];
        let inside = [VIEW, VIEW];
        let edge = IVec2::new(VIEW * 2, VIEW);
        world.relocate(1, map, outside);
        world.relocate(2, map, edge.to_array());
        let monster = *world.monsters.keys().next().unwrap();
        world.move_monster(monster, edge, Gait::Walk);
        let item = world.next_ground;
        world.put_ground(
            map,
            edge,
            [data::get().items["meteor"], 1, 0],
            None,
            world.now(),
        );
        assert!(one.try_iter().all(|msg| match msg {
            Down::Appear { id, .. } => id != 2,
            Down::MonsterAppear { id, .. } => id != monster,
            Down::GroundItem { id, .. } => id != item,
            _ => true,
        }));
        assert!(!world.players[&1].heroes.contains(&2));
        assert!(!world.players[&1].monsters.contains(&monster));
        assert!(!world.players[&1].ground.contains(&item));
        two.try_iter().for_each(drop);

        world.handle(
            1,
            Up::Move {
                cell: inside,
                step: net::Step::Run,
            },
        );
        let messages: Vec<_> = one.try_iter().collect();
        assert!(
            messages
                .iter()
                .any(|msg| matches!(msg, Down::Appear { id: 2, .. }))
        );
        assert!(
            messages
                .iter()
                .any(|msg| matches!(msg, Down::MonsterAppear { id, .. } if *id == monster))
        );
        assert!(
            messages
                .iter()
                .any(|msg| matches!(msg, Down::GroundItem { id, .. } if *id == item))
        );
        assert!(
            two.try_iter()
                .any(|msg| matches!(msg, Down::Appear { id: 1, .. }))
        );

        world.move_monster(monster, edge + IVec2::X * VIEW, Gait::Walk);
        assert!(
            one.try_iter()
                .any(|msg| matches!(msg, Down::MonsterGone(id) if id == monster))
        );
        assert!(
            !world
                .monster_blocks
                .near(map, edge, 0)
                .any(|id| id == monster)
        );
        world.move_monster(monster, edge, Gait::Walk);
        let west = rules::geo::facing(edge + IVec2::X * VIEW, edge);
        assert!(one.try_iter().any(|msg| matches!(
            msg,
            Down::MonsterAppear { id, from, facing, .. }
                if id == monster && from == (edge + IVec2::X * VIEW).to_array() && facing == west
        )));
        world.move_monster(monster, edge, Gait::Born);
        assert!(
            one.try_iter()
                .any(|msg| matches!(msg, Down::MonsterBorn { id, .. } if id == monster))
        );
        assert!(
            two.try_iter()
                .any(|msg| matches!(msg, Down::MonsterBorn { id, .. } if id == monster))
        );

        world.relocate(2, self::map("market"), inside);
        world.handle(
            1,
            Up::Move {
                cell: outside,
                step: net::Step::Run,
            },
        );
        let messages: Vec<_> = one.try_iter().collect();
        assert!(messages.iter().any(|msg| matches!(msg, Down::Gone(2))));
        assert!(
            messages
                .iter()
                .any(|msg| matches!(msg, Down::GroundGone(id) if *id == item))
        );
        world.remove_ground(item);
        assert!(!world.ground_occupied(map, edge));
        assert!(!world.player_blocks.near(map, edge, 0).any(|id| id == 2));
        world.left(1);
        assert!(
            !world
                .player_blocks
                .near(map, IVec2::from_array(outside), 0)
                .any(|id| id == 1)
        );
    }

    #[test]
    fn a_team_hears_how_its_members_are_when_that_changes() {
        let Some(mut world) = test_world() else {
            return;
        };
        let leader = join(&mut world, 1, "Captain");
        let _member = join(&mut world, 2, "Hunter");
        let bystander = join(&mut world, 3, "Bystander");
        world.handle(1, Up::Team(TeamAction::Create));
        world.handle(1, Up::Team(TeamAction::Invite(2)));
        world.handle(2, Up::Team(TeamAction::Accept(1)));
        let max = world.players[&2].stats().max_hp;
        world.players.get_mut(&2).unwrap().hero.hp = max / 2;
        let life = |rx: &std::sync::mpsc::Receiver<Down>| {
            let of = |msg| match msg {
                Down::TeamStates(states) => states.iter().find(|s| s.id == 2).map(|s| s.life),
                _ => None,
            };
            rx.try_iter().filter_map(of).last()
        };
        let now = world.now();
        world.tick_teams(now);
        assert_eq!(life(&leader), Some((max / 2 * 100).div_ceil(max) as u8));
        world.tick_teams(now + TEAM_STATES_MS);
        assert_eq!(life(&leader), None, "nothing changed");
        assert_eq!(life(&bystander), None);
    }

    #[test]
    fn team_requests_gate_membership_and_kills_give_no_team_exp() {
        let Some(mut world) = test_world() else {
            return;
        };
        let leader = join(&mut world, 1, "Captain");
        let member = join(&mut world, 2, "Hunter");
        let bystander = join(&mut world, 3, "Bystander");
        world.handle(1, Up::Team(TeamAction::Create));
        world.handle(2, Up::Team(TeamAction::Accept(1)));
        assert_eq!(world.players[&2].team, None);

        world.handle(1, Up::Team(TeamAction::Invite(2)));
        assert!(member.try_iter().any(|msg| matches!(
            msg,
            Down::TeamRequest {
                from: 1,
                invite: true,
                ..
            }
        )));
        world.tick(world.now() + TEAM_REQUEST_MS);
        world.handle(2, Up::Team(TeamAction::Accept(1)));
        assert_eq!(world.players[&2].team, None);
        world.handle(2, Up::Team(TeamAction::Join(1)));
        assert!(leader.try_iter().any(|msg| matches!(
            msg,
            Down::TeamRequest {
                from: 2,
                invite: false,
                ..
            }
        )));
        world.handle(1, Up::Team(TeamAction::Accept(2)));
        assert!(member.try_iter().any(|msg| matches!(msg, Down::TeamRoster { members, .. } if members.iter().map(|p| p.id).eq([1, 2]))));

        let cell = IVec2::from_array(start().at);
        let now = world.now();
        let stack = [data::get().items["stancher"], 1, 0];
        world.put_ground(start().map, cell, stack, Some(1), now);
        let item = world.next_ground - 1;
        world.handle(2, Up::PickUp(item));
        assert!(world.ground.contains_key(&item));
        world.handle(1, Up::Team(TeamAction::Toggle(TeamRule::Items)));
        world.handle(3, Up::PickUp(item));
        assert!(world.ground.contains_key(&item));
        world.handle(2, Up::PickUp(item));
        assert_eq!(world.players[&2].hero.bag[0], Some(stack));
        assert!(!world.shares_loot(&world.players[&2], 1, [data::get().items["meteor"], 1, 0]));
        world.handle(1, Up::Team(TeamAction::Toggle(TeamRule::Recruiting)));
        world.handle(3, Up::Team(TeamAction::Join(1)));
        assert!(
            !leader
                .try_iter()
                .any(|msg| matches!(msg, Down::TeamRequest { from: 3, .. }))
        );

        world.handle(
            1,
            Up::Say {
                channel: net::TEAM_CHAT,
                to: String::new(),
                body: "Ready".into(),
            },
        );
        assert!(member.try_iter().any(|msg| matches!(
            msg,
            Down::Said {
                channel: net::TEAM_CHAT,
                ..
            }
        )));
        assert!(
            !bystander
                .try_iter()
                .any(|msg| matches!(msg, Down::Said { .. }))
        );
        let monster = *world
            .monsters
            .iter()
            .find(|(_, m)| {
                let kind = &world.kinds[&world.spawns[m.spawn].kind];
                m.map == start().map && m.hp > 0 && !kind.passive && !kind.guard
            })
            .unwrap()
            .0;
        let exp = world.players[&2].hero.exp;
        let bystander_exp = world.players[&3].hero.exp;
        world.hurt_monster(1, monster, u32::MAX, None, false, false);
        assert_eq!(world.players[&2].hero.exp, exp);
        assert_eq!(world.players[&2].hero.level, 1);
        assert_eq!(world.players[&3].hero.exp, bystander_exp);

        world.handle(2, Up::Team(TeamAction::Kick(1)));
        assert_eq!(world.team_members(1), [1, 2]);
        world.relocate(2, map("phoenix_castle"), [193, 266]);
        world.handle(
            1,
            Up::Say {
                channel: net::TEAM_CHAT,
                to: String::new(),
                body: "Still here".into(),
            },
        );
        assert!(member.try_iter().any(|msg| matches!(
            msg,
            Down::Said {
                channel: net::TEAM_CHAT,
                ..
            }
        )));

        world.left(1);
        assert!(member.try_iter().any(|msg| matches!(msg, Down::TeamRoster { members, .. } if members.len() == 1 && members[0].id == 2)));
        world.handle(2, Up::Team(TeamAction::Dismiss));
        assert_eq!(world.players[&2].team, None);
    }

    #[test]
    fn donations_pay_once_and_rank_offline_heroes() {
        let Some(mut world) = test_world() else {
            return;
        };
        let first = join(&mut world, 1, "First");
        let second = join(&mut world, 2, "Second");
        world.players.get_mut(&1).unwrap().hero.silver = 300_000;
        world.players.get_mut(&2).unwrap().hero.silver = 330_000;
        for amount in [0, 29_999, 300_001] {
            world.handle(1, Up::Donate(amount));
        }
        assert_eq!(world.players[&1].hero.silver, 300_000);
        assert!(world.donors.is_empty());
        world.handle(1, Up::Donate(30_000));
        world.handle(1, Up::Donate(270_000));
        world.handle(1, Up::Donate(30_000));
        let saved = world.db.hero("First").unwrap().unwrap();
        assert_eq!((saved.silver, saved.donated), (0, 300_000));
        assert!(
            second
                .try_iter()
                .any(|m| matches!(m, Down::Donated(1, 300_000)))
        );
        world.handle(2, Up::Donate(300_000));
        assert_eq!(world.donors[0].name, "First");
        world.handle(2, Up::Donate(30_000));
        assert!(first.try_iter().any(|m| matches!(m, Down::Nobility {rank: 2, total: 300_000, top} if top[0].name == "Second")));
        world.players.clear();
        let donors = world.db.donors().unwrap();
        assert_eq!(donors.len(), 2);
        assert_eq!(donors[0].name, "Second");
        assert_eq!(donors[1].total, 300_000);
    }

    #[test]
    fn presents_are_spent_ranked_and_kept() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _man = join(&mut world, 1, "Giver");
        let woman = join(&mut world, 2, "Lady");
        let watcher = join(&mut world, 3, "Onlooker");
        world.players.get_mut(&2).unwrap().hero.body = 1;
        let item = |key: &str, count| {
            let what = data::PresentStack {
                kind: data::Present::by_key(key).unwrap(),
                count,
            };
            data::get()
                .all_items()
                .find(|i| i.present == Some(what))
                .unwrap()
                .id
        };
        let bag = &mut world.players.get_mut(&1).unwrap().hero.bag;
        bag[0] = Some([item("lily", 99), 1, 0]);
        bag[1] = Some([item("kiss", 9), 1, 0]);
        bag[2] = Some([1050000, 20, 0]);
        let _ = (woman.try_iter().count(), watcher.try_iter().count());

        // Not to a man, not a man's gift to a woman, and only presents.
        for (to, slot) in [(3, 0), (1, 0), (2, 1), (2, 2), (2, 7), (9, 0)] {
            let slot = Some(slot);
            world.handle(1, Up::Gift { to, slot });
        }
        // Nor the free one below its level.
        world.handle(1, Up::Gift { to: 2, slot: None });
        assert!(!woman.try_iter().any(|m| matches!(m, Down::Gift { .. })));

        let give = Up::Gift {
            to: 2,
            slot: Some(0),
        };
        world.handle(1, give.clone());
        world.handle(1, give);
        assert_eq!(world.players[&1].hero.bag[0], None);
        assert!(world.players[&1].hero.bag[1].is_some());
        world.players.get_mut(&1).unwrap().hero.level = net::FREE_GIFT_LEVEL;
        for _ in 0..2 {
            world.handle(1, Up::Gift { to: 2, slot: None });
        }

        let told: Vec<_> = woman.try_iter().collect();
        let gifts = told.iter().rev().find_map(|m| match m {
            Down::Gifts(g) => Some(g.clone()),
            _ => None,
        });
        assert_eq!(
            gifts.unwrap(),
            net::Gifts {
                today: [1, 99, 0, 0],
                total: [1, 99, 0, 0],
                senders: vec![("Giver".into(), [1, 99, 0, 0])],
                free: true,
            }
        );
        let seen: Vec<_> = watcher.try_iter().collect();
        assert_eq!(
            seen.iter()
                .filter(|m| matches!(m, Down::Gift { from: 1, to: 2, .. }))
                .count(),
            2
        );
        assert!(seen.iter().any(|m| matches!(
            m,
            Down::FlowerMark(
                2,
                Some(net::FlowerMark {
                    tier: 1,
                    today: false,
                    ..
                })
            )
        )));

        // The next day starts today's counts again, and gives another free one.
        let day = world.gifts.day;
        world.epoch_ms += 24.0 * 3_600_000.0;
        world.tick_gifts(world.now());
        assert_eq!(world.gifts.day, day + 1);
        world.handle(1, Up::Gift { to: 2, slot: None });
        let saved = world.db.hero("Giver").unwrap().unwrap();
        assert_eq!((saved.bag[0], saved.gift_day), (None, day + 1));
        let board = gift::Board::load(&world.db, day + 1).unwrap();
        for present in data::Present::ALL {
            assert_eq!(board.top(present), world.gifts.top(present));
        }
        assert_eq!(board.top(data::Present::RedRose), [("Lady".to_string(), 2)]);
        let lady = &world.players[&2].hero;
        assert_eq!(board.mark(lady), world.gifts.mark(lady));
    }

    #[test]
    fn view_equip_sends_active_gear_and_blocks_invisible_targets() {
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join(&mut world, 1, "Viewer");
        let _two = join(&mut world, 2, "Target");
        let now = world.now();
        let target = world.players.get_mut(&2).unwrap();
        target.hero.worn.resize(net::WORN_SLOTS, None);
        target.hero.alt.resize(net::WORN_SLOTS, None);
        target.hero.worn_pos.resize(net::WORN_SLOTS, [0, 0]);
        target.hero.alt_pos.resize(net::WORN_SLOTS, [0, 0]);
        let weapon = [410003, 1, 0];
        let alt_weapon = [420003, 1, 0];
        target.hero.worn[rules::gear::Gear::Right as usize] = Some(weapon);
        target.hero.alt[rules::gear::Gear::Right as usize] = Some(alt_weapon);
        target.hero.alt_pos[rules::gear::Gear::Right as usize] = [1, 2];
        target.hero.alt_on = true;

        // Invisible target is refused with `cannot_view_equip`.
        target.fight.status.invisible_until = now + 5000.0;
        world.handle(1, Up::ViewEquip { hero: 2 });
        let mut saw_refusal = false;
        while let Ok(msg) = one.try_recv() {
            if let Down::Notice(line) = msg
                && line.key == "cannot_view_equip"
            {
                saw_refusal = true;
            }
        }
        assert!(saw_refusal);

        // Visible target returns active (alternate) weapon and position.
        world
            .players
            .get_mut(&2)
            .unwrap()
            .fight
            .status
            .invisible_until = 0.0;
        world.handle(1, Up::ViewEquip { hero: 2 });
        let mut got = None;
        while let Ok(msg) = one.try_recv() {
            if let Down::PeerEquip(info) = msg {
                got = Some(info);
            }
        }
        let info = got.expect("expected Down::PeerEquip");
        assert_eq!(info.name, "Target");
        assert_eq!(
            info.worn[rules::gear::Gear::Right as usize],
            Some(alt_weapon)
        );
        assert_eq!(info.worn_pos[rules::gear::Gear::Right as usize], [1, 2]);
    }

    #[test]
    fn silver_trades_require_both_players_to_accept_the_current_offer() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join(&mut world, 1, "Seller");
        let _two = join(&mut world, 2, "Buyer");
        world.players.get_mut(&1).unwrap().hero.silver = 100;
        world.players.get_mut(&2).unwrap().hero.silver = 30;
        world.handle(1, Up::TradeAsk { hero: 2 });
        world.handle(2, Up::TradeAsk { hero: 1 });
        let opening = world.trade_revision;
        world.handle(1, Up::TradeSilver(101));
        assert_eq!(world.trade_revision, opening);
        world.handle(1, Up::TradeSilver(75));
        let first = world.trade_revision;
        world.handle(1, Up::TradeAgree(first));
        world.handle(2, Up::TradeSilver(10));
        let revised = world.trade_revision;
        world.handle(2, Up::TradeAgree(revised));
        world.handle(1, Up::TradeAgree(first));
        assert_eq!(world.players[&1].hero.silver, 100);
        assert_eq!(world.players[&2].hero.silver, 30);
        world.handle(1, Up::TradeAgree(revised));
        assert_eq!(world.db.hero("Seller").unwrap().unwrap().silver, 35);
        assert_eq!(world.db.hero("Buyer").unwrap().unwrap().silver, 95);
        assert!(world.players[&1].trade.is_none() && world.players[&2].trade.is_none());
    }

    #[test]
    fn everyone_near_sees_a_firework() {
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join(&mut world, 1, "First");
        let two = join(&mut world, 2, "Second");
        let item = data::get().items["my_wish"];
        world.players.get_mut(&1).unwrap().hero.bag[0] = Some([item, 1, 0]);
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        assert_eq!(world.players[&1].hero.bag[0], None);
        for hero in [&one, &two] {
            assert!(
                hero.try_iter()
                    .any(|msg| matches!(msg, Down::Firework { item: i, .. } if i == item))
            );
        }
    }

    #[test]
    fn shared_loot_and_trade_keep_one_copy_across_relogins() {
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join_as(&mut world, 1, "First", net::Role::GameMaster);
        let two = join(&mut world, 2, "Second");
        let stack = [data::get().items["meteor"], 1, 0];
        let cell = start().at;
        assert!(data::get().item(stack[0]).is_some());
        // Only a game master's panel makes items.
        world.handle(2, Up::Command(net::Command::SpawnItem { stack, cell }));
        assert!(world.ground.is_empty());

        world.handle(1, Up::Command(net::Command::SpawnItem { stack, cell }));
        let item = two
            .try_iter()
            .find_map(|msg| match msg {
                Down::GroundItem { id, .. } => Some(id),
                _ => None,
            })
            .expect("both heroes see the developer's drop");
        world.handle(1, Up::PickUp(item));
        world.handle(2, Up::PickUp(item));
        assert_eq!(world.players[&1].hero.bag[0], Some(stack));
        assert_eq!(world.players[&2].hero.bag[0], None);
        assert!(
            one.try_iter()
                .any(|msg| matches!(msg, Down::GroundGone(id) if id == item))
        );
        assert!(
            two.try_iter()
                .any(|msg| matches!(msg, Down::GroundGone(id) if id == item))
        );

        world.handle(
            1,
            Up::Drop {
                slot: 0,
                near: cell,
            },
        );
        let item = *world.ground.keys().next().unwrap();
        assert!(
            world
                .db
                .hero("First")
                .unwrap()
                .unwrap()
                .bag
                .iter()
                .all(Option::is_none)
        );
        world.handle(2, Up::PickUp(item));
        world.handle(1, Up::PickUp(item));
        assert_eq!(world.players[&1].hero.bag[0], None);
        assert_eq!(world.players[&2].hero.bag[0], Some(stack));

        world.handle(1, Up::TradeAsk { hero: 2 });
        world.handle(2, Up::TradeAsk { hero: 1 });
        // It must lie inside the grid.
        let cell_past = net::TRADE_COLUMNS * net::TRADE_ROWS;
        world.handle(
            2,
            Up::TradeOffer {
                slot: 0,
                cell: cell_past,
            },
        );
        assert!(!world.players[&2].is_offered(0));
        world.handle(2, Up::TradeOffer { slot: 0, cell: 7 });
        assert!(world.players[&2].is_offered(0));
        world.handle(
            2,
            Up::Drop {
                slot: 0,
                near: cell,
            },
        );
        assert!(world.ground.is_empty());
        let revision = world.trade_revision;
        world.handle(2, Up::TradeAgree(revision));
        world.handle(1, Up::TradeAgree(revision));
        // What it no longer has, it can't move or wear.
        world.handle(
            2,
            Up::Swap {
                from: net::Spot::Bag(0),
                to: net::Spot::Bag(1),
            },
        );
        world.handle(2, Up::Use(net::Spot::Bag(0)));
        assert_eq!(world.players[&2].hero.bag[1], None);
        assert_eq!(world.db.hero("First").unwrap().unwrap().bag[0], Some(stack));
        assert!(
            world
                .db
                .hero("Second")
                .unwrap()
                .unwrap()
                .bag
                .iter()
                .all(Option::is_none)
        );

        let now = world.now();
        let item = world.next_ground;
        let stack = [data::get().items["stancher"], 1, 0];
        world.put_ground(start().map, IVec2::from_array(cell), stack, Some(1), now);
        world.handle(2, Up::PickUp(item));
        assert!(world.ground.contains_key(&item));
        world.ground.get_mut(&item).unwrap().expires -= LOOT_OWNER_MS;
        world.handle(2, Up::PickUp(item));
        assert_eq!(
            world.db.hero("Second").unwrap().unwrap().bag[0],
            Some(stack)
        );

        world.handle(1, Up::Command(net::Command::SpawnItem { stack, cell }));
        world.tick(world.now() + GROUND_MS);
        assert!(world.ground.is_empty());

        let (&monster, m) = world
            .monsters
            .iter()
            .find(|(_, m)| {
                let kind = &world.kinds[&world.spawns[m.spawn].kind];
                m.map == start().map && !kind.passive && !kind.guard
            })
            .unwrap();
        let (m_map, m_cell) = (m.map, m.cell.to_array());
        world.relocate(1, m_map, m_cell);
        world.relocate(2, m_map, m_cell);
        let _ = one.try_iter().count();
        let _ = two.try_iter().count();
        let life = world.monsters[&monster].hp;
        world.hurt_monster(2, monster, u32::MAX, None, true, false);
        assert_eq!(world.monsters[&monster].hp, 1);
        if life > 1 {
            assert!(two.try_iter().any(|msg| matches!(msg, Down::MonsterHurt { by: 2, hp: 1, dealt, poison: true, .. } if dealt == life - 1)));
        }
        world.hurt_monster(1, monster, u32::MAX, None, false, false);
        assert_eq!(world.monsters[&monster].hp, 0);
        assert!(one.try_iter().any(|msg| matches!(
            msg,
            Down::MonsterHurt {
                by: 1,
                hp: 0,
                dealt: 1,
                ..
            }
        )));
        assert!(world.ground.is_empty());
        world.hurt_monster(2, monster, u32::MAX, None, false, false);
        assert!(world.ground.is_empty());
        assert_eq!(
            two.try_iter()
                .filter_map(|msg| match msg {
                    Down::MonsterHurt { by, hp: 0, .. } => Some(by),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            [1]
        );

        world.left(2);
        let joined = join(&mut world, 3, "Second");
        assert!(matches!(joined.recv().unwrap(), Down::Welcome { hero, .. }
            if hero.silver == 0 && hero.bag[0] == Some(stack)));
    }

    /// A fighting map's cell, and one `gap` from it; the heroes there attack anyone.
    fn arena(world: &mut World, gap: i32) -> (MapId, IVec2, IVec2) {
        for p in world.players.values_mut() {
            p.hero.pk_mode = net::PkMode::Pk;
        }
        let map = map("phoenix_castle");
        let from = IVec2::new(193, 266);
        let to = (-gap..=gap)
            .flat_map(|x| (-gap..=gap).map(move |y| from + IVec2::new(x, y)))
            .find(|&c| far(from, c) == gap && world.walkable(map, c))
            .unwrap();
        (map, from, to)
    }

    /// Lets what's on its way land.
    /// Puts player 1 next to the NPC `key`.
    fn stand_by(world: &mut World, key: &str) {
        let npc = &world.npcs[&npc(world, key)];
        let (map, at) = (npc.map, npc.cell + IVec2::X);
        world.relocate(1, map, at.to_array());
    }

    fn land(world: &mut World) {
        let later = world.now() + 3000.0;
        world.fight_tick(later);
    }

    /// The guard by `at`, alone on its map but for heroes.
    fn lone_guard(world: &mut World, map: MapId, at: IVec2) -> u32 {
        world.map(map);
        let guard = *world
            .monsters
            .iter()
            .filter(|(_, m)| m.map == map && world.kinds[&world.spawns[m.spawn].kind].guard)
            .min_by_key(|(_, m)| far(m.home, at))
            .unwrap()
            .0;
        let others: Vec<u32> = world
            .monsters
            .keys()
            .copied()
            .filter(|&m| m != guard)
            .collect();
        for m in others {
            world.remove_monster(m);
        }
        guard
    }

    #[test]
    fn every_spawn_has_open_ground_to_live_on() {
        let Some(mut world) = test_world() else {
            return;
        };
        for i in 0..world.spawns.len() {
            let s = world.spawns[i].clone();
            let cells = (-s.spread..=s.spread)
                .flat_map(|y| (-s.spread..=s.spread).map(move |x| IVec2::new(x, y)))
                .filter(|&d| world.walkable(s.map, s.at + d))
                .count();
            let all = (2 * s.spread + 1).pow(2) as usize;
            assert!(cells * 3 >= all, "{} {} at {}", s.map, s.kind, s.at);
        }
    }

    #[test]
    fn only_configured_items_drop_once_even_for_bosses() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _hero = join(&mut world, 1, "Slayer");
        let meteor = data::get().items["meteor"];
        static KINDS: std::sync::OnceLock<HashMap<String, data::Monster>> =
            std::sync::OnceLock::new();
        world.kinds = KINDS.get_or_init(|| {
            let mut kinds = data::get().monsters.clone();
            for kind in kinds.values_mut() {
                kind.drops = vec![
                    data::ItemDrop {
                        item: meteor,
                        numerator: 1,
                        denominator: 1,
                    },
                    data::ItemDrop {
                        item: data::get().items["dragon_ball"],
                        numerator: 0,
                        denominator: 100,
                    },
                ];
            }
            kinds
        });
        for boss in [false, true] {
            let (&id, _) = world
                .monsters
                .iter()
                .find(|(_, m)| {
                    let kind = &world.kinds[&world.spawns[m.spawn].kind];
                    kind.boss == boss && !kind.passive && !kind.guard
                })
                .unwrap();
            let next = world.next_ground;
            world.hurt_monster(1, id, u32::MAX, None, false, false);
            assert_eq!(world.next_ground, next + 1);
            let item = &world.ground[&next];
            assert_eq!(item.stack, [meteor, 1, 0]);
            assert_eq!(item.owner, Some(1));
        }
    }

    #[test]
    fn messengers_call_their_camp_and_aides_bring_their_king() {
        let Some(mut world) = test_world() else {
            return;
        };
        let inbox = join(&mut world, 1, "Raider");
        let castle = map("phoenix_castle");
        world.map(castle);
        let of = |world: &World, kind: &str| {
            let mut ids: Vec<u32> = world
                .monsters
                .iter()
                .filter(|(_, m)| m.hp > 0 && world.spawns[m.spawn].kind == kind)
                .map(|(&id, _)| id)
                .collect();
            ids.sort();
            ids
        };
        let id = of(&world, "bandit_messenger")[0];
        let cell = world.monsters[&id].cell;
        world.relocate(1, castle, (cell + IVec2::X * 2).to_array());
        let now = world.now();
        let after = |world: &World| {
            let hunters = world.monsters.values().filter(|m| m.target == Some(1));
            hunters.count()
        };
        world.monsters.get_mut(&id).unwrap().target = Some(1);
        for bolts in 1..4 {
            world.send_one(id, 1, now);
            assert_eq!(after(&world), 1 + bolts, "each bolt sends one more");
        }

        for (n, id) in of(&world, "bandit_aide").into_iter().enumerate() {
            world.relocate(1, castle, world.monsters[&id].cell.to_array());
            let now = world.now();
            world.hurt_monster(1, id, u32::MAX, None, false, false);
            world.fight_tick(now + KING_COMES_MS + 100.0);
            let kings = usize::from(n as u32 + 1 >= AIDES);
            assert_eq!(of(&world, "bandit_king").len(), kings, "after {}", n + 1);
        }
        assert!(
            inbox
                .try_iter()
                .any(|m| matches!(m, Down::KingCame { king, .. } if king == "bandit_king"))
        );
        // With no one to fight, it goes.
        let king = of(&world, "bandit_king")[0];
        world.relocate(1, castle, castle.get().revive.unwrap().at);
        let leaves = world.monsters[&king].leaves;
        world.monsters.get_mut(&king).unwrap().target = None;
        world.tick(leaves - 1.0);
        assert!(world.monsters.contains_key(&king));
        world.tick(leaves);
        assert!(!world.monsters.contains_key(&king));
    }

    #[test]
    fn every_guard_stands_on_open_ground() {
        let Some(mut world) = test_world() else {
            return;
        };
        for i in 0..world.spawns.len() {
            let s = world.spawns[i].clone();
            if world.kinds[&s.kind].guard {
                assert!(world.walkable(s.map, s.at), "{} {}", s.map, s.at);
                // It can walk off its post.
                assert!(
                    NEIGHBORS
                        .iter()
                        .any(|&d| world.can_step(s.map, s.at, s.at + d)),
                    "{} {}",
                    s.map,
                    s.at
                );
            }
        }
    }

    /// Runs fights and guards for `secs` from `now`, calling `each` before every tick, and gives
    /// when that ends.
    fn watch(world: &mut World, now: f64, secs: u32, mut each: impl FnMut(&mut World, u32)) -> f64 {
        for tick in 0..secs * 10 {
            each(world, tick);
            let now = now + f64::from(tick) * 100.0;
            world.fight_tick(now);
            let guards: Vec<u32> = world
                .monsters
                .iter()
                .filter(|(_, m)| m.hp > 0 && world.kinds[&world.spawns[m.spawn].kind].guard)
                .map(|(&id, _)| id)
                .collect();
            for id in guards {
                world.keep_watch(id, now);
            }
        }
        now + f64::from(secs) * 1000.0
    }

    /// The desert's field before its east door, whose guard stands here.
    const DOOR: IVec2 = IVec2::new(549, 654);

    #[test]
    fn a_guard_strikes_down_only_the_flashing_and_returns_to_its_post() {
        let Some(mut world) = test_world() else {
            return;
        };
        let inbox = join(&mut world, 1, "Outlaw");
        let desert = map("desert_city");
        let guard = lone_guard(&mut world, desert, DOOR);
        world.relocate(1, desert, (DOOR + IVec2::X * 8).to_array());
        world.players.get_mut(&1).unwrap().hero.protected_until = 0;
        let now = world.now();
        let now = watch(&mut world, now, 20, |_, _| {});
        assert_eq!(world.monsters[&guard].cell, DOOR, "it keeps its post");
        assert!(!world.players[&1].dead(), "the innocent are safe");

        world.turn_criminal(1, now);
        inbox.try_iter().for_each(drop);
        let now = watch(&mut world, now, 5, |_, _| {});
        assert!(world.players[&1].dead());
        assert!(!world.players[&1].infamy(now).crime, "it paid for it");
        let heard: Vec<Down> = inbox.try_iter().collect();
        assert!(heard.iter().any(|m| matches!(m, Down::MonsterSay { .. })));
        assert!(heard.iter().any(|m| matches!(m, Down::MonsterRush { .. })));

        let now = watch(&mut world, now, 20, |_, _| {});
        assert_eq!(world.monsters[&guard].cell, DOOR);
        // It gets its life back there.
        world.monsters.get_mut(&guard).unwrap().hp = 1;
        watch(&mut world, now, 15, |_, _| {});
        assert_eq!(world.monsters[&guard].hp, world.monsters[&guard].life);
    }

    #[test]
    fn guards_catch_a_hero_that_runs() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _inbox = join(&mut world, 1, "Runner");
        let desert = map("desert_city");
        lone_guard(&mut world, desert, DOOR);
        world.relocate(1, desert, (DOOR + IVec2::X * 8).to_array());
        world.players.get_mut(&1).unwrap().hero.protected_until = 0;
        let now = world.now();
        world.turn_criminal(1, now);
        watch(&mut world, now, 12, |world, tick| {
            // Two cells each 200 ms, as a hero on foot.
            let to = world.players[&1].cell() + IVec2::X * 2;
            if tick % 2 == 0 && !world.players[&1].dead() && world.walkable(desert, to) {
                world.place_player(1, desert, to.to_array());
                world.refresh(1);
            }
        });
        assert!(world.players[&1].dead());
    }

    #[test]
    fn guards_call_each_other_and_clear_monsters_for_nothing() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _inbox = join(&mut world, 1, "Outlaw");
        let desert = map("desert_city");
        let guard = lone_guard(&mut world, desert, DOOR);
        let spawn = |world: &mut World, kind: &str, at: IVec2| {
            let spawn = world.spawns.len();
            let model = world.spawns[0].clone();
            world.spawns.push(Spawn {
                map: desert,
                at,
                spread: 0,
                kind: kind.into(),
                ..model
            });
            let id = world.next_monster;
            world.add_monster(spawn, world.now());
            id
        };
        let fellow = spawn(&mut world, "gate_guard", DOOR + IVec2::new(0, 24));
        let prey = spawn(&mut world, "pheasant", DOOR + IVec2::new(7, 1));
        world.relocate(1, desert, (DOOR + IVec2::X * 14).to_array());
        let ground = world.ground.len();
        let now = world.now();
        let now = watch(&mut world, now, 4, |_, _| {});
        assert_eq!(world.monsters[&prey].hp, 0);
        assert_eq!(world.ground.len(), ground);
        assert_eq!(world.players[&1].hero.exp, 0);

        // Out of the fellow's sight, it comes for who the other guard spots.
        let now = watch(&mut world, now, 15, |_, _| {});
        assert_eq!(world.monsters[&guard].cell, DOOR);
        world.relocate(1, desert, (DOOR + IVec2::new(9, 0)).to_array());
        world.players.get_mut(&1).unwrap().hero.protected_until = 0;
        world.players.get_mut(&1).unwrap().fight.status.vortex_until = f64::INFINITY;
        world.turn_criminal(1, now);
        watch(&mut world, now, 5, |_, _| {});
        let at = world.players[&1].cell();
        for id in [guard, fellow] {
            assert!(far(world.monsters[&id].cell, at) <= 2);
        }
        assert_ne!(world.monsters[&guard].cell, world.monsters[&fellow].cell);
    }

    #[test]
    fn only_free_pk_mode_attacks_a_guard_for_a_crime_and_pk_points() {
        let Some(mut world) = test_world() else {
            return;
        };
        let inbox = join(&mut world, 1, "Rebel");
        let desert = map("desert_city");
        let guard = lone_guard(&mut world, desert, DOOR);
        world.relocate(1, desert, (DOOR + IVec2::X).to_array());
        let swing = |world: &mut World, mode, guards| {
            let p = world.players.get_mut(&1).unwrap();
            (p.hero.pk_mode, p.fight.next_swing) = (mode, 0.0);
            world.handle(
                1,
                Up::Swing {
                    target: net::Target::Monster(guard),
                    action: 0,
                    guards,
                },
            );
            world.fight_tick(world.now() + 1000.0);
            let crime = world.players[&1].infamy(world.now()).crime;
            (world.monsters[&guard].hp < 5000, crime)
        };
        assert_eq!(
            swing(&mut world, net::PkMode::Capture, true),
            (false, false)
        );
        assert_eq!(swing(&mut world, net::PkMode::Pk, false), (false, false));
        assert_eq!(swing(&mut world, net::PkMode::Pk, true), (true, true));
        assert!(
            inbox
                .try_iter()
                .any(|m| matches!(m, Down::GuardChase { id, on: true } if id == guard))
        );
        // Once it's after the hero, the hero fights it back without Ctrl.
        let hp = world.monsters[&guard].hp;
        swing(&mut world, net::PkMode::Pk, false);
        assert!(world.monsters[&guard].hp < hp);
        assert_eq!(world.players[&1].hero.pk_points, 0);
        world.monsters.get_mut(&guard).unwrap().hp = 1;
        swing(&mut world, net::PkMode::Pk, true);
        assert_eq!(world.monsters[&guard].hp, 0);
        assert_eq!(world.players[&1].hero.pk_points, rules::pk::GUARD_POINTS);
    }

    #[test]
    fn tree_ranks_teach_skills_and_outlast_a_login() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join_class(&mut world, 1, "Sapling", net::Role::Player, 100);
        world.players.get_mut(&1).unwrap().hero.skills = rules::skill::starter();
        let raise =
            |w: &mut World, id, key: &str| w.handle(id, Up::Tree(net::TreeAct::Raise(key.into())));
        raise(&mut world, 1, "fire");
        assert!(world.players[&1].known(1000).is_none());
        raise(&mut world, 1, "thunder");
        raise(&mut world, 1, "thunder");
        assert_eq!(world.players[&1].known(1000).unwrap().0, 1);
        world.left(1);
        let _again = join(&mut world, 2, "Sapling");
        assert_eq!(world.players[&2].hero.tree.spent(), 2);
        assert_eq!(world.players[&2].known(1000).unwrap().0, 1);
        world.handle(2, Up::Tree(net::TreeAct::Lower("thunder".into())));
        assert_eq!(world.players[&2].known(1000).unwrap().0, 0);
        world.handle(2, Up::Tree(net::TreeAct::Reset));
        assert!(world.players[&2].known(1000).is_none());
        assert_eq!(world.players[&2].hero.tree.spent(), 0);
    }

    #[test]
    fn tree_thorns_strike_back_and_regeneration_heals() {
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join(&mut world, 1, "Striker");
        let _two = join(&mut world, 2, "Thorny");
        let (map, from, to) = arena(&mut world, 1);
        world.relocate(1, map, from.to_array());
        world.relocate(2, map, to.to_array());
        let p = world.players.get_mut(&2).unwrap();
        p.hero.tree.0.insert("warrior_beyond".into(), 7);
        p.hero.tree.0.insert("pirate_c3".into(), 1);
        let back = |msg: &Down| {
            matches!(
                msg,
                Down::Struck {
                    id: 1,
                    by: net::Target::Hero(2),
                    ..
                }
            )
        };
        let mut struck = false;
        for _ in 0..20 {
            world.players.get_mut(&1).unwrap().fight.rest();
            world.handle(
                1,
                Up::Swing {
                    target: net::Target::Hero(2),
                    action: 0,
                    guards: false,
                },
            );
            land(&mut world);
            if one.try_iter().any(|msg| back(&msg)) {
                struck = true;
                break;
            }
        }
        assert!(struck, "thorns sent a blow back");
        world.players.get_mut(&2).unwrap().hero.hp = 1;
        let later = world.now() + 5000.0;
        world.fight_tick(later);
        assert_eq!(world.players[&2].hero.hp, 16);
    }

    /// Heroes 1 and 2, `gap` cells apart where they may fight; 1 knows `skills` at their first
    /// level and holds the first weapons of kinds `hands`.
    fn duel(
        gap: i32,
        skills: &[u32],
        hands: &[u32],
    ) -> Option<(World, Receiver<Down>, Receiver<Down>)> {
        let mut world = test_world()?;
        let one = join(&mut world, 1, "Duelist");
        let two = join(&mut world, 2, "Rival");
        let (map, from, to) = arena(&mut world, gap);
        world.relocate(1, map, from.to_array());
        world.relocate(2, map, to.to_array());
        world.players.get_mut(&2).unwrap().hero.level = 100;
        world.players.get_mut(&1).unwrap().hero.level = 100;
        arm(&mut world, skills, hands);
        whole(&mut world);
        one.try_iter().count();
        two.try_iter().count();
        Some((world, one, two))
    }

    /// Hero 1 knows only `skills`, at their first level, and holds the first weapons of kinds
    /// `hands`.
    fn arm(world: &mut World, skills: &[u32], hands: &[u32]) {
        let hero = &mut world.players.get_mut(&1).unwrap().hero;
        hero.skills = skills.iter().map(|&id| (id, 0)).collect();
        for (i, slot) in [rules::gear::Gear::Right, rules::gear::Gear::Left]
            .into_iter()
            .enumerate()
        {
            hero.worn[slot as usize] = hands.get(i).map(|&family| {
                let item = data::get()
                    .all_items()
                    .map(|i| i.id)
                    .filter(|id| id / 1000 == family)
                    .min()
                    .unwrap();
                [item, 500, 0]
            });
        }
    }

    /// Both duelists at full life and mana, ready, their statuses gone.
    fn whole(world: &mut World) {
        for p in world.players.values_mut() {
            p.fight.status.reset();
            p.fight.rest();
            p.fight.steady_at = 0.0;
            let max = p.stats();
            (p.hero.hp, p.hero.mp) = (max.max_hp, max.max_mp);
        }
    }

    fn swing_at_two(world: &mut World) {
        world.handle(
            1,
            Up::Swing {
                target: net::Target::Hero(2),
                action: 0,
                guards: false,
            },
        );
        land(world);
    }

    fn cast_at_two(world: &mut World, skill: u32) {
        let aim = net::Aim::Role(net::Target::Hero(2));
        world.handle(
            1,
            Up::Cast {
                skill,
                aim,
                from: HERE,
                guards: false,
            },
        );
        land(world);
    }

    #[test]
    fn a_weapons_passive_fires_on_its_blows_alone() {
        let passives: Vec<_> = data::get()
            .skills
            .values()
            .filter(|s| {
                s.target == rules::skill::OWN_BLOWS
                    && matches!(
                        s.sort,
                        rules::skill::STRIKE
                            | rules::skill::FAN
                            | rules::skill::AREA
                            | rules::skill::LINE
                    )
            })
            .collect();
        assert!(!passives.is_empty());
        let Some((mut world, _, two)) = duel(1, &[], &[]) else {
            return;
        };
        for s in passives {
            for (family, fires) in [(s.weapon, true), (410, false)] {
                let hands: &[u32] = if family == 500 {
                    &[500, 1050]
                } else {
                    &[family]
                };
                arm(&mut world, &[s.kind], hands);
                two.try_iter().count();
                let mut fired = false;
                for _ in 0..if fires { 300 } else { 20 } {
                    whole(&mut world);
                    swing_at_two(&mut world);
                    fired |= two.try_iter().any(|msg| {
                        matches!(msg, Down::Cast { skill, .. } if skill == s.kind)
                            || matches!(msg, Down::SkillImpact { spell: Some((k, _)), .. } if k == s.kind)
                    });
                    if fired {
                        break;
                    }
                }
                assert_eq!(fired, fires, "{} with {family}", s.name);
            }
        }
    }

    #[test]
    fn a_hold_is_not_renewed_at_once_and_dispel_ends_it() {
        use rules::skill::*;
        let Some((mut world, ..)) = duel(1, &[EARTHQUAKE, BOOM, 1065], &[]) else {
            return;
        };
        let now = world.now();
        let two = net::Target::Hero(2);
        world.hold(1, two, (EARTHQUAKE, 0), 2, true, now);
        let st = &world.players[&2].fight.status;
        assert!(st.held(now) && !st.stunned(now));
        world.hold(1, two, (BOOM, 0), 2, false, now + 4000.0);
        assert!(!world.players[&2].fight.status.held(now + 4000.0));
        world.hold(1, two, (BOOM, 0), 60, false, now + 5100.0);
        assert!(world.players[&2].fight.status.stunned(now + 5100.0));
        cast_at_two(&mut world, 1065);
        assert!(!world.players[&2].fight.status.stunned(now + 5100.0));
    }

    #[test]
    fn skills_move_whom_they_strike_and_their_caster() {
        use rules::skill::*;
        let gap = |w: &World| far(w.players[&1].cell(), w.players[&2].cell());
        let Some((mut world, ..)) = duel(6, &[10435], &[610, 610]) else {
            return;
        };
        cast_at_two(&mut world, 10435);
        assert_eq!(gap(&world), 1);
        let mut held = 0;
        for _ in 0..200 {
            whole(&mut world);
            cast_at_two(&mut world, 10435);
            held += u32::from(world.players[&2].fight.status.stunned_until > 0.0);
        }
        assert!((70..130).contains(&held), "{held} stunned");
        let (mut world, ..) = duel(3, &[10313], &[500, 1050]).unwrap();
        cast_at_two(&mut world, 10313);
        assert!(gap(&world) > 3);
        let arrows = world.players[&1].hero.worn[rules::gear::Gear::Left as usize];
        assert_eq!(arrows.unwrap()[1], 499);
        let (mut world, ..) = duel(6, &[10315], &[]).unwrap();
        let before = world.players[&2].hero.hp;
        cast_at_two(&mut world, 10315);
        assert!(gap(&world) <= 1 && world.players[&2].hero.hp < before);
        let heaven = duel(6, &[HEAVEN_BLADE_ID], &[]).unwrap();
        let (mut world, one, _) = heaven;
        let (mut hit, mut missed) = (0, 0);
        for _ in 0..200 {
            whole(&mut world);
            cast_at_two(&mut world, HEAVEN_BLADE_ID);
            for msg in one.try_iter() {
                hit += u32::from(matches!(msg, Down::SkillImpact { .. }));
                missed += u32::from(matches!(msg, Down::Miss { .. }));
            }
        }
        assert_eq!(hit + missed, 200);
        assert!((110..170).contains(&hit), "{hit} hits");
    }

    #[test]
    fn reflect_sends_back_and_azure_shield_absorbs() {
        use rules::skill::*;
        let Some((mut world, one, _)) = duel(1, &[REFLECT_ID, AZURE_SHIELD], &[]) else {
            return;
        };
        cast_at_two(&mut world, AZURE_SHIELD);
        let now = world.now();
        assert_eq!(world.players[&2].fight.status.barrier(now), Some(1200));
        let life = world.players[&2].hero.hp;
        world.take_blow(2, net::Target::Hero(1), 100, now);
        let p = &world.players[&2];
        assert_eq!((p.hero.hp, p.fight.status.barrier(now)), (life, Some(1100)));
        whole(&mut world);
        world.players.get_mut(&2).unwrap().fight.status.reflect = Some((20, now + 9000.0));
        let life = world.players[&1].hero.hp;
        one.try_iter().count();
        world.hurt_hero(1, 2, 100, true, now);
        let hurt = one
            .try_iter()
            .find_map(|msg| match msg {
                Down::Struck { id: 2, damage, .. } => Some(damage),
                _ => None,
            })
            .unwrap();
        assert!(hurt > 5);
        assert_eq!(world.players[&1].hero.hp, life - hurt / 5);
    }

    #[test]
    fn breath_focus_gives_back_half_a_missed_skills_mana() {
        use rules::skill::*;
        let costly = data::get()
            .skills
            .values()
            .find(|s| {
                s.sort == AREA
                    && s.target & AT_CELL != 0
                    && s.ranks[0].mana > 0
                    && s.kind != PERVADE_ID
            })
            .unwrap();
        let Some((mut world, ..)) = duel(6, &[costly.kind, BREATH_FOCUS_ID], &[]) else {
            return;
        };
        let mana = costly.ranks[0].mana;
        let p = world.players.get_mut(&1).unwrap();
        p.hero.mp = mana;
        world.missed(1, costly.kind, 0, net::Aim::Me);
        assert_eq!(world.players[&1].hero.mp, mana + mana / 2);
        world.players.get_mut(&1).unwrap().hero.mp = mana;
        world.missed(1, HEAVEN_BLADE_ID, 0, net::Aim::Me);
        assert_eq!(world.players[&1].hero.mp, mana);
    }

    #[test]
    fn prayer_stores_lucky_time_until_the_hero_moves_and_outlasts_a_login() {
        use rules::skill::BLESS;
        let Some((mut world, ..)) = duel(2, &[BLESS], &[]) else {
            return;
        };
        world.handle(
            1,
            Up::Cast {
                skill: BLESS,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        let now = world.now();
        world.fight_tick(now);
        world.fight_tick(now);
        let luck = |w: &World, id| w.players[&id].fight.status.luck;
        assert!(luck(&world, 1).prays() && luck(&world, 2).near());
        assert!(luck(&world, 1).left(now + 10_000.0) > 29_000.0);
        world.handle(1, Up::Gesture(0));
        world.fight_tick(now + 10_000.0);
        world.fight_tick(now + 10_000.0);
        assert!(!luck(&world, 1).prays() && !luck(&world, 2).near());
        world.players.get_mut(&1).unwrap().fight.status.luck =
            rules::status::Luck::new(60_000.0, world.now());
        world.left(1);
        let _again = join(&mut world, 3, "Duelist");
        assert!(luck(&world, 3).left(world.now()) > 50_000.0);
    }

    #[test]
    fn a_stunned_hero_neither_swings_nor_casts() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join(&mut world, 1, "Dazed");
        let two = join(&mut world, 2, "Standing");
        let (map, from, to) = arena(&mut world, 1);
        world.relocate(1, map, from.to_array());
        world.relocate(2, map, to.to_array());
        let now = world.now();
        let p = world.players.get_mut(&1).unwrap();
        p.fight.status.stunned_until = now + 60_000.0;
        p.fight.rest();
        world.handle(
            1,
            Up::Swing {
                target: net::Target::Hero(2),
                action: 0,
                guards: false,
            },
        );
        land(&mut world);
        assert!(
            !two.try_iter()
                .any(|msg| matches!(msg, Down::Struck { id: 2, .. }))
        );
    }

    #[test]
    fn shade_takes_a_share_of_remaining_health_and_passives_cannot_be_aimed() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join(&mut world, 1, "Shade");
        let _two = join(&mut world, 2, "Target");
        let (map, from, to) = arena(&mut world, 3);
        world.relocate(1, map, from.to_array());
        world.relocate(2, map, to.to_array());
        let p = world.players.get_mut(&1).unwrap();
        p.hero.skills = vec![(3050, 0), (11990, 0), (12110, 0)];
        let hp = world.players[&2].hero.hp;
        let aim = net::Aim::Role(net::Target::Hero(2));
        for skill in [11990, 12110] {
            world.handle(
                1,
                Up::Cast {
                    skill,
                    aim,
                    from: HERE,
                    guards: false,
                },
            );
            assert_eq!(world.players[&1].fight.next_swing, 0.0);
        }
        world.handle(
            1,
            Up::Cast {
                skill: 3050,
                aim,
                from: HERE,
                guards: false,
            },
        );
        land(&mut world);
        assert_eq!(world.players[&2].hero.hp, hp - (hp / 10).max(1));
    }

    #[test]
    fn shadow_clone_can_be_dismissed_and_disappears_on_death() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join(&mut world, 1, "Clone");
        let id = rules::skill::SHADOW_CLONE;
        let p = world.players.get_mut(&1).unwrap();
        p.hero.skills = vec![(id, 0)];
        for expected in [1, 0, 1] {
            let p = world.players.get_mut(&1).unwrap();
            p.fight.rest();
            world.handle(
                1,
                Up::Cast {
                    skill: id,
                    aim: net::Aim::Me,
                    from: HERE,
                    guards: false,
                },
            );
            land(&mut world);
            assert_eq!(world.players[&1].fight.status.clones, expected);
        }
        let target = join(&mut world, 2, "Other");
        let (map, from, to) = arena(&mut world, 1);
        world.relocate(1, map, from.to_array());
        world.relocate(2, map, to.to_array());
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(
            1,
            Up::Swing {
                target: net::Target::Hero(2),
                action: 401,
                guards: false,
            },
        );
        land(&mut world);
        let hits = target
            .try_iter()
            .filter(|msg| matches!(msg, Down::Struck { id: 2, .. }))
            .count();
        assert_eq!(hits, 2);
        world.kill_hero(1, world.now());
        assert_eq!(world.players[&1].fight.status.clones, 0);
    }

    #[test]
    fn market_accepts_support_but_rejects_offensive_ground_casts_before_payment() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join_class(&mut world, 1, "Market", net::Role::Player, 100);
        let map = map("market");
        let at = world.nearest_walkable(map, IVec2::new(100, 100)).unwrap();
        world.relocate(1, map, at.to_array());
        let p = world.players.get_mut(&1).unwrap();
        p.hero.mp = 500;
        world.handle(
            1,
            Up::Cast {
                skill: 1120,
                aim: net::Aim::Ground(at.as_vec2().to_array()),
                from: HERE,
                guards: false,
            },
        );
        assert_eq!(world.players[&1].hero.mp, 500);
        world.handle(
            1,
            Up::Cast {
                skill: 1005,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        assert!(world.players[&1].hero.mp < 500);
    }

    #[test]
    fn the_server_decides_what_a_spell_does() {
        use net::SkillImpact::*;
        let Some(mut world) = test_world() else {
            return;
        };
        let caster = join_class(&mut world, 1, "Caster", net::Role::Player, 100);
        let target = join(&mut world, 2, "Target");
        let thunder = net::Up::Cast {
            skill: 1000,
            aim: net::Aim::Role(net::Target::Hero(2)),
            from: HERE,
            guards: false,
        };
        // Where heroes may not fight, it hurts no one.
        world.handle(1, thunder.clone());
        land(&mut world);
        assert!(
            !target
                .try_iter()
                .any(|msg| matches!(msg, Down::Struck { .. }))
        );

        let (map, from, to) = arena(&mut world, 8);
        world.relocate(1, map, from.to_array());
        world.relocate(2, map, to.to_array());
        world.players.get_mut(&2).unwrap().hero.protected_until = world.now() as u64 + 5000;
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(1, thunder.clone());
        land(&mut world);
        assert!(
            !target
                .try_iter()
                .any(|msg| matches!(msg, Down::Struck { .. }))
        );

        world.players.get_mut(&2).unwrap().hero.protected_until = 0;
        let (hp, mp) = (world.players[&2].hero.hp, world.players[&1].hero.mp);
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(1, thunder.clone());
        assert!(world.players[&1].hero.mp < mp, "it pays for it");
        // Too soon again: refused.
        world.handle(1, thunder.clone());
        land(&mut world);
        let struck: Vec<_> = target
            .try_iter()
            .filter_map(|msg| match msg {
                Down::Struck {
                    id: 2,
                    by: net::Target::Hero(1),
                    damage,
                    hp,
                } => Some((damage, hp)),
                _ => None,
            })
            .collect();
        assert_eq!(struck.len(), 1);
        assert_eq!(struck[0].1, hp - struck[0].0);
        assert!(caster.try_iter().any(|msg| matches!(
            msg,
            Down::SkillImpact {
                id: 2,
                by: 1,
                impact: Damage(_),
                ..
            }
        )));

        // A skill it doesn't know does nothing.
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(
            1,
            net::Up::Cast {
                skill: 1045,
                aim: net::Aim::Role(net::Target::Hero(2)),
                from: HERE,
                guards: false,
            },
        );
        land(&mut world);
        let late: Vec<_> = target
            .try_iter()
            .filter(|msg| matches!(msg, Down::Struck { .. }))
            .collect();
        assert!(late.is_empty(), "{late:?}");

        let max = world.players[&2].stats().max_hp;
        world.players.get_mut(&2).unwrap().hero.hp = 1;
        world.players.get_mut(&1).unwrap().fight.rest();
        world
            .players
            .get_mut(&1)
            .unwrap()
            .fight
            .status
            .cooldowns
            .clear();
        world.handle(
            1,
            net::Up::Cast {
                skill: 1005,
                aim: net::Aim::Role(net::Target::Hero(2)),
                from: HERE,
                guards: false,
            },
        );
        land(&mut world);
        assert!(world.players[&2].hero.hp > 1 && world.players[&2].hero.hp <= max);

        world.kill_hero(2, world.now());
        assert!(target.try_iter().any(|msg| matches!(msg, Down::Died(2))));
        world.players.get_mut(&1).unwrap().fight.rest();
        world
            .players
            .get_mut(&1)
            .unwrap()
            .fight
            .status
            .cooldowns
            .clear();
        world.handle(1, thunder);
        land(&mut world);
        assert!(
            !target
                .try_iter()
                .any(|msg| matches!(msg, Down::Struck { .. }))
        );
    }

    #[test]
    fn practice_targets_stand_still_and_never_hit_back() {
        let Some(mut world) = test_world() else {
            return;
        };
        // Keep only passive practice targets so nearby roaming monsters do not flake the test.
        world
            .monsters
            .retain(|_, m| world.kinds[&world.spawns[m.spawn].kind].passive);
        let _hero = join(&mut world, 1, "Trainee");
        for key in ["stake", "dummy"] {
            let id = *world
                .monsters
                .iter()
                .find(|(_, m)| world.spawns[m.spawn].kind == key)
                .map(|(id, _)| id)
                .unwrap_or_else(|| panic!("no {key} by the start"));
            let (map, cell) = (world.monsters[&id].map, world.monsters[&id].cell);
            world.relocate(1, map, cell.to_array());
            let (hp, exp) = (world.players[&1].hero.hp, world.players[&1].hero.exp);
            world.hurt_monster(1, id, 500, None, false, false);
            for step in 1..40 {
                world.tick(world.now() + f64::from(step) * 100.0);
            }
            let m = &world.monsters[&id];
            assert!(
                m.hp < m.life && m.target.is_none() && m.cell == cell,
                "{key} stays put"
            );
            assert_eq!(
                (world.players[&1].hero.hp, world.players[&1].hero.exp),
                (hp, exp),
                "{key} neither hurts nor pays"
            );
        }
    }

    #[test]
    fn monsters_hurt_heroes_but_hits_and_kills_give_no_experience() {
        let Some(mut world) = test_world() else {
            return;
        };
        let hero = join(&mut world, 1, "Hunter");
        let monster = *world
            .monsters
            .iter()
            .find(|(_, m)| {
                let kind = &world.kinds[&world.spawns[m.spawn].kind];
                m.hp > 0 && !kind.passive && !kind.guard
            })
            .unwrap()
            .0;
        let at = world.monsters[&monster].cell;
        let map = world.monsters[&monster].map;
        world.relocate(1, map, at.to_array());
        let life = world.monsters[&monster].hp;
        world.handle(
            1,
            Up::Swing {
                target: net::Target::Monster(monster),
                action: 0,
                guards: false,
            },
        );
        land(&mut world);
        assert!(
            world.monsters[&monster].hp < life,
            "a swing lands on the server"
        );
        world.monsters.get_mut(&monster).unwrap().hp = life;
        let hp = world.players[&1].hero.hp;
        world.monster_swings(
            monster,
            net::Target::Hero(1),
            rules::skill::BLOW_MS,
            world.now(),
        );
        land(&mut world);
        let after = world.players[&1].hero.hp;
        assert!(after < hp, "a monster's blow lands on the server");
        assert!(hero.try_iter().any(|msg| matches!(msg, Down::Struck { id: 1, by: net::Target::Monster(m), .. } if m == monster)));

        // Hitting/killing does not add XP to the gauge; a kill in a timed XP skill stretches it.
        let now = world.now();
        world.players.get_mut(&1).unwrap().fight.status.xp = 10;
        world.players.get_mut(&1).unwrap().fight.status.active_xp = Some(
            rules::status::ActiveXp::new(rules::skill::SUPERMAN, now, 20_000.0),
        );
        world.hurt_monster(1, monster, u32::MAX, None, false, false);
        assert_eq!(world.players[&1].hero.exp, 0);
        assert_eq!(world.players[&1].hero.level, 1);
        assert_eq!(world.players[&1].fight.status.xp, 10);
        assert_eq!(
            world.players[&1].fight.status.active_xp.map(|xp| xp.until),
            Some(now + 20_000.0 + rules::skill::XP_KO_BASE_MS),
        );
        world.fight_tick(world.now());
        assert!(
            hero.try_iter()
                .any(|msg| matches!(msg, Down::Vitals { .. }))
        );

        // Periodic XP ticks pause on the market map and resume outside it.
        let home = world.players[&1].hero.cell;
        let before_market = world.players[&1].fight.status.xp;
        let t0 = world.now();
        world.players.get_mut(&1).unwrap().fight.xp_at = t0;
        world.relocate(1, self::map("market"), [215, 218]);
        world.fight_tick(t0 + rules::skill::XP_TICK_MS * 3.0);
        assert_eq!(world.players[&1].fight.status.xp, before_market);
        world.relocate(1, map, home);
        world.fight_tick(t0 + rules::skill::XP_TICK_MS * 4.0);
        assert_eq!(world.players[&1].fight.status.xp, before_market + 1);

        // Life gone, it dies by the server's word and clears XP.
        world.players.get_mut(&1).unwrap().fight.status.xp = 50;
        world.players.get_mut(&1).unwrap().hero.hp = 1;
        let other = *world.players[&1]
            .monsters
            .iter()
            .find(|&id| {
                let m = &world.monsters[id];
                let kind = &world.kinds[&world.spawns[m.spawn].kind];
                m.hp > 0 && !kind.passive && !kind.guard
            })
            .unwrap();
        let at = world.monsters[&other].cell;
        world.relocate(1, map, at.to_array());
        world.players.get_mut(&1).unwrap().hero.protected_until = 0;
        world.monster_swings(
            other,
            net::Target::Hero(1),
            rules::skill::BLOW_MS,
            world.now(),
        );
        land(&mut world);
        assert!(world.players[&1].dead());
        assert_eq!(world.players[&1].fight.status.xp, 0);
        assert_eq!(world.players[&1].fight.status.xp_ready_until, 0.0);
        assert!(world.db.hero("Hunter").unwrap().unwrap().died_at > 0);
    }

    #[test]
    fn city_scrolls_follow_live_revive_points() {
        let Some(mut world) = test_world() else {
            return;
        };
        let inbox = join(&mut world, 1, "Traveler");
        let pharmacist = npc(&world, "twin_city_pharmacist");
        for (key, city) in [
            ("twin_city_gate", "twin_city"),
            ("castle_gate", "phoenix_castle"),
            ("ape_city_gate", "ape_city"),
            ("bird_island_gate", "bird_island"),
            ("desert_city_gate", "desert_city"),
        ] {
            let dest = map(city).get().revive.unwrap();
            let scroll = data::get().items[key];
            assert!(world.npcs[&pharmacist].shop.contains(&scroll), "{key}");
            world.players.get_mut(&1).unwrap().hero.bag[0] = Some([scroll, 1, 0]);
            world.handle(1, Up::Use(net::Spot::Bag(0)));
            let hero = &world.players[&1].hero;
            assert_eq!((hero.map, hero.cell), (dest.map, dest.at), "{key}");
            assert_eq!(hero.bag[0], None);
            assert!(inbox.try_iter().any(|msg| matches!(msg,
                Down::Place { map, cell, .. } if (map, cell) == (dest.map, dest.at))));
        }
        let city = map("ape_city");
        let scroll = data::get().items["ape_city_gate"];
        world.players.get_mut(&1).unwrap().hero.bag[0] = Some([scroll, 2, 0]);
        world.map_revives.insert(city, None);
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        assert_eq!(world.players[&1].hero.bag[0], Some([scroll, 2, 0]));
        assert_eq!(world.players[&1].hero.map, map("desert_city"));

        world.map_revives.insert(city, Some(start()));
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        let hero = &world.players[&1].hero;
        assert_eq!((hero.map, hero.cell), (start().map, start().at));
        assert_eq!(hero.bag[0], Some([scroll, 1, 0]));
    }

    #[test]
    fn heroes_may_only_wear_and_drink_what_they_have() {
        let Some(mut world) = test_world() else {
            return;
        };
        let gm = join_as(&mut world, 1, "Maker", net::Role::GameMaster);
        let _player = join(&mut world, 2, "Plain");
        let potion = data::get().items["stancher"];
        world.handle(2, Up::Command(net::Command::Give([potion, 1, 0])));
        assert!(
            world.players[&2].hero.bag.iter().all(Option::is_none),
            "only a game master gives"
        );
        world.handle(1, Up::Command(net::Command::Give([potion, 1, 0])));
        assert_eq!(world.players[&1].hero.bag[0], Some([potion, 1, 0]));
        let max = world.players[&1].stats().max_hp;
        world.players.get_mut(&1).unwrap().hero.hp = 1;
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        assert_eq!(world.players[&1].hero.hp, 1, "a potion works over time");
        let drunk = world.now();
        world.fight_tick(drunk + 600.0);
        let sip = world.players[&1].hero.hp;
        world.fight_tick(drunk + 5100.0);
        assert!(1 < sip && sip < world.players[&1].hero.hp && world.players[&1].hero.hp <= max);
        world.handle(1, Up::Command(net::Command::Give([potion, 1, 0])));
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        assert!(
            world.players[&1].hero.bag[0].is_some(),
            "the next one waits"
        );
        world.players.get_mut(&1).unwrap().hero.bag[0] = None;
        assert_eq!(world.players[&1].hero.bag[0], None);
        drop(gm);

        world.handle(
            2,
            Up::Command(net::Command::Become {
                profession: 10,
                level: 130,
                exp: 0,
                hp: 1,
                mp: 0,
                xp: 0,
            }),
        );
        assert_eq!(world.players[&2].hero.level, 1);
        world.handle(
            1,
            Up::Command(net::Command::Become {
                profession: 15,
                level: 130,
                exp: 0,
                hp: 1,
                mp: 0,
                xp: 0,
            }),
        );
        assert_eq!(
            (
                world.players[&1].hero.profession,
                world.players[&1].hero.level
            ),
            (15, 130)
        );
        world.handle(1, Up::Command(net::Command::Refill));
        let p = &world.players[&1];
        assert_eq!((p.hero.hp, p.hero.mp), (p.stats().max_hp, p.stats().max_mp));
    }

    #[test]
    fn the_alternate_set_is_worn_over_the_main_one_and_kept() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _gm = join_as(&mut world, 1, "Maker", net::Role::GameMaster);
        let head = net::Spot::Worn(net::Gear::Head);
        world.handle(
            1,
            Up::Command(net::Command::Become {
                profession: 25,
                level: 130,
                exp: 0,
                hp: 1,
                mp: 0,
                xp: 0,
            }),
        );
        for helm in [111009, 111019] {
            world.handle(1, Up::Command(net::Command::Give([helm, 1, 0])));
        }
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        world.handle(1, Up::WearAlt(true));
        assert_eq!(world.players[&1].inv().worn(net::Gear::Head), Some(111009));
        world.handle(
            1,
            Up::Swap {
                from: net::Spot::Bag(2),
                to: net::Spot::Alt(net::Gear::Head),
            },
        );
        let inv = world.players[&1].inv();
        assert_eq!(
            (inv.worn(net::Gear::Head), inv.get(head)),
            (
                Some(111019),
                Some(rules::gear::Stack {
                    id: 111009,
                    amount: 1,
                    bless: 0,
                    bound: false,
                })
            )
        );

        world.db.save(&world.players[&1].hero).unwrap();
        let kept = world.db.hero("Maker").unwrap().unwrap();
        assert!(kept.alt_on);
        assert_eq!(
            (kept.worn[0], kept.alt[0]),
            (Some([111009, 1, 0]), Some([111019, 1, 0]))
        );
        world.handle(1, Up::WearAlt(false));
        assert_eq!(world.players[&1].inv().worn(net::Gear::Head), Some(111009));
    }

    #[test]
    fn ghosts_can_only_walk_after_rising() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _hero = join(&mut world, 1, "Walker");
        let (map, from, _) = arena(&mut world, 1);
        let to = from + IVec2::X;
        world.relocate(1, map, from.to_array());
        let now = world.now();
        world.players.get_mut(&1).unwrap().hero.died_at = now as u64;
        let step = |step| Up::Move {
            cell: to.to_array(),
            step,
        };
        world.handle(1, step(net::Step::Walk));
        assert_eq!(world.players[&1].cell(), from);
        world.players.get_mut(&1).unwrap().hero.died_at -= GHOST_MS as u64;
        for gait in [net::Step::Jump, net::Step::Run, net::Step::Charge] {
            world.handle(1, step(gait));
            assert_eq!(world.players[&1].cell(), from);
        }
        let now = world.now();
        let p = world.players.get_mut(&1).unwrap();
        (p.moved_at, p.move_savings) = (now, RUN_CELL_MS);
        world.handle(1, step(net::Step::Walk));
        assert_eq!(world.players[&1].cell(), from);
        let p = world.players.get_mut(&1).unwrap();
        p.move_savings = 2.0 * GHOST_CELL_MS;
        world.handle(1, step(net::Step::Walk));
        assert_eq!(world.players[&1].cell(), to);
        let diagonal = to + IVec2::Y;
        world.handle(
            1,
            Up::Move {
                cell: diagonal.to_array(),
                step: net::Step::Walk,
            },
        );
        let p = &world.players[&1];
        assert_eq!(p.cell(), diagonal);
        assert!(p.move_savings >= (2.0 - std::f64::consts::SQRT_2) * GHOST_CELL_MS - 0.01);
    }

    #[test]
    fn only_ghosts_taoists_and_monks_hear_the_dead() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _speaker = join(&mut world, 1, "Speaker");
        let living = join(&mut world, 2, "Living");
        let ghost = join(&mut world, 3, "Ghost");
        let monk = join_class(&mut world, 4, "Monk", net::Role::Player, 65);
        let tao = join_class(&mut world, 5, "Tao", net::Role::Player, 142);
        for (id, p) in &mut world.players {
            p.team = Some(1);
            if matches!(*id, 1 | 3) {
                p.hero.died_at = 1;
            }
        }
        let say = |channel, to: &str| Up::Say {
            channel,
            to: to.into(),
            body: "Hello".into(),
        };
        let heard = |rx: &Receiver<Down>| rx.try_iter().any(|m| matches!(m, Down::Said { .. }));
        for channel in [net::TALK_CHAT, net::GHOST_CHAT] {
            world.handle(1, say(channel, ""));
            assert!(!heard(&living));
            for rx in [&ghost, &monk, &tao] {
                assert!(rx.try_iter().any(|msg| matches!(
                    msg,
                    Down::Said {
                        channel: net::GHOST_CHAT,
                        ..
                    }
                )));
            }
        }
        for channel in [net::WORLD_CHAT, net::BROADCAST_CHAT, net::TEAM_CHAT] {
            world.handle(1, say(channel, ""));
        }
        world.handle(1, say(net::WHISPER_CHAT, "Monk"));
        assert!(!heard(&living) && !heard(&ghost) && !heard(&monk) && !heard(&tao));
        world.players.get_mut(&1).unwrap().hero.died_at = 0;
        for id in [1, 4, 5] {
            world.handle(id, say(net::GHOST_CHAT, ""));
        }
        assert!(!heard(&living) && !heard(&ghost) && !heard(&monk) && !heard(&tao));
        world.handle(1, say(net::TALK_CHAT, ""));
        assert!(heard(&living));
    }

    #[test]
    fn whispers_report_offline_targets_and_exchange_details_across_maps() {
        let Some(mut world) = test_world() else {
            return;
        };
        let alice = join(&mut world, 1, "Alice");
        let bob = join(&mut world, 2, "Bob");
        let other_map = data::get()
            .maps()
            .map(|(id, _)| id)
            .find(|&m| m != world.players[&1].hero.map)
            .unwrap();
        {
            let b = world.players.get_mut(&2).unwrap();
            b.hero.level = 85;
            b.hero.face = 12;
            b.hero.spouse = Some("Alice".into());
            b.hero.donated = 2_500_000;
            b.hero.map = other_map;
        }
        world.donors.push(net::Donor {
            name: "Bob".into(),
            total: 2_500_000,
            woman: false,
        });

        // Whispering an offline hero sends an offline notice.
        world.handle(
            1,
            Up::Say {
                channel: net::WHISPER_CHAT,
                to: "GhostNobody".into(),
                body: "hello".into(),
            },
        );
        let offline_msgs: Vec<_> = alice.try_iter().collect();
        assert!(offline_msgs.iter().any(|m| matches!(
            m,
            Down::Notice(line) if line.key == "whisper_offline"
        )));
        assert!(offline_msgs.iter().any(|m| matches!(
            m,
            Down::WhisperDetails(d) if d.name == "GhostNobody" && !d.online
        )));

        // Whispering an online hero delivers the message and exchanges details.
        world.handle(
            1,
            Up::Say {
                channel: net::WHISPER_CHAT,
                to: "bob".into(),
                body: "hi".into(),
            },
        );
        let mut alice_details = None;
        for msg in alice.try_iter() {
            if let Down::WhisperDetails(d) = msg {
                alice_details = Some(d);
            }
        }
        let d = alice_details.expect("sender receives target whisper details");
        assert!(d.online);
        assert_eq!(
            (d.id, d.name.as_str(), d.level, d.face, d.nobility_rank),
            (2, "Bob", 85, 12, 1)
        );
        let mut bob_said = None;
        let mut bob_details = None;
        for msg in bob.try_iter() {
            match msg {
                Down::Said {
                    channel: net::WHISPER_CHAT,
                    from,
                    to,
                    body,
                } => {
                    bob_said = Some((from, to, body));
                }
                Down::WhisperDetails(d) => bob_details = Some(d),
                _ => {}
            }
        }
        assert_eq!(bob_said, Some(("Alice".into(), "Bob".into(), "hi".into())));
        assert_eq!(bob_details.map(|d| d.name), Some("Alice".into()));

        // Cross-map ViewEquip succeeds for online heroes.
        world.handle(1, Up::ViewEquip { hero: 2 });
        assert!(
            alice
                .try_iter()
                .any(|m| matches!(m, Down::PeerEquip(e) if e.name == "Bob"))
        );
    }

    #[test]
    fn only_a_previewing_gm_can_move_without_time_saved() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _gm = join_as(&mut world, 1, "Tester", net::Role::GameMaster);
        let _player = join(&mut world, 2, "Runner");
        let (map, from, to) = arena(&mut world, 1);
        for (id, preview, allowed) in [(2, true, false), (1, true, true), (1, false, false)] {
            world.relocate(id, map, from.to_array());
            world.handle(id, Up::Command(net::Command::SpeedPreview(preview)));
            let now = world.now();
            let p = world.players.get_mut(&id).unwrap();
            (p.moved_at, p.move_savings) = (now, 0.0);
            let step = |step| Up::Move {
                cell: to.to_array(),
                step,
            };
            world.handle(id, step(net::Step::Charge));
            assert_eq!(world.players[&id].cell(), from);
            world.handle(id, step(net::Step::Run));
            assert_eq!(world.players[&id].cell(), if allowed { to } else { from });
        }
    }

    #[test]
    fn a_hero_moves_no_quicker_than_it_runs() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _hero = join(&mut world, 1, "Runner");
        let (map, from, _) = arena(&mut world, 1);
        world.relocate(1, map, from.to_array());
        let mut cell = from;
        let mut moved = 0;
        for _ in 0..200 {
            let Some(next) = NEIGHBORS
                .iter()
                .map(|&d| cell + d)
                .find(|&c| c != cell && world.walkable(map, c) && far(c, from) >= far(cell, from))
            else {
                break;
            };
            world.handle(
                1,
                Up::Move {
                    cell: next.to_array(),
                    step: net::Step::Run,
                },
            );
            if world.players[&1].cell() != next {
                break;
            }
            (cell, moved) = (next, moved + 1);
        }
        assert!(moved > 0 && moved < 40, "moved {moved} cells at once");
    }

    #[test]
    fn counter_kill_absorbs_the_blow_then_hits_once_after_the_switch() {
        use rules::skill::{COUNTER_HIT_MS, COUNTER_KILL_ID};
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join(&mut world, 1, "First");
        let _two = join(&mut world, 2, "Second");
        let (map, near, _) = arena(&mut world, 6);
        world.relocate(1, map, near.to_array());
        world.relocate(2, map, near.to_array());
        let p = world.players.get_mut(&2).unwrap();
        p.hero.skills.push((COUNTER_KILL_ID, 4));
        p.fight.status.counter_kill = true;
        world.handle(
            1,
            Up::Swing {
                target: net::Target::Hero(2),
                action: 401,
                guards: false,
            },
        );
        let now = world.now() + 400.;
        world.rng = 0;
        world.fight_tick(now);
        let messages: Vec<_> = one.try_iter().collect();
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, Down::Countered { by: 2, target: 1 }))
        );
        assert!(!messages.iter().any(|m| matches!(m, Down::Struck { .. })));
        world.fight_tick(now + COUNTER_HIT_MS - 1.);
        assert!(!one.try_iter().any(|m| matches!(m, Down::Struck { .. })));
        world.fight_tick(now + COUNTER_HIT_MS);
        assert_eq!(
            one.try_iter()
                .filter(|m| matches!(
                    m,
                    Down::Struck {
                        by: net::Target::Hero(2),
                        id: 1,
                        damage: 1..,
                        ..
                    }
                ))
                .count(),
            1
        );
    }

    #[test]
    fn swings_and_the_death_lifecycle() {
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join(&mut world, 1, "First");
        let two = join(&mut world, 2, "Second");
        let (map, near, away) = arena(&mut world, 6);
        let close = (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| near + IVec2::new(x, y)))
            .find(|&c| c != near && world.walkable(map, c))
            .unwrap();
        world.relocate(1, map, near.to_array());
        world.relocate(2, map, away.to_array());
        let swing = Up::Swing {
            target: net::Target::Hero(2),
            action: 0,
            guards: false,
        };
        world.handle(1, swing.clone());
        land(&mut world);
        assert!(
            !two.try_iter().any(|msg| matches!(msg, Down::Struck { .. })),
            "out of reach"
        );
        world.relocate(2, map, close.to_array());
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(1, swing.clone());
        world.handle(1, swing);
        land(&mut world);
        assert_eq!(
            one.try_iter()
                .filter(|msg| matches!(
                    msg,
                    Down::Struck {
                        by: net::Target::Hero(1),
                        id: 2,
                        ..
                    }
                ))
                .count(),
            1
        );
        assert_eq!(
            two.try_iter()
                .filter(|msg| matches!(
                    msg,
                    Down::Struck {
                        by: net::Target::Hero(1),
                        id: 2,
                        ..
                    }
                ))
                .count(),
            1
        );

        world.kill_hero(2, world.now());
        world.handle(2, Up::Revive);
        assert!(world.players[&2].dead());
        // Soul Shackle, from a hero that knows it.
        let p = world.players.get_mut(&1).unwrap();
        (p.hero.profession, p.hero.level, p.hero.mp) = (65, 130, 5000);
        p.hero.skills.push((10405, 4));
        p.fight.rest();
        world.handle(
            1,
            Up::Cast {
                skill: 10405,
                aim: net::Aim::Role(net::Target::Hero(2)),
                from: HERE,
                guards: false,
            },
        );
        let saved = world.db.hero("Second").unwrap().unwrap();
        assert!(saved.died_at > 0 && saved.shackled_until > saved.died_at);

        let rejoined = join(&mut world, 3, "second");
        assert!(
            matches!(rejoined.recv().unwrap(), Down::Welcome { hero, .. }
            if hero.died_at == saved.died_at && hero.shackled_until == saved.shackled_until)
        );
        assert!(two.try_iter().any(|msg| matches!(msg, Down::Replaced)));
        // Shackled, it can't be raised or walk away.
        let p = world.players.get_mut(&1).unwrap();
        (p.hero.profession, p.hero.mp) = (105, 5000);
        p.hero.skills.push((1100, 0));
        p.fight.rest();
        world.handle(
            1,
            Up::Cast {
                skill: 1100,
                aim: net::Aim::Role(net::Target::Hero(3)),
                from: HERE,
                guards: false,
            },
        );
        world.handle(
            3,
            Up::Move {
                cell: near.to_array(),
                step: net::Step::Run,
            },
        );
        assert!(world.players[&3].dead());
        assert_eq!(world.players[&3].cell(), close);

        world.players.get_mut(&3).unwrap().hero.shackled_until = 0;
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(
            1,
            Up::Cast {
                skill: 1100,
                aim: net::Aim::Role(net::Target::Hero(3)),
                from: HERE,
                guards: false,
            },
        );
        assert!(
            rejoined
                .try_iter()
                .any(|msg| matches!(msg, Down::Revived(3)))
        );
        world.left(3);
        let _inbox = join(&mut world, 4, "Second");
        assert!(!world.players[&4].dead());
        assert!(!world.players[&4].hurtable(world.now()));
    }

    #[test]
    fn a_game_master_editing_the_world_cannot_be_hurt() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _gm = join_as(&mut world, 1, "Mapper", net::Role::GameMaster);
        let _player = join_as(&mut world, 2, "Player", net::Role::Player);
        for id in [1, 2] {
            world.players.get_mut(&id).unwrap().hero.protected_until = 0;
            world.handle(id, Up::Command(net::Command::Editing(true)));
        }
        assert!(!world.players[&1].hurtable(world.now()));
        assert!(world.players[&2].hurtable(world.now()));
        world.handle(1, Up::Command(net::Command::Editing(false)));
        assert!(world.players[&1].hurtable(world.now()));
    }

    #[test]
    fn pk_modes_pick_targets_and_crimes_turn_names() {
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join(&mut world, 1, "First");
        let two = join(&mut world, 2, "Second");
        let (map, near, close) = arena(&mut world, 1);
        world.relocate(1, map, near.to_array());
        world.relocate(2, map, close.to_array());
        let swing = |world: &mut World, by: u32, at: u32| {
            world.players.get_mut(&by).unwrap().fight.rest();
            world.handle(
                by,
                Up::Swing {
                    target: net::Target::Hero(at),
                    action: 0,
                    guards: false,
                },
            );
            land(world);
            world.players[&at].hero.hp
        };
        let full = world.players[&2].hero.hp;
        for mode in [net::PkMode::Peace, net::PkMode::Capture] {
            world.handle(1, Up::PkMode(mode));
            assert_eq!(
                swing(&mut world, 1, 2),
                full,
                "{mode:?} spares a white name"
            );
        }
        world.handle(1, Up::PkMode(net::PkMode::Team));
        world.players.get_mut(&1).unwrap().team = Some(1);
        world.players.get_mut(&2).unwrap().team = Some(1);
        assert_eq!(swing(&mut world, 1, 2), full, "team mode spares teammates");
        world.players.get_mut(&2).unwrap().team = None;
        assert!(swing(&mut world, 1, 2) < full);
        let blue = net::Infamy {
            points: 0,
            crime: true,
        };
        assert!(
            two.try_iter()
                .any(|m| matches!(m, Down::Infamy { id: 1, infamy } if infamy == blue))
        );

        // A blue name may be captured, and attacking it is no crime.
        world.handle(2, Up::PkMode(net::PkMode::Capture));
        let before = world.players[&1].hero.hp;
        assert!(swing(&mut world, 2, 1) < before);
        assert!(!world.players[&2].infamy(world.now()).crime);

        world.players.get_mut(&2).unwrap().hero.hp = 1;
        swing(&mut world, 1, 2);
        assert!(world.players[&2].dead());
        assert_eq!(world.players[&1].hero.pk_points, rules::pk::KILL_POINTS);

        let now = world.now();
        world.fight_tick(now + rules::pk::CRIME_MS + 5000.0);
        assert!(
            one.try_iter()
                .any(|m| matches!(m, Down::Infamy { id: 1, infamy }
            if infamy == net::Infamy { points: rules::pk::KILL_POINTS, crime: false }))
        );
        world.fight_tick(now + rules::pk::DECAY_MS);
        assert_eq!(
            world.players[&1].hero.pk_points,
            rules::pk::KILL_POINTS - rules::pk::DECAY
        );
        world.players.get_mut(&1).unwrap().hero.map = self::map("jail");
        world.fight_tick(now + 2.0 * rules::pk::DECAY_MS);
        assert_eq!(
            world.players[&1].hero.pk_points,
            rules::pk::KILL_POINTS - rules::pk::DECAY - rules::pk::JAIL_DECAY
        );
    }

    #[test]
    fn black_names_rise_in_jail_where_nobody_cares_and_the_warden_frees_the_reformed() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join(&mut world, 1, "First");
        let two = join(&mut world, 2, "Second");
        let (map, near, close) = arena(&mut world, 1);
        world.relocate(1, map, near.to_array());
        world.relocate(2, map, close.to_array());
        let kill = |world: &mut World, by: u32, id: u32| {
            world.players.get_mut(&id).unwrap().hero.hp = 1;
            world.players.get_mut(&by).unwrap().fight.rest();
            world.handle(
                by,
                Up::Swing {
                    target: net::Target::Hero(id),
                    action: 0,
                    guards: false,
                },
            );
            land(world);
            assert!(world.players[&id].dead());
            world.players.get_mut(&id).unwrap().hero.died_at -= u64::from(net::REVIVE_MS) + 5000;
            world.handle(id, Up::Revive);
            assert!(!world.players[&id].dead());
        };
        world.handle(2, Up::Team(TeamAction::Create));
        world.players.get_mut(&2).unwrap().hero.pk_points = rules::pk::BLACK;
        world.players.get_mut(&2).unwrap().hero.hp = 1;
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(
            1,
            Up::Swing {
                target: net::Target::Hero(2),
                action: 0,
                guards: false,
            },
        );
        land(&mut world);
        assert_eq!(
            world.players[&1].hero.pk_points, 0,
            "a black name is no innocent"
        );
        assert!(
            world.players[&2].jailed()
                && !world.players[&2].dead()
                && world.players[&2].team.is_none()
        );
        assert!(two.try_iter().any(|m| matches!(m, Down::Revived(2))));
        world.handle(2, Up::Team(TeamAction::Create));
        assert!(world.players[&2].team.is_none());

        // In jail a kill earns nothing, the dead rise there, and a white name stays white.
        let jail = jail();
        world.relocate(1, jail.map, jail.at);
        world.players.get_mut(&1).unwrap().hero.pk_points = 0;
        kill(&mut world, 2, 1);
        assert_eq!(world.players[&2].hero.pk_points, rules::pk::BLACK);
        assert!(!world.players[&2].infamy(world.now()).crime);
        assert!(world.players[&1].jailed());

        let warden = npc(&world, "jail_warden");
        world.place_player(2, jail.map, [35, 70]);
        world.refresh(2);
        let _ = two.try_iter().count();
        world.handle(2, Up::NpcTalk(warden));
        world.handle(
            2,
            Up::NpcReply {
                option: 1,
                input: String::new(),
            },
        );
        assert!(world.players[&2].jailed());
        world.players.get_mut(&2).unwrap().hero.pk_points = rules::pk::BLACK - 1;
        world.handle(2, Up::NpcTalk(warden));
        world.handle(
            2,
            Up::NpcReply {
                option: 1,
                input: String::new(),
            },
        );
        assert_eq!(world.players[&2].hero.map, self::map("twin_city"));

        // Captain Ali takes only white names to visit.
        world.relocate(2, self::map("twin_city"), [384, 253]);
        world.players.get_mut(&2).unwrap().hero.silver = 5000;
        world.handle(2, Up::NpcTalk(npc(&world, "captain_ali")));
        world.handle(
            2,
            Up::NpcReply {
                option: 1,
                input: String::new(),
            },
        );
        assert!(!world.players[&2].jailed());
        world.players.get_mut(&2).unwrap().hero.pk_points = rules::pk::RED - 1;
        world.handle(2, Up::NpcTalk(npc(&world, "captain_ali")));
        world.handle(
            2,
            Up::NpcReply {
                option: 1,
                input: String::new(),
            },
        );
        assert!(world.players[&2].jailed());
    }

    #[test]
    fn npc_dialog_visibility_branching_input_and_range() {
        let Some(mut world) = test_world() else {
            return;
        };
        let at = IVec2::from_array(start().at) + IVec2::new(2, 0);
        world.add_npc(Npc::new(
            9001,
            "Guide",
            28,
            0,
            start().map,
            at,
            |_hero, opt, input| match opt {
                0 => Reply::Show(
                    npc::DialogBuilder::new()
                        .face(1)
                        .text("Welcome!")
                        .option(1, "Bana soru sor.")
                        .close("Goodbye.")
                        .build(),
                ),
                1 => Reply::Show(
                    npc::DialogBuilder::new()
                        .face(1)
                        .text("Type your name:")
                        .input(2, 16, "Name")
                        .close("Cancel")
                        .build(),
                ),
                2 => Reply::Show(
                    npc::DialogBuilder::new()
                        .face(1)
                        .text(net::Line::new(format!("Hello, {input}!")))
                        .close("Tamam.")
                        .build(),
                ),
                _ => Reply::Close,
            },
        ));

        let inbox = join(&mut world, 1, "Hero");
        let seen: Vec<_> = inbox.try_iter().collect();
        assert!(seen.iter().any(
            |m| matches!(m, Down::NpcAppear { id: 9001, name: Some(name), look: 28, .. } if name == "Guide")
        ));

        // Talk opens page 0.
        world.handle(1, Up::NpcTalk(9001));
        assert!(matches!(inbox.try_recv().unwrap(), Down::NpcGreet { .. }));
        assert!(matches!(
            inbox.try_recv().unwrap(),
            Down::NpcDialog(d) if d.face == Some(1) && d.text == ["Welcome!".into()] && d.options.len() == 2
        ));

        // Option 1 opens page with text input.
        world.handle(
            1,
            Up::NpcReply {
                option: 1,
                input: String::new(),
            },
        );
        assert!(matches!(
            inbox.try_recv().unwrap(),
            Down::NpcDialog(d) if d.input.as_ref().is_some_and(|i| i.id == 2 && i.max_len == 16)
        ));

        // Option 2 echoes sanitized text input.
        world.handle(
            1,
            Up::NpcReply {
                option: 2,
                input: "Ali\n".into(),
            },
        );
        assert!(matches!(
            inbox.try_recv().unwrap(),
            Down::NpcDialog(d) if d.text == ["Hello, Ali!".into()]
        ));

        // Close option clears talking_npc and sends NpcDialogClose.
        world.handle(
            1,
            Up::NpcReply {
                option: npc::CLOSE_OPTION,
                input: String::new(),
            },
        );
        assert!(matches!(inbox.try_recv().unwrap(), Down::NpcDialogClose));
        assert!(world.players[&1].talking_npc.is_none());

        // Past TALK_REACH but in view, an open dialog stays open; out of view, it closes.
        world.handle(1, Up::NpcTalk(9001));
        assert!(matches!(inbox.try_recv().unwrap(), Down::NpcGreet { .. }));
        let _ = inbox.try_iter().count();
        let mut cell_where = |apart: &dyn Fn(i32) -> bool| {
            (-VIEW - 12..=VIEW + 12)
                .flat_map(|dx| (-VIEW - 12..=VIEW + 12).map(move |dy| at + IVec2::new(dx, dy)))
                .find(|&c| apart(far(c, at)) && world.walkable(start().map, c))
                .unwrap()
        };
        let in_view = cell_where(&|d| d > npc::TALK_REACH && d <= VIEW);
        let far_cell = cell_where(&|d| d > VIEW);
        world.place_player(1, start().map, in_view.to_array());
        world.refresh(1);
        assert!(!inbox.try_iter().any(|m| matches!(m, Down::NpcDialogClose)));
        assert_eq!(world.players[&1].talking_npc, Some(9001));
        world.place_player(1, start().map, far_cell.to_array());
        world.refresh(1);
        assert!(inbox.try_iter().any(|m| matches!(m, Down::NpcDialogClose)));
        assert!(world.players[&1].talking_npc.is_none());
    }

    #[test]
    fn the_archer_master_is_an_assassin_at_night() {
        // Hours in UTC.
        let night = |hour: f64| npc::assassin_hours(hour * 3_600_000.0);
        assert!(!night(17.99) && night(18.0) && night(23.0) && night(26.99) && !night(27.0));
        let Some(mut world) = test_world() else {
            return;
        };
        let inbox = join(&mut world, 1, "Watcher");
        world.relocate(1, map("job_center"), [38, 53]);
        let archer = npc(&world, "archer_god");
        let seen = |inbox: &Receiver<Down>| -> Vec<(u32, u32)> {
            let shadow = |m| match m {
                Down::NpcShadow { id, look } => Some((id, look)),
                _ => None,
            };
            inbox.try_iter().filter_map(shadow).collect()
        };
        world.turn_archer_master(true);
        world.turn_archer_master(true);
        assert_eq!(seen(&inbox), [(archer, 5101)]);
        assert!(matches!(
            world.npcs[&archer].appearance(),
            Down::NpcAppear { look: 5101, .. }
        ));
        // A game master still edits its day look.
        assert_eq!(world.npcs[&archer].edit().look, 5001);
        world.turn_archer_master(false);
        assert_eq!(seen(&inbox), [(archer, 5001)]);
    }

    #[test]
    fn class_masters_promote_their_own_for_a_level_and_an_item() {
        let Some(mut world) = test_world() else {
            return;
        };
        let inbox = join(&mut world, 1, "Climber");
        world.relocate(1, map("job_center"), [56, 45]);
        fn talk(world: &mut World, inbox: &Receiver<Down>, key: &str) -> net::NpcDialog {
            let id = npc(world, key);
            world.handle(1, Up::NpcTalk(id));
            last(inbox)
        }
        fn pick(world: &mut World, option: u8) {
            let input = String::new();
            world.handle(1, Up::NpcReply { option, input });
        }
        fn last(inbox: &Receiver<Down>) -> net::NpcDialog {
            inbox
                .try_iter()
                .filter_map(|m| match m {
                    Down::NpcDialog(d) => Some(d),
                    _ => None,
                })
                .last()
                .unwrap()
        }
        let dress = |world: &mut World, profession, level| {
            let hero = &mut world.players.get_mut(&1).unwrap().hero;
            (hero.profession, hero.level) = (profession, level);
        };
        let rank = |world: &World| world.players[&1].hero.profession;

        // Too low: nothing to pick, and picking anyway does nothing.
        dress(&mut world, 10, 14);
        assert_eq!(talk(&mut world, &inbox, "trojan_star").options.len(), 1);
        pick(&mut world, 11);
        assert_eq!(rank(&world), 10);
        // Another class's master won't.
        dress(&mut world, 10, 15);
        assert_eq!(talk(&mut world, &inbox, "pirate_lord").options.len(), 1);
        pick(&mut world, 11);
        assert_eq!(rank(&world), 10);
        // The first is free, and a second press of the same option does nothing more.
        dress(&mut world, 10, 130);
        let points = world.players[&1].hero.tree.left(10);
        talk(&mut world, &inbox, "trojan_star");
        pick(&mut world, 11);
        pick(&mut world, 11);
        assert_eq!(rank(&world), 11);
        assert_eq!(world.players[&1].hero.tree.left(11), points + 5);

        // The third takes one Emerald.
        let emerald = data::get().items["emerald"];
        dress(&mut world, 12, 70);
        assert_eq!(talk(&mut world, &inbox, "trojan_star").options.len(), 1);
        pick(&mut world, 13);
        assert_eq!(rank(&world), 12);
        let hero = &mut world.players.get_mut(&1).unwrap().hero;
        hero.bag = vec![None; hero.bag.len().max(40)];
        (hero.bag[3], hero.bag[4]) = (Some([emerald, 1, 0]), Some([emerald, 1, 0]));
        talk(&mut world, &inbox, "trojan_star");
        pick(&mut world, 13);
        assert_eq!(rank(&world), 13);
        let bag = &world.players[&1].hero.bag;
        assert_eq!((bag[3], bag[4]), (None, Some([emerald, 1, 0])));
        assert_eq!(world.db.hero("Climber").unwrap().unwrap().profession, 13);

        // A taoist picks a path; the last rank goes no further.
        dress(&mut world, 101, 40);
        assert_eq!(talk(&mut world, &inbox, "taoist_moon").options.len(), 3);
        pick(&mut world, 112);
        assert_eq!(rank(&world), 101);
        pick(&mut world, 132);
        assert_eq!(rank(&world), 132);
        dress(&mut world, 75, 130);
        assert_eq!(talk(&mut world, &inbox, "pirate_lord").options.len(), 1);
    }

    #[test]
    fn subclass_masters_take_heroes_on_for_study_points() {
        let Some(mut world) = test_world() else {
            return;
        };
        let inbox = join(&mut world, 1, "Student");
        let ask = |world: &mut World, level, study| {
            let hero = &mut world.players.get_mut(&1).unwrap().hero;
            (hero.level, hero.subclasses.study) = (level, study);
            stand_by(world, "sage_master");
            let master = npc(world, "sage_master");
            world.handle(1, Up::NpcTalk(master));
            for _ in 0..2 {
                let input = String::new();
                world.handle(1, Up::NpcReply { option: 1, input });
            }
            inbox.try_iter().for_each(drop);
            world.players[&1].hero.subclasses.clone()
        };
        assert!(ask(&mut world, 69, 1000).joined.is_empty());
        assert!(ask(&mut world, 70, 799).joined.is_empty());
        // Joined once, and paid for once, however often it's picked.
        for left in [200, 1000] {
            let own = ask(&mut world, 70, 1000);
            assert_eq!((own.joined.len(), own.study), (1, left));
            assert_eq!(own.get("sage").unwrap().level, 1);
        }
        let hero = &world.players[&1].hero;
        assert_eq!(hero.subclasses.gift(data::Gift::Penetration), 1);
    }

    #[test]
    fn teleporter_npcs_charge_fare_and_relocate() {
        let Some(mut world) = test_world() else {
            return;
        };
        let inbox = join(&mut world, 1, "Traveler");
        stand_by(&mut world, "twin_city_conductor");
        let seen: Vec<_> = inbox.try_iter().collect();
        assert!(seen.iter().any(|m| matches!(m, Down::NpcAppear { id, key, name: None, .. } if *id == npc(&world, "twin_city_conductor") && key == "twin_city_conductor")));

        // Talk to Conductor with 0 silver: picking Market (option 6) refuses and stays on map 1002.
        world.handle(1, Up::NpcTalk(npc(&world, "twin_city_conductor")));
        assert!(matches!(inbox.try_recv().unwrap(), Down::NpcGreet { .. }));
        assert!(matches!(
            inbox.try_recv().unwrap(),
            Down::NpcDialog(d) if d.face == Some(1) && d.options.len() == 7
        ));
        world.handle(
            1,
            Up::NpcReply {
                option: 6,
                input: String::new(),
            },
        );
        assert!(matches!(
            inbox.try_recv().unwrap(),
            Down::NpcDialog(d) if d.text[0].key == "fare_missing" && d.text[0].with == [net::Arg::Number(100)]
        ));
        assert_eq!(world.players[&1].hero.map, map("twin_city"));

        // Give 250 silver and talk again: option 6 teleports to Market (1036) and deducts 100 silver.
        world.players.get_mut(&1).unwrap().hero.silver = 250;
        world.handle(1, Up::NpcTalk(npc(&world, "twin_city_conductor")));
        assert!(matches!(inbox.try_recv().unwrap(), Down::NpcGreet { .. }));
        let _ = inbox.try_recv().unwrap();
        world.handle(
            1,
            Up::NpcReply {
                option: 6,
                input: String::new(),
            },
        );
        let msgs: Vec<_> = inbox.try_iter().collect();
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Down::Inventory { silver: 150, .. }))
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Down::Place { map, .. } if *map == self::map("market")))
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Down::Entered(m) if *m == map("market")))
        );
        assert!(msgs.iter().any(|m| matches!(m, Down::NpcAppear { id, key, .. } if *id == npc(&world, "market_controller") && key == "market_controller")));
        assert_eq!(world.players[&1].hero.map, map("market"));
        assert_eq!(world.db.hero("Traveler").unwrap().unwrap().silver, 150);

        // Walk near the market controller (45 at 215, 220) and return to Twin City (1002) for free.
        world.place_player(1, map("market"), [215, 218]);
        world.refresh(1);
        let _ = inbox.try_iter().count();
        world.handle(1, Up::NpcTalk(npc(&world, "market_controller")));
        assert!(matches!(inbox.try_recv().unwrap(), Down::NpcGreet { .. }));
        assert!(matches!(inbox.try_recv().unwrap(), Down::NpcDialog(_)));
        world.handle(
            1,
            Up::NpcReply {
                option: 1,
                input: String::new(),
            },
        );
        let msgs: Vec<_> = inbox.try_iter().collect();
        let home = world.home();
        assert!(msgs.iter().any(
            |m| matches!(m, Down::Place { map, cell, .. } if *map == home.map && *cell == home.at)
        ));
        assert_eq!(world.players[&1].hero.map, self::map("twin_city"));
        assert_eq!(world.players[&1].hero.cell, home.at);
        assert_eq!(world.players[&1].hero.silver, 150);

        // Entering the market from Desert City returns to Desert City's revive point.
        world.players.get_mut(&1).unwrap().hero.silver = 100;
        stand_by(&mut world, "desert_city_conductor");
        let _ = inbox.try_iter().count();
        world.handle(1, Up::NpcTalk(npc(&world, "desert_city_conductor")));
        let _ = inbox.try_iter().count();
        world.handle(
            1,
            Up::NpcReply {
                option: 3,
                input: String::new(),
            },
        );
        assert_eq!(world.players[&1].hero.map, self::map("market"));
        assert_eq!(
            world.players[&1].market_from,
            Some(self::map("desert_city"))
        );
        world.place_player(1, map("market"), [215, 218]);
        world.refresh(1);
        let _ = inbox.try_iter().count();
        world.handle(1, Up::NpcTalk(npc(&world, "market_controller")));
        let _ = inbox.try_iter().count();
        world.handle(
            1,
            Up::NpcReply {
                option: 1,
                input: String::new(),
            },
        );
        let desert_revive = world.map_revives[&self::map("desert_city")].unwrap();
        assert_eq!(world.players[&1].hero.map, desert_revive.map);
        assert_eq!(world.players[&1].hero.cell, desert_revive.at);
        assert_eq!(world.players[&1].market_from, None);
    }

    #[test]
    fn market_booth_lists_from_bag_and_bank_sells_and_restores_unsold() {
        use net::{BankSlot::*, BoothAction::*};
        let Some(mut w) = test_world() else { return };
        let b1 = npc(&w, "market_booth_44");
        let b2 = npc(&w, "market_booth_43");
        let booths: Vec<_> = w
            .npcs
            .values()
            .filter(|n| n.booth.is_some())
            .map(|n| (n.key.clone(), n.map, n.cell))
            .collect();
        assert_eq!(booths.len(), 144);
        for (key, map, cell) in booths {
            assert!(w.map(map).unwrap().walkable(cell), "booth {key} blocked");
        }

        let seller_rx = join(&mut w, 1, "Vendor");
        let buyer_rx = join(&mut w, 2, "Shopper");
        let bag_item = [1088001, 1, 0]; // Meteor (1x1)
        let bank_item = [130009, 1, 0]; // Armor (2x3)
        {
            let h = &mut w.players.get_mut(&1).unwrap().hero;
            h.silver = 1000;
            h.bag[0] = Some(bag_item);
            h.bank.tabs[0].slots[0] = Some(bank_item);
            let h2 = &mut w.players.get_mut(&2).unwrap().hero;
            h2.silver = 5000;
        }
        stand_by(&mut w, "market_booth_44");
        let b1_cell = w.npcs[&b1].cell.to_array();
        w.place_player(2, map("market"), b1_cell);
        w.refresh(1);
        w.refresh(2);
        let _ = seller_rx.try_iter().count();
        let _ = buyer_rx.try_iter().count();

        // Open booth 1 while mounted: dismounts automatically and sits.
        w.players.get_mut(&1).unwrap().fight.status.mounted = true;
        w.handle(1, Up::NpcTalk(b1));
        assert!(!w.players[&1].fight.status.mounted);
        assert_eq!(w.players[&1].gesture, rules::hero::SIT);
        assert!(w.players[&1].booth.is_some());
        // Emotes/actions (dance, cool, happy, etc.) do not close the booth.
        w.handle(1, Up::Gesture(160));
        assert_eq!(w.players[&1].gesture, 160);
        assert!(w.players[&1].booth.is_some());
        assert!(
            buyer_rx
                .try_iter()
                .any(|m| matches!(m, Down::BoothSign { npc, sign: Some((1, _)) } if npc == b1))
        );

        // Open bank directly from booth without a bank NPC.
        w.handle(1, Up::Booth(OpenBank));
        assert!(seller_rx.try_iter().any(|m| matches!(m, Down::BankOpen(_))));

        // List bag item at cell 0 for 1200 silver and bank item at cell 2 for 2500 silver.
        w.handle(
            1,
            Up::Booth(Add {
                cell: 0,
                source: Bag(0),
                stack: bag_item,
                price: 1200,
            }),
        );
        w.handle(
            1,
            Up::Booth(Add {
                cell: 2,
                source: Tab(0, 0),
                stack: bank_item,
                price: 2500,
            }),
        );
        assert_eq!(w.players[&1].booth.as_ref().unwrap().items.len(), 2);

        // Locked items cannot be dropped or moved via bank.
        w.handle(
            1,
            Up::Drop {
                slot: 0,
                near: b1_cell,
            },
        );
        assert_eq!(w.players[&1].hero.bag[0], Some(bag_item));
        w.handle(
            1,
            Up::Bank(net::BankAction::Move {
                from: Tab(0, 0),
                to: Tab(0, 50),
                stack: bank_item,
            }),
        );
        assert_eq!(w.players[&1].hero.bank.tabs[0].slots[0], Some(bank_item));

        // Overlapping placement is rejected.
        w.handle(
            1,
            Up::Booth(Add {
                cell: 3,
                source: Bag(0),
                stack: bag_item,
                price: 500,
            }),
        );
        assert_eq!(w.players[&1].booth.as_ref().unwrap().items.len(), 2);

        // Set hawk message and verify sign broadcast.
        let _ = buyer_rx.try_iter().count();
        w.handle(1, Up::Booth(Hawk("Cheap Meteor!".into())));
        assert!(buyer_rx.try_iter().any(|m| matches!(
            m,
            Down::BoothSign { npc, sign: Some((1, msg)) } if npc == b1 && msg == "Cheap Meteor!"
        )));

        // Reprice bank item to 2000 and move bag item to cell 1.
        w.handle(1, Up::Booth(Move { from: 0, to: 1 }));
        w.handle(
            1,
            Up::Booth(Reprice {
                cell: 2,
                price: 2000,
            }),
        );

        // Buyer opens booth 1 and buys the bank item.
        w.handle(2, Up::NpcTalk(b1));
        w.handle(
            2,
            Up::Booth(Buy {
                owner: 1,
                cell: 2,
                stack: bank_item,
                price: 2000,
            }),
        );
        assert_eq!(w.players[&1].hero.silver, 3000);
        assert_eq!(w.players[&2].hero.silver, 3000);
        assert_eq!(w.players[&1].hero.bank.tabs[0].slots[0], None);
        assert!(
            w.players[&2]
                .hero
                .bag
                .iter()
                .flatten()
                .any(|&s| s == bank_item)
        );
        assert_eq!(w.players[&1].booth.as_ref().unwrap().items.len(), 1);
        assert_eq!(w.players[&1].hero.last_booth.len(), 1);

        // Persist seller, close booth, move to booth 2, and restore last setup.
        w.save_all();
        w.handle(1, Up::Booth(Close));
        assert!(w.players[&1].booth.is_none());
        let _ = seller_rx.try_iter().count();
        stand_by(&mut w, "market_booth_43");
        w.handle(1, Up::NpcTalk(b2));
        w.handle(1, Up::Booth(RestoreLast));
        let restored = &w.players[&1].booth.as_ref().unwrap().items;
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].cell, 1);
        assert_eq!(restored[0].stack, bag_item);
        assert_eq!(restored[0].price, 1200);
    }

    #[test]
    fn shared_bank_persists_and_checks_transfers() {
        use net::{BankAction::*, BankSlot::*};
        let Some(mut w) = test_world() else { return };
        let banks: Vec<_> = w
            .npcs
            .values()
            .filter(|n| n.bank)
            .map(|n| {
                assert!(n.shop.is_empty());
                (n.map, n.cell)
            })
            .collect();
        assert!(!banks.is_empty());
        for (map, cell) in banks {
            assert!(w.map(map).unwrap().at(cell).is_some(), "{map} {cell:?}");
        }
        let inbox = join(&mut w, 1, "Saver");
        let stack = [130009, 1, 0];
        let h = &mut w.players.get_mut(&1).unwrap().hero;
        h.silver = 900_000;
        h.bag[0] = Some(stack);
        let transfer = |from, to| Up::Bank(Move { from, to, stack });
        w.handle(1, Up::Bank(Deposit(100_000)));
        assert_eq!(w.players[&1].hero.bank.silver, 0);
        stand_by(&mut w, "twin_city_accessories");
        w.handle(1, Up::NpcTalk(npc(&w, "twin_city_accessories")));
        assert!(
            inbox
                .try_iter()
                .any(|msg| matches!(msg, Down::ShopOpen { items, .. } if items.contains(&151013)))
        );
        w.handle(1, Up::Bank(Deposit(100_000)));
        assert_eq!(w.players[&1].hero.bank.silver, 0);
        stand_by(&mut w, "twin_city_bank");
        w.handle(1, Up::NpcTalk(npc(&w, "twin_city_bank")));
        assert!(inbox.try_iter().any(
            |msg| matches!(msg, Down::BankOpen(b) if b.tabs.len() == 1 && b.tabs[0].slots.len() == 100)
        ));
        w.handle(1, Up::Bank(Deposit(150_000)));
        w.handle(1, Up::Bank(Buy { number: 2 }));
        let h = &w.players[&1].hero;
        assert_eq!((h.silver, h.bank.silver), (650_000, 150_000));
        w.handle(1, Up::Bank(Deposit(600_000)));
        w.handle(1, Up::Bank(Buy { number: 3 }));
        let h = &w.players[&1].hero;
        assert_eq!((h.silver, h.bank.silver), (50_000, 650_000));
        w.handle(1, Up::Bank(Rename(1, "Armor".into())));
        w.handle(1, transfer(Bag(0), Tab(1, 79)));
        w.handle(1, transfer(Bag(0), Tab(3, 0)));
        assert_eq!(w.players[&1].hero.bag[0], Some(stack));
        w.handle(1, transfer(Bag(0), Tab(1, 78)));
        w.players.get_mut(&1).unwrap().hero.bag[0] = Some(stack);
        w.handle(1, transfer(Bag(0), Tab(1, 67)));
        assert_eq!(w.players[&1].hero.bag[0], Some(stack));
        w.players.get_mut(&1).unwrap().hero.bag[0] = None;
        w.handle(1, transfer(Tab(1, 78), Tab(1, 67)));
        w.handle(1, Up::Bank(Rename(1, "  ".into())));
        w.handle(1, transfer(Tab(1, 67), Tab(0, 0)));
        w.handle(1, transfer(Tab(0, 0), Tab(1, 67)));
        let saved = w.db.hero("Saver").unwrap().unwrap();
        assert_eq!(saved.bag.first().copied().flatten(), None);
        assert_eq!(saved.bank.tabs[1].slots[67], Some(stack));
        assert_eq!(saved.bank.tabs[1].name, "Armor");
        w.relocate(1, map("phoenix_castle"), [228, 246]);
        w.handle(1, transfer(Tab(1, 67), Bag(0)));
        assert_eq!(w.players[&1].hero.bag[0], None);
        w.handle(1, Up::NpcTalk(npc(&w, "phoenix_castle_bank")));
        w.handle(1, transfer(Tab(1, 67), Bag(0)));
        w.handle(1, Up::Bank(Withdraw(650_000)));
        for number in 4..=9 {
            w.handle(1, Up::Bank(Buy { number }));
        }
        let saved = w.db.hero("Saver").unwrap().unwrap();
        assert_eq!(saved.bank.tabs.len(), 8);
        assert_eq!(saved.bank.tabs[1].slots[67], None);
        assert_eq!(saved.bag[0], Some(stack));
        assert_eq!((saved.silver, saved.bank.silver), (200_000, 0));
    }

    #[test]
    fn beautician_changes_face_and_persists() {
        let Some(mut w) = test_world() else { return };
        let id = npc(&w, "beautician");
        let n = &w.npcs[&id];
        assert!(n.beautician);
        let (map, cell) = (n.map, n.cell);
        assert!(w.map(map).unwrap().at(cell).is_some(), "{map} {cell:?}");
        let inbox = join(&mut w, 1, "Stylist");
        stand_by(&mut w, "beautician");
        w.handle(1, Up::SetFace(10));
        assert_eq!(w.players[&1].hero.face, 0);
        w.handle(1, Up::NpcTalk(id));
        assert!(inbox.try_iter().any(|m| matches!(m, Down::FaceOpen)));
        // Male hero cannot pick a female face or an invalid ID.
        w.handle(1, Up::SetFace(201));
        w.handle(1, Up::SetFace(0));
        w.handle(1, Up::SetFace(108));
        assert_eq!(w.players[&1].hero.face, 0);
        // Changing face costs 500 silver.
        w.handle(1, Up::SetFace(10));
        assert_eq!(w.players[&1].hero.face, 0);
        w.players.get_mut(&1).unwrap().hero.silver = 700;
        w.handle(1, Up::SetFace(10));
        assert_eq!(w.players[&1].hero.face, 10);
        assert_eq!(w.players[&1].hero.silver, 200);
        assert!(
            inbox
                .try_iter()
                .any(|m| matches!(m, Down::FaceChanged { id: 1, face: 10 }))
        );
        w.db.save(&w.players[&1].hero).unwrap();
        assert_eq!(w.db.hero("Stylist").unwrap().unwrap().face, 10);
    }

    #[test]
    fn barber_changes_hair_and_dyes_change_color() {
        let Some(mut w) = test_world() else { return };
        let id = npc(&w, "twin_city_barber");
        let n = &w.npcs[&id];
        assert!(n.barber);
        let (map, cell) = (n.map, n.cell);
        assert!(w.map(map).unwrap().at(cell).is_some(), "{map} {cell:?}");
        let inbox = join(&mut w, 1, "Haircut");
        stand_by(&mut w, "twin_city_barber");
        w.handle(1, Up::NpcTalk(id));
        // Main dialog opens directly on style page 0: 6 styles + Next + Leave = 8 options.
        assert!(
            inbox
                .try_iter()
                .any(|m| matches!(m, Down::NpcDialog(d) if d.options.len() == 8))
        );
        let reply = |w: &mut World, option: u8| {
            w.handle(
                1,
                Up::NpcReply {
                    option,
                    input: String::new(),
                },
            );
        };
        // Pick style #42 (option 142): fails without 500 silver, then succeeds keeping black (3).
        reply(&mut w, 142);
        assert_eq!(w.players[&1].hero.hair, 0);
        w.players.get_mut(&1).unwrap().hero.silver = 700;
        reply(&mut w, 142);
        assert_eq!(w.players[&1].hero.hair, 342);
        assert_eq!(w.players[&1].hero.silver, 200);
        assert_eq!(w.players[&1].look.head, 119_342);
        assert!(
            inbox
                .try_iter()
                .any(|m| matches!(m, Down::HairChanged { id: 1, hair: 342 }))
        );
        // Dye hair red (1060080 -> color digit 5), violet (1060040 -> 9), white (1060090 -> 4).
        let p = w.players.get_mut(&1).unwrap();
        p.hero.bag[0] = Some([1_060_080, 1, 0]);
        p.hero.bag[1] = Some([1_060_040, 1, 0]);
        p.hero.bag[2] = Some([1_060_090, 1, 0]);
        w.handle(1, Up::Use(net::Spot::Bag(0)));
        assert_eq!(w.players[&1].hero.hair, 542);
        assert_eq!(w.players[&1].hero.bag[0], None);
        assert_eq!(w.players[&1].look.head, 119_542);
        w.handle(1, Up::Use(net::Spot::Bag(1)));
        assert_eq!(w.players[&1].hero.hair, 942);
        w.handle(1, Up::Use(net::Spot::Bag(2)));
        assert_eq!(w.players[&1].hero.hair, 442);
        // Same color dye is not consumed.
        w.players.get_mut(&1).unwrap().hero.bag[0] = Some([1_060_090, 1, 0]);
        w.handle(1, Up::Use(net::Spot::Bag(0)));
        assert_eq!(w.players[&1].hero.bag[0], Some([1_060_090, 1, 0]));
        w.db.save(&w.players[&1].hero).unwrap();
        assert_eq!(w.db.hero("Haircut").unwrap().unwrap().hair, 442);
    }

    #[test]
    fn a_bound_item_stays_with_its_hero() {
        let Some(mut w) = test_world() else { return };
        let _one = join(&mut w, 1, "Owner");
        let _two = join(&mut w, 2, "Friend");
        let sword = [130009, 1, rules::gear::BOUND | 3];
        let hold = |w: &mut World| {
            let hero = &mut w.players.get_mut(&1).unwrap().hero;
            hero.bag = vec![None; net::BAG_SLOTS];
            hero.bag[0] = Some(sword);
        };
        let kept = |w: &World| w.players[&1].hero.bag[0] == Some(sword);
        hold(&mut w);

        // No shop takes it.
        let smith = npc(&w, "twin_city_blacksmith");
        let (city, at) = (w.npcs[&smith].map, w.npcs[&smith].cell + IVec2::X);
        w.relocate(1, city, at.to_array());
        w.relocate(2, city, at.to_array());
        let silver = w.players[&1].hero.silver;
        w.handle(
            1,
            Up::ShopSell {
                npc: smith,
                slot: 0,
            },
        );
        assert!(kept(&w) && w.players[&1].hero.silver == silver);

        // No trade takes it.
        w.handle(1, Up::TradeAsk { hero: 2 });
        w.handle(2, Up::TradeAsk { hero: 1 });
        assert!(w.players[&1].trade.is_some());
        w.handle(1, Up::TradeOffer { slot: 0, cell: 0 });
        assert!(!w.players[&1].is_offered(0));
        w.handle(1, Up::TradeCancel);

        // No stall takes it.
        stand_by(&mut w, "market_booth_44");
        let post = npc(&w, "market_booth_44");
        w.handle(1, Up::NpcTalk(post));
        assert!(w.players[&1].booth.is_some());
        w.handle(
            1,
            Up::Booth(net::BoothAction::Add {
                cell: 0,
                source: net::BankSlot::Bag(0),
                stack: sword,
                price: 10,
            }),
        );
        assert!(w.players[&1].booth.as_ref().unwrap().items.is_empty());
        w.handle(1, Up::Booth(net::BoothAction::Close));

        // Blessed further, it is bound still.
        let gem = data::get().items["super_tortoise_gem"];
        let hero = &mut w.players.get_mut(&1).unwrap().hero;
        hero.bag[3] = Some([gem, 3, 0]);
        assert!(bless(hero, 0, sword, gem));
        let sword = [130009, 1, rules::gear::BOUND | 5];
        assert_eq!((hero.bag[0], hero.bag[3]), (Some(sword), None));

        // It lasts through a save, and dropped, it is gone rather than on the ground.
        w.db.save(&w.players[&1].hero).unwrap();
        assert_eq!(w.db.hero("Owner").unwrap().unwrap().bag[0], Some(sword));
        let near = w.players[&1].hero.cell;
        w.handle(1, Up::Drop { slot: 0, near });
        assert_eq!(w.players[&1].hero.bag[0], None);
        assert!(w.ground.is_empty());
    }

    #[test]
    fn ethereal_blesses_bagged_gear_for_gems_and_blessings_soften_blows() {
        let Some(mut w) = test_world() else {
            return;
        };
        let inbox = join(&mut w, 1, "Pious");
        let _foe = join(&mut w, 2, "Foe");
        let gem = data::get().items["super_tortoise_gem"];
        let armor = |bless| [130009, 1, bless];
        w.players.get_mut(&1).unwrap().hero.bag = vec![None; net::BAG_SLOTS];
        let bag = &mut w.players.get_mut(&1).unwrap().hero.bag;
        (bag[0], bag[2], bag[3]) = (Some(armor(0)), Some([gem, 4, 0]), Some([gem, 1, 0]));
        let ask = |stack| Up::Bless { slot: 0, stack };

        w.handle(1, ask(armor(0)));
        assert_eq!(w.players[&1].hero.bag[0], Some(armor(0)), "not at Ethereal");

        let ethereal = npc(&w, "ethereal");
        let (map, at) = (w.npcs[&ethereal].map, w.npcs[&ethereal].cell);
        w.relocate(1, map, at.to_array());
        w.handle(1, Up::NpcTalk(ethereal));
        assert!(inbox.try_iter().any(|m| matches!(m, Down::BlessOpen)));
        w.handle(1, ask(armor(0)));
        assert!(inbox.try_iter().any(|m| matches!(m, Down::Blessed)));
        let bag = &w.players[&1].hero.bag;
        assert_eq!((bag[0], bag[2], bag[3]), (Some(armor(1)), None, None));
        w.handle(1, ask(armor(1)));
        assert_eq!(w.players[&1].hero.bag[0], Some(armor(1)), "no gems left");

        let bag = &mut w.players.get_mut(&1).unwrap().hero.bag;
        bag[2] = Some([gem, 10, 0]);
        w.handle(1, ask(armor(0)));
        assert_eq!(w.players[&1].hero.bag[2], Some([gem, 10, 0]), "a stale ask");
        for bless in [1, 3, 5, 7] {
            w.handle(1, ask(armor(bless)));
        }
        let bag = &w.players[&1].hero.bag;
        assert_eq!((bag[0], bag[2]), (Some(armor(7)), Some([gem, 1, 0])));
        let saved = w.db.hero("Pious").unwrap().unwrap();
        assert_eq!(saved.bag[0], Some(armor(7)));

        let mut took = |bless| {
            let p = w.players.get_mut(&1).unwrap();
            p.hero.worn = vec![None; net::WORN_SLOTS];
            p.hero.worn[rules::gear::Gear::Body as usize] = Some(armor(bless));
            p.hero.hp = 1_000_000;
            let now = w.now();
            w.hurt_hero(2, 1, 100_000, false, now)
        };
        let (plain, blessed) = (took(0), took(7));
        assert_eq!(blessed, plain * 93 / 100);
    }

    #[test]
    fn marriage_and_divorce_follow_rules_and_persist() {
        let Some(mut w) = test_world() else {
            return;
        };
        let mm = npc(&w, "matchmaker");
        let ls = npc(&w, "love_stone");
        assert!(w.npcs[&mm].marry && !w.npcs[&mm].divorce);
        assert_eq!(w.npcs[&mm].map, map("desert_city"));
        assert_eq!(w.npcs[&mm].cell, IVec2::new(462, 589));
        assert!(w.npcs[&ls].marry && w.npcs[&ls].divorce);
        assert_eq!(w.npcs[&ls].map, map("market"));
        assert_eq!(w.npcs[&ls].cell, IVec2::new(192, 193));

        let in1 = join(&mut w, 1, "Adam");
        let in2 = join(&mut w, 2, "Eve");
        let in3 = join(&mut w, 3, "Bob");
        w.players.get_mut(&1).unwrap().hero.body = 3; // male
        w.players.get_mut(&2).unwrap().hero.body = 1; // female
        w.players.get_mut(&3).unwrap().hero.body = 4; // male
        let reply = |w: &mut World, conn: u32, option: u8| {
            w.handle(
                conn,
                Up::NpcReply {
                    option,
                    input: String::new(),
                },
            );
        };
        let last_dlg = |rx: &Receiver<Down>| {
            rx.try_iter()
                .filter_map(|m| match m {
                    Down::NpcDialog(d) => Some(d),
                    _ => None,
                })
                .last()
                .expect("expected NpcDialog")
        };

        // Put all three beside Matchmaker (Desert City 462,589).
        for id in [1, 2, 3] {
            let at = w.npcs[&mm].cell.to_array();
            w.relocate(id, map("desert_city"), at);
        }
        let _ = in1.try_iter().count();
        let _ = in2.try_iter().count();
        let _ = in3.try_iter().count();

        // Level < 20 rejected.
        w.handle(1, Up::NpcTalk(mm));
        reply(&mut w, 1, OPT_MARRY_ASK);
        assert_eq!(last_dlg(&in1).text[0].key, "marry_level");

        // At level 20, same-sex Bob is excluded, low-level Eve is excluded.
        w.players.get_mut(&1).unwrap().hero.level = 20;
        w.players.get_mut(&3).unwrap().hero.level = 20;
        reply(&mut w, 1, OPT_MARRY_ASK);
        assert_eq!(last_dlg(&in1).text[0].key, "marry_none_near");

        // Bring Eve to level 20; now Eve appears as candidate option 10.
        w.players.get_mut(&2).unwrap().hero.level = 20;
        reply(&mut w, 1, OPT_MARRY_ASK);
        let pick = last_dlg(&in1);
        assert_eq!(pick.text[0].key, "marry_pick");
        assert_eq!(pick.options.len(), 2); // Eve + leave
        assert_eq!(pick.options[0].text.say(), "Eve");

        // Propose and decline.
        reply(&mut w, 1, OPT_CANDIDATE_BASE);
        assert!(
            in2.try_iter()
                .any(|m| matches!(m, Down::MarryRequest { from: 1, .. }))
        );
        w.handle(
            2,
            Up::MarryReply {
                from: 1,
                accept: false,
            },
        );
        assert!(
            in1.try_iter()
                .any(|m| matches!(m, Down::Notice(l) if l.key == "marry_declined"))
        );
        assert_eq!(w.players[&1].hero.spouse, None);
        assert_eq!(w.players[&2].hero.spouse, None);

        // Propose and expire.
        reply(&mut w, 1, OPT_MARRY_ASK);
        reply(&mut w, 1, OPT_CANDIDATE_BASE);
        w.tick(w.now() + MARRY_REQUEST_MS);
        assert!(
            in2.try_iter()
                .any(|m| matches!(m, Down::MarryRequestGone(1)))
        );
        w.handle(
            2,
            Up::MarryReply {
                from: 1,
                accept: true,
            },
        );
        assert_eq!(w.players[&1].hero.spouse, None);

        // Propose and accept -> married and saved in DB!
        let _ = in1.try_iter().count();
        let _ = in2.try_iter().count();
        reply(&mut w, 1, OPT_MARRY_ASK);
        reply(&mut w, 1, OPT_CANDIDATE_BASE);
        w.handle(
            2,
            Up::MarryReply {
                from: 1,
                accept: true,
            },
        );
        assert_eq!(w.players[&1].hero.spouse.as_deref(), Some("Eve"));
        assert_eq!(w.players[&2].hero.spouse.as_deref(), Some("Adam"));
        assert_eq!(
            w.db.hero("Adam").unwrap().unwrap().spouse.as_deref(),
            Some("Eve")
        );
        assert_eq!(
            w.db.hero("Eve").unwrap().unwrap().spouse.as_deref(),
            Some("Adam")
        );
        assert!(
            in1.try_iter()
                .any(|m| matches!(m, Down::Spouse { id: 1, spouse: Some(ref s) } if s == "Eve"))
        );
        assert!(
            in2.try_iter()
                .any(|m| matches!(m, Down::Spouse { id: 2, spouse: Some(ref s) } if s == "Adam"))
        );

        // Matchmaker does NOT offer divorce.
        w.handle(1, Up::NpcTalk(mm));
        let dlg = last_dlg(&in1);
        assert_eq!(dlg.text[0].key, "marry_already");
        assert!(!dlg.options.iter().any(|o| o.id == OPT_DIVORCE_ASK));

        // Love Stone offers divorce and requires 3 Meteors (here across separate/stacked slots).
        w.relocate(1, map("market"), w.npcs[&ls].cell.to_array());
        w.handle(1, Up::NpcTalk(ls));
        let dlg = last_dlg(&in1);
        assert!(dlg.options.iter().any(|o| o.id == OPT_DIVORCE_ASK));
        reply(&mut w, 1, OPT_DIVORCE_ASK);
        assert_eq!(last_dlg(&in1).text[0].key, "divorce_confirm");
        reply(&mut w, 1, OPT_DIVORCE_YES);
        assert_eq!(last_dlg(&in1).text[0].key, "divorce_meteors");
        assert_eq!(w.players[&1].hero.spouse.as_deref(), Some("Eve"));

        // Give 2 Meteors: still not enough.
        w.players.get_mut(&1).unwrap().hero.bag[0] = Some([METEOR_ID, 2, 0]);
        reply(&mut w, 1, OPT_DIVORCE_YES);
        assert_eq!(last_dlg(&in1).text[0].key, "divorce_meteors");

        // Give 1 more Meteor in a second slot, then divorce while Eve is online.
        w.players.get_mut(&1).unwrap().hero.bag[1] = Some([METEOR_ID, 1, 0]);
        reply(&mut w, 1, OPT_DIVORCE_YES);
        assert_eq!(last_dlg(&in1).text[0].key, "divorce_done");
        assert_eq!(w.players[&1].hero.bag[0], None);
        assert_eq!(w.players[&1].hero.bag[1], None);
        assert_eq!(w.players[&1].hero.spouse, None);
        assert_eq!(w.players[&2].hero.spouse, None);
        assert_eq!(w.db.hero("Adam").unwrap().unwrap().spouse, None);
        assert_eq!(w.db.hero("Eve").unwrap().unwrap().spouse, None);
        assert!(
            in2.try_iter()
                .any(|m| matches!(m, Down::Notice(l) if l.key == "divorce_told"))
        );

        // Re-marry at Love Stone, log Eve out, divorce offline!
        w.relocate(2, map("market"), w.npcs[&ls].cell.to_array());
        w.handle(1, Up::NpcTalk(ls));
        reply(&mut w, 1, OPT_MARRY_ASK);
        reply(&mut w, 1, OPT_CANDIDATE_BASE);
        w.handle(
            2,
            Up::MarryReply {
                from: 1,
                accept: true,
            },
        );
        assert_eq!(w.players[&1].hero.spouse.as_deref(), Some("Eve"));
        w.left(2);
        w.players.get_mut(&1).unwrap().hero.bag[0] = Some([METEOR_ID, 4, 0]);
        w.handle(1, Up::NpcTalk(ls));
        reply(&mut w, 1, OPT_DIVORCE_ASK);
        reply(&mut w, 1, OPT_DIVORCE_YES);
        assert_eq!(last_dlg(&in1).text[0].key, "divorce_done");
        assert_eq!(w.players[&1].hero.bag[0], Some([METEOR_ID, 1, 0]));
        assert_eq!(w.players[&1].hero.spouse, None);
        assert_eq!(w.db.hero("Adam").unwrap().unwrap().spouse, None);
        assert_eq!(w.db.hero("Eve").unwrap().unwrap().spouse, None);
    }

    #[test]
    fn shop_npcs_open_buy_sell_and_complete_counterparts() {
        let Some(mut world) = test_world() else {
            return;
        };
        let shops: Vec<_> = world
            .npcs
            .values()
            .filter(|n| !n.shop.is_empty())
            .map(|n| (n.map, n.cell))
            .collect();
        assert!(shops.len() >= 24);
        for (map, cell) in shops {
            assert!(world.map(map).unwrap().at(cell).is_some(), "{map} {cell:?}");
        }

        // Missing class counterparts were added: Assassin lv25 knife in Phoenix Blacksmith (10013),
        // Trojan epic saber in Twin City Blacksmith (5), HeavyRing in Twin City Grocery (1).
        assert!(
            world.npcs[&npc(&world, "phoenix_castle_blacksmith")]
                .shop
                .contains(&613033)
        );
        assert!(
            world.npcs[&npc(&world, "twin_city_blacksmith")]
                .shop
                .contains(&614003)
        );
        assert!(
            world.npcs[&npc(&world, "twin_city_accessories")]
                .shop
                .contains(&151013)
        );

        let smith = npc(&world, "twin_city_blacksmith");
        let inbox = join(&mut world, 1, "Shopper");
        let cell = world.npcs[&smith].cell + IVec2::X;
        world.relocate(1, map("twin_city"), cell.to_array());
        let _ = inbox.try_iter().count();

        // Talking opens the shop with its items.
        world.handle(1, Up::NpcTalk(smith));
        assert!(matches!(inbox.try_recv().unwrap(), Down::NpcGreet { id, .. } if id == smith));
        assert!(
            matches!(inbox.try_recv().unwrap(), Down::ShopOpen { npc, items } if npc == smith && items.contains(&614003) && items.contains(&1050000))
        );

        // Buying without silver fails with notice.
        world.handle(
            1,
            Up::ShopBuy {
                npc: smith,
                item: 1050000,
            },
        );
        assert!(matches!(inbox.try_recv().unwrap(), Down::Notice(line) if line.key == NO_SILVER));

        // Give silver and buy arrows (pack of 500) and a ShadowCrossSaber (614003).
        let arrow_price = data::get().item(1050000).unwrap().price;
        let saber_price = data::get().item(614003).unwrap().price;
        world.players.get_mut(&1).unwrap().hero.silver = arrow_price + saber_price;
        world.handle(
            1,
            Up::ShopBuy {
                npc: smith,
                item: 1050000,
            },
        );
        assert!(
            matches!(inbox.try_recv().unwrap(), Down::Inventory { silver, .. } if silver == saber_price)
        );
        assert_eq!(world.players[&1].hero.bag[0], Some([1050000, 20, 0]));

        world.handle(
            1,
            Up::ShopBuy {
                npc: smith,
                item: 614003,
            },
        );
        assert!(matches!(
            inbox.try_recv().unwrap(),
            Down::Inventory { silver: 0, .. }
        ));
        assert_eq!(world.players[&1].hero.bag[1], Some([614003, 1, 0]));

        // Sell the saber back for a third of its price.
        world.handle(
            1,
            Up::ShopSell {
                npc: smith,
                slot: 1,
            },
        );
        assert!(
            matches!(inbox.try_recv().unwrap(), Down::Inventory { silver, .. } if silver == saber_price / 3)
        );
        assert_eq!(world.players[&1].hero.bag[1], None);
        assert_eq!(
            world.db.hero("Shopper").unwrap().unwrap().silver,
            saber_price / 3
        );
    }

    /// One process plays everyone's game, so no message, however strange, may bring it down.
    #[test]
    fn strange_messages_never_bring_the_server_down() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _odd = join(&mut world, 1, "Odd");
        let _even = join(&mut world, 2, "Even");
        let near = ["twin_city_bank", "twin_city_accessories"];
        let mut seed = 0x9e37_79b9_u32;
        let mut byte = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 24) as u8
        };
        let mut heard = std::collections::HashSet::new();
        for i in 0..40_000 {
            if i % 200 == 0 {
                whole(&mut world);
                stand_by(&mut world, near[i / 200 % near.len()]);
                let hero = &mut world.players.get_mut(&1).unwrap().hero;
                (hero.level, hero.silver) = (100, 1_000_000);
                (hero.bag[0], hero.bag[4]) = (Some([130009, 1, 0]), Some([410009, 1, 0]));
                let now = world.now() + i as f64 * 10.0;
                world.tick(now);
            }
            // Mostly small numbers, as slots, ids and choices are.
            let mut bytes: Vec<u8> = (0..32)
                .map(|_| if byte() % 4 > 0 { byte() % 8 } else { byte() })
                .collect();
            bytes[0] = byte() % 64;
            let Ok(msg) = postcard::from_bytes::<Up>(&bytes) else {
                continue;
            };
            heard.insert(bytes[0]);
            let said = msg.clone();
            let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                world.handle(1, msg);
            }));
            assert!(handled.is_ok(), "{said:?}");
        }
        assert!(heard.len() > 30, "only {} kinds of message", heard.len());
        assert!(world.players.contains_key(&2));
    }

    /// Trading, banking, selling at a stall, dropping and wearing, in any order, neither make
    /// nor lose an item or a coin.
    #[test]
    fn nothing_is_copied_or_lost_between_heroes() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join(&mut world, 1, "One");
        let _two = join(&mut world, 2, "Two");
        let bank = &world.npcs[&npc(&world, "twin_city_bank")];
        let banker = bank.id;
        let bank = (bank.map, (bank.cell + IVec2::X).to_array());
        let flag = world.npcs.values().find(|n| n.booth.is_some()).unwrap();
        let (flag, market) = (flag.id, (flag.map, (flag.cell + IVec2::X * 2).to_array()));
        for id in [1, 2] {
            let hero = &mut world.players.get_mut(&id).unwrap().hero;
            (hero.level, hero.silver, hero.bank.silver) = (100, 5_000, 5_000);
            hero.bag.fill(None);
            // Its starter gear is bound, and gone when dropped.
            hero.worn.fill(None);
            let bless = id;
            for (slot, item) in [(0, 410009), (2, 130009), (4, 410009), (6, 1088001)] {
                hero.bag[slot] = Some([item, 1, bless]);
            }
        }
        // Each hero's items differ in their blessing, so a copy can't hide as another's.
        let wealth = |world: &World| {
            let mut stacks: Vec<net::Stack> = world.ground.values().map(|g| g.stack).collect();
            let mut silver = 0;
            for p in world.players.values() {
                let h = &p.hero;
                silver += u64::from(h.silver) + u64::from(h.bank.silver);
                let tabs = h.bank.tabs.iter().flat_map(|t| &t.slots);
                let all = h.bag.iter().chain(&h.worn).chain(&h.alt).chain(tabs);
                stacks.extend(all.flatten());
            }
            stacks.sort();
            (stacks, silver)
        };
        let before = wealth(&world);
        let mut seed = 0x2545_f491_u32;
        let mut pick = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) as usize % n
        };
        let mut now = world.now();
        let (mut traded, mut sold, mut dropped, mut banked) = (0, 0, 0, 0);
        for i in 0..150_000 {
            if i % 100 == 0 {
                whole(&mut world);
                let (map, cell) = if i / 100 % 2 == 0 { bank } else { market };
                for id in [1, 2] {
                    world.relocate(id, map, cell);
                }
                if i / 100 % 2 == 0 {
                    world.handle(1, Up::NpcTalk(banker));
                    world.handle(2, Up::NpcTalk(banker));
                } else {
                    world.handle(1 + (i / 200 % 2) as u32, Up::NpcTalk(flag));
                }
            }
            now += 5.0;
            if i % 20 == 0 {
                world.tick(now);
            }
            let me = 1 + pick(2) as u32;
            let you = 3 - me;
            let hero = &world.players[&me].hero;
            let full: Vec<usize> = (0..hero.bag.len())
                .filter(|&i| hero.bag[i].is_some())
                .collect();
            let bag = match full.len() {
                n if n > 0 && pick(4) > 0 => full[pick(n)],
                _ => pick(12),
            };
            let place = if pick(2) == 0 {
                net::BankSlot::Bag(bag)
            } else {
                net::BankSlot::Tab(pick(2), pick(12))
            };
            let to = if pick(2) == 0 {
                net::BankSlot::Bag(pick(12))
            } else {
                net::BankSlot::Tab(pick(2), pick(12))
            };
            let held = match place {
                net::BankSlot::Bag(slot) => hero.bag[slot],
                net::BankSlot::Tab(tab, slot) => {
                    hero.bank.tabs.get(tab).and_then(|t| t.slots[slot])
                }
            };
            let silver = 1 + pick(6_000) as u32;
            let msg = match pick(20) {
                0 => Up::TradeAsk { hero: you },
                1 | 2 => Up::TradeOffer {
                    slot: bag,
                    cell: pick(net::TRADE_COLUMNS * net::TRADE_ROWS),
                },
                3 => Up::TradeSilver(silver),
                4 | 5 => Up::TradeAgree(world.trade_revision),
                6 if pick(8) == 0 => Up::TradeCancel,
                7 => Up::Bank(net::BankAction::Deposit(silver)),
                8 => Up::Bank(net::BankAction::Withdraw(silver)),
                9 | 10 if held.is_some() => Up::Bank(net::BankAction::Move {
                    from: place,
                    to,
                    stack: held.unwrap(),
                }),
                11 => Up::Bank(net::BankAction::Tidy(pick(2))),
                12 => Up::Swap {
                    from: net::Spot::Bag(bag),
                    to: net::Spot::Bag(pick(12)),
                },
                13 => {
                    let gear = net::Gear::ALL[pick(6)];
                    Up::Use(match pick(3) {
                        0 => net::Spot::Bag(bag),
                        1 => net::Spot::Worn(gear),
                        _ => net::Spot::Alt(gear),
                    })
                }
                14 => Up::Tidy,
                15 if pick(4) == 0 => Up::Drop {
                    slot: bag,
                    near: hero.cell,
                },
                16 if !world.ground.is_empty() => {
                    let item = *world.ground.keys().min().unwrap();
                    let (map, cell) = (world.ground[&item].map, world.ground[&item].cell);
                    world.relocate(me, map, cell.to_array());
                    Up::PickUp(item)
                }
                17 if held.is_some() => Up::Booth(net::BoothAction::Add {
                    cell: pick(12),
                    source: place,
                    stack: held.unwrap(),
                    price: silver,
                }),
                18 => match world.players[&you].booth.as_ref().map(|b| &b.items[..]) {
                    Some(items) if !items.is_empty() => {
                        let entry = items[pick(items.len())];
                        Up::Booth(net::BoothAction::Buy {
                            owner: you,
                            cell: entry.cell,
                            stack: entry.stack,
                            price: entry.price,
                        })
                    }
                    _ => continue,
                },
                19 => Up::WearAlt(pick(2) == 0),
                _ => continue,
            };
            let mine = |world: &World| {
                let hero = &world.players[&me].hero;
                (hero.silver, hero.bag.iter().flatten().count())
            };
            let (said, had, trading) = (msg.clone(), mine(&world), {
                let trade = &world.players[&me].trade;
                trade.as_ref().is_some_and(|t| !t.offered.is_empty())
            });
            world.handle(me, msg);
            for item in world.ground.values_mut() {
                (item.expires, item.owner) = (f64::INFINITY, None);
            }
            assert_eq!(wealth(&world), before, "after {said:?}");
            let changed = mine(&world) != had;
            match said {
                Up::TradeAgree(_) if trading && changed => traded += 1,
                Up::Booth(net::BoothAction::Buy { .. }) if changed => sold += 1,
                Up::Drop { .. } if changed => dropped += 1,
                Up::Bank(net::BankAction::Move { .. }) if changed => banked += 1,
                _ => {}
            }
        }
        assert!(
            traded.min(sold).min(dropped).min(banked) > 20,
            "{traded} trades, {sold} sales, {dropped} drops, {banked} moves"
        );
    }

    #[test]
    fn only_game_masters_teleport_and_the_banned_stay_out() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _gm = join_as(&mut world, 1, "Master", net::Role::GameMaster);
        let _player = join(&mut world, 2, "Walker");
        let to = start().at;
        let from = world.players[&2].hero.cell;
        let elsewhere = (1..40)
            .map(|d| [to[0] + d, to[1]])
            .find(|&c| world.walkable(start().map, IVec2::from_array(c)) && c != from)
            .unwrap();
        world.handle(
            1,
            Up::Command(net::Command::Teleport {
                map: start().map,
                cell: elsewhere,
            }),
        );
        world.handle(
            2,
            Up::Command(net::Command::Teleport {
                map: start().map,
                cell: elsewhere,
            }),
        );
        assert_eq!(world.players[&1].hero.cell, elsewhere);
        assert_eq!(world.players[&2].hero.cell, from);

        store::set_role(&world.db.0, "Walker@example.org", net::Role::Banned).unwrap();
        let walker = world
            .db
            .0
            .query_row("SELECT account FROM hero WHERE name = 'Walker'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(world.db.banned(walker).unwrap());
    }

    #[test]
    fn steeds_riding_spook_warcry_and_mounted_combat() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _gm = join_as(&mut world, 1, "Rider", net::Role::GameMaster);
        let _peer = join_as(&mut world, 2, "Rival", net::Role::GameMaster);
        let map = start().map;
        let at = start().at;
        let next = NEIGHBORS
            .into_iter()
            .map(|d| IVec2::from_array(at) + d)
            .find(|&c| world.walkable(map, c))
            .expect("start must have a walkable neighbor")
            .to_array();

        // Casting Riding without a steed fails.
        world.handle(
            1,
            Up::Cast {
                skill: rules::skill::RIDING_ID,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        assert!(!world.players[&1].fight.status.mounted);

        // Give Rider a Golden Steed (+12) and Rival a Maroon Steed (+0).
        world.handle(1, Up::Command(net::Command::Give([300172, 1, 0])));
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        assert_eq!(world.players[&1].inv().steed(), Some(300172));
        assert_eq!(world.players[&1].fight.status.vigor, 3000);

        world.handle(2, Up::Command(net::Command::Give([300000, 1, 0])));
        world.handle(2, Up::Use(net::Spot::Bag(0)));
        assert_eq!(world.players[&2].inv().steed(), Some(300000));
        assert_eq!(world.players[&2].fight.status.vigor, 1000);

        // Both mount up via Riding (7001).
        world.handle(
            1,
            Up::Cast {
                skill: rules::skill::RIDING_ID,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        world.handle(
            2,
            Up::Cast {
                skill: rules::skill::RIDING_ID,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        assert!(world.players[&1].fight.status.mounted);
        assert!(world.players[&2].fight.status.mounted);
        assert_eq!(world.players[&1].look.mount, Some(801_0812));
        assert_eq!(world.players[&2].look.mount, Some(801_0000));

        assert_eq!(world.players[&1].effects(world.now()).mount_speed, 1.37);
        assert_eq!(world.players[&2].effects(world.now()).mount_speed, 1.25);

        // Only a charge spends vigor.
        for (cell, step, left) in [
            (next, net::Step::Run, 3000),
            (at, net::Step::Jump, 3000),
            (next, net::Step::Charge, 2998),
        ] {
            world.players.get_mut(&1).unwrap().move_savings = MOVE_SAVINGS_MS;
            world.handle(1, Up::Move { cell, step });
            let rider = &world.players[&1];
            assert_eq!(rider.cell(), IVec2::from_array(cell), "{step:?}");
            assert_eq!(rider.fight.status.vigor, left, "{step:?}");
        }
        // A winded steed doesn't charge, once the client has had time to hear so; it runs and
        // jumps as ever.
        let rider = world.players.get_mut(&1).unwrap();
        rider.fight.spend_vigor(3000, 0.0);
        assert!(rider.fight.status.winded);
        rider.fight.winded_at = f64::NEG_INFINITY;
        for (cell, step, goes) in [
            (at, net::Step::Charge, false),
            (at, net::Step::Jump, true),
            (next, net::Step::Run, true),
        ] {
            world.players.get_mut(&1).unwrap().move_savings = MOVE_SAVINGS_MS;
            world.handle(1, Up::Move { cell, step });
            let there = world.players[&1].cell() == IVec2::from_array(cell);
            assert_eq!(there, goes, "{step:?} winded");
        }

        // Vigor comes back whatever the rider does but charge: a 90th a second, a 30th unridden.
        let now = world.now();
        for (mounted, since, vigor) in [
            (true, 500.0, 100),
            (true, 2500.0, 100 + 2 * 34),
            (false, 1000.0, 200),
        ] {
            let f = &mut world.players.get_mut(&1).unwrap().fight;
            (f.status.mounted, f.status.vigor, f.vigor_at) = (mounted, 100, now - since);
            world.fight_tick(now);
            let st = &world.players[&1].fight.status;
            assert_eq!(st.vigor, vigor, "{since} ms, mounted {mounted}");
            assert!(st.winded);
        }
        // Until a fifth is back.
        let f = &mut world.players.get_mut(&1).unwrap().fight;
        (f.status.vigor, f.vigor_at) = (599, now - 1000.0);
        world.fight_tick(now);
        assert!(!world.players[&1].fight.status.winded);
        world.players.get_mut(&1).unwrap().fight.status.mounted = true;

        // Rival (lineage 0) fails to Spook Rider (lineage 12).
        world.handle(
            2,
            Up::Cast {
                skill: rules::skill::SPOOK_ID,
                aim: net::Aim::Role(net::Target::Hero(1)),
                from: HERE,
                guards: false,
            },
        );
        assert!(world.players[&1].fight.status.mounted);

        // Rider (lineage 12) Spooks Rival (lineage 0) off their steed!
        world.handle(
            1,
            Up::Cast {
                skill: rules::skill::SPOOK_ID,
                aim: net::Aim::Role(net::Target::Hero(2)),
                from: HERE,
                guards: false,
            },
        );
        assert!(!world.players[&2].fight.status.mounted);
        assert_eq!(world.players[&2].look.mount, None);

        // Rival is now on the 60 s riding cooldown after being Spooked off.
        let locked = |world: &World, id: u32| {
            let st = &world.players[&id].fight.status;
            st.cooldown(rules::skill::RIDING_ID) - world.now()
        };
        assert!((locked(&world, 2) - 60_000.0).abs() < 1000.0);
        world.handle(
            2,
            Up::Cast {
                skill: rules::skill::RIDING_ID,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        assert!(!world.players[&2].fight.status.mounted);

        // Once the cooldown ends, Rival remounts, then Rider uses WarCry to dismount Rival in AoE.
        world
            .players
            .get_mut(&2)
            .unwrap()
            .fight
            .status
            .cooldowns
            .clear();
        world.handle(
            2,
            Up::Cast {
                skill: rules::skill::RIDING_ID,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        assert!(world.players[&2].fight.status.mounted);
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(
            1,
            Up::Cast {
                skill: rules::skill::WARCRY_ID,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        assert!(!world.players[&2].fight.status.mounted);

        // Attacking without a Riding Crop dismounts the rider.
        let m_id = *world
            .monsters
            .iter()
            .find(|(_, m)| {
                m.map == map && m.hp > 0 && !world.kinds[&world.spawns[m.spawn].kind].guard
            })
            .unwrap()
            .0;
        let m_cell = world.monsters[&m_id].cell;
        world.place_player(1, map, [m_cell[0] + 1, m_cell[1]]);
        world.refresh(1);
        world.players.get_mut(&1).unwrap().fight.rest();
        assert!(world.players[&1].fight.status.mounted);
        assert_eq!(world.players[&1].inv().crop(), None);
        world.handle(
            1,
            Up::Swing {
                target: net::Target::Monster(m_id),
                action: 401,
                guards: false,
            },
        );
        assert!(
            !world.players[&1].fight.status.mounted,
            "attacking without a riding crop must dismount"
        );
        assert!((locked(&world, 1) - 5_000.0).abs() < 1000.0);
        assert_eq!(world.players[&1].look.mount, None);

        // Equip a Super Riding Crop (level 30+): adds +1000 max vigor and enables mounted combat.
        world.handle(
            1,
            Up::Command(net::Command::Become {
                profession: 10,
                level: 30,
                exp: 0,
                hp: 100,
                mp: 0,
                xp: 0,
            }),
        );
        world.handle(1, Up::Command(net::Command::Give([203009, 1, 0])));
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        assert_eq!(world.players[&1].inv().crop(), Some(203009));
        assert_eq!(world.players[&1].inv().max_vigor(), 4000);
        world.handle(1, Up::Command(net::Command::Refill));
        assert_eq!(world.players[&1].fight.status.vigor, 4000);
        // Attacking without a crop put Riding on cooldown; clear it to test mounted combat.
        world
            .players
            .get_mut(&1)
            .unwrap()
            .fight
            .status
            .cooldowns
            .clear();
        world.handle(
            1,
            Up::Cast {
                skill: rules::skill::RIDING_ID,
                aim: net::Aim::Me,
                from: HERE,
                guards: false,
            },
        );
        assert!(world.players[&1].fight.status.mounted);
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(
            1,
            Up::Swing {
                target: net::Target::Monster(m_id),
                action: 401,
                guards: false,
            },
        );
        assert!(
            world.players[&1].fight.status.mounted,
            "attacking with a riding crop must keep the rider mounted"
        );

        // Unequipping a steed while mounted automatically dismounts.
        world.handle(1, Up::Use(net::Spot::Worn(net::Gear::Steed)));
        assert!(!world.players[&1].fight.status.mounted);
        assert_eq!(world.players[&1].look.mount, None);
    }

    #[test]
    fn a_steed_sits_where_its_rider_gets_off_until_it_is_left_or_fought_by() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _rx1 = join_as(&mut world, 1, "Rider", net::Role::GameMaster);
        let rx2 = join_as(&mut world, 2, "Watcher", net::Role::Player);
        let (map, at) = (start().map, start().at);
        world.place_player(2, map, [at[0] + 2, at[1]]);
        world.refresh(2);
        world.handle(1, Up::Command(net::Command::Give([300000, 1, 0])));
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        let drain = |rx: &Receiver<Down>| rx.try_iter().collect::<Vec<_>>();
        let gone = |rx: &Receiver<Down>, by_owner: bool| {
            drain(rx)
                .iter()
                .any(|m| matches!(m, Down::SteedGone { owner: 1, mounted } if *mounted == by_owner))
        };
        let ride = |world: &mut World| {
            let (skill, aim) = (rules::skill::RIDING_ID, net::Aim::Me);
            world.handle(
                1,
                Up::Cast {
                    skill,
                    aim,
                    from: HERE,
                    guards: false,
                },
            );
            assert!(world.players[&1].fight.status.mounted);
        };
        // Leaves the steed, seen by the watcher.
        let get_off = |world: &mut World| {
            world.place_player(1, map, at);
            ride(world);
            drain(&rx2);
            world.handle(1, Up::Dismount { facing: 90.0 });
            let st = &world.players[&1].fight.status;
            assert!(!st.mounted && st.cooldown(rules::skill::RIDING_ID) == 0.0);
            assert!(
                drain(&rx2)
                    .iter()
                    .any(|m| matches!(m, Down::SteedAppear { owner: 1, .. }))
            );
        };

        // It comes from any distance at once, and its rider doesn't move.
        get_off(&mut world);
        let away = [at[0] + 10, at[1]];
        world.place_player(1, map, away);
        ride(&mut world);
        assert_eq!(world.players[&1].cell(), IVec2::from_array(away));
        assert!(!world.steeds.contains_key(&1) && gone(&rx2, true));

        // It goes after a minute,
        get_off(&mut world);
        let now = world.now();
        world.tick_steeds(now);
        assert!(world.steeds.contains_key(&1));
        world.tick_steeds(now + rules::gear::STEED_PARK_MS + 1000.0);
        assert!(!world.steeds.contains_key(&1) && gone(&rx2, false));

        // once its owner is far,
        get_off(&mut world);
        for (cells, stays) in [(15, true), (16, false)] {
            world.place_player(1, map, [at[0] + cells, at[1]]);
            world.tick_steeds(now);
            assert_eq!(world.steeds.contains_key(&1), stays, "{cells} cells off");
        }

        // when its owner is hurt or hurts something,
        get_off(&mut world);
        world.take_blow(1, net::Target::Hero(2), 1, now);
        assert!(!world.steeds.contains_key(&1));
        get_off(&mut world);
        let monster = *world.monsters.iter().find(|(_, m)| m.hp > 1).unwrap().0;
        world.hurt_monster(1, monster, 1, None, false, false);
        assert!(!world.steeds.contains_key(&1));

        // and when its owner leaves the map.
        get_off(&mut world);
        world.relocate(1, MapId::by_key("phoenix_castle").unwrap(), [200, 200]);
        assert!(!world.steeds.contains_key(&1));
    }

    #[test]
    fn monster_step_converges_and_respects_leash_and_walls() {
        let mut s = 0x9001u64;
        let mut next = || {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        for _ in 0..150 {
            let (w, h) = (25, 25);
            let blocked: Vec<bool> = (0..(w * h) as usize).map(|_| next() % 4 == 0).collect();
            let map = Map {
                width: w,
                height: h,
                blocked,
                water: vec![false; (w * h) as usize],
                altitude: vec![0; (w * h) as usize],
                region: vec![1; (w * h) as usize],
            };
            let home = IVec2::new(12, 12);
            let from = IVec2::new((next() % w as u64) as i32, (next() % h as u64) as i32);
            let to = IVec2::new((next() % w as u64) as i32, (next() % h as u64) as i32);
            let reach = 1 + (next() % 4) as i32;
            if !map.walkable(from) || far(home, from) > LEASH {
                continue;
            }
            if far(from, to) <= reach || far(home, to) > LEASH + reach {
                assert_eq!(
                    map.monster_step(from, to, reach, home, &HashSet::new()),
                    None
                );
                continue;
            }
            let mut cell = from;
            let mut visited = HashSet::from([cell]);
            if let Some(first) = map.monster_step(cell, to, reach, home, &HashSet::new()) {
                assert_eq!(far(cell, first), 1);
                assert!(map.walkable(first));
                assert!(far(home, first) <= LEASH);
                cell = first;
                visited.insert(cell);
                while far(cell, to) > reach {
                    let step = map
                        .monster_step(cell, to, reach, home, &HashSet::new())
                        .expect("path must continue to target");
                    assert_eq!(far(cell, step), 1);
                    assert!(map.walkable(step));
                    assert!(far(home, step) <= LEASH);
                    assert!(visited.insert(step), "monster_step cycled");
                    cell = step;
                }
            }
        }
    }

    #[test]
    fn blocks_spatial_index_matches_naive_scan() {
        let mut s = 0x9002u64;
        let mut next = || {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let maps = [
            MapId::by_key("twin_city").unwrap(),
            MapId::by_key("market").unwrap(),
        ];
        let mut blocks = Blocks::default();
        let mut truth: HashMap<u32, (MapId, IVec2)> = HashMap::new();
        for _ in 0..1500 {
            let id = (next() % 80) as u32;
            let m = maps[(next() as usize) % maps.len()];
            let c = IVec2::new((next() % 120) as i32 - 60, (next() % 120) as i32 - 60);
            match next() % 4 {
                0 => {
                    if let Some((om, oc)) = truth.insert(id, (m, c)) {
                        blocks.move_role(id, (om, oc), (m, c));
                    } else {
                        blocks.insert(id, m, c);
                    }
                }
                1 => {
                    if let Some((om, oc)) = truth.remove(&id) {
                        blocks.remove(id, om, oc);
                    }
                }
                _ => {
                    let reach = (next() % 40) as i32;
                    let got: HashSet<u32> = blocks.near(m, c, reach).collect();
                    for (&rid, &(rm, rc)) in &truth {
                        if rm == m && far(rc, c) <= reach {
                            assert!(got.contains(&rid), "missing nearby role {rid}");
                        }
                    }
                    for &rid in &got {
                        let &(rm, _) = truth.get(&rid).expect("ghost role in blocks");
                        assert_eq!(rm, m);
                    }
                }
            }
        }
        for (id, (m, c)) in truth {
            blocks.remove(id, m, c);
        }
        assert!(blocks.0.is_empty());
    }

    #[test]
    fn elevation_limits_for_walk_jump_and_monsters() {
        let (w, h) = (25, 10);
        let mut altitude = vec![0i16; (w * h) as usize];
        let set = |alt: &mut [i16], x: i32, y: i32, v: i16| alt[(y * w + x) as usize] = v;
        // Row y = 1: stairs going up by 20 per cell (walkable).
        for x in 1..=5 {
            set(&mut altitude, x, 1, (x * 20) as i16);
        }
        // Row y = 3: sheer cliff of +26 at x = 2 (unwalkable by foot, jumpable).
        for x in 2..w {
            set(&mut altitude, x, 3, 26);
        }
        // Row y = 5: 201-high ridge at x = 4, flat 0 on both sides (blocks jumps across).
        set(&mut altitude, 4, 5, 201);
        // Row y = 7: 200-high plateau at x = 6 (jumpable), 201-high peak at x = 8 (not jumpable).
        set(&mut altitude, 6, 7, 200);
        set(&mut altitude, 8, 7, 201);

        let region = rules::geo::regions(w, h, |c| {
            Some(i32::from(altitude[(c.y * w + c.x) as usize]))
        });
        let map = Map {
            width: w,
            height: h,
            blocked: vec![false; (w * h) as usize],
            water: vec![false; (w * h) as usize],
            altitude,
            region,
        };

        // Walking/running: <= 25 per step, including multi-cell stairs in one packet.
        assert!(map.can_walk(IVec2::new(0, 1), IVec2::new(1, 1)));
        assert!(map.can_walk(IVec2::new(0, 1), IVec2::new(4, 1)));
        // Sheer cliff of +26 (and -26 down) is rejected for walking, even in a single step.
        assert!(!map.can_walk(IVec2::new(1, 3), IVec2::new(2, 3)));
        assert!(!map.can_walk(IVec2::new(2, 3), IVec2::new(1, 3)));
        // Jumping: <= 200 over the highest cell on the line, range <= 16, dropping any height ok.
        assert!(map.can_jump(IVec2::new(1, 3), IVec2::new(2, 3)));
        assert!(map.can_jump(IVec2::new(2, 7), IVec2::new(6, 7)));
        assert!(!map.can_jump(IVec2::new(2, 7), IVec2::new(8, 7)));
        assert!(!map.can_jump(IVec2::new(2, 5), IVec2::new(6, 5)));
        assert!(map.can_jump(IVec2::new(8, 7), IVec2::new(2, 7)));
        assert!(map.can_jump(IVec2::new(0, 0), IVec2::new(16, 0)));
        assert!(!map.can_jump(IVec2::new(0, 0), IVec2::new(17, 0)));
        // Monsters also cannot step straight up a cliff.
        let cliff_wall = Map {
            width: 10,
            height: 10,
            blocked: vec![false; 100],
            water: vec![false; 100],
            altitude: (0..100).map(|i| if i % 10 >= 5 { 30 } else { 0 }).collect(),
            region: vec![1; 100],
        };
        assert_eq!(
            cliff_wall.monster_step(
                IVec2::new(4, 5),
                IVec2::new(7, 5),
                1,
                IVec2::new(4, 5),
                &HashSet::new()
            ),
            None
        );
    }

    #[test]
    fn trojan_epic_skills_hit_once_and_advance_as_expected() {
        let Some(mut world) = test_world() else {
            return;
        };
        let one = join(&mut world, 1, "Trojan");
        let two = join(&mut world, 2, "Near");
        let three = join(&mut world, 3, "Far");
        let (map, from, _) = arena(&mut world, 1);
        world.relocate(1, map, from.to_array());
        world.relocate(2, map, (from + IVec2::new(1, 0)).to_array());
        world.relocate(3, map, (from + IVec2::new(3, 0)).to_array());
        let p = world.players.get_mut(&1).unwrap();
        p.hero.worn[rules::gear::Gear::Right as usize] = Some([614013, 1, 0]);
        p.hero.worn[rules::gear::Gear::Left as usize] = Some([614013, 1, 0]);
        p.hero.skills = vec![(11980, 0), (11990, 0), (12070, 0)];
        for id in [2, 3] {
            world.players.get_mut(&id).unwrap().hero.hp = 50_000;
        }

        // Mortal Strike (11990): when it triggers on a swing, the primary target takes 1 hit, not 2.
        world.rng = 0;
        let mut triggered = false;
        for _ in 0..40 {
            let _ = one.try_iter().count();
            let _ = two.try_iter().count();
            let _ = three.try_iter().count();
            for id in [2, 3] {
                world.players.get_mut(&id).unwrap().hero.hp = 50_000;
            }
            world.players.get_mut(&1).unwrap().fight.rest();
            world.handle(
                1,
                Up::Swing {
                    target: net::Target::Hero(2),
                    action: 401,
                    guards: false,
                },
            );
            let cast_passive = one
                .try_iter()
                .any(|m| matches!(m, Down::Cast { skill: 11990, .. }));
            land(&mut world);
            if cast_passive {
                let near_hits = two
                    .try_iter()
                    .filter(|m| matches!(m, Down::Struck { id: 2, .. }))
                    .count();
                let far_hits = three
                    .try_iter()
                    .filter(|m| matches!(m, Down::Struck { id: 3, .. }))
                    .count();
                assert_eq!(
                    near_hits, 1,
                    "primary target must not take both normal and passive damage"
                );
                assert_eq!(
                    far_hits, 1,
                    "nearby target within range must take passive damage"
                );
                triggered = true;
                break;
            }
        }
        assert!(triggered, "Mortal Strike should trigger within 40 swings");

        // Twilight Dance (12070): 3 waves advance along the aimed direction.
        world.relocate(2, map, (from + IVec2::new(3, 0)).to_array());
        world.relocate(3, map, (from + IVec2::new(15, 0)).to_array());
        for id in [2, 3] {
            world.players.get_mut(&id).unwrap().hero.hp = 50_000;
        }
        let _ = two.try_iter().count();
        let _ = three.try_iter().count();
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(
            1,
            Up::Cast {
                skill: 12070,
                aim: net::Aim::Ground((from + IVec2::new(12, 0)).as_vec2().to_array()),
                from: HERE,
                guards: false,
            },
        );
        let t0 = world.now();
        world.fight_tick(t0 + 550.0);
        assert!(
            two.try_iter()
                .any(|m| matches!(m, Down::Struck { id: 2, .. })),
            "wave 1 hits near target"
        );
        assert!(
            !three
                .try_iter()
                .any(|m| matches!(m, Down::Struck { id: 3, .. })),
            "wave 1 must not hit wave 3 target"
        );
        world.fight_tick(t0 + 1100.0);
        world.fight_tick(t0 + 1600.0);
        assert!(
            three
                .try_iter()
                .any(|m| matches!(m, Down::Struck { id: 3, .. })),
            "wave 3 hits far target"
        );

        // Fatal Cross (11980): hits within outward leg (13 paces), not at 18 paces.
        world.relocate(2, map, (from + IVec2::new(10, 0)).to_array());
        world.relocate(3, map, (from + IVec2::new(18, 0)).to_array());
        for id in [2, 3] {
            world.players.get_mut(&id).unwrap().hero.hp = 50_000;
        }
        let _ = two.try_iter().count();
        let _ = three.try_iter().count();
        world.players.get_mut(&1).unwrap().fight.rest();
        world.handle(
            1,
            Up::Cast {
                skill: 11980,
                aim: net::Aim::Ground((from + IVec2::new(20, 0)).as_vec2().to_array()),
                from: HERE,
                guards: false,
            },
        );
        land(&mut world);
        assert!(
            two.try_iter()
                .any(|m| matches!(m, Down::Struck { id: 2, .. })),
            "Fatal Cross hits target at 10 paces"
        );
        assert!(
            !three
                .try_iter()
                .any(|m| matches!(m, Down::Struck { id: 3, .. })),
            "Fatal Cross does not hit beyond 13 paces"
        );
    }

    #[test]
    fn heroes_trade_blows_from_as_far_as_their_weapons_reach() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join(&mut world, 1, "First");
        let _two = join(&mut world, 2, "Second");
        // Spears: both swing, and both blows land.
        let (map, near, away) = arena(&mut world, 3);
        world.relocate(1, map, near.to_array());
        world.relocate(2, map, away.to_array());
        for id in [1, 2] {
            let p = world.players.get_mut(&id).unwrap();
            p.hero.worn[rules::gear::Gear::Right as usize] = Some([560009, 1, 0]);
            p.hero.hp = p.stats().max_hp;
        }
        let hp = [1, 2].map(|id| world.players[&id].hero.hp);
        for (id, foe) in [(1, 2), (2, 1)] {
            let target = net::Target::Hero(foe);
            world.handle(
                id,
                Up::Swing {
                    target,
                    action: 0,
                    guards: false,
                },
            );
        }
        land(&mut world);
        for (id, hp) in [1, 2].into_iter().zip(hp) {
            assert!(world.players[&id].hero.hp < hp, "{id} was hit");
        }
    }

    #[test]
    fn a_dash_may_start_from_anywhere_along_the_jump_under_way() {
        let Some(mut world) = test_world() else {
            return;
        };
        let _one = join(&mut world, 1, "First");
        let two = join(&mut world, 2, "Second");
        let (map, from, to) = arena(&mut world, 6);
        world.relocate(1, map, from.to_array());
        world.relocate(2, map, from.to_array());
        let way = (to - from) / 6;
        let cut = |world: &mut World, cell: IVec2| {
            world.handle(1, Up::CutJump(cell.to_array()));
            world.players[&1].cell()
        };
        assert_eq!(cut(&mut world, from + way), from, "it isn't jumping");
        world.players.get_mut(&1).unwrap().move_savings = MOVE_SAVINGS_MS;
        let cell = to.to_array();
        let step = net::Step::Jump;
        world.handle(1, Up::Move { cell, step });
        assert_eq!(world.players[&1].cell(), to);
        assert_eq!(cut(&mut world, to + way * 2), to, "past its landing");
        assert_eq!(cut(&mut world, from + way * 3), from + way * 3);
        assert_eq!(cut(&mut world, from + way), from + way * 3, "only once");
        assert!(
            two.try_iter()
                .any(|m| matches!(m, Down::JumpCut { id: 1, .. }))
        );
        // Long landed.
        world.relocate(1, map, from.to_array());
        world.players.get_mut(&1).unwrap().move_savings = MOVE_SAVINGS_MS;
        world.handle(1, Up::Move { cell, step });
        world.players.get_mut(&1).unwrap().jump.as_mut().unwrap().2 = 0.0;
        assert_eq!(cut(&mut world, from + way * 3), to);
    }

    #[test]
    fn broadcast_queue_charges_silver_persists_promotes_and_releases() {
        let Some(mut world) = test_world() else {
            return;
        };
        let alice = join(&mut world, 1, "Alice");
        let bob = join(&mut world, 2, "Bob");
        world.players.get_mut(&1).unwrap().hero.silver = 100_000;
        world.players.get_mut(&2).unwrap().hero.silver = 100_000;
        // No level restriction: level 1 hero can broadcast immediately.
        world.players.get_mut(&1).unwrap().hero.level = 1;

        for i in 0..7 {
            world.handle(
                2,
                Up::Broadcast(net::BroadcastAct::Send {
                    body: format!("Bob {i}"),
                }),
            );
        }
        world.handle(
            1,
            Up::Broadcast(net::BroadcastAct::Send {
                body: "Alice msg".into(),
            }),
        );
        assert_eq!(world.players[&1].hero.silver, 90_000);
        let (_, total, page) = world.broadcasts.page(0, None);
        assert_eq!(total, 8);
        let alice_id = page[7].id;
        assert_eq!(page[7].position, 7);

        let persisted = world.db.broadcasts().unwrap();
        assert_eq!(persisted.len(), 8);
        assert_eq!(persisted[7].body, "Alice msg");

        // Urgent +5 moves from rank 8 (pos 7) to rank 3 (pos 2) for 10,000 silver.
        world.handle(1, Up::Broadcast(net::BroadcastAct::Urgent { id: alice_id }));
        assert_eq!(world.players[&1].hero.silver, 80_000);
        let (_, _, page) = world.broadcasts.page(0, None);
        assert_eq!(page[2].id, alice_id);
        assert_eq!(page[2].addition, 10_000);

        // Urgent top moves to rank 1 (pos 0) for 30,000 silver.
        world.handle(
            1,
            Up::Broadcast(net::BroadcastAct::UrgentTop { id: alice_id }),
        );
        assert_eq!(world.players[&1].hero.silver, 50_000);
        let (_, _, page) = world.broadcasts.page(0, None);
        assert_eq!(page[0].id, alice_id);
        assert_eq!(page[0].addition, 40_000);

        // Non-owner cannot promote Alice's broadcast.
        world.handle(
            2,
            Up::Broadcast(net::BroadcastAct::UrgentTop { id: alice_id }),
        );
        assert_eq!(world.players[&2].hero.silver, 30_000);

        // First tick releases Alice's message to everyone.
        world.tick_broadcasts(1_000.0);
        for rx in [&alice, &bob] {
            assert!(rx.try_iter().any(|m| matches!(
                m,
                Down::Said {
                    channel: net::BROADCAST_CHAT,
                    from,
                    body,
                    ..
                } if from == "Alice" && body == "Alice msg"
            )));
        }

        // Next release waits 60s.
        world.tick_broadcasts(59_000.0);
        assert_eq!(world.broadcasts.page(0, None).1, 7);
        world.tick_broadcasts(61_000.0);
        assert_eq!(world.broadcasts.page(0, None).1, 6);
    }

    #[test]
    fn broadcast_rejects_empty_too_long_and_poor() {
        let Some(mut world) = test_world() else {
            return;
        };
        let rx = join(&mut world, 1, "Hero");
        world.players.get_mut(&1).unwrap().hero.silver = 9_999;
        world.handle(
            1,
            Up::Broadcast(net::BroadcastAct::Send { body: "   ".into() }),
        );
        world.handle(
            1,
            Up::Broadcast(net::BroadcastAct::Send {
                body: "x".repeat(net::BROADCAST_MAX_CHARS + 1),
            }),
        );
        world.handle(
            1,
            Up::Broadcast(net::BroadcastAct::Send { body: "Hi".into() }),
        );
        assert_eq!(world.broadcasts.page(0, None).1, 0);
        assert_eq!(world.players[&1].hero.silver, 9_999);
        assert!(rx.try_iter().any(|m| matches!(m, Down::Notice(_))));
    }

    fn qualify(world: &mut World, n: u32) -> Vec<Receiver<Down>> {
        (1..=n)
            .map(|id| {
                let inbox = join(world, id, &format!("Fighter{id}"));
                world.players.get_mut(&id).unwrap().hero.level = 100;
                inbox
            })
            .collect()
    }

    fn result(inbox: &Receiver<Down>) -> Option<(bool, u32, i32)> {
        inbox.try_iter().find_map(|m| match m {
            Down::ArenaResult {
                won,
                points,
                change,
            } => Some((won, points, change)),
            _ => None,
        })
    }

    #[test]
    fn an_arena_match_is_called_fought_scored_and_left() {
        let Some(mut world) = test_world() else {
            return;
        };
        let solo = net::ArenaMode::Solo;
        let inboxes = qualify(&mut world, 3);
        let homes = [1, 2].map(|id| (world.players[&id].hero.map, world.players[&id].hero.cell));
        world.players.get_mut(&3).unwrap().hero.level = 39;
        world.handle(3, Up::Arena(net::ArenaAct::SignUp(solo)));
        assert_eq!(world.arena_state(3), net::ArenaState::Idle);

        world.players.get_mut(&1).unwrap().hero.hp = 7;
        for id in [1, 2] {
            world.handle(id, Up::Arena(net::ArenaAct::SignUp(solo)));
        }
        let now = world.now();
        world.tick_arena(now);
        assert!(matches!(
            world.arena_state(1),
            net::ArenaState::Called {
                accepted: false,
                ..
            }
        ));
        for id in [1, 2] {
            world.handle(id, Up::Arena(net::ArenaAct::Accept));
        }
        world.tick_arena(now);
        let ground = arena::map();
        assert!([1, 2].iter().all(|id| world.players[id].hero.map == ground));
        assert_eq!(world.players[&1].hero.hp, world.players[&1].stats().max_hp);

        // Another room's hero on the same map is neither seen nor hurt.
        let cell = world.players[&1].hero.cell;
        world.relocate(3, ground, cell);
        assert!(!world.players[&1].heroes.contains(&3));
        assert!(!world.pk_allows(3, 1, now + rules::arena::READY_MS));

        // Only once they're ready, whatever their mode, and it's no crime.
        world.handle(1, Up::PkMode(net::PkMode::Peace));
        assert!(!world.pk_allows(1, 2, now));
        let fight = now + rules::arena::READY_MS + 1.0;
        assert!(world.pk_allows(1, 2, fight));
        world.take_blow(2, net::Target::Hero(1), 1, fight);
        assert!(!world.players[&1].infamy(fight).crime);
        world.take_blow(2, net::Target::Hero(1), 1_000_000, fight);
        assert!(world.players[&2].dead());
        assert_eq!(world.players[&1].hero.pk_points, 0);

        world.tick_arena(fight);
        assert_eq!(result(&inboxes[0]), Some((true, 1516, 16)));
        assert_eq!(result(&inboxes[1]), Some((false, 1484, -16)));
        world.tick_arena(fight + rules::arena::OVER_MS);
        for (id, (map, cell)) in [1, 2].into_iter().zip(homes) {
            let hero = &world.players[&id].hero;
            assert!(!world.players[&id].dead());
            assert_eq!(hero.map, map);
            assert!(far(IVec2::from_array(hero.cell), IVec2::from_array(cell)) <= ARRIVAL);
            assert_eq!(world.arena_state(id), net::ArenaState::Idle);
        }
        assert_eq!(world.players[&1].hero.hp, 7);

        // The day's end ranks them and pays honor, and all of it is kept.
        world.tick_arena(now + 86_400_000.0);
        let mut kept = world.db.arena().unwrap();
        kept.sort_by_key(|(_, _, r)| r.last_rank);
        assert_eq!(kept.len(), 2);
        assert_eq!((kept[0].1.as_str(), kept[0].2.points), ("Fighter1", 1516));
        assert_eq!(kept[0].2.honor, rules::arena::honor(solo, 1));
        assert_eq!((kept[1].2.last_rank, kept[1].2.today_fights), (2, 0));
    }

    #[test]
    fn who_leaves_or_never_answers_an_arena_call_loses() {
        let Some(mut world) = test_world() else {
            return;
        };
        let inboxes = qualify(&mut world, 2);
        let call = |world: &mut World| {
            for id in [1, 2] {
                world.handle(id, Up::Arena(net::ArenaAct::SignUp(net::ArenaMode::Solo)));
            }
            let now = world.now();
            world.tick_arena(now);
            world.handle(1, Up::Arena(net::ArenaAct::Accept));
            now
        };
        let now = call(&mut world);
        world.tick_arena(now + rules::arena::CALL_MS - 1.0);
        assert_eq!(result(&inboxes[0]), None);
        world.tick_arena(now + rules::arena::CALL_MS);
        assert!(result(&inboxes[0]).unwrap().0);
        assert!(!result(&inboxes[1]).unwrap().0);
        assert_eq!(world.arena_state(1), net::ArenaState::Idle);

        // Out of the game in the middle of the fight.
        let now = call(&mut world);
        world.handle(2, Up::Arena(net::ArenaAct::Accept));
        world.tick_arena(now);
        assert!(world.players[&2].bout.is_some());
        world.left(2);
        world.tick_arena(now);
        assert!(result(&inboxes[0]).unwrap().0);
        world.tick_arena(now + rules::arena::OVER_MS);
        assert!(world.players[&1].bout.is_none());
        let _back = join(&mut world, 2, "Fighter2");
        assert_ne!(world.players[&2].hero.map, arena::map());
        assert!(!world.players[&2].dead());
    }

    #[test]
    fn arena_teams_fight_until_one_has_nobody_standing() {
        let Some(mut world) = test_world() else {
            return;
        };
        let team = net::ArenaMode::Team;
        let inboxes = qualify(&mut world, 5);
        for (leader, member) in [(1, 2), (3, 4)] {
            for id in [leader, member] {
                world.players.get_mut(&id).unwrap().team = Some(leader);
            }
        }
        for id in [2, 5] {
            world.handle(id, Up::Arena(net::ArenaAct::SignUp(team)));
            assert_eq!(
                world.arena_state(id),
                net::ArenaState::Idle,
                "{id} leads no team"
            );
        }
        // A team that changes is no longer the one that signed up.
        world.handle(1, Up::Arena(net::ArenaAct::SignUp(team)));
        assert!(matches!(
            world.arena_state(2),
            net::ArenaState::Waiting { .. }
        ));
        world.handle(2, Up::Team(net::TeamAction::Leave));
        assert_eq!(world.arena_state(1), net::ArenaState::Idle);
        world.players.get_mut(&2).unwrap().team = Some(1);

        for id in [1, 3] {
            world.handle(id, Up::Arena(net::ArenaAct::SignUp(team)));
        }
        let now = world.now();
        world.tick_arena(now);
        for id in [1, 3] {
            world.handle(id, Up::Arena(net::ArenaAct::Accept));
        }
        world.tick_arena(now);
        world.handle(2, Up::Team(net::TeamAction::Leave));
        assert_eq!(
            world.players[&2].team,
            Some(1),
            "a team stays as it is in a match"
        );
        let fight = now + rules::arena::READY_MS + 1.0;
        assert!(world.pk_allows(1, 4, fight) && !world.pk_allows(1, 2, fight));

        world.take_blow(3, net::Target::Hero(1), 1_000_000, fight);
        world.tick_arena(fight);
        assert_eq!(result(&inboxes[0]), None, "one still stands");
        world.take_blow(4, net::Target::Hero(2), 1_000_000, fight);
        world.tick_arena(fight);
        for (inbox, won) in inboxes.iter().zip([true, true, false, false]) {
            assert_eq!(result(inbox).unwrap().0, won);
        }
        world.tick_arena(fight + rules::arena::OVER_MS);
        assert!((1..=4).all(|id| !world.players[&id].dead() && world.players[&id].bout.is_none()));
    }
}
