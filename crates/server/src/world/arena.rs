//! The Arena Qualifier: the queue, the call, the fight and the ranking. Handlers only note what
//! players want; `tick_arena` alone moves a match on.

use net::{ArenaAct, ArenaMode as Mode, ArenaRow, ArenaState};
use rules::arena;

use super::*;

/// Where the two sides start, left and right on the screen.
const STARTS: [IVec2; 2] = [IVec2::new(45, 57), IVec2::new(57, 45)];
/// How far from there a team spreads.
const SPREAD: i32 = 3;
/// The most fights a board lists.
const FIGHTS: usize = 60;

/// A hero's name in the arena, one for each mode.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Record {
    pub points: u32,
    pub wins: u32,
    pub losses: u32,
    pub honor: u32,
    /// The day, since 1970, that today's numbers are of.
    pub day: u32,
    pub today_wins: u32,
    pub today_fights: u32,
    /// How it stood when the day before ended; rank 0 if it didn't fight then.
    pub last_rank: u32,
    pub last_points: u32,
    pub last_wins: u32,
    pub last_losses: u32,
    pub face: Face,
}

/// What others see of a hero in the arena, on or offline.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Face {
    pub profession: u8,
    pub level: u32,
    pub body: u32,
    pub face: u16,
}

impl Record {
    fn new(day: u32, face: Face) -> Self {
        Self {
            points: arena::START_POINTS,
            day,
            face,
            ..Self::default()
        }
    }

    fn row(&self, name: &str, rank: u32) -> ArenaRow {
        ArenaRow {
            rank,
            name: name.into(),
            points: self.points,
            profession: self.face.profession,
            level: self.face.level,
            body: self.face.body,
            face: self.face.face,
            wins: self.wins,
            losses: self.losses,
        }
    }
}

/// Where `name` stands among the `ranked`, from 1; 0 if it isn't.
fn rank_of(ranked: &[(&String, &Record)], name: &str) -> u32 {
    let place = ranked.iter().position(|(n, _)| *n == name);
    place.map_or(0, |i| i as u32 + 1)
}

struct Entry {
    mode: Mode,
    leader: u32,
    heroes: Vec<u32>,
    since: f64,
}

struct Side {
    leader: u32,
    /// Those still in it.
    heroes: Vec<u32>,
    /// All who were called, for whom the fight counts whether they stay or not.
    names: Vec<String>,
    points: u32,
    /// When it signed up.
    since: f64,
    accepted: bool,
    score: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Called { until: f64 },
    Fighting { from: f64, until: f64 },
    Over { until: f64 },
}

struct Match {
    mode: Mode,
    sides: [Side; 2],
    stage: Stage,
}

/// What a fighter goes back to, and which side of which match it's on.
pub(super) struct Bout {
    room: u32,
    side: usize,
    map: MapId,
    cell: net::Cell,
    hp: u32,
    mp: u32,
    market_from: Option<MapId>,
}

pub(super) struct Arena {
    day: u32,
    records: [HashMap<String, Record>; 2],
    queue: Vec<Entry>,
    matches: BTreeMap<u32, Match>,
    next: u32,
    /// How often a hero beat one of an account today.
    beaten: HashMap<(Mode, String, i64), u32>,
    /// Who fought elsewhere when an answered call came due, today: a second time is a loss.
    late: HashSet<String>,
    /// Whom others struck when an answered call came due, today, how often, and until when it
    /// can't sign up.
    struck: HashMap<String, (u32, f64)>,
}

/// So often a day one keeps its place in the queue though others strike it, and for how long it
/// can't sign up after that. Else a friend's blows would refuse every strong rival.
const STRUCK_FREE: u32 = 1;
const STRUCK_OUT_MS: f64 = 600_000.0;

/// How a side stands when its match is due.
#[derive(Clone, Copy, PartialEq)]
enum Ready {
    Yes,
    /// Struck by others, without striking back.
    Struck,
    /// Still striking others itself.
    Late,
    /// Dead, jailed or not whole.
    Unfit,
}

impl Arena {
    pub(super) fn forget(&mut self, name: &str) {
        for records in &mut self.records {
            records.remove(name);
        }
    }

    pub(super) fn load(rows: Vec<(Mode, String, Record)>, now: f64) -> Self {
        let mut records = [HashMap::new(), HashMap::new()];
        // Days end for all at once, so the latest is everyone's.
        let day = rows.iter().map(|(_, _, r)| r.day).max();
        for (mode, name, record) in rows {
            records[mode as usize].insert(name, record);
        }
        Self {
            day: day.unwrap_or(npc::day(now) as u32),
            records,
            queue: Vec::new(),
            matches: BTreeMap::new(),
            next: 1,
            beaten: HashMap::new(),
            late: HashSet::new(),
            struck: HashMap::new(),
        }
    }

