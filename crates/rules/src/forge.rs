//! What ArtisanWind makes of a hero's gear: Dragon Balls raise its grade, meteors its level, and
//! another piece or a stone joined into it its plus, as in Conquer.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use data::Item;

use crate::gear::{Gear, Stack, can_bless, can_equip, is_bow, is_two_handed};
use crate::hero::Profession;
use crate::steed;

/// The Dragon Balls that make a piece refined, unique, elite and super.
const BALLS: [u32; 4] = [1, 1, 2, 3];

/// The meteors, in 400ths, that raise a piece from nothing to `level`: a tenth of one for the
/// first levels, four fifths for the last.
fn meteors(level: u32) -> u32 {
    level * (40 + level)
}

/// The highest plus. What each needs and gives in points is as for a steed's lineage.
pub const MAX_PLUS: u32 = 12;

/// Percent of its strength that each plus adds to a piece, and the life to one of the kinds that
/// the original's `itemadd.ini` gives any.
const PLUS_PERCENT: u32 = 3;
const PLUS_LIFE: u32 = 8;
const LIVELY: [&str; 4] = ["necklace", "taoist_bag", "scythe", "throwing_knife"];

/// The next grade of item `id`, by its last digit, and the Dragon Balls it takes in all.
pub fn next_grade(id: u32) -> Option<(u32, u32)> {
    let next = match id % 10 {
        3 => id + 3,
        6..=8 => id + 1,
        _ => return None,
    };
    let crop = Gear::of(id) == Some(Gear::Crop);
    let known = (can_bless(id) || crop) && data::get().item(next).is_some();
    known.then(|| (next, BALLS[(next % 10 - 6) as usize]))
}

/// The piece with one Dragon Ball more in it.
pub fn temper(piece: Stack) -> Option<Stack> {
    let (next, needed) = next_grade(piece.id)?;
    Some(match piece.progress + 1 {
        full if full >= needed => Stack {
            id: next,
            progress: 0,
            ..piece
        },
        progress => Stack { progress, ..piece },
    })
}

/// The piece as the highest of its kind that the hero may wear and `held` meteors reach, and how many
/// of them that takes. With too few for any, the lowest above it.
pub fn raise(piece: Stack, profession: Profession, level: u32, held: u32) -> Option<(Stack, u32)> {
    let gear = Gear::of(piece.id).filter(|_| can_bless(piece.id))?;
    let now = data::get().item(piece.id)?;
    let takes = |i: &Item| (meteors(i.level) - meteors(now.level)).div_ceil(400);
    let above = || {
        (data::get().all_items())
            .filter(|i| i.id / 1000 == now.id / 1000 && i.id % 10 == now.id % 10)
            .filter(|i| i.level > now.level && can_equip(profession, level, i.id, gear))
    };
    let next = above()
        .filter(|i| takes(i) <= held)
        .max_by_key(|i| i.level)
        .or_else(|| above().min_by_key(|i| i.level))?;
    let raised = Stack {
        id: next.id,
        ..piece
    };
    Some((raised, takes(next)))
}

/// The plus of a stone, if `id` is one.
pub fn stone(id: u32) -> Option<u32> {
    (730_001..=730_009).contains(&id).then(|| id - 730_000)
}

/// Whether two pieces are of one type: armor and hats of one kind, weapons for as many hands, and
/// other gear for one place.
fn alike(a: u32, b: u32) -> bool {
    let of = Gear::of(a);
    of == Gear::of(b)
        && match of {
            Some(Gear::Body | Gear::Head) => {
                let kind = |id| data::get().item(id).map(|i| &i.kind_key);
                kind(a) == kind(b)
            }
            Some(Gear::Right) => (is_two_handed(a), is_bow(a)) == (is_two_handed(b), is_bow(b)),
            _ => true,
        }
}

/// The points `minor` holds.
pub fn holds(minor: Stack) -> Option<u32> {
    let plus = stone(minor.id).unwrap_or(minor.plus);
    Some(steed::gives(plus)? + minor.points)
}

