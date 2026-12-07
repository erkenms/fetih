//! Spells as `ini/magictype.dat` has them, a line a level with fields ending in `@@` (0 id,
//! 1 type, 3 name, 8 level, 9 mana, 10 power, 15 distance, 18 experience to the next level,
//! 20 the hero level that gains it), and as `ini/MagicEffect.ini` shows them: `[<type><level>]`,
//! where level 0 holds what the others leave out.

use std::collections::HashMap;

use anyhow::{Context, Result};
use tq::Vfs;

pub struct Rank {
    pub mana: u32,
    pub power: u32,
    /// How many cells away the target may stand.
    pub distance: i32,
    /// Experience to the next level, 0 at the last; gained only from `need_level` on.
    pub need_exp: u32,
    pub need_level: u32,
    pub desc: String,
}

pub struct Magic {
    pub name: String,
    pub ranks: Vec<Rank>,
    /// `ActOfAttacker`, played for `IntoneDuration` with `IntoneEffect` on the caster; then
    /// `Role3DEffectOfTarget` and `SoundOfTarget` on the target, which is hurt at once.
    pub action: u32,
    pub intone_ms: f64,
    pub intone_effect: String,
    pub target_effect: String,
    pub sound: String,
}

impl Magic {
    /// `MagicSkillType<type>` in `ani/Magic.Ani`, 50 × 50 of a 64 × 64 texture.
    pub fn icon(id: u32) -> String {
        format!("magicskilltype{id}")
    }
}

pub fn load(vfs: &Vfs) -> Result<HashMap<u32, Magic>> {
    let data = tq::dat(&vfs.read("ini/magictype.dat").context("no ini/magictype.dat")?);
    let effects = tq::ini(&vfs.read("ini/MagicEffect.ini").context("no ini/MagicEffect.ini")?);
    let mut rows: HashMap<u32, Vec<(usize, String, Rank)>> = HashMap::new();
    for line in String::from_utf8_lossy(&data).lines() {
        let f: Vec<&str> = line.split("@@").collect();
        let n = |i: usize| f.get(i).and_then(|v| v.trim().parse::<i64>().ok());
        let (Some(id), Some(level), Some(name)) = (n(1), n(8), f.get(3)) else { continue };
        let desc = effects
            .get(&format!("{id}{level}"))
            .and_then(|s| s.get("desc"))
            .map_or_else(String::new, |d| d.replace('~', " "));
        rows.entry(id as u32).or_default().push((
            level as usize,
            name.to_string(),
            Rank {
                mana: n(9).unwrap_or(0) as u32,
                power: n(10).unwrap_or(0) as u32,
                distance: n(15).unwrap_or(0) as i32,
                need_exp: n(18).unwrap_or(0) as u32,
                need_level: n(20).unwrap_or(0) as u32,
                desc,
            },
        ));
    }
    let mut out = HashMap::new();
    for (id, mut ranks) in rows {
        ranks.sort_by_key(|(level, ..)| *level);
        ranks.dedup_by_key(|(level, ..)| *level);
        if ranks.iter().enumerate().any(|(i, (level, ..))| i != *level) {
            continue;
        }
        let art = effects.get(&format!("{id}0"));
        let get = |k: &str| art.and_then(|s| s.get(k)).cloned().unwrap_or_default();
        out.insert(id, Magic {
            name: ranks[0].1.clone(),
            action: get("actofattacker").parse().unwrap_or(0),
            intone_ms: get("intoneduration").parse().unwrap_or(0.0),
            intone_effect: get("intoneeffect"),
            target_effect: get("role3deffectoftarget"),
            sound: get("soundoftarget").replace('\\', "/"),
            ranks: ranks.into_iter().map(|(.., rank)| rank).collect(),
        });
    }
    Ok(out)
}

/// A spell the hero knows.
#[derive(Clone, Copy)]
pub struct Skill {
    pub id: u32,
    pub level: usize,
    pub exp: u32,
}

impl Skill {
    /// Experience from damage done, a level up once it reaches what the level needs.
    pub fn train(&mut self, magic: &Magic, amount: u32, hero_level: u32) {
        let Some(rank) = magic.ranks.get(self.level) else { return };
        if rank.need_exp == 0 || hero_level < rank.need_level || self.level + 1 >= magic.ranks.len() {
            return;
        }
        self.exp = self.exp.saturating_add(amount);
        if self.exp >= rank.need_exp {
            self.exp -= rank.need_exp;
            self.level += 1;
        }
    }
}

#[test]
fn thunder_trains_up_only_from_its_hero_level() {
    let Ok(vfs) = Vfs::open(&std::path::Path::new(&std::env::var("HOME").unwrap()).join("Developer/co-clients/win/5939")) else {
        return;
    };
    let magics = load(&vfs).unwrap();
    let thunder = &magics[&1000];
    assert_eq!(thunder.name, "Thunder");
    assert_eq!((thunder.ranks[0].mana, thunder.ranks[0].power, thunder.ranks[0].distance), (1, 7, 9));
    assert_eq!((thunder.action, thunder.intone_ms), (903, 500.0));
    let mut skill = Skill { id: 1000, level: 0, exp: 0 };
    skill.train(thunder, 2500, 1);
    assert_eq!((skill.level, skill.exp), (1, 500));
    skill.train(thunder, 200_000, 9);
    assert_eq!((skill.level, skill.exp), (1, 500));
    skill.train(thunder, 200_000, 10);
    assert_eq!(skill.level, 2);
}