    /// Hero `name`'s wins today, alone and in a team.
    pub(super) fn wins(&self, name: &str) -> [u32; 2] {
        [Mode::Solo, Mode::Team]
            .map(|mode| (self.records[mode as usize].get(name)).map_or(0, |r| r.today_wins))
    }

    /// Everyone who has fought, best first; equal points by name.
    fn ranked(&self, mode: Mode) -> Vec<(&String, &Record)> {
        let mut all: Vec<_> = self.records[mode as usize]
            .iter()
            .filter(|(_, r)| r.wins + r.losses > 0)
            .collect();
        all.sort_unstable_by(|a, b| b.1.points.cmp(&a.1.points).then(a.0.cmp(b.0)));
        all
    }

    /// Whether one more win of `winners` over `losers`, heroes and their accounts, is worth
    /// nothing today, or friends could give each other wins: more than half of the ones beat
    /// more than half of the others often enough.
    fn stale(&self, mode: Mode, winners: &[(String, i64)], losers: &[(String, i64)]) -> bool {
        let often = |name: &String, foe| {
            let beaten = self.beaten.get(&(mode, name.clone(), foe));
            beaten.is_some_and(|&n| n >= arena::WINS_OVER_ONE)
        };
        let most = |some: usize, all: usize| some * 2 > all;
        let beaten = losers.iter().filter(|&&(_, foe)| {
            let by = winners.iter().filter(|(name, _)| often(name, foe));
            most(by.count(), winners.len())
        });
        most(beaten.count(), losers.len())
    }

    fn match_of(&self, id: u32) -> Option<(u32, usize)> {
        self.matches.iter().find_map(|(&room, m)| {
            let side = m.sides.iter().position(|s| s.heroes.contains(&id))?;
            Some((room, side))
        })
    }
}

/// Every match is fought here, each in a room of its own.
pub(super) fn map() -> MapId {
    MapId::by_key("arena").expect("maps.toml: the arena")
}

impl Player {
    pub(super) fn room(&self) -> Option<u32> {
        self.bout.as_ref().map(|b| b.room)
    }

    fn arena_face(&self) -> Face {
        Face {
            profession: self.hero.profession,
            level: self.hero.level,
            body: self.hero.body,
            face: self.hero.face,
        }
    }

    /// Whether it can be taken to a fight as it is.
    fn fit(&self) -> bool {
        !self.dead() && !self.editing && !self.jailed()
    }

    /// Whether it fights another hero out in the world: a call is no way out of that.
    fn dueling(&self, now: f64) -> bool {
        now < self.fight.duels_until
    }
}

impl World {
    /// Whether `hero` was saved in the middle of a match.
    pub(super) fn left_in_arena(hero: &net::Hero) -> bool {
        hero.map == map()
    }

    pub(super) fn arena_act(&mut self, id: u32, act: ArenaAct) {
        match act {
            ArenaAct::Board(mode) => self.send_board(id, mode),
            ArenaAct::Ranking(mode, page) => {
                let ranked = self.arena.ranked(mode);
                let last = ranked.len().saturating_sub(1) / net::ARENA_PAGE;
                let first = (page as usize).min(last) * net::ARENA_PAGE;
                let rows = (first + 1..)
                    .zip(ranked.iter().skip(first).take(net::ARENA_PAGE))
                    .map(|(rank, (name, r))| r.row(name, rank as u32))
                    .collect();
                self.players[&id].tell(Down::ArenaRanking {
                    mode,
                    page: (first / net::ARENA_PAGE) as u32,
                    total: ranked.len() as u32,
                    rows,
                });
            }
            ArenaAct::SignUp(mode) => {
                if let Err(why) = self.sign_up(id, mode) {
                    self.players[&id].refuse(why);
                }
            }
            ArenaAct::Accept => {
                let now = self.now();
                let fit = self.players[&id].fit();
                let Some((room, side)) = self.arena.match_of(id) else {
                    return;
                };
                let m = self.arena.matches.get_mut(&room).unwrap();
                if m.sides[side].leader != id || !matches!(m.stage, Stage::Called { .. }) {
                    return;
                }
                if !fit {
                    self.players[&id].refuse("arena_unfit");
                    return;
                }
                m.sides[side].accepted = true;
                for id in &m.sides[side].heroes {
                    if self.players[id].dueling(now) {
                        self.players[id].notice("arena_after_fight");
                    }
                }
                let heroes = m.sides[side].heroes.clone();
                self.send_arena_states(heroes);
            }
            ArenaAct::Withdraw => {
                if self.arena.queue.iter().any(|e| e.leader == id) {
                    self.arena_withdraw(id);
                } else if self.arena.queue.iter().any(|e| e.heroes.contains(&id)) {
                    self.players[&id].refuse("arena_need_leader");
                }
            }
            ArenaAct::Leave => self.leave_match(id),
        }
    }

