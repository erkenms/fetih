//! What a hero may do once a day, and what waits of it.

use serde::{Deserialize, Serialize};

pub const DAILY: u32 = 1;
/// The most days that wait.
pub const MOST: u32 = 3;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Daily {
    /// How often the hero may still do it.
    pub left: u32,
    /// The day `left` was last filled; 0 for a hero still too low.
    pub day: i64,
}

impl Daily {
    /// Adds what the days up to `day` bring; the first time, one day's.
    pub fn fill(&mut self, day: i64) {
        let since = if self.day == 0 { day - 1 } else { self.day };
        let days = (day - since).clamp(0, i64::from(MOST / DAILY)) as u32;
        self.left = (self.left + days * DAILY).min(MOST);
        self.day = self.day.max(day);
    }
}
