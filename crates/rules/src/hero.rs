//! A hero's numbers: what its profession, level and gear make of it.

use serde::{Deserialize, Serialize};

use crate::gear::{Gear, Inventory, is_arrow};

pub const MELEE_RANGE: i32 = 1;
/// A ghost shows this long after its hero fell.
pub const GHOST_MS: f64 = 3000.0;
/// The gesture of a hero sitting.
pub const SIT: u32 = 250;
/// The hair every hero has until heroes choose theirs.
pub const HAIR: u32 = 321;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Profession(pub u8);

impl Profession {
    pub fn meets(self, required: u8) -> bool {
        data::get().meets(self.0, required)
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

/// A hero's subclasses. Each gives its gift by its level; `suit` is whether the hero wears
/// the suit one of them has.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Subclasses {
    pub joined: Vec<Subclass>,
    pub suit: bool,
    pub study: u64,
}

impl Subclasses {
    pub fn get(&self, key: &str) -> Option<&Subclass> {
        self.joined.iter().find(|s| s.key == key)
    }

    /// The joined subclasses, as the data has them, and their levels.
    fn levels(&self) -> impl Iterator<Item = (&'static data::Subclass, u8)> + use<'_> {
        self.joined
            .iter()
            .filter_map(|j| Some((data::get().subclass(&j.key)?, j.level)))
    }

    /// What the subclasses give of `gift`.
    pub fn gift(&self, gift: data::Gift) -> u32 {
        self.levels()
            .filter(|(s, _)| s.gift == gift)
            .map(|(s, level)| s.gift_at(level))
            .sum()
    }

    /// The suit the hero wears, if it wears one.
    pub fn worn_suit(&self) -> Option<data::Suit> {
        self.suit
            .then(|| self.levels().find_map(|(s, _)| s.suit))
            .flatten()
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
    pub dodge: u32,
}

/// What a hero of `profession` at `level` wearing `worn` with `subclasses` has.
pub fn stats<'a>(
    profession: Profession,
    level: u32,
    worn: impl IntoIterator<Item = &'a data::Item>,
    subclasses: &Subclasses,
) -> Stats {
    let lvl = level.saturating_sub(1);
    let mana_scale = match profession.0 {
        132..=135 | 142..=145 => u32::from(profession.0 % 10 + 1),
        _ => 1,
    };
    let mut s = Stats {
        max_hp: 120 + lvl * 30,
        max_mp: (40 + lvl * 5) * mana_scale,
        min_attack: 5 + lvl * 2,
        max_attack: 10 + lvl * 3,
        defense: 5 + lvl,
        magic_attack: 0,
        magic_defense: 0,
        dodge: 0,
    };
    for item in worn {
        s.max_hp += item.hp;
        s.max_mp += item.mp;
        s.min_attack += item.min_attack;
        s.max_attack += item.max_attack;
        s.defense += item.defense;
        s.magic_attack += item.magic_attack;
        s.magic_defense += item.magic_defense;
        s.dodge += item.dodge;
    }
    let attack = subclasses.gift(data::Gift::Attack);
    s.min_attack += attack;
    s.max_attack += attack;
    s.magic_attack += attack;
    s.max_hp += subclasses.gift(data::Gift::MaxLife);
    s
}

/// The experience a level takes to the next.
pub fn level_exp(level: u32) -> u64 {
    let l = level.max(1) as u64;
    100 * l * l
}

pub const MAX_LEVEL: u32 = 140;

/// The level and experience `exp` more makes of `level` and `exp`.
pub fn gain_exp(level: u32, exp: u64, more: u64) -> (u32, u64) {
    let (mut level, mut exp) = (level, exp.saturating_add(more));
    while level < MAX_LEVEL && exp >= level_exp(level) {
        exp -= level_exp(level);
        level += 1;
    }
    if level >= MAX_LEVEL {
        exp = exp.min(level_exp(level) - 1);
    }
    (level, exp)
}

const GEAR_FOR_POWER: [Gear; 9] = [
    Gear::Head,
    Gear::Body,
    Gear::Right,
    Gear::Left,
    Gear::Neck,
    Gear::Ring,
    Gear::Boots,
    Gear::Steed,
    Gear::Crop,
];

/// Its level and a point for each grade of what it wears above normal.
pub fn battle_power(level: u32, inv: &Inventory) -> u32 {
    level
        + GEAR_FOR_POWER
            .iter()
            .filter_map(|&gear| inv.worn(gear))
            .filter(|&id| !is_arrow(id))
            .map(|id| (id % 10).saturating_sub(5))
            .sum::<u32>()
}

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

/// How a hero dressed in `inv` looks.
pub fn look(inv: &Inventory) -> Look {
    let round = |id: u32| id / 10 * 10;
    let right = inv.worn(Gear::Right);
    let left = inv.worn(Gear::Left).filter(|&id| !is_arrow(id));
    let solo = |id| match id / 1000 {
        611 => 675,
        613 => 677,
        kind => kind,
    };
    let stance = match (right, left) {
        (Some(r), Some(l)) if Gear::of(l) == Some(Gear::Left) => match r / 10_000 {
            40..=49 | 56 => 700 + r / 10_000,
            _ => solo(r),
        },
        (Some(r), Some(l)) => Gear::dual_stance(r, l).unwrap_or(solo(r)),
        (Some(r), None) => solo(r),
        (None, Some(_)) => 700,
        _ => 0,
    };
    let garment = inv.worn(Gear::Garment);
    let hair = garment.and_then(|id| data::get().item(id)?.hair);
    Look {
        body: 3,
        armor: garment.or(inv.worn(Gear::Body)).map_or(0, round),
        head: match hair {
            Some(hair) => 119_000 + hair,
            None => inv.worn(Gear::Head).map_or(119_000 + HAIR, round),
        },
        stance,
        // An accessory shows instead of what it dresses.
        right: right.map(|w| inv.worn(Gear::RightAccessory).unwrap_or(w)),
        left: left.map(|w| inv.worn(Gear::LeftAccessory).unwrap_or(w)),
        mount: None,
    }
}

/// Puts `look` on mount `mount_id` (`mount.dbc` key).
fn mounted_look(mut look: Look, mount_id: u32) -> Look {
    look.mount = Some(mount_id);
    look
}

/// Path of Shadow's suit (SuitType 1005–1008 and CPlayer::GetOffsetOfStatusSuit) over `look`.
fn shadow_look(mut look: Look, power: u32) -> Look {
    let tier = [200, 300, 370]
        .into_iter()
        .filter(|&threshold| power >= threshold)
        .count();
    look.armor = 899_050 + tier as u32 * 10;
    look.head = if tier == 0 { 119_357 } else { 119_000 + HAIR };
    look
}

/// How a hero looks after ghost, transformation, Path of Shadow, its subclass's suit (the
/// Performer's), and mount overrides.
pub fn effective_look(
    inv: &Inventory,
    ghost: bool,
    transform: Option<u32>,
    shadow: bool,
    mounted: bool,
    power: u32,
    subclasses: &Subclasses,
) -> Look {
    let mut dressed = look(inv);
    if let Some(suit) = subclasses.worn_suit() {
        dressed.armor = suit.armor;
        dressed.head = 119_000 + suit.hair;
    }
    if ghost {
        return Look::ghost(dressed.body);
    }
    if let Some(body) = transform {
        return Look::monster(body);
    }
    let mut out = if shadow {
        shadow_look(dressed, power)
    } else {
        dressed
    };
    if mounted && let Some(steed) = inv.steed() {
        out = mounted_look(out, crate::gear::steed_mount_id(steed));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gear::{Spot, Stack};

    #[test]
    fn gain_exp_is_associative_bounded_and_overflow_safe() {
        let mut rng = crate::Rng::new(0x4001);
        for _ in 0..1000 {
            let level = rng.range(1, 145) as u32;
            let cap = level_exp(level);
            let exp = if cap > 0 { rng.next_u64() % cap } else { 0 };
            let a = rng.next_u64() % 50_000;
            let b = rng.next_u64() % 50_000;

            let (l1, e1) = gain_exp(level, exp, a);
            let (l2, e2) = gain_exp(l1, e1, b);
            let (ls, es) = gain_exp(level, exp, a + b);
            assert_eq!((l2, e2), (ls, es));
            assert!(l2 <= MAX_LEVEL.max(level));
            assert!(e2 < level_exp(l2));
        }
        // Extreme u64::MAX must never panic or loop infinitely.
        let (l, e) = gain_exp(1, 0, u64::MAX);
        assert_eq!(l, MAX_LEVEL);
        assert!(e < level_exp(l));
    }

    #[test]
    fn stats_battle_power_and_effective_look_invariants() {
        let mut rng = crate::Rng::new(0x4002);
        let profs = [10u8, 20, 40, 50, 60, 70, 100];
        for _ in 0..300 {
            let p = Profession(profs[rng.usize(profs.len())]);
            let l1 = rng.range(1, 130) as u32;
            let l2 = l1 + rng.range(0, 10) as u32;
            let s1 = stats(p, l1, std::iter::empty(), &Subclasses::default());
            let s2 = stats(p, l2, std::iter::empty(), &Subclasses::default());
            assert!(
                s2.max_hp >= s1.max_hp
                    && s2.max_mp >= s1.max_mp
                    && s2.min_attack >= s1.min_attack
                    && s2.max_attack >= s1.max_attack
            );

            let mut inv = Inventory::default();
            inv.set(
                Spot::Worn(Gear::Right),
                Some(Stack {
                    id: 500209,
                    amount: 1,
                }),
            );
            let bp_no_arrow = battle_power(l1, &inv);
            assert!(bp_no_arrow >= l1);
            inv.set(
                Spot::Worn(Gear::Left),
                Some(Stack {
                    id: 1050000,
                    amount: 50,
                }),
            );
            assert_eq!(battle_power(l1, &inv), bp_no_arrow);

            // Precedence: ghost > transform > shadow + mount.
            inv.set(
                Spot::Worn(Gear::Steed),
                Some(Stack {
                    id: 300089,
                    amount: 1,
                }),
            );
            assert!(
                effective_look(
                    &inv,
                    true,
                    Some(200),
                    true,
                    true,
                    400,
                    &Subclasses::default()
                )
                .is_ghost()
            );
            assert_eq!(
                effective_look(
                    &inv,
                    false,
                    Some(200),
                    true,
                    true,
                    400,
                    &Subclasses::default()
                )
                .body,
                200
            );
            let mounted_shadow =
                effective_look(&inv, false, None, true, true, 400, &Subclasses::default());
            assert!(mounted_shadow.mount.is_some());
            assert!(mounted_shadow.armor >= 899_050);
        }
    }
}
