//! The trojan's daggers: those on the ground, which he springs or flies back to, and the one he
//! leaves in an enemy, which each blow from behind drives deeper until he pulls it out.

use super::*;

/// Hero `by`'s dagger in an enemy.
pub(in crate::world) struct Buried {
    by: u32,
    on: Target,
    level: usize,
    gear: u32,
    depth: u32,
    since: f64,
    until: f64,
}

impl World {
    /// The dagger seen in hero `by`'s hand.
    fn in_hand(&self, by: u32) -> u32 {
        let look = &self.players[&by].look;
        look.right.or(look.left).unwrap_or(0)
    }

    fn dagger(&self, by: u32, fits: impl Fn(&Placed) -> bool) -> Option<usize> {
        (self.placed.iter()).position(|p| p.by == by && leaves_dagger(p.skill) && fits(p))
    }

    /// Where hero `id` lands by its dagger on the ground where it aims.
    pub(super) fn own_dagger(&self, id: u32, aim: Aim, now: f64) -> Option<Aim> {
        let Aim::Ground(at) = aim else { return None };
        let i = self.dagger(id, |p| {
            geo::within(p.at, at.into(), DAGGER_REACH)
                && now + SLACK_MS >= p.since + awaits_ms(p.skill)
        })?;
        let map = self.maps.get(&self.placed[i].map)?.as_ref()?;
        let to = by_dagger(self.placed[i].cell(), at.into(), |c| map.walkable(c));
        Some(Aim::Ground(to.as_vec2().to_array()))
    }

    /// Each hero takes up the daggers of its own that it came to: it can pounce again, and turns
    /// once, cutting all near.
    pub(super) fn take_up(&mut self, now: f64) {
        let near = |p: &Placed| {
            let hero = &self.players[&p.by];
            leaves_dagger(p.skill)
                && now >= p.since + falls_ms(p.skill)
                && now >= hero.fight.jumped_at
                && !hero.dead()
                && (hero.hero.map, hero.room()) == (p.map, p.room)
                && geo::within(hero.cell().as_vec2(), p.at, DAGGER_REACH)
                && self.in_hand(p.by) / 1000 == DAGGER
        };
        let here = self
            .placed
            .iter()
            .filter(|p| self.players.contains_key(&p.by));
        let taken: Vec<u32> = here.filter(|p| near(p)).map(|p| p.id).collect();
        for id in taken {
            let i = self.placed.iter().position(|p| p.id == id).unwrap();
            let Placed {
                by,
                skill: from,
                level,
                ..
            } = self.lift(i, true);
            self.player(by).fight.status.cool(POUNCE, 0.0);
            self.send_me(by);
            let Some(rank) = skill(from).and_then(|s| s.ranks.get(level)) else {
                continue;
            };
            let cell = self.players[&by].cell();
            for on in self.around(by, cell.as_vec2(), TWIRL_REACH, geo::MOST, None, now) {
                let roll = self.blow(by, rank.close_share, on, now);
                let sp = Spell::new(by, SKIPPING_BLADE, level, Aim::Role(on), cell);
                self.schedule_hit(now + TWIRL_CUT_MS, &sp, on, Some(roll));
            }
        }
    }

    /// Hero `by` leaps to its `i`th thing on the ground, a dagger, which waits for it to land.
    fn leap_to(&mut self, by: u32, i: usize, now: f64) {
        self.player(by).fight.jumped_at = now + POUNCE_LANDS_MS;
        self.placed[i].until = self.placed[i].until.max(now + 2.0 * POUNCE_LANDS_MS);
    }

    /// Where Pounce from `cell` lands: at the back of the one it is aimed at, or by the dagger.
    pub(super) fn pounce_way(
        &self,
        cell: IVec2,
        aim: Aim,
    ) -> Option<(IVec2, Option<(IVec2, IVec2)>)> {
        let to = match aim {
            Aim::Role(target) => {
                let at = self.target_cell(target)?;
                let (front, map) = match target {
                    Target::Hero(q) => (self.players[&q].fight.front, self.players[&q].hero.map),
                    Target::Monster(m) => (self.monsters[&m].duty.facing, self.monsters[&m].map),
                };
                let map = self.maps.get(&map)?.as_ref()?;
                back_of(at, front, |c| map.walkable(c))?
            }
            Aim::Ground(at) => Vec2::from_array(at).round().as_ivec2(),
            Aim::Me => return None,
        };
        Some((to, (to != cell).then_some((cell, to))))
    }

