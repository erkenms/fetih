//! The hunting pool: how many kills a day pay an account.

/// Kills a day adds, and the most that wait.
pub const DAILY: u32 = 300;
pub const MOST: u32 = 900;
/// While hero and monster are both below this level, a kill pays and takes nothing.
pub const FROM_LEVEL: u32 = 40;

/// What a kill takes, divisible among a team's five.
const KILL: u32 = 60;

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
