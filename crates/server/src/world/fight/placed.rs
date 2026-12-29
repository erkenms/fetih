//! What skills leave on the ground: walls, traps, kegs, water, and thrown knives that lie where they fell.

use super::*;
use crate::world::{VIEW, far};

/// How many traps and kegs of a hero may lie at once.
const MOST_SET: usize = 2;
/// A trap opens this long after it is set.
const SNARE_OPENS_MS: f64 = 500.0;
/// What each further knife does to an enemy that one called back has cut.
const CUT_AGAIN: f64 = 1.0 / 3.0;
/// The keg's fuse once lit.
const FUSE_MS: f64 = 120.0;

pub(in crate::world) struct Placed {
    id: u32,
    by: u32,
    skill: u32,
    level: usize,
    map: data::MapId,
    room: Option<u32>,
    at: Vec2,
    toward: Vec2,
    gear: u32,
    since: f64,
    until: f64,
    /// When rain on the ground heals next.
    heals: f64,
    /// The heroes who were told of it.
    seen: Vec<u32>,
}

impl Placed {
    fn cell(&self) -> IVec2 {
        self.at.round().as_ivec2()
    }
}

impl World {
    /// Hero `by`'s skill leaves something at `at` for `ms`, in place of its oldest over `most`.
    fn place(
        &mut self,
        (by, skill, level): (u32, u32, usize),
        (at, toward, gear): (Vec2, Vec2, u32),
        ms: f64,
        most: usize,
        now: f64,
    ) {
        let own = |p: &Placed| p.by == by && p.skill == skill;
        while self.placed.iter().filter(|p| own(p)).count() >= most {
            let oldest = self.placed.iter().position(own).unwrap();
            self.lift(oldest, false);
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
            since: now,
            until: now + ms,
            heals: now,
            seen: Vec::new(),
        });
        self.show_placed();
    }

    /// Takes away the `i`th thing placed.
    fn lift(&mut self, i: usize, spent: bool) -> Placed {
        let placed = self.placed.remove(i);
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

    /// Tells each hero of what it came to see: a trap only its archer's team sees.
    fn show_placed(&mut self) {
        let mut all = std::mem::take(&mut self.placed);
        for placed in &mut all {
            let team = self.players.get(&placed.by).and_then(|p| p.team);
            let near = self.player_blocks.near(placed.map, placed.cell(), VIEW);
            let sees = near.map(|(id, _)| id).filter(|id| {
                let p = &self.players[id];
                p.room() == placed.room
                    && (placed.skill != SNARE
                        || *id == placed.by
                        || team.is_some() && p.team == team)
            });
            let sees: Vec<u32> = sees.collect();
            let new = sees.iter().filter(|id| !placed.seen.contains(id));
            let told = Down::Placed {
                id: placed.id,
                by: placed.by,
                skill: placed.skill,
                cell: placed.cell().to_array(),
                toward: placed.toward.to_array(),
                gear: placed.gear,
            };
            self.tell_heroes(new.copied(), told);
            let left = placed.seen.iter().filter(|id| !sees.contains(id));
            let left = left.filter(|id| self.players.contains_key(id));
            let id = placed.id;
            self.tell_heroes(left.copied(), Down::Unplaced { id, spent: false });
            placed.seen = sees;
        }
        self.placed = all;
    }

    /// Springs traps, and lets go what is past its time or whose hero left.
    pub(super) fn placed_tick(&mut self, now: f64) {
        if self.placed.is_empty() {
            return;
        }
        let mut i = 0;
        while i < self.placed.len() {
            let placed = &self.placed[i];
            let hero = self.players.get(&placed.by);
            if now >= placed.until || hero.is_none_or(|p| p.dead() || p.hero.map != placed.map) {
                self.lift(i, false);
            } else {
                i += 1;
            }
        }
        let mut sprung = Vec::new();
        for placed in &self.placed {
            if placed.skill == SNARE && now >= placed.since + SNARE_OPENS_MS {
                let reach = skill(SNARE).map_or(0, |s| s.ranks[placed.level].range);
                let near = self.around(placed.by, placed.at, reach, geo::MOST, None, now);
                let walks = |t: &Target| match t {
                    Target::Hero(q) => !self.players[q].fight.status.flying(now),
                    Target::Monster(_) => true,
                };
                sprung.extend(near.into_iter().find(walks).map(|t| (placed.id, t)));
            }
        }
        for (id, target) in sprung {
            let i = self.placed.iter().position(|p| p.id == id).unwrap();
            let placed = self.lift(i, true);
            let sp = Self::spell_of(&placed);
            self.schedule_hit(now, &sp, target, None);
        }
        self.rain(now);
        self.show_placed();
    }

    /// What `placed` does where it lies.
    fn spell_of(placed: &Placed) -> Spell {
        let aim = Aim::Ground(placed.at.to_array());
        Spell::new(placed.by, placed.skill, placed.level, aim, placed.cell())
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
            self.place(what, (at, toward, 0), ms, 1, now);
        } else {
            let ms = f64::from(rank.times) * 1000.0;
            let map = self.players[&sp.by].hero.map;
            let Some(at) = (self.map(map)).map(|m| set_at(sp.from, aim, |c| m.walkable(c))) else {
                return;
            };
            self.place(what, (at, Vec2::ZERO, 0), ms, MOST_SET, now);
        }
    }

    /// Tide `sp` leaves its way wet, as far as it carries them it meets.
    pub(super) fn leave_water(&mut self, sp: &Spell, rank: &data::Rank, now: f64) {
        let (Some(land), Some(p)) = (sp.dest, self.players.get(&sp.by)) else {
            return;
        };
        let (map, way) = (p.hero.map, land.as_vec2() - sp.from);
        let end = self.walkable_line(map, land, way, TIDE_PUSH).as_vec2();
        let ms = f64::from(rank.times) * 1000.0;
        let what = (sp.by, TIDE, sp.level);
        self.place(what, (sp.from, end - sp.from, 0), ms, 1, now);
    }

    /// Heals who stands in rain of their own team's.
    fn rain(&mut self, now: f64) {
        let mut healed = Vec::new();
        for rain in &mut self.placed {
            if rain.skill != HEALING_RAIN || now < rain.heals {
                continue;
            }
            rain.heals += 1000.0;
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
                    && geo::within(p.cell().as_vec2(), rain.at, rank.range)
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
        let (Some(p), Some(cell)) = (self.players.get(&by), self.target_cell(target)) else {
            return false;
        };
        !self.flies(target, now)
            && self.placed.iter().any(|water| {
                let team = self.players.get(&water.by).and_then(|p| p.team);
                wets(water.skill)
                    && (water.by == by || team.is_some() && team == p.team)
                    && (water.map, water.room) == (p.hero.map, p.room())
                    && skill(water.skill).is_some_and(|s| {
                        let (cell, way) = (cell.as_vec2(), water.toward);
                        let along = (cell - water.at).dot(way) / way.length_squared().max(1.0);
                        let at = water.at + way * along.clamp(0.0, 1.0);
                        geo::within(cell, at, s.ranks[water.level].range)
                    })
            })
    }

    /// Hero `by`'s Thunder of `damage` on `target` goes on through the water it stands in, to
    /// heroes with `on_hero`.
    pub(super) fn conduct(&mut self, by: u32, target: Target, damage: u32, on_hero: u32, now: f64) {
        let Some(at) = self
            .target_cell(target)
            .filter(|_| self.wet(by, target, now))
        else {
            return;
        };
        let near = self.around(
            by,
            at.as_vec2(),
            CONDUCT_CELLS,
            geo::MOST,
            Some(target),
            now,
        );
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
    pub(super) fn walled(&self, by: Target, from: IVec2, id: u32) -> bool {
        let p = &self.players[&id];
        let to = p.cell();
        if self.placed.is_empty() || far(from, to) <= WALL_PAST {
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
                && walled(wall.at, wall.toward, from.as_vec2(), to.as_vec2())
        });
        if stopped {
            self.tell_near(id, Down::Blocked { id });
        }
        stopped
    }

    /// The knife hero `by` threw falls at `cell`, for one who can call it back.
    pub(super) fn drop_knife(&mut self, by: u32, cell: IVec2, now: f64) {
        let Some(p) = self.players.get(&by) else {
            return;
        };
        if let Some((level, _, rank)) = p.known(RECALL)
            && let Some(knife) = p.worn().knife()
        {
            let (ms, most) = (f64::from(rank.step_secs) * 1000.0, rank.times as usize);
            let what = (cell.as_vec2(), Vec2::ZERO, knife);
            self.place((by, RECALL, level), what, ms, most, now);
        }
    }

    pub(super) fn has_knives(&self, by: u32) -> bool {
        (self.placed.iter()).any(|p| p.by == by && p.skill == RECALL)
    }

    /// Hero `by`'s knives fly back to it, cutting whom they meet.
    pub(super) fn call_knives(&mut self, sp: &Spell, now: f64) {
        let by = sp.by;
        let to = self.players[&by].cell();
        let mut again = Spell::new(by, sp.id, sp.level, sp.aim, sp.stood());
        again.swing_scale = CUT_AGAIN;
        let mut cut = Vec::new();
        let mut i = 0;
        while i < self.placed.len() {
            if self.placed[i].by != by || self.placed[i].skill != RECALL {
                i += 1;
                continue;
            }
            let knife = self.lift(i, true);
            let from = knife.cell();
            self.tell_flight(sp, from, Target::Hero(by), 0.0, Some([knife.gear; 2]));
            let long = knife.at.distance(to.as_vec2());
            let flight = ARROW_MS_PER_PIXEL * f64::from(geo::pixels(from, to));
            for (target, along) in self.in_line(by, knife.at, to.as_vec2(), long, STEP_REACH, now) {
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

    /// Hero `by`'s shot or bomb lands at `centre`: its kegs within `reach` go off, and those near
    /// them. Returns whether any did.
    pub(super) fn light_kegs(&mut self, by: u32, centre: Vec2, reach: i32, now: f64) -> bool {
        let (mut lit, mut at) = (vec![(centre, reach)], now);
        let mut any = false;
        while let Some((centre, reach)) = lit.pop() {
            while let Some(i) = self.placed.iter().position(|p| {
                p.by == by && p.skill == POWDER_KEG && geo::within(p.at, centre, reach)
            }) {
                let keg = self.lift(i, true);
                let sp = Self::spell_of(&keg);
                let range = skill(POWDER_KEG).map_or(0, |s| s.ranks[keg.level].range);
                for target in self.around(by, keg.at, range, geo::MOST, None, now) {
                    self.schedule_hit(at, &sp, target, None);
                }
                lit.push((keg.at, range));
                at += FUSE_MS;
                any = true;
            }
        }
        any
    }

    /// Hero `by`'s keg nearest to `cell`, if Gale Bomb throws an enemy there towards it.
    pub(super) fn keg_near(&self, by: u32, cell: IVec2) -> Option<IVec2> {
        let kegs = (self.placed.iter()).filter(|p| p.by == by && p.skill == POWDER_KEG);
        let cells = kegs.map(|p| p.at.round().as_ivec2());
        cells
            .filter(|&at| paces(at, cell) <= KEG_PULL)
            .min_by_key(|at| at.distance_squared(cell))
    }

    /// Whether one of hero `by`'s kegs stands where it aims.
    pub(super) fn aims_at_keg(&self, by: u32, aim: Aim) -> bool {
        let Aim::Ground(at) = aim else { return false };
        (self.placed.iter())
            .any(|p| p.by == by && p.skill == POWDER_KEG && geo::within(p.at, at.into(), KEG_REACH))
    }
}
