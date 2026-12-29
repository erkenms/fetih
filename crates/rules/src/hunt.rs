//! The hunting pool: how many kills a day pay an account.

/// Kills a day adds, and the most that wait.
pub const DAILY: u32 = 300;
pub const MOST: u32 = 900;
/// While hero and monster are both below this level, a kill pays and takes nothing.
pub const FROM_LEVEL: u32 = 40;

/// What a kill takes, divisible among a team's five.
pub const KILL: u32 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Pool {
    /// In parts of a kill.
    pub left: u32,
    /// The day it was last filled; 0 for one never filled.
    pub day: i64,
}

impl Pool {
    /// Adds what the days up to `day` bring.
    pub fn fill(&mut self, day: i64) {
        let days = (day - self.day).clamp(0, i64::from(MOST / DAILY)) as u32;
        self.left = (self.left + days * DAILY * KILL).min(MOST * KILL);
        self.day = self.day.max(day);
    }

    /// Takes the share of a kill that `among` heroes pay together.
    pub fn spend(&mut self, among: u32) {
        self.left = self.left.saturating_sub(KILL / among);
    }

    pub fn kills(&self) -> u32 {
        self.left.div_ceil(KILL)
    }
}

/// Whether a common monster is beneath a hero of level `hero`: it gives nothing and takes nothing
/// from the pool. Heroes above `top` count as that high, as in `exp_for`.
pub fn beneath(hero: u32, top: u32, monster: u32) -> bool {
    hero.min(top) > monster + 10
}

/// How much more experience, in percent, a kill gives each of so many teammates who fight side
/// by side.
pub fn company(fighters: usize) -> u32 {
    match fighters {
        0 | 1 => 0,
        n => 5 * n as u32,
    }
}

/// What a kill worth `exp` gives a hero of level `hero`: all of it from a monster up to 5 levels
/// below, then a tenth less for each level more, and at least a tenth. Heroes above `top`, the
/// level of the highest ground, have nothing better to hunt and count as that high.
pub fn exp_for(hero: u32, top: u32, monster: u32, exp: u32) -> u32 {
    let below = hero.min(top).saturating_sub(monster + 5);
    exp * 10u32.saturating_sub(below).max(1) / 10
}
