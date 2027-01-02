//! What a hero carries and wears, and what may go where.

use serde::{Deserialize, Serialize};

use crate::hero::{Look, Profession};
use crate::looks::Lease;

/// The bag is a grid of cells, `BAG_COLUMNS` wide; an item takes the cells of its `size` from
/// the cell its stack is kept at, its top left.
pub const BAG_COLUMNS: usize = 6;
pub const BAG_ROWS: usize = 12;
pub const BAG_SLOTS: usize = BAG_COLUMNS * BAG_ROWS;
pub const WORN_SLOTS: usize = 13;

/// Arrows, by item number.
pub fn is_arrow(id: u32) -> bool {
    id / 10_000 == 105
}

/// What shows for weapon `weapon` under `accessory`: the accessory if it dresses that kind
/// (two-handed, one-handed, bow, shield), else the weapon.
pub fn dressed(accessory: Option<u32>, weapon: u32) -> u32 {
    let fits = |a: u32| match a / 1000 {
        350 => (510..=599).contains(&(weapon / 1000)),
        360 => matches!(weapon / 1000, 400..=499 | 601..=699),
        370 => is_bow(weapon),
        380 => weapon / 1000 == SHIELD,
        _ => false,
    };
    accessory.filter(|&a| fits(a)).unwrap_or(weapon)
}

/// Where and on which plain weapon `accessory` shows, if `inv` holds none of its kind.
pub fn weapon_under(accessory: u32, inv: &Inventory) -> Option<(Gear, u32)> {
    let (hand, weapon) = match accessory / 1000 {
        350 => (Gear::Right, "wood_glaive"),
        360 => (Gear::Right, "steel_blade"),
        370 => (Gear::Right, "bamboo_bow"),
        380 => (Gear::Left, "soft_shield"),
        _ => return None,
    };
    let held = inv.in_hand(hand);
    let shown = held.is_some_and(|held| dressed(Some(accessory), held) != held);
    (!shown).then(|| (hand, data::get().items[weapon]))
}

pub fn is_bow(id: u32) -> bool {
    id / 1000 == 500
}

/// Long weapons that leave the other hand empty (a bow takes arrows there).
pub fn is_two_handed(id: u32) -> bool {
    matches!(id / 1000, 510..=599)
}

pub fn is_steed(id: u32) -> bool {
    id / 1000 == 300
}

pub fn is_crop(id: u32) -> bool {
    id / 1000 == 203
}

/// Extra vigor (`MountMovePoint`) granted by a riding crop, by grade (Normal..Super).
pub fn crop_extra_vigor(id: u32) -> u32 {
    match id % 10 {
        6 => 300,
        7 => 500,
        8 => 700,
        9 => 1000,
        _ => 100,
    }
}

/// Extra lineage resistance against Spook / WarCry granted by a riding crop.
pub fn crop_lineage_bonus(id: u32) -> u32 {
    (id % 10).saturating_sub(5)
}

pub fn steed_coat(id: u32) -> u32 {
    (id % 1000) / data::STEED_BLOCK
}

pub fn steed_lineage(id: u32) -> u32 {
    id % data::STEED_BLOCK
}

/// `mount.dbc` key: base horse 801, coat, saddle level.
pub fn steed_mount_id(id: u32) -> u32 {
    801_0000 + steed_coat(id) * 100 + steed_lineage(id)
}

pub fn steed_max_vigor(id: u32) -> u32 {
    BASE_VIGOR + steed_lineage(id) * 2000 / data::MAX_LINEAGE
}

pub const BASE_STEED_BONUS: u32 = 25;

pub fn steed_speed_percent(id: u32) -> u32 {
    BASE_STEED_BONUS + steed_lineage(id)
}

/// A charge covers ground this many times as fast as a gallop.
pub const CHARGE_PACE: f32 = 2.0;
/// Vigor a charge spends a cell; nothing else spends any.
pub const CHARGE_VIGOR: u32 = 2;

/// Whether a steed is too winded to charge: from when its vigor runs out until a fifth is back.
pub fn winded(was: bool, vigor: u32, max_vigor: u32) -> bool {
    vigor < CHARGE_VIGOR || was && vigor * 5 < max_vigor
}

/// Vigor a steed regains each second it doesn't charge: all of it in 90 s under its rider, in
/// 30 s unridden or with its rider sitting.
pub fn vigor_regen(max_vigor: u32, eased: bool) -> u32 {
    max_vigor.div_ceil(if eased { 30 } else { 90 })
}

/// How long a hero can't ride after an enemy knocks it off its steed.
pub const KNOCKED_OFF_MS: f64 = 60_000.0;
/// How long it can't after its own blow or spell took it off.
pub const FOUGHT_OFF_MS: f64 = 5_000.0;

/// The cells an item takes in the bag, columns by rows.
pub fn size(id: u32) -> (usize, usize) {
    match id / 1000 {
        130..=139 | 500 | 900 => (2, 3),
        111..=116 | 118..=119 | 123 | 141..=145 | 160 | 610 => (2, 2),
        510..=599 => (1, 4),
        400..=489 | 601 | 611 | 615 | 617..=699 => (1, 3),
        490..=499 | 612 | 613 | 1050..=1059 => (1, 2),
        _ => (1, 1),
    }
}

/// The sections of `ItemMinIcon.Ani` that may have an item's icon, the first one there is. Worn
/// items have an icon per body: 3 in front for this one; steeds use `item300000<coat>`.
pub fn icons(id: u32) -> [String; 3] {
    let [own, other] = if is_steed(id) {
        [30_000_000 + steed_coat(id), 300_000]
    } else {
        [id, 3_000_000 + id]
    };
    [
        format!("item{own}"),
        format!("item{other}"),
        "itemdefault".into(),
    ]
}

/// Grid size (columns, rows) of an equipment slot on the character page.
pub fn slot_size(gear: Gear) -> (usize, usize) {
    match gear {
        Gear::Left | Gear::Right => (2, 4),
        Gear::Body => (2, 3),
        Gear::Head | Gear::Boots => (2, 2),
        _ => (1, 1),
    }
}

/// Default `(col, row)` inside `gear`'s grid when equipping `id`:
/// far side for each hand, starting from the north.
pub fn default_gear_pos(gear: Gear, id: u32) -> [u8; 2] {
    let (sw, _) = slot_size(gear);
    let (iw, _) = size(id);
    let col = if gear == Gear::Right {
        sw.saturating_sub(iw)
    } else {
        0
    };
    [col as u8, 0]
}

/// Clamps `(col, row)` so `id` fits inside `gear`'s slot grid.
pub fn clamp_gear_pos(gear: Gear, id: u32, pos: [u8; 2]) -> [u8; 2] {
    let (sw, sh) = slot_size(gear);
    let (iw, ih) = size(id);
    let (iw, ih) = (iw.min(sw), ih.min(sh));
    [pos[0].min((sw - iw) as u8), pos[1].min((sh - ih) as u8)]
}

/// How tidying orders things: the biggest first, the same ones together.
pub fn tidy_order(id: u32, amount: u32, bless: u32) -> impl Ord {
    let (w, h) = size(id);
    (std::cmp::Reverse((h, w)), id, amount, bless)
}

/// The cells an item covers when its top left is at `cell`, if it fits the grid.
pub fn footprint(
    cell: usize,
    id: u32,
    columns: usize,
    rows: usize,
) -> Option<impl Iterator<Item = usize>> {
    let (w, h) = size(id);
    let (x, y) = (cell % columns, cell / columns);
    (x + w <= columns && y + h <= rows)
        .then(|| (0..h).flat_map(move |dy| (0..w).map(move |dx| cell + dy * columns + dx)))
}

/// Whether `id` can lie at `cell` of a grid among the items `placed` there, by cell and id.
pub fn fits(
    placed: impl IntoIterator<Item = (usize, u32)>,
    cell: usize,
    id: u32,
    columns: usize,
    rows: usize,
) -> bool {
    let Some(area) = footprint(cell, id, columns, rows) else {
        return false;
    };
    let area: Vec<usize> = area.collect();
    placed.into_iter().all(|(at, other)| {
        footprint(at, other, columns, rows).is_none_or(|mut a| a.all(|c| !area.contains(&c)))
    })
}

/// Rapiers, pistols and throwing knives, by item number / 1000.
pub const RAPIER: u32 = 611;
pub const PISTOL: u32 = 612;
pub const KNIFE: u32 = 613;
/// Shields, by item type / 1000.
pub const SHIELD: u32 = 900;
/// Base steed vigor before lineage and crop bonuses.
pub const BASE_VIGOR: u32 = 1000;

