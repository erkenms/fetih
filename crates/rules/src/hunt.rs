//! The captain's jars, which give most of a hero's experience, and what a blow gives.

use serde::{Deserialize, Serialize};

/// Jars a day adds for an account, and the most that wait.
pub const DAILY: u32 = 3;
pub const MOST: u32 = 9;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Pool {
    pub left: u32,
    /// The day it was last filled; 0 for one never filled.
    pub day: i64,
}

impl Pool {
    /// Adds what the days up to `day` bring.
    pub fn fill(&mut self, day: i64) {
        let days = (day - self.day).clamp(0, i64::from(MOST / DAILY)) as u32;
        self.left = (self.left + days * DAILY).min(MOST);
        self.day = self.day.max(day);
    }
}

/// The jar a hero carries.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Jar {
    /// The level of the plain monster it is for, each ground having its own; 0 for no jar.
    pub prey: u32,
    pub souls: u32,
}

impl Jar {
    /// A new hero's.
    pub const FIRST: Self = Self { prey: 1, souls: 0 };

    pub fn holds(self) -> u32 {
        30 + 70 * (self.prey.clamp(1, 40) - 1) / 39
    }

    pub fn full(self) -> bool {
        self.prey > 0 && self.souls >= self.holds()
    }

    /// Whether the soul of a monster of `level` goes into it: its kind, those who lead them, or
    /// the elite a level above.
    pub fn wants(self, level: u32) -> bool {
        self.prey > 0 && !self.full() && (self.prey..=self.prey + 1).contains(&level)
    }
}

/// The monster, by its level, of the next jar for a hero of `level` with `left` jars waiting: of
/// `kinds`, the levels of all plain ones from the lowest, the two nearest below in turn.
pub fn next_prey(kinds: &[u32], level: u32, left: u32) -> u32 {
    let near = kinds.partition_point(|&k| k <= level).max(1);
    let back = (left as usize % 2).min(near - 1);
    kinds[near - 1 - back]
}

/// How many jars a level takes: about half of one at first, then slowly more, and from 63 on 3.
fn jars(level: u32) -> f64 {
    let l = f64::from(level.max(1));
    if l < 40.0 {
        0.55 + 0.15 * (l - 1.0) / 39.0
    } else {
        (0.7 + 0.1 * (l - 40.0)).min(3.0)
    }
}

/// What a full jar gives a hero of `level`.
pub fn jar_exp(level: u32) -> u64 {
    (crate::hero::level_exp(level) as f64 / jars(level)) as u64
}

pub fn jar_silver(level: u32) -> u32 {
    40 * (50 + level)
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
