//! The gear that monsters leave: of their own level, for any class, and always of a finer grade
//! than the shops sell.

use super::*;
use data::{Job, Monster};
use rules::gear::{Gear, Stack};
use std::sync::OnceLock;

const SLOTS: [Gear; 7] = [
    Gear::Right,
    Gear::Body,
    Gear::Head,
    Gear::Neck,
    Gear::Ring,
    Gear::Boots,
    Gear::Left,
];
/// Of so many kills one leaves a refined, a unique, an elite and a super piece.
const ONE_IN: [u32; 4] = [70, 400, 1800, 20_000];
/// And of so many one leaves a plain piece with a plus of one.
const PLUS_IN: u32 = 40;
/// Those above the common ones leave it so many times as often.
const LEADER: u32 = 5;
/// Percent of the pieces a king or another boss leaves, each time one, that are of each grade.
const OF_BOSS: [u32; 4] = [43, 40, 15, 2];
/// Of so many bosses one leaves a stone, and percent of the stones that are of each plus.
const STONE: u32 = 5;
const STONES: [(&str, u32); 3] = [
    ("plus_stone_1", 80),
    ("plus_stone_2", 17),
    ("plus_stone_3", 3),
];
/// Of so many bosses one leaves a gem for the blessing.
const GEM: u32 = 20;
/// A piece is at most this much above the monster's level, and so much below.
const ABOVE: u32 = 2;
const BELOW: u32 = 14;

/// The plain piece of every kind that a shop sells, by its slot and level.
fn pieces() -> &'static [(Gear, u32, &'static str, u32)] {
    static ALL: OnceLock<Vec<(Gear, u32, &str, u32)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let data = data::get();
        let sold = data.npcs.iter().filter_map(|n| match &n.job {
            Some(Job::Sells(goods)) => Some(goods),
            _ => None,
        });
        let kinds: HashSet<&str> = (sold.flatten())
            .filter_map(|&id| Some(data.item(id)?.kind_key.as_str()))
            .collect();
        let mut all: Vec<_> = (data.all_items())
            .filter(|i| i.id % 10 == 3 && data.item(i.id + 6).is_some())
            .filter(|i| kinds.contains(i.kind_key.as_str()))
            .filter_map(|i| Some((Gear::of(i.id)?, i.level, i.kind_key.as_str(), i.id)))
            .filter(|(slot, ..)| SLOTS.contains(slot))
            .collect();
        all.sort_by_key(|&(_, level, _, id)| (level, id));
        all
    })
}

/// One in so many people leaves its purse.
const PURSE_IN: u32 = 4;

/// What a kill at `level` is worth in silver, on the average of many: `items.toml` prices what
/// beasts leave by the same rule.
fn worth(level: u32) -> u32 {
    50 + level
}

impl World {
    /// The silver a monster of `kind` leaves: now and then, half as much or half as much again.
    /// A king of theirs always leaves that of ten kills.
    pub(super) fn purse_left(&mut self, kind: &Monster) -> Option<u32> {
        if !kind.purse || !kind.boss && self.below(PURSE_IN) != 0 {
            return None;
        }
        let kills = if kind.boss { 10 } else { PURSE_IN };
        Some(worth(kind.level) * kills * (50 + self.below(101)) / 100)
    }

    /// What a monster of `kind` leaves for a hero with `fortune` percent of the common luck.
    pub(super) fn gear_left(&mut self, kind: &Monster, fortune: u32) -> Vec<Stack> {
        let mut left = Vec::new();
        let leads = kind.king.is_some() || kind.messenger || kind.key.ends_with("_elite");
        // No common dove has a sword on it; those who lead have taken one from somebody.
        if !kind.purse && !kind.boss && !leads {
            return left;
        }
        let items = &data::get().items;
        let grade = if kind.boss {
            if self.below(GEM * 100) < fortune {
                left.push(Stack::new(items["super_tortoise_gem"], 1));
            }
            if self.below(STONE * 100) < fortune {
                let mut roll = self.below(100);
                let stone = STONES.iter().find(|&&(_, share)| {
                    let here = roll < share;
                    roll = roll.saturating_sub(share);
                    here
                });
                left.extend(stone.map(|(key, _)| Stack::new(items[*key], 1)));
            }
            let mut roll = self.below(100);
            OF_BOSS.iter().position(|&share| {
                let here = roll < share;
                roll = roll.saturating_sub(share);
                here
            })
        } else {
            let luck = fortune * if leads { LEADER } else { 1 };
            (0..4).rev().find(|&g| self.below(ONE_IN[g] * 100) < luck)
        };
        if let Some(grade) = grade {
            let piece = self.piece(kind.level);
            left.extend(piece.map(|id| Stack::new(id + 3 + grade as u32, 1)));
        }
        let luck = fortune * if leads || kind.boss { LEADER } else { 1 };
        if self.below(PLUS_IN * 100) < luck {
            let piece = self.piece(kind.level);
            left.extend(piece.map(|id| Stack {
                plus: 1,
                ..Stack::new(id, 1)
            }));
        }
        left
    }

    /// A plain piece that fits a monster of `level`: any slot as likely as another.
    fn piece(&mut self, level: u32) -> Option<u32> {
        let first = self.below(SLOTS.len() as u32) as usize;
        let slots = (0..SLOTS.len()).map(|i| SLOTS[(first + i) % SLOTS.len()]);
        for slot in slots {
            let mut best: HashMap<&str, (u32, u32)> = HashMap::new();
            for &(of, at, kind, id) in pieces() {
                if of == slot && at <= level + ABOVE && at + BELOW >= level {
                    best.insert(kind, (at, id));
                }
            }
            let mut fits: Vec<u32> = best.into_values().map(|(_, id)| id).collect();
            fits.sort_unstable();
            if !fits.is_empty() {
                return Some(fits[self.below(fits.len() as u32) as usize]);
            }
        }
        None
    }
}
