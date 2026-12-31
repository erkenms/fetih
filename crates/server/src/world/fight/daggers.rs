//! The trojan's daggers: those on the ground, which he springs or flies back to, and the one he
//! leaves in an enemy, who bleeds from it. Those on the ground are out of his hands.

use super::*;

/// How long after a dagger is gone a leap to it, sent before its hero knew, still counts.
const LATE_MS: f64 = 400.0;
/// The longest a thrown one flies before it lies on the ground.
const FLIES_MS: f64 = 5000.0;

/// Hero `by`'s magic dagger in an enemy, which drains it of `bite` life a second until `until`. It has
/// `owed` of a point to take yet since `then`.
pub(in crate::world) struct Buried {
    by: u32,
    on: Target,
    bite: u32,
    owed: f64,
    then: f64,
    until: f64,
}

/// The turn hero `by` makes as it takes up the dagger of a skill, since when, where it was last,
/// and whom it cut.
pub(in crate::world) struct Twirl {
    pub by: u32,
    skill: (u32, usize),
    since: f64,
    was: Vec2,
    met: Vec<Target>,
}

/// Where `hero` is, on its way too when it jumps or pounces.
fn spot(hero: &Player, now: f64) -> Vec2 {
    let cell = hero.cell();
    if let Some((from, to, since)) = hero.fight.leap
        && to == cell
        && now < since + LEAP_MS
    {
        return from
            .as_vec2()
            .lerp(to.as_vec2(), ((now - since) / LEAP_MS) as f32);
    }
    match hero.jump.filter(|&(_, to, ..)| to == cell) {
        Some((from, to, air, until)) => {
            let left = ((until - crate::world::AIR_SLACK_MS - now) / air).clamp(0.0, 1.0) as f32;
            to.as_vec2().lerp(from.as_vec2(), left)
        }
        None => cell.as_vec2(),
    }
}

impl World {
    /// The dagger worn in `place` is out of hero `by`'s hands until then, or back in them if 0.
    fn hand_keeps(&mut self, by: u32, place: Gear, until: f64) {
        let Some(p) = self.players.get_mut(&by) else {
            return;
        };
        p.fight.status.away_until[usize::from(place == Gear::Left)] = until;
        p.refit();
        self.refresh_look(by);
        self.send_me(by);
    }

    /// The dagger hero `by` throws next: the place it is worn in, and its look.
    fn next_dagger(&self, by: u32) -> Option<(Gear, u32)> {
        let p = &self.players[&by];
        let (hand, place) = p.worn().next_dagger()?;
        let shown = match hand {
            Gear::Left => p.look.left,
            _ => p.look.right,
        };
        let gear = shown.or(p.worn().worn(place))?;
        Some((place, gear))
    }

    /// How long hero `id` waits from blow to blow, and how much harder each is for it.
    fn swing_timing_of(&self, id: u32, now: f64) -> (f64, f64) {
        let p = &self.players[&id];
        swing_timing(p.gifts().swing_scale(), p.fight.status.hasted(now))
    }

    /// `dagger` out of a hand lies on the ground for `ms`, then is back in it.
    fn lay_dagger(
        &mut self,
        what: (u32, u32, usize),
        (at, toward, dagger): (Vec2, Vec2, (Gear, u32)),
        ms: f64,
        now: f64,
    ) {
        let (place, gear) = dagger;
        self.place(what, (at, toward, gear), ms, Some(1), now);
        self.placed.last_mut().unwrap().worn_in = Some(place);
        self.hand_keeps(what.0, place, now + ms + SLACK_MS);
    }

    /// The dagger taken off the ground is in its hero's hand again.
    pub(super) fn dagger_back(&mut self, placed: &Placed) {
        if let Some(place) = placed.worn_in {
            self.hand_keeps(placed.by, place, 0.0);
        }
    }

    /// A blow as strong as if the daggers worn in `back` were in hero `by`'s hands already.
    fn blow_with(
        &mut self,
        back: &[Gear],
        (by, share, target): (u32, u32, Target),
        now: f64,
    ) -> Roll {
        let p = self.player(by);
        let away = p.fight.status.away_until;
        for &place in back {
            p.fight.status.away_until[usize::from(place == Gear::Left)] = 0.0;
        }
        if away == p.fight.status.away_until {
            return self.blow(by, share, target, now);
        }
        p.refit();
        let roll = self.blow(by, share, target, now);
        let p = self.player(by);
        p.fight.status.away_until = away;
        p.refit();
        roll
    }

