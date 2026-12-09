//! Spells as `ini/magictype.dat` has them, a line a level with fields ending in `@@` (0 id,
//! 1 type, 2 sort, 3 name, 7 target flags, 8 level, 9 mana, 10 power, 12 percent, 13 step
//! seconds, 14 range, 15 distance, 21 use_xp, 22 weapon, 23 active times, 29 stamina), and as
//! `ini/MagicEffect.ini` shows them: `[<type><level>]`, where level 0 holds what the others
//! leave out; the pack writes it in UTF-8 with the Turkish client's names and descriptions.

use std::collections::HashMap;

use anyhow::{Context, Result};
use glam::Vec2;
use tq::Vfs;

/// magictype's sorts this client casts.
pub const ATTACK: u32 = 1;
pub const HEAL: u32 = 2;
pub const ROAR_SORT: u32 = 11;
/// Every monster within `range` of the hero, or of the cell aimed at with target flag 4.
pub const AREA: u32 = 5;
pub const AT_CELL: u32 = 4;
pub const CORPSE_TARGET: u32 = 64;
/// Every monster within `distance` of the hero and within a fan toward the cell aimed at.
pub const FAN: u32 = 4;
/// A status on the hero, or on a target when `target` is 0 or 64.
pub const STATUS: u32 = 6;
/// ArcherBane / Revive sort.
pub const DISPEL_FLY: u32 = 7;
/// Warrior Dash knockback melee.
pub const DASH_HIT: u32 = 12;
/// Line slash (FastBlade / ScentSword).
pub const LINE: u32 = 14;
/// Poisons every monster within `range` of the cell aimed at (Toxic Fog).
pub const FOG: u32 = 27;
/// Passive extra blow on normal/single-target attacks (Gaping Wounds).
pub const GAPING: u32 = 26;
/// Shuriken Vortex spinning area attack.
pub const VORTEX: u32 = 28;
pub const COUNTER_KILL: u32 = 29;
/// Every monster within `range` of the cell aimed at, a blow a second for `STORM_PULSES`
/// (Dagger Storm, "lasts 4 seconds").
pub const STORM: u32 = 21;
pub const STORM_PULSES: u32 = 4;
pub const STORM_PULSE_MS: f64 = 1000.0;
/// Monk skill sorts.
pub const SERENITY: u32 = 46;
pub const TRANQUILITY: u32 = 47;
pub const RADIANT_PALM: u32 = 48;
pub const COMPASSION: u32 = 50;
pub const AURA: u32 = 51;
pub const SHIELD_BLOCK: u32 = 52;
pub const OBLIVION: u32 = 53;
pub const WHIRLWIND_KICK: u32 = 54;
pub const TRIPLE_HIT: u32 = 55;
/// Pirate skill sorts.
pub const SCURVY_BOMB: u32 = 56;
pub const CANNON_BARRAGE: u32 = 57;
pub const BLACK_SPOT: u32 = 58;
pub const ADRENALINE_RUSH: u32 = 59;
pub const GALE_BOMB: u32 = 60;
pub const BLADE_TEMPEST: u32 = 61;
pub const KRAKENS_REVENGE: u32 = 62;
pub const BLACKBEARDS_RAGE: u32 = 63;
/// Ninja Scythe hook & drag (Mortal Drag).
pub const MORTAL_DRAG: u32 = 65;
pub const FLURRY: u32 = 68;
pub const TRANSFORM: u32 = 19;
pub const MEDITATE: u32 = 20;
pub const SHADOW_SKILL: u32 = 11620;
pub const MORTAL_WOUND: u32 = 11660;
pub const TRANQUILITY_ID: u32 = 10425;
pub const HEALING_RAIN: u32 = 1055;
pub const NECTAR: u32 = 1170;
pub const INVISIBILITY: u32 = 1075;
pub const COUNTER_KILL_ID: u32 = 6003;
pub const STAR_ACCURACY: u32 = 1085;
pub const MAGIC_SHIELD: u32 = 1090;
pub const STIGMA: u32 = 1095;
pub const ACCURACY: u32 = 1015;
pub const SHIELD: u32 = 1020;
pub const DEFENSIVE_STANCE: u32 = 11160;
pub const IRON_SHIRT: u32 = 5100;
pub const SUPERMAN: u32 = 1025;
pub const SCENT_SWORD: u32 = 1046;
pub const CYCLONE: u32 = 1110;
pub const SUPER_CYCLONE: u32 = 11970;
pub const FLY: u32 = 8002;
pub const FLY_STAMINA: u32 = 8003;
pub const OBLIVION_ID: u32 = 10390;
pub const OBLIVION_BEADS: u32 = 32;
pub const TWOFOLD: u32 = 6000;
pub const SUPER_TWOFOLD: u32 = 12080;
pub const POISON_STAR: u32 = 6002;
pub const ARCHER_BANE: u32 = 6004;
pub const SHURIKEN_VORTEX: u32 = 6010;
pub const FATAL_STRIKE: u32 = 6011;
pub const FATAL_STRIKE_GAP_MS: f64 = 100.0;
pub const FATAL_GLYPHS: [&str; 9] = [
    "endurexpwordlin", "endurexpwordb", "endurexpwordd", "endurexpwordzhe", "endurexpwordj",
    "endurexpwordzhen", "endurexpwordl", "endurexpwordzai", "endurexpwordq",
];
pub const FATAL_DIGITS: [&str; 10] = [
    "a-endurexpnum0", "a-endurexpnum1", "a-endurexpnum2", "a-endurexpnum3", "a-endurexpnum4",
    "a-endurexpnum5", "a-endurexpnum6", "a-endurexpnum7", "a-endurexpnum8", "a-endurexpnum9",
];
pub const BLOODY_SCYTHE: u32 = 11170;
pub const GAPING_WOUNDS: u32 = 11230;
pub const TYRANT_AURA: u32 = 10395;
pub const SOUL_SHACKLE: u32 = 10405;
pub const WHIRLWIND_KICK_ID: u32 = 10415;
pub const EAGLE_EYE: u32 = 11030;
pub const CANNON_BARRAGE_ID: u32 = 11050;
pub const BLACKBEARDS_RAGE_ID: u32 = 11060;
pub const BLACK_SPOT_ID: u32 = 11120;
pub const ADRENALINE_ID: u32 = 11130;
/// `CHero::ProcessXp`: XP reaches 100 (`0x64`), ticks every 3 s (`0xbb8`), ready for 20 s (`0x4e20`).
pub const XP_MAX: u32 = 100;
pub const XP_TICK_MS: f64 = 3000.0;
pub const XP_WINDOW_MS: f64 = 20_000.0;
pub const CHARGE: u32 = 28;
/// Toggled on, a thrown knife may spark on to the monsters near the one it hits (Kinetic Spark).
pub const SPARK: u32 = 67;
/// Every monster within `range` of the hero in a fan toward the cell aimed at (Blistering Wave).
pub const WAVE: u32 = 69;
/// `Status` of Path of Shadow, the archer's knife form, and every skill's `NeedStatus` for it.
pub const SHADOW: u32 = 145;