/// Where something is worn, in the order the server keeps the worn slots.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Gear {
    Head,
    Neck,
    Ring,
    Right,
    Left,
    Body,
    Boots,
    RightAccessory,
    LeftAccessory,
    Steed,
    Crop,
    /// Worn over the armor, for its look only.
    Garment,
    /// What the steed looks like under its rider.
    MountArmor,
}

/// What the alternate set has places for (`CDlgSubWeapon`).
pub const ALT_GEAR: [Gear; 7] = [
    Gear::Head,
    Gear::Neck,
    Gear::Ring,
    Gear::Right,
    Gear::Left,
    Gear::Body,
    Gear::Boots,
];

impl Gear {
    pub const ALL: [Gear; WORN_SLOTS] = [
        Gear::Head,
        Gear::Neck,
        Gear::Ring,
        Gear::Right,
        Gear::Left,
        Gear::Body,
        Gear::Boots,
        Gear::RightAccessory,
        Gear::LeftAccessory,
        Gear::Steed,
        Gear::Crop,
        Gear::Garment,
        Gear::MountArmor,
    ];

    /// Where an item goes, by the thousands of its id.
    pub fn of(id: u32) -> Option<Self> {
        Some(match id / 1000 {
            111..=119 | 123 | 141..=145 => Gear::Head,
            120..=121 => Gear::Neck,
            150..=152 => Gear::Ring,
            130..=139 => Gear::Body,
            160 => Gear::Boots,
            200 => Gear::MountArmor,
            203 => Gear::Crop,
            // 899 is our own: the Performer's suit.
            181..=194 | 899 => Gear::Garment,
            300 => Gear::Steed,
            900 | 1050..=1059 => Gear::Left,
            350..=370 => Gear::RightAccessory,
            380 => Gear::LeftAccessory,
            400..=699 => Gear::Right,
            _ => return None,
        })
    }

    // C3DRole::GetWeaponActionData keys ordinary pairs by the two weapon families.
    pub fn dual_stance(right: u32, left: u32) -> Option<u32> {
        Some(match (right / 1000, left / 1000) {
            (right @ 410..=499, left @ 410..=499) => 600 + right / 10 % 10 * 10 + left / 10 % 10,
            (601, 601) => 672,
            (610, 610) => 673,
            (611, 612) => 674,
            (613, 613) => 676,
            (614, 614) => 678,
            (616, 616) => 679,
            _ => return None,
        })
    }
}

/// What blessing follows `bless`, and the Super Tortoise Gems it takes
/// (`CDlgReduceDmg::OnRefreshWindow`); none after the last.
pub fn next_bless(bless: u32) -> Option<(u32, u32)> {
    match bless {
        0 => Some((1, 5)),
        1 => Some((3, 1)),
        3 => Some((5, 3)),
        5 => Some((7, 5)),
        _ => None,
    }
}

/// The arrows a new archer has.
const STARTER_ARROWS: u32 = 200;
/// The potions any new hero has.
const STARTER_POTIONS: u32 = 10;
/// A potion gives what it gives in this many parts, `POTION_EVERY_MS` apart, and keeps the
/// next of its kind waiting.
pub const POTION_PARTS: u32 = 10;
pub const POTION_EVERY_MS: f64 = 500.0;
pub const POTION_COOLDOWN_MS: f64 = 20_000.0;

/// What a potion's wait is kept under among the skills': those for life, and those for mana.
pub fn potion_cooldown(id: u32) -> u32 {
    u32::from(potion(id).is_some_and(|(hp, _)| hp == 0)) + 1
}

/// How many of item `id` are sold and given together.
pub fn bundle(id: u32) -> u32 {
    data::get().item(id).map_or(1, |item| item.stack)
}

/// What a shop pays for `stack`, by how much of a bundle is left: a third, or for gear from level
/// 10 on a twentieth.
pub fn sale(stack: Stack) -> u32 {
    let price = data::get().item(stack.id).map_or(0, |item| item.price);
    let part = u64::from(price) * u64::from(stack.amount) / u64::from(bundle(stack.id).max(1));
    let level = data::get().item(stack.id).map_or(0, |item| item.level);
    let part_paid = if can_bless(stack.id) && level >= 10 {
        20
    } else {
        3
    };
    (part / part_paid) as u32
}

/// Whether an item can be blessed: what is worn to fight, but arrows.
pub fn can_bless(id: u32) -> bool {
    !is_arrow(id) && Gear::of(id).is_some_and(|g| ALT_GEAR.contains(&g))
}

/// Whether item `id` can have blessing `bless`.
pub fn valid_bless(id: u32, bless: u32) -> bool {
    bless == 0 || can_bless(id) && matches!(bless, 1 | 3 | 5 | 7)
}

/// A place in the bag or on the body.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Spot {
    Bag(usize),
    Worn(Gear),
    /// A place of the alternate set.
    Alt(Gear),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stack {
    pub id: u32,
    pub amount: u32,
    /// Percent of any blow its blessing takes off its wearer.
    pub bless: u32,
    /// It stays with its hero: it can't be sold or traded, and is gone when dropped.
    pub bound: bool,
    /// What a steed bred away from its breed's own colour has; else black.
    pub colour: [u8; 3],
    /// How far a steed is on its way to the next lineage, or how many Dragon Balls lie in a piece
    /// of gear on its way to the next grade.
    pub progress: u32,
    /// The plus of a piece of gear, and its points on the way to the next.
    pub plus: u32,
    pub points: u32,
    /// How long a look lasts that isn't its hero's for good.
    pub lease: Option<Lease>,
}

impl Stack {
    /// So many of an item, neither blessed nor bound.
    pub const fn new(id: u32, amount: u32) -> Self {
        Self {
            id,
            amount,
            bless: 0,
            bound: false,
            colour: [0; 3],
            progress: 0,
            plus: 0,
            points: 0,
            lease: None,
        }
    }
}

/// Whether an item changes only how its hero looks.
pub fn is_look(id: u32) -> bool {
    matches!(
        Gear::of(id),
        Some(Gear::Garment | Gear::RightAccessory | Gear::LeftAccessory | Gear::MountArmor)
    )
}

/// Added to the blessing of a bound stack as it is sent and stored.
pub const BOUND: u32 = 1 << 8;

pub fn is_bound([_, _, bless]: [u32; 3]) -> bool {
    bless & BOUND != 0
}

impl From<[u32; 3]> for Stack {
    /// A steed, never blessed and always one, has its first colour for a blessing, the others
    /// above `BOUND`, and its progress over the one. Other gear has above `BOUND` three bits of
    /// progress, four of plus and sixteen of points, and a look its lease.
    fn from([id, amount, bless]: [u32; 3]) -> Self {
        let bound = bless & BOUND != 0;
        if is_steed(id) {
            return Self {
                bound,
                colour: [bless, bless >> 9, bless >> 17].map(|c| c as u8),
                progress: amount.saturating_sub(1),
                ..Self::new(id, amount.min(1))
            };
        }
        if is_look(id) {
            return Self {
                bound,
                lease: Lease::unpack(bless >> 9),
                ..Self::new(id, amount)
            };
        }
        Self {
            bless: bless & (BOUND - 1),
            bound,
            progress: bless >> 9 & 7,
            plus: bless >> 12 & 15,
            points: bless >> 16,
            ..Self::new(id, amount)
        }
    }
}

impl From<Stack> for [u32; 3] {
    fn from(s: Stack) -> Self {
        let [red, blue, green] = s.colour.map(u32::from);
        let bound = if s.bound { BOUND } else { 0 };
        if is_look(s.id) {
            return [s.id, s.amount, bound | Lease::pack(s.lease) << 9];
        }
        if !is_steed(s.id) {
            return [
                s.id,
                s.amount,
                s.bless | bound | s.progress << 9 | s.plus << 12 | s.points << 16,
            ];
        }
        let bless = red | blue << 9 | green << 17;
        [s.id, s.amount + s.progress, bless | bound]
    }
}

/// A hero wears its main set, or its alternate set (`CDlgSubWeapon`) and the main set's piece
/// where that has none, both hands at once so that they still go together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inventory {
    pub bag: [Option<Stack>; BAG_SLOTS],
    pub worn: [Option<Stack>; WORN_SLOTS],
    /// The alternate set, by `Gear` as the main; only `ALT_GEAR` places hold anything.
    pub alt: [Option<Stack>; WORN_SLOTS],
    pub alt_on: bool,
    /// Its hero knows Perseverance: a shield goes with a two-handed weapon.
    pub perseveres: bool,
    /// Weapon family of the active ultimate (`Status::epic`).
    pub epic: Option<u32>,
    /// The daggers thrown out of the right and the left hand, not yet taken up.
    pub away: [bool; 2],
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            bag: [None; BAG_SLOTS],
            worn: [None; WORN_SLOTS],
            alt: [None; WORN_SLOTS],
            alt_on: false,
            perseveres: false,
            epic: None,
            away: [false; 2],
        }
    }
}

