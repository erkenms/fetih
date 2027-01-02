//! What skills leave on the ground: walls, traps, kegs, water, and thrown knives that lie where they fell.

use super::*;
use crate::world::VIEW;

/// How many traps of a hero may lie at once.
const MOST_SNARES: usize = 2;
/// What each further knife does to an enemy that one called back has cut.
const CUT_AGAIN: f64 = 1.0 / 3.0;

pub(in crate::world) struct Placed {
    pub(super) id: u32,
    pub(super) by: u32,
    pub(super) skill: u32,
    pub(super) level: usize,
    pub(super) map: data::MapId,
    pub(super) room: Option<u32>,
    pub(super) at: Vec2,
    toward: Vec2,
    gear: u32,
    /// The place a dagger out of a hand is worn in.
    pub(super) worn_in: Option<Gear>,
    pub(super) since: f64,
    pub(super) until: f64,
    /// When rain on the ground heals next, or fire burns.
    next: f64,
    /// When the hero who leapt to this dagger takes it up.
    pub(super) takes: Option<f64>,
    /// When a keg goes off, once lit.
    lit: Option<f64>,
    hits: u8,
    /// The heroes who were told of it.
    seen: Vec<u32>,
}

impl Placed {
    pub(super) fn cell(&self) -> IVec2 {
        self.at.round().as_ivec2()
    }

    fn told(&self, now: f64) -> Down {
        Down::Placed {
            id: self.id,
            by: self.by,
            skill: self.skill,
            at: self.at.to_array(),
            toward: self.toward.to_array(),
            gear: self.gear,
            age: (now - self.since) as u32,
            hits: self.hits,
        }
    }
}

impl World {
    /// Hero `by`'s skill leaves something at `at` for `ms`, in place of its oldest over `most`.
    pub(super) fn place(
        &mut self,
        (by, skill, level): (u32, u32, usize),
        (at, toward, gear): (Vec2, Vec2, u32),
        ms: f64,
        most: Option<usize>,
        now: f64,
    ) {
        if let Some(most) = most {
            let own = |p: &Placed| p.by == by && p.skill == skill;
            while self.placed.iter().filter(|p| own(p)).count() >= most {
                let oldest = self.placed.iter().position(own).unwrap();
                self.lift(oldest, false);
            }
        }
        let p = &self.players[&by];
        self.next_placed += 1;
        self.placed.push(Placed {
            id: self.next_placed,
            by,
            skill,
            level,
            map: p.hero.map,
            room: p.room(),
            at,
            toward,
            gear,
            worn_in: None,
            since: now,
            until: now + ms,
            next: now,
            takes: None,
            lit: None,
            hits: if skill == POWDER_KEG { KEG_HITS } else { 0 },
            seen: Vec::new(),
        });
        self.show_placed(now);
    }

    /// Takes away the `i`th thing placed.
    pub(super) fn lift(&mut self, i: usize, spent: bool) -> Placed {
        let placed = self.placed.remove(i);
        let now = self.now();
        if leaves_dagger(placed.skill)
            && let Some(p) = self.players.get_mut(&placed.by)
        {
            p.fight.lifted = Some((placed.at, now));
        }
        // In the hand before it is off the ground, for the turn to have its light.
        self.dagger_back(&placed);
        let seen = placed.seen.iter().copied();
        let seen = seen.filter(|id| self.players.contains_key(id));
        self.tell_heroes(
            seen,
            Down::Unplaced {
                id: placed.id,
                spent,
            },
        );
        placed
    }

