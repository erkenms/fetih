//! What a hero's body does by itself: looks at who comes near or speaks, moves a little now and
//! then, and leans into its way, as people do.

use glam::Vec2;

use crate::monster::Rng;
use crate::role::{self, Poise};
use crate::world::cells_between;

/// How near something is noticed, in cells, and how far off it is forgotten again.
const NEAR: f32 = 6.0;
const GONE: f32 = 8.0;
/// How far a voice carries.
const HEARD: f32 = 10.0;
/// How far behind is still seen, and how far the head comes round for it, in radians.
const SEEN: f32 = 2.2;
const ROUND: f32 = 1.0;
/// Who spoke is looked at this long.
const HEARD_MS: f64 = 3500.0;
const CHECK_MS: f64 = 300.0;
/// How long it takes a walk to come to its pace.
const SET_OFF_MS: f64 = 260.0;

#[derive(Clone, Copy, Default)]
pub struct Spring {
    pub at: f32,
    speed: f32,
}

impl Spring {
    /// `dt` ms on toward `to`, about there after `ms`; with a `damp` under 1 it goes a little
    /// past first.
    pub fn step(&mut self, to: f32, ms: f32, damp: f32, dt: f32) {
        let rate = 4.5 / ms;
        let steps = (dt / 4.0).ceil().max(1.0);
        let dt = dt / steps;
        for _ in 0..steps as u32 {
            self.speed += ((to - self.at) * rate - 2.0 * damp * self.speed) * rate * dt;
            self.at += self.speed * dt;
        }
        if (self.at - to).abs() < 0.001 && self.speed.abs() < 0.00001 {
            (self.at, self.speed) = (to, 0.0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Hero(u32),
    Monster(u32),
}

/// Someone a hero can see.
pub struct Seen {
    pub who: Who,
    pub pos: Vec2,
    /// When it last spoke.
    pub spoke: Option<f64>,
}

/// What a hero's body is free for.
#[derive(Clone, Copy, PartialEq)]
pub enum Ease {
    Stands,
    Sits,
    /// Walks or runs, the way it goes next so many radians to its left, `climb` pixels up a cell.
    Goes {
        runs: bool,
        turn: f32,
        climb: f32,
    },
    Busy,
}

#[derive(Clone, Copy)]
enum At {
    Who(Who),
    /// So far aside, in radians.
    Side(f32),
}

pub struct Notice {
    rng: Rng,
    /// Since it was free, those near it, whom it has looked at already.
    known: Option<Vec<Who>>,
    /// What it looks at, from when and until when.
    look: Option<(At, f64, f64)>,
    heard: f64,
    checked: f64,
    /// When it next moves by itself.
    stirs: f64,
    breathes_until: f64,
    leg: f32,
    last: f64,
    meet: Spring,
    aside: Spring,
    weight: Spring,
    breath: Spring,
    square: Spring,
    grip: Spring,
    lean: Spring,
    bank: Spring,
    /// When it set off, if it is on its way.
    went: Option<f64>,
}

impl Notice {
    pub fn new(seed: u32) -> Self {
        Self {
            rng: Rng(seed.wrapping_mul(0x9E37_79B9) | 1),
            known: None,
            look: None,
            heard: 0.0,
            checked: 0.0,
            stirs: 0.0,
            breathes_until: 0.0,
            leg: 0.0,
            last: 0.0,
            meet: Spring::default(),
            aside: Spring::default(),
            weight: Spring::default(),
            breath: Spring::default(),
            square: Spring::default(),
            grip: Spring::default(),
            lean: Spring::default(),
            bank: Spring::default(),
            went: None,
        }
    }

    fn between(&mut self, from: f64, to: f64) -> f64 {
        from + (to - from) * f64::from(self.rng.below(1000)) / 1000.0
    }

    /// How hero `me` at `pos`, facing `facing` degrees, holds itself among `folk`.
    pub fn step(
        &mut self,
        now: f64,
        ease: Ease,
        me: u32,
        (pos, facing): (Vec2, f32),
        folk: &[Seen],
    ) -> Option<Poise> {
        let dt = (now - std::mem::replace(&mut self.last, now)).clamp(0.0, 100.0) as f32;
        match ease {
            Ease::Goes { runs, turn, climb } => {
                let gone = now - *self.went.get_or_insert(now);
                // Hard into the first steps, then nearly upright.
                let lean = if gone < SET_OFF_MS { 0.17 } else { 0.04 };
                let pace = if runs { 1.4 } else { 0.8 };
                // Into a stair as it climbs, and a little back from it going down.
                let slope = climb * if climb > 0.0 { 0.007 } else { 0.004 };
                self.lean.step(lean * pace + slope, 240.0, 0.8, dt);
                let bank = (0.12 * pace * turn).clamp(-0.14, 0.14);
                self.bank.step(bank, 200.0, 0.8, dt);
                self.aside
                    .step(turn.clamp(-ROUND, ROUND) / 0.6, 130.0, 1.0, dt);
            }
            _ => {
                self.went = None;
                // Past upright as it stops, and back.
                self.lean.step(0.0, 360.0, 0.45, dt);
                self.bank.step(0.0, 300.0, 0.8, dt);
            }
        }
        if matches!(ease, Ease::Busy | Ease::Goes { .. }) {
            (self.known, self.look, self.leg) = (None, None, 0.0);
            if ease == Ease::Busy {
                self.aside.step(0.0, 200.0, 1.0, dt);
            }
            for s in [
                &mut self.meet,
                &mut self.weight,
                &mut self.breath,
                &mut self.square,
                &mut self.grip,
            ] {
                s.step(0.0, 200.0, 1.0, dt);
            }
            return self.poise();
        }
        let yaw = |at: Vec2| {
            let turn = role::facing(at - pos) - facing;
            ((turn + 180.0).rem_euclid(360.0) - 180.0).to_radians()
        };
        let others = || folk.iter().filter(|f| f.who != Who::Hero(me));
        if now - self.checked >= CHECK_MS {
            self.checked = now;
            self.look_round(now, others(), pos, yaw);
        }
        if self.known.is_some() && now >= self.stirs {
            let first = self.stirs == 0.0;
            self.stirs = now + self.between(3500.0, 8500.0);
            if !first {
                self.stir(now, ease, others(), pos, yaw);
            }
        }

        let to = self
            .look
            .filter(|&(_, from, until)| (from..until).contains(&now))
            .and_then(|(at, ..)| match at {
                At::Side(turn) => Some(turn),
                At::Who(who) => others().find(|f| f.who == who).map(|f| yaw(f.pos)),
            })
            .filter(|turn| turn.abs() < SEEN);
        let (meet, aside) = to.map_or((0.0, 0.0), |t| (1.0, t.clamp(-ROUND, ROUND) / 0.6));
        self.meet.step(meet, 560.0, 1.0, dt);
        self.aside.step(aside, 560.0, 0.9, dt);
        self.weight.step(self.leg, 1100.0, 0.9, dt);
        let full = if now < self.breathes_until { 1.0 } else { 0.0 };
        self.breath.step(full, 900.0, 1.0, dt);
        self.square.step(0.8 * full, 1000.0, 1.0, dt);
        self.grip.step(0.7 * full, 700.0, 1.0, dt);
        self.poise()
    }

    /// Notices who has come near, and who speaks.
    fn look_round<'a>(
        &mut self,
        now: f64,
        folk: impl Iterator<Item = &'a Seen>,
        pos: Vec2,
        yaw: impl Fn(Vec2) -> f32,
    ) {
        let before = self.known.take();
        let mut known = Vec::new();
        let (mut came, mut spoke) = (None, None::<(f64, Who)>);
        for f in folk {
            let far = cells_between(pos, f.pos);
            let old = before.as_ref().is_none_or(|b| b.contains(&f.who));
            let seen = yaw(f.pos).abs() < SEEN;
            if far < if old { GONE } else { NEAR } {
                known.push(f.who);
                if !old && seen {
                    came = Some(f.who);
                }
            }
            if let Some(at) = f.spoke
                && seen
                && far < HEARD
                && at > self.heard
                && now - at < HEARD_MS
                && spoke.is_none_or(|(last, _)| at > last)
            {
                spoke = Some((at, f.who));
            }
        }
        let late = self.between(120.0, 420.0);
        if let Some((at, who)) = spoke {
            self.heard = at;
            self.look = Some((At::Who(who), now + late, at + HEARD_MS));
        } else if let Some(who) = came
            && self.look.is_none_or(|(.., until)| now > until + 1500.0)
            // In a crowd not everyone who passes is worth a look.
            && self.rng.below(known.len() as u32) < 3
        {
            let long = self.between(1600.0, 3200.0);
            self.look = Some((At::Who(who), now + late, now + late + long));
        }
        self.known = Some(known);
    }

    /// Moves a little by itself: looks about, changes legs, or breathes in deep.
    fn stir<'a>(
        &mut self,
        now: f64,
        ease: Ease,
        folk: impl Iterator<Item = &'a Seen>,
        pos: Vec2,
        yaw: impl Fn(Vec2) -> f32,
    ) {
        if self.look.is_some_and(|(.., until)| now < until) {
            return;
        }
        match self.rng.below(10) {
            0..=3 => {
                let near: Vec<Who> = folk
                    .filter(|f| cells_between(pos, f.pos) < NEAR && yaw(f.pos).abs() < SEEN)
                    .map(|f| f.who)
                    .collect();
                let at = if !near.is_empty() && self.rng.below(2) == 0 {
                    At::Who(near[self.rng.below(near.len() as u32) as usize])
                } else {
                    let side = if self.rng.below(2) == 0 { 1.0 } else { -1.0 };
                    At::Side(side * self.between(0.35, 0.8) as f32)
                };
                self.look = Some((at, now, now + self.between(1100.0, 2400.0)));
            }
            4..=7 if ease == Ease::Stands => {
                self.leg = if self.leg == 0.0 {
                    if self.rng.below(2) == 0 { 0.9 } else { -0.9 }
                } else {
                    0.0
                };
            }
            _ => self.breathes_until = now + 900.0,
        }
    }

    fn poise(&self) -> Option<Poise> {
        let poise = Poise {
            meet: self.meet.at,
            aside: self.aside.at,
            weight: self.weight.at,
            breath: self.breath.at,
            square: self.square.at,
            grip: self.grip.at,
            lean: self.lean.at,
            bank: self.bank.at,
            ..Poise::default()
        };
        (poise != Poise::default()).then_some(poise)
    }
}