pub fn epic_family(skill_id: u32) -> Option<u32> {
    match skill_id {
        crate::skill::SUPER_CYCLONE => Some(614),
        crate::skill::FATAL_STRIKE => Some(616),
        _ => None,
    }
}

/// A stack as it is sent and stored: its item, how many, and its blessing with `BOUND`, above
/// which lie its meteors.
pub type Slot = Option<[u32; 3]>;

impl Inventory {
    /// Bag, main and alternate sets as they are sent and stored.
    pub fn stacks(&self) -> (Vec<Slot>, Vec<Slot>, Vec<Slot>) {
        let out = |slots: &[Option<Stack>]| slots.iter().map(|s| s.map(Into::into)).collect();
        (out(&self.bag), out(&self.worn), out(&self.alt))
    }

    /// From slots as they are sent and stored; none for a hero yet to play.
    pub fn from_stacks(bag: &[Slot], main: &[Slot], alt: &[Slot], alt_on: bool) -> Self {
        let stack = |s: &Slot| s.map(Stack::from);
        let worn = std::array::from_fn(|i| main.get(i).and_then(stack));
        let alt = std::array::from_fn(|i| {
            alt.get(i)
                .and_then(stack)
                .filter(|_| ALT_GEAR.contains(&Gear::ALL[i]))
        });
        let mut inv = Self {
            worn,
            alt,
            alt_on,
            ..Self::default()
        };
        inv.restore_bag(bag);
        inv
    }

    /// Item sizes can change between logins. Return what no longer fits anywhere.
    pub fn restore_bag(&mut self, bag: &[Slot]) -> Vec<[u32; 3]> {
        let mut overflow = Vec::new();
        for (i, slot) in bag.iter().enumerate() {
            let Some(item) = *slot else { continue };
            let id = item[0];
            if let Some(cell) = Some(i)
                .filter(|&i| i < BAG_SLOTS && self.fits(i, id))
                .or_else(|| self.free_spot(id))
            {
                self.bag[cell] = Some(item.into());
            } else {
                overflow.push(item);
            }
        }
        overflow
    }

    /// What a new hero of `profession` wears and carries, all bound to it.
    pub fn starter(profession: u8) -> Self {
        let mut inv = Self::default();
        for &id in &data::get().class(profession).starter {
            let stack = Stack {
                bound: true,
                ..Stack::new(id, bundle(id))
            };
            let carried = if let Some(g) = Gear::of(id) {
                // A second weapon goes in the other hand.
                let g = match g {
                    Gear::Right if inv.worn[g as usize].is_some() => Gear::Left,
                    g => g,
                };
                inv.worn[g as usize] = Some(stack);
                if is_arrow(id) {
                    STARTER_ARROWS / stack.amount - 1
                } else {
                    0
                }
            } else {
                STARTER_POTIONS / stack.amount
            };
            for _ in 0..carried {
                let Some(slot) = inv.free_spot(id) else { break };
                inv.bag[slot] = Some(stack);
            }
        }
        inv
    }

    /// Takes the slots the server kept, if it kept any.
    pub fn restore(&mut self, bag: &[Slot], main: &[Slot], alt: &[Slot], alt_on: bool) {
        if !bag.is_empty() || !main.is_empty() || !alt.is_empty() {
            *self = Self {
                perseveres: self.perseveres,
                away: self.away,
                ..Self::from_stacks(bag, main, alt, alt_on)
            };
        }
    }

    /// What wears the alternate set alone, as `CDlgSubWeapon`'s figure does.
    pub fn alternate(&self) -> Self {
        Self {
            worn: self.alt,
            ..Self::default()
        }
    }

    /// The main and alternate sets trade places, for the main set's rules to work on the other.
    fn flip(&mut self) {
        std::mem::swap(&mut self.worn, &mut self.alt);
    }

    /// Whether `g` is worn from the alternate set.
    pub fn worn_from_alt(&self, g: Gear) -> bool {
        let own = match g {
            Gear::Right | Gear::Left => {
                self.alt[Gear::Right as usize].or(self.alt[Gear::Left as usize])
            }
            g => self.alt[g as usize],
        };
        self.alt_on && own.is_some()
    }

    /// What the hero wears in `g`, from either set.
    pub fn wearing(&self, g: Gear) -> Option<Stack> {
        if self.worn_from_alt(g) {
            self.alt[g as usize]
        } else {
            self.worn[g as usize]
        }
    }

    /// What the hero wears, by slot.
    pub fn outfit(&self) -> [Option<Stack>; WORN_SLOTS] {
        Gear::ALL.map(|g| self.wearing(g))
    }

    pub fn worn(&self, g: Gear) -> Option<u32> {
        self.wearing(g).map(|s| s.id)
    }

    /// The place whose weapon hand `g` holds: with the right one's dagger thrown, the left one's
    /// goes over to it.
    pub fn held_from(&self, g: Gear) -> Option<Gear> {
        let [right, left] = self.away;
        let over = || self.worn(Gear::Left).and_then(Gear::of) == Some(Gear::Right);
        match g {
            Gear::Right if right => (!left && over()).then_some(Gear::Left),
            Gear::Left if left || right && over() => None,
            g => Some(g),
        }
    }

    pub fn in_hand(&self, g: Gear) -> Option<u32> {
        self.worn(self.held_from(g)?)
    }

    /// The dagger he throws next: the hand that holds it, and the place it is worn in.
    pub fn next_dagger(&self) -> Option<(Gear, Gear)> {
        let dagger = |hand| {
            let from = self.held_from(hand)?;
            (self.worn(from)? / 1000 == crate::skill::DAGGER).then_some((hand, from))
        };
        [Gear::Right, Gear::Left].into_iter().find_map(dagger)
    }

    /// Whether `spot` is a hand's, and stays as it is till the thrown daggers are back.
    pub fn locked(&self, spot: Spot) -> bool {
        self.away != [false; 2]
            && matches!(spot, Spot::Worn(g) | Spot::Alt(g) if matches!(g, Gear::Right | Gear::Left))
    }

    /// The worn arrows' place.
    pub fn quiver(&mut self) -> &mut Option<Stack> {
        let set = if self.worn_from_alt(Gear::Left) {
            &mut self.alt
        } else {
            &mut self.worn
        };
        &mut set[Gear::Left as usize]
    }

    pub fn get(&self, s: Spot) -> Option<Stack> {
        match s {
            Spot::Bag(i) => self.bag.get(i).copied().flatten(),
            Spot::Worn(g) => self.worn[g as usize],
            Spot::Alt(g) => self.alt[g as usize],
        }
    }

    pub fn set(&mut self, s: Spot, stack: Option<Stack>) {
        match s {
            Spot::Bag(i) => self.bag[i] = stack,
            Spot::Worn(g) => self.worn[g as usize] = stack,
            Spot::Alt(g) => self.alt[g as usize] = stack,
        }
    }

    /// Percent of any blow the blessings of what it wears take off.
    pub fn blessing(&self) -> u32 {
        self.outfit().iter().flatten().map(|s| s.bless).sum()
    }

    /// How many of `id` the bag holds.
    pub fn count(&self, id: u32) -> u32 {
        let held = self.bag.iter().flatten().filter(|s| s.id == id);
        held.map(|s| s.amount).sum()
    }