    fn dagger(&self, by: u32, fits: impl Fn(&Placed) -> bool) -> Option<usize> {
        (self.placed.iter()).position(|p| p.by == by && leaves_dagger(p.skill) && fits(p))
    }

    /// Where hero `id` lands by its dagger on the ground where it aims.
    pub(super) fn own_dagger(&self, id: u32, aim: Aim, now: f64) -> Option<Aim> {
        let Aim::Ground(at) = aim else { return None };
        let near = |dagger: Vec2| geo::within(dagger, at.into(), DAGGER_REACH);
        let lies = self.dagger(id, |p| {
            near(p.at) && now + SLACK_MS >= p.since + awaits_ms(p.skill)
        });
        let p = &self.players[&id];
        let dagger = match lies {
            Some(i) => self.placed[i].at,
            None => {
                (p.fight
                    .lifted
                    .filter(|&(at, gone)| near(at) && now < gone + LATE_MS))?
                .0
            }
        };
        let map = self.maps.get(&p.hero.map)?.as_ref()?;
        let to = by_dagger(dagger.round().as_ivec2(), at.into(), |c| map.walkable(c));
        Some(Aim::Ground(to.as_vec2().to_array()))
    }

    /// Each hero takes up the daggers of its own that it came to: it can pounce again, and turns
    /// once, cutting all near.
    pub(in crate::world) fn take_up(&mut self, now: f64) {
        let near = |p: &Placed| {
            let hero = &self.players[&p.by];
            let there = match p.takes {
                Some(at) => now >= at,
                None => {
                    now >= p.since + falls_ms(p.skill)
                        && now >= hero.fight.jumped_at
                        && geo::within(hero.cell().as_vec2(), p.at, DAGGER_REACH)
                }
            };
            leaves_dagger(p.skill)
                && there
                && !hero.dead()
                && (hero.hero.map, hero.room()) == (p.map, p.room)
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
            let twirl = Twirl {
                by,
                skill: (from, level),
                since: now,
                was: spot(&self.players[&by], now),
                met: Vec::new(),
            };
            self.twirl(twirl, now, now);
        }
    }

    /// The blades of `twirl` go along with its hero, and cut each they meet once.
    pub(super) fn twirl(&mut self, mut twirl: Twirl, due: f64, now: f64) {
        let (by, (from, level)) = (twirl.by, twirl.skill);
        let Some(hero) = self.players.get(&by).filter(|p| !p.dead()) else {
            return;
        };
        let Some(rank) = skill(from).and_then(|s| s.ranks.get(level)) else {
            return;
        };
        let (cell, is) = (hero.cell(), spot(hero, now));
        let was = twirl.was;
        let meets = |at: Vec2| geo::way(was, is).any(|hero| geo::within(at, hero, TWIRL_REACH));
        let met: Vec<Target> = self
            .hostiles(by, now)
            .filter(|&(on, a, b)| !twirl.met.contains(&on) && geo::way(a, b).any(meets))
            .map(|(on, ..)| on)
            .collect();
        for on in met {
            let roll = self.blow(by, rank.close_share, on, now);
            let sp = Spell::new(by, SKIPPING_BLADE, level, Aim::Role(on), cell);
            self.schedule_hit(now.max(twirl.since + TWIRL_CUT_MS), &sp, on, Some(roll));
            twirl.met.push(on);
        }
        twirl.was = is;
        if due + BLADE_FRAME_MS < twirl.since + TWIRL_MS {
            self.schedule(due + BLADE_FRAME_MS, Pending::Twirl(twirl));
        }
    }

    /// Skill `skill_id` of hero `id` came to nothing: if its client leapt already, it is put back.
    pub(super) fn stays(&mut self, id: u32, skill_id: u32) {
        if stabs_back(skill_id) {
            self.players[&id].put_back();
            self.send_me(id);
        }
    }

    /// Hero `by` jumps: it takes up the daggers it lands at as it lands, even if it is off again
    /// at once.
    pub(in crate::world) fn jump_to_daggers(&mut self, by: u32) {
        let hero = &self.players[&by];
        let (lands, at) = (hero.fight.jumped_at, hero.cell().as_vec2());
        let mut any = false;
        for p in &mut self.placed {
            if p.by == by
                && leaves_dagger(p.skill)
                && p.takes.is_none()
                && lands >= p.since + falls_ms(p.skill)
                && geo::within(at, p.at, DAGGER_REACH)
            {
                (p.takes, any) = (Some(lands), true);
            }
        }
        if any {
            self.schedule(lands, Pending::Takes { by });
        }
    }

