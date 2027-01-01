//! What spells and blows leave on a hero: its buffs and ailments, what it
//! may not cast yet. The server keeps it; the client is sent it to show. Times are in the
//! keeper's milliseconds; `shifted` moves them to another clock.

use crate::edge::Broken;
use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::skill::*;

/// How much longer a slowed hero's or monster's steps take.
pub const SLOW_STEP: f64 = 1.6;

/// A poison takes `share` percent of the life left every `every` ms, `left` more times, but
/// never the last point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Poison {
    pub share: u32,
    pub every: f64,
    pub next: f64,
    pub left: u32,
}

impl Poison {
    /// When it bites last.
    pub fn until(&self) -> f64 {
        self.next + f64::from(self.left.saturating_sub(1)) * self.every
    }

    /// Whether it takes more a second than `other`, which then doesn't replace it.
    pub fn beats(&self, other: &Self) -> bool {
        f64::from(self.share) / self.every > f64::from(other.share) / other.every
    }

    /// What it takes of `hp` if it bites by `now`.
    pub fn tick(poison: &mut Option<Self>, hp: u32, now: f64) -> Option<u32> {
        if hp == 0 || poison.as_ref().is_some_and(|p| p.left == 0) {
            *poison = None;
            return None;
        }
        let p = poison.as_mut().filter(|p| now >= p.next)?;
        p.next += p.every;
        p.left -= 1;
        let share = p.share;
        if p.left == 0 {
            *poison = None;
        }
        (hp > 1)
            .then(|| (u64::from(hp) * u64::from(share) / 100).clamp(1, u64::from(hp - 1)) as u32)
    }
}

/// A skill that lasts, and its hero's one such.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ult {
    pub id: u32,
    pub start: f64,
    pub until: f64,
}

/// A share in percent, until when.
pub type Timed = Option<(u32, f64)>;

/// The most Lucky Time a hero stores.
pub const MOST_LUCK_MS: f64 = 2.0 * 60.0 * 60.0 * 1000.0;

/// Lucky Time (`CHero::ProcessLuck`): praying stores three times what passes, standing by one
/// who prays as much as passes, and otherwise it runs out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Luck {
    stored: f64,
    at: f64,
    pace: f64,
}

impl Luck {
    const PRAYS: f64 = 3.0;
    const NEAR: f64 = 1.0;
    const SPENDS: f64 = -1.0;

    pub fn new(stored: f64, now: f64) -> Self {
        Self {
            stored,
            at: now,
            pace: Self::SPENDS,
        }
    }

    pub fn left(&self, now: f64) -> f64 {
        (self.stored + self.pace * (now - self.at)).clamp(0.0, MOST_LUCK_MS)
    }

    pub fn on(&self, now: f64) -> bool {
        self.left(now) > 0.0
    }

    pub fn prays(&self) -> bool {
        self.pace == Self::PRAYS
    }

    pub fn near(&self) -> bool {
        self.pace == Self::NEAR
    }

