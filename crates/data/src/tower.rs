//! The tower's floors, and their monsters: kinds of the world made as strong as the floor.

use std::collections::HashMap;

use serde::Deserialize;

use crate::{Blow, Cell, MapId, Monster, parse};

/// Floor F is level `BASE` + F / 10.
const BASE: u32 = 40;

/// What its monsters' keys begin with.
pub(crate) const KEY: &str = "tower_";

pub struct Floor {
    pub map: MapId,
    /// Where the hero comes in.
    pub start: Cell,
    /// A kind in `Data::monsters`, how many, and where.
    pub foes: Vec<(String, u32, Cell)>,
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
    start: Cell,
    halls: [Cell; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFloor {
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

/// A plain monster's life and least attack in the world at `level`, between the ratlings and the
/// bats.
fn plain(level: u32) -> (f32, f32) {
    let level = level as f32;
    (246.0 + 10.5 * level, 1.2 * level - 2.4)
}

/// Reads the floors and puts their monsters among `monsters`.
pub(crate) fn load(
    monsters: &mut HashMap<String, Monster>,
    map: impl Fn(&str, &str) -> Result<MapId, String>,
) -> Result<Vec<Floor>, String> {
    let raw: Raw = parse("tower.toml")?;
    let mut floors = Vec::new();
    for (i, (floor, room)) in raw.floors.iter().zip(raw.rooms.iter().cycle()).enumerate() {
        let level = level(i as u32 + 1);
        let mut foes = Vec::new();
        for (n, foe) in floor.foes.iter().enumerate() {
            let file = format!("tower.toml: floor {}", i + 1);
            let base = (monsters.get(&foe.monster))
                .ok_or_else(|| format!("{file}: no monster {}", foe.monster))?;
            let blows = (foe.blows.iter())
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
            let key = format!("{KEY}{}_{n}", i + 1);
            let made = Monster {
                key: key.clone(),
                level,
                life: life as u32,
                attack: (least as u32, (least * 1.1) as u32),
                blows,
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
        });
    }
    Ok(floors)
}
