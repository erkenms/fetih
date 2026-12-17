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

/// Looping `statuseffect.ini` 3D effect for an active Monk aura.
pub fn aura_effect(id: u32) -> Option<&'static str> {
    match id {
        TYRANT_AURA => Some("forceaura_01"),
        FEND_AURA => Some("wbonze_state"),
        10420 => Some("halo_jin_cyc"),
        10421 => Some("halo_mu_cyc"),
        10422 => Some("halo_shui_cyc"),
        10423 => Some("halo_huo_cyc"),
        10424 => Some("halo_tu_cyc"),
        _ => None,
    }
}

/// Looping `statuseffect.ini` 3D effect for an active timed XP skill.
/// Oblivion (`10390`, status 112) has no body aura (`wssfs_cyc` is Soul Shackle status 111);
/// it draws moving afterimages and screen Prayer Beads (`CXpDivineIntervention`) instead.
pub fn xp_status_effect(id: u32) -> Option<&'static str> {
    match id {
        SUPERMAN => Some("SuperSoldier"),
        SHIELD | IRON_SHIRT => Some("BodyShield"),
        CYCLONE | SUPER_CYCLONE => Some("Tornado"),
        ACCURACY => Some("attackup40"),
        SHURIKEN_VORTEX => Some("cyclonehandcycle"),
        FATAL_STRIKE => Some("endurexpstate"),
        BLADE_FLURRY => Some("moveadding"),
        _ => None,
    }
}

/// A level of a spell: its numbers, its art, and its tip.
pub struct Rank {
    pub numbers: &'static data::Rank,
    pub art: Art,
    /// Its use (`skills.toml`'s `about` with this level's numbers), and what it takes to raise.
    pub desc_ex: String,
    pub desc: String,
}

impl std::ops::Deref for Rank {
    type Target = data::Rank;

    fn deref(&self) -> &data::Rank {
        self.numbers
    }
}

/// Which `CDlgQuery_Skill` tab lists a spell; `CDlgNormalSkill` leaves the XP skills out.
pub use data::Tab;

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
    pub intone_ms: f64,
    pub intone_effect: String,
    pub caster_effect: String,
    pub caster_special: String,
    pub caster_sound: String,
    /// `TraceEffect` flies from `TraceEffectOriginYOffset` over the caster's feet to
    /// `TraceEffectTargetYOffset` over the target's, covering `(speed + accel * t) * t` world
    /// pixels in `t` s (`TraceEffectSpeed`, `TraceEffectAcceleration`).
    pub trace_effect: String,
    pub trace_heights: (f32, f32),
    pub trace_speed: (f32, f32),
    /// How long a thrown trace waits to leave, whether it arcs (`TraceEffectType=1`), and the
    /// effect(s) where it lands (parsed from `ini/tme/*.tme` or a direct 3D effect name).
    pub trace_delay: f64,
    pub trace_parabola: bool,
    pub terrain_units: Vec<TerrainUnit>,
    /// `IsDirTerrianEffect`: the terrain effect turns toward where it was aimed.
    pub dir_terrain: bool,
    pub miss: Vec<TerrainUnit>,
    pub quake: u32,
    /// When a shaken view starts up, drops from the top and is at rest (`skills.toml`'s `shake`).
    pub shake: Option<[f64; 3]>,
    pub trace_lifetime: f64,
    pub extra_command: f64,
    pub target_effect: String,
    pub sound: String,
    /// `CoolDown`: the least time from one cast of it to the next.
    pub cooldown: f64,
}

impl Art {
    pub fn terrain_effect(&self) -> &str {
        self.terrain_units.first().map_or("", |u| u.name.as_str())
    }
}

impl Magic {
    /// `MagicSkillType<type>` in `ani/Magic.Ani`, 50 × 50 of a 64 × 64 texture.
    pub fn icon(id: u32) -> String {
        format!("magicskilltype{id}")
    }

