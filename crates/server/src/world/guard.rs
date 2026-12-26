//! City guards: they keep a post or patrol around one, go for monsters that come near and for
//! heroes whose names flash, call each other to them, look for those they lose sight of, and walk
//! back when it's over.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use glam::{IVec2, Vec2};
use net::{Down, Target};
use rules::geo::{self, paces};
use rules::skill::MONSTER_BLOW_MS;

use super::{
    Gait, JUMP_FRAME_MS, JUMP_MS, KEEP_SIGHT, Map, Monster, NEIGHBORS, STEP_MS, World, grid::Held,
    sense::off,
};

/// How far past its reach a guard's blow still lands: it lunges after who runs.
pub(super) const LUNGE: i32 = 3;
/// How far from its post it goes after a flashing hero.
const CHASE: i32 = 250;
/// How near its post it suffers no monster: on patrol, and where it stands, so monsters that
/// live by a city don't keep its doors unguarded.
const CLEAR: i32 = 14;
const CLEAR_POST: i32 = 8;
/// How far its call carries, and how often it calls again while who it's after gets away.
/// Guards that hear it from farther than they see run to cut the hero off, looking for it.
const CALL: i32 = 28;
const FAR_CALL: i32 = 72;
const CALL_AGAIN_MS: f64 = 3000.0;
/// How long a far guard runs and looks for one it was called to, at most.
const INTERCEPT_MS: f64 = 12_000.0;
/// A cell of its run: a hero on foot runs one in 100 ms.
const RUN_MS: f64 = 110.0;
/// After a hero, or called to cut one off, it runs and leaps this much quicker, or no one would
/// ever be caught.
const HASTE: f64 = 1.3;
/// Cells it runs between two looks at where it's going.
const STRIDE: f32 = 2.0;
/// It leaps as far as a hero and takes as long (`leap_ms`), resting a little between leaps.
const LEAP_RANGE: f32 = 16.0;
const LEAP_REST_MS: (u32, u32) = (150, 400);
const HASTY_REST_MS: (u32, u32) = (60, 200);
/// With others after the same, it lands this many cells out on its own side of it.
const FLANK: f32 = 2.0;
/// Who comes in second runs this far ahead of where a steady runner is going, to cut it off.
const CUT_OFF_MS: f64 = 1500.0;
/// A blow this soon after a fellow's on the same target waits a beat, so they don't strike as
/// one.
const STAGGER_MS: f64 = 450.0;
const STAGGER_WAIT_MS: (u32, u32) = (200, 450);
/// Each guard is quicker or slower than the next: its reactions and swings take this share,
/// in percent.
const NERVE: (u32, u32) = (80, 130);
/// Who jumps it sees come down this long after it took off; only then it knows where.
const JUMP_SEEN_MS: f64 = 620.0;
/// A blow out of a leap lands this soon.
const LEAP_BLOW_MS: f64 = 150.0;
/// It runs nearer gaps, longer ones after a monster.
const LEAP_OVER: i32 = 4;
const LEAP_OVER_MONSTER: i32 = 9;
/// It takes in a crime it sees, one against itself sooner, and a call later.
const REACTION_MS: (u32, u32) = (450, 900);
const DEFIED_MS: (u32, u32) = (300, 650);
const ANSWER_MS: (u32, u32) = (700, 1400);
const SWING_MS: (u32, u32) = (850, 1200);
/// It stands this long as it swings.
const PLANTED_MS: f64 = 300.0;
const LOOK_OUT_MS: f64 = 250.0;
const SEARCH_MS: f64 = 5000.0;
/// How far round an obstacle it goes.
const DETOUR: i32 = 24;
/// What it says waits this long after its last words.
const HUSH_MS: f64 = 6000.0;
/// A hero this near its post is worth a look.
const PASSING: i32 = 5;
/// Unhurt and at its post, it gets back this share of its life a second.
const MEND_SHARE: u32 = 10;
/// How far its head turns either way as it stands.
const NECK: f32 = 70.0;
/// A hero that hasn't moved for this long stands.
const STILL_MS: f64 = 900.0;

/// What a guard is about.
#[derive(Default)]
pub(super) struct Duty {
    target: Option<Target>,
    /// When it has made up its mind about its target.
    reacts: f64,
    looks_out: f64,
    /// The cell it last saw its target on, and when it got there.
    seen: Option<(IVec2, f64)>,
    /// Where its target's jump takes it, and when the guard sees it there.
    airborne: Option<(IVec2, f64)>,
    moving: bool,
    /// Its target's pace at a run, in cells a ms, and whether it keeps its direction.
    pace: Vec2,
    steady: bool,
    /// Where it lost a hero, and until when it looks for it.
    lost: Option<(IVec2, f64)>,
    /// In the air until then, and may leap again.
    lands: f64,
    next_leap: f64,
    /// Away from its post, or looking around, since something happened.
    roused: bool,
    stroll: Option<IVec2>,
    /// The rest of its way, last cell first.
    route: Vec<IVec2>,
    next_look: f64,
    mends: f64,
    hushed: f64,
    /// Found no way back since then.
    stuck: Option<f64>,
    /// The hero its head follows, until then, and where its head points.
    watches: Option<(u32, f64)>,
    gaze: f32,
    pub facing: f32,
    /// Its share of the usual reaction and swing times, in percent; 0 until drawn.
    nerve: u32,
    /// The cell by its target it means to stand on, when it last swung and last called.
    spot: Option<IVec2>,
    swung_at: f64,
    called_at: f64,
}

