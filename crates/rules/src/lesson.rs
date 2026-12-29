//! The day's lesson: something to do with skill while hunting, for study points.

use crate::hero::Subclasses;

pub const FROM_LEVEL: u32 = Subclasses::LEVEL;

/// The study points a lesson gives.
pub const STUDY: u32 = 500;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lesson {
    /// Kills close upon each other.
    Burst,
    /// Kills between which no marked blow hits the hero.
    Unmarked,
    /// Kills between which it drinks nothing.
    Dry,
    /// Messengers killed.
    Messengers,
}

impl Lesson {
    const ALL: [Self; 4] = [Self::Burst, Self::Unmarked, Self::Dry, Self::Messengers];

    pub fn of(day: i64) -> Self {
        Self::ALL[day.rem_euclid(Self::ALL.len() as i64) as usize]
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Burst => "burst",
            Self::Unmarked => "unmarked",
            Self::Dry => "dry",
            Self::Messengers => "messengers",
        }
    }

    /// How many kills it takes.
    pub fn kills(self) -> u32 {
        match self {
            Self::Burst => 3,
            Self::Unmarked | Self::Dry => 15,
            Self::Messengers => 5,
        }
    }

    /// How soon a burst's kills must follow the first.
    pub fn within_ms(self) -> f64 {
        match self {
            Self::Burst => 5000.0,
            _ => f64::INFINITY,
        }
    }
}