    /// `XpSkillType<type>` in `ani/Magic.Ani`, used by `CDlgXp` and newer XP skills.
    pub fn xp_icon(id: u32) -> String {
        format!("xpskilltype{id}")
    }

    /// Whether a hand holds a weapon it needs.
    pub fn held(&self, hands: impl IntoIterator<Item = u32>) -> bool {
        held(self.weapon, hands)
    }
}

impl Art {
    /// How long its trace flies `distance` world pixels; a thrown one takes
    /// `TraceEffectSpeed` ms a pixel after its delay (`GetTerainEffectDelay`).
    pub fn flight_ms(&self, represent: u32, distance: f32) -> f64 {
        let trace = (!self.trace_effect.is_empty()).then_some(self.trace_speed);
        flight_ms(represent, trace, self.trace_delay, distance)
    }

    pub fn progress(&self, represent: u32, elapsed: f64, duration: f64) -> f32 {
        let u = (elapsed / duration.max(1.0)).clamp(0.0, 1.0);
        if matches!(represent, THROWN | LIGHT_CHAIN | QUICK_HAND) {
            return u as f32;
        }
        let (v, a) = (
            self.trace_speed.0.max(1.0) as f64,
            self.trace_speed.1.max(0.0) as f64,
        );
        let dur_s = (duration / 1000.0).max(1e-4);
        let t = u * dur_s;
        let s = |x: f64| 0.5 * v * x * x + (a / 3.0) * x * x * x;
        (s(t) / s(dur_s).max(1e-6)) as f32
    }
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
            let art_level = (level * (art_levels - 1) + last / 2) / last;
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
            let art = Art {
                miss: units(get("role3deffectoftargetmiss")),
                quake: num("earthquaketimes", 0.0) as u32,
                shake: skill.shake,
                trace_lifetime: f64::from(num("traceeffectalivetime", 0.0)),
                extra_command: f64::from(num("extracmdtime", 0.0)),
                action: num("actofattacker", 0.0) as u32,
                intone_ms: numbers.intone,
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
                trace_speed: numbers.trace.unwrap_or((100.0, 300.0)),
                trace_delay: numbers.trace_delay,
                trace_parabola: get("traceeffecttype") == "1",
                terrain_units,
                // CMagicEffectBodyTerrainBody::IsDirTerrianEffect: sorts 3, 4 (FAN), 14 (LINE, MortalStrike) or ini flag.
                dir_terrain: get("isdirterrianeffect") == "1"
                    || matches!(skill.sort, 3 | FAN | LINE | MORTAL_STRIKE),
                target_effect: get("role3deffectoftarget").into(),
                sound: get("soundoftarget").replace('\\', "/"),
                cooldown: numbers.cooldown,
            };
            let desc = if numbers.need_exp == 0 {
                data::text("skill_fixed").to_string()
            } else if numbers.need_level == 0 {
                data::text("skill_upgradable").to_string()
            } else {
                data::text("skill_needs_level").replace("%s", &numbers.need_level.to_string())
            };
            Rank {
                numbers,
                art,
                desc_ex: about(&skill.about, numbers),
                desc,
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

/// The skills of the class presets, by magic type.
pub fn class_skills(profession: u8) -> Vec<u32> {
    let data = data::get();
    data.class(profession)
        .learns
        .iter()
        .map(|key| data.skills[key].kind)
        .collect()
}

#[test]
fn spells_load_what_they_cast_with() {
    let Ok(vfs) = Vfs::open(&tq::client_dir()) else {
        return;
    };
    let magics = load(&vfs).unwrap();
    for magic in magics.values() {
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
    let thunder = &magics[&1000];
    assert_eq!(thunder.name, "Şimşek");
    assert_eq!(
        thunder.ranks[1].desc_ex,
        "Tek hedefe büyü saldırısı, büyü gücüne +20. Bedel: 10 mana."
    );
    assert_eq!(
        (
            thunder.ranks[0].mana,
            thunder.ranks[0].power,
            thunder.ranks[0].distance
        ),
        (5, 15, 9)
    );
    assert_eq!(
        (
            thunder.ranks[0].art.action,
            thunder.ranks[0].art.intone_ms,
            thunder.sort
        ),
        (903, 500.0, ATTACK)
    );
    assert!(
        thunder.tab == Tab::Magic
            && magics[&1010].tab == Tab::Xp
            && magics[&1045].tab == Tab::KungFu
    );
    assert_eq!(magics[&1150].ranks[0].art.trace_effect, "fireball-fly2");
    assert_eq!(
        (
            magics[&1120].sort,
            magics[&1120].target & AT_CELL,
            magics[&1120].ranks[0].range
        ),
        (AREA, AT_CELL, 8)
    );
    assert_eq!(
        (
            magics[&1180].ranks[0].target_delay,
            magics[&1180].ranks[0].wound_delay
        ),
        (500.0, 500.0)
    );
    assert!(
        [10, 40, 50]
            .iter()
            .flat_map(|&p| starter(p))
            .all(|(id, _)| magics.contains_key(&id))
    );
    let (rapid, scatter, fog) = (&magics[&8000], &magics[&8001], &magics[&6001]);
    assert_eq!(
        (rapid.represent, rapid.weapon, rapid.ranks[0].weapon_share()),
        (VOLLEY, 500, Some(150))
    );
    assert_eq!(
        (scatter.sort, scatter.represent, scatter.ranks[0].distance),
        (FAN, FAN_ARROWS, 15)
    );
    assert!(
        magics[&6000].held([601309, 601309])
            && !magics[&6000].held([410309])
            && magics[&1000].held([])
    );
    assert!(
        magics[&SUPER_TWOFOLD].held([601309, 601309])
            && !magics[&SUPER_TWOFOLD].held([601309, 616309])
    );
    assert!(!magics[&SUPER_TWOFOLD].held([601309]));
    let super_twofold = &magics[&SUPER_TWOFOLD].ranks[0];
    assert_eq!(
        (super_twofold.close_share, super_twofold.weapon_share()),
        (110, Some(85))
    );
    assert_eq!(
        (
            fog.sort,
            fog.represent,
            fog.ranks[0].art.terrain_effect(),
            fog.ranks[0].art.trace_delay
        ),
        (FOG, THROWN, "poisonblast", 300.0)
    );
    assert_eq!(
        (
            fog.ranks[0].weapon_share(),
            fog.ranks[0].percent,
            fog.ranks[0].step_secs,
            fog.ranks[0].times
        ),
        (Some(2), 80, 3, 10)
    );
    assert_eq!(fog.ranks[0].art.flight_ms(fog.represent, 200.0), 500.0);
    let (storm, wave, shadow) = (&magics[&11600], &magics[&11650], &magics[&11620]);
    assert_eq!(
        (
            storm.sort,
            storm.ranks[0].art.cooldown,
            storm.ranks[0].weapon_share()
        ),
        (STORM, 20_000.0, Some(140))
    );
    assert_eq!(
        storm.ranks[0].art.terrain_effect().to_ascii_lowercase(),
        "ia_cir"
    );
    let rain =
        tq::c3::C3::parse(&vfs.read("c3/effect/skill/icearray/ia_cir/2.c3").unwrap()).unwrap();
    assert!(
        rain.ptcls
            .iter()
            .any(|p| p.frames.len() == 31 && p.frames.iter().any(|frame| !frame.ids.is_empty()))
    );
    assert_eq!(
        (
            wave.sort,
            wave.represent,
            wave.ranks[0].art.flight_ms(wave.represent, 300.0),
            wave.ranks[0].art.terrain_effect()
        ),
        (WAVE, THROWN, 0.0, "dispersionb")
    );
    assert_eq!(
        (
            shadow.weapon,
            magics[&11660].needs_status,
            magics[&11660].represent
        ),
        (613, SHADOW, VOLLEY)
    );
    assert_eq!(wave.ranks[4].art.terrain_effect(), "dispersiony");
    assert_eq!(magics[&1002].ranks[4].art.target_effect, "zf2-e236");
    let spark = &magics[&11590].ranks[0];
    assert_eq!(
        (spark.percent, spark.range, spark.need_level, spark.need_exp),
        (15, 5, 50, 37056)
    );
    assert!(
        magics[&8000].ranks[0].desc_ex.contains("%150")
            && magics[&8000].ranks.last().unwrap().need_exp == 0
    );
    assert!(
        [10, 20, 40, 50, 60, 70, 100]
            .iter()
            .flat_map(|&p| class_skills(p))
            .all(|id| magics.contains_key(&id))
    );
    // Duplicate INI keys keep the first entry (GetPrivateProfileString), matching the client.
    assert_eq!(magics[&STIGMA].status, 7);
    assert_eq!(magics[&11610].ranks[0].art.action, 949);
    // Scythe skills belong to Ninja (50), not Warrior (20).
    assert!(!class_skills(20).contains(&11170) && !class_skills(20).contains(&11180));
    assert!(class_skills(50).contains(&11170) && class_skills(50).contains(&11180));
    assert_eq!(
        (
            magics[&11170].weapon,
            magics[&11180].weapon,
            magics[&11180].sort
        ),
        (511616, 511616, MORTAL_DRAG)
    );
    assert!(
        magics[&11170].held([511309])
            && magics[&11180].held([511309])
            && !magics[&11180].held([601309])
    );
    // Pirate direct terrain effects and Blade Tempest's directional caster effect.
    assert_eq!(magics[&11050].ranks[0].art.terrain_effect(), "nag_bom_ass");
    for i in 1..=9 {
        let p = format!("c3/effect/skill/nag_bom_ass/{i}.c3");
        let parsed =
            tq::c3::C3::parse(&vfs.read(&p).unwrap()).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert!(
            !parsed.meshes.is_empty() || !parsed.ptcls.is_empty() || !parsed.shapes.is_empty(),
            "{p} empty"
        );
    }
    for i in 1..=3 {
        let p = format!("c3/effect/skill/int_fir_ass/{i}.c3");
        let parsed =
            tq::c3::C3::parse(&vfs.read(&p).unwrap()).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert!(
            !parsed.meshes.is_empty() || !parsed.ptcls.is_empty() || !parsed.shapes.is_empty(),
            "{p} empty"
        );
    }
    assert_eq!(
        magics[&11040].ranks[0].art.terrain_effect(),
        "pro_gre_assflo"
    );
    assert_eq!(
        magics[&11070].ranks[0].art.terrain_effect(),
        "pro_tir_assflo"
    );
    assert!(
        magics[&11040].ranks[0].art.trace_parabola && magics[&11070].ranks[0].art.trace_parabola
    );
    assert_eq!(magics[&11110].ranks[0].art.caster_special, "Rab_Est_att");
    // FastBlade and ScentSword parse multi-unit directional .tme line waves anchored on the caster.
    assert!(
        magics[&1045].ranks[0].art.dir_terrain
            && magics[&1045].ranks[0].art.terrain_units.len() == 6
    );
    assert!(magics[&1045].ranks[4].art.terrain_units.len() == 13);
    assert!(
        magics[&1046].ranks[0].art.dir_terrain
            && magics[&1046].ranks[4].art.terrain_units.len() == 20
    );
    assert_eq!(magics[&11990].ranks[0].art.terrain_effect(), "HitOne");
    assert!(magics[&11990].ranks[0].art.dir_terrain);
    for i in 1..=4 {
        let p = format!("c3/effect/skill/hitone/{i}.c3");
        let parsed =
            tq::c3::C3::parse(&vfs.read(&p).unwrap()).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert!(
            !parsed.meshes.is_empty() || !parsed.ptcls.is_empty(),
            "{p} empty"
        );
        if i != 3 {
            assert!(
                parsed.meshes.iter().all(|m| m.two_sided),
                "{p} must parse 2SID"
            );
        }
    }
}
