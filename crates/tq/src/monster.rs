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

#[derive(Clone)]
pub struct Kind {
    pub name: String,
    pub look: u32,
    pub level: u32,
    pub life: u32,
    /// `ZoomPercent`: the model's size, and how high its name and life bar sit.
    pub zoom: u32,
}

pub fn kinds(vfs: &Vfs) -> Result<HashMap<String, Kind>> {
    let dat = vfs.read("ini/monster.dat").context("no ini/monster.dat")?;
    Ok(crate::ini(&crate::dat(&dat))
        .into_iter()
        .filter_map(|(name, f)| {
            let n = |k: &str| f.get(k)?.parse::<u32>().ok();
            let name = name.replace('`', "'");
            let look = *LOOKS.get(n("typeid")?.checked_sub(1)? as usize)?;
            let kind = Kind {
                name: name.clone(),
                look,
                level: n("level").unwrap_or(1),
                life: n("maxlife").unwrap_or(1).max(1),
                zoom: n("zoompercent").unwrap_or(100),
            };
            Some((name, kind))
        })
        .collect())
}

