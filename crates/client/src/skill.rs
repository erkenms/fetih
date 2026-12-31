//! Spells: what they do from `data/skills.toml`, their art as `ini/MagicEffect.ini` shows it
//! (`[<type><level>]`, where level 0 holds what the others leave out).

use std::collections::HashMap;

use anyhow::{Context, Result};
use glam::Vec2;
use tq::Vfs;

pub use rules::skill::*;

pub const FATAL_GLYPHS: [&str; 9] = [
    "endurexpwordlin",
    "endurexpwordb",
    "endurexpwordd",
    "endurexpwordzhe",
    "endurexpwordj",
    "endurexpwordzhen",
    "endurexpwordl",
    "endurexpwordzai",
    "endurexpwordq",
];
pub const FATAL_DIGITS: [&str; 10] = [
    "a-endurexpnum0",
    "a-endurexpnum1",
    "a-endurexpnum2",
    "a-endurexpnum3",
    "a-endurexpnum4",
    "a-endurexpnum5",
    "a-endurexpnum6",
    "a-endurexpnum7",
    "a-endurexpnum8",
    "a-endurexpnum9",
];

/// Looping `statuseffect.ini` 3D effect for a timed skill that is on.
/// Oblivion (`10390`, status 112) has no body aura (`wssfs_cyc` is Soul Shackle status 111);
/// it draws moving afterimages (`CXpDivineIntervention`) instead.
pub fn ult_effect(id: u32) -> Option<&'static str> {
    match id {
        SUPERMAN => Some("SuperSoldier"),
        SUPER_CYCLONE => Some("Tornado"),
        SHURIKEN_VORTEX => Some("cyclonehandcycle"),
        FATAL_STRIKE => Some("endurexpstate"),
        BLADE_FLURRY => Some("moveadding"),
        _ => None,
    }
}

/// Pictures of skills no longer in the game, for those that shared one with another.
pub const PICTURES: [(u32, &str); 26] = [
    (SKIPPING_BLADE, "data/main/skill12.dds"),
    (SWALLOW_RETURN, "data/main/skill11.dds"),
    (POUNCE, "data/main/skill13.dds"),
    (BURIED_BLADE, "data/main/skill3.dds"),
    (DEATH_BLOW, "data/main/skill33.dds"),
    (BLOOD_DEBT, "data/main/xpskilltype3.dds"),
    (CHALLENGE, "data/main/magicskilltype12050.dds"),
    (SHIELD_WALL, "data/main/magicskilltype11160.dds"),
    (SNARE, "data/main/xpskilltype4.dds"),
    (POWDER_KEG, "data/main/magicskilltype11130.dds"),
    (RECALL, "data/main/magicskilltype11670.dds"),
    (SHADOW_STEP, "data/main/magicskilltype11620.dds"),
    (FLYING_KICK, "data/main/xpskilltype2.dds"),
    (TUMBLE, "data/main/skill1280.dds"),
    (FLAME_STEP, "data/main/skill10423.dds"),
    (TIDE, "data/main/skill10422.dds"),
    (EARTH_SPLITTER, "data/main/magicskilltype11990.dds"),
    (FIRE_WALL, "data/main/skill9.dds"),
    (ROAR, "data/main/xpskilltype1015.dds"),
    (SUPERMAN, "data/main/skill26.dds"),
    // Flying Moon, Arrow Rain and Volcano.
    (1320, "data/main/magicskilltype11230.dds"),
    (8030, "data/main/skill2.dds"),
    (FLY, "data/main/skill24.dds"),
    (PERVADE_ID, "data/main/skill20.dds"),
    (1125, "data/main/skill22.dds"),
    (INVISIBILITY, "data/main/skill27.dds"),
];

/// A level of a spell: its numbers, its art, and its tip.
pub struct Rank {
    pub numbers: &'static data::Rank,
    pub art: Art,
    /// Its use: `skills.toml`'s `about` with this level's numbers.
    pub desc_ex: String,
}

impl std::ops::Deref for Rank {
    type Target = data::Rank;

    fn deref(&self) -> &data::Rank {
        self.numbers
    }
}

pub struct Magic {
    pub data: &'static data::Skill,
    pub ranks: Vec<Rank>,
}

