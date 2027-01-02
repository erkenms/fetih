//! A hero's numbers: what its profession, level and gear make of it.

use std::ops::RangeInclusive;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use data::Gift;

use crate::gear::{Gear, Inventory, dressed, is_arrow};
use crate::tower::Tower;
use crate::tree::{Gifts, Tree};

pub const MELEE_RANGE: i32 = 1;
/// A ghost shows this long after its hero fell.
pub const GHOST_MS: f64 = 3000.0;
/// As fast as a walk: 3 cells in 20 frames of 30 ms.
pub const GHOST_CELL_MS: f64 = 200.0;
/// The gesture of a hero sitting.
pub const SIT: u32 = 250;
/// The hair every hero has until heroes choose theirs.
pub const HAIR: u32 = 321;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Profession(pub u8);

impl Profession {
    pub fn meets(self, required: u8) -> bool {
        data::get().meets(self.0, required)
    }

    /// The ranks its next promotion may lead to, none past the last: a taoist's second asks
    /// for a path, water or fire.
    pub fn promotions(self) -> Vec<&'static data::Profession> {
        let next = match self.0 {
            101 => vec![132, 142],
            id if usize::from(id % 10) < data::get().promotions.ranks.len() => vec![id + 1],
            _ => Vec::new(),
        };
        next.into_iter()
            .filter_map(|id| data::get().profession(id))
            .collect()
    }

    pub(crate) fn offhand_open(self) -> bool {
        // CPlayer::IsItemPositionWeaponLOpen.
        matches!(self.0, 12..=15 | 21..=25 | 40..=45 | 50..=55 | 62..=65 | 72..=75)
    }

    pub(crate) fn dual_wields(self) -> bool {
        self.offhand_open() && matches!(self.0 / 10, 1 | 4..=7)
    }
}

/// A subclass a hero joined: its `subclasses.toml` key and level.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Subclass {
    pub key: String,
    pub level: u8,
}

/// A hero's subclasses. Each gives its gift by its level.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Subclasses {
    pub joined: Vec<Subclass>,
    pub study: u64,
}

impl Subclasses {
    /// A hero joins from this level on (`req_lv`).
    pub const LEVEL: u32 = 70;
    /// The study points that reaching each level from `LEVEL` on gives.
    pub const STUDY: u32 = 1000;

    pub fn get(&self, key: &str) -> Option<&Subclass> {
        self.joined.iter().find(|s| s.key == key)
    }