    /// What it wears, but for daggers out of its hands, as items.
    pub fn worn_items(&self) -> impl Iterator<Item = &'static data::Item> + use<> {
        let mut worn = self.outfit();
        for (hand, away) in [Gear::Right, Gear::Left].into_iter().zip(self.away) {
            worn[hand as usize].take_if(|_| away);
        }
        worn.into_iter().flatten().filter_map(crate::forge::strong)
    }

    /// Skill requirements count the ultimate's pair even with one weapon equipped.
    pub fn hands(&self) -> impl Iterator<Item = u32> + Clone + use<> {
        self.hands_with(self.epic)
    }

    pub fn hands_with(&self, epic: Option<u32>) -> impl Iterator<Item = u32> + Clone + use<> {
        [Gear::Right, Gear::Left]
            .map(|hand| epic.map(|family| family * 1000).or(self.worn(hand)))
            .into_iter()
            .flatten()
    }

    pub fn arrows(&self) -> Option<Stack> {
        self.wearing(Gear::Left).filter(|s| is_arrow(s.id))
    }

    pub fn bow(&self) -> Option<u32> {
        self.worn(Gear::Right).filter(|&id| is_bow(id))
    }

    pub fn steed(&self) -> Option<u32> {
        self.worn(Gear::Steed).filter(|&id| is_steed(id))
    }

    /// `mount.dbc` key of what the hero rides: its steed, or the look worn over it.
    pub fn mount(&self) -> Option<u32> {
        let steed = self.steed()?;
        let look = self
            .worn(Gear::MountArmor)
            .and_then(|id| data::get().item(id)?.mount);
        Some(look.map_or_else(|| steed_mount_id(steed), |m| m * 100 + steed_lineage(steed)))
    }

    pub fn crop(&self) -> Option<u32> {
        self.worn(Gear::Crop).filter(|&id| is_crop(id))
    }

    pub fn mount_speed(&self, subclasses: &crate::hero::Subclasses) -> f32 {
        let Some(steed) = self.steed() else {
            return 1.0;
        };
        let wrangler = subclasses
            .get("wrangler")
            .map_or(0, |s| s.level.min(data::SUBCLASS_TOP));
        let bonus = steed_speed_percent(steed)
            + u32::from(wrangler)
            + self.crop().map_or(0, crop_lineage_bonus);
        1.0 + bonus as f32 / 100.0
    }

    /// Maximum vigor from the equipped steed plus any riding crop bonus.
    pub fn max_vigor(&self) -> u32 {
        self.steed().map_or(0, |s| {
            steed_max_vigor(s) + self.crop().map_or(0, crop_extra_vigor)
        })
    }

    /// A throwing knife in either hand.
    pub fn knife(&self) -> Option<u32> {
        self.hands().find(|id| id / 1000 == KNIFE)
    }

    pub fn spend_arrow(&mut self) {
        let slot = self.quiver();
        if let Some(stack) = slot.as_mut().filter(|s| is_arrow(s.id)) {
            stack.amount -= 1;
            if stack.amount == 0 {
                *slot = None;
            }
        }
    }

    /// Takes one from the stack in bag slot `slot`.
    pub fn spend(&mut self, slot: usize) -> Option<u32> {
        let place = self.bag.get_mut(slot)?;
        let stack = place.as_mut()?;
        let id = stack.id;
        stack.amount = stack.amount.saturating_sub(1);
        if stack.amount == 0 {
            *place = None;
        }
        Some(id)
    }

    /// The bag slot of the item that takes `cell`.
    pub fn at_cell(&self, cell: usize) -> Option<usize> {
        self.bag.iter().enumerate().find_map(|(i, s)| {
            let stack = (*s)?;
            footprint(i, stack.id, BAG_COLUMNS, BAG_ROWS)?
                .any(|c| c == cell)
                .then_some(i)
        })
    }

    /// The bag slots of the items under `id` laid with its top left at `cell`, but `skip`'s;
    /// none if it would stick out of the bag.
    pub fn under(&self, cell: usize, id: u32, skip: Option<usize>) -> Option<Vec<usize>> {
        let mut found = Vec::new();
        for c in footprint(cell, id, BAG_COLUMNS, BAG_ROWS)? {
            if let Some(i) = self
                .at_cell(c)
                .filter(|&i| Some(i) != skip && !found.contains(&i))
            {
                found.push(i);
            }
        }
        Some(found)
    }

    /// Whether `id` can lie with its top left at `cell`.
    pub fn fits(&self, cell: usize, id: u32) -> bool {
        self.under(cell, id, None)
            .is_some_and(|under| under.is_empty())
    }

    /// The first place `id` fits, row by row.
    pub fn free_spot(&self, id: u32) -> Option<usize> {
        (0..BAG_SLOTS).find(|&cell| self.fits(cell, id))
    }

    /// How many cells in the bag are empty.
    pub fn free_cells(&self) -> usize {
        (0..BAG_SLOTS)
            .filter(|&c| self.at_cell(c).is_none())
            .count()
    }

    /// Why `id` doesn't fit in the bag: its footprint when enough cells are free, else none.
    pub fn needed_space(&self, id: u32) -> Option<(u32, u32)> {
        let (w, h) = size(id);
        ((w > 1 || h > 1) && self.free_cells() >= w * h).then_some((w as u32, h as u32))
    }

    /// Lays the bag out again, the biggest things first and the same ones together, so that
    /// what is empty is in one piece; false if that changes nothing.
    pub fn tidy(&mut self) -> bool {
        let mut stacks: Vec<Stack> = self.bag.iter().flatten().copied().collect();
        stacks.sort_by_key(|&s| tidy_order(s.id, s.amount, s.bless));
        let mut next = *self;
        next.bag.fill(None);
        for stack in stacks {
            let Some(cell) = next.free_spot(stack.id) else {
                return false;
            };
            next.bag[cell] = Some(stack);
        }
        if next.bag == self.bag {
            return false;
        }
        *self = next;
        true
    }

    /// Whether all of `ids` fit in the bag once `taken` slots are emptied, each where
    /// `free_spot` would put it, in order.
    pub fn room_for(&self, taken: &[usize], ids: &[Stack]) -> Option<Vec<usize>> {
        let mut next = *self;
        for &i in taken {
            next.bag[i] = None;
        }
        ids.iter()
            .map(|&stack| {
                let cell = next.free_spot(stack.id)?;
                next.bag[cell] = Some(stack);
                Some(cell)
            })
            .collect()
    }

    /// Moves what is at `a` to `b`, and what it lands on to `a` (or, from the bag, where it
    /// fits), returning an incompatible offhand to the bag when the main hand changes; whether
    /// a hero may wear it is `can_equip`'s to say. In the bag, `b` is the cell the moved
    /// item's top left goes to, and it may land on one item at most.
    /// Between the bag and the alternate set it works on that set as on the main one; between
    /// the two sets nothing moves.
    pub fn swap_unchecked(&mut self, a: Spot, b: Spot) -> bool {
        let on_main = |s: Spot| match s {
            Spot::Alt(g) => ALT_GEAR.contains(&g).then_some(Spot::Worn(g)),
            Spot::Worn(_) => None,
            s => Some(s),
        };
        if !matches!((a, b), (Spot::Alt(_), _) | (_, Spot::Alt(_))) {
            return self.move_unchecked(a, b);
        }
        let (Some(a), Some(b)) = (on_main(a), on_main(b)) else {
            return false;
        };
        self.flip();
        let moved = self.move_unchecked(a, b);
        self.flip();
        moved
    }

    fn move_unchecked(&mut self, a: Spot, b: Spot) -> bool {
        let (a, b) = if self.get(a).is_none() {
            (b, a)
        } else {
            (a, b)
        };
        let Some(x) = self.get(a) else { return false };
        if a == b {
            return false;
        }
        let worn_fits = |g: Gear, id: u32| match g {
            Gear::Left => matches!(Gear::of(id), Some(Gear::Left | Gear::Right)),
            Gear::Right if id / 1000 == 612 => false,
            g => Gear::of(id) == Some(g),
        };
        let landed = match b {
            Spot::Bag(cell) => {
                let skip = match a {
                    Spot::Bag(i) => Some(i),
                    _ => None,
                };
                match self.under(cell, x.id, skip).as_deref() {
                    Some([]) => None,
                    Some(&[i]) => Some(Spot::Bag(i)),
                    _ => return false,
                }
            }
            _ => self.get(b).is_some().then_some(b),
        };
        let mut next = *self;
        next.set(a, None);
        let y = landed.and_then(|spot| next.get(spot));
        if let Some(spot) = landed {
            next.set(spot, None);
        }
        match b {
            Spot::Bag(cell) if !next.fits(cell, x.id) => return false,
            Spot::Worn(g) if !worn_fits(g, x.id) => return false,
            _ => {}
        }
        next.set(b, Some(x));
        if let Some(y) = y {
            let to = match a {
                Spot::Bag(i) if next.fits(i, y.id) => i,
                Spot::Bag(_) => match next.free_spot(y.id) {
                    Some(cell) => cell,
                    None => return false,
                },
                Spot::Worn(g) if worn_fits(g, y.id) => {
                    next.set(a, Some(y));
                    return self.settle(next, a, b);
                }
                _ => return false,
            };
            next.bag[to] = Some(y);
        }
        self.settle(next, a, b)
    }

    /// Takes `next`, after a move between `a` and `b`, if its hands still go together.
    fn settle(&mut self, mut next: Self, a: Spot, b: Spot) -> bool {
        let hand = |s| matches!(s, Spot::Worn(Gear::Right | Gear::Left));
        if let Some(left) = next.get(Spot::Worn(Gear::Left))
            && (hand(a) || hand(b))
        {
            let right = next.worn[Gear::Right as usize].map(|s| s.id);
            let moving_left =
                matches!(a, Spot::Worn(Gear::Left)) || matches!(b, Spot::Worn(Gear::Left));
            let incompatible = if right.is_none() {
                true
            } else if right.is_some_and(is_two_handed) {
                !self.perseveres || left.id / 1000 != SHIELD
            } else if is_arrow(left.id) || right.is_some_and(is_bow) {
                is_arrow(left.id) != right.is_some_and(is_bow)
            } else {
                Gear::of(left.id) == Some(Gear::Right)
                    && !right.is_some_and(|r| Gear::dual_stance(r, left.id).is_some())
            };
            if incompatible {
                if moving_left {
                    return false;
                }
                next.set(Spot::Worn(Gear::Left), None);
                let Some(free) = next.free_spot(left.id) else {
                    return false;
                };
                next.bag[free] = Some(left);
            }
        }
        *self = next;
        true
    }

    /// Bags what either set's left hand holds with the right one empty, and a shield beside a
    /// two-handed weapon if the hero doesn't persevere; false if the bag has no room for one.
    pub fn free_left_hands(&mut self) -> bool {
        for _ in 0..2 {
            let right = self.worn[Gear::Right as usize];
            if let Some(left) = self.worn[Gear::Left as usize]
                && right.is_none_or(|right| {
                    !self.perseveres && is_two_handed(right.id) && left.id / 1000 == SHIELD
                })
            {
                let Some(free) = self.free_spot(left.id) else {
                    return false;
                };
                self.bag[free] = Some(left);
                self.worn[Gear::Left as usize] = None;
            }
            self.flip();
        }
        true
    }

    /// Swaps two places if a hero of `profession` at `level` may wear what ends up worn.
    pub fn swap(
        &mut self,
        profession: Profession,
        level: u32,
        body: u32,
        from: Spot,
        to: Spot,
    ) -> bool {
        for (source, destination) in [(from, to), (to, from)] {
            if let (Some(stack), Spot::Worn(slot) | Spot::Alt(slot)) =
                (self.get(source), destination)
                && !(can_equip(profession, level, stack.id, slot) && cut_for(stack.id, body))
            {
                return false;
            }
        }
        self.swap_unchecked(from, to)
    }

    /// Where a right click on `spot` sends what is there: a bagged item onto the body, into the
    /// alternate set if `alt`, a worn one back into the bag.
    pub fn use_spot(&self, profession: Profession, spot: Spot, alt: bool) -> Option<Spot> {
        if alt || matches!(spot, Spot::Alt(_)) {
            let mut other = *self;
            other.flip();
            let spot = match spot {
                Spot::Alt(g) => Spot::Worn(g),
                Spot::Worn(_) => return None,
                s => s,
            };
            return match other.use_spot(profession, spot, false)? {
                // The sets share the rest.
                Spot::Worn(g) if !ALT_GEAR.contains(&g) => Some(Spot::Worn(g)),
                Spot::Worn(g) => Some(Spot::Alt(g)),
                s => Some(s),
            };
        }
        let id = self.get(spot)?.id;
        let own = |g: Gear| self.worn[g as usize].map(|s| s.id);
        match spot {
            Spot::Bag(_) => {
                let paired =
                    own(Gear::Right).is_some_and(|right| Gear::dual_stance(right, id).is_some());
                if paired
                    && profession.dual_wields()
                    && (own(Gear::Left).is_none() || id / 1000 == 612)
                {
                    Some(Spot::Worn(Gear::Left))
                } else {
                    Gear::of(id).map(Spot::Worn)
                }
            }
            Spot::Worn(_) | Spot::Alt(_) => self.free_spot(id).map(Spot::Bag),
        }
    }

    /// The bag slot of the best arrows a hero may nock, when no arrows are worn.
    fn arrow_slot(
        &self,
        profession: Profession,
        level: u32,
        need: u32,
        kept: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        if (self.wearing(Gear::Left)).is_some_and(|s| !is_arrow(s.id) || s.amount >= need) {
            return None;
        }
        self.bag
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| {
                let stack = slot.filter(|s| is_arrow(s.id) && s.amount >= need && !kept(i))?;
                let item = data::get().item(stack.id)?;
                can_equip(profession, level, stack.id, Gear::Left)
                    .then_some((i, (item.level, stack.amount)))
            })
            .max_by_key(|&(_, priority)| priority)
            .map(|(slot, _)| slot)
    }

    fn arrow_slot_up_to(
        &self,
        profession: Profession,
        level: u32,
        want: u32,
        kept: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        if let Some(slot) = self.arrow_slot(profession, level, want, &kept) {
            return Some(slot);
        }
        let worn = match self.wearing(Gear::Left) {
            Some(s) if !is_arrow(s.id) || s.amount >= want => return None,
            Some(s) => s.amount,
            None => 0,
        };
        self.bag
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| {
                let stack = slot.filter(|s| is_arrow(s.id) && s.amount > worn && !kept(i))?;
                let item = data::get().item(stack.id)?;
                can_equip(profession, level, stack.id, Gear::Left)
                    .then_some((i, (stack.amount, item.level)))
            })
            .max_by_key(|&(_, priority)| priority)
            .map(|(slot, _)| slot)
    }

    /// The arrows worn, or those that would be nocked where they are fewer than `need`: none in
    /// a bag slot that is `kept`.
    pub fn available_arrows(
        &self,
        profession: Profession,
        level: u32,
        need: u32,
        kept: impl Fn(usize) -> bool,
    ) -> Option<Stack> {
        match self.arrow_slot(profession, level, need, kept) {
            Some(slot) => self.bag[slot],
            None => self.arrows(),
        }
    }

    /// The arrows worn, or the bag stack that would be nocked for up to `want` shots.
    pub fn available_arrows_up_to(
        &self,
        profession: Profession,
        level: u32,
        want: u32,
        kept: impl Fn(usize) -> bool,
    ) -> Option<Stack> {
        match self.arrow_slot_up_to(profession, level, want, kept) {
            Some(slot) => self.bag[slot],
            None => self.arrows(),
        }
    }

    fn equip_arrow(&mut self, slot: usize) {
        let to = if self.worn_from_alt(Gear::Left) {
            Spot::Alt(Gear::Left)
        } else {
            Spot::Worn(Gear::Left)
        };
        self.swap_unchecked(Spot::Bag(slot), to);
    }

    /// Nocks the best arrows from the bag if fewer than `need` are worn, into the set holding
    /// the bow, and says what is worn.
    pub fn ready_arrows(
        &mut self,
        profession: Profession,
        level: u32,
        need: u32,
        kept: impl Fn(usize) -> bool,
    ) -> Option<Stack> {
        if let Some(slot) = self.arrow_slot(profession, level, need, kept) {
            self.equip_arrow(slot);
        }
        self.arrows()
    }

    /// Nocks a bag stack large enough for `want` shots, else a larger stack than worn.
    pub fn ready_arrows_up_to(
        &mut self,
        profession: Profession,
        level: u32,
        want: u32,
        kept: impl Fn(usize) -> bool,
    ) -> Option<Stack> {
        if let Some(slot) = self.arrow_slot_up_to(profession, level, want, kept) {
            self.equip_arrow(slot);
        }
        self.arrows()
    }
}

