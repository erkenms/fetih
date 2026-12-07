//! Spells as `ini/magictype.dat` has them, a line a level with fields ending in `@@` (0 id,
//! 1 type, 2 sort, 3 name, 7 target flags, 8 level, 9 mana, 10 power, 14 range, 15 distance,
//! 21 use_xp), and as
//! `ini/MagicEffect.ini` shows them: `[<type><level>]`, where level 0 holds what the others
//! leave out.

use std::collections::HashMap;

use anyhow::{Context, Result};
use tq::Vfs;

/// magictype's sorts this client casts.
pub const ATTACK: u32 = 1;
pub const HEAL: u32 = 2;
/// Every monster within `range` of the hero, or of the cell aimed at with target flag 4.
pub const AREA: u32 = 5;
pub const AT_CELL: u32 = 4;

pub struct Rank {
    pub mana: u32,
    pub power: u32,
    /// How many cells away the target may stand.
    pub distance: i32,
    /// How far from where it lands an area spell reaches.
    pub range: i32,
    pub desc: String,
}

/// Which `CDlgQuery_Skill` tab lists a spell, by magictype's use_xp: kung fu (2), magic (0),
/// XP skills (1); `CDlgNormalSkill` leaves the XP skills out.
#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    KungFu,
    Magic,
    Xp,
}

pub struct Magic {
    pub name: String,
    pub sort: u32,
    pub target: u32,
    pub tab: Tab,
    pub ranks: Vec<Rank>,
    /// `ActOfAttacker`, played with `IntoneEffect` for `IntoneDuration` and
    /// `Role3DEffectOfAttaker` on the caster.
    pub action: u32,
    pub intone_ms: f64,
    pub intone_effect: String,
    pub caster_effect: String,
    /// `TraceEffect` flies from `TraceEffectOriginYOffset` over the caster's feet to
    /// `TraceEffectTargetYOffset` over the target's, covering `(speed + accel * t) * t` world
    /// pixels in `t` s (`TraceEffectSpeed`, `TraceEffectAcceleration`).
    pub trace_effect: String,
    pub trace_heights: (f32, f32),
    pub trace_speed: (f32, f32),
    /// `Role3DEffectOfTarget` and `SoundOfTarget` start `DelayOfTarget3DEffect` after the
    /// intone and the flight; the target is hurt `WoundDelayOfTarget` after that.
    pub target_effect: String,
    pub sound: String,
    pub target_delay: f64,
    pub wound_delay: f64,
    /// `CoolDown`: the least time from one cast of it to the next.
    pub cooldown: f64,
}

impl Magic {
    /// `MagicSkillType<type>` in `ani/Magic.Ani`, 50 × 50 of a 64 × 64 texture.
    pub fn icon(id: u32) -> String {
        format!("magicskilltype{id}")
    }

    /// How long its trace flies `distance` world pixels.
    pub fn flight_ms(&self, distance: f32) -> f64 {
        if self.trace_effect.is_empty() || distance <= 0.0 {
            return 0.0;
        }
        let (v, a) = self.trace_speed;
        let t = if a == 0.0 { distance / v.max(1.0) } else { (-v + (v * v + 4.0 * a * distance).sqrt()) / (2.0 * a) };
        t as f64 * 1000.0
    }
}