/// `ClientRepresent`: a trace thrown at the cell aimed at, then its `TerrainEffect` there
/// (`CMagicEffectBodyTerrainBody`); a volley of `level + 2` arrows 150 ms apart sharing the
/// blow (Rapid Fire), one arrow to each target (Scatter), as `GenerateMagicEffect` makes them.
pub const THROWN: u32 = 3;
pub const VOLLEY: u32 = 96;
pub const FAN_ARROWS: u32 = 97;
pub const QUICK_HAND: u32 = 102;
pub const LIGHT_CHAIN: u32 = 109;
pub const VOLLEY_GAP_MS: f64 = 150.0;
// The slashes in Twokatt and swordcaromstart are spaced nine C3 frames apart.
pub const TWOFOLD_BEAT_MS: f64 = 9.0 * 33.0;
// 511/933.c3 (Mortal Drag): thrust hooks around frame 17, swings overhead to behind by frame 26.
pub const DRAG_HOOK_MS: f64 = 17.0 * 33.0;
pub const DRAG_SWING_MS: f64 = 9.0 * 33.0;
pub const SHADOW_CHANGE_MS: f64 = 13.0 * 33.0;
pub const SHADOW_FADE_MS: f64 = 8.0 * 33.0;
pub const FLURRY_RADIUS: f32 = 670.0;
pub const WAVE_MS: f64 = 23.0 * 33.0;

