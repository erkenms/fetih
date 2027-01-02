//! What looks cost, and how long one that is not bought for good lasts.

use crate::gear::Stack;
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
    /// So many days from when it is first worn.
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

    pub fn less(self, paid: Self) -> Self {
        price(self.lira - paid.lira, self.cents - paid.cents)
    }
}

/// By tier: for good, and lent.
const WORN: [[Price; 2]; 3] = [
    [price(149, 399), price(49, 149)],
    [price(269, 699), price(89, 249)],
    [price(399, 999), price(129, 349)],
];
/// A look for a weapon is never lent.
const HELD: [Price; 3] = [price(69, 199), price(119, 299), price(179, 499)];

/// What a look costs, for good or `lent`; none if it isn't sold so.
pub fn cost(item: &Item, lent: bool) -> Option<Price> {
    let tier = item.tier.checked_sub(1)? as usize;
    match item.kind_key.as_str() {
        "garment" | "mount_armor" => Some(WORN[tier][usize::from(lent)]),
        _ => (!lent).then_some(HELD[tier]),
    }
}

/// What is left to pay to have `stack`, a lent look, for good.
pub fn rest(stack: Stack) -> Option<Price> {
    stack.lease?;
    let item = data::get().item(stack.id)?;
    Some(cost(item, false)?.less(cost(item, true)?))
}