/// Whether a hero of `profession` at `level` may wear item `id` in `slot`.
pub fn can_equip(profession: Profession, level: u32, id: u32, slot: Gear) -> bool {
    data::get()
        .item(id)
        .is_some_and(|item| profession.meets(item.profession) && level >= item.level)
        && match slot {
            Gear::Left if Gear::of(id) == Some(Gear::Right) => profession.dual_wields(),
            Gear::Left | Gear::LeftAccessory => profession.offhand_open(),
            _ => true,
        }
}

/// Whether item `id` is cut for `body` (`Look::body`).
pub fn cut_for(id: u32, body: u32) -> bool {
    let sex = data::get().item(id).and_then(|item| item.sex);
    sex.is_none_or(|sex| (sex == data::Sex::Female) == Look::is_female(body))
}

/// A potion's life and mana, if `id` is one.
pub fn potion(id: u32) -> Option<(u32, u32)> {
    let item = data::get().item(id)?;
    ((1_000_000..=1_002_050).contains(&id) && (item.hp > 0 || item.mp > 0))
        .then_some((item.hp, item.mp))
}

/// The clip of a rapier and a pistol that fires the pistol; the others are the rapier's.
pub const PISTOL_CLIP: u32 = 403;
/// How a hero with a rapier and a pistol stands.
pub const PISTOL_STANCE: u32 = 674;
/// How far a pistol shoots, in cells.
pub const PISTOL_RANGE: i32 = 9;
/// How long after its trigger a pistol goes off.
pub const PISTOL_MS: f64 = 220.0;
/// The first of the rapier's three blows with a pistol in the other hand: the rapier's own clips,
/// which leave the pistol alone.
pub const PISTOL_BLOWS: u32 = 404;