/// Looping `statuseffect.ini` 3D effect for an active Monk aura.
pub fn aura_effect(id: u32) -> Option<&'static str> {
    match id {
        10395 => Some("forceaura_01"),
        10410 => Some("wbonze_state"),
        10420 => Some("halo_jin_cyc"),
        10421 => Some("halo_mu_cyc"),
        10422 => Some("halo_shui_cyc"),
        10423 => Some("halo_huo_cyc"),
        10424 => Some("halo_tu_cyc"),
        _ => None,
    }
}

/// Monster lookface for Taoist `TRANSFORM` (`sort=19`) skills (`magictype.dat` `power`).
pub fn transform_look(power: u32) -> Option<u32> {
    match power {
        2000..=2003 | 2010..=2013 => Some(214), // Golem
        2005..=2009 | 2040..=2043 => Some(213), // WaterElf
        2020..=2024 => Some(207),               // DivineHare
        2030..=2034 => Some(217),               // NightDevil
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
        11610 => Some("moveadding"),
        _ => None,
    }
}

pub fn wave_front(age: f64) -> f32 {
    // Radius of the blades in dispersion's 33 ms frames, before their trails.
    let frame = (age / 33.0) as f32;
    if frame < 1.0 {
        return -1.0;
    }
    const FRONT: [(f32, f32); 7] = [
        (1.0, 83.0), (5.0, 146.0), (10.0, 327.0), (15.0, 597.0),
        (17.0, 725.0), (20.0, 933.0), (22.0, 1080.0),
    ];
    for [(start, near), (end, far)] in FRONT.array_windows() {
        if frame <= *end {
            return near + (far - near) * (frame - start) / (end - start);
        }
    }
    FRONT[FRONT.len() - 1].1
}

pub fn flurry_front(age: f64) -> f32 {
    // Bf_attack releases the first blades on frame 5, then covers about 67 px per frame.
    let frame = (age / 33.0) as f32 - 5.0;
    if frame < 0.0 { -1.0 } else { (frame * 67.0).min(FLURRY_RADIUS) }
}

pub struct Rank {
    pub mana: u32,
    pub stamina: u32,
    pub art: Art,
    pub power: u32,
    pub close_share: u32,
    /// How many cells away the target may stand.
    pub distance: i32,
    /// How far from where it lands an area spell reaches.
    pub range: i32,
    /// The chance in 100 it takes; a poison's share of life left, `times` times, `step_secs`
    /// apart; a status's seconds.
    pub percent: u32,
    pub step_secs: u32,
    pub times: u32,
    /// Its use (`DescEx`), and what it takes to raise (`Desc`): magictype's experience to the
    /// next level (none when it's fixed) and the hero's level for it.
    pub desc_ex: String,
    pub desc: String,
    pub need_exp: u32,
    pub need_level: u32,
}

impl Rank {
    /// From 30000 on, power is a share of the weapon's blow in percent (30150 is 150%).
    pub fn weapon_share(&self) -> Option<u32> {
        self.power.checked_sub(30000)
    }
}

pub fn arrows_per_cast(represent: u32, level: usize) -> u32 {
    match represent {
        VOLLEY => [2, 2, 3, 3, 4, 5][level.min(5)],
        FAN_ARROWS => if level < 3 { 2 } else { 3 },
        _ => 0,
    }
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
    /// The weapons it needs held, each by item id / 1000, two packed in one (601616), or 0.
    pub weapon: u32,
    pub represent: u32,
    /// `NeedStatus`: a status it's cast in, or 0; `Status`, the one it gives.
    pub need_status: u32,
    pub status: u32,
}