impl Duty {
    /// Whether it is after hero `q`, who may then hit it back without Ctrl.
    pub fn after(&self, q: u32) -> bool {
        self.target == Some(Target::Hero(q))
    }

    /// Whether it is after someone, or away from its post since it was.
    pub fn busy(&self) -> bool {
        self.target.is_some() || self.roused
    }

    /// Of a guard standing the way of `dir`.
    pub fn facing(dir: u8) -> Self {
        Self {
            facing: front(dir),
            gaze: front(dir),
            ..Self::default()
        }
    }
}

fn front(dir: u8) -> f32 {
    f32::from(dir) * 45.0
}

impl World {
    fn is_guard(&self, id: u32) -> bool {
        self.monsters
            .get(&id)
            .is_some_and(|m| m.hp > 0 && m.kind.guard)
    }

    fn duty(&mut self, id: u32) -> &mut Duty {
        &mut self.monster(id).duty
    }

    fn between(&mut self, (lo, hi): (u32, u32)) -> f64 {
        f64::from(lo + self.below(hi - lo))
    }

    /// A wait in `range`, as quick or slow as guard `id` is.
    fn waits(&mut self, id: u32, range: (u32, u32)) -> f64 {
        if self.duty(id).nerve == 0 {
            let nerve = self.between(NERVE) as u32;
            self.duty(id).nerve = nerve;
        }
        let nerve = f64::from(self.duty(id).nerve) / 100.0;
        self.between(range) * nerve
    }

    /// The other guards after `target` near guard `id`: where each stands and means to stand,
    /// and when it last swung.
    fn fellows(&self, id: u32, target: Target) -> Vec<(IVec2, IVec2, f64)> {
        let m = &self.monsters[&id];
        self.monster_blocks
            .near(m.map, m.cell, CALL)
            .filter(|&(g, _)| g != id && self.is_guard(g))
            .map(|(g, _)| &self.monsters[&g])
            .filter(|g| g.duty.target == Some(target))
            .map(|g| (g.cell, g.duty.spot.unwrap_or(g.cell), g.duty.swung_at))
            .collect()
    }

    /// Guard `id`'s turn to think.
    pub(super) fn keep_watch(&mut self, id: u32, now: f64) {
        // In the air too, or a runner's way since it took off looks like a jump.
        self.follow(id, now);
        if now < self.monsters[&id].duty.lands {
            return;
        }
        if now >= self.monsters[&id].duty.looks_out {
            self.duty(id).looks_out = now + LOOK_OUT_MS;
            self.look_out(id, now);
        }
        let m = &self.monsters[&id];
        if let Some(target) = m.duty.target {
            if now >= m.duty.reacts {
                self.pursue(id, target, now);
            }
        } else if let Some((at, until)) = m.duty.lost {
            self.search(id, at, until, now);
        } else if m.duty.roused {
            self.go_back(id, now);
        } else {
            self.idle(id, now);
        }
    }

    fn clear(&self, m: &Monster) -> i32 {
        if self.spawns[m.spawn].spread == 0 {
            CLEAR_POST
        } else {
            CLEAR
        }
    }

    /// Whether guard `id` may go for hero `q`, seen or not: its name flashes within the chase.
    fn wanted(&self, id: u32, q: u32, now: f64) -> bool {
        let m = &self.monsters[&id];
        self.players.get(&q).is_some_and(|p| {
            p.hero.map == m.map
                && p.hurtable(now)
                && p.infamy(now).crime
                && paces(p.cell(), m.home) <= CHASE
        })
    }

    fn sees(&self, id: u32, q: u32, now: f64) -> bool {
        self.players.get(&q).is_some_and(|p| {
            now >= p.fight.status.invisible_until
                && paces(p.cell(), self.monsters[&id].cell) <= KEEP_SIGHT
        })
    }

    /// Keeps track of the target, or of why there is none any more.
    fn follow(&mut self, id: u32, now: f64) {
        let Some(target) = self.monsters[&id].duty.target else {
            return;
        };
        match target {
            Target::Monster(q) => {
                let m = &self.monsters[&id];
                let (home, clear) = (m.home, self.clear(m));
                if self
                    .monsters
                    .get(&q)
                    .is_none_or(|q| q.hp == 0 || paces(q.cell, home) > clear + 4)
                {
                    self.forget(id);
                }
            }
            Target::Hero(q) if self.wanted(id, q, now) && self.sees(id, q, now) => {
                let at = self.players[&q].cell();
                let d = self.duty(id);
                // It moves on only once it is down.
                if let Some((to, down)) = d.airborne
                    && (to != at || now >= down)
                {
                    (d.seen, d.airborne) = (Some((to, now)), None);
                }
                match d.seen {
                    _ if d.airborne.is_some() => {}
                    Some((last, _)) if hops(at - last) => {
                        d.airborne = Some((at, now + JUMP_SEEN_MS));
                        (d.moving, d.pace, d.steady) = (true, Vec2::ZERO, false);
                    }
                    Some((last, since)) if last != at => {
                        // The time it stood there counts for little: it's its way that matters.
                        let ms = (now - since).clamp(100.0, STILL_MS) as f32;
                        let pace = (at - last).as_vec2() / ms;
                        d.steady = pace.dot(d.pace) > 0.8 * pace.length() * d.pace.length();
                        (d.moving, d.pace) = (true, pace);
                        d.seen = Some((at, now));
                    }
                    Some((_, since)) if now - since > STILL_MS => {
                        (d.moving, d.pace) = (false, Vec2::ZERO);
                    }
                    Some(_) => {}
                    None => d.seen = Some((at, now)),
                }
            }
            Target::Hero(q) => {
                let seen = self.monsters[&id].duty.seen;
                let map = self.monsters[&id].map;
                let p = self.players.get(&q);
                let spared =
                    p.is_some_and(|p| p.hero.map == map && p.hurtable(now) && !p.infamy(now).crime);
                // A portal or a login away, or unseen: it can't know which. The dead and those
                // beyond its chase it leaves.
                let gone =
                    p.is_none_or(|p| !p.dead() && (p.hero.map != map || !self.sees(id, q, now)));
                self.forget(id);
                if spared {
                    self.say(id, "guard_spared", 50, now);
                } else if gone && let Some((at, _)) = seen {
                    self.duty(id).lost = Some((at, now + SEARCH_MS));
                }
            }
        }
    }