/// Whether swinging clip `action` in `stance` shoots a pistol.
pub fn shoots_pistol(stance: u32, action: u32) -> bool {
    (stance, action) == (PISTOL_STANCE, PISTOL_CLIP)
}

/// The clip `ActOfAttacker` has for EagleEye and Blackbeard'sRage.
pub const PISTOL_SKILL_CLIP: u32 = 930;

/// The frame of clip `action` in `stance` its pistol goes off at: the next throws the hand back.
pub fn fires(stance: u32, action: u32) -> Option<f32> {
    match (stance, action) {
        (PISTOL_STANCE, PISTOL_CLIP) => Some(4.0),
        (PISTOL_STANCE, PISTOL_SKILL_CLIP) => Some(6.0),
        _ => None,
    }
}

/// The clip a rapier's first blow has in `stance`.
pub fn thrust(stance: u32) -> u32 {
    match stance {
        PISTOL_STANCE => PISTOL_BLOWS,
        _ => 401,
    }
}

/// The six rounds of a pistol. Empty, it is loaded again at once; not empty, once the hero has
/// neither struck nor cast for a while. In the air and between blows he doesn't get on with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cylinder {
    fired: u32,
    loaded_at: f64,
    /// When he last had no hand free to load it: in a jump or a fight.
    busy: (f64, f64),
}

impl Cylinder {
    pub const ROUNDS: u32 = 6;
    pub const LOAD_MS: f64 = 2500.0;
    pub const RESTED_MS: f64 = 8000.0;
    /// How long after a blow or a skill he goes on loading an empty one.
    pub const BREATH_MS: f64 = 1000.0;
    /// How long it turns to the next chamber.
    pub const TURN_MS: f64 = 180.0;

    /// On another clock, `by` ms ahead.
    pub fn shifted(self, by: f64) -> Self {
        Self {
            loaded_at: self.loaded_at + by,
            busy: (self.busy.0 + by, self.busy.1 + by),
            ..self
        }
    }

    /// One whose last round has gone, loaded from `start` on.
    pub fn emptied(start: f64) -> Self {
        Self {
            fired: Self::ROUNDS,
            loaded_at: start + Self::LOAD_MS,
            ..Self::default()
        }
    }

    /// How many rounds can be shot.
    pub fn rounds(&self, now: f64) -> u32 {
        Self::ROUNDS - self.missing(now)
    }

    fn missing(&self, now: f64) -> u32 {
        match self.loading(now) {
            _ if now >= self.loaded_at => 0,
            Some((fired, through)) if fired < Self::ROUNDS => fired - Self::put(fired, through).0,
            _ => self.fired,
        }
    }

    /// How much is left to do, in ms with his hands free.
    fn left(&self, now: f64) -> f64 {
        let (from, to) = self.busy;
        let still = (to - now.max(from)).max(0.0);
        (self.loaded_at - now - still).max(0.0)
    }

    /// While it is loaded: how many rounds go in, and how far that is, 0 to 1.
    pub fn loading(&self, now: f64) -> Option<(u32, f64)> {
        let through = 1.0 - self.left(now) / Self::LOAD_MS;
        (self.fired > 0 && (0.0..1.0).contains(&through)).then_some((self.fired, through))
    }

    /// Whether he has no hand free to load it.
    pub fn paused(&self, now: f64) -> bool {
        (self.busy.0..self.busy.1).contains(&now)
    }

    /// How many of `fired` rounds went in as he is `through`, all while he rams them down, and how
    /// long ago the last did. Each goes in as the wheel turns to its chamber.
    pub fn put(fired: u32, through: f64) -> (u32, f64) {
        const FROM: f64 = 0.25;
        let each = 0.55 / f64::from(fired);
        let gone = (through - FROM) / each + 0.5;
        let put = gone.clamp(0.0, f64::from(fired)).floor();
        (put as u32, (gone - put) * each * Self::LOAD_MS)
    }

    /// The hero fights until then. An empty one waits for a breath, and is loaded on from there.
    pub fn hold(&mut self, now: f64, until: f64) {
        if self.fired < Self::ROUNDS || now >= self.loaded_at {
            *self = Self {
                fired: self.missing(now),
                loaded_at: until + Self::RESTED_MS + Self::LOAD_MS,
                ..Self::default()
            };
        } else {
            self.pause(now, until + Self::BREATH_MS);
        }
    }

    /// The hero has no hand free from `now` to `until`, as in the air.
    pub fn pause(&mut self, now: f64, until: f64) {
        let until = until.max(self.busy.1);
        let left = self.left(now);
        let turn =
            self.loading(now)
                .map_or(0.0, |(fired, through)| match Self::put(fired, through) {
                    (0, _) => 0.0,
                    (_, since) => (Self::TURN_MS - since).max(0.0),
                });
        // The round that goes in as it begins still does.
        let from = now + (left - Self::LOAD_MS).max(0.0) + turn;
        if self.fired == 0 || left <= 0.0 || from >= until {
            return;
        }
        self.loaded_at = now + left + until - from;
        self.busy = (from, until);
    }

    /// Fires a round, the next one `gap` ms off. Whether it was the last.
    pub fn fire(&mut self, now: f64, gap: f64) -> bool {
        let fired = self.missing(now) % Self::ROUNDS + 1;
        let last = fired == Self::ROUNDS;
        *self = Self::emptied(now + gap);
        if !last {
            self.fired = fired;
            self.loaded_at += Self::RESTED_MS;
        }
        last
    }
}