pub fn load(vfs: &Vfs) -> Result<HashMap<u32, Magic>> {
    let data = tq::dat(&vfs.read("ini/magictype.dat").context("no ini/magictype.dat")?);
    let effects = tq::ini(&vfs.read("ini/MagicEffect.ini").context("no ini/MagicEffect.ini")?);
    let mut rows: HashMap<u32, Vec<(usize, Rank)>> = HashMap::new();
    // Name, sort, target flags and use_xp, from level 0.
    let mut heads: HashMap<u32, (String, u32, u32, i64)> = HashMap::new();
    for line in String::from_utf8_lossy(&data).lines() {
        let f: Vec<&str> = line.split("@@").collect();
        let n: Vec<i64> = f.iter().map(|v| v.trim().parse().unwrap_or(0)).collect();
        let (Some(&id), Some(&level), Some(name)) = (n.get(1), n.get(8), f.get(3)) else { continue };
        if n.len() < 22 || id <= 0 {
            continue;
        }
        let desc = effects
            .get(&format!("{id}{level}"))
            .and_then(|s| s.get("desc"))
            .map_or_else(String::new, |d| d.replace('~', " "));
        let rank = Rank {
            mana: n[9] as u32,
            power: n[10] as u32,
            range: n[14] as i32,
            distance: n[15] as i32,
            desc,
        };
        if level == 0 {
            heads.insert(id as u32, (name.to_string(), n[2] as u32, n[7] as u32, n[21]));
        }
        rows.entry(id as u32).or_default().push((level as usize, rank));
    }
    let mut out = HashMap::new();
    for (id, mut ranks) in rows {
        ranks.sort_by_key(|(level, _)| *level);
        ranks.dedup_by_key(|(level, _)| *level);
        let Some((name, sort, target, use_xp)) = heads.remove(&id) else { continue };
        if ranks.iter().enumerate().any(|(i, (level, _))| i != *level) {
            continue;
        }
        let art = effects.get(&format!("{id}0"));
        let get = |k: &str| art.and_then(|s| s.get(k)).cloned().unwrap_or_default();
        let num = |k: &str, default: f32| get(k).parse().unwrap_or(default);
        out.insert(id, Magic {
            name,
            sort,
            target,
            tab: match use_xp {
                1 => Tab::Xp,
                2 => Tab::KungFu,
                _ => Tab::Magic,
            },
            action: num("actofattacker", 0.0) as u32,
            intone_ms: num("intoneduration", 0.0) as f64,
            intone_effect: get("intoneeffect"),
            caster_effect: get("role3deffectofattaker"),
            trace_effect: get("traceeffect"),
            trace_heights: (num("traceeffectoriginyoffset", 0.0), num("traceeffecttargetyoffset", 0.0)),
            trace_speed: (num("traceeffectspeed", 100.0), num("traceeffectacceleration", 300.0)),
            target_effect: get("role3deffectoftarget"),
            sound: get("soundoftarget").replace('\\', "/"),
            target_delay: num("delayoftarget3deffect", 0.0) as f64,
            wound_delay: num("wounddelayoftarget", 0.0) as f64,
            cooldown: num("cooldown", 0.0) as f64,
            ranks: ranks.into_iter().map(|(_, rank)| rank).collect(),
        });
    }
    Ok(out)
}

/// A spell the hero knows, at the level whose numbers it casts with.
#[derive(Clone, Copy)]
pub struct Skill {
    pub id: u32,
    pub level: usize,
}

/// The spells cast so far, until something hands them out.
pub const STARTER: [u32; 12] = [1000, 1005, 1001, 1055, 1150, 1180, 1120, 1160, 1175, 1165, 1002, 1170];

#[test]
fn spells_load_what_they_cast_with() {
    let Ok(vfs) = Vfs::open(&std::path::Path::new(&std::env::var("HOME").unwrap()).join("Developer/co-clients/win/5939")) else {
        return;
    };
    let magics = load(&vfs).unwrap();
    let thunder = &magics[&1000];
    assert_eq!(thunder.name, "Thunder");
    assert_eq!((thunder.ranks[0].mana, thunder.ranks[0].power, thunder.ranks[0].distance), (1, 7, 9));
    assert_eq!((thunder.action, thunder.intone_ms, thunder.sort), (903, 500.0, ATTACK));
    assert!(thunder.tab == Tab::Magic && magics[&1010].tab == Tab::Xp && magics[&1045].tab == Tab::KungFu);
    assert_eq!(magics[&1150].trace_effect, "fireball-fly2");
    assert_eq!((magics[&1120].sort, magics[&1120].target & AT_CELL, magics[&1120].ranks[0].range), (AREA, AT_CELL, 8));
    assert_eq!((magics[&1180].target_delay, magics[&1180].wound_delay), (500.0, 500.0));
    assert!(STARTER.iter().all(|id| magics.contains_key(id)));
}
