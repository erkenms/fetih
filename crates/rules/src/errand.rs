//! What a new hero does first: from one keeper of Twin City to the next, some with a jar to fill.

use crate::hunt::Jar;

pub enum Keeper {
    /// By its key in `npcs.toml`.
    Npc(&'static str),
    /// The master of the hero's class.
    Master,
}

pub struct Errand {
    pub keeper: Keeper,
    /// Its words in `text.toml` begin so.
    pub key: &'static str,
    /// What it wants filled: the monster by its level, and how many souls.
    jar: Option<(u32, u32)>,
    /// How many levels all of it gives.
    pub levels: f64,
}

/// A new hero is at the first, `Hero::errand` 1; who has done all is at 0.
const ERRANDS: [Errand; 5] = [
    Errand {
        keeper: Keeper::Npc("twin_city_captain"),
        key: "errand_captain",
        jar: Some((1, 30)),
        levels: 3.5,
    },
    Errand {
        keeper: Keeper::Npc("twin_city_blacksmith"),
        key: "errand_smith",
        jar: None,
        levels: 0.5,
    },
    Errand {
        keeper: Keeper::Npc("twin_city_pharmacist"),
        key: "errand_pharmacist",
        jar: Some((7, 40)),
        levels: 3.0,
    },
    Errand {
        keeper: Keeper::Npc("twin_city_bank"),
        key: "errand_bank",
        jar: Some((12, 45)),
        levels: 2.5,
    },
    Errand {
        keeper: Keeper::Master,
        key: "errand_master",
        jar: None,
        levels: 0.5,
    },
];

pub fn at(errand: u8) -> Option<&'static Errand> {
    ERRANDS.get(usize::from(errand).checked_sub(1)?)
}

/// The one after `errand`.
pub fn next(errand: u8) -> u8 {
    at(errand + 1).map_or(0, |_| errand + 1)
}

impl Errand {
    pub fn jar(&self) -> Option<Jar> {
        self.jar.map(|(prey, holds)| Jar {
            prey,
            souls: 0,
            holds,
        })
    }

    /// The keeper of a hero of `profession`.
    pub fn keeper(&self, profession: u8) -> Option<&'static data::Npc> {
        let data = data::get();
        match self.keeper {
            Keeper::Npc(key) => data.npc(key),
            Keeper::Master => {
                let class = &data.class(profession).key;
                (data.npcs.iter())
                    .find(|n| matches!(&n.job, Some(data::Job::Promotes(c)) if c == class))
            }
        }
    }
}
