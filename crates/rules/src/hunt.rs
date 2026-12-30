//! The hunting pool: how many kills a day pay an account.

/// Kills a day adds, and the most that wait.
pub const DAILY: u32 = 300;
pub const MOST: u32 = 900;
/// Below this level every kill pays a hero and takes nothing.
pub const FROM_LEVEL: u32 = 40;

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

/// Whether a monster is so far below a hero of level `hero` that it gives nothing. Heroes above
/// `top`, the level of the highest ground, have nothing better to hunt and count as that high.
pub fn beneath(hero: u32, top: u32, monster: u32) -> bool {
    hero.min(top) > monster + 10
}