    /// Lets its target be.
    fn forget(&mut self, id: u32) {
        self.aim_at(id, None);
        let d = self.duty(id);
        (d.seen, d.airborne) = (None, None);
        (d.moving, d.pace) = (false, Vec2::ZERO);
    }

    /// Sets what guard `id` is after, telling a hero it leaves or goes for.
    fn aim_at(&mut self, id: u32, target: Option<Target>) {
        let was = std::mem::replace(&mut self.duty(id).target, target);
        if was == target {
            return;
        }
        for (hero, on) in [(was, false), (target, true)] {
            if let Some(Target::Hero(q)) = hero
                && let Some(p) = self.players.get(&q)
            {
                p.tell(Down::GuardChase { id, on });
            }
        }
    }

    /// Looks for the hero most worth going for, else a monster no other guard is after.
    fn look_out(&mut self, id: u32, now: f64) {
        let m = &self.monsters[&id];
        let (map, cell, home, clear) = (m.map, m.cell, m.home, self.clear(m));
        let sight = m.kind.sight;
        let current = match m.duty.target {
            Some(Target::Hero(q)) => Some(paces(self.players[&q].cell(), cell)),
            _ => None,
        };
        let nearest = self
            .player_blocks
            .near(map, cell, sight)
            .map(|(q, at)| (paces(at, cell), q))
            .filter(|&(_, q)| self.wanted(id, q, now) && self.sees(id, q, now))
            .min();
        if let Some((d, q)) = nearest {
            // It leaves the one it's after only for one much nearer.
            if current.is_none_or(|c| d + 8 < c) {
                // Called out to look for it, it knows it at once.
                let alerted = self.monsters[&id].duty.lost.is_some();
                let reaction = if alerted { DEFIED_MS } else { REACTION_MS };
                self.go_for(id, Target::Hero(q), reaction, now);
                self.say(id, "guard_spot", 100, now);
                self.call(id, q, now);
            }
            return;
        }
        if self.monsters[&id].duty.target.is_some() {
            return;
        }
        let mut taken_prey = Vec::new();
        for (g, _) in self.monster_blocks.near(map, cell, CLEAR) {
            if g != id
                && self.is_guard(g)
                && let Some(Target::Monster(q)) = self.monsters[&g].duty.target
            {
                taken_prey.push(q);
            }
        }
        let prey = self
            .monster_blocks
            .near(map, cell, CLEAR)
            .filter(|&(q, at)| {
                let m = &self.monsters[&q];
                m.hp > 0 && !m.kind.guard && !m.kind.passive && paces(at, home) <= clear
            })
            .map(|(q, at)| {
                let taken = taken_prey.contains(&q);
                (paces(at, cell) + if taken { CLEAR } else { 0 }, q)
            })
            .min();
        if let Some((_, q)) = prey {
            self.go_for(id, Target::Monster(q), REACTION_MS, now);
        }
    }

    fn go_for(&mut self, id: u32, target: Target, reaction: (u32, u32), now: f64) {
        let wait = self.waits(id, reaction);
        let Some(at) = self.target_cell(target) else {
            return;
        };
        self.aim_at(id, Some(target));
        let d = self.duty(id);
        (d.reacts, d.roused) = (now + wait, true);
        (d.seen, d.airborne) = (Some((at, now)), None);
        (d.moving, d.pace) = (false, Vec2::ZERO);
        (d.lost, d.stroll, d.watches, d.spot) = (None, None, None, None);
        self.face(id, at);
    }

    /// Has the guards in earshot of `id` go for hero `q` too, and those farther off run to
    /// where it's heading, to cut it off.
    fn call(&mut self, id: u32, q: u32, now: f64) {
        self.duty(id).called_at = now;
        let (map, cell) = (self.monsters[&id].map, self.monsters[&id].cell);
        let d = &self.monsters[&id].duty;
        let (pace, steady) = (d.pace, d.moving && d.steady);
        let Some(at) = d
            .seen
            .map(|(at, _)| at)
            .or_else(|| self.target_cell(Target::Hero(q)))
        else {
            return;
        };
        let others: Vec<(u32, bool)> = self
            .monster_blocks
            .near(map, cell, FAR_CALL)
            .filter(|&(g, _)| {
                g != id
                    && self.is_guard(g)
                    && !matches!(self.monsters[&g].duty.target, Some(Target::Hero(_)))
                    && self.wanted(g, q, now)
            })
            .map(|(g, at)| (g, paces(at, cell) <= CALL && self.sees(g, q, now)))
            .collect();
        for (g, near) in others {
            if near {
                self.go_for(g, Target::Hero(q), ANSWER_MS, now);
            } else {
                let to = self.head_off(g, at, if steady { pace } else { Vec2::ZERO });
                let d = self.duty(g);
                (d.lost, d.roused, d.stroll, d.watches) =
                    (Some((to, now + INTERCEPT_MS)), true, None, None);
                d.route.clear();
            }
            self.say(g, "guard_answer", 40, now);
        }
    }

