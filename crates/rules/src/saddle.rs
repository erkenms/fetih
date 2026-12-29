//! The saddles thieves stole, how many an account can take back, and the rope that catches them
//! and wild horses.

/// Thieves a day adds, and the most that wait.
pub const DAILY: u32 = 3;
pub const MOST: u32 = 9;

/// How far a rope flies, how wide its loop is to either side, and how far off it still holds, in
/// cells.
pub const ROPE_REACH: f32 = 10.0;
pub const ROPE_WIDTH: f32 = 1.6;
pub const ROPE_HOLDS: i32 = 11;
/// How long it takes to throw, how long it flies a cell, and from one throw to the next.
pub const ROPE_THROW_MS: f64 = 150.0;
pub const ROPE_CELL_MS: f64 = 38.0;
pub const ROPE_EVERY_MS: f64 = 1300.0;

/// The horses the trainer wants back, and the level from which it asks.
pub const HORSES: u8 = 5;
pub const HORSES_FROM_LEVEL: u32 = 30;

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
