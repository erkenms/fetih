//! Monsters' marked blows: shown on the ground first, then striking whoever stands there.

use data::{Ailment, Area};

use super::*;
use crate::world::{VIEW, far};

/// How many marks may be on one hero at once.
const MOST_MARKS: usize = 2;
/// How long a monster rests after its blow struck.
const REST_MS: f64 = 600.0;
/// How far a boss puts a circle, though it strikes only what is near.
const BOSS_THROWS: i32 = 10;
/// A hero that lands from its jump later than this is not marked: it could not leave the mark
/// in time.
const LANDS_MS: f64 = 350.0;
const AGAIN_MS: f64 = 1000.0;

pub(in crate::world) struct Marked {
    monster: u32,
    kind: &'static data::Monster,
    blow: &'static data::Blow,
    /// Whom it was put for.
    hero: u32,
    pub(in crate::world) map: data::MapId,
    at: Vec2,
    toward: Vec2,
    from: IVec2,
    /// How often it has struck.
    struck: u32,
}

impl World {
    /// Whom monster `id`, going for `hero`, puts its next mark for: a boss any near who struck it,
    /// so that nobody only watches.
    fn marks_whom(&mut self, id: u32, hero: u32, now: f64) -> u32 {
        let m = &self.monsters[&id];
        let near = |f: &u32| {
            self.players.get(f).is_some_and(|p| {
                let seen = p.hurtable(now) && now >= p.fight.status.invisible_until;
                seen && p.hero.map == m.map && far(p.cell(), m.cell) <= BOSS_THROWS
            })
        };
        let all: Vec<u32> = m.foes.iter().copied().filter(near).collect();
        let pick = self.below(all.len() as u32) as usize;
        all.get(pick).copied().unwrap_or(hero)
    }

    /// Monster `id` marks the first of its blows that is ready and would reach `hero`, if any.
    pub(in crate::world) fn marks_blow(&mut self, id: u32, hero: u32, now: f64) -> bool {
        let hero = self.marks_whom(id, hero, now);
        let m = &self.monsters[&id];
        let (kind, map, from) = (m.kind, m.map, m.cell);
        if kind.blows.is_empty() {
            return false;
        }
        let p = &self.players[&hero];
        let to = p.cell();
        if now + LANDS_MS < p.fight.jumped_at {
            return false;
        }
        let marks = self.pending.iter().filter(|(_, what)| {
            matches!(what, Pending::Marked(m) if m.map == map
                && (m.hero == hero && m.struck == 0 && !m.blow.falls && !m.blow.rim
                    || !m.blow.rim && geo::in_area(m.blow.area, m.at, m.toward, to.as_vec2())))
        });
        if marks.count() >= MOST_MARKS {
            return false;
        }
        let toward = (to - from).as_vec2().normalize_or(Vec2::X);
        let ready = kind.blows.iter().zip(&m.blows).position(|(blow, &at)| {
            now >= at
                && !blow.falls
                && !blow.rim
                && match blow.area {
                    Area::Circle { .. } if kind.boss => far(from, to) <= BOSS_THROWS,
                    Area::Circle { .. } => far(from, to) <= kind.reach,
                    area => geo::in_area(area, from.as_vec2(), toward, to.as_vec2()),
                }
        });
        let Some(n) = ready else {
            return false;
        };
        let blow = &kind.blows[n];
        let at = match blow.area {
            // The thief throws its net where its hero will be on the way to it.
            Area::Circle { .. } if kind.thief => {
                to.as_vec2() - toward * (far(from, to) - 1).min(7) as f32
            }
            Area::Circle { .. } => to.as_vec2(),
            _ => from.as_vec2(),
        };
        let strikes = now + f64::from(blow.warn);
        let m = self.monster(id);
        // Below half its life its blows come in pairs: the next follows this one.
        m.pairs = m.hp * 2 < m.life && !m.pairs;
        if m.pairs {
            for at in &mut m.blows {
                *at = at.min(strikes);
            }
        }
        m.blows[n] = now + f64::from(blow.every);
        // Whom a net holds can't dodge, so the next mark waits until that is over.
        if let Some(Ailment::Stun(secs)) = blow.does {
            let free = strikes + f64::from(secs) * 1000.0;
            for at in &mut m.blows {
                *at = at.max(free);
            }
        }
        (m.next_swing, m.next_step) = (strikes + REST_MS, strikes + REST_MS);
        m.fought = Some((hero, now + crate::world::sense::FOUGHT_MS));
        if to != from {
            m.duty.facing = geo::facing(from, to);
        }
        self.puts(id, n, hero, (at, toward), strikes);
        true
    }

