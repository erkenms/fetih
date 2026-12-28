//! The saddles thieves stole: how many an account can take back.

/// Thieves a day adds, and the most that wait.
pub const DAILY: u32 = 3;
pub const MOST: u32 = 9;

/// A thief dodges what comes from farther than this, or bows would have no chase.
pub const DODGES: i32 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Saddles {
    pub left: u32,
    /// The day it was last filled; 0 for one never filled.
    pub day: i64,
}

impl Saddles {
    /// Adds what the days up to `day` bring.
    pub fn fill(&mut self, day: i64) {
        let days = (day - self.day).clamp(0, i64::from(MOST / DAILY)) as u32;
        self.left = (self.left + days * DAILY).min(MOST);
        self.day = self.day.max(day);
    }
}