    /// Tells each hero of what it came to see: a trap that has hidden, only its archer's team sees,
    /// till it shuts.
    fn show_placed(&mut self, now: f64) {
        let mut all = std::mem::take(&mut self.placed);
        for placed in &mut all {
            let team = self.players.get(&placed.by).and_then(|p| p.team);
            let near = self.player_blocks.near(placed.map, placed.cell(), VIEW);
            let sees = near.map(|(id, _)| id).filter(|id| {
                let p = &self.players[id];
                p.room() == placed.room
                    && (placed.skill != SNARE
                        || now < placed.since + SNARE_HIDES_MS
                        || *id == placed.by
                        || team.is_some() && p.team == team)
            });
            let sees: Vec<u32> = sees.collect();
            let new = sees.iter().filter(|id| !placed.seen.contains(id));
            self.tell_heroes(new.copied(), placed.told(now));
            let left = placed.seen.iter().filter(|id| !sees.contains(id));
            let left = left.filter(|id| self.players.contains_key(id));
            let id = placed.id;
            self.tell_heroes(left.copied(), Down::Unplaced { id, spent: false });
            placed.seen = sees;
        }
        self.placed = all;
    }

    /// The client of hero `id` is new: it is told of all of it again.
    pub(in crate::world) fn forget_placed(&mut self, id: u32) {
        for placed in &mut self.placed {
            placed.seen.retain(|&q| q != id);
        }
    }

    /// Shows the `i`th thing placed to all near it.
    fn reveal(&mut self, i: usize, now: f64) {
        let placed = &self.placed[i];
        let near = self.player_blocks.near(placed.map, placed.cell(), VIEW);
        let new: Vec<u32> = near
            .map(|(id, _)| id)
            .filter(|id| self.players[id].room() == placed.room && !placed.seen.contains(id))
            .collect();
        self.tell_heroes(new.iter().copied(), placed.told(now));
        self.placed[i].seen.extend(new);
    }

    /// Springs traps, and lets go what is past its time or whose hero left.
    pub(super) fn placed_tick(&mut self, now: f64) {
        if self.placed.is_empty() {
            return;
        }
        self.take_up(now);
        let mut i = 0;
        while i < self.placed.len() {
            let placed = &self.placed[i];
            let hero = self.players.get(&placed.by);
            if (placed.skill != POWDER_KEG && now >= placed.until)
                || hero.is_none_or(|p| p.dead() || p.hero.map != placed.map)
            {
                self.lift(i, false);
            } else {
                if now >= placed.until && placed.lit.is_none() {
                    self.begin_chain(placed.by);
                    self.placed[i].lit = Some(now);
                }
                i += 1;
            }
        }
        self.burn_kegs(now);
        let mut sprung = Vec::new();
        for placed in &self.placed {
            if placed.skill == SNARE && now >= placed.since + SNARE_OPENS_MS {
                let near = geo::on_spot(self.hostiles(placed.by, now), placed.at, SNARE_REACH);
                let walks = |t: &Target| match t {
                    Target::Hero(q) => !self.players[q].fight.status.flying(now),
                    Target::Monster(_) => true,
                };
                sprung.extend(near.into_iter().find(walks).map(|t| (placed.id, t)));
            }
        }
        for (id, target) in sprung {
            let i = self.placed.iter().position(|p| p.id == id).unwrap();
            self.reveal(i, now);
            let placed = self.lift(i, true);
            let sp = Self::spell_of(&placed);
            self.schedule_hit(now, &sp, target, None);
        }
        self.burn_walls(now);
        self.rain(now);
        self.show_placed(now);
    }

    /// What `placed` does where it lies.
    fn spell_of(placed: &Placed) -> Spell {
        let aim = Aim::Ground(placed.at.to_array());
        Spell::new(placed.by, placed.skill, placed.level, aim, placed.at)
    }

    /// `sp` sets down its trap or keg, or raises its wall.
    pub(super) fn set_down(&mut self, sp: &Spell, s: &data::Skill, rank: &data::Rank, now: f64) {
        let Some(aim) = self.aim_point(sp.by, sp.aim) else {
            return;
        };
        let what = (sp.by, sp.id, sp.level);
        if s.sort == WALL {
            let toward = (aim - sp.from).normalize_or_zero();
            let at = sp.from + toward * WALL_AHEAD;
            let ms = f64::from(rank.step_secs) * 1000.0;
            self.place(what, (at, toward, 0), ms, Some(1), now);
        } else {
            let ms = f64::from(rank.times) * 1000.0;
            let map = self.players[&sp.by].hero.map;
            let Some(at) = (self.map(map)).map(|m| set_at(sp.from, aim, |c| m.walkable(c))) else {
                return;
            };
            if sp.id == FIRE_WALL {
                let (at, way) = fire_wall(sp.from, at, rank.range);
                return self.place(what, (at, way, 0), ms, Some(1), now);
            }
            let most = (sp.id != POWDER_KEG).then_some(MOST_SNARES);
            self.place(what, (at, Vec2::ZERO, 0), ms, most, now);
        }
    }