#[derive(Clone)]
pub struct TerrainUnit {
    pub name: String,
    pub delay_ms: f64,
    /// Forward (`x`) and lateral (`y`) world-pixel offsets from `ini/tme/*.tme`.
    pub offset: Vec2,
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
    pub terrain_effect: String,
    pub terrain_units: Vec<TerrainUnit>,
    /// `IsDirTerrianEffect`: the terrain effect turns toward where it was aimed.
    pub dir_terrain: bool,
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

    /// `XpSkillType<type>` in `ani/Magic.Ani`, used by `CDlgXp` and newer XP skills.
    pub fn xp_icon(id: u32) -> String {
        format!("xpskilltype{id}")
    }

    /// Whether a hand holds a weapon it needs.
    pub fn held(&self, hands: impl IntoIterator<Item = u32>) -> bool {
        if self.weapon == 0 {
            return true;
        }
        let mut hands = hands.into_iter();
        if matches!(self.weapon, 601616 | 60601616) {
            let right = hands.next().map(|id| id / 1000);
            let left = hands.next().map(|id| id / 1000);
            return right == left && matches!(right, Some(601 | 616));
        }
        if self.weapon / 1_000_000 == 61 {
            let right = hands.next().map(|id| id / 1000);
            let left = hands.next().map(|id| id / 1000);
            return right == Some(self.weapon / 1000 % 1000) && left == Some(self.weapon % 1000);
        }
        let accepts = |id| {
            let kind = id / 1000;
            std::iter::successors(Some(self.weapon), |&n| (n >= 1000).then_some(n / 1000))
                .any(|n| n % 1000 == kind)
        };
        hands.any(accepts)
    }

}

impl Art {
    pub fn impact_lead_ms(&self) -> f64 {
        // Thunder and RedThunder share a flash that starts transparent (66 ms/frame).
        if self.target_effect.eq_ignore_ascii_case("thunder") || self.target_effect.eq_ignore_ascii_case("redthunder") {
            66.0
        } else {
            0.0
        }
    }

    /// How long its trace flies `distance` world pixels; a thrown one takes
    /// `TraceEffectSpeed` ms a pixel after its delay (`GetTerainEffectDelay`).
    pub fn flight_ms(&self, represent: u32, distance: f32) -> f64 {
        // Without a trace, `GetTraceEffectSpeed` and `GetTraceEffectDelay` give 0.
        if represent == THROWN && !self.trace_effect.is_empty() {
            return self.trace_delay + (self.trace_speed.0 * distance.trunc()) as f64;
        }
        if self.trace_effect.is_empty() || distance <= 0.0 {
            return 0.0;
        }
        if represent == LIGHT_CHAIN {
            return (f64::from(distance) / 1.4).clamp(80.0, 260.0);
        }
        if represent == QUICK_HAND {
            return (f64::from(distance) * f64::from(self.trace_speed.0.max(0.5))).clamp(120.0, 550.0);
        }
        let (v, a) = self.trace_speed;
        // CMagicEffectBodyTraceBody::ProcessTraceEffect advances m_posCurrent every tick by
        // (v + a * t) * t pixels (30 Hz integration): s(t) = 30 * (0.5 * v * t^2 + (a/3) * t^3).
        let v = v.max(1.0) as f64;
        let a = a.max(0.0) as f64;
        let target = f64::from(distance);
        let eval = |t: f64| 30.0 * (0.5 * v * t * t + (a / 3.0) * t * t * t);
        let (mut lo, mut hi) = (0.0_f64, 4.0_f64);
        while eval(hi) < target && hi < 20.0 {
            hi *= 2.0;
        }
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if eval(mid) < target { lo = mid; } else { hi = mid; }
        }
        (0.5 * (lo + hi)) * 1000.0
    }

    pub fn progress(&self, represent: u32, elapsed: f64, duration: f64) -> f32 {
        let u = (elapsed / duration.max(1.0)).clamp(0.0, 1.0);
        if matches!(represent, THROWN | LIGHT_CHAIN | QUICK_HAND) {
            return u as f32;
        }
        let (v, a) = (self.trace_speed.0.max(1.0) as f64, self.trace_speed.1.max(0.0) as f64);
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
        let Some(rec) = data.get(4 + i * REC..4 + (i + 1) * REC) else { break };
        let name = String::from_utf8_lossy(rec[..128].split(|&b| b == 0).next().unwrap_or_default())
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let delay_ms = u32::from_le_bytes(rec[128..132].try_into().unwrap()) as f64;
        let ox = i32::from_le_bytes(rec[136..140].try_into().unwrap()) as f32;
        let oy = i32::from_le_bytes(rec[140..144].try_into().unwrap()) as f32;
        out.push(TerrainUnit { name, delay_ms, offset: Vec2::new(ox, oy) });
    }
    out
}

