//! Who is where: heroes, what each of them sees, and the monsters they hunt.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use data::Job;
use glam::{IVec2, Vec2};
use net::{Arg, Down, Line, Look, MapId, TeamAction, TeamRule, TeamRules, Up};
use rules::gear::Gear;
use rules::geo::{Ground, paces as far};
use rules::hero::{GHOST_CELL_MS, GHOST_MS};
use tq::Vfs;
use tq::map::DMap;

use crate::db::Db;
use crate::outbox::{Outbox, tell_all};

pub(crate) mod arena;
mod booth;
mod broadcast;
mod camp;
mod edit;
mod fight;
mod gift;
mod grid;
mod guard;
mod loot;
mod record;
mod sense;
mod thief;
mod tower;
use crate::npc::{self, Npc, Reply};
use grid::{Blocks, Held, IdMap, IdSet};
use store::log;

/// How far a hero sees, in cells either way, and can talk, trade and give: roles farther off
/// leave its screen, and an NPC, booth or trade window it has open closes. The client shows
/// 900 world pixels top to bottom at zoom 1 and 1440 across on a 16:10 screen, a cell being
/// 64 × 32, so up to 25 cells off; the rest is room for big, sharp screens, to zoom out and to
/// walk without roles popping in at the edge.
pub(crate) const VIEW: i32 = 48;
/// How far a guard or monster keeps after a hero it already sees: the view's old 36 cells,
/// kept apart so a wider view doesn't change how they fight.
pub(super) const KEEP_SIGHT: i32 = 36;
/// The farthest a hero gets in one move: a jump's 16 cells, Fatal Strike's 18-cell blink, a
/// dash; anything more is put back.
const STRIDE: i32 = 20;
/// The quickest a hero runs a cell, in ms. A jump costs its time in the air. What it saved up by
/// standing may be spent at once, as a client's steps come in bursts: two of the longest jumps.
const RUN_CELL_MS: f64 = 100.0;
/// `Movement::jump_ms`, and how late word of a jump's end may come.
const JUMP_FRAME_MS: f32 = 33.0;
const AIR_SLACK_MS: f64 = 250.0;
const MOVE_SAVINGS_MS: f64 = 3200.0;
/// How long players have between the word that the server stops and its end.
const CLOSES_MS: f64 = 60_000.0;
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
const TEAM_SIZE: usize = 5;
/// How long a request to team up or marry stands.
const REQUEST_MS: f64 = 30_000.0;
const MARRY_LEVEL: u32 = 20;
const METEOR_ID: u32 = 1088001;
const DIVORCE_METEORS: u32 = 3;
const OPT_MARRY_ASK: u8 = 1;
const OPT_DIVORCE_ASK: u8 = 2;
const OPT_DIVORCE_YES: u8 = 3;
const OPT_CANDIDATE_BASE: u8 = 10;
const MAX_MARRY_CANDIDATES: usize = 10;
/// The ground-item lifetime and killer's pickup window in fetih-legacy.
const GROUND_MS: f64 = 60_000.0;
const LOOT_OWNER_MS: f64 = 20_000.0;
/// How often a team hears how its members are.
const TEAM_STATES_MS: f64 = 400.0;
/// What a line of chat takes of a hero's time to talk, and how much of that it may owe.
const SAY_MS: f64 = 1000.0;
const SAY_DEBT_MS: f64 = 8000.0;
const BAG_FULL: &str = "bag_full";
const NO_SILVER: &str = "no_silver";

pub enum Event {
    /// A connection logged in, to choose a hero.
    Lobby {
        conn: u32,
        account: i64,
        out: Weak<Outbox>,
    },
    /// An account's heroes changed platforms.
    Swapped {
        account: i64,
    },
    /// Hero `name`, if not in the world, is to be deleted, or stays after all.
    Leave {
        account: i64,
        name: String,
        leaves: bool,
    },
    Joined {
        account: i64,
        replace: bool,
        reply: Sender<Result<(), &'static str>>,
        conn: u32,
        name: String,
        out: Arc<Outbox>,
        stream: TcpStream,
        browser: bool,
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
    /// As `data::Spawn`'s.
    camp: Option<String>,
    walled_from: Vec<String>,
    /// A game master's one monster, or a king, gone once dead.
    once: bool,
}

impl Spawn {
    fn once(map: MapId, at: IVec2, spread: i32, kind: &'static data::Monster) -> Self {
        Self {
            map,
            at,
            spread,
            amount: 1,
            respawn_ms: 5000.0,
            kind,
            dir: 0,
            toml: None,
            camp: None,
            walled_from: Vec::new(),
            once: true,
        }
    }
}

#[derive(Clone)]
struct Map {
    width: i32,
    height: i32,
    blocked: Vec<bool>,
    /// Per cell, for dashes: its height and water, and its `geo::regions` region.
    altitude: Vec<i16>,
    water: Vec<bool>,
    region: Vec<u32>,
    /// `geo::landings`, once someone flies here.
    landings: OnceLock<Vec<Option<u32>>>,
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
            landings: OnceLock::new(),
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
        self.landings.take();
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
        self.at(c).map_or(0, |i| i32::from(self.altitude[i]))
    }

    fn can_step(&self, from: IVec2, to: IVec2) -> bool {
        rules::geo::can_step(from, to, |c| self.walkable(c), |c| self.altitude(c))
    }

    fn can_jump(&self, fly: bool, from: Vec2, to: Vec2) -> bool {
        let altitude = |c| match fly.then(|| self.landing(c)).flatten() {
            Some(on) => self.altitude(on),
            None => self.altitude(c),
        };
        let enterable = |c| self.walkable(c) || fly && self.landing(c).is_some();
        rules::geo::can_jump(from, to, enterable, altitude)
    }

    /// Where one flying over `c` comes down, `None` where it can't fly.
    fn landing(&self, c: IVec2) -> Option<IVec2> {
        let i = self.at(c)?;
        if !self.blocked[i] {
            return Some(c);
        }
        let landings = self.landings.get_or_init(|| {
            let altitude = |c| self.altitude(c);
            rules::geo::landings(self.width, self.height, |c| self.ground(c), altitude)
        });
        let on = landings[i]? as i32;
        Some(IVec2::new(on % self.width, on / self.width))
    }

    fn region_at(&self, c: IVec2) -> u32 {
        self.at(c).map_or(0, |i| self.region[i])
    }

    /// Whether a walk/run/charge from `from` to `to` (within `STRIDE`) crosses only walkable cells
    /// climbing or dropping at most `rules::geo::STEP` per cell; flying (`fly`), only what
    /// `rules::geo::can_fly` lets it.
    fn can_walk(&self, fly: bool, from: IVec2, to: IVec2) -> bool {
        let height = |c| Some(self.altitude(self.landing(c)?));
        let can_step = |from, to| match fly {
            true => rules::geo::can_fly(from, to, height),
            false => self.can_step(from, to),
        };
        let d = far(from, to);
        if d == 0 {
            return fly || self.walkable(to);
        }
        if d == 1 {
            return can_step(from, to);
        }
        if d > STRIDE || (!fly && !self.walkable(to)) || (fly && self.landing(to).is_none()) {
            return false;
        }
        let mut prev = from;
        if rules::geo::line(from, to).all(|c| {
            let ok = can_step(prev, c);
            prev = c;
            ok
        }) {
            return true;
        }
        if !fly && (self.region_at(from) == 0 || self.region_at(from) != self.region_at(to)) {
            return false;
        }
        const MAX_RADIUS: i32 = STRIDE + 1;
        const MAX_SIDE: usize = (MAX_RADIUS as usize) * 2 + 1;
        let idx = |c: IVec2| {
            let off = c - from + IVec2::splat(MAX_RADIUS);
            off.y as usize * MAX_SIDE + off.x as usize
        };
        let limit = d + 1;
        let mut seen = [false; MAX_SIDE * MAX_SIDE];
        seen[idx(from)] = true;
        let mut queue = VecDeque::from([(from, 0)]);
        while let Some((cell, dist)) = queue.pop_front() {
            let next_dist = dist + 1;
            for offset in NEIGHBORS {
                let next = cell + offset;
                if next_dist + far(next, to) > limit {
                    continue;
                }
                let slot = &mut seen[idx(next)];
                if *slot || !can_step(cell, next) {
                    continue;
                }
                if next == to {
                    return true;
                }
                *slot = true;
                queue.push_back((next, next_dist));
            }
        }
        false
    }

