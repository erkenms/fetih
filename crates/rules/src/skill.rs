//! What skills do, by number: their sorts, the skills the rules single out, and their timing.

/// Time from the start of a normal swing to its first hit, which frees the hero to move or
/// cast: the rest of the swing is for show.
pub const BLOW_MS: f64 = 280.0;
/// The 5939 ninja vanishes for six frames and descends for nineteen before swinging.
pub const COUNTER_HIT_MS: f64 = (6.0 + 19.0) * 33.0 + BLOW_MS;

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
/// How far either side of a line slash or Radiant Palm a role's middle is hit, in cells.
pub const LINE_WIDTH: f32 = 1.0;
/// A line slash's art unfolds to its reach over 300 ms (`.tme` unit delays).
pub const LINE_UNFOLD_MS: f64 = 300.0;
/// Cells between a line slash's units of art.
pub const LINE_SPACING: f32 = 0.75;

/// When a line slash's art reaches `along` cells of its `reach`, after its first unit strikes.
pub fn line_front_ms(along: f32, reach: f32) -> f64 {
    LINE_UNFOLD_MS * f64::from((along / reach.max(1.0)).clamp(0.0, 1.0))
}

/// When a line slash's first unit strikes: FastBlade's beams erupt from the ground, and
/// ScentSword's swords are played to land with them.
pub const LINE_IMPACT_MS: f64 = 80.0;
/// ScentSword's sword art (`sword-l-3`) lands 320 ms in: it is played this much faster, from
/// this far in, to land at `LINE_IMPACT_MS`.
pub const SWORD_PACE: f64 = 2.0;
pub const SWORD_SKIP_MS: f64 = 320.0 - LINE_IMPACT_MS * SWORD_PACE;
/// Poisons every monster within `range` of the cell aimed at (Toxic Fog).
pub const FOG: u32 = 27;
/// Passive extra blow on normal/single-target attacks (Gaping Wounds).
pub const GAPING: u32 = 26;
/// Shuriken Vortex spinning area attack.
pub const VORTEX: u32 = 28;
pub const COUNTER_KILL: u32 = 29;
/// Mounted skills: Spook (dismount target), WarCry (area dismount), Riding (mount/dismount).
pub const SPOOK_SORT: u32 = 30;
pub const WARCRY_SORT: u32 = 31;
pub const RIDING_SORT: u32 = 32;
pub const RIDING_ID: u32 = 7001;
pub const SPOOK_ID: u32 = 7002;
pub const WARCRY_ID: u32 = 7003;
/// What throws other riders off.
pub const DISMOUNTING: [u32; 2] = [SPOOK_ID, WARCRY_ID];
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
/// How far past where Blade Tempest lands its slash hits, and either side, in cells.
pub const TEMPEST_REACH: f32 = 3.0;
pub const TEMPEST_WIDTH: f32 = 1.8;
/// Minimum and maximum paces Blade Tempest dashes toward the aimed cell.
pub const DASH_MIN_PACES: i32 = 6;
pub const DASH_MAX_PACES: i32 = 14;

/// How many paces Blade Tempest dashes from `from` toward `aim`; Dragon Whirl goes all the way.
pub fn dash_paces(sort: u32, from: glam::IVec2, aim: glam::IVec2) -> i32 {
    let way = (aim - from).as_vec2().length().round() as i32;
    if sort == DRAGON_WHIRL {
        way
    } else {
        way.clamp(DASH_MIN_PACES, DASH_MAX_PACES)
    }
}
pub const KRAKENS_REVENGE: u32 = 62;
pub const BLACKBEARDS_RAGE: u32 = 63;
/// Ninja Scythe hook & drag (Mortal Drag).
pub const MORTAL_DRAG: u32 = 65;
pub const FLURRY: u32 = 68;
pub const MEDITATE: u32 = 20;
pub const SHADOW_SKILL: u32 = 11620;
pub const MORTAL_WOUND: u32 = 11660;
pub const BLOODY_SCYTHE: u32 = 11170;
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
pub const ELEMENTARY_FLY: u32 = 8002;
pub const FLY: u32 = 8003;
pub const OBLIVION_ID: u32 = 10390;
pub const OBLIVION_BEADS: u32 = 32;
pub const TWOFOLD: u32 = 6000;
pub const SUPER_TWOFOLD: u32 = 12080;
pub const POISON_STAR: u32 = 6002;
pub const ARCHER_BANE: u32 = 6004;
pub const SHURIKEN_VORTEX: u32 = 6010;
pub const FATAL_STRIKE: u32 = 6011;
pub const FATAL_STRIKE_GAP_MS: f64 = 300.0;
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
/// KO extension per kill during a timed XP skill: `N(k) = 1500 * 0.95^k` ms,
/// whose geometric sum `1500 / (1 - 0.95)` converges to 30 s.
pub const XP_KO_BASE_MS: f64 = 1500.0;
pub const XP_KO_DECAY: f64 = 0.95;
pub const XP_KO_CAP_MS: f64 = 30_000.0;