impl std::ops::Deref for Magic {
    type Target = data::Skill;
    fn deref(&self) -> &data::Skill {
        self.data
    }
}

#[derive(Clone)]
pub struct TerrainUnit {
    pub name: String,
    pub delay_ms: f64,
    /// Forward (`x`) and lateral (`y`) world-pixel offsets from `ini/tme/*.tme`.
    pub offset: Vec2,
}

impl TerrainUnit {
    /// ScentSword's petals, strewn about its line, not a blade of it.
    pub fn flower(&self) -> bool {
        self.name
            .get(..9)
            .is_some_and(|p| p.eq_ignore_ascii_case("flyflower"))
    }
}

pub struct Art {
    /// `ActOfAttacker`, played with `IntoneEffect` for `IntoneDuration` and
    /// `Role3DEffectOfAttaker` on the caster.
    pub action: u32,
    pub intone_effect: String,
    pub caster_effect: String,
    pub caster_special: String,
    pub caster_sound: String,
    /// `TraceEffect` flies from `TraceEffectOriginYOffset` over the caster's feet to
    /// `TraceEffectTargetYOffset` over the target's, covering `(speed + accel * t) * t` world
    /// pixels in `t` s (`TraceEffectSpeed`, `TraceEffectAcceleration`).
    pub trace_effect: String,
    pub trace_heights: (f32, f32),
    /// Whether a thrown trace arcs (`TraceEffectType=1`), and the effect(s) where it lands
    /// (parsed from `ini/tme/*.tme` or a direct 3D effect name).
    pub trace_parabola: bool,
    pub terrain_units: Vec<TerrainUnit>,
    /// `IsDirTerrianEffect`: the terrain effect turns toward where it was aimed.
    pub dir_terrain: bool,
    pub miss: Vec<TerrainUnit>,
    pub quake: u32,
    pub target_effect: String,
    pub sound: String,
}

impl Art {
    pub fn terrain_effect(&self) -> &str {
        self.terrain_units.first().map_or("", |u| u.name.as_str())
    }
}

impl Magic {
    pub fn passive(&self) -> bool {
        passive(self.data)
    }

    /// Whether a hand holds a weapon it needs.
    pub fn held(&self, hands: impl IntoIterator<Item = u32>) -> bool {
        held(self.weapon, hands)
    }
}

impl Rank {
    /// How long its trace flies `distance` world pixels; a thrown one takes
    /// `TraceEffectSpeed` ms a pixel after its delay (`GetTerainEffectDelay`).
    pub fn flight_ms(&self, represent: u32, distance: f32) -> f64 {
        let trace =
            (!self.art.trace_effect.is_empty()).then_some(self.trace.unwrap_or((100.0, 300.0)));
        flight_ms(represent, trace, self.trace_delay, distance)
    }

    pub fn progress(&self, represent: u32, elapsed: f64, duration: f64) -> f32 {
        let u = (elapsed / duration.max(1.0)).clamp(0.0, 1.0);
        if matches!(represent, THROWN | LIGHT_CHAIN | QUICK_HAND) {
            return u as f32;
        }
        let speed = self.trace.unwrap_or((100.0, 300.0));
        let (v, a) = (speed.0.max(1.0) as f64, speed.1.max(0.0) as f64);
        let dur_s = (duration / 1000.0).max(1e-4);
        let t = u * dur_s;
        let s = |x: f64| 0.5 * v * x * x + (a / 3.0) * x * x * x;
        (s(t) / s(dur_s).max(1e-6)) as f32
    }
}

/// Shadow Step's way back.
pub const STEP_BACK_SOUND: &str = "sound/ninjamagic-03ain.wav";

