//! What a guild asks of its founder, and how large it grows.

pub const FROM_LEVEL: u32 = 40;
pub const PRICE: u32 = 500_000;
pub const MEMBERS: usize = 30;
/// The letters of its name.
pub const NAME: std::ops::RangeInclusive<usize> = 3..=15;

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
    for name in ["ab", " Fetih", "Fe  tih", "Fe\ntih", "[GM]", "SixteenLettersXY", "F\u{435}tih"] {
        assert!(!valid_name(name), "{name}");
    }
}
