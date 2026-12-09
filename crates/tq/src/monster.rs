//! Monster kinds: `ini/monster.dat` gives their names, life, level and size; their looks come
//! from the server, so the classic ones are listed here.

use std::collections::HashMap;

use anyhow::{Context, Result};

use crate::Vfs;

/// Lookface by `monster.dat` TypeID, from fetih-legacy's `data/monsters.json` (whose ids are
/// the TypeIDs); each checked by drawing it beside its name.
const LOOKS: [u32; 25] = [
    104, 304, 132, 108, 108, 203, 201, 202, 202, 156, 156, 103, 204, 131, 105, 105, 200, 205, 205,
    206, 304, 304, 332, 308, 308,
];

/// How each `monster.dat` TypeID fights, from fetih-legacy's `data/monsters.json`, whose
/// levels match this client's: least and most attack, how many cells it reaches and sees.
/// All of them go for heroes on sight (`attackUser` 3).
const FIGHT: [(u32, u32, i32, i32); 25] = [
    (5, 6, 1, 1), (15, 16, 1, 6), (31, 35, 1, 8), (42, 46, 1, 8), (53, 60, 1, 8),
    (65, 73, 1, 8), (81, 89, 1, 8), (103, 114, 1, 8), (119, 133, 1, 8), (156, 173, 1, 8),
    (200, 222, 1, 8), (253, 281, 1, 8), (315, 350, 1, 8), (397, 439, 1, 8), (448, 496, 1, 8),
    (532, 589, 1, 8), (624, 691, 1, 12), (731, 810, 1, 8), (855, 946, 1, 10), (1134, 1253, 1, 10),
    (7, 8, 9, 15), (19, 20, 9, 15), (39, 44, 9, 15), (53, 58, 9, 15), (67, 75, 9, 15),
];

/// Silver and potion drops for the same monsters in fetih-legacy's data/monsters.json.
const LOOT: [(u32, u32, u32); 25] = [
    (5, 1000000, 1001000), (12, 1000000, 1001000), (16, 1000000, 1001000), (20, 1000000, 1001000),
    (22, 1000010, 1001010), (27, 1000010, 1001010), (31, 1000010, 1001010), (36, 1000010, 1001010),
    (52, 1000020, 1001020), (58, 1000020, 1001020), (63, 1000020, 1001020), (69, 1000020, 1001020),
    (89, 1000030, 1001030), (98, 1000030, 1001030), (106, 1000030, 1001030), (114, 1000030, 1001030),
    (140, 1002000, 1001040), (149, 1002000, 1001040), (156, 1002000, 1001040), (176, 1002010, 1002030),
    (5, 1000000, 1001000), (12, 1000010, 1001000), (16, 1000020, 1001000), (20, 1000020, 1001010),
    (22, 1000030, 1001010),
];

#[derive(Clone)]
pub struct Kind {
    pub name: String,
    pub look: u32,
    pub level: u32,
    pub life: u32,
    pub boss: bool,
    /// `ZoomPercent`: the model's size, and how high its name and life bar sit.
    pub zoom: u32,
    pub attack: (u32, u32),
    /// Cells it hits from, and sees a hero from.
    pub reach: i32,
    pub sight: i32,
    pub loot: (u32, u32, u32),
}

pub fn kinds(vfs: &Vfs) -> Result<HashMap<String, Kind>> {
    let dat = vfs.read("ini/monster.dat").context("no ini/monster.dat")?;
    Ok(crate::ini(&crate::dat(&dat))
        .into_iter()
        .filter_map(|(name, f)| {
            let n = |k: &str| f.get(k)?.parse::<u32>().ok();
            let name = name.replace('`', "'");
            let ty = n("typeid")?.checked_sub(1)? as usize;
            let look = *LOOKS.get(ty)?;
            let (lo, hi, reach, sight) = FIGHT[ty];
            let kind = Kind {
                name: name.clone(),
                look,
                level: n("level").unwrap_or(1),
                life: n("maxlife").unwrap_or(1).max(1),
                boss: n("boss").is_some_and(|flag| flag != 0),
                zoom: n("zoompercent").unwrap_or(100),
                attack: (lo, hi),
                reach,
                sight,
                loot: LOOT[ty],
            };
            Some((name, kind))
        })
        .collect())
}