/// The client's motions, effects and sounds that our own skills are shown with.
fn dress(id: u32, art: &mut Art) {
    let (action, caster, caster_sound, target, sound) = match id {
        SHADOW_STEP => (
            crate::hero::SHADOW_DASH,
            "",
            "sound/ninjamagic-03bout.wav",
            "zf2-e001",
            "sound/twoknife_hit.wav",
        ),
        FLYING_KICK => (
            921,
            "",
            "sound/Hytxj.wav",
            "ws_hytxj_hit",
            "sound/boxing_h01.wav",
        ),
        SKIPPING_BLADE => (
            401,
            "",
            "sound/handcasting.wav",
            "sou_swo_stb",
            "sound/tknife_m01.wav",
        ),
        SWALLOW_RETURN => (401, "", "sound/handcasting.wav", "", ""),
        POUNCE => (403, "", "sound/jump.wav", "", "sound/twoknife_hit.wav"),
        BURIED_BLADE => (
            crate::hero::SHADOW_DASH,
            "",
            "sound/ninjamagic-03bout.wav",
            "mangle-1",
            "sound/sunder.wav",
        ),
        DEATH_BLOW => (403, "", "sound/jump.wav", "mangle-1", "sound/sunder.wav"),
        TUMBLE => (130, "", "sound/jump.wav", "Knifespin", "sound/bow2.wav"),
        EARTH_SPLITTER => (403, "", "sound/jump.wav", "mangle-1", "sound/sunder.wav"),
        FIRE_WALL => (903, "", "sound/fire.wav", "zf2-e001", ""),
        FLAME_STEP => (903, "firemagic", "sound/fire.wav", "zf2-e001", ""),
        TIDE => (
            903,
            "zf2-e067",
            "sound/water.wav",
            "halo_shui_fir",
            "sound/magic014.wav",
        ),
        BLOOD_DEBT => (
            903,
            "",
            "sound/forceaura_03.wav",
            "zf2-e112",
            "sound/sunder.wav",
        ),
        CHALLENGE => (
            903,
            "",
            "sound/ferocitytiger.wav",
            "wumo_dxap",
            "sound/drum2.wav",
        ),
        SHIELD_WALL => (903, "", "sound/Shieldparry.wav", "", ""),
        SNARE => (
            130,
            "",
            "sound/dropequip.wav",
            "wssfs_app",
            "sound/wssfs_app.wav",
        ),
        POWDER_KEG => (927, "", "sound/dropitem.wav", "Rab_Est_acc", ""),
        RECALL => (
            401,
            "",
            "sound/handcasting.wav",
            "sou_swo_stb",
            "sound/tknife_m01.wav",
        ),
        // What shows when it is let go.
        OBLIVION_ID => {
            art.target_effect = "ws_hytxj_att".into();
            art.sound = "sound/forceaura_03.wav".into();
            return;
        }
        // Its water shows where it fell.
        HEALING_RAIN => {
            art.target_effect.clear();
            return art.terrain_units.clear();
        }
        _ => return,
    };
    art.action = action;
    art.caster_effect = caster.into();
    art.caster_sound = caster_sound.into();
    art.target_effect = target.into();
    art.sound = sound.into();
}

/// `CTerainEffectUnit::Create`: `u32 count`, then `count` × 144-byte records
/// (`char name[128]`, `u32 delay_ms`, `u32 random_delay`, `i32 offset_x`, `i32 offset_y`).
fn parse_tme(data: &[u8]) -> Vec<TerrainUnit> {
    const REC: usize = 144;
    if data.len() < 4 {
        return Vec::new();
    }
    let count = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
    let mut out = Vec::with_capacity(count.min((data.len() - 4) / REC));
    for i in 0..count {
        let Some(rec) = data.get(4 + i * REC..4 + (i + 1) * REC) else {
            break;
        };
        let name =
            String::from_utf8_lossy(rec[..128].split(|&b| b == 0).next().unwrap_or_default())
                .trim()
                .to_string();
        if name.is_empty() {
            continue;
        }
        let delay_ms = u32::from_le_bytes(rec[128..132].try_into().unwrap()) as f64;
        let ox = i32::from_le_bytes(rec[136..140].try_into().unwrap()) as f32;
        let oy = i32::from_le_bytes(rec[140..144].try_into().unwrap()) as f32;
        out.push(TerrainUnit {
            name,
            delay_ms,
            offset: Vec2::new(ox, oy),
        });
    }
    out
}