    /// Ignites the next stage of a hall's burning rim while its pack fights `hero`.
    pub(in crate::world) fn marks_rim(&mut self, id: u32, hero: u32, now: f64) {
        let m = &self.monsters[&id];
        let (map, kind, hall) = (m.map, m.kind, self.spawns[m.spawn].at);
        let rim_blows: Vec<usize> = kind
            .blows
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.rim.then_some(i))
            .collect();
        if rim_blows.is_empty() {
            return;
        }
        let at = hall.as_vec2();
        let active = self.pending.iter().any(|(_, what)| {
            matches!(what, Pending::Marked(pm) if pm.map == map && pm.blow.rim && pm.at == at)
        });
        if active {
            return;
        }
        let stage = self.rim_stage.entry((map, hall)).or_insert(0);
        let n = rim_blows[(*stage).min(rim_blows.len() - 1)];
        *stage = (*stage + 1).min(rim_blows.len() - 1);
        let strikes = now + f64::from(kind.blows[n].warn);
        self.puts(id, n, hero, (at, Vec2::X), strikes);
    }

    /// Shows blow `n` of monster `id` on the ground, to strike there at `strikes`.
    fn puts(&mut self, id: u32, n: usize, hero: u32, (at, toward): (Vec2, Vec2), strikes: f64) {
        let m = &self.monsters[&id];
        let (kind, map, from) = (m.kind, m.map, m.cell);
        let told = Down::Marked {
            id,
            blow: n,
            at: at.to_array(),
            toward: toward.to_array(),
        };
        if kind.blows[n].rim {
            if let Some(p) = self.players.get(&hero) {
                p.tell(told);
            }
        } else {
            self.tell_ground(map, at, told);
        }
        let marked = Marked {
            monster: id,
            kind,
            blow: &kind.blows[n],
            hero,
            map,
            at,
            toward,
            from,
            struck: 0,
        };
        self.schedule(strikes, Pending::Marked(marked));
    }

    /// Whether any monster on `map` still stands.
    fn any_stands(&self, map: data::MapId) -> bool {
        self.monsters.values().any(|m| m.map == map && m.hp > 0)
    }

    /// Whether any monster from the hall centered at `hall` on `map` still stands.
    fn hall_stands(&self, map: data::MapId, hall: IVec2) -> bool {
        self.monsters
            .values()
            .any(|m| m.map == map && m.hp > 0 && self.spawns[m.spawn].at == hall)
    }

    /// Monster `id` fell: it marks the ground under it, if that is its trick, another of its room
    /// still stands and none burns there yet. With the last of the room all such fires go out.
    pub(super) fn marks_fall(&mut self, id: u32, hero: u32, now: f64) {
        let m = &self.monsters[&id];
        let (map, at, hall) = (m.map, m.cell.as_vec2(), self.spawns[m.spawn].at);
        if !self.hall_stands(map, hall) {
            let hall_at = hall.as_vec2();
            let rim = |what: &Pending| {
                matches!(what, Pending::Marked(pm) if pm.map == map && pm.blow.rim && pm.at == hall_at)
            };
            let out: Vec<_> = self
                .pending
                .extract_if(.., |(_, what)| rim(what))
                .collect();
            for (_, what) in out {
                if let Pending::Marked(pm) = what
                    && let Some(p) = self.players.get(&hero)
                {
                    p.tell(Down::Unmarked(pm.monster));
                }
            }
            self.rim_stage.remove(&(map, hall));
        }
        let fire =
            |what: &Pending| matches!(what, Pending::Marked(m) if m.map == map && m.blow.falls);
        if self.pending.iter().any(|(_, what)| fire(what)) && !self.any_stands(map) {
            let out: Vec<_> = self
                .pending
                .extract_if(.., |(_, what)| fire(what))
                .collect();
            for (_, what) in out {
                if let Pending::Marked(m) = what {
                    self.tell_ground(map, m.at, Down::Unmarked(m.monster));
                }
            }
            return;
        }
        let Some(n) = m.kind.blows.iter().position(|b| b.falls) else {
            return;
        };
        let burns = self.pending.iter().any(|(_, what)| {
            matches!(what, Pending::Marked(m) if m.map == map && m.blow.falls
                && geo::in_area(m.blow.area, m.at, m.toward, at))
        });
        if !burns && self.any_stands(map) {
            let strikes = now + f64::from(m.kind.blows[n].warn);
            self.puts(id, n, hero, (at, Vec2::X), strikes);
        }
    }

    fn tell_ground(&self, map: data::MapId, at: Vec2, told: Down) {
        let near = self.player_blocks.near(map, at.as_ivec2(), VIEW);
        self.tell_heroes(near.map(|(id, _)| id), told);
    }

    /// Calls off the blow monster `id` has marked but not struck.
    pub(in crate::world) fn unmark(&mut self, id: u32) {
        let gone = self.pending.extract_if(
            ..,
            |(_, what)| matches!(what, Pending::Marked(m) if m.monster == id && m.struck == 0 && !m.blow.rim),
        );
        if let Some((_, Pending::Marked(m))) = gone.last() {
            self.tell_ground(m.map, m.at, Down::Unmarked(id));
        }
    }

    pub(super) fn land_marked(&mut self, mut m: Marked, due: f64, now: f64) {
        let dared = match self.monsters.get(&m.monster) {
            Some(monster) => monster.marks.dared,
            None if m.blow.rim => None,
            None => return,
        };
        if m.blow.rim && !self.hall_stands(m.map, m.at.as_ivec2()) {
            return;
        }
        let reach = match m.blow.area {
            Area::Ring { outer, .. } if m.blow.rim => outer + 2,
            _ => VIEW,
        };
        let near = self.player_blocks.near(m.map, m.at.as_ivec2(), reach);
        let inside: Vec<u32> = near
            .filter(|(_, cell)| geo::in_area(m.blow.area, m.at, m.toward, cell.as_vec2()))
            .map(|(id, _)| id)
            .filter(|&id| !m.kind.thief || id == m.hero)
            .collect();
        for id in inside {
            let by = (m.monster, m.kind, m.from, dared);
            if self.monster_strikes(by, id, m.blow.harm, true, now)
                && !self.players[&id].dead()
                && let Some(does) = m.blow.does
            {
                self.ail(id, does, &m, now);
            }
        }
        m.struck += 1;
        if m.struck < m.blow.times {
            self.schedule(due + AGAIN_MS, Pending::Marked(m));
        }
    }

    /// What a marked blow does to hero `id` besides its harm. After it was held or thrown,
    /// nothing holds or throws it for a while.
    fn ail(&mut self, id: u32, does: Ailment, m: &Marked, now: f64) {
        let until = |secs: u32| now + f64::from(secs) * 1000.0;
        let f = &mut self.player(id).fight;
        let steady = now < f.steady_at;
        let clear = now < f.clear_until;
        match does {
            Ailment::Slow(_) | Ailment::Poison { .. } | Ailment::Stun(_) if clear => {}
            Ailment::Slow(secs) => f.status.slowed_until = f.status.slowed_until.max(until(secs)),
            Ailment::Poison { share, times } => {
                let poison = Poison {
                    share,
                    every: 1000.0,
                    next: now + 1000.0,
                    left: times,
                };
                if !f.status.poison.is_some_and(|on| on.beats(&poison)) {
                    (f.status.poison, f.poisoner) = (Some(poison), None);
                }
            }
            _ if steady => {}
            Ailment::Stun(secs) => {
                f.status.stunned_until = until(secs);
                f.steady_at = until(secs) + STEADY_MS;
                self.cancel_pending(id);
            }
            Ailment::Push(cells) | Ailment::Pull(cells) => {
                let cell = self.players[&id].cell();
                let off = cell.as_vec2() - m.at;
                let (way, steps, motion) = if matches!(does, Ailment::Push(_)) {
                    (off.normalize_or(m.toward), cells, Displacement::Blast)
                } else {
                    let most = off.length() as i32 - 1;
                    (-off, cells.min(most), Displacement::Drag)
                };
                if steps <= 0 {
                    return;
                }
                let to = self.walkable_line(m.map, cell, way, steps);
                let to = self.landing(m.map, Target::Hero(id), cell, to).to_array();
                let lasts = f64::from(motion.duration());
                self.player(id).fight.steady_at = now + lasts + STEADY_MS;
                self.throw_hero(id, to, motion, now);
                self.tell_impact(id, 0, None, SkillImpact::Displace { cell: to, motion });
                self.refresh(id);
            }
        }
    }
}