    pub fn turn(&mut self, prays: bool, near: bool, now: f64) {
        let pace = match (prays, near) {
            (true, _) => Self::PRAYS,
            (_, true) => Self::NEAR,
            _ => Self::SPENDS,
        };
        if pace != self.pace {
            *self = Self {
                stored: self.left(now),
                at: now,
                pace,
            };
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    /// What its blows do more (Superman, Oblivion).
    pub strength: Timed,
    pub ult: Option<Ult>,
    /// Every such skill on it, by magic type, and until when: a new `ult` ends none of them.
    pub lasting: Vec<(u32, f64)>,
    /// Weapon family of the active ultimate.
    pub epic: Option<u32>,
    /// Until when the daggers thrown out of its right and left hand are away, 0 for in hand.
    pub away_until: [f64; 2],
    /// Whom it was challenged by, how much less it hurts everybody, in percent, and until when.
    pub dared: Option<(u32, u32, f64)>,
    /// What `skill::buffs` left on it: the skill, its share in percent, until when.
    pub buffs: Vec<(u32, u32, f64)>,
    /// Where Shadow Step left its shadow, there while its buff is on.
    pub shadow: Option<(data::MapId, [f32; 2])>,
    pub shield_block: Timed,
    pub poison: Option<Poison>,
    pub no_potion_until: f64,
    pub invisible_until: f64,
    pub fatal_strike_until: f64,
    pub oblivion_until: f64,
    pub fly_until: f64,
    pub vortex_until: f64,
    pub haste_until: f64,
    pub haste_scale: f32,
    pub flurry_until: f64,
    /// A blow's stun holds it, and its slow slows its steps, until then.
    pub stunned_until: f64,
    pub slowed_until: f64,
    /// It can't attack until then (Earthquake).
    pub disarmed_until: f64,
    /// Its defense and its magic defense, broken (`edge`).
    pub sundered: Broken,
    pub unwarded: Broken,
    /// It is healed so many percent less, until when.
    pub wounded: (u32, f64),
    /// It bleeds until then.
    pub bleeding_until: f64,
    /// Soul Shackle holds its ghost until then.
    pub shackled_until: f64,
    /// None can hurt it until then, newly risen.
    pub protected_until: f64,
    /// Azure Shield takes this much more damage, until when.
    pub barrier: Timed,
    /// Whether that is its own Azure Shield, and no friend's.
    pub barrier_own: bool,
    pub luck: Luck,
    /// Mounted on the equipped steed, and its current vigor (`MountMovePoint`).
    pub mounted: bool,
    pub vigor: u32,
    /// Whether it is too winded to charge (`gear::winded`).
    pub winded: bool,
    /// Its pistol's rounds.
    pub cylinder: crate::gear::Cylinder,
    /// Its plain blows since its last three in a row.
    pub tripled: u32,
    /// When each skill may be cast again, by magic type.
    pub cooldowns: Vec<(u32, f64)>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            strength: None,
            ult: None,
            lasting: Vec::new(),
            epic: None,
            away_until: [0.0; 2],
            dared: None,
            buffs: Vec::new(),
            shadow: None,
            shield_block: None,
            poison: None,
            no_potion_until: 0.0,
            invisible_until: 0.0,
            fatal_strike_until: 0.0,
            oblivion_until: 0.0,
            fly_until: 0.0,
            vortex_until: 0.0,
            haste_until: 0.0,
            haste_scale: 1.0,
            flurry_until: 0.0,
            stunned_until: 0.0,
            slowed_until: 0.0,
            disarmed_until: 0.0,
            bleeding_until: 0.0,
            sundered: (0, 0.0),
            unwarded: (0, 0.0),
            wounded: (0, 0.0),
            cylinder: Default::default(),
            tripled: 0,
            shackled_until: 0.0,
            protected_until: 0.0,
            barrier: None,
            barrier_own: false,
            luck: Luck::new(0.0, 0.0),
            mounted: false,
            vigor: crate::gear::BASE_VIGOR,
            winded: false,
            cooldowns: Vec::new(),
        }
    }
}

fn on(t: Timed, now: f64) -> Option<u32> {
    t.filter(|&(_, until)| now < until).map(|(share, _)| share)
}

/// How much less one so `dared` hurts everybody, in percent.
pub fn tamed(dared: Option<(u32, u32, f64)>, _id: u32, now: f64) -> u32 {
    dared
        .filter(|&(.., until)| now < until)
        .map_or(0, |(_, share, _)| share)
}

impl Status {
    /// Strikes a plain blow. Whether it is the one in three that TripleAttack and Windstorm
    /// make three, and Fatal Spin a wheel.
    pub fn triples(&mut self) -> bool {
        self.tripled = (self.tripled + 1) % crate::skill::TRIPLE_EVERY;
        self.tripled == 0
    }