pub fn load(vfs: &Vfs) -> Result<HashMap<u32, Magic>> {
    let bytes = vfs
        .read("ini/MagicEffect.ini")
        .context("no ini/MagicEffect.ini")?;
    let effects = match String::from_utf8(bytes) {
        Ok(text) => tq::ini_text(&text),
        Err(e) => tq::ini(e.as_bytes()),
    };
    let mut out = HashMap::new();
    let mut tme_cache: HashMap<String, Vec<TerrainUnit>> = HashMap::new();
    for skill in data::get().skills.values() {
        let id = skill.kind;
        // The client's art levels, spread over ours: our first and last get its first and last.
        let art_levels = (0..10)
            .take_while(|l| effects.contains_key(&format!("{id}{l}")))
            .count()
            .max(1);
        let last = skill.ranks.len().saturating_sub(1).max(1);
        let ranks = skill.ranks.iter().enumerate().map(|(level, numbers)| {
            let (id, art_level) = match skill.art_after {
                Some((levels, kind)) if level >= levels => (kind, 0),
                _ => (id, (level * (art_levels - 1) + last / 2) / last),
            };
            let (own, first) = (
                effects.get(&format!("{id}{art_level}")),
                effects.get(&format!("{id}0")),
            );
            let get = |k: &str| {
                own.and_then(|s| s.get(k))
                    .or_else(|| first.and_then(|s| s.get(k)))
                    .map(String::as_str)
                    .unwrap_or_default()
            };
            let num = |k: &str, default: f32| get(k).parse().unwrap_or(default);
            let terrain = match (skill.sort, get("terraineffect")) {
                // Dagger Storm's lasting map effect is in MapMagicItem.ini, not MagicEffect.ini.
                (STORM, "") => "Ia_Cir.TME",
                (_, terrain) if terrain.eq_ignore_ascii_case("poisonmiss") => "",
                (_, terrain) => terrain,
            };
            let mut units = |terrain: &str| {
                if terrain.is_empty() {
                    return Vec::new();
                }
                if let Some(cached) = tme_cache.get(terrain) {
                    return cached.clone();
                }
                let parsed = if let Some(d) = vfs.read(&format!("ini/tme/{terrain}")) {
                    parse_tme(&d)
                } else {
                    // Newer skills (Cannon Barrage, Gale Bomb, Scurvy Bomb) name a 3DEffect directly.
                    vec![TerrainUnit {
                        name: terrain.to_string(),
                        delay_ms: 0.0,
                        offset: Vec2::ZERO,
                    }]
                };
                tme_cache.insert(terrain.to_string(), parsed.clone());
                parsed
            };
            let terrain_units = units(terrain);
            let mut art = Art {
                miss: units(get("role3deffectoftargetmiss")),
                quake: num("earthquaketimes", 0.0) as u32,
                action: num("actofattacker", 0.0) as u32,
                intone_effect: get("intoneeffect").into(),
                caster_effect: get("role3deffectofattaker").into(),
                caster_special: get("role3deffectofattakerspecial").into(),
                // Gaping Wounds spells the sound directory "soud".
                caster_sound: get("soundofattacker")
                    .replace('\\', "/")
                    .replacen("soud/", "sound/", 1),
                trace_effect: get("traceeffect").into(),
                trace_heights: (
                    num("traceeffectoriginyoffset", 0.0),
                    num("traceeffecttargetyoffset", 0.0),
                ),
                trace_parabola: get("traceeffecttype") == "1",
                terrain_units,
                // CMagicEffectBodyTerrainBody::IsDirTerrianEffect: sorts 3, 4 (FAN), 14 (LINE, MortalStrike) or ini flag.
                dir_terrain: get("isdirterrianeffect") == "1"
                    || matches!(skill.sort, 3 | FAN | LINE | MORTAL_STRIKE),
                target_effect: get("role3deffectoftarget").into(),
                sound: get("soundoftarget").replace('\\', "/"),
            };
            dress(id, &mut art);
            if id == SUPER_TWOFOLD {
                // `ProcessRole3DEffectOfAttacker`: with the epic weapons, which it always has here.
                art.caster_effect.clone_from(&art.caster_special);
            }
            Rank {
                numbers,
                art,
                desc_ex: about(&skill.about, numbers),
            }
        });
        out.insert(
            id,
            Magic {
                data: skill,
                ranks: ranks.collect(),
            },
        );
    }
    Ok(out)
}