pub fn xp_ko_extend_ms(kills: u32) -> f64 {
    XP_KO_BASE_MS * XP_KO_DECAY.powi(kills.min(i32::MAX as u32) as i32)
}
/// The least time between two swings, and between two spells; a blow and a spell only wait for
/// each other's hit or release. Cyclone and its kin make swings quicker.
pub const SWING_MS: f64 = 800.0;
pub const HASTE_SWING_SCALE: f64 = 0.65;
/// A bow is drawn this long before it looses, a knife held 100 ms (`CMagicEffect::ProcessArrow`,
/// whose bow takes 800).
pub const DRAW_MS: f64 = 450.0;
pub const THROW_MS: f64 = 100.0;
/// How long a spell with no incantation holds its caster.
pub const CAST_MS: f64 = 300.0;
/// The monk's legs come down on frame 24 of 673/921, and the second katana has gone through on
/// frame 20 of 672/904.
pub const WHIRLWIND_MS: f64 = 24.0 * 33.0;
pub const TWOFOLD_MS: f64 = 20.0 * 33.0;

/// When a swing that takes `hit` ms to its hit lands, if the next may follow after `gap`: a
/// quicker swing hits sooner.
pub fn hit_ms(hit: f64, gap: f64) -> f64 {
    hit * (gap / SWING_MS).min(1.0)
}

/// How long a spell holds its caster before it may move or strike.
pub fn root_ms(id: u32, sort: u32, represent: u32, rank: &data::Rank) -> f64 {
    let release = match (id, sort, represent) {
        (MORTAL_WOUND, ..) => THROW_MS,
        (TWOFOLD, ..) => TWOFOLD_MS,
        (_, WHIRLWIND_KICK, _) => WHIRLWIND_MS,
        (_, MORTAL_DRAG, _) => DRAG_HOOK_MS + DRAG_SWING_MS,
        (_, _, VOLLEY | FAN_ARROWS) => DRAW_MS,
        _ => CAST_MS,
    };
    rank.intone.max(release)
}
/// Status id for Intensify's next-blow charge (`status`, not a `sort`).
pub const CHARGE: u32 = 28;
/// Toggled on, a thrown knife may spark on to the monsters near the one it hits (Kinetic Spark).
pub const SPARK: u32 = 67;
/// Every monster within `range` of the hero in a fan toward the cell aimed at (Blistering Wave).
pub const WAVE: u32 = 69;
pub const CLONE: u32 = 23;
pub const CHARGING_VORTEX: u32 = 64;
pub const CROSS: u32 = 71;
pub const CROSS_PIXELS_PER_MS: f64 = 1.4;
pub const SPIN: u32 = 73;
pub const SHADE: u32 = 74;
pub const MORTAL_STRIKE: u32 = 75;
pub const DANCE: u32 = 76;
pub const DEFENDER: u32 = 77;
/// Target flag of what fires by itself on its bearer's blows.
pub const OWN_BLOWS: u32 = 8;
/// A weapon's passive that strikes the one swung at.
pub const STRIKE: u32 = 16;
pub const STAR_ARROW: u32 = 38;
pub const STAR_ARROW_PUSH: i32 = 4;
pub const DRAGON_WHIRL: u32 = 40;
pub const PERSEVERANCE: u32 = 41;
pub const CRIPPLING_PALM: u32 = 49;
pub const BREATH_FOCUS: u32 = 70;
/// Cleanses a friend (Dispel); the client's own sort for it is `DISPEL_FLY`'s.
pub const DISPEL: u32 = 78;
pub const PERSEVERANCE_ID: u32 = 10311;
pub const BREATH_FOCUS_ID: u32 = 11960;
pub const HEAVEN_BLADE_ID: u32 = 10310;
pub const REFLECT_ID: u32 = 3060;
pub const PERVADE_ID: u32 = 3090;
pub const AZURE_SHIELD: u32 = 30000;
pub const BLESS: u32 = 9876;
pub const BOOM: u32 = 5040;
pub const EARTHQUAKE: u32 = 7010;
pub const FREEZING_ARROW: u32 = 5000;
pub const POISONOUS_ARROWS: u32 = 5002;
/// Skills of the reborn, whose misses Breath Focus gives nothing back for.
pub const REBORN: [u32; 6] = [
    HEAVEN_BLADE_ID,
    10313,
    10315,
    REFLECT_ID,
    PERVADE_ID,
    AZURE_SHIELD,
];
/// Half of a weapon passive's cone, in degrees.
pub const CONE: f32 = 60.0;
pub const RAISING: [u32; 3] = [1050, 1100, 1105];
pub const FEND_AURA: u32 = 10410;
pub const MAGIC_DEFENDER: u32 = 11200;
pub const SHADOW_CLONE: u32 = 12090;

