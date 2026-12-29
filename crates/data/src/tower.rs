//! The tower's floors, and their monsters: kinds of the world made as strong as the floor.

use std::collections::HashMap;

use serde::Deserialize;

use crate::{Blow, Cell, MapId, Monster, parse};

/// Floor F is level `BASE` + F / 10.
const BASE: u32 = 40;

const FLOORS: usize = 1000;
/// Past the last floor written, those from this one on come round again, stronger by their level.
const AGAIN_FROM: usize = 30;

/// What its monsters' keys begin with.
pub(crate) const KEY: &str = "tower_";

pub struct Floor {
    pub map: MapId,
    /// Where the hero comes in.
    pub start: Cell,
    /// A kind in `Data::monsters`, how many, and where.
    pub foes: Vec<(String, u32, Cell)>,
    pub no_jump: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    blows: HashMap<String, Blow>,
    rooms: Vec<RawRoom>,
    floors: Vec<RawFloor>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRoom {
    map: String,
    #[serde(default = "first")]
    from: usize,
    start: Cell,
    halls: Vec<Cell>,
}

fn first() -> usize {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFloor {
    #[serde(default)]
    rim: bool,
    #[serde(default)]
    no_jump: bool,
    foes: Vec<RawFoe>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFoe {
    monster: String,
    amount: u32,
    hall: usize,
    #[serde(default)]
    blows: Vec<String>,
    #[serde(default)]
    twins: bool,
    life: Option<u32>,
    strength: Option<u32>,
}

/// The level of floor `floor`, the first being 1.
pub fn level(floor: u32) -> u32 {
    BASE + floor / 10
}

/// The experience a plain monster of `level` gives.
pub fn exp(level: u32) -> u32 {
    820 + level
}

/// Whether `map` is one of its rooms.
pub fn is_room(map: MapId) -> bool {
    let map = map.original();
    crate::get().tower.iter().any(|f| f.map == map)
}

/// A plain monster's life and least attack in the world at `level`, from the fire spirits to the
/// bats.
fn plain(level: u32) -> (f32, f32) {
    let level = level as f32;
    (55.0 + 22.5 * level, 1.2 * level - 2.4)
}

/// Reads the floors and puts their monsters among `monsters`.
pub(crate) fn load(
    monsters: &mut HashMap<String, Monster>,
    map: impl Fn(&str, &str) -> Result<MapId, String>,
) -> Result<Vec<Floor>, String> {
    let raw: Raw = parse("tower.toml")?;
    let mut floors = Vec::new();
    for n in 0..FLOORS {
        let i = match n.checked_sub(raw.floors.len()) {
            Some(past) => AGAIN_FROM + past % (raw.floors.len() - AGAIN_FROM),
            None => n,
        };
        let floor = &raw.floors[i];
        let from = (raw
            .rooms
            .iter()
            .map(|r| r.from)
            .filter(|&f| f <= i + 1)
            .max())
        .ok_or_else(|| format!("tower.toml: no room for floor {}", i + 1))?;
        let rooms: Vec<_> = raw.rooms.iter().filter(|r| r.from == from).collect();
        let room = rooms[(i + 1 - from) % rooms.len()];
        let level = level(n as u32 + 1);
        let mut foes = Vec::new();
        for (k, foe) in floor.foes.iter().enumerate() {
            let file = format!("tower.toml: floor {}", i + 1);
            let base = (monsters.get(&foe.monster))
                .ok_or_else(|| format!("{file}: no monster {}", foe.monster))?;
            let mut blows = (foe.blows.iter())
                .map(|b| (raw.blows.get(b).copied()).ok_or_else(|| format!("{file}: no blow {b}")))
                .collect::<Result<Vec<_>, _>>()?;
            let hall = (foe.hall.checked_sub(1))
                .and_then(|h| room.halls.get(h))
                .ok_or_else(|| format!("{file}: no hall {}", foe.hall))?;
            let ((life, attack), (was_life, was_attack)) = (plain(level), plain(base.level));
            let life = life
                * foe
                    .life
                    .map_or(base.life as f32 / was_life, |p| p as f32 / 100.0);
            let least = attack
                * (foe.strength).map_or(base.attack.0 as f32 / was_attack, |p| p as f32 / 100.0);
            if base.messenger && blows.is_empty() {
                return Err(format!("{file}: a messenger without a blow"));
            }
            if floor.rim {
                for name in ["rim_outer", "rim_mid", "rim_tight"] {
                    let blow = raw
                        .blows
                        .get(name)
                        .copied()
                        .ok_or_else(|| format!("{file}: no blow {name}"))?;
                    if !blow.rim {
                        return Err(format!("{file}: blow {name} is not a rim blow"));
                    }
                    blows.push(blow);
                }
            }
            if foe.twins && foe.amount < 2 {
                return Err(format!("{file}: a twin alone"));
            }
            let key = format!("{KEY}{}_{k}", n + 1);
            let made = Monster {
                key: key.clone(),
                level,
                life: life as u32,
                attack: (least as u32, (least * 1.1) as u32),
                // Keep packs from spotting an idle hero at the entrance of compact rooms.
                sight: base.sight.min(16),
                blows,
                twins: foe.twins,
                king: None,
                drops: Vec::new(),
                ..base.clone()
            };
            monsters.insert(key.clone(), made);
            foes.push((key, foe.amount, *hall));
        }
        floors.push(Floor {
            map: map("tower.toml", &room.map)?,
            start: room.start,
            foes,
            no_jump: floor.no_jump,
        });
    }
    Ok(floors)
}