/// How far a hero holding `right` hits, or shoots with `ammo`.
pub fn attack_range(right: Option<u32>, ammo: Option<u32>) -> i32 {
    let item = |id: Option<u32>| id.and_then(|id| data::get().item(id));
    if let (Some(bow), Some(ammo)) = (item(right), item(ammo)) {
        return bow.attack_range.midpoint(ammo.attack_range).max(1) as i32;
    }
    item(right).map_or(crate::hero::MELEE_RANGE, |item| {
        item.attack_range.max(1) as i32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(id: u32) -> Option<Stack> {
        some(id, 1)
    }

    fn some(id: u32, amount: u32) -> Option<Stack> {
        blessed(id, amount, 0)
    }

    fn blessed(id: u32, amount: u32, bless: u32) -> Option<Stack> {
        Some(Stack {
            bless,
            ..Stack::new(id, amount)
        })
    }

    #[test]
    fn accessories_dress_only_their_kind_of_weapon() {
        // Broom (two-handed), wrench (one-handed), slingshot (bow), deep pan (shield).
        assert_eq!(dressed(Some(350001), 560000), 350001);
        assert_eq!(dressed(Some(350001), 410000), 410000);
        assert_eq!(dressed(Some(360001), 410000), 360001);
        assert_eq!(dressed(Some(360001), 500000), 500000);
        assert_eq!(dressed(Some(370001), 500000), 370001);
        assert_eq!(dressed(Some(380001), 900000), 380001);
        assert_eq!(dressed(Some(380001), 560000), 560000);
        assert_eq!(dressed(None, 560000), 560000);
    }

    #[test]
    fn tidying_keeps_every_item_and_settles() {
        let mut inv = Inventory::default();
        for (cell, id) in [(3, 1000000), (8, 130009), (17, 410309), (40, 1000000)] {
            inv.bag[cell] = stack(id);
        }
        let ids = |inv: &Inventory| {
            let mut ids: Vec<u32> = inv.bag.iter().flatten().map(|s| s.id).collect();
            ids.sort_unstable();
            ids
        };
        let before = ids(&inv);
        assert!(inv.tidy());
        assert_eq!(ids(&inv), before);
        assert_eq!(inv.bag[0], stack(130009));
        assert!(!inv.tidy(), "tidy already");
    }

    #[test]
    fn items_take_their_cells_and_land_on_one_item_at_most() {
        let mut inv = Inventory::default();
        inv.bag[0] = stack(130009);
        assert!(!inv.fits(1, 1000000) && !inv.fits(13, 1000000) && inv.fits(2, 1000000));
        assert_eq!(inv.at_cell(13), Some(0));
        assert!(
            !inv.fits(BAG_COLUMNS - 1, 130009) && !inv.fits(BAG_SLOTS - BAG_COLUMNS, 420309),
            "it would stick out"
        );
        assert_eq!(inv.free_spot(130009), Some(2));
        // A sword on the armour's right column swaps with it; on two items, it doesn't move.
        inv.bag[2] = stack(420309);
        assert!(inv.swap_unchecked(Spot::Bag(2), Spot::Bag(1)));
        assert_eq!(inv.bag[1], stack(420309));
        assert_eq!(inv.bag[2], stack(130009));
        inv.bag[0] = stack(1000000);
        let before = inv;
        assert!(!inv.swap_unchecked(Spot::Bag(2), Spot::Bag(0)));
        assert_eq!(inv, before);
        assert!(inv.swap_unchecked(Spot::Bag(0), Spot::Bag(4)));
        assert_eq!(inv.bag[4], stack(1000000));
    }

    #[test]
    fn a_two_handed_weapon_empties_the_other_hand_if_the_bag_has_room() {
        let right = Spot::Worn(Gear::Right);
        let left = Spot::Worn(Gear::Left);
        let mut inv = Inventory {
            bag: [stack(1000000); BAG_SLOTS],
            worn: [None; WORN_SLOTS],
            ..Inventory::default()
        };
        inv.set(right, stack(420309));
        inv.set(left, stack(900209));
        for cell in [0, 6, 12, 18] {
            inv.bag[cell] = None;
        }
        inv.bag[0] = stack(560209);
        // The sword takes the spear's column; the shield finds no room after it.
        let full = inv;
        assert!(!inv.swap_unchecked(Spot::Bag(0), right));
        assert_eq!(inv, full);
        assert!(
            !inv.swap_unchecked(Spot::Bag(2), left),
            "a potion is no offhand"
        );

        for cell in [1, 7, 13, 2, 8, 14] {
            inv.bag[cell] = None;
        }
        assert!(inv.swap_unchecked(Spot::Bag(0), right));
        assert_eq!(inv.get(right), stack(560209));
        assert_eq!(inv.get(left), None);
        assert_eq!(inv.bag[0], stack(420309));
        assert_eq!(inv.bag[1], stack(900209));
        assert!(
            !inv.swap_unchecked(Spot::Bag(1), left),
            "no shield beside a spear"
        );

        inv.perseveres = true;
        assert!(inv.swap_unchecked(Spot::Bag(1), left));
        inv.perseveres = false;
        assert!(inv.free_left_hands());
        assert_eq!((inv.get(left), inv.get(right)), (None, stack(560209)));
        inv.bag = [stack(1000000); BAG_SLOTS];
        inv.set(left, stack(900209));
        assert!(!inv.free_left_hands());
    }

    #[test]
    fn the_left_hand_holds_nothing_alone() {
        let right = Spot::Worn(Gear::Right);
        let left = Spot::Worn(Gear::Left);
        for (main, off) in [(410309, 420309), (410309, 900209), (601209, 601209)] {
            let mut inv = Inventory::default();
            inv.bag[0] = stack(off);
            assert!(!inv.swap_unchecked(Spot::Bag(0), left));
            inv.set(right, stack(main));
            assert!(inv.swap_unchecked(Spot::Bag(0), left));
            let mut full = inv;
            full.bag = [stack(1000000); BAG_SLOTS];
            for cell in [0, 6, 12, 18] {
                full.bag[cell] = None;
            }
            assert!(!full.swap_unchecked(right, Spot::Bag(0)));
            assert!(inv.swap_unchecked(right, Spot::Bag(0)));
            assert_eq!((inv.get(right), inv.get(left)), (None, None));
            assert_eq!((inv.count(main) > 0, inv.count(off) > 0), (true, true));
        }
    }

    #[test]
    fn the_alternate_set_wears_the_main_sets_piece_where_it_has_none() {
        let mut inv = Inventory::default();
        inv.set(Spot::Worn(Gear::Head), stack(111009));
        inv.set(Spot::Worn(Gear::Body), stack(130009));
        inv.set(Spot::Worn(Gear::Right), stack(500209));
        inv.set(Spot::Worn(Gear::Left), some(1050000, 2));
        inv.bag[0] = stack(111019);
        inv.bag[2] = stack(420309);
        inv.bag[4] = stack(300172);
        let main = inv.outfit();

        inv.alt_on = true;
        assert_eq!(
            inv.outfit(),
            main,
            "an empty alternate set wears the main one"
        );
        inv.spend_arrow();
        assert_eq!(inv.arrows(), some(1050000, 1), "from the main set's quiver");
        assert!(inv.swap_unchecked(Spot::Bag(0), Spot::Alt(Gear::Head)));
        assert_eq!(
            (inv.worn(Gear::Head), inv.worn(Gear::Body)),
            (Some(111019), Some(130009))
        );
        // A sword in the alternate set leaves the main set's bow and arrows behind, together.
        assert!(inv.swap_unchecked(Spot::Bag(2), Spot::Alt(Gear::Right)));
        assert_eq!((inv.worn(Gear::Right), inv.arrows()), (Some(420309), None));
        assert!(
            !inv.swap_unchecked(Spot::Bag(4), Spot::Alt(Gear::Steed)),
            "no steed in the alternate set"
        );
        assert!(
            !inv.swap_unchecked(Spot::Worn(Gear::Head), Spot::Alt(Gear::Head)),
            "nothing moves between sets"
        );
        assert_eq!(
            inv.use_spot(Profession(10), Spot::Alt(Gear::Head), false)
                .map(|s| matches!(s, Spot::Bag(_))),
            Some(true)
        );

        inv.alt_on = false;
        assert_eq!(
            inv.outfit(),
            main.map(|s| s.map(|s| if is_arrow(s.id) {
                Stack { amount: 1, ..s }
            } else {
                s
            }))
        );
        assert_eq!(inv.alternate().worn(Gear::Head), Some(111019));
        let (bag, worn, alt) = inv.stacks();
        assert_eq!(Inventory::from_stacks(&bag, &worn, &alt, false), inv);
    }

    #[test]
    fn arrows_require_a_bow_and_keep_their_count_when_moved() {
        let ammo = Spot::Bag(0);
        let bow = Spot::Bag(1);
        let sword = Spot::Bag(3);
        let left = Spot::Worn(Gear::Left);
        let right = Spot::Worn(Gear::Right);
        let mut inv = Inventory {
            bag: [None; BAG_SLOTS],
            worn: [None; WORN_SLOTS],
            ..Inventory::default()
        };
        inv.set(ammo, some(1050000, 2));
        inv.set(bow, stack(500209));
        inv.set(sword, stack(420309));
        assert!(!inv.swap_unchecked(ammo, left));
        assert!(inv.swap_unchecked(bow, right));
        assert!(inv.swap_unchecked(ammo, left));
        inv.spend_arrow();
        assert!(inv.swap_unchecked(sword, right));
        assert_eq!(inv.get(left), None);
        assert_eq!(inv.get(ammo), stack(1050000));
        assert!(inv.swap_unchecked(sword, right));
        assert!(inv.swap_unchecked(ammo, left));
        inv.spend_arrow();
        assert_eq!(inv.arrows(), None);
    }

    #[test]
    fn steed_slot_and_properties() {
        assert!(is_steed(300000));
        assert!(is_steed(300172));
        assert!(!is_steed(410309));
        assert_eq!(Gear::of(300172), Some(Gear::Steed));
        assert_eq!(steed_coat(300172), 8);
        assert_eq!(steed_lineage(300000), 0);
        assert_eq!(steed_lineage(300172), 12);
        assert_eq!(steed_mount_id(300000), 801_0000);
        assert_eq!(steed_mount_id(300172), 801_0812);
        assert_eq!(steed_max_vigor(300000), 1000);
        assert_eq!(steed_max_vigor(300172), 3000);
        assert_eq!(steed_speed_percent(300000), 25);
        assert_eq!(steed_speed_percent(300172), 37);

        let mut inv = Inventory::default();
        inv.set(Spot::Bag(0), stack(300172));
        assert!(inv.swap(Profession(10), 1, 3, Spot::Bag(0), Spot::Worn(Gear::Steed)));
        assert_eq!(inv.steed(), Some(300172));
        assert_eq!(inv.max_vigor(), 3000);
        assert_eq!(Gear::of(203009), Some(Gear::Crop));
        inv.bag[1] = stack(203009);
        assert!(!inv.swap(Profession(10), 1, 3, Spot::Bag(1), Spot::Worn(Gear::Crop)));
        assert!(inv.swap(Profession(10), 30, 3, Spot::Bag(1), Spot::Worn(Gear::Crop)));
        assert_eq!(inv.crop(), Some(203009));
        assert_eq!(inv.max_vigor(), 4000);
    }

    #[test]
    fn inventory_random_swaps_conserve_items_and_validity() {
        let mut rng = crate::Rng::new(0x2001);
        let pool = [
            500209, 560209, 1050000, 410209, 420309, 601209, 611209, 612209, 613209, 900209,
            300172, 203009, 1000000, 111009, 130009, 150009, 120009, 160009,
        ];
        let mut inv = Inventory::default();
        for &id in &pool {
            let amount = if is_arrow(id) { 50 } else { 1 };
            let cell = inv.free_spot(id).unwrap();
            inv.bag[cell] = some(id, amount);
        }
        let multiset = |inv: &Inventory| {
            let mut items: Vec<(u32, u32)> = inv
                .bag
                .iter()
                .chain(&inv.worn)
                .chain(&inv.alt)
                .flatten()
                .map(|s| (s.id, s.amount))
                .collect();
            items.sort();
            items
        };
        let initial = multiset(&inv);
        let spots: Vec<Spot> = (0..BAG_SLOTS)
            .map(Spot::Bag)
            .chain(Gear::ALL.into_iter().map(Spot::Worn))
            .chain(Gear::ALL.into_iter().map(Spot::Alt))
            .collect();

        for _ in 0..2000 {
            if rng.usize(20) == 0 {
                inv.alt_on = !inv.alt_on;
            }
            let from = spots[rng.usize(spots.len())];
            let to = spots[rng.usize(spots.len())];
            let before = inv;
            let ok = inv.swap_unchecked(from, to);
            if !ok {
                assert_eq!(inv, before, "failed swap mutated inventory");
            }
            assert_eq!(multiset(&inv), initial, "swap did not conserve items");
            for g in Gear::ALL.into_iter().filter(|g| !ALT_GEAR.contains(g)) {
                assert_eq!(
                    inv.alt[g as usize], None,
                    "{g:?} has no place in the alternate set"
                );
            }
            // Slot legality invariants:
            if let Some(r) = inv.worn(Gear::Right) {
                assert_ne!(r / 1000, 612, "612xxx must never sit in right hand");
            }
            for slot in Gear::ALL {
                if slot == Gear::Left {
                    continue;
                }
                if let Some(id) = inv.worn(slot) {
                    assert_eq!(Gear::of(id), Some(slot), "illegal item {id} in {slot:?}");
                }
            }
            if let Some(l) = inv.worn(Gear::Left) {
                assert!(
                    inv.worn(Gear::Right).is_some(),
                    "{l} alone in the left hand"
                );
                assert!(
                    !inv.worn(Gear::Right).is_some_and(is_two_handed),
                    "{l} beside a two-handed weapon"
                );
                if is_arrow(l) {
                    assert!(inv.bow().is_some(), "arrow worn without bow");
                } else if Gear::of(l) == Some(Gear::Right)
                    && let Some(r) = inv.worn(Gear::Right)
                {
                    assert!(
                        Gear::dual_stance(r, l).is_some(),
                        "illegal dual pair ({r}, {l})"
                    );
                }
            }
            let (bag, worn, alt) = inv.stacks();
            assert_eq!(Inventory::from_stacks(&bag, &worn, &alt, inv.alt_on), inv);
        }
    }

    #[test]
    fn steed_and_charge_invariants() {
        use crate::hero::{Subclass, Subclasses};
        let mut inv = Inventory::default();
        let mut jobs = Subclasses::default();
        assert_eq!(inv.mount_speed(&jobs), 1.0);
        for base in data::get()
            .all_items()
            .filter(|i| is_steed(i.id) && steed_lineage(i.id) == 0)
        {
            for lineage in 0..=data::MAX_LINEAGE {
                let id = base.id + lineage;
                assert!(
                    data::get()
                        .item(id)
                        .unwrap()
                        .name
                        .ends_with(&format!("(+{lineage})"))
                );
                assert_eq!(steed_coat(id), steed_coat(base.id));
                inv.set(Spot::Worn(Gear::Steed), stack(id));
                assert!((inv.mount_speed(&jobs) - 1.25 - lineage as f32 / 100.0).abs() < 1e-5);
            }
        }
        inv.set(Spot::Worn(Gear::Steed), stack(300172));
        jobs.joined.push(Subclass {
            key: "wrangler".into(),
            level: 0,
        });
        for rank in 0..=data::SUBCLASS_TOP {
            jobs.joined[0].level = rank;
            for (quality, id) in [203003, 203006, 203007, 203008, 203009]
                .into_iter()
                .enumerate()
            {
                inv.set(Spot::Worn(Gear::Crop), stack(id));
                let expected = (137 + rank as usize + quality) as f32 / 100.0;
                assert!((inv.mount_speed(&jobs) - expected).abs() < 1e-5);
            }
        }
        assert_eq!(inv.mount_speed(&jobs), 1.5);
        let mut rng = crate::Rng::new(0x2002);
        for _ in 0..500 {
            let max = rng.range(1000, 5000) as u32;
            // Charged till it's winded, then rested till it isn't.
            let (mut v, mut spent) = (max, false);
            while !spent {
                v = v.saturating_sub(CHARGE_VIGOR);
                spent = winded(spent, v, max);
            }
            assert!(v < CHARGE_VIGOR);
            for (eased, secs) in [(false, 90), (true, 30)] {
                let (mut v, mut spent) = (v, spent);
                for sec in 1..=secs {
                    v = (v + vigor_regen(max, eased)).min(max);
                    spent = winded(spent, v, max);
                    assert_eq!(spent, v * 5 < max, "{v} of {max} after {sec} s");
                }
                assert_eq!(v, max);
            }
        }
    }

    #[test]
    fn a_weapon_reaches_as_far_as_it_is_long() {
        // Bare hands, prayer beads, blade, katana, rapier, glaive, spear, scythe.
        for (id, reach) in [
            (None, 1),
            (Some(610009), 1),
            (Some(410009), 2),
            (Some(601009), 2),
            (Some(611009), 3),
            (Some(510009), 3),
            (Some(560009), 3),
            (Some(511009), 4),
        ] {
            assert_eq!(attack_range(id, None), reach, "{id:?}");
        }
    }

    #[test]
    fn gear_positions_default_to_far_sides_from_north_and_clamp() {
        assert_eq!(default_gear_pos(Gear::Left, 410009), [0, 0]);
        assert_eq!(default_gear_pos(Gear::Right, 410009), [1, 0]);
        assert_eq!(default_gear_pos(Gear::Right, 500009), [0, 0]);
        assert_eq!(default_gear_pos(Gear::Left, 1050000), [0, 0]);
        assert_eq!(default_gear_pos(Gear::Right, 613009), [1, 0]);
        assert_eq!(clamp_gear_pos(Gear::Left, 900009, [1, 2]), [0, 1]);
    }

    #[test]
    fn every_class_starts_in_bound_gear_it_can_wear() {
        for first in [10, 20, 40, 50, 60, 70, 100] {
            let class = data::get().class(first);
            let inv = Inventory::starter(first);
            assert!(inv.worn[Gear::Right as usize].is_some(), "{}", class.key);
            assert!(inv.worn[Gear::Body as usize].is_some(), "{}", class.key);
            // All but its potions.
            assert_eq!(inv.worn.iter().flatten().count(), class.starter.len() - 1);
            for g in Gear::ALL {
                if let Some(stack) = inv.worn[g as usize] {
                    assert!(can_equip(Profession(first), 1, stack.id, g), "{}", stack.id);
                    assert!((1..=4).all(|body| cut_for(stack.id, body)));
                    assert!(stack.bound);
                    assert_eq!(Stack::from(<[u32; 3]>::from(stack)), stack);
                }
            }
        }
    }

    #[test]
    fn blessings_rise_to_seven_and_add_up_over_what_is_worn() {
        let (mut bless, mut gems) = (0, 0);
        while let Some((next, needed)) = next_bless(bless) {
            assert!(next > bless && valid_bless(130009, next));
            (bless, gems) = (next, gems + needed);
        }
        assert_eq!((bless, gems), (7, 14));
        assert!(!valid_bless(130009, 2));
        for plain in [1050000, 300000, 203009, 181305, 1088001] {
            assert!(!can_bless(plain), "{plain}");
        }

        let mut inv = Inventory::default();
        inv.worn[Gear::Body as usize] = blessed(130009, 1, 7);
        inv.worn[Gear::Ring as usize] = blessed(150009, 1, 3);
        inv.bag[0] = blessed(150009, 1, 5);
        inv.alt[Gear::Ring as usize] = blessed(150009, 1, 1);
        assert_eq!(inv.blessing(), 10);
        inv.alt_on = true;
        assert_eq!(inv.blessing(), 8, "the alternate ring is worn instead");
        let (bag, worn, alt) = inv.stacks();
        assert_eq!(Inventory::from_stacks(&bag, &worn, &alt, true), inv);
    }

    #[test]
    fn garments_are_worn_by_whom_they_are_cut_for() {
        let mut inv = Inventory::default();
        inv.bag[0] = stack(182_335);
        let worn = Spot::Worn(Gear::Garment);
        assert!(!inv.swap(Profession(10), 1, 3, Spot::Bag(0), worn));
        assert!(inv.swap(Profession(10), 1, 1, Spot::Bag(0), worn));
    }
}