/// First target effect, then the extra time before a wound (both in ms).
pub fn impact(id: u32, sort: u32, rank: &data::Rank, flight: f64) -> (f64, f64) {
    let land = match (id, sort) {
        (TWOFOLD, _) => TWOFOLD_BEAT_MS,
        (_, MORTAL_DRAG) => DRAG_HOOK_MS + DRAG_SWING_MS,
        (_, WHIRLWIND_KICK) => 4.0 * 33.0,
        (_, BLADE_TEMPEST) => 120.0,
        (_, CANNON_BARRAGE) => 300.0,
        (_, VORTEX) => f64::from(rank.step_secs.max(1)) * 500.0,
        (_, DANCE | CROSS) => rank.trace_delay,
        (_, DASH_HIT) => 220.0,
        (_, DRAGON_WHIRL) => 300.0,
        _ => rank.intone + flight + rank.target_delay,
    };
    let wound = if id == SHADOW_SKILL {
        SHADOW_CHANGE_MS
    } else {
        rank.wound_delay.max(rank.lead)
    };
    (land, wound)
}

pub fn dance_share(level: usize, remaining: u32) -> u32 {
    let waves = [
        [90, 100, 120],
        [95, 105, 125],
        [100, 110, 130],
        [110, 120, 140],
        [120, 130, 155],
    ];
    waves[level.min(4)][3 - remaining.clamp(1, 3) as usize]
}

/// Center cell of Twilight Dance's `wave` (0-based); waves of radius `range` sit edge to edge along the aim.
pub fn dance_wave_cell(from: glam::IVec2, aim: glam::IVec2, wave: u32, range: i32) -> glam::IVec2 {
    let dir = (aim - from).as_vec2().normalize_or_zero();
    if dir == glam::Vec2::ZERO {
        return from;
    }
    from + (dir * (range.max(1) as f32 * (2 * wave + 1) as f32))
        .round()
        .as_ivec2()
}

/// Outward throw distance of Fatal Cross in cells (`close` is one leg, `distance` is out and back).
pub fn cross_reach(rank: &data::Rank) -> i32 {
    if rank.close_share > 0 {
        rank.close_share as i32
    } else {
        (rank.distance / 2).max(1)
    }
}

/// Whether it works by itself, never cast.
pub fn passive(s: &data::Skill) -> bool {
    s.target == OWN_BLOWS || matches!(s.sort, BLACK_SPOT | ADRENALINE_RUSH | SPIN)
}

/// Whether it may take the place of a normal blow of the weapon it needs.
pub fn replaces_blow(s: &data::Skill) -> bool {
    matches!(s.sort, SPIN | MORTAL_STRIKE)
        || s.target == OWN_BLOWS && matches!(s.sort, STRIKE | FAN | AREA | LINE)
}

/// What a skill gives a friend it is aimed at, or else its caster.
pub fn for_friends(id: u32) -> bool {
    matches!(id, STIGMA | MAGIC_SHIELD | STAR_ACCURACY | AZURE_SHIELD)
}

pub fn directional(sort: u32) -> bool {
    matches!(
        sort,
        FAN | WAVE | LINE | RADIANT_PALM | BLADE_TEMPEST | CROSS | DANCE
    )
}

/// Skills that can be cast while moving or charging without stopping the caster.
pub fn casts_while_moving(id: u32) -> bool {
    id == BLOODY_SCYTHE
}

/// Skills whose movement or form conflicts with riding, automatically dismounting the caster.
pub fn dismounts_on_cast(id: u32, sort: u32) -> bool {
    matches!(id, ELEMENTARY_FLY | FLY | FATAL_STRIKE | SHURIKEN_VORTEX)
        || matches!(sort, VORTEX | DASH_HIT | DRAGON_WHIRL | MORTAL_DRAG)
}

pub fn combo_chance(chance: u32, player: bool) -> u32 {
    if player { chance / 3 } else { chance }
}

/// `Status` of Path of Shadow, the archer's knife form, and every skill's `NeedStatus` for it.
pub const SHADOW: u32 = 145;