    fn ground(&self, c: IVec2) -> Ground {
        match self.at(c) {
            Some(i) if !self.blocked[i] => Ground::Open {
                height: i32::from(self.altitude[i]),
            },
            Some(i) if self.water[i] => Ground::Water,
            _ => Ground::Obstacle,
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
        (home, leash): (IVec2, i32),
        taken: &Held,
    ) -> Option<IVec2> {
        if far(from, to) <= reach || far(home, to) > leash + reach {
            return None;
        }
        let open = |from, next| self.can_step(from, next) && taken.lets_by(from, next);
        // A displaced monster outside its leash walks straight back toward home so it cannot lock.
        if far(home, from) > leash {
            return NEIGHBORS
                .into_iter()
                .map(|d| from + d)
                .filter(|&next| far(home, next) < far(home, from) && open(from, next))
                .min_by_key(|&next| (next - home).length_squared());
        }
        let can_step = |from, next| far(home, next) <= leash && open(from, next);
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

        match self.leash_search(from, to, reach, (home, leash), can_step) {
            Ok(first) => Some(first),
            // Others are in the way: up as near as it gets, if a way past them is there at all.
            Err(Some((best, first)))
                if far(best, to) < far(from, to)
                    && self
                        .leash_search(from, to, reach, (home, leash), |a, b| {
                            far(home, b) <= leash && self.can_step(a, b)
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
        (home, leash): (IVec2, i32),
        can_step: impl Fn(IVec2, IVec2) -> bool,
    ) -> Result<IVec2, Option<(IVec2, IVec2)>> {
        let side = leash as usize * 2 + 1;
        let idx =
            |c: IVec2| (c.y - home.y + leash) as usize * side + (c.x - home.x + leash) as usize;
        let mut seen = vec![false; side * side];
        if far(home, from) <= leash {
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

struct Monster {
    map: MapId,
    spawn: usize,
    kind: &'static data::Monster,
    hp: u32,
    /// The heroes who struck it, if it is a boss: any of them may be marked next.
    foes: Vec<u32>,
    /// The heroes who struck it.
    struck: Vec<u32>,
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
    /// When each of its marked blows is ready, and whether the next is the second of a pair.
    blows: Vec<f64>,
    pairs: bool,
    duty: guard::Duty,
    thief: Option<thief::Thief>,
}

impl Monster {
    /// How much of its life is left, in percent, rounded up.
    fn left_percent(&self) -> u32 {
        (u64::from(self.hp) * 100).div_ceil(u64::from(self.kind.life)) as u32
    }

    fn new(spawn: usize, place: &Spawn, home: IVec2, next_wander: f64) -> Self {
        Self {
            map: place.map,
            spawn,
            kind: place.kind,
            hp: place.kind.life,
            foes: Vec::new(),
            struck: Vec::new(),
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
            blows: vec![0.0; place.kind.blows.len()],
            pairs: false,
            marks: fight::Marks::default(),
            duty: guard::Duty::facing(place.dir),
            thief: None,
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

    /// Whether it has something to do though no hero is near: to rise again, bleed or mend, to
    /// go after someone or back home, or to leave.
    fn busy(&self) -> bool {
        self.hp == 0
            || self.marks.ailing()
            || self.target.is_some()
            || self.noticed.is_some()
            || self.returning
            || self.leaves.is_finite()
            || self.duty.busy()
            || (self.kind.guard && self.hp < self.kind.life)
    }

    fn shows_to(&self, hero: u32) -> bool {
        self.thief.as_ref().is_none_or(|t| t.hunter == hero)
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

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Team,
    Marry,
    Trade,
}

/// One hero's question to another.
#[derive(Clone, Copy)]
struct Request {
    to: u32,
    until: f64,
    /// Who would marry them.
    npc: Option<u32>,
}

fn no_team() -> Down {
    Down::TeamRoster {
        members: Vec::new(),
        rules: TeamRules::default(),
    }
}

/// What a player typed, in one line of at most `limit` letters.
fn typed(text: &str, limit: usize) -> String {
    let letters = text.chars().filter(|c| !c.is_control());
    letters.take(limit).collect()
}

struct GroundItem {
    /// The hero that had it, if one did.
    from: Option<String>,
    stack: net::Stack,
    map: MapId,
    cell: IVec2,
    expires: f64,
    owner: Option<String>,
}

impl GroundItem {
    fn appearance(&self, id: u32) -> Down {
        Down::GroundItem {
            id,
            type_id: self.stack[0],
            plus: rules::gear::Stack::from(self.stack).plus,
            cell: self.cell.to_array(),
        }
    }
}

struct Player {
    account: i64,
    joined_at: f64,
    level_before: u32,
    browser: bool,
    ip: Option<std::net::IpAddr>,
    /// How long its player has been doing something, and when it last did.
    active_ms: f64,
    acted_at: f64,
    did: record::Doings,
    history: edit::History,
    hero: net::Hero,
    /// When the next thief can come for it.
    thief_comes: f64,
    look: Look,
    flower_suit: Option<data::Present>,
    gesture: u32,
    /// Its connection, gone once the client disconnects while the hero still lingers.
    link: Option<(Arc<Outbox>, TcpStream)>,
    heroes: IdSet,
    /// Those of `heroes` that can't see it, invisible.
    unseen: IdSet,
    monsters: IdSet,
    npcs: IdSet,
    ground: IdSet,
    talking_npc: Option<u32>,
    displaced_until: f64,
    /// Its Fatal Strikes that its client hasn't answered: till then it moves from where it was.
    flashes: u32,
    /// When it last moved, and how far ahead of time it may move again (ms).
    moved_at: f64,
    move_savings: f64,
    /// The walk it is on, to charge a step only for the ground it covers.
    walk: rules::geo::Walk,
    /// Where on its cell and between cells it stands, or lands.
    at: Vec2,
    /// Its last jump: from where, to where, how long it takes and until when it's in the air.
    jump: Option<(Vec2, Vec2, f64, f64)>,
    speed_preview: bool,
    editing: bool,
    no_cooldowns: bool,
    dirty: bool,
    fight: fight::Fighter,
    fit: fight::Fit,
    trade: Option<Trade>,
    booth: Option<booth::Booth>,
    /// Owner conn ID of the booth this hero is currently viewing.
    viewing_booth: Option<u32>,
    /// The arena match it's fighting.
    bout: Option<arena::Bout>,
    team: Option<u32>,
    team_rules: TeamRules,
    /// What a leader's team was last told of its members.
    team_states: Vec<net::TeamState>,
    /// What it asked another hero, by `Ask`.
    requests: [Vec<Request>; 4],
    /// Candidates shown on the open marriage NPC dialog, matched by option index.
    marry_candidates: Vec<u32>,
    /// Until when what it said takes.
    said_until: f64,
    /// Until when it may say nothing.
    muted_until: f64,
    /// Its name is blue until then.
    crime_until: f64,
    /// Until when it loses nothing if another kills it.
    spared_until: f64,
    /// When it next loses PK points.
    pk_decay_at: f64,
}

impl Player {
    fn cell(&self) -> IVec2 {
        IVec2::from_array(self.hero.cell)
    }

    fn online(&self) -> bool {
        self.link.is_some()
    }

    pub(super) fn out(&self) -> Option<&Outbox> {
        self.link.as_ref().map(|(out, _)| &**out)
    }

    fn disconnect(&mut self) {
        if let Some((out, stream)) = self.link.take() {
            // Its writer sends what's left to say, then closes the connection.
            drop(out);
            let _ = stream.shutdown(Shutdown::Read);
        }
    }

    fn tell(&self, msg: Down) {
        if let Some(out) = self.out() {
            out.tell(&msg);
        }
    }

    /// How many levels the jar it carries is worth.
    fn jar_levels(&self) -> f64 {
        match rules::errand::at(self.hero.errand) {
            Some(errand) => errand.levels,
            None => rules::hunt::day_levels(self.hero.level),
        }
    }

    fn notice(&self, key: &str) {
        self.tell(Down::Notice(key.into()));
    }

    fn refuse(&self, line: impl Into<Line>) {
        self.tell(Down::Refuse(line.into()));
    }

    fn bag_full(&self, id: u32) {
        let line = match self.inv().needed_space(id) {
            Some((w, h)) => Line::new("bag_needs_space")
                .with(Arg::Number(w))
                .with(Arg::Number(h)),
            None => Line::new(BAG_FULL),
        };
        self.refuse(line);
    }

    /// Its client may think it elsewhere.
    fn put_back(&self) {
        self.tell(Down::Place {
            map: self.hero.map,
            at: self.at.to_array(),
            scroll: false,
        });
    }

    fn asks(&self, ask: Ask, to: u32) -> Option<&Request> {
        self.requests[ask as usize].iter().find(|r| r.to == to)
    }

    /// Its life and mana are no more than its stats allow.
    fn fit_life(&mut self) {
        let max = self.stats();
        let hero = &mut self.hero;
        (hero.hp, hero.mp) = (hero.hp.min(max.max_hp), hero.mp.min(max.max_mp));
    }

    fn hurtable(&self, now: f64) -> bool {
        !self.dead() && !self.editing && now >= self.hero.protected_until as f64
    }

    /// Whether others walk round it: alive, on the ground, in sight, and not at the editor.
    fn body(&self, now: f64) -> bool {
        !self.dead() && !self.editing && !self.fight.status.flying(now) && !self.invisible(now)
    }

    /// Tells it that it is muted, if it is.
    fn refuse_muted(&self, now: f64) -> bool {
        let left = self.muted_until - now;
        if left > 0.0 {
            let minutes = (left / 60_000.0).ceil() as u32;
            self.refuse(Line::new("muted").with(Arg::Number(minutes)));
        }
        left > 0.0
    }

    fn invisible(&self, now: f64) -> bool {
        now < self.fight.status.invisible_until
    }

    fn watchers(&self) -> impl Iterator<Item = u32> + '_ {
        let seen = self.heroes.iter().copied();
        seen.filter(|q| !self.unseen.contains(q))
    }

    /// Whether `q`, not of its team, can't see it.
    fn hides_from(&self, q: &Player, now: f64) -> bool {
        self.invisible(now) && (self.team.is_none() || self.team != q.team)
    }

    fn dead(&self) -> bool {
        self.hero.died_at != 0
    }

    fn jailed(&self) -> bool {
        self.hero.map == jail().map
    }

    /// Whether it is no crime to fight it here.
    fn lawless(&self) -> bool {
        self.jailed() || self.hero.map == arena::map()
    }

    fn infamy(&self, now: f64) -> net::Infamy {
        net::Infamy {
            points: self.hero.pk_points,
            crime: now < self.crime_until,
        }
    }

    /// Whether it is flashing or fought another hero or a guard of late: it stays when its
    /// client goes, or who loses could pull the plug.
    fn hunted(&self, now: f64) -> bool {
        now < self.crime_until || now < self.fight.duels_until
    }

    /// Whether it fought or jumped so lately that monsters hear it all round: its next blow or
    /// spell comes a swing after its last.
    fn noisy(&self, now: f64) -> bool {
        let ready = self.fight.next_swing.max(self.fight.next_cast);
        self.jump
            .is_some_and(|(.., lands)| now - lands < sense::NOISE_MS)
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
        let before = self.hero.clone();
        self.apply_shot(inv);
        record::changed(self.account, &before, &self.hero);
    }

    /// Arrows alone are gone, or what it has is the same.
    fn apply_shot(&mut self, inv: &rules::gear::Inventory) {
        self.set_inv(inv);
        self.inventory();
    }

    fn is_offered(&self, slot: usize) -> bool {
        self.trade
            .as_ref()
            .is_some_and(|t| t.offered.iter().any(|&(i, _)| i == slot))
            || self.booth_locks_bag(slot)
    }

    /// The silver it may spend: all but what it offers.
    fn purse(&self) -> u32 {
        let offered = self.trade.as_ref().map_or(0, |t| t.silver);
        self.hero.silver.saturating_sub(offered)
    }

    fn spot_offered(&self, spot: net::Spot) -> bool {
        matches!(spot, net::Spot::Bag(slot) if self.is_offered(slot))
    }

    fn reset_skills(&mut self, mut skills: Vec<(u32, usize)>) {
        rules::skill::lend(&mut skills);
        self.hero.skills = skills;
        self.fight.status.reset();
        self.tell(Down::Skills(self.hero.skills.clone()));
    }
}

pub struct World {
    load: record::Load,
    vfs: Vfs,
    db: Db,
    donors: Vec<net::Donor>,
    broadcasts: broadcast::Broadcasts,
    gifts: gift::Board,
    arena: arena::Arena,
    spawns: Vec<Spawn>,
    exits: IdMap<MapId, Vec<data::Exit>>,
    /// The cells of a map's portals and where others land on it, which monsters keep off.
    doors: IdMap<MapId, Vec<IVec2>>,
    cells: IdMap<MapId, BTreeMap<net::Cell, bool>>,
    map_revives: IdMap<MapId, Option<data::Place>>,
    maps: IdMap<MapId, Option<Map>>,
    players: IdMap<u32, Player>,
    /// Whether accounts may take the day's jar, of those seen since the start, and those not saved yet.
    hunts: HashMap<i64, rules::hunt::Pool>,
    /// When the server stops, once it was told to.
    closes: Option<f64>,
    hunted: HashSet<i64>,
    /// What each account seen since the start can still take from thieves, and the thieves.
    saddles: HashMap<i64, rules::saddle::Saddles>,
    thieves: Vec<u32>,
    /// How heroes that went stood in their fights, until when their names are blue, and when
    /// they went, by name.
    away: HashMap<String, (fight::Fighter, f64, f64)>,
    /// The hero each connection plays: one that took another's place has the hero it had.
    seats: HashMap<u32, u32>,
    /// Connections that have yet to choose a hero, and their accounts.
    lobbies: HashMap<u32, (i64, Weak<Outbox>)>,
    /// Who asked whom what of late, and when it may again: not at once if there was no yes. By
    /// name, or a new connection would ask anew.
    asked: Vec<(Ask, [String; 2], f64)>,
    player_blocks: Blocks,
    monsters: IdMap<u32, Monster>,
    monster_blocks: Blocks,
    camps: HashMap<camp::Key, camp::Camp>,
    /// Those that take their turn even with no hero near.
    busy: IdSet,
    npcs: IdMap<u32, Npc>,
    npc_blocks: Blocks,
    /// Occupied booth carpet NPC ID -> (owner connection ID, hawk message).
    booth_by_npc: IdMap<u32, (u32, String)>,
    ground: IdMap<u32, GroundItem>,
    ground_blocks: Blocks,
    next_ground: u32,
    trade_revision: u64,
    next_monster: u32,
    rng: u32,
    /// Blows and spells on their way, and when they land.
    pending: Vec<(f64, fight::Pending)>,
    /// The blows of the whole hall in one of the tower's, `(map, middle)`: the first, and how many came.
    hall_stage: HashMap<(MapId, IVec2), (usize, usize)>,
    /// Active tower rooms whose floor forbids jumping.
    no_jump: HashSet<MapId>,
    /// What skills left on the ground.
    placed: Vec<fight::Placed>,
    fires: Vec<fight::Fire>,
    /// The daggers stuck in enemies.
    buried: Vec<fight::Buried>,
    next_placed: u32,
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
        life: m.kind.life,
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
                camp: s.camp.clone(),
                walled_from: s.walled_from.clone(),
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
            doors: IdMap::default(),
            cells: data::get()
                .maps()
                .map(|(id, m)| (id, m.cells.clone()))
                .collect(),
            map_revives,
            maps: IdMap::default(),
            players: IdMap::default(),
            closes: None,
            hunts: HashMap::new(),
            hunted: HashSet::new(),
            saddles: HashMap::new(),
            thieves: Vec::new(),
            away: HashMap::new(),
            seats: HashMap::new(),
            lobbies: HashMap::new(),
            asked: Vec::new(),
            player_blocks: Blocks::default(),
            monsters: IdMap::default(),
            monster_blocks: Blocks::default(),
            camps: HashMap::new(),
            busy: IdSet::default(),
            npcs: IdMap::default(),
            npc_blocks: Blocks::default(),
            booth_by_npc: IdMap::default(),
            ground: IdMap::default(),
            ground_blocks: Blocks::default(),
            next_ground: 1,
            trade_revision: 0,
            next_monster: 1,
            rng: 0x2537,
            pending: Vec::new(),
            hall_stage: HashMap::new(),
            no_jump: HashSet::new(),
            placed: Vec::new(),
            fires: Vec::new(),
            buried: Vec::new(),
            next_placed: 0,
            teams_due: 0.0,
            fallen: HashMap::new(),
            start: Instant::now(),
            epoch_ms,
            load: Default::default(),
            data_dir: None,
        };
        world.set_doors();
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
        let mut told = u32::MAX;
        loop {
            let mut heard = 0;
            // Blows land as they are due, not at the next tick.
            let wake = next_tick.min(Instant::now() + self.next_blow());
            let event = events.recv_timeout(wake.saturating_duration_since(Instant::now()));
            let woke = Instant::now();
            match event {
                Ok(event) => {
                    heard += 1;
                    self.hear(event);
                    // What came meanwhile, so that each writer wakes once for all of it.
                    while Instant::now() < wake
                        && let Ok(event) = events.try_recv()
                    {
                        heard += 1;
                        self.hear(event);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            record::cause("fight", None);
            self.land_due(self.now());
            if Instant::now() >= next_tick {
                next_tick = (next_tick + TICK).max(Instant::now());
                let now = self.now();
                // The wall clock: `now` stands still while the computer sleeps.
                if let Ok(time) = SystemTime::now().duration_since(UNIX_EPOCH) {
                    self.turn_archer_master(npc::assassin_hours(time.as_secs_f64() * 1000.0));
                }
                record::cause("tick", None);
                self.tick(now);
                self.tick_log(now);
                if Instant::now() >= next_status {
                    next_status = Instant::now() + Duration::from_secs(5);
                    let online = self.players.values().filter(|p| p.online()).count();
                    if let Err(e) = self.db.publish_status(online) {
                        log::error("save_failed", e).with("what", "status").send();
                    }
                    self.tick_roles();
                    self.tick_mutes();
                    self.tick_leases();
                }
                if now >= next_save {
                    next_save = now + SAVE_MS;
                    self.save_all();
                    if let Err(e) = self.delete_left() {
                        log::error("save_failed", format!("{e:#}"))
                            .with("what", "deleted heroes")
                            .send();
                    }
                }
                if crate::STOP.load(Ordering::Relaxed) {
                    let end = *self.closes.get_or_insert(now + CLOSES_MS);
                    let alone = !self.players.values().any(Player::online);
                    if alone || now >= end || crate::AT_ONCE.load(Ordering::Relaxed) {
                        break;
                    }
                    let left = ((end - now) / 1000.0).ceil() as u32;
                    if left < told && (left <= 5 || [10, 30, 60].contains(&left)) {
                        told = left;
                        let line = Line::new("server_closes").with(Arg::Number(left));
                        for p in self.players.values() {
                            p.tell(Down::Notice(line.clone()));
                        }
                    }
                }
            }
            self.players
                .values()
                .filter_map(Player::out)
                .for_each(Outbox::flush);
            let took = woke.elapsed().as_secs_f64() * 1000.0;
            self.load.step(took, heard);
        }
        let now = self.now();
        for p in self.players.values_mut() {
            p.write_doings(now);
        }
        if !self.save_all() {
            anyhow::ensure!(self.save_all(), "final save failed");
        }
        self.db.clear_status()
    }

    /// Mutes given and ended on the website.
    fn tick_mutes(&mut self) {
        let now = self.now();
        for id in self.heroes_where(|_| true) {
            let until = match self.db.muted_until(self.players[&id].account) {
                Ok(until) => until,
                Err(e) => {
                    log::error("load_failed", format!("{e:#}"))
                        .with("what", "mute")
                        .send();
                    return;
                }
            };
            let p = self.player(id);
            // The database keeps whole milliseconds.
            if until == p.muted_until.trunc() {
                continue;
            }
            let was = std::mem::replace(&mut p.muted_until, until);
            if was.max(until) <= now {
                continue;
            }
            let minutes = ((until - now) / 60_000.0).ceil() as u32;
            p.tell(Down::Notice(match minutes {
                0 => Line::new("unmuted"),
                _ => Line::new("muted").with(Arg::Number(minutes)),
            }));
        }
    }

    /// What an account may do can change while its heroes play: the banned go at once.
    fn tick_roles(&mut self) {
        for id in self.heroes_where(|_| true) {
            let role = match self.db.role(self.players[&id].account) {
                // The banned may have been choosing a hero when it came.
                Ok(role) if role != self.players[&id].hero.role || role == net::Role::Banned => {
                    role
                }
                Ok(_) => continue,
                Err(e) => {
                    log::error("load_failed", format!("{e:#}"))
                        .with("what", "role")
                        .send();
                    return;
                }
            };
            let p = self.player(id);
            p.logs(log::info("role_changed"))
                .with("from", p.hero.role.key())
                .with("to", role.key())
                .send();
            p.hero.role = role;
            p.editing &= role.commands();
            p.speed_preview &= role.commands();
            p.no_cooldowns &= role.commands();
            if role == net::Role::Banned {
                p.tell(Down::Refused("banned".into()));
                self.depart(id);
                continue;
            }
            p.tell(Down::Role(id, role));
            let p = &self.players[&id];
            self.tell_watchers(id, Down::Role(id, p.hero.shown_role()));
            if role.commands() {
                p.tell(self.editable(p.hero.map));
            }
        }
    }

    fn hear(&mut self, event: Event) {
        match event {
            Event::Lobby { conn, account, out } => {
                self.lobbies.insert(conn, (account, out));
                self.tell_lobbies(account);
            }
            Event::Swapped { account } => self.tell_lobbies(account),
            Event::Leave {
                account,
                name,
                leaves,
            } => {
                if self.playing(&name, 0).is_none() {
                    let done = match self.db.leave(&name, account, leaves) {
                        Ok(true) => Some(log::info("hero_leaves").with("leaves", leaves)),
                        // It isn't this player's.
                        Ok(false) => None,
                        Err(e) => {
                            let failed = log::error("save_failed", format!("{e:#}"));
                            Some(failed.with("what", "leaves"))
                        }
                    };
                    if let Some(done) = done {
                        done.account(account).hero(&name).send();
                    }
                }
                self.tell_lobbies(account);
            }
            Event::Joined {
                account,
                replace,
                reply,
                conn,
                name,
                out,
                stream,
                browser,
            } => {
                let allowed = if self.closes.is_some() {
                    Err("server_closing")
                } else if !replace && self.playing(&name, conn).is_some() {
                    Err("hero_online")
                } else if !matches!(self.db.owned(&name, account), Ok(Some(_))) {
                    Err("cant_load_hero")
                } else {
                    Ok(())
                };
                if reply.send(allowed).is_ok() && allowed.is_ok() {
                    self.joined(conn, account, &name, out, stream, browser);
                }
            }
            Event::Up { conn, msg } => {
                if let Some(&id) = self.seats.get(&conn) {
                    self.handle(id, msg);
                }
            }
            Event::Left { conn } => {
                if let Some(id) = self.seats.remove(&conn) {
                    self.left(id);
                }
            }
        }
    }

    /// Tells who is choosing one of `account`'s heroes how they are now.
    fn tell_lobbies(&mut self, account: i64) {
        self.lobbies.retain(|_, (_, out)| out.strong_count() > 0);
        let lobbies = self.lobbies.values().filter(|(a, _)| *a == account);
        let outs: Vec<_> = lobbies.filter_map(|(_, out)| out.upgrade()).collect();
        if outs.is_empty() {
            return;
        }
        let (mut heroes, slots) = match self.db.roster(account) {
            Ok(roster) => roster,
            Err(e) => {
                log::error("load_failed", format!("{e:#}"))
                    .account(account)
                    .with("what", "roster")
                    .send();
                return;
            }
        };
        for hero in heroes.iter_mut().flatten() {
            hero.online = self.playing(&hero.name, 0).is_some();
        }
        tell_all(outs.iter().map(|o| &**o), &Down::Roster { heroes, slots });
        outs.iter().for_each(|out| out.flush());
    }

    /// Map `id`, loaded and peopled with its monsters the first time it's asked for.
    fn map(&mut self, id: MapId) -> Option<&Map> {
        if !self.maps.contains_key(&id) && id.copy_of().is_some() {
            let map = self.map(id.original()).cloned();
            self.maps.insert(id, map);
        } else if !self.maps.contains_key(&id) {
            let map = match DMap::find(&self.vfs, &id.get().art) {
                Ok((_, mut dmap)) => {
                    dmap.stamp_scenes(&self.vfs);
                    Some(Map::new(&dmap, self.cells.get_mut(&id).unwrap()))
                }
                Err(e) => {
                    log::error("load_failed", format!("{e:#}"))
                        .with("what", "map")
                        .with("map", id.key())
                        .send();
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

    fn can_move(&mut self, map: MapId, fly: bool, from: Vec2, to: Vec2, step: net::Step) -> bool {
        self.map(map).is_some_and(|m| match step {
            net::Step::Jump => m.can_jump(fly, from, to),
            net::Step::Walk | net::Step::Run | net::Step::Charge => {
                m.can_walk(fly, rules::geo::cell(from), rules::geo::cell(to))
            }
        })
    }

    fn populate(&mut self, map: MapId) {
        let now = self.now();
        for spawn in 0..self.spawns.len() {
            if self.spawns[spawn].map != map || self.spawns[spawn].kind.thief {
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
        if let Some(camp) = self.camp_of(id) {
            self.camps.entry(camp).or_default().members.push(id);
        }
        Some(id)
    }

    fn living_kind(&self, map: MapId, kind: &str) -> bool {
        self.monsters
            .values()
            .any(|m| m.hp > 0 && m.map == map && m.kind.key == kind)
    }

    /// Monster `id` fell: the last of enough aides brings their king to where it stood.
    fn mourn(&mut self, id: u32, now: f64) {
        let m = &self.monsters[&id];
        let (map, cell) = (m.map, m.cell);
        let Some(king) = m.kind.king.as_deref() else {
            return;
        };
        if self.living_kind(map, king) {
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
        if self.living_kind(map, king) {
            return;
        }
        let mut spawns = self.spawns.iter();
        let spawn = spawns
            .position(|s| s.once && s.map == map && s.kind.key == king)
            .unwrap_or(self.spawns.len());
        self.set_spawn(spawn, Spawn::once(map, at, 2, &data::get().monsters[king]));
        let Some(id) = self.add_monster(spawn, now) else {
            return;
        };
        self.monster(id).leaves = now + KING_STAYS_MS;
        self.busy.insert(id);
        let cell = self.monsters[&id].cell.to_array();
        for hero in self.heroes_where(|p| p.hero.map == map) {
            self.refresh(hero);
            self.players[&hero].tell(Down::KingCame {
                king: king.into(),
                cell,
            });
        }
        self.tell_monster_watchers(id, Down::MonsterBorn { id, cell });
        self.say(id, "king_comes", 100, now);
    }

    fn set_spawn(&mut self, index: usize, spawn: Spawn) {
        if index == self.spawns.len() {
            self.spawns.push(spawn);
        } else {
            self.spawns[index] = spawn;
        }
    }

    fn heroes_where(&self, holds: impl Fn(&Player) -> bool) -> Vec<u32> {
        let heroes = self.players.iter().filter(|(_, p)| holds(p));
        heroes.map(|(&id, _)| id).collect()
    }

    /// Messenger `id` sends the nearest idle monster around it after `hero`.
    fn send_one(&mut self, id: u32, hero: u32, now: f64) {
        let (map, cell) = (self.monsters[&id].map, self.monsters[&id].cell);
        let nearest = self
            .monster_blocks
            .near(map, cell, CALL)
            .filter(|(id, _)| {
                let m = &self.monsters[id];
                m.hp > 0 && m.target.is_none() && !m.kind.guard && !m.kind.passive
            })
            .map(|(id, at)| (far(at, cell), id))
            .min();
        if let Some((_, called)) = nearest {
            let m = self.monster(called);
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
                if !taken.contains(c) {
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
            .find(|&c| m.walkable(c) && !taken.contains(c))
            .or(held)
    }

    fn appearance(&self, id: u32) -> Down {
        let p = &self.players[&id];
        Down::Appear {
            id,
            title: self.title(&p.hero),
            flower_mark: self.gifts.mark(&p.hero),
            name: p.hero.name.clone(),
            role: p.hero.shown_role(),
            profession: p.hero.profession,
            level: p.hero.level,
            look: p.look,
            face: p.hero.face,
            flag: p.hero.flag.clone(),
            spouse: p.hero.spouse.clone(),
            at: p.at.to_array(),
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
        self.tell_heroes(self.players[&id].watchers(), msg);
    }

    /// Tells hero `id` and everyone who sees it.
    fn tell_near(&self, id: u32, msg: Down) {
        let watchers = self.players[&id].watchers();
        self.tell_heroes(watchers.chain([id]), msg);
    }

    /// Takes hero `id`, invisible, from the sight of who may not see it, and gives it back to
    /// who may again.
    fn sight(&mut self, id: u32, now: f64) {
        let p = &self.players[&id];
        let near = p.heroes.iter().copied();
        let unseen: IdSet = near
            .filter(|q| p.hides_from(&self.players[q], now))
            .collect();
        let lost = unseen.iter().copied().filter(|q| !p.unseen.contains(q));
        self.tell_heroes(lost, Down::Gone(id));
        let found = p.unseen.iter().copied();
        let found = found.filter(|q| !unseen.contains(q) && p.heroes.contains(q));
        self.tell_heroes(found, self.appearance(id));
        self.player(id).unseen = unseen;
    }

    fn tell_heroes(&self, ids: impl IntoIterator<Item = u32>, msg: Down) {
        tell_all(
            ids.into_iter().filter_map(|id| self.players[&id].out()),
            &msg,
        );
    }

    fn tell_everyone(&self, msg: Down) {
        tell_all(self.players.values().filter_map(Player::out), &msg);
    }

    fn tell_monster_watchers(&self, id: u32, msg: Down) {
        tell_all(self.monster_watchers(id).filter_map(Player::out), &msg);
    }

    fn close_npc(npcs: &IdMap<u32, Npc>, p: &mut Player) {
        if let Some(npc_id) = p.talking_npc.take() {
            let npc = npcs.get(&npc_id);
            let is_shop = npc.is_some_and(|n| {
                matches!(
                    n.job,
                    Some(Job::Bank | Job::Blesses | Job::Breeds | Job::Forges)
                ) || !n.shop.is_empty()
            });
            let honors = |n: &Npc| matches!(n.job, Some(Job::Teleports(t)) if !t.honors.is_empty());
            if is_shop || npc.is_some_and(honors) {
                p.tell(Down::ShopClose);
            }
            if !is_shop {
                p.tell(Down::NpcDialogClose);
            }
        }
    }

    /// Hero `p` has the window of an NPC of this job open, and it in view.
    fn at_counter(&self, p: &Player, job: impl Fn(&Job) -> bool) -> bool {
        p.talking_npc
            .and_then(|id| self.npcs.get(&id))
            .is_some_and(|n| n.job.is_some_and(&job) && n.in_view(p.hero.map, p.cell()))
    }

    /// NPC `npc_id` says `dialog` to hero `id`.
    fn npc_says(&self, id: u32, npc_id: u32, dialog: net::NpcDialog) {
        let face = self.npcs[&npc_id].portrait();
        self.players[&id].tell(Down::NpcDialog(net::NpcDialog { face, ..dialog }));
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

    /// Hero `id` pays `price` for what `edit` gives it, if it can.
    fn pay(&mut self, id: u32, price: u32, edit: impl FnOnce(&mut net::Hero)) -> bool {
        let p = &self.players[&id];
        if p.purse() < price {
            p.refuse(NO_SILVER);
            return false;
        }
        self.edit_items(id, |hero| {
            hero.silver -= price;
            edit(hero);
            true
        })
    }

    fn joined(
        &mut self,
        conn: u32,
        account: i64,
        name: &str,
        out: Arc<Outbox>,
        stream: TcpStream,
        browser: bool,
    ) {
        let fails = |error: log::Event, what: &str| {
            error.account(account).hero(name).with("what", what).send();
        };
        self.lobbies.remove(&conn);
        if let Some(id) = self.named(name, conn) {
            return self.taken_up(id, conn, out, stream, browser);
        }
        let ip = stream.peer_addr().ok().map(|a| a.ip());
        let returned;
        let mut hero = match self.db.hero(name) {
            Ok(Some(hero)) => {
                returned = self.db.tree_returned(&hero).unwrap_or_default();
                hero
            }
            result => {
                let why = match result {
                    Err(e) => format!("{e:#}"),
                    Ok(_) => "no such hero".into(),
                };
                fails(log::error("load_failed", why), "hero");
                out.tell(&Down::Refused("cant_load_hero".into()));
                return;
            }
        };
        if !self.hunts.contains_key(&account) {
            match self.db.hunt(account) {
                Ok(pool) => self.hunts.insert(account, pool),
                Err(e) => {
                    fails(log::error("load_failed", format!("{e:#}")), "jars");
                    out.tell(&Down::Refused("cant_load_hero".into()));
                    return;
                }
            };
        }
        if !self.saddles.contains_key(&account) {
            match self.db.saddles(account) {
                Ok(saddles) => self.saddles.insert(account, saddles),
                Err(e) => {
                    fails(log::error("load_failed", format!("{e:#}")), "saddles");
                    out.tell(&Down::Refused("cant_load_hero".into()));
                    return;
                }
            };
        }
        let muted_until = self.db.muted_until(account).unwrap_or_else(|e| {
            fails(log::error("load_failed", format!("{e:#}")), "mute");
            0.0
        });
        let day = npc::day(self.now());
        let pool = self.hunts.get_mut(&account).unwrap();
        pool.fill(day);
        self.saddles.get_mut(&account).unwrap().fill(day);
        if hero.level >= rules::tower::FROM_LEVEL {
            hero.tower.fill(day);
        }
        if let Some(out) = Self::left_in_tower(hero.map) {
            (hero.map, hero.cell) = (out.map, out.at);
        }
        // The server stopped in the middle of its match, which costs it nothing.
        let fought = Self::left_in_arena(&hero);
        // It may have left in flight.
        let at = IVec2::from_array(hero.cell);
        if let Some(on) = self.map(hero.map).and_then(|m| m.landing(at)) {
            hero.cell = on.to_array();
        }
        if fought || !self.walkable(hero.map, IVec2::from_array(hero.cell)) {
            let start = self.home();
            (hero.map, hero.cell) = (start.map, start.at);
        }
        if fought {
            (hero.hp, hero.died_at) = (0, 0);
        }
        // Not into one who stands where it left off.
        hero.cell = self
            .open_cell(conn, hero.map, IVec2::from_array(hero.cell), ARRIVAL)
            .to_array();
        let map = hero.map;
        let at = IVec2::from_array(hero.cell).as_vec2();
        let mut player = Player {
            thief_comes: 0.0,
            account,
            joined_at: self.now(),
            level_before: hero.level,
            browser,
            ip,
            active_ms: 0.0,
            acted_at: self.now(),
            did: record::Doings::new(self.now()),
            history: edit::History::default(),
            fit: fight::Fit::of(&hero, [false; 2]),
            hero,
            look: Look::default(),
            flower_suit: None,
            gesture: 0,
            link: Some((out, stream)),
            heroes: IdSet::default(),
            unseen: IdSet::default(),
            monsters: IdSet::default(),
            npcs: IdSet::default(),
            ground: IdSet::default(),
            talking_npc: None,
            displaced_until: 0.0,
            flashes: 0,
            moved_at: self.now(),
            move_savings: MOVE_SAVINGS_MS,
            walk: rules::geo::Walk::default(),
            at,
            jump: None,
            speed_preview: false,
            editing: false,
            no_cooldowns: false,
            dirty: false,
            fight: fight::Fighter::new(self.now()),
            trade: None,
            booth: None,
            viewing_booth: None,
            bout: None,
            team: None,
            team_rules: TeamRules::default(),
            team_states: Vec::new(),
            requests: Default::default(),
            marry_candidates: Vec::new(),
            said_until: 0.0,
            muted_until,
            crime_until: 0.0,
            spared_until: 0.0,
            pk_decay_at: self.now() + rules::pk::DECAY_MS,
        };
        let own = &mut player.hero;
        own.worn.resize(net::WORN_SLOTS, None);
        own.alt.resize(net::WORN_SLOTS, None);
        own.worn_pos.resize(net::WORN_SLOTS, [0, 0]);
        own.alt_pos.resize(net::WORN_SLOTS, [0, 0]);
        let bag = std::mem::take(&mut own.bag);
        let mut inv = player.inv();
        let overflow = inv.restore_bag(&bag);
        let bank_changed = !overflow.is_empty();
        for item in overflow {
            let tabs = &mut player.hero.bank.tabs;
            let Some((tab, cell)) = tabs.iter_mut().find_map(|tab| {
                let cell = tab.free_spot(item[0])?;
                Some((tab, cell))
            }) else {
                let why = format!("no room in bag or bank for {}", item[0]);
                fails(log::error("load_failed", why), "items");
                player.tell(Down::Refused("cant_load_hero".into()));
                return;
            };
            tab.slots[cell] = Some(item);
        }
        // Its tree may have come back since it left, and Perseverance with it.
        inv.free_left_hands();
        player.set_inv(&inv);
        if bank_changed && !self.save_transfer(&[&player.hero], Some((account, &player.hero.bank)))
        {
            player.tell(Down::Refused("cant_load_hero".into()));
            return;
        }
        player.refit();
        for (skill, level) in rules::skill::starter() {
            if !player.hero.skills.iter().any(|&(kind, _)| kind == skill) {
                player.hero.skills.push((skill, level));
            }
        }
        let now = self.now();
        match self.away.remove(&player.hero.name) {
            Some((mut fight, crime_until, left)) => {
                fight.back(left, now);
                (player.fight, player.crime_until) = (fight, crime_until);
            }
            None => {
                player.fight.status.vigor = player.inv().max_vigor().max(rules::gear::BASE_VIGOR)
            }
        }
        // A new or newly risen hero comes in whole.
        if !player.dead() && player.hero.hp == 0 {
            (player.hero.hp, player.hero.mp) = (u32::MAX, u32::MAX);
        }
        player.fit_life();
        if !player.dead() {
            let [hp, mp] = player.fight.tick_potions(now);
            if hp > 0 || mp > 0 {
                player.restore(hp, mp);
            }
        }
        player.fight.status.shackled_until = player.hero.shackled_until as f64;
        player.fight.status.protected_until = player.hero.protected_until as f64;
        player.look = player.derived_look(self.now());
        let account = player.account;
        self.player_blocks.insert(conn, map, player.cell());
        self.players.insert(conn, player);
        self.seats.insert(conn, conn);
        self.welcome(conn, false);
        if bank_changed {
            self.sync_bank(conn);
        }
        if returned {
            self.players[&conn].notice("tree_returned");
        }
        self.refresh(conn);
        self.show_marks(conn);
        self.enters_cave(conn);
        self.tell_lobbies(account);
    }

    /// A new connection takes its player's place in hero `id`, which stands in the world: nobody
    /// near it sees any of that.
    fn taken_up(&mut self, id: u32, conn: u32, out: Arc<Outbox>, stream: TcpStream, browser: bool) {
        let now = self.now();
        // Told why, and cut off once its writer has sent that.
        self.players[&id].tell(Down::Replaced);
        self.unlink(id);
        self.seats.retain(|_, hero| *hero != id);
        self.seats.insert(conn, id);
        let role = self.db.role(self.players[&id].account);
        let p = self.player(id);
        p.write_doings(now);
        if let Ok(role) = role {
            p.hero.role = role;
        }
        p.ip = stream.peer_addr().ok().map(|a| a.ip());
        (p.link, p.browser) = (Some((out, stream)), browser);
        (p.joined_at, p.level_before) = (now, p.hero.level);
        (p.active_ms, p.acted_at) = (0.0, now);
        p.history = edit::History::default();
        // What its last client was in the middle of, and this one knows nothing of.
        (p.flashes, p.displaced_until) = (0, 0.0);
        (p.speed_preview, p.no_cooldowns) = (false, false);
        p.marry_candidates.clear();
        p.fight.sent = None;
        p.monsters.clear();
        p.npcs.clear();
        p.ground.clear();
        if std::mem::take(&mut p.gesture) != 0 {
            self.tell_watchers(id, Down::Gestured { id, action: 0 });
        }
        self.welcome(id, true);
        let p = &self.players[&id];
        if !p.dead() {
            // It may stand between two cells.
            p.put_back();
        }
        p.tell(Down::NoJump(self.no_jump.contains(&p.hero.map)));
        for &q in &p.heroes {
            if !self.players[&q].unseen.contains(&id) {
                p.tell(self.appearance(q));
            }
        }
        if let Some(leader) = p.team {
            self.send_team(leader);
        }
        self.refresh(id);
        self.show_marks(id);
        self.forget_placed(id);
        let account = self.players[&id].account;
        self.tell_lobbies(account);
    }

    /// Tells the client of hero `id`, just come, who it is and how it stands.
    fn welcome(&mut self, id: u32, replaced: bool) {
        let player = &self.players[&id];
        let hero = Box::new(player.hero.clone());
        player.tell(Down::Welcome {
            id,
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
        self.tell_map(player);
        self.send_nobility(player);
        self.send_gifts(player);
        let jar = self.hunts[&player.account].left > 0;
        player.tell(Down::Jar(jar, player.hero.jar, player.hero.errand));
        player.tell(Down::Thieves(self.saddles[&player.account].left));
        player.tell(Down::ArenaWins(self.arena.wins(&player.hero.name)));
        player.tell(Down::Honor(self.honor(player)));
        player.tell(Down::FlowerMark(id, self.gifts.mark(&player.hero)));
        self.send_last_broadcast(player);
        if player.infamy(self.now()).crime {
            let infamy = player.infamy(self.now());
            player.tell(Down::Infamy { id, infamy });
        }
        match store::remind(&self.db.0, player.account) {
            Ok(true) => player.notice("confirm_email"),
            Ok(false) => {}
            Err(e) => player
                .logs(log::error("save_failed", format!("{e:#}")))
                .with("what", "reminder")
                .send(),
        }
        player
            .logs(log::info("joined"))
            .ip(player.ip)
            .with("level", player.hero.level)
            .with("replaced", replaced)
            .with("browser", player.browser)
            .send();
        player.write_play(self.now());
        self.expected(id);
    }

    fn left(&mut self, conn: u32) {
        let Some(p) = self.players.get(&conn) else {
            return;
        };
        if !p.hunted(self.now()) {
            self.depart(conn);
            return;
        }
        self.unlink(conn);
        let p = &self.players[&conn];
        p.logs(log::info("cut_off_in_fight")).send();
        let account = p.account;
        self.tell_lobbies(account);
    }

    /// Hero `id` stays in the world, its client gone.
    fn unlink(&mut self, id: u32) {
        self.arena_withdraw(id);
        self.leave_match(id);
        self.cancel_trade(id);
        self.close_booth(id);
        self.close_booth_view(id);
        self.clear_requests(id, Ask::Marry);
        self.clear_requests(id, Ask::Team);
        self.clear_requests(id, Ask::Trade);
        let p = self.players.get_mut(&id).unwrap();
        Self::close_npc(&self.npcs, p);
        p.editing = false;
        p.disconnect();
    }

    fn depart(&mut self, conn: u32) {
        if !self.players.contains_key(&conn) {
            return;
        }
        self.arena_withdraw(conn);
        self.leave_match(conn);
        self.cancel_trade(conn);
        self.close_booth(conn);
        self.clear_requests(conn, Ask::Marry);
        self.leave_team(conn, false);
        self.clear_requests(conn, Ask::Trade);
        let now = self.now();
        let p = self.player(conn);
        p.write_doings(now);
        p.logs(log::info("left"))
            .with("seconds", ((now - p.joined_at) / 1000.0).round())
            .with("level", p.hero.level)
            .send();
        let p = &self.players[&conn];
        for last in [false, true] {
            let Err(e) = self.db.save(&p.hero) else { break };
            p.logs(log::error("save_failed", format!("{e:#}")))
                .with("what", "hero")
                .with("lost", last)
                .send();
        }
        self.tell_watchers(conn, Down::Gone(conn));
        let mut p = self.players.remove(&conn).expect("checked above");
        self.player_blocks.remove(conn, p.hero.map, p.cell());
        self.clear_room(p.hero.map);
        p.disconnect();
        let away = (p.fight, p.crime_until, self.now());
        self.away.insert(p.hero.name, away);
        for q in p.heroes {
            if let Some(q) = self.players.get_mut(&q) {
                q.heroes.remove(&conn);
            }
        }
        self.tell_lobbies(p.account);
    }

    fn save_all(&mut self) -> bool {
        let dirty = self.heroes_where(|p| p.dirty);
        if dirty.is_empty() && self.hunted.is_empty() {
            return true;
        }
        let pools: Vec<_> = self.hunted.iter().map(|&a| (a, self.hunts[&a])).collect();
        let heroes: Vec<&net::Hero> = dirty.iter().map(|id| &self.players[id].hero).collect();
        if let Err(e) = self.db.save_hunters(&heroes, &pools) {
            log::error("save_failed", format!("{e:#}"))
                .with("what", "heroes")
                .with("heroes", heroes.len())
                .send();
            return false;
        }
        self.hunted.clear();
        for id in dirty {
            self.player(id).dirty = false;
        }
        true
    }

    /// Heroes whose players had them deleted are gone.
    fn delete_left(&mut self) -> Result<()> {
        let names = self.db.delete_left()?;
        if names.is_empty() {
            return Ok(());
        }
        for (name, account) in &names {
            log::info("hero_deleted")
                .account(*account)
                .hero(name)
                .send();
            self.away.remove(name);
            self.arena.forget(name);
            self.tell_lobbies(*account);
            for id in self.heroes_where(|p| p.hero.spouse.as_ref() == Some(name)) {
                self.wed(id, None);
            }
        }
        // Whoever was behind them moves up.
        let titles = self
            .players
            .iter()
            .map(|(&id, p)| (id, self.title(&p.hero)));
        let titles: Vec<_> = titles.collect();
        let gifts = self.gift_states();
        self.donors = self.db.donors()?;
        self.gifts = gift::Board::load(&self.db, self.gifts.day)?;
        for (id, old) in titles {
            let p = &self.players[&id];
            if self.title(&p.hero) != old {
                self.send_nobility(p);
                self.tell_title(id);
            }
        }
        self.sync_gifts(gifts, &[]);
        Ok(())
    }

    fn save_player(db: &mut Db, p: &mut Player) {
        p.dirty = false;
        if let Err(e) = db.save(&p.hero) {
            p.dirty = true;
            p.logs(log::error("save_failed", format!("{e:#}")))
                .with("what", "hero")
                .send();
        }
    }

    /// Shows hero `id` the roles that came into view and hides those that left it, and shows
    /// it to the heroes it came near.
    fn refresh(&mut self, id: u32) {
        let now = self.now();
        let p = &self.players[&id];
        let (map, cell, room) = (p.hero.map, p.cell(), p.room());
        let sees =
            |q: &Player| q.hero.map == map && q.room() == room && far(q.cell(), cell) <= VIEW;
        let lost = p.heroes.iter().copied();
        let lost: Vec<u32> = lost.filter(|q| !sees(&self.players[q])).collect();
        let found: Vec<u32> = self
            .player_blocks
            .near(map, cell, VIEW)
            .map(|(q, _)| q)
            .filter(|q| *q != id && !p.heroes.contains(q) && sees(&self.players[q]))
            .collect();
        for q in lost {
            for (a, b) in [(id, q), (q, id)] {
                let a = self.player(a);
                a.heroes.remove(&b);
                a.unseen.remove(&b);
                a.tell(Down::Gone(b));
            }
        }
        for q in found {
            for (a, b) in [(id, q), (q, id)] {
                self.player(a).heroes.insert(b);
                if self.players[&b].hides_from(&self.players[&a], now) {
                    self.player(b).unseen.insert(a);
                } else {
                    self.players[&a].tell(self.appearance(b));
                }
            }
        }
        fn sync_seen(
            seen: &mut IdSet,
            blocks: &Blocks,
            map: MapId,
            cell: IVec2,
            out: Option<&Outbox>,
            near: impl Fn(u32) -> bool,
            gone: impl Fn(u32) -> Down,
            appear: impl Fn(u32) -> Option<Down>,
        ) {
            seen.retain(|&k| {
                let keep = near(k);
                if !keep && let Some(out) = out {
                    out.tell(&gone(k));
                }
                keep
            });
            for (k, _) in blocks.near(map, cell, VIEW) {
                if !seen.contains(&k)
                    && let Some(msg) = appear(k)
                {
                    seen.insert(k);
                    if let Some(out) = out {
                        out.tell(&msg);
                    }
                }
            }
        }
        let now = self.now();
        let p = self.players.get_mut(&id).unwrap();
        let out = p.link.as_ref().map(|(out, _)| &**out);
        sync_seen(
            &mut p.monsters,
            &self.monster_blocks,
            map,
            cell,
            out,
            |m| self.monsters[&m].map == map && far(self.monsters[&m].cell, cell) <= VIEW,
            Down::MonsterGone,
            |m| {
                let m_ = &self.monsters[&m];
                (m_.hp > 0 && m_.shows_to(id)).then(|| monster_appear(m_, m, now))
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
                    if let Some(out) = out {
                        out.tell(&msg);
                    }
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
        let out = p.link.as_ref().map(|(out, _)| &**out);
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
    }

    fn move_monster(&mut self, id: u32, cell: IVec2, gait: Gait) {
        let now = self.now();
        let m = self.monsters.get_mut(&id).unwrap();
        let (map, from) = (m.map, m.cell);
        m.go(cell, gait, now);
        self.monster_blocks.move_role(id, (map, from), (map, cell));
        if from != cell {
            for (hero, at) in self.player_blocks.near(map, from, VIEW) {
                let p = self.players.get_mut(&hero).unwrap();
                if far(at, cell) > VIEW && p.monsters.remove(&id) {
                    p.tell(Down::MonsterGone(id));
                }
            }
        }
        for (hero, _) in self.player_blocks.near(map, cell, VIEW) {
            if !m.shows_to(hero) {
                continue;
            }
            let p = self.players.get_mut(&hero).unwrap();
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

    fn tell_npc_watchers(&self, id: u32, msg: Down) {
        let watchers = self.players.values().filter(|p| p.npcs.contains(&id));
        tell_all(watchers.filter_map(Player::out), &msg);
    }

    /// Has the archer master cast himself into or out of his assassin form.
    fn turn_archer_master(&mut self, assassin: bool) {
        let mut npcs = self.npcs.values_mut();
        let Some(npc) = npcs.find(|n| n.is_archer_master() && n.assassin != assassin) else {
            return;
        };
        npc.assassin = assassin;
        let (id, look) = (npc.id, npc.shown_look());
        self.tell_npc_watchers(id, Down::NpcShadow { id, look });
    }

    fn tick(&mut self, now: f64) {
        self.fight_tick(now);
        for id in self.heroes_where(|p| !p.online() && !p.hunted(now)) {
            self.depart(id);
        }
        self.tick_broadcasts(now);
        self.tick_gifts(now);
        self.tick_hunts(now);
        self.tick_tower(now);
        self.tick_thieves(now);
        self.tick_arena(now);
        self.tick_teams(now);
        for id in self.heroes_where(|p| p.invisible(now) || !p.unseen.is_empty()) {
            self.sight(id, now);
        }
        for ask in [Ask::Team, Ask::Marry, Ask::Trade] {
            for id in self.heroes_where(|p| p.requests[ask as usize].iter().any(|r| now >= r.until))
            {
                self.clear_matching(id, ask, |r| now >= r.until);
            }
        }
        let expired: Vec<_> = self
            .ground
            .iter()
            .filter_map(|(&id, item)| (now >= item.expires).then_some(id))
            .collect();
        for id in expired {
            self.remove_ground(id);
        }
        // Who has no hero near and nothing going on rests.
        let mut awake = std::mem::take(&mut self.busy);
        awake.extend(self.monster_blocks.near_any(&self.player_blocks));
        let camps: HashSet<camp::Key> = awake.iter().filter_map(|&id| self.camp_of(id)).collect();
        for camp in camps {
            self.camp_turn(&camp, now);
        }
        for id in awake {
            self.monster_turn(id, now);
            if self.monsters.get(&id).is_some_and(Monster::busy) {
                self.busy.insert(id);
            }
        }
    }

    /// Hero `id`, who is in the world.
    fn player(&mut self, id: u32) -> &mut Player {
        self.players.get_mut(&id).unwrap()
    }

    fn monster(&mut self, id: u32) -> &mut Monster {
        self.monsters.get_mut(&id).unwrap()
    }

    fn monster_turn(&mut self, id: u32, now: f64) {
        let Some(m) = self.monsters.get(&id) else {
            return;
        };
        if m.kind.thief {
            return;
        }
        if m.hp == 0 {
            if self.waits_to_rise(id, now) {
                return;
            }
            let m = &self.monsters[&id];
            let spawn = m.spawn;
            let Spawn {
                respawn_ms,
                once,
                ref camp,
                ..
            } = self.spawns[spawn];
            if camp.is_some() {
                return;
            }
            if now - m.died < respawn_ms {
                return;
            }
            if once {
                return self.remove_monster(id);
            }
            if m.kind.boss && self.living_kind(m.map, &m.kind.key) {
                return;
            }
            self.monster_rises(id, now);
        } else if m.kind.passive {
            // It only stands there to be hit.
        } else if now >= m.leaves {
            self.remove_monster(id);
        } else if m.kind.guard {
            self.keep_watch(id, now);
        } else if !self.think(id, now) && now >= self.monsters[&id].next_wander {
            let m = &self.monsters[&id];
            let (map, home, cell) = (m.map, m.home, m.cell);
            let wait = WANDER_MS.0 + self.below(WANDER_MS.1 - WANDER_MS.0);
            let goal = cell + NEIGHBORS[self.below(NEIGHBORS.len() as u32) as usize];
            self.monster(id).next_wander = now + wait as f64;
            if far(home, goal) <= WANDER
                && self.can_step(map, cell, goal)
                && !self.cell_taken(map, goal, id)
            {
                self.move_monster(id, goal, Gait::Walk);
            }
        }
    }

    fn monster_rises(&mut self, id: u32, now: f64) {
        let m = &self.monsters[&id];
        let (spawn, old_home) = (m.spawn, m.home);
        let dir = self.spawns[spawn].dir;
        let home = self.spawn_cell(spawn).unwrap_or(old_home);
        let m = self.monster(id);
        (m.hp, m.home, m.fought) = (m.kind.life, home, None);
        m.duty = guard::Duty::facing(dir);
        m.next_wander = now + WANDER_MS.1 as f64;
        let m = self.monster(id);
        m.foes.clear();
        m.struck.clear();
        self.move_monster(id, home, Gait::Born);
    }

    /// Hunts: goes for the nearest hero it sees, swings when in reach, else steps closer.
    /// False when it has no one to go for and may wander.
    fn think(&mut self, id: u32, now: f64) -> bool {
        let m = &self.monsters[&id];
        let kind = m.kind;
        let (map, cell, home, reach, sight) = (m.map, m.cell, m.home, kind.reach, kind.sight);
        if m.returning {
            if cell == home {
                self.monster(id).returning = false;
                return false;
            }
            // Back among its own, it's home, even should another stand on its very cell.
            if now >= m.next_step && !self.step(id, home, 0, now) && far(cell, home) <= WANDER {
                self.monster(id).returning = false;
                return false;
            }
            return true;
        }
        let keeps = m
            .target
            .is_some_and(|hero| match self.spawns[m.spawn].camp {
                // The camp chose it for all.
                Some(_) => self.players.get(&hero).is_some_and(|p| p.hurtable(now)),
                None => {
                    self.follows(hero, map, (home, LEASH + reach), now)
                        && far(self.players[&hero].cell(), cell) <= KEEP_SIGHT
                }
            });
        if !keeps {
            let (facing, fought) = (m.duty.facing, m.fought);
            let (middle, leash) = match self.camp_of(id) {
                Some(camp) => self.camp_yard(&camp),
                None => (home, LEASH + reach),
            };
            let bent = sense::bent(kind.temper);
            let knows = |q: u32| fought.is_some_and(|(f, until)| f == q && now < until);
            let nearest = self
                .player_blocks
                .near(map, cell, sight + sense::NOISE_CELLS)
                .filter_map(|(id, at)| {
                    let p = &self.players[&id];
                    let distance = far(at, cell);
                    let noisy = p.noisy(now).then_some(bent.noise);
                    // One it fought it looks out for all round.
                    let range = if knows(id) {
                        sight as f32
                    } else {
                        sense::range(sight, facing, cell, at, noisy)
                    };
                    (p.hurtable(now)
                        && (kind.temper != data::Temper::Meek || knows(id))
                        && now >= p.fight.status.invisible_until
                        && distance as f32 <= range
                        && far(at, middle) <= leash)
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
                } else if sense::behind(facing, cell.as_vec2(), at.as_vec2()) {
                    (wait(sense::STARTLE_MS), wait(bent.look_ms))
                } else {
                    (0.0, wait(bent.look_ms))
                };
                let m = self.monster(id);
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
            self.monster(id).target = Some(q);
        }
        let m = self.monsters.get_mut(&id).unwrap();
        m.leaves = m.leaves.max(now + KING_STAYS_MS);
        let hero = m.target.expect("chosen above");
        let p = &self.players[&hero];
        let (at, flying) = (p.cell(), p.fight.status.flying(now));
        let (swings, steps) = (now >= m.next_swing, now >= m.next_step);
        self.marks_hall(id, hero, now);
        if swings && self.marks_blow(id, hero, now) {
            if kind.messenger {
                self.send_one(id, hero, now);
            }
        } else if far(at, cell) <= reach {
            if swings && (!flying || kind.shoots()) && !kind.messenger {
                let m = self.monster(id);
                m.next_swing = now + SWING_MS;
                m.fought = Some((hero, now + sense::FOUGHT_MS));
                if at != cell {
                    m.duty.facing = rules::geo::facing(cell, at);
                }
                self.monster_swings(
                    id,
                    net::Target::Hero(hero),
                    rules::skill::MONSTER_BLOW_MS,
                    now,
                );
            }
        } else if steps {
            self.step(id, at, reach, now);
        }
        true
    }

    /// Steps toward `to`; false when it has nowhere to step.
    fn step(&mut self, id: u32, to: IVec2, reach: i32, now: f64) -> bool {
        let m = &self.monsters[&id];
        let (middle, leash) = match self.camp_of(id) {
            Some(camp) => self.camp_yard(&camp),
            None => (m.home, LEASH),
        };
        let next = if far(m.cell, to) <= reach || far(middle, to) > leash + reach {
            None
        } else {
            // Past its leash it only looks at the cells round it.
            let (around, across) = if far(m.cell, middle) <= leash {
                (middle, leash + 1)
            } else {
                (m.cell, 1)
            };
            let taken = self.taken(m.map, around, across, id);
            self.maps[&m.map]
                .as_ref()
                .and_then(|map| map.monster_step(m.cell, to, reach, (middle, leash), &taken))
        };
        let m = self.monster(id);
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
            .filter(|&(hero, _)| m.shows_to(hero))
            .map(|(hero, _)| &self.players[&hero])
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
        let fits = |cell| m.walkable(cell) && (!free_ground || !self.ground_occupied(map, cell));
        if fits(near) {
            return Some(near);
        }
        for r in 1..=max_r {
            for y in -r..=r {
                let step = if y.abs() == r { 1 } else { 2 * r };
                let mut x = -r;
                while x <= r {
                    let cell = near + IVec2::new(x, y);
                    if fits(cell) {
                        return Some(cell);
                    }
                    x += step;
                }
            }
        }
        None
    }

    fn ground_cell(&mut self, map: MapId, near: IVec2) -> Option<IVec2> {
        self.spiral_walkable(map, near, 4, true)
    }

    fn ground_occupied(&self, map: MapId, cell: IVec2) -> bool {
        self.ground_blocks.near(map, cell, 0).next().is_some()
    }

    /// The cells of `map` within `reach` of `around` that a role stands on with its body:
    /// heroes alive on the ground (not flying, nor a game master at the editor), living
    /// monsters and NPCs; all `but` one.
    fn holders(&self, map: MapId, around: IVec2, reach: i32, but: Option<net::Target>) -> Held {
        self.holders_in(
            map,
            around - IVec2::splat(reach),
            around + IVec2::splat(reach),
            but,
        )
    }

    fn holders_in(&self, map: MapId, min: IVec2, max: IVec2, but: Option<net::Target>) -> Held {
        use net::Target::{Hero, Monster};
        let now = self.now();
        let room = match but {
            Some(Hero(id)) => self.players.get(&id).and_then(Player::room),
            _ => None,
        };
        let mut held = Held::rect(min, max);
        for (id, cell) in self.player_blocks.near_rect(map, min, max) {
            let p = &self.players[&id];
            if but != Some(Hero(id)) && p.room() == room && p.body(now) {
                held.insert(cell);
            }
        }
        for (id, cell) in self.monster_blocks.near_rect(map, min, max) {
            if but != Some(Monster(id)) && self.monsters[&id].hp > 0 {
                held.insert(cell);
            }
        }
        for (_, cell) in self.npc_blocks.near_rect(map, min, max) {
            held.insert(cell);
        }
        held
    }

    /// Whether a single `cell` is held by another role or is a portal door (zero-allocation).
    fn cell_taken(&self, map: MapId, cell: IVec2, me: u32) -> bool {
        let now = self.now();
        self.player_blocks.near(map, cell, 0).any(|(id, _)| {
            let p = &self.players[&id];
            p.room().is_none() && p.body(now)
        }) || self
            .monster_blocks
            .near(map, cell, 0)
            .any(|(id, _)| id != me && self.monsters[&id].hp > 0)
            || self.npc_blocks.near(map, cell, 0).next().is_some()
            || self
                .doors
                .get(&map)
                .is_some_and(|doors| doors.contains(&cell))
    }

    /// What monster `me` keeps off near `around`: the cells others hold, and the map's portals
    /// and where they land, so it never stands in a door or on one who comes through.
    fn taken(&self, map: MapId, around: IVec2, reach: i32, me: u32) -> Held {
        self.taken_in(
            map,
            around - IVec2::splat(reach),
            around + IVec2::splat(reach),
            me,
        )
    }

    fn taken_in(&self, map: MapId, min: IVec2, max: IVec2, me: u32) -> Held {
        let mut taken = self.holders_in(map, min, max, Some(net::Target::Monster(me)));
        for &cell in self.doors.get(&map).into_iter().flatten() {
            taken.insert(cell);
        }
        taken
    }

    fn set_doors(&mut self) {
        self.doors.clear();
        for (&from, exits) in &self.exits {
            for e in exits {
                for (map, cell) in [(from, e.at), (e.to, e.land)] {
                    let doors = self.doors.entry(map).or_default();
                    doors.push(IVec2::from_array(cell));
                }
            }
        }
    }

    /// A walkable cell no role stands on, nearest `near` within `reach`, for hero `hero` to
    /// come into the world on, beside the others on the screen rather than behind them;
    /// `near` itself when there's none.
    fn open_cell(&mut self, hero: u32, map: MapId, near: IVec2, reach: i32) -> IVec2 {
        if self.map(map).is_none() {
            return near;
        }
        let held = self.holders(map, near, reach + 1, Some(net::Target::Hero(hero)));
        let Some(m) = self.maps[&map].as_ref() else {
            return near;
        };
        (-reach..=reach)
            .flat_map(|y| (-reach..=reach).map(move |x| IVec2::new(x, y)))
            .filter(|&d| m.walkable(near + d) && !held.contains(near + d))
            .min_by_key(|&d| (far(d, IVec2::ZERO), (d.x + d.y).abs()))
            .map(|d| near + d)
            .unwrap_or(near)
    }

    fn put_ground(
        &mut self,
        map: MapId,
        cell: IVec2,
        stack: net::Stack,
        owner: Option<String>,
        from: Option<String>,
        now: f64,
    ) {
        let id = self.next_ground;
        self.next_ground += 1;
        let ground = GroundItem {
            from,
            stack,
            map,
            cell,
            expires: now + GROUND_MS,
            owner,
        };
        for (hero, _) in self.player_blocks.near(map, cell, VIEW) {
            let p = self.players.get_mut(&hero).unwrap();
            p.ground.insert(id);
            p.tell(ground.appearance(id));
        }
        self.ground_blocks.insert(id, map, cell);
        self.ground.insert(id, ground);
    }

    fn remove_ground(&mut self, id: u32) {
        let item = self.ground.remove(&id).unwrap();
        self.ground_blocks.remove(id, item.map, item.cell);
        for (hero, _) in self.player_blocks.near(item.map, item.cell, VIEW) {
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
        let near = if far(near, p.cell()) <= 10 {
            near
        } else {
            p.cell()
        };
        // A bound one is gone, or another could pick it up.
        let bound = rules::gear::is_bound(stack);
        let cell = self.ground_cell(map, near).filter(|_| !bound);
        if cell.is_none() && !bound
            || !self.edit_items(id, |hero| {
                hero.bag[slot] = None;
                true
            })
        {
            return;
        }
        if let Some(cell) = cell {
            let from = Some(self.players[&id].hero.name.clone());
            self.put_ground(map, cell, stack, None, from, self.now());
        }
        self.players[&id].tell(Down::Dropped(stack[0]));
    }

    fn pick_up(&mut self, id: u32, ground: u32) {
        let p = &self.players[&id];
        let Some(item) = self.ground.get(&ground) else {
            return;
        };
        let now = self.now();
        if p.dead()
            || p.fight.status.flying(now)
            || item.map != p.hero.map
            || far(item.cell, p.cell()) > 1
            || now >= item.expires
        {
            return;
        }
        if now < item.expires - GROUND_MS + LOOT_OWNER_MS
            && item.owner.as_deref().is_some_and(|owner| {
                owner != p.hero.name && !self.shares_loot(p, owner, item.stack)
            })
        {
            p.refuse("loot_not_yours");
            return;
        }
        let stack = item.stack;
        record::cause("pick_up", item.from.as_deref());
        if is_coins(stack) {
            let Some(silver) = p.hero.silver.checked_add(stack[1]) else {
                p.refuse("silver_full");
                return;
            };
            if !self.edit_items(id, |hero| {
                hero.silver = silver;
                true
            }) {
                return;
            }
            self.remove_ground(ground);
            let found = Line::new("found_silver").with(Arg::Number(stack[1]));
            self.players[&id].tell(Down::Notice(found));
            self.players[&id].tell(Down::PickedUp);
            return;
        }
        let Some(cell) = p.inv().free_spot(stack[0]) else {
            p.bag_full(stack[0]);
            return;
        };
        if !self.edit_items(id, |hero| {
            hero.bag[cell] = Some(stack);
            true
        }) {
            return;
        }
        self.remove_ground(ground);
        self.players[&id].tell(Down::PickedUp);
    }

    fn shares_loot(&self, player: &Player, owner: &str, stack: net::Stack) -> bool {
        let Some(leader) = player.team else {
            return false;
        };
        let owner = self.players.values().find(|p| p.hero.name == owner);
        if owner.is_none_or(|p| p.team != Some(leader)) {
            return false;
        }
        let rules = self.players[&leader].team_rules;
        if is_coins(stack) {
            return rules.silver;
        }
        let items = &data::get().items;
        let (dragon_ball, meteor) = (items["dragon_ball"], items["meteor"]);
        rules.items && stack[0] != dragon_ball && stack[0] != meteor
    }

    /// Pays hero `by` for a blow that took `dealt` life from monster `id`.
    fn pay_blow(&mut self, id: u32, by: u32, dealt: u32) {
        let top = data::get().top_ground();
        let m = self.monster(id);
        if !m.struck.contains(&by) {
            m.struck.push(by);
        }
        let kind = m.kind;
        let level = self.players[&by].hero.level;
        let whole = rules::hunt::exp_for(level, top, kind.level, kind.exp);
        let exp = (whole * f64::from(dealt) / f64::from(kind.life)) as u64;
        if exp > 0 {
            self.earn(by, exp);
        }
    }

    /// Monster `id` fell to `killer`: its soul goes into the jar of each who struck it and of
    /// their teams nearby. What it leaves is for one whose jar took it, by chance; a boss's for
    /// any of them.
    fn reward(&mut self, id: u32, killer: u32, now: f64) {
        let m = &self.monsters[&id];
        let (kind, place) = (m.kind, (m.map, m.cell));
        if kind.boss {
            self.players[&killer]
                .logs(log::info("boss_killed"))
                .with("monster", kind.key.as_str())
                .with("heroes", m.struck.len())
                .send();
        }
        let mut near = self.with_team(killer, place);
        for &hero in &m.struck {
            if self.players.contains_key(&hero) {
                near.extend(self.with_team(hero, place));
            }
        }
        near.sort_unstable();
        near.dedup();
        let mut took = near.clone();
        took.retain(|hero| self.players[hero].hero.jar.wants(kind.level));
        for &hero in &took {
            let p = self.player(hero);
            p.hero.jar.souls += 1;
            p.dirty = true;
            let (level, jar) = (p.hero.level, p.hero.jar);
            let part = rules::hunt::BY_SOULS / f64::from(jar.holds);
            let levels = p.jar_levels() * part;
            if jar.full() {
                p.notice("jar_full");
                self.expected(hero);
            }
            self.earn(hero, rules::hunt::exp_of(level, levels));
            self.tell_jar(hero);
        }
        let all = kind.boss || !took.is_empty();
        let heirs = if took.is_empty() { near } else { took };
        let owner = heirs[self.below(heirs.len() as u32) as usize];
        self.monster_loot(id, owner, all, now);
    }

    /// `hero`, and the living of its team near `cell`.
    fn with_team(&self, hero: u32, (map, cell): (MapId, IVec2)) -> Vec<u32> {
        let team = self.players[&hero].team;
        let mut mates = team.map_or(Vec::new(), |leader| self.team_members(leader));
        mates.retain(|mate| {
            let p = &self.players[mate];
            *mate != hero && p.hero.map == map && far(p.cell(), cell) <= VIEW && !p.dead()
        });
        mates.push(hero);
        mates
    }

    fn tell_jar(&self, id: u32) {
        let p = &self.players[&id];
        p.tell(Down::Jar(
            self.hunts[&p.account].left > 0,
            p.hero.jar,
            p.hero.errand,
        ));
    }

    /// A new day brings another jar.
    fn tick_hunts(&mut self, now: f64) {
        let day = npc::day(now);
        let mut filled = HashSet::new();
        for (&account, pool) in &mut self.hunts {
            if pool.day < day {
                pool.fill(day);
                filled.insert(account);
            }
        }
        for id in self.heroes_where(|p| filled.contains(&p.account)) {
            self.tell_jar(id);
        }
    }

    /// The captain takes back the day's jar, once full, and gives the next day's.
    fn captain(&mut self, id: u32, npc_id: u32, option: u8) {
        let p = &self.players[&id];
        let (level, account, jar) = (p.hero.level, p.account, p.hero.jar);
        if let Some(errand) = rules::errand::at(p.hero.errand) {
            // He has nothing for who is still on the first errands.
            let line = match errand.keeper(p.hero.profession) {
                Some(npc) if npc.key != self.npcs[&npc_id].key => {
                    net::Line::new("errand_other").with(Arg::Npc(npc.key.clone()))
                }
                _ => prey_line("jar_wait", jar.prey),
            };
            return self.npc_says(id, npc_id, npc::told(line));
        }
        if jar.full() {
            let levels = rules::hunt::day_levels(level);
            if let Some(silver) = self.hand_in(id, levels) {
                let done = net::Line::new("jar_done").with(Arg::Number(silver));
                self.npc_says(id, npc_id, npc::told(done));
            }
            return;
        }
        if jar.prey > 0 {
            return self.npc_says(id, npc_id, npc::told(prey_line("jar_wait", jar.prey)));
        }
        if self.hunts[&account].left == 0 {
            return self.npc_says(id, npc_id, npc::told("jar_none"));
        }
        let levels: Vec<u32> = (data::get().hunts().iter()).map(|(_, m)| m.level).collect();
        let prey = rules::hunt::next_prey(&levels, level, npc::day(self.now()));
        if option == 1 {
            self.hunts.get_mut(&account).unwrap().left = 0;
            self.player(id).hero.jar = rules::hunt::Jar::of_day(prey);
            self.save_jar(id);
            // Both at once, or a crash would give the account a second one.
            self.save_all();
            return Self::close_npc(&self.npcs, self.players.get_mut(&id).unwrap());
        }
        let story = npc::DialogBuilder::new().text(prey_line("jar_story", prey));
        let dialog = story.option(1, "jar_yes").close("not_yet").build();
        self.npc_says(id, npc_id, dialog);
    }

    /// Hero `id` gives back its full jar, if it has one, for the rest of the `levels` it is worth
    /// and silver: how much, or none if its purse is full.
    fn hand_in(&mut self, id: u32, levels: f64) -> Option<u32> {
        let p = self.player(id);
        let (level, jar) = (p.hero.level, p.hero.jar);
        let (levels, holds) = match jar.prey {
            0 => (levels, 30),
            _ => (levels * (1.0 - rules::hunt::BY_SOULS), jar.holds),
        };
        let silver = rules::hunt::jar_silver(level, holds);
        let Some(all) = p.hero.silver.checked_add(silver) else {
            p.refuse("silver_full");
            return None;
        };
        let before = p.hero.clone();
        p.hero.silver = all;
        p.hero.jar = Default::default();
        record::cause("jar", None);
        record::changed(p.account, &before, &p.hero);
        self.earn(id, rules::hunt::exp_of(level, levels));
        self.tell_near(id, Down::Rose(id));
        self.save_jar(id);
        Some(silver)
    }

    /// Whether `npc_id` has something to say about the first errands of hero `id`, and says it.
    fn runs_errand(&mut self, id: u32, npc_id: u32, option: u8) -> bool {
        let hero = &self.players[&id].hero;
        let Some(errand) = rules::errand::at(hero.errand) else {
            return false;
        };
        let keeper = errand.keeper(hero.profession);
        if keeper.is_none_or(|k| k.key != self.npcs[&npc_id].key) {
            return false;
        }
        let says = |what: &str| net::Line::new(format!("{}_{what}", errand.key));
        match errand.jar() {
            Some(_) if hero.jar.prey > 0 && !hero.jar.full() => return false,
            Some(jar) if hero.jar.prey == 0 => {
                if option == 1 {
                    self.player(id).hero.jar = jar;
                    self.save_jar(id);
                    Self::close_npc(&self.npcs, self.players.get_mut(&id).unwrap());
                } else {
                    let story = npc::DialogBuilder::new().text(says("story"));
                    let dialog = story.option(1, "jar_yes").close("not_yet").build();
                    self.npc_says(id, npc_id, dialog);
                }
                return true;
            }
            _ => {}
        }
        let next = rules::errand::next(hero.errand);
        if let Some(silver) = self.hand_in(id, errand.levels) {
            self.player(id).hero.errand = next;
            self.save_jar(id);
            let done = says("done").with(Arg::Number(silver));
            self.npc_says(id, npc_id, npc::told(done));
            self.expected(id);
        }
        true
    }

    /// Tells hero `id` who waits for it on its first errands.
    fn expected(&self, id: u32) {
        let p = &self.players[&id];
        let errand = rules::errand::at(p.hero.errand);
        if let Some(npc) = errand.and_then(|e| e.keeper(p.hero.profession)) {
            let line = net::Line::new("errand_waits").with(Arg::Npc(npc.key.clone()));
            p.tell(Down::Notice(line));
        }
    }

    /// Tells and soon saves hero `id`'s jar and errand, and whether its account has the day's.
    fn save_jar(&mut self, id: u32) {
        let p = self.player(id);
        p.dirty = true;
        let account = p.account;
        self.hunted.insert(account);
        for id in self.heroes_where(|p| p.account == account) {
            self.tell_jar(id);
        }
    }

    /// Hero `id` gains `exp`, and rises whole by as many levels as it makes.
    fn earn(&mut self, id: u32, exp: u64) {
        let p = self.player(id);
        let was = p.hero.level;
        p.did.exp += exp;
        p.hero.exp += exp;
        while p.hero.level < rules::hero::MAX_LEVEL
            && p.hero.exp >= rules::hero::level_exp(p.hero.level)
        {
            p.hero.exp -= rules::hero::level_exp(p.hero.level);
            p.hero.level += 1;
        }
        let level = p.hero.level;
        if level == rules::hero::MAX_LEVEL {
            p.hero.exp = 0;
        }
        if level > was {
            p.logs(log::info("level_gained"))
                .with("level", level)
                .send();
            p.refit();
            let max = p.stats();
            if !p.dead() {
                (p.hero.hp, p.hero.mp) = (max.max_hp, max.max_mp);
            }
            self.tell_watchers(id, Down::Leveled { id, level });
            let studied = level.saturating_sub(was.max(net::Subclasses::LEVEL - 1));
            if studied > 0 {
                let points = studied * net::Subclasses::STUDY;
                let p = &self.players[&id];
                let mut subclasses = p.hero.subclasses.clone();
                subclasses.study += u64::from(points);
                let gained = net::Line::new("study_gained").with(Arg::Number(points));
                p.tell(Down::Notice(gained));
                self.set_subclasses(id, subclasses);
            }
        }
        self.send_me(id);
    }

    /// What monster `id` leaves for `owner`: only what a promotion asks for, unless `all`.
    fn monster_loot(&mut self, id: u32, owner: u32, all: bool, now: f64) {
        let m = &self.monsters[&id];
        let (map, cell) = (m.map, m.cell);
        let kind = m.kind;
        let p = &self.players[&owner];
        let owner = Some(p.hero.name.clone());
        let fortune = p.gift(data::Gift::Fortune);
        let fortune = (100 + fortune).max(0) as u32;
        let ranks = &data::get().promotions.ranks;
        let meteor = data::get().items["meteor"];
        for drop in &kind.drops {
            let asked = drop.item != meteor && ranks.iter().any(|r| r.item == Some(drop.item));
            if !all && !asked {
                continue;
            }
            if self.below(drop.denominator.saturating_mul(100))
                < drop.numerator.saturating_mul(fortune)
                && let Some(at) = self.ground_cell(map, cell)
            {
                self.put_ground(map, at, [drop.item, 1, 0], owner.clone(), None, now);
            }
        }
        if !all {
            return;
        }
        if let Some(silver) = self.purse_left(kind).and_then(coins)
            && let Some(at) = self.ground_cell(map, cell)
        {
            self.put_ground(map, at, silver, owner.clone(), None, now);
        }
        for stack in self.gear_left(kind, fortune) {
            if let Some(at) = self.ground_cell(map, cell) {
                self.put_ground(map, at, stack.into(), owner.clone(), None, now);
            }
        }
    }

    fn restore_place(&self, id: u32) {
        let p = &self.players[&id];
        p.put_back();
        self.tell_map(p);
        for &hero in &p.heroes {
            if !self.players[&hero].unseen.contains(&id) {
                p.tell(self.appearance(hero));
            }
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

    /// Tells hero `p` of the map it's on.
    fn tell_map(&self, p: &Player) {
        let map = p.hero.map;
        p.tell(Down::Entered(map));
        p.tell(Down::Portals(self.portals(map)));
        if p.hero.role.commands() {
            p.tell(self.editable(map));
        }
    }

    fn save_items(&mut self, heroes: &[&net::Hero]) -> bool {
        self.save_transfer(heroes, None)
    }

    fn save_transfer(&mut self, heroes: &[&net::Hero], bank: Option<(i64, &net::Bank)>) -> bool {
        match self.db.save_items(heroes, bank) {
            Ok(()) => true,
            Err(e) => {
                let names: Vec<&str> = heroes.iter().map(|hero| hero.name.as_str()).collect();
                log::error("save_failed", format!("{e:#}"))
                    .with("what", "items")
                    .with("heroes", names)
                    .send();
                false
            }
        }
    }

    fn sync_bank(&mut self, id: u32) {
        let owner = &self.players[&id];
        let account = owner.account;
        let bank = owner.hero.bank.clone();
        let heroes = self.heroes_where(|p| p.account == account);
        for &other in &heroes {
            if other != id {
                self.player(other).hero.bank.clone_from(&bank);
            }
        }
        self.tell_heroes(heroes, Down::BankUpdate { by: id, bank });
    }

    fn set_items(&mut self, id: u32, hero: net::Hero) {
        let p = self.player(id);
        record::changed(p.account, &p.hero, &hero);
        (p.hero, p.dirty) = (hero, false);
        p.refit();
        p.inventory();
    }

    // Equal totals sort by exact hero name, including after a restart.
    fn donor_index(&self, hero: &net::Hero) -> usize {
        self.donors.partition_point(|d| {
            d.total > hero.donated || (d.total == hero.donated && d.name < hero.name)
        })
    }

    fn nobility_rank(&self, hero: &net::Hero) -> usize {
        if hero.donated == 0 {
            0
        } else {
            self.donor_index(hero) + 1
        }
    }

    fn send_nobility(&self, p: &Player) {
        p.tell(Down::Nobility {
            rank: self.nobility_rank(&p.hero),
            total: p.hero.donated,
        });
    }

    fn send_donors(&self, id: u32) {
        let p = &self.players[&id];
        self.send_nobility(p);
        let top = self.donors.iter().take(net::TOP_DONORS);
        p.tell(Down::Donors(top.cloned().collect()));
    }

    fn title(&self, hero: &net::Hero) -> u8 {
        net::noble_title(hero.donated, self.nobility_rank(hero))
    }

    /// Another hero than `me` by its name, in any case of letters.
    fn named(&self, name: &str, me: u32) -> Option<u32> {
        let mut heroes = self.players.iter();
        heroes
            .find(|&(&id, p)| id != me && p.hero.name.eq_ignore_ascii_case(name))
            .map(|(&id, _)| id)
    }

    /// The other hero of this name whose player is there.
    fn playing(&self, name: &str, me: u32) -> Option<u32> {
        self.named(name, me).filter(|id| self.players[id].online())
    }

    fn whisper_details(&self, id: u32) -> Down {
        let hero = &self.players[&id].hero;
        Down::WhisperDetails(net::WhisperDetails {
            id,
            name: hero.name.clone(),
            online: true,
            known: true,
            level: hero.level,
            body: hero.body,
            face: hero.face,
            title: self.title(hero),
            role: hero.shown_role(),
        })
    }

    fn offline_whisper_details(&self, name: String) -> net::WhisperDetails {
        match self.db.card(&name) {
            Ok(Some((name, level, body, face))) => net::WhisperDetails {
                name,
                known: true,
                level,
                body,
                face,
                ..Default::default()
            },
            _ => net::WhisperDetails {
                name,
                ..Default::default()
            },
        }
    }

    fn donate(&mut self, id: u32, amount: u32) {
        let p = &self.players[&id];
        if p.dead() {
            return;
        }
        if p.trade.is_some() {
            p.refuse("trade_first");
            return;
        }
        if amount < net::MIN_DONATION {
            p.refuse("donation_min");
            return;
        }
        let title = self.title(&p.hero);
        let previous = (p.hero.donated > 0).then(|| self.donor_index(&p.hero));
        if !self.pay(id, amount, |hero| hero.donated += u64::from(amount)) {
            return;
        }
        let was = previous.unwrap_or(self.donors.len());
        if let Some(i) = previous {
            self.donors.remove(i);
        }
        let hero = &self.players[&id].hero;
        let donor = net::Donor {
            name: hero.name.clone(),
            total: hero.donated,
            woman: Look::is_female(hero.body),
        };
        let place = self.donor_index(hero);
        self.donors.insert(place, donor);
        self.send_donors(id);
        if self.title(&self.players[&id].hero) != title {
            self.tell_title(id);
        }
        // Whoever it passed is a place lower, which costs some their title.
        for i in place + 1..=was.min(net::TOP_DONORS) {
            let d = &self.donors[i];
            if net::noble_title(d.total, i) != net::noble_title(d.total, i + 1)
                && let Some(passed) = self.named(&d.name, id)
            {
                self.send_nobility(&self.players[&passed]);
                self.tell_title(passed);
            }
        }
    }

    fn tell_title(&self, id: u32) {
        let title = self.title(&self.players[&id].hero);
        self.tell_watchers(id, Down::Title(id, title));
    }

    fn team_members(&self, leader: u32) -> Vec<u32> {
        let mut members = self.heroes_where(|p| p.team == Some(leader));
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
                    let here = data::Place {
                        map: p.hero.map,
                        at: p.hero.cell,
                    };
                    // Nobody finds a friend in the tower but by its keeper.
                    let there = Self::left_in_tower(p.hero.map).unwrap_or(here);
                    net::TeamState {
                        id,
                        life: life.min(100) as u8,
                        map: there.map,
                        cell: there.at,
                    }
                })
                .collect();
            if self.players[&leader].team_states == states {
                continue;
            }
            self.tell_heroes(members, Down::TeamStates(states.clone()));
            self.player(leader).team_states = states;
        }
    }

    fn send_team(&mut self, leader: u32) {
        self.player(leader).team_states.clear();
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
        let members_now = Down::TeamRoster {
            members: roster,
            rules,
        };
        self.tell_heroes(members, members_now);
    }

    fn leave_team(&mut self, id: u32, dismiss: bool) {
        self.clear_requests(id, Ask::Team);
        let p = self.player(id);
        let Some(leader) = p.team.take() else { return };
        p.tell(no_team());
        self.arena_team_changed(id);
        let members = self.team_members(leader);
        if dismiss {
            for member in members {
                self.clear_requests(member, Ask::Team);
                let p = self.player(member);
                p.team = None;
                p.tell(no_team());
                p.notice("team_dismissed");
            }
        } else if let Some(&first) = members.first() {
            let next = if id == leader { first } else { leader };
            for member in members {
                self.player(member).team = Some(next);
            }
            let rules = self.players[&leader].team_rules;
            self.player(next).team_rules = rules;
            self.send_team(next);
        }
    }

    /// What hero `id` asked others, or they it, is off.
    fn clear_requests(&mut self, id: u32, ask: Ask) {
        self.clear_matching(id, ask, |_| true);
        for from in self.heroes_where(|p| p.asks(ask, id).is_some()) {
            self.clear_matching(from, ask, |r| r.to == id);
        }
    }

    fn clear_matching(&mut self, from: u32, ask: Ask, matches: impl Fn(&Request) -> bool) {
        let mut requests = std::mem::take(&mut self.player(from).requests[ask as usize]);
        requests.retain(|r| {
            if !matches(r) {
                return true;
            }
            if let Some(p) = self.players.get(&r.to) {
                p.tell(match ask {
                    Ask::Team => Down::TeamRequestGone(from),
                    Ask::Marry => Down::MarryRequestGone(from),
                    Ask::Trade => Down::TradeAskGone(from),
                });
            }
            false
        });
        self.player(from).requests[ask as usize] = requests;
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
            p.refuse("no_team_in_jail");
            return;
        }
        if self.arena_called(id)
            && !matches!(action, TeamAction::Decline(_) | TeamAction::Toggle(_))
        {
            p.refuse("arena_team_stays");
            return;
        }
        match action {
            TeamAction::Create if p.team.is_none() && !p.dead() => {
                self.clear_requests(id, Ask::Team);
                let p = self.player(id);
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
                self.players[&member].notice("team_kicked");
            }
            TeamAction::Toggle(rule) if p.team == Some(id) => {
                let rules = &mut self.player(id).team_rules;
                let enabled = match rule {
                    TeamRule::Recruiting => &mut rules.recruiting,
                    TeamRule::Silver => &mut rules.silver,
                    TeamRule::Items => &mut rules.items,
                };
                *enabled = !*enabled;
                let on = *enabled;
                if matches!(rule, TeamRule::Recruiting) && !on {
                    self.clear_requests(id, Ask::Team);
                }
                self.send_team(id);
                let notice = match (rule, on) {
                    (TeamRule::Silver, true) => Some("team_silver_on"),
                    (TeamRule::Silver, false) => Some("team_silver_off"),
                    (TeamRule::Items, true) => Some("team_items_on"),
                    (TeamRule::Items, false) => Some("team_items_off"),
                    _ => None,
                };
                if let Some(key) = notice {
                    self.tell_heroes(self.team_members(id), Down::Notice(key.into()));
                }
            }
            TeamAction::Decline(from) => {
                if self.players.contains_key(&from) {
                    self.clear_matching(from, Ask::Team, |r| r.to == id);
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
                        if q.asks(Ask::Team, id).is_some_and(|r| self.now() < r.until) =>
                    {
                        match (p.team, q.team) {
                            (Some(leader), None) if leader == id => (id, other),
                            (None, Some(leader)) if leader == other => (other, id),
                            _ => return,
                        }
                    }
                    _ => return,
                };
                if !self.players[&leader].team_rules.recruiting {
                    p.refuse("team_shut");
                    return;
                }
                let size = self.team_members(leader).len();
                if size >= TEAM_SIZE {
                    p.refuse("team_full");
                    return;
                }
                if matches!(action, TeamAction::Accept(_)) {
                    self.agreed(other, Ask::Team, id);
                    self.clear_requests(member, Ask::Team);
                    self.player(member).team = Some(leader);
                    if size + 1 == TEAM_SIZE {
                        self.clear_requests(leader, Ask::Team);
                    }
                    self.arena_team_changed(leader);
                    self.send_team(leader);
                } else {
                    let request = Down::TeamRequest {
                        from: id,
                        name: p.hero.name.clone(),
                        role: p.hero.shown_role(),
                        invite: leader == id,
                    };
                    self.ask(id, other, Ask::Team, None, request);
                }
            }
            _ => {}
        }
    }

    fn next_trade_revision(&mut self) -> u64 {
        self.trade_revision += 1;
        self.trade_revision
    }

    /// Hero `id` changed what it offers: neither agrees any more, and each hears of it, the
    /// one whose offer it is by true.
    fn revise_trade(&mut self, id: u32, change: impl Fn(bool, u64) -> Down) {
        let revision = self.next_trade_revision();
        let with = self.players[&id].trade.as_ref().unwrap().with;
        for (hero, mine) in [(id, true), (with, false)] {
            let p = self.player(hero);
            let trade = p.trade.as_mut().unwrap();
            (trade.agreed, trade.revision) = (false, revision);
            p.tell(change(mine, revision));
        }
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
            q.notice("trade_cancelled");
        }
    }

    /// Both agreed: each gets the other's stacks where they first fit in its bag, if it has
    /// room once its own are gone.
    fn finish_trade(&mut self, a: u32, b: u32) {
        let heroes = match (self.traded(a, b), self.traded(b, a)) {
            (Ok(hero_a), Ok(hero_b)) if self.save_items(&[&hero_a, &hero_b]) => [hero_a, hero_b],
            (Err(Some(full)), _) | (_, Err(Some(full))) => {
                let line = Line::new("trade_full").with(Arg::Name(full));
                for id in [a, b] {
                    self.players[&id].refuse(line.clone());
                }
                let amount = self.players[&a].trade.as_ref().map_or(0, |t| t.silver);
                return self.revise_trade(a, |mine, revision| Down::TradeSilver {
                    mine,
                    amount,
                    revision,
                });
            }
            _ => return self.cancel_trade(a),
        };
        let names = [a, b].map(|id| self.players[&id].hero.name.clone());
        for (i, (id, hero)) in [a, b].into_iter().zip(heroes).enumerate() {
            record::cause("trade", Some(&names[1 - i]));
            self.set_items(id, hero);
            let p = self.player(id);
            p.trade = None;
            p.tell(Down::TradeDone);
        }
        let traded = self.players[&a].logs(log::info("traded"));
        traded.other(&names[1]).send();
    }

    /// Hero `id` as its trade with `with` leaves it; else its name, if it has no room for it.
    fn traded(&self, id: u32, with: u32) -> Result<net::Hero, Option<String>> {
        let (p, q) = (&self.players[&id], &self.players[&with]);
        let (gives, gets) = p.trade.as_ref().zip(q.trade.as_ref()).ok_or(None)?;
        let mut hero = p.hero.clone();
        for &(slot, stack) in &gives.offered {
            if hero.bag.get(slot) != Some(&Some(stack)) {
                return Err(None);
            }
            hero.bag[slot] = None;
        }
        let slots: Vec<usize> = gives.offered.iter().map(|&(slot, _)| slot).collect();
        let stacks: Vec<_> = gets.offered.iter().map(|&(_, s)| s.into()).collect();
        let cells = p.inv().room_for(&slots, &stacks);
        for (cell, &(_, stack)) in cells
            .ok_or_else(|| Some(p.hero.name.clone()))?
            .into_iter()
            .zip(&gets.offered)
        {
            hero.bag[cell] = Some(stack);
        }
        let left = hero.silver.checked_sub(gives.silver).ok_or(None)?;
        hero.silver = left
            .checked_add(gets.silver)
            .ok_or_else(|| Some(p.hero.name.clone()))?;
        Ok(hero)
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
        p.fight.status.protected_until = p.hero.protected_until as f64;
        Self::save_player(&mut self.db, p);
        self.tell_near(id, Down::Revived(id));
        self.refresh_look(id);
        self.send_me(id);
    }

    /// Puts hero `id` in jail, alive.
    fn send_to_jail(&mut self, id: u32, now: f64) {
        self.send_to(id, jail().map, jail().at);
        self.rise(id, now);
        self.players[&id].logs(log::info("jailed")).send();
        self.players[&id].notice("jailed");
    }

    /// Hero `id` is at `cell` of `map` from now on, its client told.
    fn send_to(&mut self, id: u32, map: MapId, cell: net::Cell) {
        self.players[&id].tell(Down::Place {
            map,
            at: IVec2::from_array(cell).as_vec2().to_array(),
            scroll: false,
        });
        self.relocate(id, map, cell);
    }

    fn place_player(&mut self, id: u32, map: MapId, at: Vec2) -> &mut Player {
        let cell = rules::geo::cell(at);
        let p = self.players.get_mut(&id).unwrap();
        if p.hero.map != map {
            p.fight
                .status
                .buffs
                .retain(|b| b.0 != rules::skill::SHADOW_STEP);
        }
        self.player_blocks
            .move_role(id, (p.hero.map, p.cell()), (map, cell));
        (p.hero.map, p.hero.cell, p.at) = (map, cell.to_array(), at);
        (p.gesture, p.dirty) = (0, true);
        p.walk = rules::geo::Walk::default();
        p.jump = None;
        p
    }

    /// Twin City's revive point: where fallback revives land, and scrolls go.
    fn home(&self) -> data::Place {
        MapId::by_key("twin_city")
            .and_then(|tc| self.map_revives.get(&tc).copied().flatten())
            .expect("twin_city keeps a revive point")
    }

    /// Takes hero `id` off where it was and shows it the roles around `cell` of `map`, as if
    /// it had just come in.
    fn relocate(&mut self, id: u32, map: MapId, cell: net::Cell) {
        let p = &self.players[&id];
        let old_map = p.hero.map;
        // Out of its match by a game master's hand.
        if p.room().is_some() && old_map != map && map != arena::map() {
            self.drop_fighter(id);
        }
        self.cancel_trade(id);
        self.close_booth(id);
        self.close_booth_view(id);
        self.clear_requests(id, Ask::Marry);
        self.clear_requests(id, Ask::Team);
        self.clear_requests(id, Ask::Trade);
        self.cancel_pending(id);
        if map == jail().map {
            self.leave_team(id, false);
        }
        self.tell_watchers(id, Down::Gone(id));
        let p = self.place_player(id, map, IVec2::from_array(cell).as_vec2());
        let seen: Vec<u32> = p.heroes.drain().collect();
        p.unseen.clear();
        p.monsters.clear();
        p.npcs.clear();
        p.ground.clear();
        p.displaced_until = 0.0;
        if map.key() != "market" {
            p.hero.market_from = None;
        }
        Self::close_npc(&self.npcs, self.players.get_mut(&id).unwrap());
        self.tell_map(&self.players[&id]);
        for q in seen {
            self.player(q).heroes.remove(&id);
        }
        self.refresh(id);
        self.show_marks(id);
        if old_map != map {
            if old_map.copy_of() == Some(id) {
                self.clear_room(old_map);
            }
            self.enters_cave(id);
        }
    }

    fn add_npc(&mut self, npc: Npc) {
        self.npc_blocks.insert(npc.id, npc.map, npc.cell);
        self.npcs.insert(npc.id, npc);
    }

    fn nearest_walkable(&mut self, map: MapId, at: IVec2) -> Option<IVec2> {
        self.spiral_walkable(map, at, 3, false)
    }

    fn run_npc(&mut self, conn: u32, npc_id: u32, option: u8, input: &str) {
        if option != npc::CLOSE_OPTION && self.runs_errand(conn, npc_id, option) {
            return;
        }
        let p = &self.players[&conn];
        let reply = self.npcs[&npc_id].talk(&p.hero, option, input);
        match reply {
            Reply::Show(dialog) => p.tell(Down::NpcDialog(dialog)),
            Reply::Close => Self::close_npc(&self.npcs, self.players.get_mut(&conn).unwrap()),
            Reply::OpenBank => self.open_bank(conn),
            Reply::OpenFace => p.tell(Down::FaceOpen),
            Reply::OpenBless => p.tell(Down::BlessOpen),
            Reply::OpenBreed { gear } => p.tell(Down::BreedOpen { gear }),
            Reply::OpenBooth => self.open_booth_npc(conn, npc_id),
            Reply::ChangeHair(hair) => self.change_hair(conn, npc_id, hair),
            Reply::Marriage(option) => self.handle_marriage(conn, npc_id, option),
            Reply::OpenShop => {
                let items = self.npcs[&npc_id].goods();
                p.tell(Down::ShopOpen { npc: npc_id, items });
            }
            Reply::Climb => self.climb(conn),
            Reply::Highest => self.show_highest(conn, npc_id),
            Reply::Saddles(option) => self.mount_officer(conn, npc_id, option),
            Reply::Horses(option) => self.horse_trainer(conn, npc_id, option),
            Reply::Jars(option) => self.captain(conn, npc_id, option),
            Reply::Temper(gear) => self.forge(conn, npc_id, gear, false),
            Reply::Raise(gear) => self.forge(conn, npc_id, gear, true),
            Reply::Promote { to, item } => self.promote(conn, npc_id, to, item),
            Reply::Forget { item } => self.relearn(conn, npc_id, item),
            Reply::Join(sub) => self.join_subclass(conn, npc_id, sub),
            Reply::Teleport { map, cell, fare } => {
                if p.dead() || p.hero.silver < fare {
                    return;
                }
                let from = p.hero.map;
                let (map, cell) = if self.npcs[&npc_id].key == "market_controller" {
                    let back = p
                        .hero
                        .market_from
                        .and_then(|city| self.map_revives.get(&city).copied().flatten())
                        .unwrap_or_else(|| self.home());
                    (back.map, back.at)
                } else {
                    (map, cell)
                };
                let Some(to) = self.nearest_walkable(map, IVec2::from_array(cell)) else {
                    self.players[&conn].refuse("no_way_there");
                    return;
                };
                let to = self.open_cell(conn, map, to, ARRIVAL);
                record::cause("fare", None);
                if fare > 0 && !self.pay(conn, fare, |_| {}) {
                    return;
                }
                if map.key() == "market" && from.key() != "market" {
                    self.player(conn).hero.market_from = Some(from);
                }
                self.send_to(conn, map, to.to_array());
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
        self.npc_says(conn, npc_id, npc::joined(sub));
        self.tell_near(conn, Down::Rose(conn));
    }

    fn promote(&mut self, conn: u32, npc_id: u32, to: u8, item: Option<u32>) {
        let Some(rank) = data::get().profession(to) else {
            return;
        };
        if self.players[&conn].trade.is_some() {
            self.npc_says(conn, npc_id, npc::told("trade_first"));
            return;
        }
        record::cause("promotion", None);
        if !self.edit_items(conn, |hero| {
            hero.profession = to;
            item.is_none_or(|item| take_items(&mut hero.bag, item, 1))
        }) {
            return;
        }
        self.players[&conn]
            .logs(log::info("promoted"))
            .with("profession", to)
            .send();
        self.players[&conn].tell(Down::Profession(to));
        let left = self.leave_behind(conn);
        if left > 0 {
            let line = Line::new("promote_left").with(net::Arg::Number(left));
            self.players[&conn].tell(Down::Notice(line));
        }
        self.npc_says(conn, npc_id, npc::promoted(rank));
        self.tell_near(conn, Down::Rose(conn));
        self.send_me(conn);
    }

    /// Puts a Dragon Ball into what the hero wears in `gear`, or raises that by meteors.
    fn forge(&mut self, conn: u32, npc_id: u32, gear: usize, raises: bool) {
        let p = &self.players[&conn];
        if p.trade.is_some() || p.booth.is_some() {
            self.npc_says(conn, npc_id, npc::told("trade_first"));
            return;
        }
        let Some(&gear) = Gear::ALL.get(gear).filter(|_| !p.dead()) else {
            return;
        };
        let from_alt = p.worn().worn_from_alt(gear);
        let Some(piece) = p.worn().wearing(gear) else {
            return;
        };
        let items = &data::get().items;
        let (made, spent) = if raises {
            let meteor = items["meteor"];
            let held = p.inv().count(meteor);
            let made = rules::forge::raise(piece, p.profession(), p.hero.level, held);
            (made, meteor)
        } else {
            let made = rules::forge::temper(piece).map(|made| (made, 1));
            (made, items["dragon_ball"])
        };
        let Some((made, count)) = made else {
            return;
        };
        record::cause("forge", None);
        if !self.edit_items(conn, |hero| {
            let set = if from_alt {
                &mut hero.alt
            } else {
                &mut hero.worn
            };
            set[gear as usize] = Some(made.into());
            take_items(&mut hero.bag, spent, count)
        }) {
            let why = if raises {
                "forge_few_meteors"
            } else {
                "forge_no_ball"
            };
            self.npc_says(conn, npc_id, npc::told(why));
            return;
        }
        let inv = self.players[&conn].inv();
        self.dressed(conn, &inv);
        self.npc_says(conn, npc_id, npc::forged(made, raises));
        if !raises && made.progress == 0 {
            self.tell_near(conn, Down::Rose(conn));
        }
    }

    /// Hero `id` gives back what of its tree its new profession leaves behind: how many points.
    fn leave_behind(&mut self, id: u32) -> u32 {
        let h = &self.players[&id].hero;
        let tree = h.tree.joined(h.profession, h.level);
        let points = h.tree.spent() - tree.spent();
        if points > 0 {
            let mut skills = h.skills.clone();
            skills.retain(|&(kind, _)| tree.keeps(&h.tree, h.profession, kind));
            self.set_tree(id, tree, skills);
        }
        points
    }

    fn change_hair(&mut self, conn: u32, npc_id: u32, hair: u32) {
        let p = &self.players[&conn];
        if p.dead()
            || !self.at_counter(p, |job| matches!(job, Job::Barber))
            || !Look::valid_hair(hair)
        {
            return;
        }
        if Look::resolved_hair(p.hero.hair) == hair {
            p.refuse("hair_same");
            return;
        }
        record::cause("barber", None);
        if !self.pay(conn, Look::HAIR_PRICE, |hero| hero.hair = hair) {
            return;
        }
        self.refresh_look(conn);
        self.players[&conn].tell(Down::HairChanged { id: conn, hair });
        self.npc_says(conn, npc_id, npc::told("barber_done"));
    }

    fn can_marry_pair(&self, a: u32, b: u32, npc_id: u32) -> bool {
        let Some(npc) = self.npcs.get(&npc_id) else {
            return false;
        };
        let (Some(pa), Some(pb)) = (self.players.get(&a), self.players.get(&b)) else {
            return false;
        };
        let free = |p: &Player| {
            !p.dead()
                && p.trade.is_none()
                && npc.in_view(p.hero.map, p.cell())
                && p.hero.level >= MARRY_LEVEL
                && p.hero.spouse.is_none()
        };
        a != b
            && matches!(npc.job, Some(Job::Marriage { .. }))
            && free(pa)
            && free(pb)
            && Look::is_female(pa.hero.body) != Look::is_female(pb.hero.body)
    }

    fn handle_marriage(&mut self, conn: u32, npc_id: u32, option: u8) {
        let npc = &self.npcs[&npc_id];
        let Some(&Job::Marriage { divorce }) = npc.job else {
            return;
        };
        let p = &self.players[&conn];
        if p.dead() || !npc.in_view(p.hero.map, p.cell()) {
            return;
        }
        let spouse = p.hero.spouse.clone().map(Arg::Name);
        let dialog = match (option, spouse) {
            (0, Some(spouse)) => {
                let mut dialog =
                    npc::DialogBuilder::new().text(Line::new("marry_already").with(spouse));
                if divorce {
                    dialog = dialog.option(OPT_DIVORCE_ASK, "divorce_ask");
                }
                dialog.close("marry_leave").build()
            }
            (0, None) => {
                let level = Arg::Number(MARRY_LEVEL);
                npc::DialogBuilder::new()
                    .text(if divorce {
                        let meteors = Arg::Number(DIVORCE_METEORS);
                        Line::new("love_stone_welcome").with(level).with(meteors)
                    } else {
                        Line::new("marry_welcome").with(level)
                    })
                    .option(OPT_MARRY_ASK, "marry_ask")
                    .close("marry_leave")
                    .build()
            }
            (OPT_MARRY_ASK, Some(spouse)) => npc::told(Line::new("marry_already").with(spouse)),
            (OPT_MARRY_ASK, None) if p.hero.level < MARRY_LEVEL => {
                npc::told(Line::new("marry_level").with(Arg::Number(MARRY_LEVEL)))
            }
            (OPT_MARRY_ASK, None) => {
                let mut candidates: Vec<(String, u32)> = self
                    .players
                    .iter()
                    .filter(|&(&other, _)| self.can_marry_pair(conn, other, npc_id))
                    .map(|(&other, q)| (q.hero.name.clone(), other))
                    .collect();
                candidates.sort();
                candidates.truncate(MAX_MARRY_CANDIDATES);
                self.player(conn).marry_candidates = candidates.iter().map(|&(_, id)| id).collect();
                if candidates.is_empty() {
                    npc::told("marry_none_near")
                } else {
                    let mut dialog = npc::DialogBuilder::new().text("marry_pick");
                    for (option, (name, _)) in (OPT_CANDIDATE_BASE..).zip(candidates) {
                        let line = Line::new("marry_candidate").with(Arg::Name(name));
                        dialog = dialog.option(option, line);
                    }
                    dialog.close("marry_leave").build()
                }
            }
            (OPT_CANDIDATE_BASE.., _) => {
                let chosen = usize::from(option - OPT_CANDIDATE_BASE);
                let Some(&target) = p.marry_candidates.get(chosen) else {
                    return;
                };
                self.player(conn).marry_candidates.clear();
                if self.can_marry_pair(conn, target, npc_id) {
                    let hero = &self.players[&conn].hero;
                    let request = Down::MarryRequest {
                        from: conn,
                        name: hero.name.clone(),
                        role: hero.shown_role(),
                    };
                    let name = self.players[&target].hero.name.clone();
                    let key = match self.ask(conn, target, Ask::Marry, Some(npc_id), request) {
                        true => "marry_sent",
                        false => "asked_lately",
                    };
                    npc::told(Line::new(key).with(Arg::Name(name)))
                } else {
                    npc::told("marry_failed")
                }
            }
            (OPT_DIVORCE_ASK, Some(spouse)) if divorce => npc::DialogBuilder::new()
                .text(
                    Line::new("divorce_confirm")
                        .with(spouse)
                        .with(Arg::Number(DIVORCE_METEORS)),
                )
                // No lies where the option before did.
                .close("divorce_no")
                .option(OPT_DIVORCE_YES, "divorce_yes")
                .build(),
            (OPT_DIVORCE_YES, Some(_)) if divorce && p.booth.is_some() => {
                npc::told("divorce_booth")
            }
            (OPT_DIVORCE_YES, Some(_)) if divorce && p.trade.is_none() => {
                let mut hero = p.hero.clone();
                if take_items(&mut hero.bag, METEOR_ID, DIVORCE_METEORS) {
                    if !self.divorce(conn, hero) {
                        return;
                    }
                    npc::told("divorce_done")
                } else {
                    npc::told(Line::new("divorce_meteors").with(Arg::Number(DIVORCE_METEORS)))
                }
            }
            _ => return,
        };
        if option == 0 {
            self.player(conn).marry_candidates.clear();
        }
        self.npc_says(conn, npc_id, dialog);
    }

    /// Hero `id`, who is `hero` once it has paid, leaves its spouse, here or away.
    fn divorce(&mut self, id: u32, mut hero: net::Hero) -> bool {
        let Some(ex_name) = hero.spouse.take() else {
            return false;
        };
        let ex = self.named(&ex_name, id);
        let saved = if let Some(ex) = ex {
            let mut ex_hero = self.players[&ex].hero.clone();
            ex_hero.spouse = None;
            self.save_items(&[&hero, &ex_hero])
        } else {
            let saved = self.db.save_divorce(&hero, &ex_name);
            if let Err(e) = &saved {
                self.players[&id]
                    .logs(log::error("save_failed", format!("{e:#}")))
                    .with("what", "divorce")
                    .send();
            }
            saved.is_ok()
        };
        if !saved {
            return false;
        }
        self.players[&id]
            .logs(log::info("divorced"))
            .other(&ex_name)
            .send();
        record::cause("divorce", Some(&ex_name));
        let line = Line::new("divorce_told").with(Arg::Name(hero.name.clone()));
        self.set_items(id, hero);
        self.wed(id, None);
        if let Some(ex) = ex {
            self.wed(ex, None);
            self.players[&ex].tell(Down::Notice(line));
        }
        true
    }

    /// Hero `id`, already saved so, has this spouse now, or none.
    fn wed(&mut self, id: u32, spouse: Option<String>) {
        let p = self.player(id);
        (p.hero.spouse, p.dirty) = (spouse.clone(), false);
        self.tell_near(id, Down::Spouse { id, spouse });
    }

    /// Hero `from` asks `to` something: `request`, which stands for a while. False if it asked
    /// just that of late.
    fn ask(&mut self, from: u32, to: u32, ask: Ask, npc: Option<u32>, request: Down) -> bool {
        if self.players[&from].asks(ask, to).is_some() {
            return true;
        }
        let now = self.now();
        let names = [from, to].map(|id| self.players[&id].hero.name.clone());
        self.asked.retain(|&(.., again)| now < again);
        if self.asked.iter().any(|(a, n, _)| (a, n) == (&ask, &names)) {
            let [_, name] = names;
            let line = Line::new("asked_lately").with(Arg::Name(name));
            self.players[&from].refuse(line);
            return false;
        }
        if matches!(request, Down::TeamRequest { invite: true, .. }) {
            let leader = &self.players[&from];
            if leader.requests[ask as usize].len() >= TEAM_SIZE - 1 {
                leader.refuse("team_invites_pending");
                return false;
            }
        } else {
            self.clear_matching(from, ask, |_| true);
        }
        self.players[&to].tell(request);
        let until = now + REQUEST_MS;
        self.player(from).requests[ask as usize].push(Request { to, until, npc });
        self.asked.push((ask, names, until));
        true
    }

    /// Hero `to` said yes to `from`, who may ask the same again at once.
    fn agreed(&mut self, from: u32, ask: Ask, to: u32) {
        let names = [from, to].map(|id| self.players[&id].hero.name.clone());
        self.asked.retain(|(a, n, _)| (a, n) != (&ask, &names));
    }

    fn handle_marry_reply(&mut self, conn: u32, from: u32, accept: bool) {
        let asked = self
            .players
            .get(&from)
            .and_then(|p| p.asks(Ask::Marry, conn));
        let Some(&Request { until, npc, .. }) = asked else {
            return;
        };
        self.clear_matching(from, Ask::Marry, |_| true);
        let now = self.now();
        if !accept {
            if now < until {
                let name = Arg::Name(self.players[&conn].hero.name.clone());
                self.players[&from].tell(Down::Notice(Line::new("marry_declined").with(name)));
            }
            return;
        }
        if now >= until || !npc.is_some_and(|npc| self.can_marry_pair(from, conn, npc)) {
            self.players[&from].refuse("marry_failed");
            self.players[&conn].refuse("marry_failed");
            return;
        }
        let [mut a, mut b] = [from, conn].map(|id| self.players[&id].hero.clone());
        (a.spouse, b.spouse) = (Some(b.name.clone()), Some(a.name.clone()));
        if !self.save_items(&[&a, &b]) {
            return;
        }
        for (id, spouse) in [(from, a.spouse), (conn, b.spouse)] {
            Self::close_npc(&self.npcs, self.players.get_mut(&id).unwrap());
            self.clear_requests(id, Ask::Marry);
            self.wed(id, spouse);
        }
        let married = self.players[&from].logs(log::info("married"));
        married.other(&b.name).send();
        let line = Line::new("marry_done").with(Arg::Name(a.name));
        self.tell_everyone(Down::Notice(line.with(Arg::Name(b.name))));
    }

    fn shop_buy(&mut self, conn: u32, npc_id: u32, type_id: u32) {
        let Some(npc) = self.npcs.get(&npc_id) else {
            return;
        };
        let p = &self.players[&conn];
        if p.dead() || !npc.in_view(p.hero.map, p.cell()) {
            return;
        }
        let items = npc.goods();
        if !items.contains(&type_id) {
            return;
        }
        let Some(item) = data::get().item(type_id) else {
            return;
        };
        if matches!(npc.job, Some(Job::Looks(_))) {
            return;
        }
        let honor = item.honor;
        let price = if honor > 0 { 0 } else { item.price };
        if honor > self.honor(p) {
            p.refuse("no_honor");
            return;
        }
        if price == 0 && honor == 0 {
            return;
        }
        if p.purse() < price {
            p.refuse(NO_SILVER);
            return;
        }
        let Some(slot) = p.inv().free_spot(type_id) else {
            p.bag_full(type_id);
            return;
        };
        let bound = if honor > 0 { rules::gear::BOUND } else { 0 };
        let stack = [type_id, rules::gear::bundle(type_id), bound];
        let paid = self.pay(conn, price, |hero| {
            hero.honor_spent += honor;
            hero.bag[slot] = Some(stack);
        });
        if paid && honor > 0 {
            self.send_honor(conn);
        }
    }

    /// A look for good, or `lent` for `looks::DAYS`.
    fn look_buy(&mut self, conn: u32, id: u32, lent: bool) {
        use rules::looks::{self, Lease};
        let p = &self.players[&conn];
        let mut inv = p.inv();
        let item = data::get().item(id).filter(|_| !p.dead());
        let price = item.and_then(|item| looks::cost(item, lent));
        let Some(price) = price.map(looks::Price::silver) else {
            return;
        };
        if p.purse() < price {
            p.refuse(NO_SILVER);
            return;
        }
        let Some(slot) = inv.free_spot(id) else {
            p.bag_full(id);
            return;
        };
        inv.bag[slot] = Some(rules::gear::Stack {
            lease: lent.then_some(Lease::Days(looks::DAYS)),
            ..rules::gear::Stack::new(id, 1)
        });
        self.pay(conn, price, |hero| {
            hero.bag = inv.stacks().0;
        });
    }

    /// Look `stack` goes into the wardrobe of hero `id`'s account, which leaves `inv`, and the
    /// hero wears it if it is cut for it.
    fn keep_look(&mut self, id: u32, stack: rules::gear::Stack, inv: &rules::gear::Inventory) {
        let (p, now) = (&self.players[&id], self.now());
        let Some(part) = net::Part::of(stack.id) else {
            return;
        };
        let mut hero = p.hero.clone();
        if !hero.wardrobe.add(stack.id, stack.lease, now) {
            p.inventory();
            p.refuse("look_owned");
            return;
        }
        hero.bag = inv.stacks().0;
        if rules::gear::cut_for(stack.id, hero.body) {
            hero.outfit[part as usize] = Some(stack.id);
        }
        if !self.save_wardrobe(id, &hero) {
            self.players[&id].inventory();
            return;
        }
        self.players[&id]
            .logs(log::info("look_kept"))
            .with("item", stack.id)
            .with("lent", stack.lease.is_some())
            .send();
        self.set_items(id, hero);
        self.sync_wardrobe(id);
    }

    fn save_wardrobe(&mut self, id: u32, hero: &net::Hero) -> bool {
        let account = self.players[&id].account;
        let Err(e) = self.db.save_wardrobe(account, hero) else {
            return true;
        };
        self.players[&id]
            .logs(log::error("save_failed", format!("{e:#}")))
            .with("what", "wardrobe")
            .send();
        false
    }

    /// The other heroes of `id`'s account have its wardrobe, and all wear only what is there.
    fn sync_wardrobe(&mut self, id: u32) {
        let owner = &self.players[&id];
        let (account, wardrobe) = (owner.account, owner.hero.wardrobe.clone());
        for hero in self.heroes_where(|p| p.account == account) {
            let outfit = wardrobe.allows(self.players[&hero].hero.outfit);
            self.player(hero).hero.wardrobe.clone_from(&wardrobe);
            self.wear(hero, outfit);
        }
    }

    fn wear(&mut self, id: u32, outfit: net::Outfit) {
        let p = self.player(id);
        (p.hero.outfit, p.dirty) = (outfit, true);
        p.refit();
        p.tell(Down::Wardrobe(p.hero.wardrobe.clone(), outfit));
        self.refresh_look(id);
    }

    /// Lent looks leave the wardrobe when their time is over.
    fn tick_leases(&mut self) {
        let now = self.now();
        for id in self.heroes_where(|_| true) {
            let p = &self.players[&id];
            let mut wardrobe = p.hero.wardrobe.clone();
            let over = wardrobe.expire(now);
            if over.is_empty() {
                continue;
            }
            let outfit = wardrobe.allows(p.hero.outfit);
            let hero = net::Hero {
                wardrobe,
                outfit,
                ..p.hero.clone()
            };
            if !self.save_wardrobe(id, &hero) {
                continue;
            }
            self.player(id).hero = hero;
            self.sync_wardrobe(id);
            for item in over {
                let p = &self.players[&id];
                p.logs(log::info("look_over")).with("item", item).send();
                let line = Line::new("look_over").with(Arg::Item(item));
                p.tell(Down::Notice(line));
            }
        }
    }

    fn shop_sell(&mut self, conn: u32, npc_id: u32, slot: usize) {
        let Some(npc) = self.npcs.get(&npc_id) else {
            return;
        };
        let p = &self.players[&conn];
        let sells = !npc.goods().is_empty();
        if p.dead() || !sells || !npc.in_view(p.hero.map, p.cell()) {
            return;
        }
        if p.trade.is_some() {
            p.refuse("trade_first");
            return;
        }
        let Some(stack) = p.hero.bag.get(slot).and_then(|s| *s) else {
            return;
        };
        if rules::gear::is_bound(stack) || p.is_offered(slot) {
            return;
        }
        let price = rules::gear::sale(stack.into());
        if price == 0 {
            p.refuse("no_sale");
            return;
        }
        let Some(silver) = p.hero.silver.checked_add(price) else {
            p.refuse("silver_full");
            return;
        };
        self.edit_items(conn, |hero| {
            hero.bag[slot] = None;
            hero.silver = silver;
            true
        });
    }

    fn handle(&mut self, conn: u32, msg: Up) {
        if !self.players.get(&conn).is_some_and(Player::online) {
            return;
        }
        let (order, now) = (record::order(&msg), self.now());
        record::cause(order, None);
        if !matches!(msg, Up::Ping) {
            let p = self.player(conn);
            p.did.count(order);
            p.acts(now);
        }
        if matches!(msg, Up::Cast { .. }) {
            self.player(conn).did.casts(now);
        }
        match msg {
            Up::Login { .. }
            | Up::Enter { .. }
            | Up::Create { .. }
            | Up::SwapPlatforms(..)
            | Up::Leave { .. } => {}
            Up::Ping => self.players[&conn].tell(Down::Pong),
            Up::Move { at, step } => {
                let now = self.now();
                let p = &self.players[&conn];
                if now < p.displaced_until || p.flashes > 0 {
                    return;
                }
                let to = Vec2::from_array(at);
                if !to.is_finite() {
                    return;
                }
                let (map, from) = (p.hero.map, p.at);
                let (left, cell) = (p.cell(), rules::geo::cell(to));
                let d = far(left, cell);
                let st = &p.fight.status;
                let haste = if st.hasted(now) {
                    f64::from(st.haste_scale.max(1.0))
                } else {
                    1.0
                };
                let mount_speed = if st.mounted {
                    f64::from(p.worn().mount_speed(&p.hero.subclasses))
                } else {
                    1.0
                };
                // A steed jumps no faster than its rider.
                // The tree's pace, a slow and a skill's are to steps, not jumps.
                let pace = p.gifts().pace() * st.pace(now);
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
                let air = guard::leap_ms(from, to) / haste;
                let (cost, walk) = match step {
                    _ if p.speed_preview && !p.dead() => (0.0, rules::geo::Walk::default()),
                    net::Step::Jump if !p.dead() => (air, rules::geo::Walk::default()),
                    // It stopped on the cell it is on.
                    _ if d == 0 => (0.0, p.walk),
                    _ => p.walk.step(left, cell, cell_ms),
                };
                let (stunned, fly) = (st.stunned(now), st.flying(now));
                // The client learns its steed is winded a round trip late: charge on for a second.
                let balked = match step {
                    _ if p.dead() => {
                        step != net::Step::Walk
                            || now < p.hero.died_at as f64 + GHOST_MS
                            || st.shackled(now)
                    }
                    net::Step::Charge => {
                        !st.mounted || st.winded && now - p.fight.winded_at >= 1000.0
                    }
                    net::Step::Jump => fly || self.no_jump.contains(&map),
                    _ => false,
                };
                let refused = if savings < cost {
                    Some("refused_too_fast")
                } else if stunned {
                    Some("refused_stunned")
                } else if balked {
                    Some("refused_step")
                } else if !self.can_move(map, fly, from, to, step) {
                    Some("refused_way")
                } else {
                    None
                };
                if let Some(refused) = refused {
                    let p = self.player(conn);
                    p.did.count(refused);
                    (p.moved_at, p.move_savings) = (now, savings);
                    p.put_back();
                    return;
                }
                let p = self.place_player(conn, map, to);
                p.walk = walk;
                p.fight.front = rules::geo::heading(to - from);
                p.jump = (step == net::Step::Jump).then(|| {
                    p.fight.jumped_at = now + air;
                    p.fight.status.cylinder.pause(now, now + air);
                    (from, to, air, now + air + AIR_SLACK_MS)
                });
                // A step back is given back, but never past what may be saved.
                (p.moved_at, p.move_savings) = (now, (savings - cost).min(limit));
                if step == net::Step::Charge {
                    p.fight
                        .spend_vigor(d as u32 * rules::gear::CHARGE_VIGOR, now);
                }
                self.cancel_trade_if_far(conn, cell);
                self.close_booth(conn);
                if let Some(owner) = self.players[&conn].viewing_booth {
                    let too_far = self
                        .players
                        .get(&owner)
                        .and_then(|o| o.booth.as_ref())
                        .and_then(|b| self.npcs.get(&b.npc))
                        .is_none_or(|n| far(cell, n.cell) > VIEW);
                    if too_far {
                        self.close_booth_view(conn);
                    }
                }
                self.tell_watchers(conn, Down::Moved { id: conn, at, step });
                self.refresh(conn);
                if step == net::Step::Jump {
                    self.jump_to_daggers(conn);
                }
                self.take_up(now);
            }
            Up::CutJump(at) => {
                let now = self.now();
                let p = &self.players[&conn];
                let (map, at) = (p.hero.map, Vec2::from_array(at));
                // The rest of its time in the air is given back.
                let rest = p.jump.and_then(|(from, to, air, lands)| {
                    let (way, off) = (to - from, at - from);
                    let along = (off.dot(way) / way.length_squared()).clamp(0.0, 1.0);
                    let over = p.at == to && now < lands && off.distance(way * along) <= 1.5;
                    let flown = rules::geo::pixels(from, at) / rules::geo::pixels(from, to);
                    over.then_some(air * f64::from((1.0 - flown).max(0.0)))
                });
                let Some(rest) = rest else { return };
                if p.dead()
                    || now < p.displaced_until
                    || p.fight.status.stunned(now)
                    || !self.walkable(map, rules::geo::cell(at))
                {
                    return;
                }
                self.place_player(conn, map, at).move_savings += rest;
                self.leave_daggers(conn);
                self.tell_watchers(
                    conn,
                    Down::JumpCut {
                        id: conn,
                        at: at.to_array(),
                    },
                );
                self.refresh(conn);
            }
            Up::Flashed => {
                let p = self.player(conn);
                p.flashes = p.flashes.saturating_sub(1);
            }
            Up::Portal { map, cell } => {
                // The client goes through within a cell of a portal, before telling of its
                // last step, and lands on the nearest walkable cell to where it leads.
                let (from, at) = (self.players[&conn].hero.map, self.players[&conn].cell());
                let to = IVec2::from_array(cell);
                let through = self.exits.get(&from).is_some_and(|exits| {
                    exits.iter().any(|e| {
                        e.to.original() == map
                            && far(at, IVec2::from_array(e.at)) <= LANDING
                            && far(to, IVec2::from_array(e.land)) <= LANDING
                    })
                });
                let stunned = self.players[&conn].fight.status.stunned(self.now());
                let flashed = self.players[&conn].flashes > 0;
                if !through || stunned || flashed || !self.walkable(map, to) {
                    self.player(conn).did.count("refused_portal");
                    self.restore_place(conn);
                    return;
                }
                if from.original() == map {
                    return self.gate_up(conn);
                }
                let st = &self.players[&conn].fight.status;
                let shadow = (st.buffs.iter().copied())
                    .find(|b| b.0 == rules::skill::SHADOW_STEP && from.copy_of().is_none());
                self.relocate(conn, map, cell);
                // A ninja can step back through the portal.
                self.player(conn).fight.status.buffs.extend(shadow);
            }
            Up::Swing {
                target,
                action,
                from,
                guards,
            } => {
                self.close_booth(conn);
                let f = &mut self.player(conn).fight;
                f.guards = guards;
                self.swing(conn, target, action, from, None);
            }
            Up::Rope(at) => {
                self.close_booth(conn);
                self.throw_rope(conn, at.into());
            }
            Up::HitKeg { id, action, from } => {
                self.close_booth(conn);
                self.attack_keg(conn, id, action, from);
            }
            Up::Cast {
                skill,
                aim,
                from,
                guards,
            } => {
                self.close_booth(conn);
                let f = &mut self.player(conn).fight;
                f.guards = guards;
                self.cast(conn, skill, aim, from);
            }
            Up::Dismount => self.get_off(conn),
            Up::Command(command) => self.command(conn, command),
            Up::Moderate(act) => self.moderate(conn, act),
            Up::Swap { from, to } => self.swap(conn, from, to),
            Up::PlaceGear { spot, pos } => self.place_gear(conn, spot, pos),
            Up::Use(spot) => self.use_item(conn, spot),
            Up::WearAlt(on) => self.wear_alt(conn, on),
            Up::Tidy => self.tidy(conn),
            Up::PkMode(mode) => {
                let p = self.player(conn);
                p.hero.pk_mode = mode;
                p.dirty = true;
            }
            Up::Subclass(act) => self.subclass(conn, act),
            Up::Tree(to) => self.grow_tree(conn, to),
            Up::Gesture(action) => {
                let now = self.now();
                let p = self.player(conn);
                // A subclass's dance is its own while it may do it.
                let dance = data::get()
                    .subclasses
                    .iter()
                    .flat_map(|s| &s.dances)
                    .any(|d| d.action == action);
                if (p.fight.status.mounted && action != 0 && action != rules::hero::SIT)
                    || ((p.fight.status.vortex(now) || p.fight.status.flying(now)) && action != 0)
                    || (dance && !p.hero.subclasses.dances().any(|d| d.action == action))
                {
                    return;
                }
                p.gesture = action;
                self.tell_watchers(conn, Down::Gestured { id: conn, action });
            }
            Up::Say {
                channel,
                to,
                body,
                seq,
            } => {
                let body = typed(&body, net::SAY_LIMIT);
                if body.trim().is_empty() {
                    return;
                }
                let to = typed(&to, 32);
                if channel == net::WHISPER_CHAT
                    && to.eq_ignore_ascii_case(&self.players[&conn].hero.name)
                {
                    self.players[&conn].refuse("whisper_self");
                    return;
                }
                let now = self.now();
                if self.players[&conn].refuse_muted(now) {
                    if channel == net::WHISPER_CHAT && !to.is_empty() {
                        self.players[&conn].tell(Down::WhisperFailed { to, seq });
                    }
                    return;
                }
                let p = self.player(conn);
                let until = p.said_until.max(now) + SAY_MS;
                if until > now + SAY_DEBT_MS {
                    p.did.count("refused_chat");
                    p.refuse("chat_too_fast");
                    if channel == net::WHISPER_CHAT && !to.is_empty() {
                        p.tell(Down::WhisperFailed { to, seq });
                    }
                    return;
                }
                p.said_until = until;
                let p = &self.players[&conn];
                let channel = match channel {
                    net::TALK_CHAT | net::GHOST_CHAT if p.dead() && to.is_empty() => {
                        net::GHOST_CHAT
                    }
                    _ if p.dead() => return,
                    net::GHOST_CHAT if !p.dead() => return,
                    _ => channel,
                };
                let chat = p.logs(log::info("chat"));
                let chat = match channel {
                    net::WHISPER_CHAT => (self.playing(&to, conn))
                        .map(|other| chat.other(&self.players[&other].hero.name)),
                    net::TEAM_CHAT => p.team.map(|_| chat),
                    net::TALK_CHAT | net::GHOST_CHAT | net::WORLD_CHAT => Some(chat),
                    _ => None,
                };
                // What nobody can hear isn't kept.
                if let Some(chat) = chat {
                    chat.with("channel", record::channel(channel))
                        .with("text", body.as_str())
                        .send();
                }
                let said = Down::Said {
                    channel,
                    from: p.hero.name.clone(),
                    role: p.hero.shown_role(),
                    to: to.clone(),
                    body,
                };
                match channel {
                    net::TALK_CHAT => self.tell_heroes(p.heroes.iter().copied(), said),
                    net::GHOST_CHAT => {
                        let hears = |id: &u32| {
                            let q = &self.players[id];
                            let class = data::get().class(q.hero.profession).key.as_str();
                            q.dead() || matches!(class, "taoist" | "monk")
                        };
                        self.tell_heroes(p.heroes.iter().copied().filter(hears), said);
                    }
                    net::WHISPER_CHAT => {
                        if let Some(other) = self.playing(&to, conn) {
                            let q = &self.players[&other];
                            let mut said = said;
                            if let Down::Said { to, .. } = &mut said {
                                to.clone_from(&q.hero.name);
                            }
                            q.tell(said);
                            q.tell(self.whisper_details(conn));
                            p.tell(self.whisper_details(other));
                        } else {
                            let details = self.offline_whisper_details(to.clone());
                            let known = details.known;
                            let key = match known {
                                true => "whisper_offline",
                                false => "whisper_unknown",
                            };
                            p.tell(Down::WhisperDetails(details));
                            if known {
                                p.tell(Down::WhisperFailed {
                                    to: to.clone(),
                                    seq,
                                });
                            }
                            p.refuse(Line::new(key).with(Arg::Name(to)));
                        }
                    }
                    net::WORLD_CHAT => {
                        let others = self.players.keys().copied().filter(|&q| q != conn);
                        self.tell_heroes(others, said);
                    }
                    net::TEAM_CHAT => {
                        if let Some(leader) = p.team {
                            let members = self.team_members(leader).into_iter();
                            self.tell_heroes(members.filter(|&id| id != conn), said);
                        }
                    }
                    _ => {}
                }
            }
            Up::WhisperDetails { name } => {
                self.players[&conn].tell(match self.playing(&name, conn) {
                    Some(id) => self.whisper_details(id),
                    None => Down::WhisperDetails(self.offline_whisper_details(name)),
                });
            }
            Up::Broadcast(act) => self.handle_broadcast(conn, act),
            Up::NpcTalk(npc_id) => {
                let Some(npc) = self.npcs.get(&npc_id) else {
                    return;
                };
                let p = &self.players[&conn];
                if p.dead() {
                    return;
                }
                if !npc.in_view(p.hero.map, p.cell()) {
                    p.refuse("need_nearer");
                    return;
                }
                if p.bout.is_some() {
                    p.refuse("arena_in_match");
                    return;
                }
                if let Some(Job::Booth(_)) = npc.job {
                    self.open_booth_npc(conn, npc_id);
                    return;
                }
                if p.talking_npc != Some(npc_id)
                    && p.talking_npc
                        .and_then(|id| self.npcs.get(&id))
                        .is_some_and(|n| matches!(n.job, Some(Job::Bank)))
                {
                    p.tell(Down::ShopClose);
                }
                let toward = p.hero.cell;
                self.tell_npc_watchers(npc_id, Down::NpcGreet { id: npc_id, toward });
                self.player(conn).talking_npc = Some(npc_id);
                self.run_npc(conn, npc_id, 0, "");
            }
            Up::NpcReply { option, input } => {
                let p = &self.players[&conn];
                let Some(npc_id) = p.talking_npc else { return };
                let Some(npc) = self.npcs.get(&npc_id) else {
                    self.player(conn).talking_npc = None;
                    return;
                };
                if p.dead() || !npc.in_view(p.hero.map, p.cell()) {
                    let p = self.players.get_mut(&conn).unwrap();
                    Self::close_npc(&self.npcs, p);
                    return;
                }
                self.run_npc(conn, npc_id, option, &typed(&input, 256));
            }
            Up::Donate(amount) => self.donate(conn, amount),
            Up::Donors => self.send_donors(conn),
            Up::Gift { to, slot } => self.give(conn, to, slot),
            Up::GiftRanks(present) => self.players[&conn].tell(Down::GiftRanks {
                present,
                top: self.gifts.top(present),
            }),
            Up::FlowerSuit(suit) => self.set_flower_suit(conn, suit),
            Up::Bank(action) => {
                let p = &self.players[&conn];
                let at_bank = self.at_counter(p, |job| matches!(job, Job::Bank));
                // The client has shown it done.
                let undo = |p: &Player| {
                    p.inventory();
                    p.tell(Down::BankUpdate {
                        by: conn,
                        bank: p.hero.bank.clone(),
                    });
                };
                if p.dead() || p.trade.is_some() || (!at_bank && p.booth.is_none()) {
                    return undo(p);
                }
                if self.bank_action_locked(conn, &action) {
                    p.refuse("booth_locked");
                    return undo(p);
                }
                if matches!(action, net::BankAction::Buy { .. })
                    && p.hero.silver < net::TAB_PRICE
                    && p.hero.bank.silver < u64::from(net::TAB_PRICE)
                {
                    p.refuse(NO_SILVER);
                    return;
                }
                if let net::BankAction::Withdraw(amount) = action
                    && p.hero.silver.checked_add(amount).is_none()
                {
                    p.refuse("silver_full");
                    return;
                }
                let mut hero = p.hero.clone();
                let account = p.account;
                if bank_action(&mut hero, action)
                    && self.save_transfer(&[&hero], Some((account, &hero.bank)))
                {
                    self.set_items(conn, hero);
                    self.sync_bank(conn);
                } else {
                    undo(&self.players[&conn]);
                }
            }
            Up::Booth(action) => self.booth_action(conn, action),
            Up::MarryReply { from, accept } => self.handle_marry_reply(conn, from, accept),
            Up::SetFace(face) => {
                let p = &self.players[&conn];
                if p.dead()
                    || !self.at_counter(p, |job| matches!(job, Job::Beautician))
                    || !Look::faces(p.hero.body, p.hero.profession).any(|f| f == face)
                    || Look::resolved_face(p.hero.body, p.hero.face) == face
                    || !self.pay(conn, Look::FACE_PRICE, |hero| hero.face = face)
                {
                    return;
                }
                let team = self.players[&conn].team;
                self.tell_near(conn, Down::FaceChanged { id: conn, face });
                if let Some(leader) = team {
                    self.send_team(leader);
                }
            }
            Up::SetFlag(flag) => {
                let known = |f: &String| rules::hero::COUNTRIES.contains(&f.as_str());
                let p = self.players.get_mut(&conn).unwrap();
                if p.hero.flag == flag || !flag.as_ref().is_none_or(known) {
                    return;
                }
                (p.hero.flag, p.dirty) = (flag.clone(), true);
                self.tell_near(conn, Down::FlagChanged { id: conn, flag });
            }
            Up::Bless { slot, stack } => {
                let p = &self.players[&conn];
                if p.dead()
                    || p.trade.is_some()
                    || p.booth.is_some()
                    || !self.at_counter(p, |job| matches!(job, Job::Blesses))
                {
                    return;
                }
                let gem = data::get().items["super_tortoise_gem"];
                if self.edit_items(conn, |hero| bless(hero, slot, stack, gem)) {
                    self.players[&conn].tell(Down::Blessed);
                }
            }
            Up::Breed { major, minor, new } => {
                let p = &self.players[&conn];
                let steeds = rules::gear::is_steed(major.1[0]);
                if p.dead()
                    || p.trade.is_some()
                    || p.booth.is_some()
                    || !self.at_counter(p, |job| match job {
                        Job::Breeds => steeds,
                        Job::Forges => !steeds,
                        _ => false,
                    })
                {
                    return;
                }
                if self.edit_items(conn, |hero| breed(hero, major, minor, new)) {
                    self.players[&conn].tell(Down::Bred);
                }
            }
            Up::ShopBuy {
                npc: npc_id,
                item: type_id,
            } => self.shop_buy(conn, npc_id, type_id),
            Up::LookBuy { item, lent } => self.look_buy(conn, item, lent),
            Up::Wear(part, look) => {
                let hero = &self.players[&conn].hero;
                let fits = |id| hero.wardrobe.has(id) && rules::gear::cut_for(id, hero.body);
                let goes = |id| net::Part::of(id) == Some(part) && fits(id);
                if look.is_none_or(goes) {
                    let mut outfit = hero.outfit;
                    outfit[part as usize] = look;
                    self.wear(conn, outfit);
                }
            }
            Up::ShopSell { npc: npc_id, slot } => self.shop_sell(conn, npc_id, slot),
            Up::Revive => {
                let now = self.now();
                let p = &self.players[&conn];
                if p.fight.status.shackled(now) {
                    p.refuse("cant_revive");
                    return;
                }
                if !p.dead()
                    || p.bout.is_some()
                    || now < (p.hero.died_at + u64::from(net::revive_ms(p.hero.map))) as f64
                {
                    return;
                }
                if p.hero.map.copy_of() == Some(conn) {
                    self.climb(conn);
                    self.rise(conn, now);
                    return;
                }
                let fallback = self.home();
                let there = data::Place {
                    map: p.hero.map,
                    at: p.hero.cell,
                };
                // In the arena, where it fell.
                let rise = Some(there)
                    .filter(|there| there.map == arena::map())
                    .or_else(|| self.map_revives.get(&p.hero.map).copied().flatten())
                    .unwrap_or(fallback);
                let rise = if self.walkable(rise.map, IVec2::from_array(rise.at)) {
                    rise
                } else {
                    fallback
                };
                let at = IVec2::from_array(rise.at);
                let to = self.open_cell(conn, rise.map, at, ARRIVAL);
                self.send_to(conn, rise.map, to.to_array());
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
                    p.refuse("cannot_view_equip");
                    return;
                }
                let inv = rules::gear::Inventory::from_stacks(
                    &[],
                    &q.hero.worn,
                    &q.hero.alt,
                    q.hero.alt_on,
                );
                let worn = inv.outfit().map(|s| s.map(Into::into)).to_vec();
                let place = |g: Gear| {
                    let places = if inv.worn_from_alt(g) {
                        &q.hero.alt_pos
                    } else {
                        &q.hero.worn_pos
                    };
                    places.get(g as usize).copied().unwrap_or([0, 0])
                };
                let worn_pos = Gear::ALL.map(place).to_vec();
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
                    floor: q.hero.tower.won,
                    worn,
                    worn_pos,
                    outfit: q.hero.outfit,
                }));
            }
            Up::TradeAsk { hero } | Up::TradeReply { from: hero, .. } => {
                let p = &self.players[&conn];
                let other = self.players.get(&hero);
                let pending = other
                    .and_then(|q| q.asks(Ask::Trade, conn))
                    .is_some_and(|r| self.now() < r.until);
                if let Up::TradeReply { accept, .. } = msg {
                    if !pending {
                        if accept {
                            p.refuse("trade_gone");
                        }
                        return;
                    }
                    if !accept {
                        let line = Line::new("trade_declined").with(Arg::Name(p.hero.name.clone()));
                        self.players[&hero].tell(Down::Notice(line));
                        self.clear_matching(hero, Ask::Trade, |_| true);
                        return;
                    }
                }
                let Some(q) = other else { return };
                if p.trade.is_some() || p.booth.is_some() || p.bout.is_some() {
                    p.refuse("trade_busy");
                    return;
                }
                if hero == conn || p.dead() || q.dead() || q.hero.map != p.hero.map {
                    return;
                }
                if q.trade.is_some() || q.booth.is_some() {
                    p.refuse("trade_other_busy");
                    return;
                }
                if far(q.cell(), p.cell()) > VIEW {
                    p.refuse("trade_far");
                    return;
                }
                if !pending {
                    if self.ask(conn, hero, Ask::Trade, None, Down::TradeAsked(conn)) {
                        self.players[&conn].notice("trade_sent");
                    }
                    return;
                }
                self.agreed(hero, Ask::Trade, conn);
                let revision = self.next_trade_revision();
                for (a, b) in [(conn, hero), (hero, conn)] {
                    self.clear_requests(a, Ask::Trade);
                    let other = &self.players[&b];
                    let open = Down::TradeOpen {
                        name: other.hero.name.clone(),
                        level: other.hero.level,
                        revision,
                    };
                    let p = self.player(a);
                    p.trade = Some(Trade {
                        with: b,
                        offered: Vec::new(),
                        cells: Vec::new(),
                        agreed: false,
                        silver: 0,
                        revision,
                    });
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
                let trade = self.player(conn).trade.as_mut().unwrap();
                trade.offered.push((slot, stack));
                trade.cells.push(cell);
                self.revise_trade(conn, |mine, revision| Down::TradeOffered {
                    slot: mine.then_some(slot),
                    cell,
                    stack,
                    revision,
                });
            }
            Up::TradeTake { slot } => {
                let Some(trade) = &mut self.player(conn).trade else {
                    return;
                };
                let Some(i) = trade.offered.iter().position(|&(s, _)| s == slot) else {
                    return;
                };
                trade.offered.remove(i);
                let cell = trade.cells.remove(i);
                self.revise_trade(conn, |mine, revision| Down::TradeTaken {
                    mine,
                    cell,
                    revision,
                });
            }
            Up::TradeSilver(amount) => {
                let p = &self.players[&conn];
                let Some(trade) = &p.trade else { return };
                let (had, agreed, revision) = (trade.silver, trade.agreed, trade.revision);
                let short = amount != had && amount > p.hero.silver;
                if short {
                    p.refuse(NO_SILVER);
                }
                // The same amount again takes back the hero's word.
                if short || amount == had && !agreed {
                    p.tell(Down::TradeSilver {
                        mine: true,
                        amount: had,
                        revision,
                    });
                    return;
                }
                self.player(conn).trade.as_mut().unwrap().silver = amount;
                self.revise_trade(conn, |mine, revision| Down::TradeSilver {
                    mine,
                    amount,
                    revision,
                });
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
                let p = self.player(conn);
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
            || inv.locked(from)
            || inv.locked(to)
            || !inv.swap(p.profession(), p.hero.level, p.hero.body, from, to)
        {
            p.inventory();
            return;
        }
        self.dressed(id, &inv);
    }

    fn sync_gear_pos(&mut self, id: u32, inv: &rules::gear::Inventory) {
        let hero = &mut self.player(id).hero;
        for (places, was, now) in [
            (&mut hero.worn_pos, &hero.worn, &inv.worn),
            (&mut hero.alt_pos, &hero.alt, &inv.alt),
        ] {
            places.resize(net::WORN_SLOTS, [0, 0]);
            for gear in rules::gear::Gear::ALL {
                let i = gear as usize;
                let item = now[i].map(|s| s.id);
                if item != was.get(i).copied().flatten().map(|s| s[0]) {
                    places[i] =
                        item.map_or([0, 0], |item| rules::gear::default_gear_pos(gear, item));
                }
            }
        }
    }

    fn place_gear(&mut self, id: u32, spot: net::Spot, pos: [u8; 2]) {
        let p = self.player(id);
        if p.dead() || p.spot_offered(spot) {
            p.inventory();
            return;
        }
        let hero = &mut p.hero;
        let (gear, stacks, places) = match spot {
            net::Spot::Worn(gear) => (gear, &hero.worn, &mut hero.worn_pos),
            net::Spot::Alt(gear) => (gear, &hero.alt, &mut hero.alt_pos),
            net::Spot::Bag(_) => return,
        };
        let Some(&Some([item, ..])) = stacks.get(gear as usize) else {
            return;
        };
        places.resize(net::WORN_SLOTS, [0, 0]);
        places[gear as usize] = rules::gear::clamp_gear_pos(gear, item, pos);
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
        if p.dead() || inv.away != [false; 2] {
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
        let net::Spot::Bag(slot) = spot else {
            return self.put_on(id, spot);
        };
        inv.spend(slot);
        if rules::gear::is_look(stack.id) {
            return self.keep_look(id, stack, &inv);
        }
        let item = data::get().item(stack.id);
        if let Some(city) = item.and_then(|item| item.teleport) {
            if p.jailed() || p.bout.is_some() || p.fight.status.stunned(now) {
                p.inventory();
                p.refuse("cannot_use");
                return;
            }
            let Some(data::Place { map, at }) = self.map_revives[&city] else {
                return;
            };
            if !self.walkable(map, IVec2::from_array(at)) {
                return;
            }
            let p = self.player(id);
            p.apply_inv(&inv);
            p.tell(Down::Place {
                map,
                at: IVec2::from_array(at).as_vec2().to_array(),
                scroll: true,
            });
            self.relocate(id, map, at);
        } else if item.is_some_and(|item| !item.firework.is_empty()) {
            let (item, cell) = (stack.id, p.hero.cell);
            self.player(id).apply_inv(&inv);
            self.tell_near(id, Down::Firework { item, cell });
        } else if let Some(color) = Look::dye_color(stack.id) {
            let current = Look::resolved_hair(p.hero.hair);
            let hair = color * 100 + (current % 100);
            if hair == current || !Look::valid_hair(hair) {
                p.inventory();
                p.refuse("dye_same");
                return;
            }
            let p = self.player(id);
            p.hero.hair = hair;
            p.apply_inv(&inv);
            self.refresh_look(id);
            self.players[&id].tell(Down::HairChanged { id, hair });
        } else if let Some((hp, mp)) = rules::gear::potion(stack.id) {
            // Toxic Fog keeps potions from working.
            let wait = rules::gear::potion_cooldown(stack.id);
            if now < p.fight.status.no_potion_until
                || now + fight::SLACK_MS < p.fight.status.cooldown(wait)
            {
                p.inventory();
                return;
            }
            let p = self.player(id);
            let parts = rules::gear::POTION_PARTS;
            let power = (100 + p.gift(data::Gift::PotionPower)).max(0) as u32;
            let [hp, mp] = [hp, mp].map(|n| n * power / 100);
            p.fight.potions[wait as usize - 1] =
                Some((hp, mp, parts, now + rules::gear::POTION_EVERY_MS));
            let ready = now + rules::gear::POTION_COOLDOWN_MS;
            p.fight.status.cool(wait, ready);
            p.apply_inv(&inv);
            self.send_me(id);
        } else {
            self.put_on(id, spot);
        }
    }

    /// Puts on or takes off what is in `spot`.
    fn put_on(&mut self, id: u32, spot: net::Spot) {
        let p = &self.players[&id];
        match p.inv().use_spot(p.profession(), spot, false) {
            Some(to) => self.swap(id, spot, to),
            None => p.inventory(),
        }
    }

    /// Hero `id` now wears `inv`: its life and mana fit, and it looks it.
    fn dressed(&mut self, id: u32, inv: &rules::gear::Inventory) {
        self.sync_gear_pos(id, inv);
        let p = self.player(id);
        let before = p.hero.clone();
        p.set_inv(inv);
        record::changed(p.account, &before, &p.hero);
        let st = &mut p.fight.status;
        // Its vigor stays with the hero, whichever steed it wears.
        if inv.steed().is_some() {
            let max_vigor = inv.max_vigor();
            st.vigor = st.vigor.min(max_vigor);
            st.winded = rules::gear::winded(st.winded, st.vigor, max_vigor);
        } else {
            st.mounted = false;
        }
        p.fit_life();
        p.inventory();
        self.refresh_look(id);
        self.send_me(id);
    }

    /// Hero `id` gets off its steed.
    fn get_off(&mut self, id: u32) {
        let now = self.now();
        let Some(p) = self.players.get_mut(&id) else {
            return;
        };
        let st = &p.fight.status;
        if !st.mounted || st.stunned(now) {
            // Its client took it off already.
            p.tell(Down::Status(Box::new(st.shifted(-now))));
            return;
        }
        p.gesture = 0;
        self.dismount(id, 0.0);
    }

    /// `CMsgSubPro`: what the subclass window asks.
    fn subclass(&mut self, id: u32, act: net::SubclassAct) {
        let net::SubclassAct::Raise(key) = act;
        let p = &self.players[&id];
        let Some(cost) = p.hero.subclasses.raise_cost(&key).filter(|_| !p.dead()) else {
            return;
        };
        let mut s = p.hero.subclasses.clone();
        s.study -= cost;
        if let Some(joined) = s.joined.iter_mut().find(|j| j.key == key) {
            joined.level += 1;
        }
        self.set_subclasses(id, s);
        self.tell_near(id, Down::Rose(id));
    }

    /// Hero `id` confirmed the points it put on its tree: `to` is what it is to be. A skill
    /// node's skill comes and rises with it.
    fn grow_tree(&mut self, id: u32, to: net::Tree) {
        let h = &self.players[&id].hero;
        if self.players[&id].dead() || !h.tree.grows(&to, h.profession, h.level) {
            return;
        }
        let mut skills = h.skills.clone();
        for node in 0..data::get().tree.nodes.len() {
            let rank = to.rank(node);
            if rank > h.tree.rank(node)
                && let Some(kind) = rules::tree::skill_of(node)
            {
                skills.retain(|&(k, _)| k != kind);
                skills.push((kind, usize::from(rank) - 1));
            }
        }
        self.set_tree(id, to, skills);
    }

    /// Hero `id` forgets all it learned, for one of `item`, and has its points to spend again.
    fn relearn(&mut self, id: u32, npc_id: u32, item: u32) {
        let p = &self.players[&id];
        if p.dead() || p.hero.tree.spent() == 0 || p.inv().count(item) == 0 {
            return;
        }
        if p.trade.is_some() || p.booth.is_some() {
            return self.npc_says(id, npc_id, npc::told("trade_first"));
        }
        if p.bout.is_some() || self.now() < p.fight.fights_until {
            return p.refuse("not_in_fight");
        }
        let mut skills = p.hero.skills.clone();
        skills.retain(|&(kind, _)| {
            (0..data::get().tree.nodes.len()).all(|node| rules::tree::skill_of(node) != Some(kind))
        });
        self.set_tree(id, net::Tree::default(), skills);
        // A full bag has no room for the shield it can hold no more.
        if self.players[&id].hero.tree.spent() > 0 {
            return;
        }
        record::cause("relearn", None);
        self.edit_items(id, |hero| take_items(&mut hero.bag, item, 1));
        self.players[&id].logs(log::info("relearned")).send();
        let now = self.now();
        let p = self.player(id);
        p.fight.status.unlearn(now);
        p.fight.status.lower_shield(None);
        self.refresh_look(id);
        self.send_me(id);
        self.npc_says(id, npc_id, npc::told("sage_done"));
        self.tell_near(id, Down::Rose(id));
    }

    fn set_tree(&mut self, id: u32, tree: net::Tree, mut skills: Vec<(u32, usize)>) {
        rules::skill::lend(&mut skills);
        let p = self.player(id);
        let mut inv = p.inv();
        if inv.perseveres
            && !skills
                .iter()
                .any(|&(k, _)| k == rules::skill::PERSEVERANCE_ID)
        {
            inv.perseveres = false;
            if !inv.free_left_hands() {
                p.refuse("bag_full");
                return;
            }
            p.apply_inv(&inv);
            self.refresh_look(id);
        }
        let p = self.player(id);
        p.hero.tree = tree.clone();
        p.refit();
        p.dirty = true;
        if skills != p.hero.skills {
            p.hero.skills = skills;
            p.tell(Down::Skills(p.hero.skills.clone()));
        }
        p.fit_life();
        p.tell(Down::Tree(tree));
        self.send_me(id);
    }

    fn set_subclasses(&mut self, id: u32, s: net::Subclasses) {
        let p = self.player(id);
        if p.hero.subclasses == s {
            return;
        }
        p.hero.subclasses = s.clone();
        p.refit();
        p.dirty = true;
        p.fit_life();
        p.tell(Down::Subclasses(s));
        self.refresh_look(id);
        self.send_me(id);
    }

    fn moderate(&mut self, id: u32, act: net::Moderation) {
        let p = &self.players[&id];
        let role = p.hero.role;
        let bans = matches!(act, net::Moderation::Ban { .. });
        if !role.moderates() || bans && !role.commands() {
            p.logs(log::warn("moderation_refused"))
                .with("order", format!("{act:?}"))
                .send();
            return;
        }
        let (net::Moderation::Mute { name, .. }
        | net::Moderation::Kick { name }
        | net::Moderation::Ban { name, .. }) = &act;
        let known = (self.db.account_of(name)).and_then(|a| Ok((a, self.db.role(a)?)));
        let Ok((account, other)) = known else {
            p.refuse(Line::new("whisper_unknown").with(Arg::Name(name.clone())));
            return;
        };
        if other >= role {
            p.refuse("moderate_team");
            return;
        }
        let acted = p.logs(log::info("moderated")).other(name);
        match act {
            net::Moderation::Mute { name, minutes } => {
                let minutes = minutes.min(net::MUTE_MINUTES);
                let until = self.now() + f64::from(minutes) * 60_000.0;
                if let Err(e) = self.db.mute(account, until) {
                    log::error("save_failed", format!("{e:#}"))
                        .account(account)
                        .hero(&name)
                        .with("what", "mute")
                        .send();
                    return;
                }
                acted.with("mute_minutes", minutes).send();
                let line = match minutes {
                    0 => Line::new("unmuted"),
                    _ => Line::new("muted").with(Arg::Number(minutes)),
                };
                for other in self.heroes_where(|q| q.account == account) {
                    let q = self.player(other);
                    q.muted_until = until;
                    q.tell(Down::Notice(line.clone()));
                }
                let told = match minutes {
                    0 => Line::new("unmute_done").with(Arg::Name(name)),
                    _ => (Line::new("mute_done").with(Arg::Name(name))).with(Arg::Number(minutes)),
                };
                self.players[&id].tell(Down::Notice(told));
            }
            net::Moderation::Kick { name } => {
                let Some(other) = self.named(&name, id) else {
                    p.refuse(Line::new("whisper_offline").with(Arg::Name(name)));
                    return;
                };
                acted.with("kicked", true).send();
                self.players[&other].tell(Down::Refused("kicked".into()));
                self.depart(other);
                let told = Line::new("kick_done").with(Arg::Name(name));
                self.players[&id].tell(Down::Notice(told));
            }
            net::Moderation::Ban { name, banned } => {
                // Else a moderator would become a player.
                if !banned && other != net::Role::Banned {
                    p.refuse(Line::new("not_banned").with(Arg::Name(name)));
                    return;
                }
                let role = match banned {
                    true => net::Role::Banned,
                    false => net::Role::Player,
                };
                if let Err(e) = self.db.set_role(account, role) {
                    log::error("save_failed", format!("{e:#}"))
                        .account(account)
                        .hero(&name)
                        .with("what", "ban")
                        .send();
                    return;
                }
                acted.with("banned", banned).send();
                self.tick_roles();
                let key = if banned { "ban_done" } else { "unban_done" };
                self.players[&id].tell(Down::Notice(Line::new(key).with(Arg::Name(name))));
            }
        }
    }

    fn command(&mut self, id: u32, command: net::Command) {
        use net::Command::*;
        let p = &self.players[&id];
        if !p.hero.role.commands() {
            p.logs(log::warn("command_refused"))
                .with("command", said(&command))
                .send();
            if matches!(command, Teleport { .. }) {
                self.restore_place(id);
            }
            return;
        }
        p.logs(log::info("commanded"))
            .with("command", said(&command))
            .send();
        let now = self.now();
        let fits = |&stack: &net::Stack| {
            let rules::gear::Stack {
                id, amount, bless, ..
            } = stack.into();
            amount > 0 && data::get().item(id).is_some() && rules::gear::valid_bless(id, bless)
        };
        match command {
            SpeedPreview(active) => self.player(id).speed_preview = active,
            Editing(active) => self.player(id).editing = active,
            NoCooldowns(on) => {
                let p = self.player(id);
                p.no_cooldowns = on;
                if on {
                    p.fight.status.cooldowns.clear();
                }
                self.send_me(id);
            }
            ShowRole(shows) => {
                let p = self.player(id);
                (p.hero.shows_role, p.dirty) = (shows, true);
                let role = p.hero.shown_role();
                self.tell_watchers(id, Down::Role(id, role));
            }
            GoTo(ref name) | Bring(ref name) => {
                let Some(other) = self.named(name, id) else {
                    p.refuse(Line::new("whisper_offline").with(Arg::Name(name.clone())));
                    return;
                };
                let (goes, to) = match command {
                    Bring(_) => (other, id),
                    _ => (id, other),
                };
                let q = &self.players[&to];
                if q.room().is_some() || Self::left_in_tower(q.hero.map).is_some() {
                    p.refuse("goto_shut");
                    return;
                }
                let (map, near) = (q.hero.map, q.cell());
                let cell = self.open_cell(goes, map, near, 3);
                self.send_to(goes, map, cell.to_array());
            }
            Silver(amount) => {
                let Some(silver) = p.hero.silver.checked_add(amount) else {
                    p.refuse("silver_full");
                    return;
                };
                self.edit_items(id, |hero| {
                    hero.silver = silver;
                    true
                });
            }
            Teleport { map, cell } => {
                if self.walkable(map, IVec2::from_array(cell)) {
                    self.relocate(id, map, cell);
                } else {
                    self.restore_place(id);
                }
            }
            SpawnItem { stack, cell } => {
                let map = p.hero.map;
                let from = Some(p.hero.name.clone());
                let cell = IVec2::from_array(cell);
                if fits(&stack)
                    && !rules::gear::is_bound(stack)
                    && self.walkable(map, cell)
                    && !self.ground_occupied(map, cell)
                {
                    self.put_ground(map, cell, stack, None, from, now);
                }
            }
            Give(stack) => {
                if !fits(&stack) {
                    return;
                }
                let mut inv = p.inv();
                let Some(slot) = inv.free_spot(stack[0]) else {
                    p.bag_full(stack[0]);
                    return;
                };
                inv.bag[slot] = Some(stack.into());
                self.player(id).apply_inv(&inv);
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
                let (from, to) = (p.hero.profession, profession);
                let other = data::get().class(to).key != data::get().class(from).key
                    || p.hero.tree.joined(to, level) != p.hero.tree;
                let p = self.player(id);
                if other {
                    p.hero.tree = net::Tree::default();
                    p.tell(Down::Tree(p.hero.tree.clone()));
                    p.reset_skills(rules::skill::starter());
                }
                p.hero.profession = profession;
                p.hero.level = level.clamp(1, rules::hero::MAX_LEVEL);
                p.hero.exp = exp.min(rules::hero::level_exp(p.hero.level).saturating_sub(1));
                p.refit();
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
                let p = self.player(id);
                if !p.dead() {
                    let max = p.stats();
                    let max_vigor = p.worn().max_vigor().max(rules::gear::BASE_VIGOR);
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
                self.player(id).reset_skills(skills);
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
            ChangeCamp { camp, name, by } => {
                self.edited(id, |w| w.change_camp(id, &camp, &name, by))
            }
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
        // A hero's own room is only a copy: its map is edited from outside the tower.
        let copy = self.players[&id].hero.map.copy_of().is_some();
        let done = match copy {
            true => Err(anyhow::anyhow!("This is a floor of the tower")),
            false => edit(self),
        };
        if let Err(e) = done {
            self.players[&id].tell(Down::EditError(e.to_string()));
            // The editor shows an edit before it is made.
            self.players[&id].tell(self.editable(self.players[&id].hero.map));
            let p = &self.players[&id];
            p.logs(log::info("edit_refused"))
                .with("error", format!("{e:#}"))
                .send();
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

/// A game master's order, as the log keeps it: whole outfits and fields of cells are long.
fn said(command: &net::Command) -> String {
    format!("{command:?}").chars().take(300).collect()
}

fn bank_action(hero: &mut net::Hero, action: net::BankAction) -> bool {
    use net::{BankAction::*, BankSlot::*};
    let bank = &mut hero.bank;
    match action {
        Deposit(amount) if amount > 0 && amount <= hero.silver => {
            hero.silver -= amount;
            bank.silver += u64::from(amount);
        }
        Withdraw(amount) if amount > 0 && u64::from(amount) <= bank.silver => {
            let Some(total) = hero.silver.checked_add(amount) else {
                return false;
            };
            hero.silver = total;
            bank.silver -= u64::from(amount);
        }
        Deposit(_) | Withdraw(_) => return false,
        Buy { number } => {
            if number != bank.tabs.len() + 1 || number > net::BANK_TABS {
                return false;
            }
            if hero.silver >= net::TAB_PRICE {
                hero.silver -= net::TAB_PRICE;
            } else if bank.silver >= u64::from(net::TAB_PRICE) {
                bank.silver -= u64::from(net::TAB_PRICE);
            } else {
                return false;
            }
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
            let Some(src) = booth::slot_mut(hero, from) else {
                return false;
            };
            if *src != Some(stack) {
                return false;
            }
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
                    let Some(t) = hero.bank.tabs.get_mut(t) else {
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

/// So much silver as it lies on the ground, if any: the more, the bigger the heap.
/// The line `key` about the monster of level `prey`.
fn prey_line(key: &str, prey: u32) -> net::Line {
    let kinds = data::get().hunts();
    let kind = kinds.iter().find(|(_, m)| m.level == prey);
    net::Line::new(key).with(Arg::Monster(
        kind.map_or(String::new(), |(_, m)| m.key.clone()),
    ))
}

fn coins(silver: u32) -> Option<net::Stack> {
    let heap = match silver {
        0 => return None,
        1..1_000 => "silver_coins",
        1_000..10_000 => "silver_handful",
        10_000..50_000 => "silver_pile",
        50_000..200_000 => "gold_coins",
        200_000..1_000_000 => "gold_handful",
        _ => "gold_pile",
    };
    Some([data::get().items[heap], silver, 0])
}

fn is_coins([id, ..]: net::Stack) -> bool {
    matches!(id / 1000, 1090 | 1091)
}

/// Takes `count` of item `id` out of `bag`, bound copies first; false, and nothing taken, if it
/// holds fewer.
fn take_items(bag: &mut [Option<net::Stack>], id: u32, count: u32) -> bool {
    let held = bag.iter().flatten().filter(|s| s[0] == id);
    if held.map(|s| s[1]).sum::<u32>() < count {
        return false;
    }
    let mut left = count;
    for bound in [true, false] {
        for slot in bag.iter_mut() {
            if let Some(stack) = slot
                .as_mut()
                .filter(|s| s[0] == id && rules::gear::is_bound(**s) == bound)
            {
                let take = left.min(stack[1]);
                left -= take;
                stack[1] -= take;
                if stack[1] == 0 {
                    *slot = None;
                }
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

/// Breeds or joins `minor` into `major`, if each still lies in its bag slot.
fn breed(
    hero: &mut net::Hero,
    major: (usize, net::Stack),
    minor: (usize, net::Stack),
    new: bool,
) -> bool {
    let lies = |(slot, stack)| hero.bag.get(slot) == Some(&Some(stack));
    if major.0 == minor.0 || !lies(major) || !lies(minor) {
        return false;
    }
    let (into, from) = (major.1.into(), minor.1.into());
    let bred = match rules::gear::is_steed(major.1[0]) {
        true => rules::steed::breed(into, from, new),
        false => rules::forge::join(into, from),
    };
    let Some(bred) = bred else {
        return false;
    };
    hero.bag[major.0] = Some(bred.into());
    hero.bag[minor.0] = None;
    true
}

#[cfg(test)]
mod tests;
