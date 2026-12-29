//! What a guild asks of its founder, and how large it grows.

pub const FROM_LEVEL: u32 = 40;
pub const PRICE: u32 = 500_000;
pub const MEMBERS: usize = 30;
/// The letters of its name.
pub const NAME: std::ops::RangeInclusive<usize> = 3..=15;
/// Its best hunters of a week, whose kills count for it.
pub const COUNTED: usize = 10;

/// The week `day` is in, from Monday on.
pub fn week(day: i64) -> i64 {
    (day + 3).div_euclid(7)
}

/// What a member hunted in `week` and the one before it, in parts of a kill.
#[derive(Clone, Copy, Default)]
pub struct Kills {
    pub week: i64,
    pub now: u32,
    pub before: u32,
}

impl Kills {
    pub fn in_week(self, week: i64) -> Self {
        let week = week.max(self.week);
        let (now, before) = match week - self.week {
            0 => (self.now, self.before),
            1 => (0, self.now),
            _ => (0, 0),
        };
        Self { week, now, before }
    }
}

/// The kills a guild has of its members' `parts`.
pub fn best(mut parts: Vec<u32>) -> u32 {
    parts.sort_unstable_by(|a, b| b.cmp(a));
    parts.iter().take(COUNTED).sum::<u32>() / crate::hunt::KILL
}

/// Whether a guild may be called `name`: as a hero, but with single spaces between words.
pub fn valid_name(name: &str) -> bool {
    NAME.contains(&name.chars().count())
        && (name.split(' ')).all(|word| !word.is_empty() && word.chars().all(crate::hero::in_name))
}

#[test]
fn a_guilds_name_is_words() {
    for name in ["Fetih", "Gece Kuşları", "7 Uyurlar"] {
        assert!(valid_name(name), "{name}");
    }
    for name in [
        "ab",
        " Fetih",
        "Fe  tih",
        "Fe\ntih",
        "[GM]",
        "SixteenLettersXY",
        "F\u{435}tih",
    ] {
        assert!(!valid_name(name), "{name}");
    }
}

#[test]
fn a_week_is_monday_to_sunday_and_ten_count() {
    // 1970-01-05 was a Monday.
    assert_eq!([3, 4, 10, 11].map(week), [0, 1, 1, 2]);
    assert_eq!(best(vec![60; 30]), 10);
    assert_eq!(best(vec![30, 600, 30]), 11);
}