    /// Hero `id` landed from its Pounce.
    pub(super) fn pounced(&mut self, id: u32, aim: Aim, now: f64) {
        match aim {
            Aim::Role(Target::Monster(m)) => {
                let m = self.monster(m);
                m.next_swing = m.next_swing.max(now + LEAP_MS + POUNCED_MS);
                self.player(id).fight.jumped_at = now + POUNCE_LANDS_MS;
            }
            Aim::Ground(at) => {
                if let Some(i) = self.dagger(id, |p| geo::within(at.into(), p.at, DAGGER_REACH)) {
                    self.leap_to(id, i, now);
                }
            }
            _ => {}
        }
        // Its client foresaw where, by which way the enemy seemed to face.
        let cell = self.players[&id].hero.cell;
        let step = net::Step::Jump;
        self.players[&id].tell(Down::Moved { id, cell, step });
    }

    /// The dagger `sp` throws skips from the one aimed at to the nearest it hasn't struck, and
    /// falls past the last.
    pub(super) fn skip_blade(&mut self, sp: &Spell, rank: &data::Rank, now: f64) {
        let Aim::Role(first) = sp.aim else { return };
        let share = rank.weapon_share().unwrap_or(100);
        let (mut at, mut from, mut came) = (now + THROW_MS, sp.stood(), sp.stood());
        let (mut met, mut next) = (Vec::new(), Some(first));
        while let Some(target) = next
            && let Some(to) = self.target_cell(target)
        {
            let gear = Some([self.in_hand(sp.by); 2]);
            self.tell_flight(sp, from, target, at - now, gear);
            at += ARROW_MS_PER_PIXEL * f64::from(geo::pixels(from, to));
            let roll = self.blow(sp.by, share, target, now);
            let leg = Spell::new(sp.by, sp.id, sp.level, sp.aim, from);
            self.schedule_hit(at, &leg, target, Some(roll));
            (came, from) = (from, to);
            met.push(target);
            next = None;
            if met.len() <= rank.times as usize {
                let near = self.around(sp.by, to.as_vec2(), rank.range, geo::MOST, None, now);
                next = near.into_iter().find(|t| !met.contains(t));
            }
        }
        let map = self.players[&sp.by].hero.map;
        let end = self.walkable_line(map, from, (from - came).as_vec2(), SKIP_PAST);
        let mut falls = Spell::new(sp.by, sp.id, sp.level, sp.aim, from);
        falls.dest = Some(end);
        self.schedule(at, Pending::Spell(Box::new(falls)));
    }

    /// The dagger thrown by `sp` lies where it fell.
    pub(super) fn dagger_falls(&mut self, sp: &Spell, rank: &data::Rank, now: f64) {
        if let Some(end) = sp.dest {
            let ms = f64::from(rank.step_secs) * 1000.0;
            let (at, what) = (end.as_vec2(), (sp.by, sp.id, sp.level));
            let gear = self.in_hand(sp.by);
            self.place(what, (at, sp.from - at, gear), ms, Some(1), now);
        }
    }

    /// SwallowReturn: hero `sp.by` tosses up a dagger, which falls at its feet, and runs.
    pub(super) fn leave_dagger(&mut self, sp: &Spell, rank: &data::Rank, now: f64) {
        let p = self.player(sp.by);
        let at = p.cell().as_vec2();
        let swift = now + f64::from(rank.step_secs) * 1000.0;
        let share = rank.weapon_share().unwrap_or(100);
        p.fight.status.give_buff(sp.id, share, swift);
        let ms = f64::from(rank.times) * 1000.0;
        let gear = self.in_hand(sp.by);
        self.place(
            (sp.by, sp.id, sp.level),
            (at, Vec2::ZERO, gear),
            ms,
            Some(1),
            now,
        );
        self.send_me(sp.by);
    }

    /// SwallowReturn again: hero `id` is back at its dagger. Whether one lay there.
    pub(super) fn fly_back(&mut self, id: u32, level: usize, now: f64) -> bool {
        let Some(i) = self.dagger(id, |p| p.skill == SWALLOW_RETURN) else {
            return false;
        };
        let fight = &self.players[&id].fight;
        if now + SLACK_MS < fight.next_cast.max(self.placed[i].since + STEP_BACK_MS) {
            return true;
        }
        let cell = self.placed[i].cell();
        let aim = Aim::Ground(cell.as_vec2().to_array());
        let p = self.player(id);
        p.gesture = 0;
        p.fight.chanted(now, STEP, CAST_MS);
        self.tell_watchers(id, cast_told(id, SWALLOW_RETURN, level, aim));
        self.carry(id, cell);
        self.leap_to(id, i, now);
        true
    }