    /// Tide `sp` leaves its way wet, as far as it carries them it meets.
    pub(super) fn leave_water(&mut self, sp: &Spell, rank: &data::Rank, now: f64) {
        let (Some(land), Some(p)) = (sp.dest, self.players.get(&sp.by)) else {
            return;
        };
        let (map, way) = (p.hero.map, land - sp.from);
        let end = self.walkable_line(map, land, way, TIDE_PUSH as f32);
        let ms = f64::from(rank.times) * 1000.0;
        let what = (sp.by, TIDE, sp.level);
        self.place(what, (sp.from, end - sp.from, 0), ms, Some(1), now);
    }

    /// Fire strikes who stands in it.
    fn burn_walls(&mut self, now: f64) {
        let mut burning = Vec::new();
        for fire in &mut self.placed {
            if fire.skill == FIRE_WALL && now >= fire.next {
                fire.next += 1000.0;
                burning.push((Self::spell_of(fire), fire.at, fire.toward));
            }
        }
        for (sp, at, way) in burning {
            for (target, _) in self.in_line(sp.by, at, at + way, way.length(), FIRE_WIDTH, now) {
                self.schedule_hit(now, &sp, target, None);
            }
        }
    }

    /// Heals who stands in rain of their own team's.
    fn rain(&mut self, now: f64) {
        let mut healed = Vec::new();
        for rain in &mut self.placed {
            if rain.skill != HEALING_RAIN || now < rain.next {
                continue;
            }
            rain.next += 1000.0;
            let Some(rank) = skill(HEALING_RAIN).and_then(|s| s.ranks.get(rain.level)) else {
                continue;
            };
            let Some(by) = self.players.get(&rain.by) else {
                continue;
            };
            let (team, heal) = (by.team, by.stats().magic(rank.power));
            for (&id, p) in &self.players {
                let ours = id == rain.by || team.is_some() && p.team == team;
                if ours
                    && !p.dead()
                    && (p.hero.map, p.room()) == (rain.map, rain.room)
                    && geo::within(p.at, rain.at, rank.range)
                {
                    healed.push((rain.by, id, heal));
                }
            }
        }
        for (by, id, heal) in healed {
            self.impact_hero(by, id, None, SkillImpact::Heal(heal), now);
        }
    }

    /// Whether `target` stands in water of hero `by` or its team.
    fn wet(&self, by: u32, target: Target, now: f64) -> bool {
        let (Some(p), Some(at)) = (self.players.get(&by), self.target_spot(target)) else {
            return false;
        };
        !self.flies(target, now)
            && self.placed.iter().any(|water| {
                let team = self.players.get(&water.by).and_then(|p| p.team);
                wets(water.skill)
                    && (water.by == by || team.is_some() && team == p.team)
                    && (water.map, water.room) == (p.hero.map, p.room())
                    && skill(water.skill).is_some_and(|s| {
                        let way = water.toward;
                        let along = (at - water.at).dot(way) / way.length_squared().max(1.0);
                        let near = water.at + way * along.clamp(0.0, 1.0);
                        geo::within(at, near, s.ranks[water.level].range)
                    })
            })
    }