    /// Where guard `id` runs to meet one at `at` going `pace`: where it will be by the time the
    /// guard gets there, on open ground within its chase.
    fn head_off(&self, id: u32, at: IVec2, pace: Vec2) -> IVec2 {
        let m = &self.monsters[&id];
        let eta = f64::from(paces(m.cell, at)) * RUN_MS / HASTE;
        self.ahead(id, at, pace, eta.min(INTERCEPT_MS / 3.0))
    }

    /// Where one at `at` going `pace` is in `ms`, if guard `id` may go there; else `at`.
    fn ahead(&self, id: u32, at: IVec2, pace: Vec2, ms: f64) -> IVec2 {
        let m = &self.monsters[&id];
        let ahead = at + (pace * ms as f32).round().as_ivec2();
        let map = self.maps.get(&m.map).and_then(Option::as_ref);
        if map.is_some_and(|map| map.walkable(ahead)) && paces(ahead, m.home) <= CHASE {
            ahead
        } else {
            at
        }
    }

    /// Whether guard `id` is after a hero or out to cut one off, and so in a hurry.
    fn hasty(&self, id: u32) -> bool {
        let d = &self.monsters[&id].duty;
        matches!(d.target, Some(Target::Hero(_))) || d.lost.is_some()
    }

    /// Hero `by` hit monster `id`: if a guard, that's a crime it answers at once.
    pub(super) fn defy_guard(&mut self, by: u32, id: u32, now: f64) {
        if !self.monsters.get(&id).is_some_and(|m| m.kind.guard) {
            return;
        }
        self.turn_criminal(by, now);
        if self.is_guard(id)
            && !matches!(self.monsters[&id].duty.target, Some(Target::Hero(_)))
            && self.wanted(id, by, now)
            && self.sees(id, by, now)
        {
            self.go_for(id, Target::Hero(by), DEFIED_MS, now);
            self.say(id, "guard_spot", 100, now);
            self.call(id, by, now);
        }
    }

    /// Monster `id` killed hero `q`: by a guard it has paid for its crime, and a black name is
    /// jailed.
    pub(super) fn struck_down(&mut self, id: u32, q: u32, now: f64) {
        if !self.is_guard(id) {
            return;
        }
        let p = self.player(q);
        // Its name stops with the hero's next tick, which tells everyone.
        p.crime_until = p.crime_until.min(now);
        let jailed = p.infamy(now).black() && !p.jailed();
        self.say(id, "guard_won", 100, now);
        if jailed {
            self.send_to_jail(q, now);
        }
    }

    /// Runs, leaps and strikes at its target, with the other guards after it from other sides.
    fn pursue(&mut self, id: u32, target: Target, now: f64) {
        let Some(real) = self.target_cell(target) else {
            return;
        };
        let m = &self.monsters[&id];
        let at = match (target, m.duty.seen) {
            (Target::Hero(_), Some((seen, _))) => seen,
            _ => real,
        };
        let (cell, next_swing, next_step) = (m.cell, m.next_swing, m.next_step);
        let reach = m.kind.reach;
        let (moving, pace, next_leap) = (m.duty.moving, m.duty.pace, m.duty.next_leap);
        let gap = paces(at, cell);
        let flying = match target {
            Target::Hero(q) => self.players[&q].fight.status.flying(now),
            Target::Monster(_) => false,
        };
        let fellows = self.fellows(id, target);
        // It strikes at who runs from a pace farther, and lunges.
        let strikes = reach + i32::from(moving);
        if gap <= strikes && paces(real, cell) <= strikes && now >= next_swing && !flying {
            // Two blows as one look rehearsed: the second waits a beat.
            if fellows.iter().any(|&(_, _, at)| now - at < STAGGER_MS) {
                let wait = self.waits(id, STAGGER_WAIT_MS);
                self.monster(id).next_swing = now + wait;
                return;
            }
            let wait = self.waits(id, SWING_MS);
            let m = self.monster(id);
            m.next_swing = now + wait;
            m.next_step = m.next_step.max(now + PLANTED_MS);
            m.duty.facing = geo::facing(cell, at);
            m.duty.gaze = m.duty.facing;
            m.duty.swung_at = now;
            let soon = now - m.duty.lands < 150.0;
            let blow = if soon { LEAP_BLOW_MS } else { MONSTER_BLOW_MS };
            self.monster_swings(id, target, blow, now);
            return;
        }
        // Who gets away has it call for more.
        if let Target::Hero(q) = target
            && gap > strikes
            && now - self.monsters[&id].duty.called_at >= CALL_AGAIN_MS
        {
            self.call(id, q, now);
        }
        if now < next_step || (gap <= reach && cell != at) {
            return;
        }
        let spots: Vec<IVec2> = fellows.iter().map(|&(_, spot, _)| spot).collect();
        let side = flank(cell, at, &spots) * FLANK;
        // Who walks off at its own pace it would never catch on foot.
        let over = match target {
            Target::Hero(_) if moving => strikes,
            Target::Hero(_) => LEAP_OVER,
            Target::Monster(_) => LEAP_OVER_MONSTER,
        };
        if gap > over && now >= next_leap && self.leap(id, at, pace, side, now) {
            return;
        }
        let goal = self.cut_off(id, at, &fellows);
        let near = self.beside(id, goal, &spots);
        self.duty(id).spot = Some(near);
        if !self.go(id, near, STRIDE, now) && !self.leap(id, at, pace, side, now) {
            self.monster(id).next_step = now + 400.0;
        }
    }