    /// The joined subclasses, as the data has them, and their levels.
    fn levels(&self) -> impl Iterator<Item = (&'static data::Subclass, u8)> + use<'_> {
        self.joined
            .iter()
            .filter_map(|j| Some((data::get().subclass(&j.key)?, j.level)))
    }

    /// The study points for `key`'s next level, if the hero has them.
    pub fn raise_cost(&self, key: &str) -> Option<u64> {
        let (data, joined) = (data::get().subclass(key)?, self.get(key)?);
        let cost = data.study_from(joined.level)?;
        (self.study >= cost).then_some(cost)
    }

    /// The dances the hero may do, by the levels of its subclasses.
    pub fn dances(&self) -> impl Iterator<Item = &'static data::Dance> + use<'_> {
        self.levels()
            .flat_map(|(s, level)| s.dances.iter().filter(move |d| d.level <= level))
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stats {
    pub max_hp: u32,
    pub max_mp: u32,
    pub min_attack: u32,
    pub max_attack: u32,
    pub defense: u32,
    pub magic_attack: u32,
    pub magic_defense: u32,
    /// In 1,000.
    pub dodge: u32,
}

impl Stats {
    /// So many percent of the magic attack: what a spell hurts, heals or shields.
    pub fn magic(&self, percent: u32) -> u32 {
        (u64::from(self.magic_attack) * u64::from(percent) / 100).max(1) as u32
    }
}

/// What `subclasses` and `tree` give a hero wearing `worn`.
pub fn gifts<'a>(
    subclasses: &Subclasses,
    tree: &Tree,
    worn: impl IntoIterator<Item = &'a data::Item>,
) -> Gifts {
    let mut gifts = tree.gifts(worn);
    for (s, level) in subclasses.levels() {
        gifts[s.gift] += s.gift_at(level) as i32;
    }
    gifts
}

/// What a hero of `profession` at `level` wearing `worn` with `subclasses`, `tree` and `tower` has.
pub fn stats<'a>(
    profession: Profession,
    level: u32,
    worn: impl IntoIterator<Item = &'a data::Item>,
    subclasses: &Subclasses,
    tree: &Tree,
    tower: &Tower,
) -> Stats {
    stats_and_gifts(profession, level, worn, subclasses, tree, tower).0
}

/// Both [`stats`] and [`gifts`] in one pass over `worn`, `subclasses`, `tree` and `tower`.
pub fn stats_and_gifts<'a>(
    profession: Profession,
    level: u32,
    worn: impl IntoIterator<Item = &'a data::Item>,
    subclasses: &Subclasses,
    tree: &Tree,
    tower: &Tower,
) -> (Stats, Gifts) {
    let mut stack = [None::<&'a data::Item>; crate::gear::WORN_SLOTS];
    let mut len = 0;
    let mut extra = Vec::new();
    for item in worn {
        if len < stack.len() {
            stack[len] = Some(item);
            len += 1;
        } else {
            extra.push(item);
        }
    }
    let items = || {
        stack[..len]
            .iter()
            .flatten()
            .copied()
            .chain(extra.iter().copied())
    };
    let mut gifts = gifts(subclasses, tree, items());
    gifts[Gift::MaxLife] += tower.power() as i32 * 3;
    gifts[Gift::Attack] += tower.power() as i32 / 5;
    let gift = |g| i64::from(gifts[g]);
    let lvl = level.saturating_sub(1);
    let mana_scale = match profession.0 {
        132..=135 | 142..=145 => u32::from(profession.0 % 10 + 3),
        100 | 101 => 3,
        _ => 1,
    };
    let mut s = Stats {
        max_hp: 600 + lvl * 5,
        max_mp: (40 + lvl * 5) * mana_scale,
        min_attack: 40 + lvl / 4,
        max_attack: 44 + lvl / 4,
        defense: 0,
        magic_attack: 0,
        magic_defense: 0,
        dodge: 0,
    };
    let mut sums = [0.0; 6];
    for item in items() {
        s.max_hp += item.hp;
        s.max_mp += item.mp;
        for (sum, of) in sums.iter_mut().zip([
            item.min_attack,
            item.max_attack,
            item.defense,
            item.magic_attack,
            item.magic_defense,
            item.dodge * 10.0,
        ]) {
            *sum += of;
        }
    }
    let [least, most, defense, magic_attack, magic_defense, dodge] = sums.map(|v| v.round() as u32);
    s.min_attack += least;
    s.max_attack += most;
    (s.defense, s.magic_attack) = (defense, magic_attack);
    (s.magic_defense, s.dodge) = (magic_defense, dodge);
    // Flat bonuses, then percents of the sum.
    let grow = |v: u32, flat: i64, percent: Gift, least: i64| {
        ((i64::from(v) + flat) * (100 + gift(percent)).max(0) / 100).max(least) as u32
    };
    s.max_hp = grow(s.max_hp, gift(Gift::MaxLife), Gift::LifePercent, 1);
    s.max_mp = grow(s.max_mp, gift(Gift::MaxMana), Gift::ManaPercent, 0);
    s.defense = grow(s.defense, gift(Gift::Defense), Gift::DefensePercent, 0);
    let turned = |v: u32, to: Gift| i64::from(v) * gift(to) / 100;
    let attack = gift(Gift::Attack)
        + gift(Gift::PhysicalAttack)
        + turned(s.max_hp, Gift::LifeToAttack)
        + turned(s.defense, Gift::DefenseToAttack);
    s.min_attack = grow(s.min_attack, attack, Gift::PhysicalAttackPercent, 1);
    s.max_attack = grow(s.max_attack, attack, Gift::PhysicalAttackPercent, 1).max(s.min_attack);
    let healing = gift(Gift::HealingPower).max(0) * gift(Gift::HealingToMagic) / 100;
    let magic = gift(Gift::Attack)
        + gift(Gift::MagicAttack)
        + turned(s.max_mp, Gift::ManaToMagic)
        + i64::from(s.magic_attack) * healing / 100;
    s.magic_attack = grow(s.magic_attack, magic, Gift::MagicAttackPercent, 0);
    s.magic_defense = grow(
        s.magic_defense,
        gift(Gift::MagicDefense),
        Gift::MagicDefensePercent,
        0,
    );
    s.dodge = (i64::from(s.dodge) + gift(Gift::Dodge) * 10).clamp(0, MOST_DODGE) as u32;
    (s, gifts)
}

/// What a blow of `damage` leaves through `defense`: 100 defense halves it, 300 quarters it.
pub fn mitigate(damage: u32, defense: u32) -> u32 {
    (u64::from(damage) * 100 / (100 + u64::from(defense))).max(1) as u32
}

/// The experience a level takes to the next, in kills of plain monsters of that level: 100 at
/// first, and from 40 on 20,000, for a bot must gain little. The captain's jars give the rest.
/// Above the highest ground the kills are of its monsters.
pub fn level_exp(level: u32) -> u64 {
    static TOP: LazyLock<u32> = LazyLock::new(|| data::get().top_ground());
    let level = level.max(1);
    let kills = 100.0 * 200f64.powf((f64::from(level) - 1.0) / 39.0).min(200.0);
    kills as u64 * u64::from(data::tower::exp(level.min(*TOP)))
}

pub const MAX_LEVEL: u32 = 140;

/// Whatever a hero wears and learned, two plain blows of five still find it.
const MOST_DODGE: i64 = 600;

/// How a role looks: its body, what it wears and how it holds its weapons.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Look {
    pub body: u32,
    pub armor: u32,
    pub head: u32,
    pub stance: u32,
    pub right: Option<u32>,
    pub left: Option<u32>,
    #[serde(default)]
    pub mount: Option<u32>,
}