    /// The same, its times moved by `by` ms: what's left of each, from another clock's now.
    pub fn shifted(&self, by: f64) -> Self {
        let t = |t: f64| if t == 0.0 { 0.0 } else { t + by };
        let timed = |x: Timed| x.map(|(share, until)| (share, until + by));
        let each = |x: &[(u32, f64)]| x.iter().map(|&(id, until)| (id, until + by)).collect();
        Self {
            strength: timed(self.strength),
            ult: self.ult.map(|x| Ult {
                start: x.start + by,
                until: x.until + by,
                ..x
            }),
            lasting: each(&self.lasting),
            epic: self.epic,
            away_until: self.away_until.map(t),
            dared: (self.dared).map(|(who, share, until)| (who, share, until + by)),
            buffs: (self.buffs.iter())
                .map(|&(id, share, until)| (id, share, until + by))
                .collect(),
            shadow: self.shadow,
            shield_block: timed(self.shield_block),
            poison: self.poison.map(|p| Poison {
                next: p.next + by,
                ..p
            }),
            no_potion_until: t(self.no_potion_until),
            invisible_until: t(self.invisible_until),
            fatal_strike_until: t(self.fatal_strike_until),
            oblivion_until: t(self.oblivion_until),
            fly_until: t(self.fly_until),
            vortex_until: t(self.vortex_until),
            haste_until: t(self.haste_until),
            haste_scale: self.haste_scale,
            flurry_until: t(self.flurry_until),
            stunned_until: t(self.stunned_until),
            slowed_until: t(self.slowed_until),
            disarmed_until: t(self.disarmed_until),
            bleeding_until: t(self.bleeding_until),
            sundered: (self.sundered.0, t(self.sundered.1)),
            unwarded: (self.unwarded.0, t(self.unwarded.1)),
            wounded: (self.wounded.0, t(self.wounded.1)),
            cylinder: self.cylinder.shifted(by),
            tripled: self.tripled,
            shackled_until: t(self.shackled_until),
            protected_until: t(self.protected_until),
            barrier: timed(self.barrier),
            barrier_own: self.barrier_own,
            luck: Luck {
                at: self.luck.at + by,
                ..self.luck
            },
            mounted: self.mounted,
            vigor: self.vigor,
            winded: self.winded,
            cooldowns: each(&self.cooldowns),
        }
    }

    pub fn flying(&self, now: f64) -> bool {
        now < self.fly_until
    }

    pub fn vortex(&self, now: f64) -> bool {
        now < self.vortex_until
    }

    pub fn hasted(&self, now: f64) -> bool {
        now < self.haste_until
    }

    pub fn cooldown(&self, id: u32) -> f64 {
        self.cooldowns
            .iter()
            .find(|&&(skill, _)| skill == id)
            .map_or(0.0, |&(_, until)| until)
    }

    pub fn cool(&mut self, id: u32, until: f64) {
        self.cooldowns.retain(|&(skill, _)| skill != id);
        if until > 0.0 {
            self.cooldowns.push((id, until));
        }
    }

    /// Cooldowns and lasting skills past are let go.
    pub fn forget_past(&mut self, now: f64) {
        self.cooldowns.retain(|&(_, until)| now < until);
        self.lasting.retain(|&(_, until)| now < until);
        self.buffs.retain(|&(.., until)| now < until);
    }

    pub fn buff(&self, id: u32, now: f64) -> Option<u32> {
        let mut on = self.buffs.iter().filter(|b| b.0 == id && now < b.2);
        on.next().map(|b| b.1)
    }

    /// Where the shadow is that it can step back to, in cells of its map.
    pub fn shadow(&self, now: f64) -> Option<(data::MapId, Vec2)> {
        self.buff(SHADOW_STEP, now)?;
        self.shadow.map(|(map, at)| (map, Vec2::from_array(at)))
    }

    pub fn drop_buff(&mut self, id: u32) {
        self.buffs.retain(|b| b.0 != id);
    }

    pub fn drop_shadow(&mut self) {
        self.drop_buff(SHADOW_STEP);
        self.shadow = None;
    }

