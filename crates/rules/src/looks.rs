//! What looks cost, how long one that is not bought for good lasts, and the wardrobe that holds
//! those of an account.

use data::Item;
use serde::{Deserialize, Serialize};

/// How many days a lent look lasts.
pub const DAYS: u32 = 14;

const DAY_MS: f64 = 86_400_000.0;
const MINUTE_MS: f64 = 60_000.0;
/// The start of 2026, in Unix milliseconds: what the minutes of a [`Lease`] count from.
const EPOCH_MS: f64 = 1_767_225_600_000.0;

/// How long a look that its hero has not for good still lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lease {
    /// So many days from when it goes into the wardrobe.
    Days(u32),
    /// To the end of this minute.
    Until(u32),
}

impl Lease {
    /// Above this a stored lease is a minute.
    const MOST_DAYS: u32 = 1023;

    pub fn begun(self, now_ms: f64) -> Self {
        match self {
            Self::Days(days) => {
                let end = now_ms - EPOCH_MS + f64::from(days) * DAY_MS;
                Self::Until((end / MINUTE_MS).ceil() as u32)
            }
            begun => begun,
        }
    }

    /// The minutes left at `now_ms`, whether or not they run.
    pub fn left(self, now_ms: f64) -> u32 {
        match self {
            Self::Days(days) => days * 24 * 60,
            Self::Until(minute) => {
                (f64::from(minute) - (now_ms - EPOCH_MS) / MINUTE_MS).ceil() as u32
            }
        }
    }

    pub(crate) fn pack(of: Option<Self>) -> u32 {
        match of {
            None => 0,
            Some(Self::Days(days)) => days.min(Self::MOST_DAYS),
            Some(Self::Until(minute)) => minute + Self::MOST_DAYS + 1,
        }
    }

    pub(crate) fn unpack(packed: u32) -> Option<Self> {
        match packed {
            0 => None,
            days if days <= Self::MOST_DAYS => Some(Self::Days(days)),
            minute => Some(Self::Until(minute - Self::MOST_DAYS - 1)),
        }
    }
}

/// What a look changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Part {
    Garment,
    Mount,
    OneHanded,
    TwoHanded,
    Bow,
    Shield,
}

/// The look a hero chose for each [`Part`].
pub type Outfit = [Option<u32>; 6];

impl Part {
    pub const ALL: [Self; 6] = [
        Self::Garment,
        Self::Mount,
        Self::OneHanded,
        Self::TwoHanded,
        Self::Bow,
        Self::Shield,
    ];

    pub fn of(id: u32) -> Option<Self> {
        Some(match id / 1000 {
            // 899 is our own: the Performer's suit.
            181..=194 | 899 => Self::Garment,
            200 => Self::Mount,
            360 => Self::OneHanded,
            350 => Self::TwoHanded,
            370 => Self::Bow,
            380 => Self::Shield,
            _ => return None,
        })
    }
}

/// The looks of an account, which all its heroes wear: each for good, or until its lease ends.
/// None ever comes out again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wardrobe(pub Vec<(u32, Option<Lease>)>);

impl Wardrobe {
    pub fn get(&self, id: u32) -> Option<Option<Lease>> {
        let look = self.0.iter().find(|look| look.0 == id)?;
        Some(look.1)
    }

    pub fn has(&self, id: u32) -> bool {
        self.get(id).is_some()
    }

    /// Puts look `id` in; not if it is there for good. Days come on top of those left.
    pub fn add(&mut self, id: u32, lease: Option<Lease>, now_ms: f64) -> bool {
        let Some(look) = self.0.iter_mut().find(|look| look.0 == id) else {
            self.0.push((id, lease.map(|lease| lease.begun(now_ms))));
            return true;
        };
        let Some(had) = look.1 else { return false };
        let left = f64::from(had.left(now_ms)) * MINUTE_MS;
        look.1 = lease.map(|lease| lease.begun(now_ms + left));
        true
    }

    /// Takes out the looks whose time is over.
    pub fn expire(&mut self, now_ms: f64) -> Vec<u32> {
        let over = |look: &mut (u32, Option<Lease>)| look.1.is_some_and(|l| l.left(now_ms) == 0);
        self.0.extract_if(.., over).map(|look| look.0).collect()
    }

    /// Keeps of `outfit` what is here.
    pub fn allows(&self, outfit: Outfit) -> Outfit {
        outfit.map(|id| id.filter(|&id| self.has(id)))
    }
}

/// A price, in lira and in US cents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price {
    pub lira: u32,
    pub cents: u32,
}

const fn price(lira: u32, cents: u32) -> Price {
    Price { lira, cents }
}

impl Price {
    /// What is taken until looks are sold for money.
    pub fn silver(self) -> u32 {
        self.lira * 10_000
    }

    /// As the player's language pays.
    pub fn shown(self) -> String {
        match data::lang() {
            data::Lang::Tr => format!("₺{}", self.lira),
            data::Lang::En => format!("${}.{:02}", self.cents / 100, self.cents % 100),
        }
    }
}

/// By tier: for good, and lent. The lira's are close to the dollars', as anyone may pay in either.
const WORN: [[Price; 2]; 3] = [
    [price(199, 399), price(75, 149)],
    [price(349, 699), price(129, 249)],
    [price(499, 999), price(179, 349)],
];
/// A look for a weapon is never lent.
const HELD: [Price; 3] = [price(99, 199), price(149, 299), price(249, 499)];

/// What a look costs, for good or `lent`; none if it isn't sold so.
pub fn cost(item: &Item, lent: bool) -> Option<Price> {
    let tier = item.tier.checked_sub(1)? as usize;
    match item.kind_key.as_str() {
        "garment" | "mount_armor" => Some(WORN[tier][usize::from(lent)]),
        _ => (!lent).then_some(HELD[tier]),
    }
}