    fn sign_up(&mut self, id: u32, mode: Mode) -> Result<(), &'static str> {
        let now = self.now();
        let p = &self.players[&id];
        let heroes = match mode {
            Mode::Solo => vec![id],
            Mode::Team if p.team != Some(id) => return Err("arena_need_leader"),
            Mode::Team => self.team_members(id),
        };
        if mode == Mode::Team && heroes.len() < 2 {
            return Err("arena_need_team");
        }
        if heroes
            .iter()
            .any(|h| self.players[h].hero.level < arena::LEVEL)
        {
            return Err("arena_need_level");
        }
        if !p.fit() {
            return Err("arena_unfit");
        }
        if heroes.iter().any(|h| !self.players[h].fit()) {
            return Err("arena_team_unfit");
        }
        if heroes.iter().any(|&h| self.arena_holds(h)) {
            return Err("arena_busy");
        }
        let out = |h: &u32| {
            let struck = self.arena.struck.get(&self.players[h].hero.name);
            struck.is_some_and(|&(_, until)| now < until)
        };
        if heroes.iter().any(out) {
            return Err("arena_struck_out");
        }
        for h in &heroes {
            let p = &self.players[h];
            let (day, face) = (self.arena.day, p.arena_face());
            self.arena.records[mode as usize]
                .entry(p.hero.name.clone())
                .and_modify(|r| r.face = face.clone())
                .or_insert_with(|| Record::new(day, face));
        }
        self.arena.queue.push(Entry {
            mode,
            leader: id,
            heroes: heroes.clone(),
            since: now,
        });
        self.send_arena_states(heroes);
        Ok(())
    }

    /// Whether hero `id` is signed up, called or fighting.
    fn arena_holds(&self, id: u32) -> bool {
        self.arena.queue.iter().any(|e| e.heroes.contains(&id)) || self.arena_called(id)
    }

    /// Whether hero `id` is called or fighting, when its team must stay as it is.
    pub(super) fn arena_called(&self, id: u32) -> bool {
        self.arena.match_of(id).is_some()
    }

    /// Takes the entry hero `id` is part of out of the queue.
    pub(super) fn arena_withdraw(&mut self, id: u32) {
        let Some(i) = self.arena.queue.iter().position(|e| e.heroes.contains(&id)) else {
            return;
        };
        let entry = self.arena.queue.remove(i);
        self.send_arena_states(entry.heroes);
    }

    /// The team `leader` leads changed: what it signed up as is no more.
    pub(super) fn arena_team_changed(&mut self, leader: u32) {
        let theirs = |e: &Entry| e.mode == Mode::Team && e.heroes.contains(&leader);
        if self.arena.queue.iter().any(theirs) {
            self.arena_withdraw(leader);
        }
    }

    /// Hero `id` is going, out of the game or by its own wish: out of its match, and home.
    pub(super) fn leave_match(&mut self, id: u32) {
        if self.players.get(&id).is_some_and(|p| p.bout.is_some()) {
            self.arena_return(id);
        }
        self.drop_fighter(id);
    }

    /// Hero `id` is out of its match, wherever it stands.
    pub(super) fn drop_fighter(&mut self, id: u32) {
        let Some((room, side)) = self.arena.match_of(id) else {
            return;
        };
        let m = self.arena.matches.get_mut(&room).unwrap();
        let side = &mut m.sides[side];
        side.heroes.retain(|&h| h != id);
        if side.leader == id {
            match m.stage {
                // Its leader gave the whole side's answer.
                Stage::Called { .. } => {
                    let rest = std::mem::take(&mut side.heroes);
                    self.send_arena_states(rest);
                }
                _ => side.leader = side.heroes.first().copied().unwrap_or(0),
            }
        }
        self.player(id).bout = None;
        self.send_arena_states([id]);
    }

    /// Whether hero `by` may hurt `q`, if either is in a match: only a foe, while they fight.
    pub(super) fn arena_allows(&self, by: &Player, q: &Player, now: f64) -> Option<bool> {
        let (Some(a), Some(b)) = (&by.bout, &q.bout) else {
            return (by.bout.is_some() || q.bout.is_some()).then_some(false);
        };
        Some(
            a.room == b.room
                && a.side != b.side
                && self.arena.matches.get(&a.room).is_some_and(
                    |m| matches!(m.stage, Stage::Fighting { from, .. } if now >= from),
                ),
        )
    }

    /// Whether heroes `a` and `b` are on the two sides of a match, begun or not.
    pub(super) fn opposed(&self, a: u32, b: u32) -> bool {
        let side = |id| Some(self.players.get(&id)?.bout.as_ref()?.side);
        matches!((side(a), side(b)), (Some(a), Some(b)) if a != b)
    }

    /// Hero `by` took `dealt` life off hero `id`.
    pub(super) fn arena_hit(&mut self, by: u32, id: u32, dealt: u32) {
        let bout = |id| {
            let b = self.players.get(&id)?.bout.as_ref()?;
            Some((b.room, b.side))
        };
        let (Some((room, side)), Some((other, against))) = (bout(by), bout(id)) else {
            return;
        };
        let Some(m) = self.arena.matches.get_mut(&room) else {
            return;
        };
        if room != other
            || side == against
            || dealt == 0
            || !matches!(m.stage, Stage::Fighting { .. })
        {
            return;
        }
        m.sides[side].score = m.sides[side].score.saturating_add(dealt);
        let m = &self.arena.matches[&room];
        for i in 0..2 {
            for hero in &m.sides[i].heroes {
                self.players[hero].tell(Down::ArenaScore([m.sides[i].score, m.sides[1 - i].score]));
            }
        }
    }

    /// The honor hero `p` has left of what it earned.
    pub(super) fn honor(&self, p: &Player) -> u32 {
        let earned = (self.arena.records.iter())
            .filter_map(|records| Some(records.get(&p.hero.name)?.honor))
            .fold(0, u32::saturating_add);
        earned.saturating_sub(p.hero.honor_spent)
    }

    pub(super) fn send_honor(&self, id: u32) {
        let p = &self.players[&id];
        p.tell(Down::Honor(self.honor(p)));
    }

    fn send_board(&self, id: u32, mode: Mode) {
        let p = &self.players[&id];
        let arena = &self.arena;
        let ranked = arena.ranked(mode);
        let rank = rank_of(&ranked, &p.hero.name);
        let new = Record::new(arena.day, p.arena_face());
        let me = arena.records[mode as usize]
            .get(&p.hero.name)
            .unwrap_or(&new);
        let mut top: Vec<_> = arena.records[mode as usize]
            .iter()
            .filter(|(_, r)| (1..=10).contains(&r.last_rank))
            .map(|(name, r)| ArenaRow {
                points: r.last_points,
                wins: r.last_wins,
                losses: r.last_losses,
                ..r.row(name, r.last_rank)
            })
            .collect();
        top.sort_unstable_by_key(|r| r.rank);
        let fights = arena
            .matches
            .values()
            .filter(|m| m.mode == mode && matches!(m.stage, Stage::Fighting { .. }))
            .take(FIGHTS)
            .filter_map(|m| {
                let side = |s: &Side| {
                    let p = self.players.get(&s.leader)?;
                    Some(net::ArenaSide {
                        name: p.hero.name.clone(),
                        body: p.hero.body,
                        face: p.hero.face,
                        fighters: s.heroes.len() as u32,
                    })
                };
                Some([side(&m.sides[0])?, side(&m.sides[1])?])
            })
            .collect();
        p.tell(Down::ArenaBoard(Box::new(net::ArenaBoard {
            mode,
            me: ArenaRow {
                rank,
                level: p.hero.level,
                ..me.row(&p.hero.name, rank)
            },
            today: net::ArenaToday {
                wins: me.today_wins,
                fights: me.today_fights,
                honor: self.honor(p),
            },
            top,
            fights,
            waiting: arena.queue.iter().filter(|e| e.mode == mode).count() as u32,
        })));
    }

    pub(super) fn arena_state(&self, id: u32) -> ArenaState {
        let now = self.now();
        let left = |until: f64| (until - now).max(0.0) as u32;
        if let Some(e) = self.arena.queue.iter().find(|e| e.heroes.contains(&id)) {
            return ArenaState::Waiting {
                mode: e.mode,
                for_ms: (now - e.since) as u32,
            };
        }
        let Some((room, side)) = self.arena.match_of(id) else {
            return ArenaState::Idle;
        };
        let m = &self.arena.matches[&room];
        let (mine, theirs) = (&m.sides[side], &m.sides[1 - side]);
        let loss = arena::stake(mine.points, theirs.points, false);
        match m.stage {
            Stage::Called { until } => {
                let ranked = self.arena.ranked(m.mode);
                ArenaState::Called {
                    mode: m.mode,
                    left_ms: left(until),
                    leads: mine.leader == id,
                    accepted: mine.accepted,
                    loss,
                    rivals: theirs
                        .names
                        .iter()
                        .filter_map(|name| {
                            let record = self.arena.records[m.mode as usize].get(name)?;
                            Some(record.row(name, rank_of(&ranked, name)))
                        })
                        .collect(),
                }
            }
            Stage::Fighting { until, .. } | Stage::Over { until } => {
                // Once over, it stands as it was till they go home.
                let (foes, ready_ms) = match m.stage {
                    Stage::Fighting { from, .. } => (theirs.heroes.clone(), left(from)),
                    _ => (Vec::new(), 0),
                };
                ArenaState::Fighting {
                    mode: m.mode,
                    names: [&mine.names[0], &theirs.names[0]].map(Clone::clone),
                    foes,
                    loss,
                    ready_ms,
                    left_ms: left(until),
                }
            }
        }
    }

    fn send_arena_states(&self, ids: impl IntoIterator<Item = u32>) {
        for id in ids {
            if let Some(p) = self.players.get(&id) {
                p.tell(Down::ArenaState(self.arena_state(id)));
            }
        }
    }

    pub(super) fn tick_arena(&mut self, now: f64) {
        let day = npc::day(now) as u32;
        if day > self.arena.day {
            self.end_day(day);
        }
        for mode in Mode::ALL {
            self.call_pairs(mode, now);
        }
        let rooms: Vec<u32> = self.arena.matches.keys().copied().collect();
        for room in rooms {
            self.tick_match(room, now);
        }
    }

    /// Ranks the day that ended and starts the new one.
    fn end_day(&mut self, day: u32) {
        self.arena.day = day;
        self.arena.beaten.clear();
        self.arena.late.clear();
        self.arena.struck.clear();
        let mut ended = Vec::new();
        for mode in Mode::ALL {
            let ranks: HashMap<String, u32> = self
                .arena
                .ranked(mode)
                .iter()
                .zip(1..)
                .map(|((name, _), rank)| ((*name).clone(), rank))
                .collect();
            for (name, r) in &mut self.arena.records[mode as usize] {
                let rank = ranks
                    .get(name)
                    .copied()
                    .filter(|_| r.today_fights > 0)
                    .unwrap_or(0);
                (r.last_rank, r.last_points) = (rank, r.points);
                (r.last_wins, r.last_losses) = (r.today_wins, r.today_fights - r.today_wins);
                (r.day, r.today_wins, r.today_fights) = (day, 0, 0);
                // Signed up and never fought: nothing to keep.
                if r.wins + r.losses > 0 {
                    ended.push((mode, name.clone(), r.clone()));
                }
            }
        }
        self.save_arena(&ended);
        self.tell_everyone(Down::ArenaWins([0; 2]));
    }

    fn save_arena(&mut self, rows: &[(Mode, String, Record)]) {
        if let Err(e) = self.db.save_arena(rows) {
            log::error("save_failed", format!("{e:#}"))
                .with("what", "arena")
                .with("records", rows.len())
                .send();
        }
    }

    /// Calls the closest of those waiting for `mode`, pair by pair.
    fn call_pairs(&mut self, mode: Mode, now: f64) {
        loop {
            let arena = &mut self.arena;
            let average = |e: &Entry| {
                let sum: u32 = e
                    .heroes
                    .iter()
                    .filter_map(|h| {
                        let name = &self.players.get(h)?.hero.name;
                        Some(arena.records[mode as usize].get(name)?.points)
                    })
                    .sum();
                sum / e.heroes.len().max(1) as u32
            };
            let waiting: Vec<(usize, arena::Entrant)> = arena
                .queue
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    e.mode == mode && !e.heroes.iter().any(|h| self.players[h].dueling(now))
                })
                .map(|(i, e)| {
                    let entrant = arena::Entrant {
                        points: average(e),
                        fighters: e.heroes.len(),
                        waited_ms: now - e.since,
                    };
                    (i, entrant)
                })
                .collect();
            let entrants: Vec<_> = waiting.iter().map(|&(_, e)| e).collect();
            let accounts = |i: usize| -> Vec<(String, i64)> {
                let heroes = arena.queue[waiting[i].0].heroes.iter();
                let of = |h| {
                    self.players
                        .get(h)
                        .map(|p| (p.hero.name.clone(), p.account))
                };
                heroes.filter_map(of).collect()
            };
            let stale = |a: usize, b: usize| {
                let (a, b) = (accounts(a), accounts(b));
                arena.stale(mode, &a, &b) || arena.stale(mode, &b, &a)
            };
            let Some((a, b)) = arena::pair(&entrants, stale) else {
                return;
            };
            // The later first, so taking it out leaves the other's place.
            let second = arena.queue.remove(waiting[b].0);
            let first = arena.queue.remove(waiting[a].0);
            let side = |e: Entry, points| Side {
                leader: e.leader,
                names: e
                    .heroes
                    .iter()
                    .map(|h| self.players[h].hero.name.clone())
                    .collect(),
                heroes: e.heroes,
                points,
                since: e.since,
                accepted: false,
                score: 0,
            };
            let sides = [
                side(first, entrants[a].points),
                side(second, entrants[b].points),
            ];
            let called: Vec<u32> = sides.iter().flat_map(|s| s.heroes.clone()).collect();
            let room = arena.next;
            arena.next += 1;
            arena.matches.insert(
                room,
                Match {
                    mode,
                    sides,
                    stage: Stage::Called {
                        until: now + arena::CALL_MS,
                    },
                },
            );
            self.send_arena_states(called);
        }
    }

    fn tick_match(&mut self, room: u32, now: f64) {
        let m = &self.arena.matches[&room];
        match m.stage {
            Stage::Called { until } => {
                let gone = m.sides.iter().any(|s| s.heroes.is_empty());
                if !gone && m.sides.iter().all(|s| s.accepted) {
                    let ready = [0, 1].map(|i| {
                        let s = &m.sides[i];
                        let any = |f: fn(&Player, f64) -> bool| {
                            s.heroes.iter().any(|h| f(&self.players[h], now))
                        };
                        if s.heroes.len() < s.names.len() || any(|p, _| !p.fit()) {
                            Ready::Unfit
                        } else if any(|p, now| now < p.fight.attacks_until) {
                            Ready::Late
                        } else if any(Player::dueling) {
                            Ready::Struck
                        } else {
                            Ready::Yes
                        }
                    });
                    // Who fights out in the world comes once that is over, if it is in time.
                    let fights = |h: &u32| self.players[h].dueling(now);
                    if now < until && m.sides.iter().any(|s| s.heroes.iter().any(fights)) {
                        return;
                    }
                    if ready == [Ready::Yes; 2] {
                        return self.start_match(room, now);
                    }
                    let again = |i: usize| {
                        let late = &self.arena.late;
                        let strikes = |h: &&u32| now < self.players[h].fight.attacks_until;
                        (m.sides[i].heroes.iter().filter(strikes))
                            .any(|h| late.contains(&self.players[h].hero.name))
                    };
                    // Else to answer and then strike a friend would refuse a rival for nothing.
                    let comes = |i: usize| matches!(ready[i], Ready::Yes | Ready::Struck);
                    if let Some(i) = (0..2).find(|&i| again(i) && comes(1 - i)) {
                        for id in &m.sides[i].heroes {
                            self.players[id].notice("arena_late");
                        }
                        self.decide(room, Some(1 - i), false);
                        return self.close_match(room);
                    }
                    return self.call_off(room, ready, now);
                }
                if !gone && now < until {
                    return;
                }
                // One who gave up leaves the other the win, answered yet or not.
                let comes =
                    (m.sides.iter()).position(|s| !s.heroes.is_empty() && (s.accepted || gone));
                self.decide(room, comes, false);
                self.close_match(room);
            }
            Stage::Fighting { until, .. } => {
                let alive = |h: &u32| !self.players[h].dead();
                let stands = [0, 1].map(|i| m.sides[i].heroes.iter().any(alive));
                if stands == [true, true] && now < until {
                    return;
                }
                let winner = match stands {
                    [true, false] => Some(0),
                    [false, true] => Some(1),
                    // An even fight has no winner.
                    _ => match m.sides[0].score.cmp(&m.sides[1].score) {
                        std::cmp::Ordering::Greater => Some(0),
                        std::cmp::Ordering::Less => Some(1),
                        std::cmp::Ordering::Equal => None,
                    },
                };
                self.decide(room, winner, winner.is_none());
                let m = self.arena.matches.get_mut(&room).unwrap();
                m.stage = Stage::Over {
                    until: now + arena::OVER_MS,
                };
                let heroes: Vec<u32> = m.sides.iter().flat_map(|s| s.heroes.clone()).collect();
                self.send_arena_states(heroes);
            }
            Stage::Over { until } => {
                if now >= until {
                    self.close_match(room);
                }
            }
        }
    }

    /// The match is off, at no cost: who was ready keeps its place in the queue, and who was only
    /// struck goes to the end of it.
    fn call_off(&mut self, room: u32, ready: [Ready; 2], now: f64) {
        let m = self.arena.matches.remove(&room).unwrap();
        for (side, ready) in m.sides.into_iter().zip(ready) {
            let of = |f: fn(&Player, f64) -> bool| {
                let heroes = side.heroes.iter().map(|h| &self.players[h]);
                heroes
                    .filter(|p| f(p, now))
                    .map(|p| p.hero.name.clone())
                    .collect::<Vec<_>>()
            };
            let mut out = false;
            match ready {
                Ready::Late => {
                    let late = of(|p, now| now < p.fight.attacks_until);
                    self.arena.late.extend(late);
                }
                Ready::Struck => {
                    for name in of(Player::dueling) {
                        let (times, until) = self.arena.struck.entry(name).or_default();
                        *times += 1;
                        if *times > STRUCK_FREE {
                            *until = now + STRUCK_OUT_MS;
                            out = true;
                        }
                    }
                }
                Ready::Yes | Ready::Unfit => {}
            }
            let line = match (ready, m.mode) {
                (Ready::Struck, _) if out => "arena_struck_out",
                (Ready::Yes, Mode::Team) => "arena_foes_short",
                (Ready::Yes, Mode::Solo) => "arena_foe_away",
                (Ready::Struck, _) => "arena_you_struck",
                (Ready::Late, _) => "arena_you_away",
                (Ready::Unfit, Mode::Team) => "arena_team_short",
                (Ready::Unfit, Mode::Solo) => "arena_you_unfit",
            };
            for id in &side.heroes {
                self.players[id].notice(line);
            }
            if matches!(ready, Ready::Yes | Ready::Struck) && !out {
                let since = if ready == Ready::Yes { side.since } else { now };
                let queue = &mut self.arena.queue;
                let place = queue.partition_point(|e| e.since <= since);
                let entry = Entry {
                    mode: m.mode,
                    leader: side.leader,
                    heroes: side.heroes.clone(),
                    since,
                };
                queue.insert(place, entry);
            }
            self.send_arena_states(side.heroes);
        }
    }

    /// Takes both sides to the arena, whole and with nothing on them.
    fn start_match(&mut self, room: u32, now: f64) {
        let m = self.arena.matches.get_mut(&room).unwrap();
        let from = now + arena::READY_MS;
        m.stage = Stage::Fighting {
            from,
            until: from + m.mode.fight_ms(),
        };
        let sides = [0, 1].map(|i| m.sides[i].heroes.clone());
        for (side, heroes) in sides.iter().enumerate() {
            for &id in heroes {
                let p = self.player(id);
                p.bout = Some(Bout {
                    room,
                    side,
                    map: p.hero.map,
                    cell: p.hero.cell,
                    hp: p.hero.hp,
                    mp: p.hero.mp,
                    market_from: p.hero.market_from,
                });
                let cell = self.open_cell(id, map(), STARTS[side], SPREAD).to_array();
                self.send_to(id, map(), cell);
                self.freshen(id, None);
            }
        }
        self.send_arena_states(sides.into_iter().flatten());
    }

    /// Nothing ails or helps hero `id` any more; its life and mana are `vitals`, or full.
    fn freshen(&mut self, id: u32, vitals: Option<(u32, u32)>) {
        let p = self.player(id);
        let max = p.stats();
        let (hp, mp) = vitals.unwrap_or((max.max_hp, max.max_mp));
        (p.hero.hp, p.hero.mp) = (hp.clamp(1, max.max_hp.max(1)), mp.min(max.max_mp));
        p.hero.protected_until = 0;
        p.fight.cleanse();
        p.fight.status.reset();
        p.fight.praying = false;
        p.dirty = true;
        self.refresh_look(id);
        self.send_me(id);
    }

    /// Puts hero `id` back where it was called from, as it was.
    fn arena_return(&mut self, id: u32) {
        let now = self.now();
        let Some(bout) = self.players.get_mut(&id).and_then(|p| p.bout.take()) else {
            return;
        };
        // Its floor of the tower was given up.
        let there = data::Place {
            map: bout.map,
            at: bout.cell,
        };
        let there = Self::left_in_tower(bout.map).unwrap_or(there);
        let cell = self
            .open_cell(id, there.map, IVec2::from_array(there.at), ARRIVAL)
            .to_array();
        let dead = self.players[&id].dead();
        self.send_to(id, there.map, cell);
        self.player(id).hero.market_from = bout.market_from;
        if dead {
            self.rise(id, now);
        }
        self.freshen(id, Some((bout.hp, bout.mp)));
        let p = self.players.get_mut(&id).unwrap();
        p.hero.protected_until = now as u64 + PROTECTION_MS;
        p.fight.status.protected_until = p.hero.protected_until as f64;
        Self::save_player(&mut self.db, p);
    }

    /// Whether the win of side `won` counts, noting it.
    fn win_counts(&mut self, room: u32, won: usize) -> bool {
        let m = &self.arena.matches[&room];
        let account = |name: &String| {
            let mut all = self.players.values();
            let here = all.find(|p| p.hero.name == *name).map(|p| p.account);
            let account = here.or_else(|| self.db.account_of(name).ok())?;
            Some((name.clone(), account))
        };
        let side = |i: usize| -> Vec<_> { m.sides[i].names.iter().filter_map(account).collect() };
        let (mode, winners, losers) = (m.mode, side(won), side(1 - won));
        let counts = !self.arena.stale(mode, &winners, &losers);
        for (name, _) in &winners {
            for &(_, foe) in &losers {
                let beaten = self.arena.beaten.entry((mode, name.clone(), foe));
                *beaten.or_default() += 1;
            }
        }
        counts
    }

    /// The match is `winner`'s, or neither's: moves everyone's points and tells them. A `drawn`
    /// one costs nobody anything, nor does one more win over the same; one that neither came to
    /// is lost by both.
    fn decide(&mut self, room: u32, winner: Option<usize>, drawn: bool) {
        let counts = winner.is_none_or(|won| self.win_counts(room, won));
        let m = &self.arena.matches[&room];
        let names = m.sides.iter().map(|side| side.names.clone());
        log::info("match_decided")
            .with("mode", format!("{:?}", m.mode).to_lowercase())
            .with("sides", names.collect::<Vec<_>>())
            .with("winner", winner)
            .with("drawn", drawn)
            .with("counts", counts)
            .send();
        let records = &mut self.arena.records[m.mode as usize];
        let (mut changed, mut honored) = (Vec::new(), Vec::new());
        for (i, side) in m.sides.iter().enumerate() {
            let won = winner == Some(i);
            let stake = arena::stake(side.points, m.sides[1 - i].points, won);
            for name in &side.names {
                let Some(r) = records.get_mut(name) else {
                    continue;
                };
                let before = r.points;
                let mut honor = 0;
                if !drawn && counts {
                    r.points = r.points.saturating_add_signed(stake);
                    r.wins += u32::from(won);
                    r.losses += u32::from(!won);
                    r.today_wins += u32::from(won);
                    r.today_fights += 1;
                    if won && r.today_wins <= arena::HONOR_WINS {
                        honor = arena::honor(m.mode, r.points);
                        r.honor = r.honor.saturating_add(honor);
                        // Its player may be gone already.
                        if let Ok(account) = self.db.account_of(name) {
                            let (what, amount) = (log::What::Honor, honor.into());
                            log::Entry {
                                account,
                                hero: name.clone(),
                                cause: "arena",
                                other: None,
                                what,
                                amount,
                            }
                            .send();
                        }
                    }
                }
                if let Some((&id, p)) = self.players.iter().find(|(_, p)| p.hero.name == *name) {
                    p.tell(Down::ArenaResult {
                        won,
                        drawn,
                        points: r.points,
                        change: r.points as i32 - before as i32,
                    });
                    if !counts {
                        p.notice("arena_friendly");
                    } else if honor > 0 {
                        let line = net::Line::new("arena_honor_win");
                        let line = line.with(net::Arg::Number(r.today_wins));
                        p.tell(Down::Notice(line.with(net::Arg::Number(honor))));
                        honored.push(id);
                    }
                }
                changed.push((m.mode, name.clone(), r.clone()));
            }
        }
        self.save_arena(&changed);
        for id in honored {
            self.send_honor(id);
            let p = &self.players[&id];
            p.tell(Down::ArenaWins(self.arena.wins(&p.hero.name)));
        }
    }

    /// Everyone still there goes home.
    fn close_match(&mut self, room: u32) {
        let Some(m) = self.arena.matches.remove(&room) else {
            return;
        };
        for id in m.sides.into_iter().flat_map(|s| s.heroes) {
            self.arena_return(id);
            self.send_arena_states([id]);
        }
    }
}