    /// Where guard `id` runs for one at `at`: where a steady runner will be by the time it gets
    /// there, when another guard is nearer it and will come from behind.
    fn cut_off(&self, id: u32, at: IVec2, fellows: &[(IVec2, IVec2, f64)]) -> IVec2 {
        let m = &self.monsters[&id];
        let d = &m.duty;
        let gap = paces(m.cell, at);
        if !d.moving || !d.steady || !fellows.iter().any(|&(c, _, _)| paces(c, at) < gap) {
            return at;
        }
        self.ahead(id, at, d.pace, (f64::from(gap) * RUN_MS).min(CUT_OFF_MS))
    }

    /// The cell by `at` where guard `id` stands to strike: near it, free, and away from where
    /// the others after the same mean to stand, so they come at it from all sides.
    fn beside(&self, id: u32, at: IVec2, spots: &[IVec2]) -> IVec2 {
        let m = &self.monsters[&id];
        let Some(Some(map)) = self.maps.get(&m.map) else {
            return at;
        };
        let free = NEIGHBORS
            .into_iter()
            .map(|d| at + d)
            .filter(|&c| map.can_step(c, at) && !self.held(id, c));
        spread(m.cell, at, free, spots).unwrap_or(at)
    }

    /// Whether a role other than guard `id` stands on `cell` of its map, or it's a door.
    fn held(&self, id: u32, cell: IVec2) -> bool {
        self.cell_taken(self.monsters[&id].map, cell, id)
    }

    /// Leaps beside where one at `at`, running straight at `pace`, will be as it lands, `side`
    /// off it, or as far that way as it can.
    fn leap(&mut self, id: u32, at: IVec2, pace: Vec2, side: Vec2, now: f64) -> bool {
        let m = &self.monsters[&id];
        if now < m.duty.next_leap || now < m.next_step {
            return false;
        }
        let (cell, home) = (m.cell, m.home);
        let Some(Some(map)) = self.maps.get(&m.map) else {
            return false;
        };
        let haste = if self.hasty(id) { HASTE } else { 1.0 };
        let flight = |to: IVec2| leap_ms(cell, to) / haste;
        let ahead = if m.duty.steady {
            at + (pace * flight(at) as f32).round().as_ivec2()
        } else {
            at
        };
        let ahead = if map.walkable(ahead) { ahead } else { at };
        let flanked = ahead + side.round().as_ivec2();
        let aim = if map.walkable(flanked) {
            flanked
        } else {
            ahead
        };
        let reach = LEAP_RANGE - 1.0;
        let way = (aim - cell).as_vec2();
        let aim = if way.length() > reach {
            cell + (way.clamp_length_max(reach)).round().as_ivec2()
        } else {
            aim
        };
        let landing = (-2..=2)
            .flat_map(|y| (-2..=2).map(move |x| aim + IVec2::new(x, y)))
            .filter(|&c| {
                c != at
                    && c != cell
                    && paces(c, home) <= CHASE
                    && geo::can_leap(
                        cell,
                        c,
                        LEAP_RANGE,
                        |c| map.walkable(c),
                        |c| map.altitude(c),
                    )
                    && !self.held(id, c)
            })
            .min_by_key(|&c| {
                let off = (c - aim).length_squared();
                (if off == 0 { 1 } else { off }, (c - cell).length_squared())
            });
        // A leap that gains nothing is none.
        let Some(to) = landing.filter(|&c| paces(c, aim) < paces(cell, aim)) else {
            return false;
        };
        let ms = flight(to);
        let rest = self.between(if haste > 1.0 {
            HASTY_REST_MS
        } else {
            LEAP_REST_MS
        });
        let m = self.monster(id);
        (m.duty.lands, m.duty.next_leap) = (now + ms, now + ms + rest);
        m.duty.spot = None;
        m.duty.facing = geo::facing(cell, to);
        m.duty.gaze = m.duty.facing;
        m.next_step = now + ms;
        self.move_monster(id, to, Gait::Leap(ms));
        true
    }