/// `ClientRepresent`: a trace thrown at the cell aimed at, then its `TerrainEffect` there
/// (`CMagicEffectBodyTerrainBody`); a volley of `level + 2` arrows 150 ms apart sharing the
/// blow (Rapid Fire), one arrow to each target (Scatter), as `GenerateMagicEffect` makes them.
pub const THROWN: u32 = 3;
pub const VOLLEY: u32 = 96;
pub const FAN_ARROWS: u32 = 97;
pub const QUICK_HAND: u32 = 102;
pub const STAR_SHOT: u32 = 105;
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
pub const VORTEX_MS: f64 = 19.0 * 33.0;

/// Vertical lift of Monk action 921 (frames 4..=28, 792 ms) as a share of its 236 px peak.
const KNOCKUP_ARC: [f32; 25] = [
    0.000, 0.057, 0.215, 0.324, 0.409, 0.489, 0.573, 0.675, 0.778, 0.894, 0.967, 0.997, 1.000,
    1.000, 1.000, 0.996, 0.934, 0.868, 0.786, 0.645, 0.501, 0.364, 0.232, 0.115, 0.000,
];

/// Normalized height (`0.0..=1.0`) of a Whirlwind Kick target at progress `t` in `0.0..=1.0`.
pub fn knockup_arc(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0) * (KNOCKUP_ARC.len() - 1) as f32;
    let i = (u as usize).min(KNOCKUP_ARC.len() - 2);
    let f = u - i as f32;
    KNOCKUP_ARC[i] + (KNOCKUP_ARC[i + 1] - KNOCKUP_ARC[i]) * f
}

