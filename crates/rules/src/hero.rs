//! A hero's numbers: what its profession, level and gear make of it.

use serde::{Deserialize, Serialize};

use crate::gear::{Gear, Inventory, is_arrow};

pub const MAX_STAMINA: u32 = 100;
pub const MELEE_RANGE: i32 = 1;
/// The hair every hero has until heroes choose theirs.
/// A ghost shows this long after its hero fell.
pub const GHOST_MS: f64 = 3000.0;
/// The gesture of a hero sitting.
pub const SIT: u32 = 250;
pub const HAIR: u32 = 321;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Profession(pub u8);

impl Profession {
    pub fn meets(self, required: u8) -> bool {
        data::get().meets(self.0, required)
    }

    pub fn offhand_open(self) -> bool {
        // CPlayer::IsItemPositionWeaponLOpen.
        matches!(self.0, 12..=15 | 21..=25 | 40..=45 | 50..=55 | 62..=65 | 72..=75)
    }

    pub fn dual_wields(self) -> bool {
        self.offhand_open() && matches!(self.0 / 10, 1 | 4..=7)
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

/// What a hero of `profession` at `level` wearing `worn` has.
pub fn stats<'a>(profession: Profession, level: u32, worn: impl IntoIterator<Item = &'a data::Item>) -> Stats {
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

const GEAR_FOR_POWER: [Gear; 9] = [Gear::Head, Gear::Body, Gear::Right, Gear::Left, Gear::Neck, Gear::Ring, Gear::Boots, Gear::Steed, Gear::Crop];

/// Its level and a point for each grade of what it wears above normal.
pub fn battle_power(level: u32, inv: &Inventory) -> u32 {
    level + GEAR_FOR_POWER.iter().filter_map(|&gear| inv.worn(gear))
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
        Look { body: ghost, armor: 0, head: 0, stance: 0, right: None, left: None, mount: None }
    }

    pub fn is_ghost(self) -> bool {
        matches!(self.body, 98 | 99)
    }

    /// A monster's body, for a hero that took its form.
    pub fn monster(body: u32) -> Look {
        Look { body, armor: 0, head: 0, stance: 0, right: None, left: None, mount: None }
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
    Look {
        body: 3,
        armor: inv.worn(Gear::Body).map_or(0, round),
        head: inv.worn(Gear::Head).map_or(119_000 + HAIR, round),
        stance,
        // An accessory shows instead of what it dresses.
        right: right.map(|w| inv.worn(Gear::RightAccessory).unwrap_or(w)),
        left: left.map(|w| inv.worn(Gear::LeftAccessory).unwrap_or(w)),
        mount: None,
    }
}

/// Puts `look` on mount `mount_id` (`mount.dbc` key).
pub fn mounted_look(mut look: Look, mount_id: u32) -> Look {
    look.mount = Some(mount_id);
    look
}

/// Path of Shadow's suit (SuitType 1005–1008 and CPlayer::GetOffsetOfStatusSuit) over `look`.
pub fn shadow_look(mut look: Look, power: u32) -> Look {
    let tier = [200, 300, 370].into_iter().filter(|&threshold| power >= threshold).count();
    look.armor = 899_050 + tier as u32 * 10;
    look.head = if tier == 0 { 119_357 } else { 119_000 + HAIR };
    look
}