    /// Hero `by` broke off its jump, and does not land where it was to.
    pub(in crate::world) fn leave_daggers(&mut self, by: u32) {
        for p in self.placed.iter_mut().filter(|p| p.by == by) {
            p.takes = None;
        }
    }

    /// Hero `by` leaps to its `i`th thing on the ground, a dagger, which waits for it to land.
    fn leap_to(&mut self, by: u32, i: usize, now: f64) {
        self.player(by).fight.jumped_at = now + POUNCE_LANDS_MS;
        self.placed[i].until = self.placed[i].until.max(now + 2.0 * POUNCE_LANDS_MS);
        self.placed[i].takes = Some(now + POUNCE_LANDS_MS);
        self.schedule(now + POUNCE_LANDS_MS, Pending::Takes { by });
    }

    /// The Pounce `sp` takes up in the air each dagger it flies over, as it passes. Returns the
    /// places those are worn in.
    fn catch_daggers(&mut self, sp: &Spell, now: f64) -> Vec<Gear> {
        let Some(to) = sp.dest.filter(|_| sp.id == POUNCE) else {
            return Vec::new();
        };
        self.player(sp.by).fight.leap = Some((sp.stood(), to, now));
        let (from, way) = (sp.stood().as_vec2(), (to - sp.stood()).as_vec2());
        let (mut caught, mut dues) = (Vec::new(), Vec::new());
        for p in &mut self.placed {
            if p.by != sp.by || !leaves_dagger(p.skill) || p.takes.is_some() {
                continue;
            }
            let along = (p.at - from).dot(way) / way.length_squared().max(1.0);
            let along = along.clamp(0.0, 1.0);
            let due = now + LEAP_MS * f64::from(along);
            if geo::within(from + way * along, p.at, DAGGER_REACH)
                && due >= p.since + falls_ms(p.skill)
            {
                (p.takes, p.until) = (Some(due), p.until.max(due + LEAP_MS));
                caught.extend(p.worn_in);
                dues.push(due);
            }
        }
        for due in dues {
            self.schedule(due, Pending::Takes { by: sp.by });
        }
        caught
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

    /// The leap of `sp`, Pounce or BuriedBlade, lands, and its blow is settled: a plain one, or
    /// the stab of `share`.
    pub(super) fn pounced(&mut self, sp: Spell, share: u32, now: f64) {
        let id = sp.by;
        match sp.aim {
            Aim::Role(target) => {
                if let Target::Monster(m) = target {
                    let m = self.monster(m);
                    m.next_swing = m.next_swing.max(now + LEAP_MS + POUNCED_MS);
                }
                let caught = self.catch_daggers(&sp, now);
                let roll = if sp.id == BURIED_BLADE {
                    // The magic dagger's, as strong with his own out of his hands as in them.
                    self.blow_with(&[Gear::Right, Gear::Left], (id, share, target), now)
                } else {
                    let (gap, scale) = self.swing_timing_of(id, now);
                    let f = &mut self.player(id).fight;
                    f.next_swing = f.next_swing.max(now + POUNCE_LANDS_MS + gap);
                    let mut roll = self.blow_with(&caught, (id, 100, target), now);
                    roll.damage = scaled(roll.damage, scale);
                    roll
                };
                self.player(id).fight.jumped_at = now + POUNCE_LANDS_MS;
                self.schedule_hit(now + STAB_LANDS_MS, &sp, target, Some(roll));
            }
            Aim::Ground(at) => {
                if let Some(i) = self.dagger(id, |p| geo::within(at.into(), p.at, DAGGER_REACH)) {
                    self.leap_to(id, i, now);
                    self.catch_daggers(&sp, now);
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
        let Some(dagger) = self.next_dagger(sp.by) else {
            return;
        };
        let share = rank.weapon_share().unwrap_or(100);
        let (mut at, mut from, mut came) = (now + THROW_MS, sp.stood(), sp.stood());
        let (mut met, mut next) = (Vec::new(), Some(first));
        while let Some(target) = next
            && let Some(to) = self.target_cell(target)
        {
            let gear = Some([dagger.1; 2]);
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
        self.hand_keeps(sp.by, dagger.0, now + FLIES_MS);
        let map = self.players[&sp.by].hero.map;
        let end = self.walkable_line(map, from, (from - came).as_vec2(), SKIP_PAST);
        let mut falls = Spell::new(sp.by, sp.id, sp.level, sp.aim, from);
        (falls.dest, falls.dagger) = (Some(end), Some(dagger));
        self.schedule(at, Pending::Spell(Box::new(falls)));
    }

    /// The dagger thrown by `sp` lies where it fell.
    pub(super) fn dagger_falls(&mut self, sp: &Spell, rank: &data::Rank, now: f64) {
        if let (Some(end), Some(dagger)) = (sp.dest, sp.dagger) {
            let ms = f64::from(rank.step_secs) * 1000.0;
            let (at, what) = (end.as_vec2(), (sp.by, sp.id, sp.level));
            self.lay_dagger(what, (at, sp.from - at, dagger), ms, now);
        }
    }

    /// SwallowReturn: hero `sp.by` tosses up a dagger, which falls at its feet, and runs.
    pub(super) fn leave_dagger(&mut self, sp: &Spell, rank: &data::Rank, now: f64) {
        let Some(dagger) = self.next_dagger(sp.by) else {
            return;
        };
        let p = self.player(sp.by);
        let at = p.cell().as_vec2();
        let share = rank.weapon_share().unwrap_or(100);
        p.fight.status.give_buff(sp.id, share, now + SWIFT_MS);
        let ms = f64::from(rank.times) * 1000.0;
        let what = (sp.by, sp.id, sp.level);
        self.lay_dagger(what, (at, Vec2::ZERO, dagger), ms, now);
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

    /// Hero `by` leaves a magic dagger in `on`, whom it drains each second of as much as this blow of `damage`.
    pub(super) fn bury(&mut self, by: u32, on: Target, level: usize, damage: u32, now: f64) {
        let Some(rank) = skill(BURIED_BLADE).and_then(|s| s.ranks.get(level)) else {
            return;
        };
        let until = now + f64::from(rank.step_secs) * 1000.0;
        let bite = match on {
            Target::Monster(m) if self.monsters[&m].kind.thief => return,
            Target::Monster(m) => {
                let m = &self.monsters[&m];
                let defense = rules::edge::left(m.kind.defense, m.marks.sundered, now);
                mitigate(damage, defense)
            }
            Target::Hero(q) => {
                let q = self.player(q);
                if now < q.fight.clear_until {
                    return;
                }
                let st = &mut q.fight.status;
                st.bleeding_until = st.bleeding_until.max(until);
                st.wound(BURIED_WOUND, until, now);
                q.fight.wounded = st.wounded(now);
                mitigate(damage, q.stats().defense)
            }
        };
        self.buried.retain(|b| b.by != by);
        self.buried.push(Buried {
            by,
            on,
            bite,
            owed: 0.0,
            then: now,
            until,
        });
        self.tell_buried(by, on, true);
    }

    pub(super) fn buried_tick(&mut self, now: f64) {
        for mut b in std::mem::take(&mut self.buried) {
            let (by, on) = (b.by, b.on);
            let map = |t| match t {
                Target::Hero(q) => self.players.get(&q).map(|p| p.hero.map),
                Target::Monster(m) => self.monsters.get(&m).map(|m| m.map),
            };
            if map(on).is_none() {
                continue;
            }
            let there = map(on) == map(Target::Hero(by));
            let cleansed = matches!(on, Target::Hero(q)
                if now.min(b.until - 1.0) >= self.players[&q].fight.status.bleeding_until);
            if !there || !self.alive(on) || cleansed {
                self.tell_buried(by, on, false);
                continue;
            }
            b.owed += f64::from(b.bite) * (now.min(b.until) - b.then) / 1000.0;
            b.then = now;
            let bite = b.owed as u32;
            b.owed -= f64::from(bite);
            match on {
                _ if bite == 0 => {}
                Target::Hero(q) => self.take_harm(q, Target::Hero(by), bite, Harm::Drain, now),
                Target::Monster(m) => self.hurt_monster(by, m, bite, None, Harm::Drain, false),
            }
            if now >= b.until {
                self.tell_buried(by, on, false);
            } else {
                self.buried.push(b);
            }
        }
    }

    fn tell_buried(&self, by: u32, on: Target, stuck: bool) {
        let told = Down::Buried { by, on, stuck };
        match on {
            Target::Hero(id) => self.tell_near(id, told),
            Target::Monster(id) => self.tell_monster_watchers(id, told),
        }
    }
}