impl Look {
    /// `Life.Mesh`: the ghost is a body of its own, 98 for men and 99 for women.
    pub fn ghost(body: u32) -> Look {
        let ghost = if body % 10 < 3 { 99 } else { 98 };
        Look {
            body: ghost,
            armor: 0,
            head: 0,
            stance: 0,
            right: None,
            left: None,
            mount: None,
        }
    }

    pub fn is_ghost(self) -> bool {
        matches!(self.body, 98 | 99)
    }

    pub const FACE_PRICE: u32 = 500;
    pub const HAIR_PRICE: u32 = 500;
    /// Client hair color digits (`c3/hair/00{body}119{color}{style}`):
    /// 3 black, 4 white, 5 red, 6 brown, 7 green, 8 blue, 9 violet.
    pub const HAIR_COLORS: [u32; 7] = [3, 4, 5, 6, 7, 8, 9];
    /// Hair styles present in `ini/armet.dbc` for all four body types and all seven colors.
    pub const HAIR_STYLES: &[u32] = &[
        10, 11, 12, 13, 14, 15, 16, 17, 21, 22, 23, 24, 25, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39,
        40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 56, 70, 71, 72, 73, 74,
    ];

    /// Hair color digit for a dye item (`1060030`..=`1060090`).
    /// The client texture digits run reversed from dye item IDs after black.
    pub fn dye_color(item_id: u32) -> Option<u32> {
        match item_id {
            1_060_030 => Some(3), // black
            1_060_040 => Some(9), // violet
            1_060_050 => Some(8), // blue
            1_060_060 => Some(7), // green
            1_060_070 => Some(6), // brown
            1_060_080 => Some(5), // red
            1_060_090 => Some(4), // white
            _ => None,
        }
    }

    pub fn resolved_hair(hair: u32) -> u32 {
        if hair == 0 { HAIR } else { hair }
    }

    pub fn valid_hair(hair: u32) -> bool {
        Self::HAIR_COLORS.contains(&(hair / 100)) && Self::HAIR_STYLES.contains(&(hair % 100))
    }

    pub fn is_female(body: u32) -> bool {
        matches!(body, 1 | 2 | 99)
    }

    pub fn default_face(body: u32) -> u16 {
        if Self::is_female(body) { 201 } else { 1 }
    }

    pub fn resolved_face(body: u32, face: u16) -> u16 {
        if face == 0 {
            Self::default_face(body)
        } else {
            face
        }
    }

    /// The avatars (`playerface` IDs) of men and of women that only one class has, by the tens of
    /// its professions, or at 0 those open to all. The monk's and the pirate's are so in the
    /// original's `Common.ini`; the ninja's masks are open to all there,
    /// and it never offers 360 to 363.
    const FACES: [(u8, [&[RangeInclusive<u16>]; 2]); 4] = [
        (
            0,
            [
                &[1..=102, 134..=153, 360..=360, 362..=362],
                &[201..=290, 325..=344, 361..=361],
            ],
        ),
        (5, [&[103..=107], &[291..=295]]),
        (6, [&[109..=113, 129..=133, 363..=363], &[300..=304, 320..=324]]),
        (7, [&[154..=163], &[345..=354]]),
    ];

