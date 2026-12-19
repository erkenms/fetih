//! What spells and blows leave on a hero: its XP, its buffs and ailments, what it
//! may not cast yet. The server keeps it; the client is sent it to show. Times are in the
//! keeper's milliseconds; `shifted` moves them to another clock.

use serde::{Deserialize, Serialize};

use crate::skill;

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

/// A timed XP skill running (`CXpCounterDown`), which kills stretch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveXp {
    pub id: u32,
    pub start: f64,
    pub until: f64,
    pub total_ms: f64,
    pub kills: u32,
}

impl ActiveXp {
    pub fn new(id: u32, start: f64, total_ms: f64) -> Self {
        Self {
            id,
            start,
            until: start + total_ms,
            total_ms,
            kills: 0,
        }
    }

    /// Stretches `until` by a decaying KO bonus, capped at `XP_KO_CAP_MS` over `total_ms`.
    pub fn extend(&mut self) -> f64 {
        let gain = skill::xp_ko_extend_ms(self.kills);
        let cap = self.start + self.total_ms + skill::XP_KO_CAP_MS;
        let before = self.until;
        self.until = (self.until + gain).min(cap);
        self.kills = self.kills.saturating_add(1);
        self.until - before
    }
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
    /// `CHero::m_nXp` (0..=100) and the 20 s `STATUS_XPFULL` ready window.
    pub xp: u32,
    pub xp_ready_until: f64,
    /// The next blow hits at this share of the weapon's (Intensify).
    pub charged: Timed,
    pub stigma: Timed,
    /// Active XP damage multiplier (Superman, Oblivion).
    pub xp_buff: Timed,
    pub active_xp: Option<ActiveXp>,
    pub accuracy_until: f64,
    pub xp_defense: Timed,
    pub shield_block: Timed,
    pub poison: Option<Poison>,
    pub no_potion_until: f64,
    pub black_spot_until: f64,
    pub counter_kill: bool,
    pub counter_at: f64,
    pub defense_buff: Timed,
    pub accuracy_buff: Timed,
    pub invisible_until: f64,
    pub fatal_strike_until: f64,
    pub oblivion_until: f64,
    pub oblivion_beads: u32,
    /// The one Monk aura on.
    pub aura: Option<u32>,
    pub clones: u8,
    pub defender_until: f64,
    /// Path of Shadow on, and the Kinetic Spark toggled on in it.
    pub shadow: bool,
    pub spark: Option<u32>,
    pub fly_until: f64,
    pub vortex_until: f64,
    pub haste_until: f64,
    pub haste_scale: f32,
    pub flurry_until: f64,
    pub defensive_stance: Timed,
    /// Soul Shackle holds its ghost until then.
    pub shackled_until: f64,
    /// A blow's stun holds it, and its slow slows its steps, until then.
    pub stunned_until: f64,
    pub slowed_until: f64,
    /// It can't attack until then (Earthquake).
    pub disarmed_until: f64,
    /// Sends back this share of the blows it takes.
    pub reflect: Timed,
    /// Azure Shield takes this much more damage, until when.
    pub barrier: Timed,
    pub luck: Luck,
    /// Mounted on the equipped steed, and its current vigor (`MountMovePoint`).
    pub mounted: bool,
    pub vigor: u32,
    /// When each skill may be cast again, by magic type.
    pub cooldowns: Vec<(u32, f64)>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            xp: 0,
            xp_ready_until: 0.0,
            charged: None,
            stigma: None,
            xp_buff: None,
            active_xp: None,
            accuracy_until: 0.0,
            xp_defense: None,
            shield_block: None,
            poison: None,
            no_potion_until: 0.0,
            black_spot_until: 0.0,
            counter_kill: false,
            counter_at: 0.0,
            defense_buff: None,
            accuracy_buff: None,
            invisible_until: 0.0,
            fatal_strike_until: 0.0,
            oblivion_until: 0.0,
            oblivion_beads: 0,
            aura: None,
            clones: 0,
            defender_until: 0.0,
            shadow: false,
            spark: None,
            fly_until: 0.0,
            vortex_until: 0.0,
            haste_until: 0.0,
            haste_scale: 1.0,
            flurry_until: 0.0,
            defensive_stance: None,
            shackled_until: 0.0,
            stunned_until: 0.0,
            slowed_until: 0.0,
            disarmed_until: 0.0,
            reflect: None,
            barrier: None,
            luck: Luck::new(0.0, 0.0),
            mounted: false,
            vigor: crate::gear::BASE_VIGOR,
            cooldowns: Vec::new(),
        }
    }
}