    /// Goes up to `stride` cells toward `to`, one at a walk, more at a run; false without
    /// a way.
    fn go(&mut self, id: u32, to: IVec2, stride: f32, now: f64) -> bool {
        let m = &self.monsters[&id];
        if m.cell == to || now < m.next_step {
            return true;
        }
        let (map_id, from) = (m.map, m.cell);
        let Some(Some(map)) = self.maps.get(&map_id) else {
            return false;
        };
        // Where another stands, beside it will do.
        let to = if self.cell_taken(map_id, to, id) {
            if paces(from, to) <= 1 {
                return true;
            }
            let Some(near) = NEIGHBORS
                .into_iter()
                .map(|d| to + d)
                .filter(|&c| map.walkable(c) && !self.cell_taken(map_id, c, id))
                .min_by_key(|&c| (c - from).length_squared())
            else {
                return false;
            };
            near
        } else {
            to
        };
        let lets_by = |world: &Self, a: IVec2, b: IVec2| {
            let d = b - a;
            !world.cell_taken(map_id, b, id)
                && (d.x == 0
                    || d.y == 0
                    || !(world.cell_taken(map_id, a + IVec2::new(d.x, 0), id)
                        && world.cell_taken(map_id, a + IVec2::new(0, d.y), id)))
        };
        let known = m.duty.route.first() == Some(&to)
            && m.duty.route.last().is_some_and(|&c| {
                paces(c, from) == 1 && map.can_step(from, c) && lets_by(self, from, c)
            });
        let (route, end, cells) = if known {
            let mut route = std::mem::take(&mut self.monster(id).duty.route);
            let (mut end, mut cells) = (from, 0.0);
            while let Some(&cell) = route.last() {
                let next = cells + geo_cells(end, cell);
                // It turns corners where they are, and stops short of who came in the way.
                if cells > 0.0
                    && (next > stride
                        || cell - end != (end - from).signum()
                        || !lets_by(self, end, cell))
                {
                    break;
                }
                (end, cells) = (cell, next);
                route.pop();
            }
            (route, end, cells)
        } else {
            let pad = IVec2::splat(DETOUR + 1);
            let taken = self.taken_in(map_id, from.min(to) - pad, from.max(to) + pad, id);
            let Some(Some(map)) = self.maps.get(&map_id) else {
                return false;
            };
            let Some(mut route) = way(map, from, to, &taken) else {
                return false;
            };
            route.reverse();
            let (mut end, mut cells) = (from, 0.0);
            while let Some(&cell) = route.last() {
                let next = cells + geo_cells(end, cell);
                if cells > 0.0
                    && (next > stride
                        || cell - end != (end - from).signum()
                        || !taken.lets_by(end, cell))
                {
                    break;
                }
                (end, cells) = (cell, next);
                route.pop();
            }
            (route, end, cells)
        };
        let run = stride > 1.0;
        let m = &self.monsters[&id];
        let slow = if now < m.marks.slow_until {
            rules::status::SLOW_STEP
        } else {
            1.0
        };
        let haste = if self.hasty(id) { HASTE } else { 1.0 };
        let ms = slow
            * if run {
                RUN_MS * f64::from(cells) / haste
            } else {
                STEP_MS
            };
        let m = self.monster(id);
        // Ticks come late by up to one; its pace holds over many steps.
        m.next_step = m.next_step.max(now - 100.0) + ms;
        m.duty.facing = geo::facing(from, end);
        m.duty.gaze = m.duty.facing;
        m.duty.route = route;
        self.move_monster(id, end, if run { Gait::Run(ms) } else { Gait::Walk });
        true
    }

    /// Runs to where it last saw a hero and looks around.
    fn search(&mut self, id: u32, at: IVec2, until: f64, now: f64) {
        if now >= until {
            self.duty(id).lost = None;
            self.say(id, "guard_lost", 60, now);
            return;
        }
        if paces(self.monsters[&id].cell, at) > 1 && self.go(id, at, STRIDE, now) {
            return;
        }
        if now >= self.monsters[&id].duty.next_look {
            let wait = self.between((900, 1500));
            self.duty(id).next_look = now + wait;
            let d = &self.monsters[&id].duty;
            let (facing, gaze) = (d.facing, d.gaze);
            if self.below(3) == 0 {
                self.turn(id, facing + if gaze < facing { -90.0 } else { 90.0 });
            } else {
                self.glance(id, gaze >= facing);
            }
        }
    }

    /// Returns to its post: at a run from afar, else walking.
    fn go_back(&mut self, id: u32, now: f64) {
        let m = &self.monsters[&id];
        let (cell, home) = (m.cell, m.home);
        // One standing on its post leaves it the cell beside.
        if cell == home || (paces(cell, home) == 1 && self.held(id, home)) {
            let d = self.duty(id);
            (d.roused, d.stuck, d.next_look) = (false, None, now + 3000.0);
            let dir = self.spawns[self.monsters[&id].spawn].dir;
            self.turn(id, front(dir));
            return;
        }
        let stride = if paces(cell, home) > 12 { STRIDE } else { 1.0 };
        if self.go(id, home, stride, now) {
            self.duty(id).stuck = None;
        } else if !self.leap(id, home, Vec2::ZERO, Vec2::ZERO, now) {
            let since = *self.duty(id).stuck.get_or_insert(now);
            if now - since > 10_000.0 && !self.held(id, home) {
                self.move_monster(id, home, Gait::Born);
            }
        }
    }