/// `GetPrivateProfileString` returns the first key in a section; MagicEffect.ini relies on that
/// where later lines duplicate `ActOfAttacker`, `Status`, or `TraceEffectAcceleration`.
fn first_ini(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix('[') {
            section = rest.split(']').next().unwrap_or_default().to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            let v = v.split("//").next().unwrap_or_default().trim();
            out.entry(section.clone())
                .or_default()
                .entry(k.trim().to_ascii_lowercase())
                .or_insert_with(|| v.to_string());
        }
    }
    out
}

pub fn load(vfs: &Vfs) -> Result<HashMap<u32, Magic>> {
    let data = tq::dat(&vfs.read("ini/magictype.dat").context("no ini/magictype.dat")?);
    let bytes = vfs.read("ini/MagicEffect.ini").context("no ini/MagicEffect.ini")?;
    let effects = match String::from_utf8(bytes) {
        Ok(text) => first_ini(&text),
        Err(e) => first_ini(&e.as_bytes().iter().map(|&b| b as char).collect::<String>()),
    };
    let text = |s: Option<&HashMap<String, String>>, k: &str| s.and_then(|s| s.get(k)).map(|d| d.replace('~', " "));
    let mut rows: HashMap<u32, Vec<(usize, Rank)>> = HashMap::new();
    // Name, sort, target flags, use_xp and weapon from level 0.
    let mut heads: HashMap<u32, (String, u32, u32, i64, u32)> = HashMap::new();
    for line in String::from_utf8_lossy(&data).lines() {
        let f: Vec<&str> = line.split("@@").collect();
        let n: Vec<i64> = f.iter().map(|v| v.trim().parse().unwrap_or(0)).collect();
        let (Some(&id), Some(&level), Some(name)) = (n.get(1), n.get(8), f.get(3)) else { continue };
        if n.len() < 24 || id <= 0 || level < 0 {
            continue;
        }
        let (own, first) = (effects.get(&format!("{id}{level}")), effects.get(&format!("{id}0")));
        let line = |k: &str| text(own, k).or_else(|| text(first, k)).unwrap_or_default();
        let get = |k: &str| own.and_then(|s| s.get(k))
            .or_else(|| first.and_then(|s| s.get(k)))
            .map(String::as_str).unwrap_or_default();
        let num = |k: &str, default: f32| get(k).parse().unwrap_or(default);
        let terrain = match (n[2] as u32, get("terraineffect")) {
            // Dagger Storm's lasting map effect is in MapMagicItem.ini, not MagicEffect.ini.
            (STORM, "") => "Ia_Cir.TME",
            (_, terrain) if terrain.eq_ignore_ascii_case("poisonmiss") => "",
            (_, terrain) => terrain,
        };
        let terrain_units = if terrain.is_empty() {
            Vec::new()
        } else if let Some(d) = vfs.read(&format!("ini/tme/{terrain}")) {
            parse_tme(&d)
        } else {
            // Newer skills (Cannon Barrage, Gale Bomb, Scurvy Bomb) name a 3DEffect directly.
            vec![TerrainUnit { name: terrain.to_string(), delay_ms: 0.0, offset: Vec2::ZERO }]
        };
        let terrain_effect = terrain_units.first().map(|u| u.name.clone()).unwrap_or_default();
        let speed = get("traceeffectspeed")
            .parse::<f32>()
            .or_else(|_| get("rraceeffectspeed").parse::<f32>())
            .unwrap_or(100.0);
        let rank = Rank {
            mana: n[9] as u32,
            stamina: n.get(29).copied().unwrap_or(0) as u32,
            power: n[10] as u32,
            close_share: n.get(44).copied().unwrap_or(0) as u32,
            range: n[14] as i32,
            distance: n[15] as i32,
            percent: n[12] as u32,
            step_secs: n[13] as u32,
            times: n[23] as u32,
            desc_ex: line("descex"),
            desc: line("desc"),
            need_exp: n[18] as u32,
            need_level: n[20] as u32,
            art: Art {
                action: num("actofattacker", 0.0) as u32,
                intone_ms: num("intoneduration", 0.0) as f64,
                intone_effect: get("intoneeffect").into(),
                caster_effect: get("role3deffectofattaker").into(),
                caster_special: get("role3deffectofattakerspecial").into(),
                caster_sound: get("soundofattacker").replace('\\', "/"),
                trace_effect: get("traceeffect").into(),
                trace_heights: (num("traceeffectoriginyoffset", 0.0), num("traceeffecttargetyoffset", 0.0)),
                trace_speed: (speed, num("traceeffectacceleration", 300.0)),
                trace_delay: num("traceeffectdelay", 0.0) as f64,
                trace_parabola: get("traceeffecttype") == "1",
                terrain_effect,
                terrain_units,
                // CMagicEffectBodyTerrainBody::IsDirTerrianEffect: sorts 3, 4 (FAN), 14 (LINE) or ini flag.
                dir_terrain: get("isdirterrianeffect") == "1" || matches!(n[2] as u32, 3 | FAN | LINE),
                target_effect: get("role3deffectoftarget").into(),
                sound: get("soundoftarget").replace('\\', "/"),
                target_delay: num("delayoftarget3deffect", 0.0) as f64,
                wound_delay: num("wounddelayoftarget", 0.0) as f64,
                cooldown: f64::from(num("cooldown", 0.0)).max(n.get(47).copied().unwrap_or(0) as f64),
            },
        };
        if level == 0 {
            let name = text(first, "name").unwrap_or_else(|| name.to_string());
            heads.insert(id as u32, (name, n[2] as u32, n[7] as u32, n[21], n[22] as u32));
        }
        rows.entry(id as u32).or_default().push((level as usize, rank));
    }
    let mut out = HashMap::new();
    for (id, mut ranks) in rows {
        ranks.sort_by_key(|(level, _)| *level);
        ranks.dedup_by_key(|(level, _)| *level);
        let Some((name, sort, target, use_xp, weapon)) = heads.remove(&id) else { continue };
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
            weapon,
            represent: num("clientrepresent", 0.0) as u32,
            need_status: num("needstatus", 0.0) as u32,
            status: num("status", 0.0) as u32,
            tab: match use_xp {
                1 => Tab::Xp,
                2 => Tab::KungFu,
                _ => Tab::Magic,
            },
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

/// Skills available in the class presets.
pub fn class_skills(profession: u8) -> &'static [u32] {
    match profession / 10 {
        1 => &[1110, 1015, 1115, 1190, 1045, 1046, 3050, 11970, 11960, 11980, 11990, 12070],
        2 => &[1015, 1025, 1020, 1040, 1051, 1320, 1045, 1046, 5100, 10470, 11160, 11200, 11190],
        4 => &[8001, 8000, 8030, 8002, 9000, 11620, 11660, 11670, 11650, 11600, 11590, 11610, 8003],
        5 => &[6000, 6004, 6001, 6010, 6011, 6002, 11230, 11170, 11180, 6003, 12080, 12090, 12110],
        6 => &[10490, 10390, 10415, 10395, 10410, 10400, 10381, 10425, 10405, 10430, 10420, 10421, 10422, 10423, 10424],
        7 => &[11140, 11110, 11050, 11070, 11030, 11040, 11120, 11130, 11060, 11100],
        _ => &[
            1195, 1000, 1005, 1010, 1001, 5001, 1050, 1055, 1085, 1090, 1075, 1095, 1100, 1175, 1170, 1280, 1350,
            1125, 1180, 1150, 1120, 1160, 1165, 1002, 1105, 1270, 1360,
        ],
    }
}

/// Starter skills until something hands them out.
pub fn starter(profession: u8) -> &'static [u32] {
    match profession / 10 {
        4 => &[8000, 8001, 9000, 11620, 11660, 11670, 11650, 11600, 11590, 11610],
        5 => &[6000, 6001, 11170, 11180],
        6 => &[10381, 10415, 10490, 10395, 10400, 10390],
        7 => &[11110, 11030, 11070, 11040, 11100, 11120, 11140, 11050, 11060],
        _ => &[1000, 1005, 1001, 1055, 1150, 1180, 1120, 1160, 1175, 1165, 1002, 1170],
    }
}