fn on(t: Timed, now: f64) -> Option<u32> {
    t.filter(|&(_, until)| now < until).map(|(share, _)| share)
}

impl Status {
    /// The same, its times moved by `by` ms: what's left of each, from another clock's now.
    pub fn shifted(&self, by: f64) -> Self {
        let t = |t: f64| if t == 0.0 { 0.0 } else { t + by };
        let timed = |x: Timed| x.map(|(share, until)| (share, until + by));
        Self {
            xp: self.xp,
            xp_ready_until: t(self.xp_ready_until),
            charged: timed(self.charged),
            stigma: timed(self.stigma),
            xp_buff: timed(self.xp_buff),
            active_xp: self.active_xp.map(|x| ActiveXp {
                start: x.start + by,
                until: x.until + by,
                ..x
            }),
            accuracy_until: t(self.accuracy_until),
            xp_defense: timed(self.xp_defense),
            shield_block: timed(self.shield_block),
            poison: self.poison.map(|p| Poison {
                next: p.next + by,
                ..p
            }),
            no_potion_until: t(self.no_potion_until),
            black_spot_until: t(self.black_spot_until),
            counter_kill: self.counter_kill,
            counter_at: t(self.counter_at),
            defense_buff: timed(self.defense_buff),
            accuracy_buff: timed(self.accuracy_buff),
            invisible_until: t(self.invisible_until),
            fatal_strike_until: t(self.fatal_strike_until),
            oblivion_until: t(self.oblivion_until),
            oblivion_beads: self.oblivion_beads,
            aura: self.aura,
            clones: self.clones,
            defender_until: t(self.defender_until),
            shadow: self.shadow,
            spark: self.spark,
            fly_until: t(self.fly_until),
            vortex_until: t(self.vortex_until),
            haste_until: t(self.haste_until),
            haste_scale: self.haste_scale,
            flurry_until: t(self.flurry_until),
            defensive_stance: timed(self.defensive_stance),
            shackled_until: t(self.shackled_until),
            stunned_until: t(self.stunned_until),
            slowed_until: t(self.slowed_until),
            disarmed_until: t(self.disarmed_until),
            reflect: timed(self.reflect),
            barrier: timed(self.barrier),
            luck: Luck {
                at: self.luck.at + by,
                ..self.luck
            },
            mounted: self.mounted,
            vigor: self.vigor,
            cooldowns: self
                .cooldowns
                .iter()
                .map(|&(id, until)| (id, until + by))
                .collect(),
        }
    }

    pub fn xp_ready(&self, now: f64) -> bool {
        now < self.xp_ready_until
    }

    /// Adds XP toward 100 (`CHero::IncXp`); reaching 100 opens the 20 s `XPFULL` window.
    pub fn add_xp(&mut self, amount: u32, now: f64) {
        if self.xp_ready(now) || amount == 0 {
            return;
        }
        self.xp = (self.xp + amount).min(skill::XP_MAX);
        if self.xp >= skill::XP_MAX {
            self.xp_ready_until = now + skill::XP_WINDOW_MS;
        }
    }