    /// Skill `id` leaves its buff.
    pub fn give_buff(&mut self, id: u32, share: u32, until: f64) {
        self.buffs.retain(|b| b.0 != id);
        self.buffs.push((id, share, until));
    }

    /// How much less a challenge makes it hurt hero `id`, in percent.
    pub fn tamed(&self, id: u32, now: f64) -> u32 {
        tamed(self.dared, id, now)
    }

    /// What Roar makes of its blows and spells, in percent.
    pub fn might(&self, now: f64) -> u32 {
        self.buff(ROAR, now).unwrap_or(100)
    }

    pub fn shackled(&self, now: f64) -> bool {
        now < self.shackled_until
    }

    /// Skill `ult.id` goes on.
    pub fn turn_on(&mut self, ult: Ult) {
        self.lasting.retain(|&(id, _)| id != ult.id);
        self.lasting.push((ult.id, ult.until));
        self.ult = Some(ult);
    }

    /// Skill `id` goes off before its time.
    pub fn turn_off(&mut self, id: u32) {
        self.lasting.retain(|&(on, _)| on != id);
        self.ult.take_if(|ult| ult.id == id);
    }

    /// Ends what the hero's own skills left on it: one was unlearned.
    pub fn unlearn(&mut self, now: f64) {
        *self = Self {
            strength: None,
            buffs: Vec::new(),
            ult: None,
            lasting: Vec::new(),
            epic: None,
            shadow: None,
            shield_block: None,
            invisible_until: 0.0,
            fatal_strike_until: 0.0,
            oblivion_until: 0.0,
            fly_until: self.fly_until.min(now),
            vortex_until: 0.0,
            haste_until: 0.0,
            flurry_until: 0.0,
            ..std::mem::take(self)
        };
    }

    pub fn away(&self) -> [bool; 2] {
        self.away_until.map(|until| until != 0.0)
    }

    pub fn strength(&self, now: f64) -> Option<u32> {
        on(self.strength, now)
    }

    pub fn shield_block(&self, now: f64) -> Option<u32> {
        on(self.shield_block, now)
    }

    pub fn stunned(&self, now: f64) -> bool {
        now < self.stunned_until
    }

    /// Whether something keeps it from striking and casting.
    pub fn held(&self, now: f64) -> bool {
        self.stunned(now) || now < self.disarmed_until
    }

    /// Heals `percent` less until then, unless it already heals still less.
    pub fn wound(&mut self, percent: u32, until: f64, now: f64) {
        if self.wounded(now) <= percent {
            self.wounded = (percent, until);
        }
    }

    pub fn wounded(&self, now: f64) -> u32 {
        if now < self.wounded.1 {
            self.wounded.0
        } else {
            0
        }
    }

    pub fn barrier(&self, now: f64) -> Option<u32> {
        on(self.barrier, now)
    }

    /// Raises a barrier of `power`, its `own` or another's, unless what is left of one takes
    /// more.
    pub fn shield(&mut self, power: u32, until: f64, own: bool, now: f64) {
        if self.barrier(now).is_none_or(|left| left <= power) {
            self.barrier = Some((power, until));
            self.barrier_own = own;
        }
    }

    /// Its own Azure Shield is at most what the skill gives now, `None` once unlearned.
    pub fn lower_shield(&mut self, most: Timed) {
        if self.barrier_own {
            self.barrier = (self.barrier.zip(most))
                .map(|((left, until), (power, end))| (left.min(power), until.min(end)));
        }
    }

    /// What of a blow of `damage` its barrier lets through.
    pub fn absorb(&mut self, damage: u32, now: f64) -> u32 {
        let Some((left, until)) = self.barrier.filter(|&(_, until)| now < until) else {
            return damage;
        };
        self.barrier = (left > damage).then(|| (left - damage, until));
        damage.saturating_sub(left)
    }