pub fn wave_front(age: f64) -> f32 {
    // Radius of the blades in dispersion's 33 ms frames, before their trails.
    let frame = (age / 33.0) as f32;
    if frame < 1.0 {
        return -1.0;
    }
    const FRONT: [(f32, f32); 7] = [
        (1.0, 83.0),
        (5.0, 146.0),
        (10.0, 327.0),
        (15.0, 597.0),
        (17.0, 725.0),
        (20.0, 933.0),
        (22.0, 1080.0),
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
    if frame < 0.0 {
        -1.0
    } else {
        (frame * 67.0).min(FLURRY_RADIUS)
    }
}

pub fn vortex_front(age: f64) -> f32 {
    // cyclonehandattack's visible shurikens launch on frame 4 and expand ~48 px per 33 ms frame.
    let frame = (age / 33.0) as f32 - 3.0;
    if frame < 1.0 { -1.0 } else { frame * 48.0 }
}

/// Arrows a volley looses, each costing one.
pub fn volley_shots(level: usize) -> usize {
    level + 2
}

pub fn arrows_per_cast(represent: u32, level: usize) -> u32 {
    match represent {
        VOLLEY => volley_shots(level) as u32,
        // One per target shot, so one to cast at all.
        FAN_ARROWS | STAR_SHOT => 1,
        _ => 0,
    }
}

/// Whether hands holding `hands` (right first) hold the weapon a skill needs: `weapon` names
/// item families by number / 1000, several packed in one, 0 for none.
pub fn held(weapon: u32, hands: impl IntoIterator<Item = u32>) -> bool {
    if weapon == 0 {
        return true;
    }
    let mut hands = hands.into_iter();
    if matches!(weapon, 601616 | 60601616) {
        let right = hands.next().map(|id| id / 1000);
        let left = hands.next().map(|id| id / 1000);
        return right == left && matches!(right, Some(601 | 616));
    }
    if weapon / 1_000_000 == 61 {
        let right = hands.next().map(|id| id / 1000);
        let left = hands.next().map(|id| id / 1000);
        return right == Some(weapon / 1000 % 1000) && left == Some(weapon % 1000);
    }
    let accepts = |id| {
        let kind = id / 1000;
        std::iter::successors(Some(weapon), |&n| (n >= 1000).then_some(n / 1000))
            .any(|n| n % 1000 == kind)
    };
    hands.any(accepts)
}

/// How long what a skill throws flies `distance` world pixels: `trace` is its speed and
/// acceleration, if anything flies; a thrown one takes `speed` ms a pixel after its delay
/// (`GetTerainEffectDelay`).
pub fn flight_ms(represent: u32, trace: Option<(f32, f32)>, delay: f64, distance: f32) -> f64 {
    let Some((v, a)) = trace else {
        // Without a trace, `GetTraceEffectSpeed` and `GetTraceEffectDelay` give 0.
        return 0.0;
    };
    if represent == THROWN {
        return delay + (v * distance.trunc()) as f64;
    }
    if distance <= 0.0 {
        return 0.0;
    }
    if represent == LIGHT_CHAIN {
        return (f64::from(distance) / 1.4).clamp(80.0, 260.0);
    }
    if represent == QUICK_HAND {
        return (f64::from(distance) * f64::from(v.max(0.5))).clamp(120.0, 550.0);
    }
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
        if eval(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (0.5 * (lo + hi)) * 1000.0
}

/// The skills every hero knows; the rest are the passive tree's.
pub fn starter() -> Vec<(u32, usize)> {
    [RIDING_ID, SPOOK_ID, WARCRY_ID, BLESS]
        .map(|id| (id, 0))
        .to_vec()
}

/// Blade Flurry, the ninja XP skill.
pub const BLADE_FLURRY: u32 = 11610;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_skills_do_not_inherit_unrelated_behaviour() {
        for (key, sort) in [
            ("cruel_shade", SHADE),
            ("gaping_wounds", GAPING),
            ("twilight_dance", DANCE),
            ("dagger_storm", STORM),
            ("mortal_strike", MORTAL_STRIKE),
            ("blistering_wave", WAVE),
            ("magic_defender", DEFENDER),
            ("shadow_clone", CLONE),
            ("fatal_cross", CROSS),
        ] {
            assert_eq!(data::get().skills[key].sort, sort, "{key}");
        }
        assert_eq!([3, 2, 1].map(|n| dance_share(0, n)), [90, 100, 120]);
        assert_eq!(combo_chance(45, true), 15);
        assert_eq!(combo_chance(45, false), 45);
        let timing = |key: &str| {
            let s = &data::get().skills[key];
            impact(s.kind, s.sort, &s.ranks[0], 0.0)
        };
        assert_eq!(timing("bloody_scythe"), (0.0, 500.0));
        assert_eq!(timing("radiant_palm"), (500.0, 0.0));
        assert_eq!(timing("fire_meteor"), (500.0, 500.0));
        assert_eq!(timing("twilight_dance"), (500.0, 0.0));
        assert_eq!(
            dash_paces(BLADE_TEMPEST, glam::IVec2::ZERO, glam::IVec2::new(2, 0)),
            DASH_MIN_PACES
        );
        assert_eq!(
            dash_paces(BLADE_TEMPEST, glam::IVec2::ZERO, glam::IVec2::new(9, 0)),
            9
        );
        assert_eq!(
            dash_paces(BLADE_TEMPEST, glam::IVec2::ZERO, glam::IVec2::new(25, 0)),
            DASH_MAX_PACES
        );
        assert!(!dismounts_on_cast(
            data::get().skills["blade_tempest"].kind,
            BLADE_TEMPEST
        ));
        assert!(!dismounts_on_cast(WHIRLWIND_KICK_ID, WHIRLWIND_KICK));
        assert!(
            data::get().skills["whirlwind_kick"]
                .ranks
                .iter()
                .all(|r| r.range == 5)
        );
    }

    #[test]
    fn flight_ms_and_wave_fronts_are_monotonic_and_accurate() {
        let mut rng = crate::Rng::new(0x5001);
        for _ in 0..300 {
            let v = 10.0 + rng.f32() * 400.0;
            let a = rng.f32() * 600.0;
            let d1 = rng.f32() * 800.0;
            let d2 = d1 + rng.f32() * 800.0;
            let t1 = flight_ms(0, Some((v, a)), 0.0, d1);
            let t2 = flight_ms(0, Some((v, a)), 0.0, d2);
            assert!(t1.is_finite() && t2.is_finite() && t1 >= 0.0);
            assert!(t1 <= t2 + 1e-6);
            if d2 > 1.0 && t2 < 19_000.0 {
                let s = t2 / 1000.0;
                let dist = 30.0 * (0.5 * f64::from(v) * s * s + (f64::from(a) / 3.0) * s * s * s);
                assert!((dist - f64::from(d2)).abs() / f64::from(d2) < 1e-3);
            }
        }
        let mut prev_w = -1.0f32;
        let mut prev_f = -1.0f32;
        for age in (0..=3000).step_by(25) {
            let w = wave_front(age as f64);
            let f = flurry_front(age as f64);
            assert!(w >= prev_w && w <= 1080.0);
            assert!(f >= prev_f && f <= FLURRY_RADIUS);
            prev_w = w;
            prev_f = f;
        }
        for level in 0..=20 {
            let s3 = dance_share(level, 3);
            let s2 = dance_share(level, 2);
            let s1 = dance_share(level, 1);
            assert!(s3 <= s2 && s2 <= s1);
        }
    }
}