#[test]
fn spells_load_what_they_cast_with() {
    let Ok(vfs) = Vfs::open(&std::path::Path::new(&std::env::var("HOME").unwrap()).join("Developer/co-clients/win/5939")) else {
        return;
    };
    let magics = load(&vfs).unwrap();
    let thunder = &magics[&1000];
    assert!(["Thunder", "Şimşek"].contains(&thunder.name.as_str()));
    assert_eq!((thunder.ranks[0].mana, thunder.ranks[0].power, thunder.ranks[0].distance), (1, 7, 9));
    assert_eq!((thunder.ranks[0].art.action, thunder.ranks[0].art.intone_ms, thunder.sort), (903, 500.0, ATTACK));
    assert!(thunder.tab == Tab::Magic && magics[&1010].tab == Tab::Xp && magics[&1045].tab == Tab::KungFu);
    assert_eq!(magics[&1150].ranks[0].art.trace_effect, "fireball-fly2");
    assert_eq!((magics[&1120].sort, magics[&1120].target & AT_CELL, magics[&1120].ranks[0].range), (AREA, AT_CELL, 8));
    assert_eq!((magics[&1180].ranks[0].art.target_delay, magics[&1180].ranks[0].art.wound_delay), (500.0, 500.0));
    assert!([10, 40, 50].iter().flat_map(|&p| starter(p)).all(|id| magics.contains_key(id)));
    let (rapid, scatter, fog) = (&magics[&8000], &magics[&8001], &magics[&6001]);
    assert_eq!((rapid.represent, rapid.weapon, rapid.ranks[0].weapon_share()), (VOLLEY, 500, Some(150)));
    assert_eq!((scatter.sort, scatter.represent, scatter.ranks[0].distance), (FAN, FAN_ARROWS, 15));
    assert!(magics[&6000].held([601309, 601309]) && !magics[&6000].held([410309]) && magics[&1000].held([]));
    assert!(magics[&SUPER_TWOFOLD].held([601309, 601309]) && !magics[&SUPER_TWOFOLD].held([601309, 616309]));
    assert!(!magics[&SUPER_TWOFOLD].held([601309]));
    let super_twofold = &magics[&SUPER_TWOFOLD].ranks[0];
    assert_eq!((super_twofold.close_share, super_twofold.weapon_share()), (112, Some(85)));
    assert_eq!((fog.sort, fog.represent, fog.ranks[0].art.terrain_effect.as_str(), fog.ranks[0].art.trace_delay), (FOG, THROWN, "poisonblast", 300.0));
    assert_eq!((fog.ranks[0].weapon_share(), fog.ranks[0].percent, fog.ranks[0].step_secs, fog.ranks[0].times), (Some(10), 80, 3, 20));
    assert_eq!(fog.ranks[0].art.flight_ms(fog.represent, 200.0), 500.0);
    let (storm, wave, shadow) = (&magics[&11600], &magics[&11650], &magics[&11620]);
    assert_eq!((storm.sort, storm.ranks[0].art.cooldown, storm.ranks[0].weapon_share()), (STORM, 20_000.0, Some(140)));
    assert_eq!(storm.ranks[0].art.terrain_effect.to_ascii_lowercase(), "ia_cir");
    let rain = tq::c3::C3::parse(&vfs.read("c3/effect/skill/icearray/ia_cir/2.c3").unwrap()).unwrap();
    assert!(rain.ptcls.iter().any(|p| p.frames.len() == 31
        && p.frames.iter().any(|frame| !frame.ids.is_empty())));
    assert_eq!((wave.sort, wave.represent, wave.ranks[0].art.flight_ms(wave.represent, 300.0), wave.ranks[0].art.terrain_effect.as_str()), (WAVE, THROWN, 0.0, "dispersionb"));
    assert_eq!((shadow.weapon, magics[&11660].need_status, magics[&11660].represent), (613, SHADOW, VOLLEY));
    assert_eq!(wave.ranks[4].art.terrain_effect, "dispersiony");
    assert_eq!(magics[&1002].ranks[3].art.target_effect, "zf2-e236");
    let spark = &magics[&11590].ranks[0];
    assert_eq!((spark.percent, spark.range, spark.need_level, spark.need_exp), (22, 5, 50, 37056));
    assert!(magics[&8000].ranks[0].desc_ex.contains('%') && magics[&8000].ranks.last().unwrap().need_exp == 0);
    assert!([10, 20, 40, 50, 60, 70, 100].iter().flat_map(|&p| class_skills(p)).all(|id| magics.contains_key(id)));
    // Duplicate INI keys keep the first entry (GetPrivateProfileString), matching the client.
    assert_eq!(magics[&STIGMA].status, 7);
    assert_eq!(magics[&11610].ranks[0].art.action, 949);
    // Scythe skills belong to Ninja (50), not Warrior (20).
    assert!(!class_skills(20).contains(&11170) && !class_skills(20).contains(&11180));
    assert!(class_skills(50).contains(&11170) && class_skills(50).contains(&11180));
    assert_eq!((magics[&11170].weapon, magics[&11180].weapon, magics[&11180].sort), (511616, 511616, MORTAL_DRAG));
    assert!(magics[&11170].held([511309]) && magics[&11180].held([511309]) && !magics[&11180].held([601309]));
    // Pirate direct terrain effects and Blade Tempest's directional caster effect.
    assert_eq!(magics[&11050].ranks[0].art.terrain_effect, "nag_bom_ass");
    for i in 1..=9 {
        let p = format!("c3/effect/skill/nag_bom_ass/{i}.c3");
        let parsed = tq::c3::C3::parse(&vfs.read(&p).unwrap()).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert!(!parsed.meshes.is_empty() || !parsed.ptcls.is_empty() || !parsed.shapes.is_empty(), "{p} empty");
    }
    for i in 1..=3 {
        let p = format!("c3/effect/skill/int_fir_ass/{i}.c3");
        let parsed = tq::c3::C3::parse(&vfs.read(&p).unwrap()).unwrap_or_else(|e| panic!("{p}: {e}"));
        assert!(!parsed.meshes.is_empty() || !parsed.ptcls.is_empty() || !parsed.shapes.is_empty(), "{p} empty");
    }
    assert_eq!(magics[&11040].ranks[0].art.terrain_effect, "pro_gre_assflo");
    assert_eq!(magics[&11070].ranks[0].art.terrain_effect, "pro_tir_assflo");
    assert!(magics[&11040].ranks[0].art.trace_parabola && magics[&11070].ranks[0].art.trace_parabola);
    assert_eq!(magics[&11110].ranks[0].art.caster_special, "Rab_Est_att");
    // FastBlade and ScentSword parse multi-unit directional .tme line waves anchored on the caster.
    assert!(magics[&1045].ranks[0].art.dir_terrain && magics[&1045].ranks[0].art.terrain_units.len() == 6);
    assert!(magics[&1045].ranks[4].art.terrain_units.len() == 13);
    assert!(magics[&1046].ranks[0].art.dir_terrain && magics[&1046].ranks[4].art.terrain_units.len() == 20);
}