    /// What its slow and SwallowReturn make of its steps' speed.
    pub fn pace(&self, now: f64) -> f64 {
        let swift = self.buffs.iter().find(|b| b.0 == SWALLOW_RETURN);
        let swift = swift.map_or(1.0, |&(_, share, until)| {
            let left = ((until - now) / SWIFT_MS).clamp(0.0, 1.0);
            1.0 + (f64::from(share) / 100.0 - 1.0) * left
        });
        let slow = if now < self.slowed_until {
            SLOW_STEP
        } else {
            1.0
        };
        swift / slow
    }

    /// Clears all that ails it (Serenity, AzureShield).
    pub fn cleanse(&mut self) {
        self.poison = None;
        (self.stunned_until, self.slowed_until, self.disarmed_until) = (0.0, 0.0, 0.0);
        self.bleeding_until = 0.0;
        (self.sundered, self.unwarded, self.wounded) = Default::default();
        self.no_potion_until = 0.0;
        self.dared = None;
    }

    /// What a death or a new profession leaves: all but vigor and Lucky Time gone.
    pub fn reset(&mut self) {
        *self = Self {
            vigor: self.vigor,
            luck: self.luck,
            away_until: self.away_until,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poison_tick_never_kills_and_terminates() {
        let mut rng = crate::Rng::new(0x3001);
        for _ in 0..500 {
            let share = rng.range(0, 200) as u32;
            let every = rng.range(100, 5000) as f64;
            let left = rng.range(0, 20) as u32;
            let initial_hp = rng.range(0, 10_000) as u32;
            let mut hp = initial_hp;
            let mut slot = Some(Poison {
                share,
                every,
                next: 1000.0,
                left,
            });
            let mut now = 1000.0;
            let mut ticks = 0;
            while slot.is_some() {
                if let Some(dmg) = Poison::tick(&mut slot, hp, now) {
                    assert!(initial_hp >= 2);
                    assert!(dmg >= 1 && dmg < hp);
                    hp -= dmg;
                    ticks += 1;
                }
                now += every;
                assert!(ticks <= left + 1);
            }
            if initial_hp >= 1 {
                assert!(hp >= 1, "poison must never kill the last HP");
            }
            assert!(ticks <= left);
        }
    }

    #[test]
    fn luck_is_stored_by_prayer_shared_by_those_near_and_runs_out() {
        let mut luck = Luck::new(0.0, 0.0);
        assert!(!luck.on(5000.0));
        luck.turn(true, true, 5000.0);
        assert_eq!(luck.left(15_000.0), 30_000.0);
        luck.turn(false, true, 15_000.0);
        assert_eq!(luck.left(25_000.0), 40_000.0);
        luck.turn(false, false, 25_000.0);
        assert!(luck.on(64_000.0) && !luck.on(65_000.0));
        luck.turn(true, false, 70_000.0);
        assert_eq!(luck.left(1e9), MOST_LUCK_MS);
    }

    #[test]
    fn a_barrier_takes_damage_until_it_breaks_or_ends() {
        let mut st = Status {
            barrier: Some((100, 1000.0)),
            ..Status::default()
        };
        assert_eq!((st.absorb(60, 0.0), st.barrier(0.0)), (0, Some(40)));
        assert_eq!((st.absorb(60, 0.0), st.barrier(0.0)), (20, None));
        st.barrier = Some((100, 1000.0));
        assert_eq!(st.absorb(60, 1000.0), 60);
    }

    #[test]
    fn status_shift_is_clock_equivariant_and_reversible() {
        let mut rng = crate::Rng::new(0x3002);
        let t = |r: &mut crate::Rng| {
            if r.usize(3) == 0 {
                0.0
            } else {
                r.range(10_000, 50_000) as f64
            }
        };
        for _ in 0..300 {
            let st = Status {
                vigor: rng.range(0, 3000) as u32,
                ult: (rng.usize(2) == 0).then(|| Ult {
                    id: crate::skill::SUPERMAN,
                    start: 0.0,
                    until: t(&mut rng).max(1.0),
                }),
                fly_until: t(&mut rng),
                vortex_until: t(&mut rng),
                haste_until: t(&mut rng),
                haste_scale: 1.5,
                fatal_strike_until: t(&mut rng),
                oblivion_until: t(&mut rng),
                strength: (rng.usize(2) == 0)
                    .then(|| (rng.range(1, 200) as u32, t(&mut rng).max(1.0))),
                shield_block: (rng.usize(2) == 0)
                    .then(|| (rng.range(1, 100) as u32, t(&mut rng).max(1.0))),
                no_potion_until: t(&mut rng),
                mounted: rng.usize(2) == 0,
                poison: (rng.usize(2) == 0).then(|| Poison {
                    share: 10,
                    every: 1000.0,
                    next: t(&mut rng).max(1.0),
                    left: 3,
                }),
                cooldowns: vec![(1000, t(&mut rng).max(1.0)), (1002, t(&mut rng).max(1.0))],
                ..Status::default()
            };
            let now = rng.range(10_000, 60_000) as f64;
            let shift = rng.range(-5_000, 5_000) as f64;
            let shifted = st.shifted(shift);
            let now2 = now + shift;

            assert_eq!(st.flying(now), shifted.flying(now2));
            assert_eq!(st.vortex(now), shifted.vortex(now2));
            assert_eq!(st.hasted(now), shifted.hasted(now2));
            assert_eq!(st.strength(now), shifted.strength(now2));
            assert_eq!(st.shield_block(now), shifted.shield_block(now2));

            let back = shifted.shifted(-shift);
            assert_eq!(back.fly_until == 0.0, st.fly_until == 0.0);
            assert!((back.fly_until - st.fly_until).abs() < 1e-6);
        }

        // An Ult shifted by -server_now has start == 0.0 on the activation tick and must
        // still land on client_now when shifted onto the client clock.
        let server_now = 12_345.0;
        let client_now = 67_890.0;
        let st = Status {
            ult: Some(Ult {
                id: crate::skill::SUPERMAN,
                start: server_now,
                until: server_now + 60_000.0,
            }),
            ..Status::default()
        };
        let wire = st.shifted(-server_now);
        let on_client = wire.shifted(client_now);
        let ax = on_client.ult.unwrap();
        assert!((ax.start - client_now).abs() < 1e-6);
        assert!((ax.until - (client_now + 60_000.0)).abs() < 1e-6);
    }

    #[test]
    fn status_cooldown_cleanse_reset_invariants() {
        let mut rng = crate::Rng::new(0x3003);
        let mut st = Status::default();
        for step in 0..300 {
            let now = step as f64 * 500.0;
            let skill_id = rng.range(1, 5) as u32;
            st.cool(skill_id, now + rng.range(100, 2000) as f64);
            st.forget_past(now);
            assert!(st.cooldowns.iter().all(|&(_, until)| until > now));
            for i in 0..st.cooldowns.len() {
                for j in i + 1..st.cooldowns.len() {
                    assert_ne!(st.cooldowns[i].0, st.cooldowns[j].0);
                }
            }
        }
        st.poison = Some(Poison {
            share: 10,
            every: 1000.0,
            next: 1000.0,
            left: 2,
        });
        st.no_potion_until = 999_999.0;
        st.cleanse();
        assert!(st.poison.is_none() && st.no_potion_until == 0.0);
        let fly = Ult {
            id: crate::skill::FLY,
            start: 0.0,
            until: 999_999.0,
        };
        let iron = Ult {
            id: crate::skill::SUPERMAN,
            ..fly
        };
        st.turn_on(fly);
        st.turn_on(iron);
        assert_eq!((st.ult, st.lasting.len()), (Some(iron), 2));
        st.turn_off(fly.id);
        assert_eq!((st.ult, st.lasting.len()), (Some(iron), 1));
        let vig = st.vigor;
        st.reset();
        assert_eq!(st.vigor, vig);
    }
}