/// Why `minor` can't be joined into `major`, by a key of `text.toml`.
pub fn refuses(major: Stack, minor: Stack) -> Option<&'static str> {
    if !can_bless(major.id) {
        Some("join_wrong_item")
    } else if major.plus >= MAX_PLUS {
        Some("join_major_high")
    } else if stone(minor.id).is_none() && !(can_bless(minor.id) && alike(major.id, minor.id)) {
        Some("join_unlike")
    } else {
        match holds(minor) {
            None => Some("join_minor_high"),
            Some(0) => Some("join_minor_plain"),
            Some(_) => None,
        }
    }
}

/// `major` once `minor` is joined into it.
pub fn join(major: Stack, minor: Stack) -> Option<Stack> {
    if refuses(major, minor).is_some() {
        return None;
    }
    let (mut plus, mut points) = (major.plus, major.points + holds(minor)?);
    while plus < MAX_PLUS
        && let Some(needed) = steed::needs(plus).filter(|n| points >= *n)
    {
        points -= needed;
        plus += 1;
    }
    Some(Stack {
        plus,
        points: if plus == MAX_PLUS { 0 } else { points },
        bound: major.bound || minor.bound,
        ..major
    })
}

/// A piece as an item, stronger by its plus.
pub fn strong(piece: Stack) -> Option<&'static Item> {
    static MADE: LazyLock<Mutex<HashMap<(u32, u32), &'static Item>>> =
        LazyLock::new(Default::default);
    let plain = data::get().item(piece.id)?;
    if piece.plus == 0 {
        return Some(plain);
    }
    let mut made = MADE.lock().unwrap();
    Some(made.entry((piece.id, piece.plus)).or_insert_with(|| {
        let percent = 100 + PLUS_PERCENT * piece.plus;
        let mut item = plain.clone();
        for v in [
            &mut item.min_attack,
            &mut item.max_attack,
            &mut item.defense,
            &mut item.magic_attack,
            &mut item.magic_defense,
            &mut item.dodge,
        ] {
            *v *= percent as f32 / 100.0;
        }
        item.hp = (item.hp * percent + 50) / 100;
        if LIVELY.contains(&item.kind_key.as_str()) {
            item.hp += PLUS_LIFE * piece.plus;
        }
        Box::leak(Box::new(item))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(key: &str) -> Stack {
        Stack::new(data::get().items[key], 1)
    }

    #[test]
    fn a_piece_grows_with_its_hero() {
        let mut helmet = piece("bronze_helmet");
        let mut balls = 0;
        while let Some(next) = temper(helmet) {
            (helmet, balls) = (next, balls + 1);
            assert_eq!(Stack::from(<[u32; 3]>::from(helmet)), helmet);
        }
        assert_eq!((helmet.id % 10, balls), (9, 7));
        let (raised, took) = raise(helmet, Profession(20), 60, 100).unwrap();
        let level = |s: Stack| data::get().item(s.id).unwrap().level;
        assert!(raised.id % 10 == 9 && (50..=60).contains(&level(raised)));
        assert!((1..=15).contains(&took));
        let (step, needed) = raise(helmet, Profession(20), 60, 0).unwrap();
        assert!(needed > 0 && level(step) < level(raised));
    }

    #[test]
    fn two_of_a_plus_make_the_next_and_the_plus_makes_it_stronger() {
        let mut own = piece("bronze_helmet");
        assert_eq!(refuses(own, own), Some("join_minor_plain"));
        let one = Stack { plus: 1, ..own };
        own = join(join(own, one).unwrap(), piece("plus_stone_1")).unwrap();
        for plus in 1..MAX_PLUS {
            assert_eq!((own.plus, own.points), (plus, 0));
            // From +9 on a piece can't be the Minor.
            let minor = Stack {
                plus: plus.min(8),
                ..own
            };
            while own.plus == plus {
                own = join(own, minor).unwrap();
            }
            own.points = 0;
            assert_eq!(Stack::from(<[u32; 3]>::from(own)), own);
            assert!(strong(own).unwrap().defense > strong(Stack { plus, ..one }).unwrap().defense);
        }
        assert_eq!(join(own, one), None);
        assert_eq!(refuses(one, piece("van_sword")), Some("join_unlike"));
    }
}