    pub fn consume_xp(&mut self) {
        self.xp = 0;
        self.xp_ready_until = 0.0;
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

    pub fn shackled(&self, now: f64) -> bool {
        now < self.shackled_until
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

    /// Cooldowns past are let go.
    pub fn forget_cool(&mut self, now: f64) {
        self.cooldowns.retain(|&(_, until)| now < until);
    }

    /// The active Continued XP skill (`CHero::GetContinuedXpId`): Cannon Barrage or Blackbeard's Rage.
    pub fn continued_xp(&self, now: f64) -> Option<u32> {
        self.active_xp
            .filter(|xp| {
                now < xp.until
                    && matches!(xp.id, skill::CANNON_BARRAGE_ID | skill::BLACKBEARDS_RAGE_ID)
            })
            .map(|xp| xp.id)
    }

    /// `defense` with Shield / Iron Shirt, Magic Shield and Defensive Stance.
    pub fn defense(&self, defense: u32, now: f64) -> u32 {
        let boost = on(self.xp_defense, now).unwrap_or(100);
        let boost = on(self.defense_buff, now).map_or(boost, |share| boost * share / 100);
        let stance = on(self.defensive_stance, now).unwrap_or(100);
        (defense.saturating_mul(boost) / 100).saturating_mul(stance) / 100
    }

    pub fn stigma(&self, now: f64) -> Option<u32> {
        on(self.stigma, now)
    }

    pub fn xp_buff(&self, now: f64) -> Option<u32> {
        on(self.xp_buff, now)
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

    pub fn reflect(&self, now: f64) -> Option<u32> {
        on(self.reflect, now)
    }

    pub fn barrier(&self, now: f64) -> Option<u32> {
        on(self.barrier, now)
    }

    /// What of a blow of `damage` its barrier lets through.
    pub fn absorb(&mut self, damage: u32, now: f64) -> u32 {
        let Some((left, until)) = self.barrier.filter(|&(_, until)| now < until) else {
            return damage;
        };
        self.barrier = (left > damage).then(|| (left - damage, until));
        damage.saturating_sub(left)
    }

    /// What its slow makes of its steps' speed.
    pub fn slow(&self, now: f64) -> f64 {
        if now < self.slowed_until {
            1.0 / SLOW_STEP
        } else {
            1.0
        }
    }

    pub fn accuracy_buff(&self, now: f64) -> Option<u32> {
        on(self.accuracy_buff, now)
    }

    /// Clears all that ails it (Serenity, Tranquility, Compassion, Dispel).
    pub fn cleanse(&mut self) {
        self.poison = None;
        (self.stunned_until, self.slowed_until, self.disarmed_until) = (0.0, 0.0, 0.0);
        self.no_potion_until = 0.0;
        self.black_spot_until = 0.0;
    }

    /// Ends Path of Shadow and what it lets on.
    pub fn leave_shadow(&mut self) {
        self.shadow = false;
        self.spark = None;
        self.charged = None;
        self.flurry_until = 0.0;
    }

    /// What a death or a new profession leaves: all but vigor and Lucky Time gone.
    pub fn reset(&mut self) {
        *self = Self {
            vigor: self.vigor,
            luck: self.luck,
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
                xp: rng.range(0, 100) as u32,
                xp_ready_until: t(&mut rng),
                active_xp: (rng.usize(2) == 0).then(|| ActiveXp {
                    id: crate::skill::CANNON_BARRAGE_ID,
                    start: 0.0,
                    until: t(&mut rng).max(1.0),
                    total_ms: 1000.0,
                    kills: 0,
                }),
                fly_until: t(&mut rng),
                vortex_until: t(&mut rng),
                haste_until: t(&mut rng),
                haste_scale: 1.5,
                fatal_strike_until: t(&mut rng),
                oblivion_until: t(&mut rng),
                shackled_until: t(&mut rng),
                stigma: (rng.usize(2) == 0)
                    .then(|| (rng.range(1, 50) as u32, t(&mut rng).max(1.0))),
                defense_buff: (rng.usize(2) == 0)
                    .then(|| (rng.range(1, 200) as u32, t(&mut rng).max(1.0))),
                xp_buff: (rng.usize(2) == 0)
                    .then(|| (rng.range(1, 200) as u32, t(&mut rng).max(1.0))),
                shield_block: (rng.usize(2) == 0)
                    .then(|| (rng.range(1, 100) as u32, t(&mut rng).max(1.0))),
                accuracy_buff: (rng.usize(2) == 0)
                    .then(|| (rng.range(1, 50) as u32, t(&mut rng).max(1.0))),
                defender_until: t(&mut rng),
                defensive_stance: (rng.usize(2) == 0)
                    .then(|| (rng.range(10, 50) as u32, t(&mut rng).max(1.0))),
                no_potion_until: t(&mut rng),
                black_spot_until: t(&mut rng),
                shadow: rng.usize(2) == 0,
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
            assert_eq!(st.shackled(now), shifted.shackled(now2));
            assert_eq!(st.xp_ready(now), shifted.xp_ready(now2));
            assert_eq!(st.continued_xp(now), shifted.continued_xp(now2));
            assert_eq!(st.defense(500, now), shifted.defense(500, now2));
            assert_eq!(st.stigma(now), shifted.stigma(now2));
            assert_eq!(st.xp_buff(now), shifted.xp_buff(now2));
            assert_eq!(st.shield_block(now), shifted.shield_block(now2));
            assert_eq!(st.accuracy_buff(now), shifted.accuracy_buff(now2));

            let back = shifted.shifted(-shift);
            assert_eq!(back.fly_until == 0.0, st.fly_until == 0.0);
            assert!((back.fly_until - st.fly_until).abs() < 1e-6);
        }

        // An ActiveXp shifted by -server_now has start == 0.0 on the activation tick and must
        // still land on client_now when shifted onto the client clock.
        let server_now = 12_345.0;
        let client_now = 67_890.0;
        let st = Status {
            active_xp: Some(ActiveXp::new(
                crate::skill::CANNON_BARRAGE_ID,
                server_now,
                60_000.0,
            )),
            ..Status::default()
        };
        let wire = st.shifted(-server_now);
        let on_client = wire.shifted(client_now);
        let ax = on_client.active_xp.unwrap();
        assert!((ax.start - client_now).abs() < 1e-6);
        assert!((ax.until - (client_now + 60_000.0)).abs() < 1e-6);
    }

    #[test]
    fn status_xp_cooldown_cleanse_reset_invariants() {
        let mut rng = crate::Rng::new(0x3003);
        let mut st = Status::default();
        for step in 0..300 {
            let now = step as f64 * 500.0;
            let was_ready = st.xp_ready(now);
            let prev_xp = st.xp;
            let prev_until = st.xp_ready_until;
            st.add_xp(rng.range(0, 30) as u32, now);
            assert!(st.xp <= crate::skill::XP_MAX);
            if was_ready {
                assert_eq!((st.xp, st.xp_ready_until), (prev_xp, prev_until));
            }
            let skill_id = rng.range(1, 5) as u32;
            st.cool(skill_id, now + rng.range(100, 2000) as f64);
            st.forget_cool(now);
            assert!(st.cooldowns.iter().all(|&(_, until)| until > now));
            for i in 0..st.cooldowns.len() {
                for j in i + 1..st.cooldowns.len() {
                    assert_ne!(st.cooldowns[i].0, st.cooldowns[j].0);
                }
            }
            assert!(st.defense(100, now) <= st.defense(200, now));
            let _ = st.defense(u32::MAX, now);
        }
        st.stigma = Some((20, 999_999.0));
        st.poison = Some(Poison {
            share: 10,
            every: 1000.0,
            next: 1000.0,
            left: 2,
        });
        st.no_potion_until = 999_999.0;
        st.black_spot_until = 999_999.0;
        st.cleanse();
        assert!(st.poison.is_none() && st.no_potion_until == 0.0 && st.black_spot_until == 0.0);
        assert_eq!(st.stigma, Some((20, 999_999.0)));
        let vig = st.vigor;
        st.reset();
        assert_eq!((st.vigor, st.xp, st.xp_ready_until), (vig, 0, 0.0));
        assert_eq!(st.stigma, None);

        // KO extension decays strictly per kill and never exceeds XP_KO_CAP_MS.
        let mut xp = ActiveXp::new(skill::SUPERMAN, 1000.0, 20_000.0);
        let mut prev = f64::INFINITY;
        for _ in 0..300 {
            let gain = xp.extend();
            assert!(gain <= prev);
            prev = gain;
        }
        let added = xp.until - (xp.start + xp.total_ms);
        assert!(added <= skill::XP_KO_CAP_MS + 1e-6);
        assert!(added > skill::XP_KO_CAP_MS - 1.0);
    }
}