    /// At its post: mends, looks at who passes, or strolls about its patrol.
    fn idle(&mut self, id: u32, now: f64) {
        let m = &self.monsters[&id];
        let (cell, hp, life) = (m.cell, m.hp, m.life);
        let spawn = &self.spawns[m.spawn];
        let (map, at, spread) = (spawn.map, spawn.at, spawn.spread);
        if hp < life && now >= m.duty.mends {
            let m = self.monster(id);
            m.duty.mends = now + 1000.0;
            m.hp = (hp + life * MEND_SHARE / 100).min(life);
            let hp = m.hp;
            self.tell_monster_watchers(id, Down::MonsterHealed { id, hp });
        }
        if let Some(to) = self.monsters[&id].duty.stroll {
            if cell == to || !self.go(id, to, 1.0, now) {
                let wait = self.between((2500, 8000));
                let d = self.duty(id);
                (d.stroll, d.next_look) = (None, now + wait);
            }
            return;
        }
        if let Some((q, until)) = self.monsters[&id].duty.watches {
            let there = self
                .players
                .get(&q)
                .filter(|p| now < until && p.hero.map == map && !p.dead())
                .map(|p| p.cell())
                .filter(|&at| at != cell && paces(at, cell) <= PASSING + 3);
            let facing = self.monsters[&id].duty.facing;
            match there.map(|at| geo::facing(cell, at)) {
                Some(way) if off(facing, way).abs() <= NECK + 15.0 => self.look(id, way),
                _ => {
                    self.duty(id).watches = None;
                    self.look(id, facing);
                }
            }
            return;
        }
        if now < self.monsters[&id].duty.next_look {
            return;
        }
        let wait = self.between((2500, 7500));
        let d = self.duty(id);
        d.next_look = now + wait;
        let facing = d.facing;
        // After a glance it looks ahead again.
        if d.gaze != facing {
            self.look(id, facing);
            return;
        }
        let passing = self
            .player_blocks
            .near(map, cell, PASSING)
            .filter(|&(q, at)| {
                let p = &self.players[&q];
                at != cell
                    && !p.dead()
                    && now >= p.fight.status.invisible_until
                    && off(facing, geo::facing(cell, at)).abs() <= NECK
            })
            .min_by_key(|&(_, at)| paces(at, cell));
        let roll = self.below(100);
        match passing {
            Some((q, _)) if roll < 60 => {
                let until = now + self.between((2000, 5000));
                self.duty(id).watches = Some((q, until));
                self.say(id, "guard_greet", 8, now);
            }
            _ if roll < 15 => {
                self.tell_monster_watchers(id, Down::MonsterRest(id));
            }
            _ if spread > 0 => {
                let r = 2 * spread as u32 + 1;
                let to =
                    at + IVec2::new(self.below(r) as i32 - spread, self.below(r) as i32 - spread);
                if self.walkable(map, to) {
                    self.duty(id).stroll = Some(to);
                }
            }
            _ if roll < 60 => {
                let left = self.below(2) == 0;
                self.glance(id, left);
            }
            _ => {}
        }
    }

    fn face(&mut self, id: u32, at: IVec2) {
        let cell = self.monsters[&id].cell;
        if at != cell {
            self.turn(id, geo::facing(cell, at));
        }
    }

    /// Turns its head some way to a side.
    fn glance(&mut self, id: u32, left: bool) {
        let way = 25.0 + self.below(40) as f32;
        let facing = self.monsters[&id].duty.facing;
        self.look(id, facing + if left { -way } else { way });
    }

    /// Turns its head toward `facing`.
    fn look(&mut self, id: u32, facing: f32) {
        let d = self.duty(id);
        if d.gaze != facing {
            d.gaze = facing;
            self.tell_monster_watchers(id, Down::MonsterLook { id, facing });
        }
    }

    /// Turns its body, its head ahead.
    pub(super) fn turn(&mut self, id: u32, facing: f32) {
        let d = self.duty(id);
        (d.facing, d.gaze) = (facing, facing);
        self.tell_monster_watchers(id, Down::MonsterTurn { id, facing });
    }

    /// Says one of `key`'s lines, `chance` times in a hundred, unless it just spoke.
    pub(super) fn say(&mut self, id: u32, key: &str, chance: u32, now: f64) {
        let m = &self.monsters[&id];
        if m.hp == 0 || now < m.duty.hushed || self.below(100) >= chance {
            return;
        }
        self.duty(id).hushed = now + HUSH_MS;
        let pick = self.below(1000);
        let key = key.into();
        self.tell_monster_watchers(id, Down::MonsterSay { id, key, pick });
    }
}

/// How long a guard's leap from `from` to `to` takes: as long as a hero's.
fn leap_ms(from: IVec2, to: IVec2) -> f64 {
    let frame = geo::jump_frame_ms(JUMP_FRAME_MS, geo::pixels(from, to));
    f64::from(geo::JUMP_FRAMES * frame).max(JUMP_MS)
}

/// The way from `at` that one at `me` takes to come at it where the others (meaning to stand at
/// `spots`) don't: a third of the way round from them, on its own side; none when alone.
fn flank(me: IVec2, at: IVec2, spots: &[IVec2]) -> Vec2 {
    let others: Vec2 = spots
        .iter()
        .map(|&s| (s - at).as_vec2().normalize_or_zero())
        .sum();
    let Some(others) = others.try_normalize() else {
        return Vec2::ZERO;
    };
    let mine = (me - at).as_vec2().normalize_or_zero();
    // Already on another side, it keeps to it.
    if mine != Vec2::ZERO && mine.dot(others) < -0.2 {
        return mine;
    }
    let turn = |deg: f32| Vec2::from_angle(deg.to_radians()).rotate(others);
    let (a, b) = (turn(120.0), turn(-120.0));
    if a.dot(mine) >= b.dot(mine) { a } else { b }
}

/// Of the `free` cells by `at`, the one where one at `me` strikes from: near it, at most
/// `CROWD` cells farther than the nearest to stand away from where the others mean to.
fn spread(
    me: IVec2,
    at: IVec2,
    free: impl Iterator<Item = IVec2>,
    spots: &[IVec2],
) -> Option<IVec2> {
    const CROWD: f32 = 3.0;
    let score = |c: IVec2| {
        let way = (c - at).as_vec2().normalize_or_zero();
        let crowd: f32 = spots
            .iter()
            .map(|&s| (way.dot((s - at).as_vec2().normalize_or_zero()) + 1.0) / 2.0)
            .sum();
        (c - me).as_vec2().length() + CROWD * crowd
    };
    free.filter(|c| !spots.contains(c))
        .min_by(|&a, &b| score(a).total_cmp(&score(b)))
}