    /// Hero `by`'s Thunder of `damage` on `target` goes on through the water it stands in, to
    /// heroes with `on_hero`.
    pub(super) fn conduct(&mut self, by: u32, target: Target, damage: u32, on_hero: u32, now: f64) {
        let Some(at) = self
            .target_spot(target)
            .filter(|_| self.wet(by, target, now))
        else {
            return;
        };
        let near = self.around(by, at, CONDUCT_CELLS, geo::MOST, Some(target), now);
        let [damage, on_hero] = [damage, on_hero].map(|d| flames::share_of(d, CONDUCT_SHARE));
        for next in near {
            let damage = match next {
                Target::Hero(_) => on_hero,
                Target::Monster(_) => damage,
            };
            if self.wet(by, next, now) {
                self.echo(by, next, LIGHTNING, damage, now);
            }
        }
    }

    /// Whether a wall stops what comes to hero `id` from `by` at `from`; if so it is told.
    pub(super) fn walled(&self, by: Target, from: Vec2, id: u32) -> bool {
        let p = &self.players[&id];
        let to = p.at;
        if self.placed.is_empty() || (from - to).abs().max_element() <= WALL_PAST as f32 {
            return false;
        }
        let stopped = self.placed.iter().any(|wall| {
            let friend = match by {
                Target::Hero(q) => {
                    let team = |id| self.players.get(&id).and_then(|p| p.team);
                    q == wall.by || team(q).is_some() && team(q) == team(wall.by)
                }
                Target::Monster(_) => false,
            };
            wall.skill == SHIELD_WALL
                && !friend
                && (wall.map, wall.room) == (p.hero.map, p.room())
                && walled(wall.at, wall.toward, from, to)
        });
        if stopped {
            self.tell_near(id, Down::Blocked { id });
        }
        stopped
    }

    /// The knife hero `by` threw falls at `at`, for one who can call it back.
    pub(super) fn drop_knife(&mut self, by: u32, at: Vec2, now: f64) {
        let Some(p) = self.players.get(&by) else {
            return;
        };
        if let Some((level, _, rank)) = p.known(RECALL)
            && let Some(knife) = p.worn().knife()
        {
            let (ms, most) = (f64::from(rank.step_secs) * 1000.0, rank.times as usize);
            let what = (at, Vec2::ZERO, knife);
            self.place((by, RECALL, level), what, ms, Some(most), now);
        }
    }

    pub(super) fn has_knives(&self, by: u32) -> bool {
        (self.placed.iter()).any(|p| p.by == by && p.skill == RECALL)
    }

    /// Hero `by`'s knives fly back to it, cutting whom they meet.
    pub(super) fn call_knives(&mut self, sp: &Spell, now: f64) {
        let by = sp.by;
        let to = self.players[&by].at;
        let mut again = Spell::new(by, sp.id, sp.level, sp.aim, sp.from);
        again.swing_scale = CUT_AGAIN;
        let mut cut = Vec::new();
        let mut i = 0;
        while i < self.placed.len() {
            if self.placed[i].by != by || self.placed[i].skill != RECALL {
                i += 1;
                continue;
            }
            let knife = self.lift(i, true);
            let from = knife.at;
            self.tell_flight(sp, from, Target::Hero(by), 0.0, Some([knife.gear; 2]));
            let long = knife.at.distance(to);
            let flight = ARROW_MS_PER_PIXEL * f64::from(geo::pixels(from, to));
            for (target, along) in self.in_line(by, knife.at, to, long, STEP_REACH, now) {
                let part = f64::from(along / long).min(1.0);
                let first = !cut.contains(&target);
                if first {
                    cut.push(target);
                }
                let sp = if first { sp } else { &again };
                self.schedule_hit(now + flight * part, sp, target, None);
            }
        }
    }

    /// Hero `by`'s shot or bomb lands at `centre`: its kegs within `reach` go off, and then those
    /// whose blasts touch theirs. Returns whether any did.
    pub(super) fn light_kegs(&mut self, by: u32, centre: Vec2, reach: i32, now: f64) -> bool {
        self.begin_chain(by);
        let lit = self.light_near(by, centre, reach, now);
        self.burn_kegs(now);
        lit
    }

    fn begin_chain(&mut self, by: u32) {
        let own = |p: &&Placed| p.by == by && p.skill == POWDER_KEG;
        if !self.placed.iter().filter(own).any(|p| p.lit.is_some()) {
            self.player(by).fight.blasted.clear();
        }
    }