    /// Hero `by` leaves its dagger in `on`.
    pub(super) fn bury(&mut self, by: u32, on: Target, level: usize, now: f64) {
        let Some(rank) = skill(BURIED_BLADE).and_then(|s| s.ranks.get(level)) else {
            return;
        };
        self.buried.retain(|b| b.by != by);
        let gear = self.in_hand(by);
        self.buried.push(Buried {
            by,
            on,
            level,
            gear,
            depth: 1,
            since: now,
            until: now + f64::from(rank.step_secs) * 1000.0,
        });
        self.tell_buried((by, gear), on, 1);
    }

    /// Hero `by` struck `on`: from behind, that drives its dagger deeper.
    pub(super) fn drive_deeper(&mut self, by: u32, on: Target) {
        let most = |b: &Buried| skill(BURIED_BLADE).map_or(0, |s| s.ranks[b.level].times);
        let deeper = |b: &Buried| b.by == by && b.on == on && b.depth <= most(b);
        let Some(i) = self.buried.iter().position(deeper) else {
            return;
        };
        if self.behind(by, on) {
            self.buried[i].depth += 1;
            let b = &self.buried[i];
            self.tell_buried((by, b.gear), on, b.depth);
        }
    }

    /// Hero `id` pulls its dagger out before its time. Whether it had one in an enemy.
    pub(super) fn pull_out(&mut self, id: u32, now: f64) -> bool {
        let Some(i) = self.buried.iter().position(|b| b.by == id) else {
            return false;
        };
        if now + SLACK_MS >= self.buried[i].since + STEP_BACK_MS {
            self.tear(i, now);
        }
        true
    }

    /// The `i`th buried dagger comes out, the worse the deeper it was.
    fn tear(&mut self, i: usize, now: f64) {
        let Buried {
            by,
            on,
            level,
            depth,
            ..
        } = self.buried.swap_remove(i);
        self.tell_buried((by, 0), on, 0);
        let Some(rank) = skill(BURIED_BLADE).and_then(|s| s.ranks.get(level)) else {
            return;
        };
        let share = rank.weapon_share().unwrap_or(100) + (depth - 1) * rank.close_share;
        let roll = self.blow(by, share, on, now);
        let cell = self.players[&by].cell();
        let sp = Spell::new(by, BURIED_BLADE, level, Aim::Role(on), cell);
        self.schedule_hit(now, &sp, on, Some(roll));
    }

    pub(super) fn buried_tick(&mut self, now: f64) {
        let mut i = 0;
        while i < self.buried.len() {
            let (by, on) = (self.buried[i].by, self.buried[i].on);
            let map = |t| match t {
                Target::Hero(q) => self.players.get(&q).map(|p| p.hero.map),
                Target::Monster(m) => self.monsters.get(&m).map(|m| m.map),
            };
            let there = map(on).is_some() && map(on) == map(Target::Hero(by));
            if there && self.alive(Target::Hero(by)) && !self.alive(on) {
                // It falls from the dead.
                let Buried { level, gear, .. } = self.buried.swap_remove(i);
                self.tell_buried((by, 0), on, 0);
                let ms = skill(SKIPPING_BLADE).map_or(0.0, |s| {
                    f64::from(s.ranks[level.min(s.ranks.len() - 1)].step_secs) * 1000.0
                });
                if let Some(at) = self.target_cell(on).map(|c| c.as_vec2()) {
                    let what = (by, SKIPPING_BLADE, level);
                    self.place(what, (at, Vec2::ZERO, gear), ms, Some(1), now);
                }
            } else if !there || !self.alive(Target::Hero(by)) || !self.hostile(by, on, now) {
                self.buried.swap_remove(i);
                if map(on).is_some() {
                    self.tell_buried((by, 0), on, 0);
                }
            } else if now >= self.buried[i].until {
                self.tear(i, now);
            } else {
                i += 1;
            }
        }
    }

    fn tell_buried(&self, (by, gear): (u32, u32), on: Target, depth: u32) {
        let told = Down::Buried {
            by,
            on,
            gear,
            depth,
        };
        match on {
            Target::Hero(id) => self.tell_near(id, told),
            Target::Monster(id) => self.tell_monster_watchers(id, told),
        }
    }
}