/// Whether a move was a jump.
fn hops(hop: IVec2) -> bool {
    hop.abs().max_element() > 4
}

/// Cells from `a` to `b`, as the crow flies.
fn geo_cells(a: IVec2, b: IVec2) -> f32 {
    (b - a).as_vec2().length()
}

/// The cells to walk from `from` to `to`: straight if it can, else the shortest way round that
/// strays no more than `DETOUR` cells, off the cells others hold.
fn way(map: &Map, from: IVec2, to: IVec2, taken: &Held) -> Option<Vec<IVec2>> {
    let open = |cell, next| map.can_step(cell, next) && taken.lets_by(cell, next);
    let (mut straight, mut cell) = (Vec::new(), from);
    while cell != to {
        let next = cell + (to - cell).signum();
        if !open(cell, next) {
            break;
        }
        straight.push(next);
        cell = next;
    }
    if cell == to {
        return Some(straight);
    }
    if map.region_at(from) != 0 && map.region_at(from) != map.region_at(to) {
        return None;
    }
    let min = from.min(to) - IVec2::splat(DETOUR);
    let max = from.max(to) + IVec2::splat(DETOUR);
    let width = max.x - min.x + 1;
    let height = max.y - min.y + 1;
    let index = |c: IVec2| {
        let c = c - min;
        (c.x >= 0 && c.y >= 0 && c.x < width && c.y < height)
            .then_some((c.y * width + c.x) as usize)
    };
    let size = (width * height) as usize;
    let mut cost: Vec<i32> = vec![0; size];
    let mut came: Vec<Option<IVec2>> = vec![None; size];
    let start = index(from)?;
    cost[start] = 1;
    came[start] = Some(from);
    let mut open_set = BinaryHeap::from([Reverse((paces(from, to), 0, from.x, from.y))]);
    while let Some(Reverse((_, g, x, y))) = open_set.pop() {
        let cell = IVec2::new(x, y);
        if cost[index(cell)?] <= g {
            continue;
        }
        if cell == to {
            let mut back = vec![to];
            while let Some(prev) = came[index(*back.last()?)?].filter(|&p| p != from) {
                back.push(prev);
            }
            back.reverse();
            return Some(back);
        }
        let ng = g + 1;
        for next in NEIGHBORS.map(|d| cell + d) {
            if let Some(i) = index(next)
                && (cost[i] == 0 || ng + 1 < cost[i])
                && open(cell, next)
            {
                cost[i] = ng + 1;
                came[i] = Some(cell);
                open_set.push(Reverse((ng + paces(next, to), ng, next.x, next.y)));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guard_at_ease_leaps_no_quicker_than_a_hero_jumps() {
        let from = IVec2::new(100, 100);
        for to in [
            IVec2::new(104, 100),
            IVec2::new(115, 100),
            IVec2::new(111, 111),
        ] {
            let frame = geo::jump_frame_ms(JUMP_FRAME_MS, geo::pixels(from, to));
            let hero = f64::from(geo::JUMP_FRAMES * frame);
            assert!(leap_ms(from, to) >= hero, "{to}");
        }
        assert!(leap_ms(from, IVec2::new(115, 100)) > leap_ms(from, IVec2::new(104, 100)));
    }

    #[test]
    fn a_hasty_guard_outleaps_a_jumping_hero_and_outruns_a_running_one() {
        let (from, to) = (IVec2::new(100, 100), IVec2::new(115, 100));
        let hero = leap_ms(from, to) + 16.0;
        let guard = leap_ms(from, to) / HASTE + f64::from(HASTY_REST_MS.1);
        // Cells a ms: the hero jumps 16, the guard leaps 15.
        assert!(15.0 / guard > 16.0 / hero, "{guard} vs {hero}");
        const { assert!(RUN_MS / HASTE < 100.0) };
    }

    #[test]
    fn two_guards_take_different_sides_of_their_target() {
        let at = IVec2::new(50, 50);
        let ring = || NEIGHBORS.into_iter().map(move |d| at + d);
        // Both come from the west; the first takes the nearest cell.
        let first = spread(IVec2::new(40, 50), at, ring(), &[]).unwrap();
        assert_eq!(first, at + IVec2::NEG_X);
        let second = spread(IVec2::new(40, 51), at, ring(), &[first]).unwrap();
        assert_ne!(second, first);
        let (a, b) = ((first - at).as_vec2(), (second - at).as_vec2());
        assert!(
            a.normalize().dot(b.normalize()) <= 0.0,
            "{second} is not round the side"
        );
        // Alone, it comes straight in.
        assert_eq!(flank(IVec2::new(40, 50), at, &[]), Vec2::ZERO);
    }

    #[test]
    fn the_second_guard_leaps_in_from_another_side() {
        let at = IVec2::new(50, 50);
        let me = IVec2::new(40, 52);
        let side = flank(me, at, &[at + IVec2::NEG_X]);
        assert!((side.length() - 1.0).abs() < 1e-3);
        assert!(side.dot(Vec2::NEG_X) < -0.4, "{side} lands by the first");
        // One already across stays there.
        let across = flank(IVec2::new(60, 50), at, &[at + IVec2::NEG_X]);
        assert!(across.dot(Vec2::X) > 0.9);
    }
}
