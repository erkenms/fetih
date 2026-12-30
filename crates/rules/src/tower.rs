//! What a hero has made of the tower.

use serde::{Deserialize, Serialize};

pub const FROM_LEVEL: u32 = 40;

/// New floors a day adds, and the most that wait.
pub const DAILY: u32 = 3;
pub const MOST: u32 = 9;

/// Every so many floors a strong enemy stands alone, and winning makes the hero stronger for good.
const STEP: u32 = 10;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Tower {
    /// The highest floor won.
    pub won: u32,
    /// How many more can be won.
    pub left: u32,
    /// The day `left` was last filled; 0 for one that never came to `FROM_LEVEL`.
    pub day: i64,
}

impl Tower {
    /// Adds what the days up to `day` bring; the first time, one day's.
    pub fn fill(&mut self, day: i64) {
        let since = if self.day == 0 { day - 1 } else { self.day };
        let days = (day - since).clamp(0, i64::from(MOST / DAILY)) as u32;
        self.left = (self.left + days * DAILY).min(MOST);
        self.day = self.day.max(day);
    }

    pub fn win(&mut self) {
        self.won += 1;
        self.left -= 1;
    }

    /// How often the hero grew stronger: +10 life and +1 attack each time.
    pub fn power(&self) -> u32 {
        self.won / STEP
    }

    /// How many levels floor `floor` gives.
    pub fn pays(floor: u32) -> f64 {
        if floor.is_multiple_of(STEP) {
            0.1
        } else {
            0.03
        }
    }
}