    /// The avatars of every class, men's and women's.
    pub fn all_faces() -> impl Iterator<Item = u16> {
        let lists = Self::FACES.into_iter().flat_map(|(_, faces)| faces);
        lists.flat_map(|faces| faces.iter().cloned().flatten())
    }

    /// The avatars that only the class of `tens` has, or at 0 those open to all.
    pub fn class_faces(female: bool, tens: u8) -> impl Iterator<Item = u16> {
        let of = Self::FACES.into_iter().filter(move |of| of.0 == tens);
        of.flat_map(move |(_, faces)| faces[usize::from(female)].iter().cloned().flatten())
    }

    /// The avatars that a hero can have, its class's own first.
    pub fn faces(body: u32, profession: u8) -> impl Iterator<Item = u16> {
        let female = Self::is_female(body);
        Self::class_faces(female, profession / 10).chain(Self::class_faces(female, 0))
    }

    /// A monster's body, for a hero that took its form.
    pub fn monster(body: u32) -> Look {
        Look {
            body,
            armor: 0,
            head: 0,
            stance: 0,
            right: None,
            left: None,
            mount: None,
        }
    }
}

/// The countries whose flag a hero can show (`Nationality.ini`'s), by ISO 3166's three letters.
pub const COUNTRIES: [&str; 51] = [
    "are", "arg", "aus", "bel", "bra", "can", "chn", "col", "cri", "cze", "deu", "dnk", "dom",
    "egy", "esp", "est", "fin", "fra", "gbr", "hkg", "idn", "ind", "isr", "ita", "jpn", "kwt",
    "lka", "ltu", "mex", "mkd", "mys", "nld", "nor", "nzl", "per", "phl", "pol", "pri", "prt",
    "pse", "qat", "rou", "rus", "sau", "sgp", "swe", "tha", "tur", "usa", "ven", "vnm",
];

/// How a hero holding `right` and `left` (never arrows) stands.
pub fn stance(right: Option<u32>, left: Option<u32>) -> u32 {
    let solo = |id| match id / 1000 {
        611 => 675,
        613 => 677,
        614 => 678,
        616 => 679,
        kind => kind,
    };
    match (right, left) {
        (Some(r), Some(l)) if Gear::of(l) == Some(Gear::Left) => match r / 10_000 {
            40..=49 | 56 => 700 + r / 10_000,
            _ => solo(r),
        },
        (Some(r), Some(l)) => Gear::dual_stance(r, l).unwrap_or(solo(r)),
        (Some(r), None) => solo(r),
        (None, Some(_)) => 700,
        _ => 0,
    }
}

/// Whether headgear `id` has a model of its own (`armet.dbc`); the hair shows under the rest:
/// earrings, hoods, headbands and the lower coronets.
fn covers_hair(id: u32) -> bool {
    matches!(id / 1000, 111..=114 | 144) || (118_110..119_000).contains(&id)
}

/// How a hero of `body` (`Look::body`) with `hair` dressed in `inv` looks.
pub fn look(inv: &Inventory, body: u32, hair: u32) -> Look {
    let round = |id: u32| id / 10 * 10;
    let weapon = |hand| {
        let id = inv.in_hand(hand).filter(|&id| !is_arrow(id))?;
        // Every family numbers its levels and qualities alike.
        match inv.epic.filter(|_| Gear::of(id) == Some(Gear::Right)) {
            Some(family) => Some(family * 1000 + id % 1000),
            None => Some(id),
        }
    };
    let right = weapon(Gear::Right);
    let left = weapon(Gear::Left);
    let show = |id, hand| match (inv.epic, inv.held_from(hand)) {
        (None, Some(Gear::Right)) => dressed(inv.worn(Gear::RightAccessory), id),
        (None, Some(_)) => dressed(inv.worn(Gear::LeftAccessory), id),
        _ => id,
    };
    let garment = inv.worn(Gear::Garment);
    let garment_hair = garment.and_then(|id| data::get().item(id)?.hair);
    Look {
        body,
        armor: garment.or(inv.worn(Gear::Body)).map_or(0, round),
        head: match garment_hair {
            Some(h) => 119_000 + h,
            None => inv
                .worn(Gear::Head)
                .filter(|&id| covers_hair(id))
                .map_or(119_000 + Look::resolved_hair(hair), round),
        },
        stance: stance(right, left),
        right: right.map(|w| show(w, Gear::Right)),
        left: left.map(|w| show(w, Gear::Left)),
        mount: None,
    }
}