/// The spells' names and tips in the language set now; their art stays.
pub fn relang(magics: &mut HashMap<u32, Magic>) {
    for (&id, magic) in magics {
        let Some(skill) = data::get().skill_of(id) else {
            continue;
        };
        magic.data = skill;
        for (rank, numbers) in magic.ranks.iter_mut().zip(&skill.ranks) {
            rank.numbers = numbers;
            rank.desc_ex = about(&skill.about, numbers);
        }
    }
}

/// A spell the hero knows, at the level whose numbers it casts with.
#[derive(Clone, Copy)]
pub struct Skill {
    pub id: u32,
    pub level: usize,
}

/// A skill's `about` with a level's numbers in it.
pub fn about(template: &str, rank: &data::Rank) -> String {
    let share = rank.weapon_share().unwrap_or(0);
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let (field, after) = rest[open + 1..]
            .split_once('}')
            .unwrap_or((&rest[open + 1..], ""));
        let n = match field {
            "mana" => rank.mana as i64,
            "power" => rank.power as i64,
            "share" => share as i64,
            "bonus" => share as i64 - 100,
            "monsters" => rank.on_monsters.unwrap_or(0) as i64,
            "close" => rank.close_share as i64,
            "distance" => rank.distance as i64,
            "range" => rank.range as i64,
            "percent" => rank.percent as i64,
            "secs" => rank.step_secs as i64,
            "times" => rank.times as i64,
            "cool" => {
                let secs = rank.cooldown / 1000.0;
                out.push_str(&data::number(secs));
                rest = after;
                continue;
            }
            _ => 0,
        };
        out.push_str(&data::number(n));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// What a cast at this level takes that its `about` doesn't say: mana, and a wait if it is a
/// second or more.
pub fn price(skill: &data::Skill, rank: &data::Rank) -> String {
    let mut parts = Vec::new();
    if rank.mana > 0 && !skill.about.contains("{mana}") {
        parts.push(data::text("skill_mana").replace("%s", &data::number(rank.mana)));
    }
    if rank.cooldown >= 1000.0 && !skill.about.contains("{cool}") {
        let secs = (rank.cooldown / 100.0).round() / 10.0;
        parts.push(data::text("skill_wait").replace("%s", &data::number(secs)));
    }
    parts.join("   ")
}

/// `now` with what another rank changes in it: `150% → 175% damage`.
pub fn toward(now: &str, then: &str) -> String {
    if now.split(' ').count() != then.split(' ').count() {
        return now.into();
    }
    let words = now
        .split(' ')
        .zip(then.split(' '))
        .map(|(a, b)| match a == b {
            true => a.into(),
            false => format!("{} → {b}", a.trim_end_matches([',', '.', ':', ';'])),
        });
    words.collect::<Vec<String>>().join(" ")
}

pub use rules::tree::class_skills;

#[cfg(test)]
#[test]
fn every_class_skill_loads_with_its_sounds() {
    let Ok(vfs) = Vfs::pack(&tq::pack_dir()) else {
        return;
    };
    let magics = load(&vfs).unwrap();
    for magic in magics.values() {
        assert!(!magic.ranks.is_empty(), "{}", magic.name);
        for rank in &magic.ranks {
            for path in [&rank.art.caster_sound, &rank.art.sound] {
                assert!(
                    path.is_empty() || vfs.read(path).is_some(),
                    "{}: {path}",
                    magic.name
                );
            }
        }
    }
    for rank in data::get().professions() {
        for id in class_skills(rank.id) {
            assert!(magics.contains_key(&id), "{}: no skill {id}", rank.id);
        }
    }
    // Of a key the client's INI has twice, the first counts, as in the client.
    assert_eq!(magics[&11610].ranks[0].art.action, 949);

    let (thunder, twofold) = (&magics[&1000], &magics[&6000]);
    assert!(thunder.held([]));
    assert!(twofold.held([601309, 601309]) && !twofold.held([410309]));
    let paired = &magics[&SUPER_TWOFOLD];
    assert!(paired.held([616309, 616309]));
    assert!(!paired.held([601309, 601309]) && !paired.held([601309, 616309]));
}