    /// Lights hero `by`'s kegs within `reach` of `centre`, to go off at `at`.
    fn light_near(&mut self, by: u32, centre: Vec2, reach: i32, at: f64) -> bool {
        let mut any = false;
        for keg in self.placed.iter_mut().filter(|p| {
            p.by == by
                && p.skill == POWDER_KEG
                && p.lit.is_none()
                && geo::within(p.at, centre, reach)
        }) {
            keg.lit = Some(at);
            any = true;
        }
        any
    }

    /// Lit kegs go off when it is their turn. A chain of them strikes each enemy once.
    fn burn_kegs(&mut self, now: f64) {
        while let Some(i) = (self.placed.iter()).position(|p| p.lit.is_some_and(|at| now >= at)) {
            let keg = self.lift(i, true);
            let sp = Self::spell_of(&keg);
            let range = skill(POWDER_KEG).map_or(0, |s| s.ranks[keg.level].range);
            for target in self.around(keg.by, keg.at, range, geo::MOST, None, now) {
                let blasted = &mut self.player(keg.by).fight.blasted;
                if !blasted.contains(&target) {
                    blasted.push(target);
                    self.schedule_hit(now, &sp, target, None);
                }
            }
            self.light_near(keg.by, keg.at, 2 * range, now + FUSE_MS);
            self.player(keg.by).fight.status.cool(EAGLE_EYE, 0.0);
        }
    }

    fn can_break_keg(&self, by: u32, keg: &Placed, now: f64) -> bool {
        !keg.map.get().peaceful && self.pk_allows(by, keg.by, now)
    }

    pub(in crate::world) fn attack_keg(&mut self, by: u32, id: u32, action: u32, from: net::Point) {
        let Some(keg) = self
            .placed
            .iter()
            .find(|p| p.id == id && p.skill == POWDER_KEG && p.seen.contains(&by))
        else {
            return;
        };
        if keg.by != by && !self.can_break_keg(by, keg, self.now()) {
            return;
        }
        self.swing(by, Target::Hero(keg.by), action, from, Some((id, keg.at)));
    }

    pub(super) fn hit_keg(&mut self, by: u32, id: u32, reach: i32, now: f64) {
        let Some(i) = self
            .placed
            .iter()
            .position(|p| p.id == id && p.skill == POWDER_KEG)
        else {
            return;
        };
        let keg = &self.placed[i];
        let Some(p) = self.players.get(&by) else {
            return;
        };
        if p.dead()
            || p.hero.map != keg.map
            || p.room() != keg.room
            || !geo::within(keg.at, p.at, reach)
        {
            return;
        }
        if keg.by == by {
            self.light_kegs(by, keg.at, KEG_REACH, now);
        } else if self.can_break_keg(by, keg, now) {
            let hits = keg.hits - 1;
            self.tell_heroes(keg.seen.iter().copied(), Down::KegHit { id, hits });
            if hits == 0 {
                self.lift(i, false);
            } else {
                self.placed[i].hits = hits;
            }
        }
    }

    /// Hero `by`'s keg nearest to `at`, if Gale Bomb throws an enemy there towards it.
    pub(super) fn keg_near(&self, by: u32, at: Vec2) -> Option<Vec2> {
        let kegs = (self.placed.iter()).filter(|p| p.by == by && p.skill == POWDER_KEG);
        kegs.map(|p| p.at)
            .filter(|&keg| geo::within(keg, at, KEG_PULL))
            .min_by(|a, b| a.distance_squared(at).total_cmp(&b.distance_squared(at)))
    }

    /// Whether one of hero `by`'s kegs stands where it aims.
    pub(super) fn aims_at_keg(&self, by: u32, aim: Aim) -> bool {
        let Aim::Ground(at) = aim else { return false };
        (self.placed.iter())
            .any(|p| p.by == by && p.skill == POWDER_KEG && geo::within(p.at, at.into(), KEG_REACH))
    }
}
