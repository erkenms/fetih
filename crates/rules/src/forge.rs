//! What ArtisanWind makes of a hero's gear: meteors raise its grade, silver its level.

use serde::{Deserialize, Serialize};

use crate::gear::{Gear, Stack, can_bless, can_equip};
use crate::hero::Profession;

pub const FROM_LEVEL: u32 = 40;

/// Meteors a hero may bring each day, and the most days that wait.
pub const DAILY: u32 = 1;
pub const MOST: u32 = 3;

/// The meteors that make a piece refined, unique, elite and super.
const METEORS: [u32; 4] = [1, 2, 3, 4];

/// A new piece costs what so many levels of hunting leave for it.
const PRICED_LEVELS: u32 = 5;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Forge {
    /// How many meteors the hero may still bring.
    pub left: u32,
    /// The day `left` was last filled; 0 for one that never came to `FROM_LEVEL`.
    pub day: i64,
}

impl Forge {
    /// Adds what the days up to `day` bring; the first time, one day's.
    pub fn fill(&mut self, day: i64) {
        let since = if self.day == 0 { day - 1 } else { self.day };
        let days = (day - since).clamp(0, i64::from(MOST / DAILY)) as u32;
        self.left = (self.left + days * DAILY).min(MOST);
        self.day = self.day.max(day);
    }
}

/// The next grade of item `id`, by its last digit, and the meteors it takes in all.
pub fn next_grade(id: u32) -> Option<(u32, u32)> {
    let next = match id % 10 {
        3 => id + 3,
        6..=8 => id + 1,
        _ => return None,
    };
    let known = can_bless(id) && data::get().item(next).is_some();
    known.then(|| (next, METEORS[(next % 10 - 6) as usize]))
}

/// The piece with one meteor more in it, its hero's for good.
pub fn temper(piece: Stack) -> Option<Stack> {
    let (next, needed) = next_grade(piece.id)?;
    let bound = true;
    Some(match piece.progress + 1 {
        full if full >= needed => Stack {
            id: next,
            progress: 0,
            bound,
            ..piece
        },
        progress => Stack {
            progress,
            bound,
            ..piece
        },
    })
}

/// The piece as the highest of its kind that the hero may wear, and the silver that costs.
pub fn raise(piece: Stack, profession: Profession, level: u32) -> Option<(Stack, u32)> {
    let gear = Gear::of(piece.id).filter(|_| can_bless(piece.id))?;
    let now = data::get().item(piece.id)?;
    let next = (data::get().all_items())
        .filter(|i| i.id / 1000 == now.id / 1000 && i.id % 10 == now.id % 10)
        .filter(|i| i.level > now.level && can_equip(profession, level, i.id, gear))
        .max_by_key(|i| i.level)?;
    let levels = (next.level - now.level).min(PRICED_LEVELS);
    let raised = Stack {
        id: next.id,
        bound: true,
        ..piece
    };
    Some((raised, next.price / PRICED_LEVELS * levels))
}

#[test]
fn a_piece_grows_with_its_hero() {
    let item = |key: &str| data::get().items[key];
    let warrior = Profession(20);
    let mut piece = Stack::new(item("bronze_helmet"), 1);
    let mut days = 0;
    while let Some(next) = temper(piece) {
        (piece, days) = (next, days + 1);
        assert_eq!(Stack::from(<[u32; 3]>::from(piece)), piece);
    }
    assert_eq!((piece.id % 10, days), (9, 10));
    let (raised, _) = raise(piece, warrior, 60).unwrap();
    let raised = data::get().item(raised.id).unwrap();
    assert!(raised.id % 10 == 9 && (50..=60).contains(&raised.level));
}
