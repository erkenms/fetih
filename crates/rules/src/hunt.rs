//! The captain's daily jar, which gives most of a hero's experience, and what a blow gives.

use serde::{Deserialize, Serialize};

/// Whether an account may still take the day's jar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Pool {
    pub left: u32,
    /// The day it was last filled; 0 for one never filled.
    pub day: i64,
}

impl Pool {
    pub fn fill(&mut self, day: i64) {
        if self.day < day {
            *self = Self { left: 1, day };
        }
    }
}

/// The jar a hero carries.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Jar {
    /// The level of the plain monster it is for, each ground having its own; 0 for no jar.
    pub prey: u32,
    pub souls: u32,
    pub holds: u32,
}

impl Jar {
    /// The day's jar for the monster of level `prey`.
    pub fn of_day(prey: u32) -> Self {
        Self {
            prey,
            souls: 0,
            holds: 90 + 210 * (prey.clamp(1, 40) - 1) / 39,
        }
    }

    pub fn full(self) -> bool {
        self.prey > 0 && self.souls >= self.holds
    }

    /// Whether the soul of a monster of `level` goes into it: its kind, those who lead them, or
    /// the elite a level above.
    pub fn wants(self, level: u32) -> bool {
        self.prey > 0 && !self.full() && (self.prey..=self.prey + 1).contains(&level)
    }
}

/// The monster, by its level, of `day`'s jar for a hero of `level`: of `kinds`, the levels of all
/// plain ones from the lowest, the two nearest below in turn.
pub fn next_prey(kinds: &[u32], level: u32, day: i64) -> u32 {
    let near = kinds.partition_point(|&k| k <= level).max(1);
    let back = (day.rem_euclid(2) as usize).min(near - 1);
    kinds[near - 1 - back]
}

/// How many levels the day's jar gives a hero of `level`: five at first, and one from 60 on.
pub fn day_levels(level: u32) -> f64 {
    let l = f64::from(level.max(1));
    if l < 40.0 {
        5.0 - 1.5 * (l - 1.0) / 39.0
    } else {
        (3.5 - 0.125 * (l - 40.0)).max(1.0)
    }
}

/// So much of what a jar gives comes soul by soul, and the rest from who takes it back.
pub const BY_SOULS: f64 = 0.75;

/// The experience of so many `levels` of a hero of `level`.
pub fn exp_of(level: u32, levels: f64) -> u64 {
    (crate::hero::level_exp(level) as f64 * levels) as u64
}

pub fn jar_silver(level: u32, holds: u32) -> u32 {
    (50 + level) * holds * 2 / 5
}

/// What killing a whole monster of level `monster`, worth `exp`, gives a hero of level `hero`: the
/// further apart, the less. Heroes above `top`, the level of the highest ground, count as that high.
pub fn exp_for(hero: u32, top: u32, monster: u32, exp: u32) -> f64 {
    let apart = f64::from(hero.min(top).abs_diff(monster)) / 5.0;
    f64::from(exp) / (1.0 + apart * apart)
}

/// Whether a monster is too far below a hero for its lesson.
pub fn beneath(hero: u32, top: u32, monster: u32) -> bool {
    hero.min(top) > monster + 10
}
