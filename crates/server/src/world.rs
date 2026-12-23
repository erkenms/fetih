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
    kind: &'static data::Monster,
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
    kind: &'static data::Monster,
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
    fn new(spawn: usize, place: &Spawn, home: IVec2, next_wander: f64) -> Self {
        Self {
            map: place.map,
            spawn,
            kind: place.kind,
            life: place.kind.life,
            hp: place.kind.life,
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
            duty: guard::Duty::facing(place.dir),
        }
    }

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

fn monster_appear(m: &Monster, id: u32, now: f64) -> Down {
    Down::MonsterAppear {
        id,
        kind: m.kind.key.clone(),
        from: m.seen_from(now).to_array(),
        cell: m.cell.to_array(),
        hp: m.hp,
        facing: m.duty.facing,
    }
}

impl World {
    pub fn new(vfs: Vfs, db: Db) -> Result<Self> {
        let mut places = HashMap::new();
        let spawns = data::get()
            .spawns
            .iter()
            .map(|s| Spawn {
                map: s.map,
                at: IVec2::from_array(s.at),
                spread: s.spread,
                amount: s.amount,
                respawn_ms: f64::from(s.respawn_secs) * 1000.0,
                kind: &data::get().monsters[&s.monster],
                dir: s.dir,
                toml: Some({
                    let place: &mut usize = places.entry(s.map).or_default();
                    *place += 1;
                    *place - 1
                }),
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
        let id = self.next_monster;
        self.next_monster += 1;
        let next_wander = now + self.below(WANDER_MS.1) as f64;
        self.monster_blocks.insert(id, self.spawns[spawn].map, home);
        let monster = Monster::new(spawn, &self.spawns[spawn], home, next_wander);
        self.monsters.insert(id, monster);
        Some(id)
    }

    /// Monster `id` fell: the last of enough aides brings their king to where it stood.
    fn mourn(&mut self, id: u32, now: f64) {
        let m = &self.monsters[&id];
        let (map, cell) = (m.map, m.cell);
        let Some(king) = m.kind.king.as_deref() else {
            return;
        };
        if self
            .monsters
            .values()
            .any(|m| m.hp > 0 && m.map == map && m.kind.key == king)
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
            kind: &data::get().monsters[king],
            dir: 0,
            toml: None,
            once: true,
        };
        let spawn = self
            .spawns
            .iter()
            .position(|s| s.once && s.map == map && s.kind.key == king)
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
                let kind = m.kind;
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
        let Spawn {
            map, at, spread, ..
        } = self.spawns[spawn];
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
        }
    }

    fn monster_appearance(&self, id: u32) -> Down {
        monster_appear(&self.monsters[&id], id, self.now())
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
            |m| (self.monsters[&m].hp > 0).then(|| monster_appear(&self.monsters[&m], m, now)),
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
                monster_appear(m, id, now)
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
                    || (m.hp > 0 && peopled.contains(&m.map) && !m.kind.passive))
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
            } else if self.monsters[&id].kind.guard {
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
        let kind = m.kind;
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
        let kind = m.kind;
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
        (p.hero.died_at, p.hero.protected_until) = (0, now as u64 + PROTECTION_MS);
        let max = p.stats();
        (p.hero.hp, p.hero.mp) = (max.max_hp, max.max_mp);
        p.fight.status.reset();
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
                let p = &self.players[&conn];
                if p.dead() || p.hero.silver < fare {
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
                let stunned = st.stunned(now);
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
                if !self.can_move(map, from, to, step) || savings < cost || stunned || balked {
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
                if !through || !self.walkable(map, to) {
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
            if p.jailed() || p.bout.is_some() {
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
mod tests;
