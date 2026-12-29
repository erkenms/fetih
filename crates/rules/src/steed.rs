//! Breeding: a minor steed gives its lineage, and a tenth of its colour, to a major one.

use std::sync::LazyLock;

use data::MAX_LINEAGE;

use crate::gear::{Stack, is_steed, steed_lineage};

/// What a minor steed gives, by its lineage; higher ones can't be one. A plain one, which the
/// shops sell, gives only its colour.
const GIVES: [u32; 9] = [0, 10, 40, 120, 360, 1080, 3240, 9720, 29160];
/// What each lineage needs for the next, fewer after +9 as in the client.
const NEEDS: [u32; MAX_LINEAGE as usize] = [
    20, 20, 80, 240, 720, 2160, 6480, 19440, 58320, 2700, 5500, 9000,
];

/// Every breed at lineage +0: `(id, colour, rare)`.
static BREEDS: LazyLock<Vec<(u32, [u8; 3], bool)>> = LazyLock::new(|| {
    let mut breeds: Vec<_> = data::get()
        .all_items()
        .filter(|i| is_steed(i.id) && steed_lineage(i.id) == 0)
        .map(|i| (i.id, i.colour, i.rare))
        .collect();
    breeds.sort_unstable_by_key(|&(id, ..)| id);
    breeds
});

/// What a steed of `lineage` needs for the next, if there is one.
pub fn needs(lineage: u32) -> Option<u32> {
    NEEDS.get(lineage as usize).copied()
}

/// What a minor steed of `lineage` gives, if it can be one.
pub fn gives(lineage: u32) -> Option<u32> {
    GIVES.get(lineage as usize).copied()
}

/// Red, blue and green.
pub fn colour(steed: Stack) -> [u8; 3] {
    match steed.colour {
        [0, 0, 0] => data::get().item(steed.id).map_or([0; 3], |i| i.colour),
        colour => colour,
    }
}

/// As the client works it out (`CDlgMountAppend::UpdateAppendInfoPV`).
fn mix(major: [u8; 3], minor: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| (u32::from(major[i]) * 90 / 100 + u32::from(minor[i]) / 10) as u8)
}

fn breed_of(colour: [u8; 3]) -> u32 {
    let off = |c: [u8; 3]| -> u32 {
        let d0 = u32::from(c[0].abs_diff(colour[0]));
        let d1 = u32::from(c[1].abs_diff(colour[1]));
        let d2 = u32::from(c[2].abs_diff(colour[2]));
        d0 * d0 + d1 * d1 + d2 * d2
    };
    BREEDS
        .iter()
        .copied()
        .filter(|&(_, c, rare)| !rare || c == colour)
        .min_by_key(|&(_, c, _)| off(c))
        .expect("no steeds")
        .0
}

/// What a saddle is changed for: the `n`th of the common breeds, at +1.
pub fn for_saddle(n: usize) -> Stack {
    let common = || BREEDS.iter().filter(|b| !b.2);
    let id = common()
        .cycle()
        .nth(n % common().count())
        .expect("no steeds")
        .0;
    Stack {
        bound: true,
        ..Stack::new(id + 1, 1)
    }
}

/// Why `minor` can't be bred into `major`, by a key of `text.toml`.
pub fn refuses(major: Stack, minor: Stack) -> Option<&'static str> {
    let minor = steed_lineage(minor.id);
    if gives(minor).is_none() {
        Some("breed_minor_high")
    } else if steed_lineage(major.id) < minor {
        Some("breed_major_low")
    } else {
        None
    }
}

/// `major` once `minor` is bred into it: of its own breed and colour, or else of the `new` one.
pub fn breed(major: Stack, minor: Stack, new: bool) -> Option<Stack> {
    if !is_steed(major.id) || !is_steed(minor.id) {
        return None;
    }
    let major_lineage = steed_lineage(major.id);
    let minor_lineage = steed_lineage(minor.id);
    let gain = gives(minor_lineage)?;
    if major_lineage < minor_lineage || (!new && (gain == 0 || major_lineage == MAX_LINEAGE)) {
        return None;
    }
    let mut lineage = major_lineage;
    let mut progress = major.progress + gain;
    while let Some(needed) = needs(lineage).filter(|n| progress >= *n) {
        progress -= needed;
        lineage += 1;
    }
    let (id, colour) = if new {
        let colour = mix(colour(major), colour(minor));
        (breed_of(colour), colour)
    } else {
        (major.id - major_lineage, major.colour)
    };
    Some(Stack {
        id: id + lineage,
        colour,
        progress: if lineage == MAX_LINEAGE { 0 } else { progress },
        bound: major.bound || minor.bound,
        ..major
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steed(key: &str) -> Stack {
        Stack::new(data::get().items[key], 1)
    }

    /// `major` with each of `minors` bred into it, this many times.
    fn bred(major: Stack, minors: &[(Stack, u32)]) -> Stack {
        minors.iter().fold(major, |major, &(minor, times)| {
            (0..times).fold(major, |major, _| breed(major, minor, true).unwrap())
        })
    }

    #[test]
    fn the_players_recipes_give_their_breeds() {
        let [m, w, b] = ["maroon_steed", "white_steed", "black_steed"].map(steed);
        for (breed, major, minors) in [
            ("tawny_steed", m, &[(w, 1)][..]),
            ("khaki_steed", m, &[(w, 3)]),
            ("moon_steed", m, &[(w, 5)]),
            ("mortar_steed", w, &[(b, 2)]),
            ("pine_steed", w, &[(b, 4)]),
            ("lilac_steed", b, &[(w, 4), (b, 1)]),
            ("agate_steed", b, &[(w, 1), (m, 3)]),
            ("golden_steed", b, &[(m, 1), (w, 1), (m, 5), (w, 3)]),
            ("jade_steed", w, &[(m, 1), (w, 15), (m, 1)]),
        ] {
            let bred = bred(major, minors);
            assert_eq!(bred.id - steed_lineage(bred.id), data::get().items[breed]);
        }
        assert_eq!(colour(bred(m, &[(w, 1)])), [229, 160, 15]);
    }

    #[test]
    fn two_of_a_lineage_raise_one_of_it_and_the_breed_is_kept_if_asked() {
        let maroon = steed("maroon_steed");
        for lineage in 1..9 {
            let own = Stack::new(maroon.id + lineage, 1);
            let half = breed(own, own, false).unwrap();
            assert_eq!((half.id, half.colour), (own.id, [0; 3]));
            assert_eq!(half.progress * 2, needs(lineage).unwrap());
            let next = breed(half, own, false).unwrap();
            assert_eq!((next.id, next.progress), (own.id + 1, 0));
        }
        let top = Stack::new(maroon.id + MAX_LINEAGE, 1);
        assert_eq!(breed(top, maroon, false), None);
        assert_eq!(breed(maroon, top, true), None);
    }
}