/// The assassin's suit an archer with a knife in hand wears (SuitType 1005,
/// `CPlayer::GetOffsetOfStatusSuit`).
pub const SHADOW_ARMOR: u32 = 899_050;

/// The four Flower Fairy suits (`suittype.dat` 1000..=1003): `(armor, head)` for
/// Rose, Lily, Orchid, and Tulip.
pub const FLOWER_SUITS: [(u32, u32); 4] = [
    (899_000, 119_352),
    (899_010, 119_353),
    (899_020, 119_354),
    (899_030, 119_355),
];

/// Which Flower Fairy suit wears `armor`, if any.
pub fn flower_suit_of(armor: u32) -> Option<data::Present> {
    let i = FLOWER_SUITS.iter().position(|&(a, _)| a == armor)?;
    Some(data::Present::to(true)[i])
}

fn shadow_look(mut look: Look) -> Look {
    look.armor = SHADOW_ARMOR;
    look.head = 119_357;
    look
}

fn flower_look(mut look: Look, flower: data::Present) -> Look {
    let (armor, head) = FLOWER_SUITS[flower.index()];
    look.armor = armor;
    look.head = head;
    look
}

/// How a hero looks after ghost, Flower Fairy suit, assassin's suit, and mount overrides.
pub fn effective_look(
    inv: &Inventory,
    body: u32,
    hair: u32,
    ghost: bool,
    mounted: bool,
    flower_suit: Option<data::Present>,
) -> Look {
    let dressed = look(inv, body, hair);
    if ghost {
        return Look::ghost(dressed.body);
    }
    let mut out = if let Some(flower) =
        flower_suit.filter(|f| Look::is_female(body) && f.for_woman())
    {
        flower_look(dressed, flower)
    } else if inv.knife().is_some() {
        shadow_look(dressed)
    } else {
        dressed
    };
    if mounted && let Some(steed) = inv.steed() {
        out.mount = Some(crate::gear::steed_mount_id(steed));
    }
    out
}

/// Whether a hero's name can have `c`: Latin letters only, and none that passes for another.
pub fn in_name(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || c.is_alphabetic() && ('À'..='ž').contains(&c) && !matches!(c, 'ĸ' | 'ŉ')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gear::{Spot, Stack};

    #[test]
    fn stats_and_effective_look_invariants() {
        let mut rng = crate::Rng::new(0x4002);
        let profs = [10u8, 20, 40, 50, 60, 70, 100];
        for _ in 0..300 {
            let p = Profession(profs[rng.usize(profs.len())]);
            let l1 = rng.range(1, 130) as u32;
            let l2 = l1 + rng.range(0, 10) as u32;
            let bare = |level| {
                let none = std::iter::empty();
                stats(
                    p,
                    level,
                    none,
                    &Subclasses::default(),
                    &Tree::default(),
                    &Tower::default(),
                )
            };
            let (s1, s2) = (bare(l1), bare(l2));
            assert!(
                s2.max_hp >= s1.max_hp
                    && s2.max_mp >= s1.max_mp
                    && s2.min_attack >= s1.min_attack
                    && s2.max_attack >= s1.max_attack
            );

            let mut inv = Inventory::default();
            let mut wear = |gear, id, amount| {
                inv.set(Spot::Worn(gear), Some(Stack::new(id, amount)));
                inv
            };
            wear(Gear::Right, 500209, 1);
            wear(Gear::Left, 1050000, 50);
            // Precedence: ghost > Flower Fairy suit > shadow + mount.
            let mounted = wear(Gear::Steed, 300172, 1);
            assert!(effective_look(&mounted, 3, 0, true, true, None).is_ghost());
            let inv = wear(Gear::Right, 613003, 1);
            let mounted_shadow = effective_look(&inv, 3, 0, false, true, None);
            assert!(mounted_shadow.mount.is_some());
            assert_eq!(mounted_shadow.armor, SHADOW_ARMOR);
            let fairy = effective_look(&inv, 1, 0, false, false, Some(data::Present::RedRose));
            assert_eq!(fairy.armor, FLOWER_SUITS[0].0);
            assert_eq!(fairy.head, FLOWER_SUITS[0].1);
        }
    }
}
