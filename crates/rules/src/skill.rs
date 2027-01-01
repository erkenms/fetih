//! What skills do, by number: their sorts, the skills the rules single out, and their timing.

use glam::{IVec2, Vec2};

use crate::geo::{self, Ground};

/// When a hero's normal melee swing reaches full extension.
pub const BLOW_MS: f64 = 360.0;
pub const MONSTER_BLOW_MS: f64 = 280.0;

/// magictype's sorts this client casts.
pub const ATTACK: u32 = 1;
pub const HEAL: u32 = 2;
/// Every monster within `range` of the hero, or of the cell aimed at with target flag 4.
pub const AREA: u32 = 5;
pub const AT_CELL: u32 = 4;
/// Every monster within `distance` of the hero and within a fan toward the cell aimed at.
pub const FAN: u32 = 4;
/// A status on the hero, or on a target when `target` is 0 or 64.
pub const STATUS: u32 = 6;
/// Warrior Dash knockback melee.
pub const DASH_HIT: u32 = 12;
/// Line slash (FastBlade / ScentSword).
pub const LINE: u32 = 14;
/// How far either side of a line slash a role's middle is hit, in cells.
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
/// Shurikens thrown all around, `times` times (Shuriken Vortex).
pub const VORTEX: u32 = 28;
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
pub const RADIANT_PALM: u32 = 48;
pub const SHIELD_BLOCK: u32 = 52;
pub const OBLIVION: u32 = 53;
pub const WHIRLWIND_KICK: u32 = 54;
pub const TRIPLE_HIT: u32 = 55;
/// Which of a hero's plain blows TripleAttack or Windstorm makes three.
pub const TRIPLE_EVERY: u32 = 3;
pub const TRIPLE_ATTACK: u32 = 10490;
pub const WINDSTORM: u32 = 11140;

/// How long after the first of its three blows the others land: as its sound has them.
pub fn beats(id: u32) -> [f64; 2] {
    match id {
        WINDSTORM => [180.0, 300.0],
        _ => [140.0, 250.0],
    }
}
/// Pirate skill sorts.
pub const CANNON_BARRAGE: u32 = 57;
pub const GALE_BOMB: u32 = 60;
pub const BLADE_TEMPEST: u32 = 61;
/// How long a leap of Dragon Whirl or Blade Tempest takes (`TraceEffectAliveTime`).
pub const LEAP_MS: f64 = 250.0;
/// How far past where Blade Tempest lands its slash hits, and either side, in cells.
pub const TEMPEST_REACH: f32 = 3.0;
pub const TEMPEST_WIDTH: f32 = 1.8;

/// How far Blade Tempest and Dragon Whirl dash from `from` toward `aim`: all the way, but at most
/// their `distance`.
pub fn dash_reach(from: Vec2, aim: Vec2, distance: i32) -> f32 {
    aim.distance(from).min(distance as f32)
}
/// A dash shorter than this is none, in cells.
pub const LEAST_DASH: f32 = 1.0;
/// Our own: a dash toward the point aimed at, whose skill says what it does on the way; and a leap
/// beside the one aimed at, foe or friend.
pub const STEP: u32 = 90;
pub const LEAP_KICK: u32 = 91;
/// Our own: what is set down where it is aimed, a wall raised toward there, and what its caster
/// does by itself.
pub const SET: u32 = 92;
pub const WALL: u32 = 93;
pub const OWN: u32 = 94;
/// Our own: a thrown dagger that skips from enemy to enemy.
pub const SKIP: u32 = 95;
pub const SHADOW_STEP: u32 = 31010;
pub const FLYING_KICK: u32 = 31011;
/// Strikes harder the less life its target has left, and is ready again if that kills it.
pub const DEATH_BLOW: u32 = 31021;
/// Cracks the ground in a line, which breaks open `ERUPTS_MS` later.
pub const EARTH_SPLITTER: u32 = 31022;
pub const ERUPTS_MS: f64 = 1000.0;
/// Fire across the hero's way, that far to either side as its `range`.
pub const FIRE_WALL: u32 = 31023;
pub const FIRE_WIDTH: f32 = 1.0;
/// How much longer Superman lasts for each one felled, and at most, in times its own.
pub const SUPERMAN_KILL_MS: f64 = 1000.0;
pub const SUPERMAN_MOST: f64 = 2.0;
/// How long after its start Oblivion can be let go: not by a key pressed twice.
pub const LET_GO_MS: f64 = 1000.0;
pub const TUMBLE: u32 = 31012;
pub const FLAME_STEP: u32 = 31013;
const TORNADO: u32 = 1002;
const VOLCANO: u32 = 1125;
const FIRE_METEOR: u32 = 1180;
pub const TIDE: u32 = 31014;
pub const THUNDER: u32 = 1000;
pub const HEALING_RAIN: u32 = 1055;
/// Thunder on one who stands in a water taoist's water goes on to the others in it so near, with
/// so much of its damage, in percent.
pub const CONDUCT_CELLS: i32 = 10;
pub const CONDUCT_SHARE: u32 = 60;
/// What Pray on the living leaves of the life a blow would end, in percent.
pub const PRAY_LEAVES: u32 = 25;
/// Its `Status::buffs` share is the life lost since.
pub const BLOOD_DEBT: u32 = 31015;
pub const CHALLENGE: u32 = 31016;
pub const SHIELD_WALL: u32 = 31017;
pub const SNARE: u32 = 31018;
pub const POWDER_KEG: u32 = 31019;
pub const KEG_HITS: u8 = 3;
/// Its knives lie where they fell until called.
pub const RECALL: u32 = 31020;
/// The trojan's with a dagger. Those that SkippingBlade and SwallowReturn leave on the ground he
/// can spring to with Pounce.
pub const SKIPPING_BLADE: u32 = 31024;
pub const POUNCE: u32 = 31025;
pub const SWALLOW_RETURN: u32 = 31026;
/// How long its speed takes to fade.
pub const SWIFT_MS: f64 = 1000.0;
pub const BURIED_BLADE: u32 = 31027;
/// How far behind the last it struck the skipping dagger falls, in cells.
pub const SKIP_PAST: i32 = 4;
pub const DAGGER: u32 = 490;
/// How long after Pounce begins its leap he stands and can take up a dagger.
pub const POUNCE_LANDS_MS: f64 = 330.0;
/// When the blow at the end of a leap to an enemy's back begins and lands, and how quick it is
/// drawn, as the time between two blows.
pub const STAB_BEGINS_MS: f64 = 240.0;
pub const STAB_LANDS_MS: f64 = 380.0;
pub const STAB_GAP_MS: f64 = 450.0;

/// Whether skill `id` leaps to an enemy's back and strikes there at once, whatever its hero is
/// told to do meanwhile.
pub fn stabs_back(id: u32) -> bool {
    matches!(id, POUNCE | BURIED_BLADE)
}

/// How near one of his daggers he must come to take it up, or aim Pounce to spring to it, in cells.
pub const DAGGER_REACH: i32 = 2;
/// How far the turn he makes as he takes one up cuts, in cells, how long it takes, and when its
/// first cuts are felt.
pub const TWIRL_REACH: i32 = 3;
pub const TWIRL_MS: f64 = 360.0;
pub const TWIRL_CUT_MS: f64 = 120.0;
/// How much less one with BuriedBlade in it is healed, in percent.
pub const BURIED_WOUND: u32 = 50;
/// How long a monster takes to turn on one who sprang to its back.
pub const POUNCED_MS: f64 = 1000.0;

/// Whether skill `id` leaves a dagger that Pounce springs to.
pub fn leaves_dagger(id: u32) -> bool {
    matches!(id, SKIPPING_BLADE | SWALLOW_RETURN)
}

/// How far he has turned `age` ms on, in turns.
pub fn twirled(age: f64) -> f32 {
    let left = 1.0 - (age / TWIRL_MS).clamp(0.0, 1.0) as f32;
    1.0 - left * left
}

/// How long the dagger skill `id` leaves is in the air, out of his reach.
pub fn falls_ms(id: u32) -> f64 {
    if id == SWALLOW_RETURN { 1000.0 } else { 260.0 }
}

/// How long after skill `id` leaves its dagger he can spring to it: it is down as he lands.
pub fn awaits_ms(id: u32) -> f64 {
    (falls_ms(id) - POUNCE_LANDS_MS).max(0.0)
}

/// Where Pounce at `aim`, in the ring of `dagger`, lands: there, or as near it as there is open ground.
pub fn by_dagger(dagger: Vec2, aim: Vec2, open: impl Fn(IVec2) -> bool) -> Vec2 {
    set_at(dagger, aim, open)
}

/// Where Pounce lands: a cell behind `target`, which faces `facing`, or as near its back as is `open`.
pub fn back_of(target: Vec2, facing: f32, open: impl Fn(IVec2) -> bool) -> Option<Vec2> {
    let back = -geo::ahead(facing);
    let behind = target + back;
    if open(geo::cell(behind)) {
        return Some(behind);
    }
    let off = |at: Vec2| (at - target).normalize_or_zero().dot(back);
    geo::beside(target, open).max_by(|&a, &b| off(a).total_cmp(&off(b)))
}

/// Whether the ninja strikes one foe by hand in skill `s`: stepping back to the shadow cuts it
/// short. Bloody Scythe goes on round its hero there.
pub fn in_hand(s: &data::Skill) -> bool {
    matches!(s.kind, TWOFOLD | SUPER_TWOFOLD) || s.sort == MORTAL_DRAG
}

/// How long after a Shadow Step it can step back, so that a key pressed twice in haste does not.
pub const STEP_BACK_MS: f64 = 750.0;
/// How far past where a step lands it still hits, and either side, in cells.
pub const STEP_REACH: f32 = 1.0;
pub const STEP_WIDTH: f32 = 1.8;
pub const KICK_PUSH: i32 = 5;
pub const TIDE_PUSH: i32 = 4;

/// A trap opens this long after it is set.
pub const SNARE_OPENS_MS: f64 = 500.0;
/// Enemies see a Snare till this long after it is set: in the air, and a second once it is open.
pub const SNARE_HIDES_MS: f64 = SNARE_OPENS_MS + 1000.0;
/// How near to a Snare's middle a foe's own must come for its foot to be in the jaws, in cells. Less
/// than 0.71 and a monster could stand on no cell that is near enough.
pub const SNARE_REACH: f32 = 0.72;

pub const KEG_PUSH: i32 = 4;
/// How near the caster's keg Gale Bomb throws enemies to it, not away, in cells.
pub const KEG_PULL: i32 = 10;
/// From one keg of a chain to the next.
pub const FUSE_MS: f64 = 250.0;
/// How near a keg a shot must land to set it off, in cells.
pub const KEG_REACH: i32 = 1;
/// How far ahead of its warrior the middle of a Shield Wall stands, and how far to either side it
/// goes, in cells.
pub const WALL_AHEAD: f32 = 2.0;
pub const WALL_HALF: f32 = 3.0;
/// A blow from nearer than this goes past a wall.
pub const WALL_PAST: i32 = 3;

/// Whether what goes `from` one place `to` another meets the front of the wall that stands at
/// `middle`, facing `toward`.
pub fn walled(middle: Vec2, toward: Vec2, from: Vec2, to: Vec2) -> bool {
    let [a, b] = [from, to].map(|at| (at - middle).dot(toward));
    let across = from.lerp(to, a / (a - b)) - middle;
    a > 0.0 && b <= 0.0 && across.perp_dot(toward).abs() <= WALL_HALF
}

/// Whether the server alone says whom it reaches.
pub fn untold(sort: u32) -> bool {
    matches!(sort, STEP | LEAP_KICK | SET | WALL | OWN | SKIP)
}

pub fn dashes(sort: u32) -> bool {
    matches!(sort, BLADE_TEMPEST | DRAGON_WHIRL | STEP)
}

/// Where a cast from `from` at `aim` takes its caster, and where it leaps from and onto; none if it
/// stays.
pub fn way(
    (sort, distance): (u32, i32),
    (from, aim): (Vec2, Vec2),
    mounted: bool,
    ground: impl Fn(IVec2) -> Ground,
) -> Option<(Vec2, Option<(Vec2, Vec2)>)> {
    match sort {
        _ if dashes(sort) => {
            let reach = dash_reach(from, aim, distance);
            Some(geo::dash(from, aim - from, reach, ground))
        }
        STAR_ARROW if !mounted => Some(geo::dash(from, from - aim, STAR_ARROW_HOP as f32, ground)),
        LEAP_KICK => {
            let open = |c| matches!(ground(c), Ground::Open { .. });
            let to = geo::strike_landing(from, aim, open)?;
            Some((to, (to != from).then_some((from, to))))
        }
        _ => None,
    }
}
pub const BLACKBEARDS_RAGE: u32 = 63;
/// Ninja Scythe hook & drag (Mortal Drag).
pub const MORTAL_DRAG: u32 = 65;
/// How far behind the ninja Mortal Drag swings its target, in cells: where Bloody Scythe cuts it.
pub const DRAG_PACES: i32 = 4;
pub const FLURRY: u32 = 68;
pub const SHADOW_SKILL: u32 = 11620;
pub const MORTAL_WOUND: u32 = 11660;
pub const BLOODY_SCYTHE: u32 = 11170;
pub const INVISIBILITY: u32 = 1075;
pub const SUPERMAN: u32 = 1025;
pub const SCENT_SWORD: u32 = 1046;
pub const SUPER_CYCLONE: u32 = 11970;
/// FatalCross, TwilightDance and MortalStrike, SuperCyclone's own.
const CROSS_SABERS: [u32; 3] = [11980, 12070, 11990];
pub const FLY: u32 = 8003;
pub const OBLIVION_ID: u32 = 10390;
pub const TWOFOLD: u32 = 6000;
pub const SUPER_TWOFOLD: u32 = 12080;
/// Whether skill `id` opens a wound in whom Shadow Step went through.
pub fn opens_wounds(id: u32) -> bool {
    matches!(id, TWOFOLD | SUPER_TWOFOLD | BLOODY_SCYTHE)
}
pub const WHIRL_ID: u32 = 10315;
/// Dragon Whirl while SuperCyclone lasts: our own, drawn as the other.
pub const SUPER_WHIRL: u32 = 10316;
pub const SHURIKEN_VORTEX: u32 = 6010;
pub const FATAL_STRIKE: u32 = 6011;
pub const FATAL_STRIKE_GAP_MS: f64 = 300.0;
/// Fatal Strike flashes to each foe once in this long.
pub const FATAL_STRIKE_AGAIN_MS: f64 = 5000.0;
pub const GAPING_WOUNDS: u32 = 11230;
pub const WHIRLWIND_KICK_ID: u32 = 10415;
pub const EAGLE_EYE: u32 = 11030;
/// Within this many paces, EagleEye thrusts with a held rapier instead of shooting.
pub const EAGLE_THRUST_PACES: i32 = 2;
pub const CANNON_BARRAGE_ID: u32 = 11050;
pub const BLACKBEARDS_RAGE_ID: u32 = 11060;
pub const SWING_MS: f64 = 1000.0;
pub const HASTE_SWING_SCALE: f64 = 0.7;
const CAST_GAP_MS: f64 = 800.0;

/// Interval and damage multiplier, preserving the damage rate of 800 ms blows (520 with haste).
pub fn swing_timing(speed: f64, hasted: bool) -> (f64, f64) {
    let gap = (SWING_MS * speed * if hasted { HASTE_SWING_SCALE } else { 1.0 }).max(600.0);
    let previous = speed * if hasted { 520.0 } else { 800.0 };
    (gap, gap / previous)
}

/// A bow is drawn this long before it looses, a knife held 100 ms (`CMagicEffect::ProcessArrow`,
/// whose bow takes 800).
pub const DRAW_MS: f64 = 450.0;
pub const THROW_MS: f64 = 100.0;
/// How long a spell with no incantation holds its caster.
pub const CAST_MS: f64 = 300.0;
/// The monk's legs come down on frame 24 of 673/921, the ninja lands from Toxic Fog around the
/// same mark, and the second katana has gone through on frame 20 of 672/904.
pub const WHIRLWIND_MS: f64 = 24.0 * 33.0;
pub const FOG_MS: f64 = 24.0 * 33.0;
pub const TWOFOLD_MS: f64 = 20.0 * 33.0;
pub const SUPER_TWOFOLD_MS: f64 = SUPER_TWOFOLD_CUTS[1] + 70.0;

/// When a swing that takes `hit` ms to its hit lands, if the next may follow after `gap`: a
/// quicker swing hits sooner.
pub fn hit_ms(hit: f64, gap: f64) -> f64 {
    hit * (gap / SWING_MS).min(1.0)
}

/// How long a spell holds its caster before it may move or strike.
pub fn root_ms(id: u32, sort: u32, represent: u32, rank: &data::Rank) -> f64 {
    let release = match (id, sort, represent) {
        (MORTAL_WOUND | SKIPPING_BLADE, ..) => THROW_MS,
        (SWALLOW_RETURN, ..) => 0.0,
        (TWOFOLD, ..) => TWOFOLD_MS,
        (SUPER_TWOFOLD, ..) => SUPER_TWOFOLD_MS,
        (_, FOG, _) => FOG_MS,
        (_, DRAGON_WHIRL, _) => SPIN_MS,
        (_, WHIRLWIND_KICK, _) => WHIRLWIND_MS,
        (_, MORTAL_DRAG, _) => DRAG_PULL_MS + DRAG_SWING_MS,
        (_, _, VOLLEY | FAN_ARROWS) => DRAW_MS,
        _ => CAST_MS,
    };
    rank.intone.max(release)
}

/// How long after a spell that holds its caster for `root` ms the next may be cast: the scythe's
/// lead into each other, and a step into anything.
pub fn next_cast_ms(sort: u32, root: f64) -> f64 {
    if matches!(sort, MORTAL_DRAG | REAP | STEP) {
        root
    } else {
        root.max(CAST_GAP_MS)
    }
}

/// A thrown knife may spark on to the monsters near the one it hits (Kinetic Spark).
pub const SPARK: u32 = 67;
/// Knives that fly out in a fan toward the cell aimed at (Blistering Wave).
pub const WAVE: u32 = 69;
pub const CHARGING_VORTEX: u32 = 64;
pub const CROSS: u32 = 71;
pub const CROSS_PIXELS_PER_MS: f64 = 1.4;
pub const SPIN: u32 = 73;
pub const MORTAL_STRIKE: u32 = 75;
pub const DANCE: u32 = 76;
/// Target flag of what fires by itself on its bearer's blows.
pub const OWN_BLOWS: u32 = 8;
/// A weapon's passive that strikes the one swung at.
pub const STRIKE: u32 = 16;
pub const STAR_ARROW: u32 = 38;
pub const STAR_ARROW_PUSH: i32 = 4;
/// How far its archer springs back.
pub const STAR_ARROW_HOP: i32 = 4;
pub const DRAGON_WHIRL: u32 = 40;
pub const CRIPPLING_PALM: u32 = 49;
/// What travels from its caster and hits each it meets (Tornado): the time it takes a cell, and
/// how far to either side of its way it hits, in cells.
pub const SKILL_SHOT: u32 = 79;
pub const SHOT_CELL_MS: f64 = 60.0;
pub const SHOT_WIDTH: f32 = 1.5;
/// The scythe whirled once round its hero (Bloody Scythe).
pub const REAP: u32 = 80;
pub const PERSEVERANCE_ID: u32 = 10311;
pub const BREATH_FOCUS_ID: u32 = 11960;
pub const HEAVEN_BLADE_ID: u32 = 10310;
pub const SHIELD_BLOCK_ID: u32 = 10470;
pub const DASH_ID: u32 = 1051;
pub const TOXIC_FOG: u32 = 6001;
pub const PERVADE_ID: u32 = 3090;
pub const AZURE_SHIELD: u32 = 30000;
pub const BLESS: u32 = 9876;
/// Skills of the reborn, whose misses Breath Focus gives nothing back for.
pub const REBORN: [u32; 5] = [HEAVEN_BLADE_ID, 10313, WHIRL_ID, PERVADE_ID, AZURE_SHIELD];
/// Half of a weapon passive's cone, in degrees.
pub const CONE: f32 = 60.0;
/// Raises a dead hero.
pub const PRAY: u32 = 1100;
/// Keeps a dead hero from rising and its ghost from moving.
pub const SOUL_SHACKLE: u32 = 10405;
pub const ROAR: u32 = 1040;
pub const POISON_STAR: u32 = 6002;
pub const ARCHER_BANE: u32 = 6004;
pub const SHADE: u32 = 74;

/// What the tree's passives do, drawn as other skills: our own.
pub const LIGHTNING: u32 = 31000;
pub const SOUL_BURST: u32 = 31001;
pub const ECHO: u32 = 31002;
pub const LAST_BREATH: u32 = 31003;
/// A club's fourth blow.
pub const SWEEP: u32 = 31004;

/// First target effect, then the extra time before a wound (both in ms).
pub fn impact(id: u32, sort: u32, rank: &data::Rank, flight: f64) -> (f64, f64) {
    let land = match (id, sort) {
        (TWOFOLD, _) => TWOFOLD_BEAT_MS,
        (_, WHIRLWIND_KICK) => 4.0 * 33.0,
        (_, BLADE_TEMPEST) => 120.0,
        _ if stabs_back(id) => STAB_LANDS_MS,
        (_, STEP | LEAP_KICK) => LEAP_MS,
        (_, CANNON_BARRAGE) => 300.0,
        (_, VORTEX) => f64::from(rank.step_secs.max(1)) * 500.0,
        (_, DANCE | CROSS) => rank.trace_delay,
        (_, DASH_HIT) => 220.0,
        (_, DRAGON_WHIRL) => SPIN_LAND_MS,
        _ => rank.intone + flight + rank.target_delay,
    };
    let wound = match id {
        SHADOW_SKILL => SHADOW_CHANGE_MS,
        SUPER_TWOFOLD => SUPER_TWOFOLD_CUTS[0],
        _ => rank.wound_delay.max(rank.lead),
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

/// How far Twilight Dance's blades cut along the aim and to either side, in cells: the crack
/// `Evendanceburst` leaves and the sparks about it.
pub const DANCE_CUT: Vec2 = Vec2::new(2.6, 1.6);
/// How far ahead of the hero its first cut starts, and how far apart the cuts are.
const DANCE_AHEAD: f32 = 2.0;
const DANCE_APART: f32 = 0.25;

/// The middle of Twilight Dance's `wave` (0-based).
pub fn dance_wave(from: Vec2, aim: Vec2, wave: u32) -> Vec2 {
    let dir = (aim - from).normalize_or_zero();
    from + dir * (dance_far(wave + 1) - DANCE_CUT.x)
}

/// How far from the hero the last of `waves` ends.
pub fn dance_far(waves: u32) -> f32 {
    let step = 2.0 * DANCE_CUT.x + DANCE_APART;
    DANCE_AHEAD + waves as f32 * step - DANCE_APART
}

/// How far out Fatal Cross goes, of the `distance` it goes out and back.
pub fn cross_reach(distance: i32) -> i32 {
    (distance / 2).max(1)
}

/// Where a Fire Wall aimed from `from` at `at` begins, and its way to its other end.
pub fn fire_wall(from: Vec2, at: Vec2, half: i32) -> (Vec2, Vec2) {
    let toward = (at - from).try_normalize().unwrap_or(Vec2::X);
    let side = toward.perp() * half as f32;
    (at - side, side * 2.0)
}

/// Whether it works by itself, never cast.
pub fn passive(s: &data::Skill) -> bool {
    s.target == OWN_BLOWS || matches!(s.sort, SPIN | SPARK)
}

/// Whether it may take the place of a normal blow of the weapon it needs.
pub fn replaces_blow(s: &data::Skill) -> bool {
    matches!(s.sort, SPIN | MORTAL_STRIKE)
        || s.target == OWN_BLOWS && matches!(s.sort, STRIKE | FAN | AREA | LINE)
}

pub const HERCULES: u32 = 1115;

/// Whether it leaves a flame on whom it strikes: it does `LIT_SHARE` percent at once, and the
/// flame `FLAME_SHARE` more of that every `BURN_MS`.
pub fn lights_flames(id: u32) -> bool {
    matches!(id, TORNADO | FIRE_WALL | VOLCANO | FLAME_STEP)
}

/// Whether it eats its caster's flames, each for `EATEN_SHARE` percent of what lit it for every
/// time it had still to burn.
pub fn eats_flames(id: u32) -> bool {
    matches!(id, FIRE_METEOR | HEAVEN_BLADE_ID)
}

pub const BURN_MS: f64 = 1000.0;
pub const FLAME_BITES: u32 = 6;
pub const LIT_SHARE: u32 = 50;
pub const FLAME_SHARE: u32 = 10;
pub const EATEN_SHARE: u32 = 7;
/// How many paces flames leap from one who died.
pub const FLAME_LEAP: f32 = 4.0;

/// Whether it reaches one flying: shot, thrown or cast, and no blow of the weapon it needs.
pub fn reaches_up(s: &data::Skill) -> bool {
    match s.sort {
        CANNON_BARRAGE | RADIANT_PALM | SKIP => true,
        VORTEX | SPIN | LEAP_KICK => false,
        _ if s.kind == HERCULES => false,
        _ => matches!(s.weapon, 0 | 500 | 612 | 613),
    }
}

/// Whether it reaches one flying, given the weapons in `hands`.
pub fn reaches_up_with(s: &data::Skill, hands: impl IntoIterator<Item = u32>) -> bool {
    if s.kind == EAGLE_EYE {
        return held(crate::gear::PISTOL, hands);
    }
    reaches_up(s)
}

/// What a skill gives a friend it is aimed at, or else its caster.
pub fn for_friends(id: u32) -> bool {
    id == AZURE_SHIELD
}

/// Whether it frees its caster of a stun, so that a stunned one casts it.
pub fn frees(s: &data::Skill) -> bool {
    s.sort == SERENITY || s.kind == AZURE_SHIELD
}

/// Whether it strikes no one, so that one who can't attack still casts it.
pub fn harmless(s: &data::Skill) -> bool {
    match s.sort {
        HEAL | SERENITY | SHIELD_BLOCK | WALL | RIDING_SORT => true,
        STATUS => s.target != 0 || for_friends(s.kind),
        _ => matches!(s.kind, PRAY | HEALING_RAIN | SWALLOW_RETURN),
    }
}

pub fn directional(sort: u32) -> bool {
    matches!(
        sort,
        FAN | WAVE
            | LINE
            | RADIANT_PALM
            | BLADE_TEMPEST
            | STEP
            | WALL
            | CROSS
            | DANCE
            | SKILL_SHOT
            | MORTAL_DRAG
            | REAP
    )
}

/// Skills whose water lies on the ground.
pub fn wets(id: u32) -> bool {
    matches!(id, HEALING_RAIN | TIDE)
}

/// Skills that land around the spot aimed at, at most their `distance` away.
pub fn placed(s: &data::Skill) -> bool {
    matches!(
        s.sort,
        FOG | STORM | CHARGING_VORTEX | GALE_BOMB | CANNON_BARRAGE | DRAGON_WHIRL | SET
    ) || s.sort == AREA && s.target & AT_CELL != 0
}

/// Where a `placed` skill aimed from `from` at `aim` lands: no farther than it reaches.
pub fn place(from: Vec2, aim: Vec2, distance: i32) -> Vec2 {
    from + (aim - from).clamp_length_max(crate::geo::edge(distance))
}

/// Where a trap or a keg aimed at `aim` from `from` is set: there, or as near it on the way back as
/// there is open ground.
pub fn set_at(from: Vec2, aim: Vec2, open: impl Fn(IVec2) -> bool) -> Vec2 {
    let steps = (from.distance(aim) * 4.0).ceil().max(1.0) as i32;
    let mut back = (0..=steps).map(|k| aim.lerp(from, k as f32 / steps as f32));
    back.find(|&at| open(geo::cell(at))).unwrap_or(from)
}

/// Skills that can be cast while moving or charging without stopping the caster.
pub fn casts_while_moving(id: u32) -> bool {
    matches!(id, BLOODY_SCYTHE | SWALLOW_RETURN)
}

/// Skills whose movement or form conflicts with riding, automatically dismounting the caster.
pub fn dismounts_on_cast(id: u32, sort: u32) -> bool {
    matches!(id, FLY | FATAL_STRIKE | SHURIKEN_VORTEX | SWALLOW_RETURN)
        || matches!(
            sort,
            VORTEX | DASH_HIT | DRAGON_WHIRL | MORTAL_DRAG | STEP | LEAP_KICK
        )
}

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
/// When each cut of 679/952 goes through whom it strikes, as `Supertwokgethit` bursts.
pub const SUPER_TWOFOLD_CUTS: [f64; 2] = [120.0, 500.0];
/// When its clash is heard: its `WoundDelayOfTarget`, where the original has its first wound.
pub const SUPER_TWOFOLD_CLASH_MS: f64 = 300.0;
/// Farther away than this only its first cut strikes.
const SUPER_TWOFOLD_PACES: i32 = 3;

/// How often Twofold Blades or its super form strikes one `off` cells away, and how far apart.
pub fn twofold_blows(id: u32, off: Vec2) -> (u32, f64) {
    let [first, second] = SUPER_TWOFOLD_CUTS;
    match id {
        TWOFOLD => (2, TWOFOLD_BEAT_MS),
        _ if geo::within(off, Vec2::ZERO, SUPER_TWOFOLD_PACES) => (2, second - first),
        _ => (1, 0.0),
    }
}
/// Mortal Drag's scythe is as far out as it goes, starts back, and has swung over behind its hero.
pub const DRAG_OUT_MS: f64 = 9.0 * BLADE_FRAME_MS;
pub const DRAG_PULL_MS: f64 = DRAG_OUT_MS + 60.0;
pub const DRAG_SWING_MS: f64 = 240.0;
pub const SHADOW_CHANGE_MS: f64 = 13.0 * 33.0;
pub const SHADOW_FADE_MS: f64 = 8.0 * 33.0;
pub const FLURRY_RADIUS: f32 = 670.0;
/// How long each throw of the vortex stops its hero.
pub const VORTEX_HOLD_MS: f64 = 300.0;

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

pub fn flurry_front(age: f64) -> f32 {
    // Bf_attack releases the first blades on frame 5, then covers about 67 px per frame.
    let frame = (age / 33.0) as f32 - 5.0;
    if frame < 0.0 {
        -1.0
    } else {
        (frame * 67.0).min(FLURRY_RADIUS)
    }
}

/// What a skill throws or swings, as its art draws it: in pixels on the ground.
pub enum Blades {
    Thrown(&'static Throw),
    /// Bloody Scythe's.
    Whirl,
    /// Mortal Drag's, which goes so far and takes the first it touches.
    Hook(f32),
    /// Dragon Whirl's, which reach so far all round.
    Spin(f32),
    /// Fatal Cross's, which go so far out and back `home`, and cut so far to either side.
    Cross {
        reach: f32,
        width: f32,
        home: Vec2,
    },
    /// Fatal Spin's wheel, which flies out and spins there.
    Wheel,
}

/// Blades that fly, each its own way, by frames of `BLADE_FRAME_MS`.
pub struct Throw {
    /// Which way each goes, in degrees off the throw's, and the frame it leaves on.
    pub ways: &'static [(f32, f32)],
    /// How far its tip is so many frames after, until it is gone.
    tips: &'static [(f32, f32)],
    /// How far it lies behind its tip.
    length: f32,
}

pub const BLADE_FRAME_MS: f64 = 33.0;
/// A cell's side on the ground, in pixels.
pub const CELL: f32 = 32.0 * std::f32::consts::SQRT_2;
/// How far from its middle a role's body reaches, in pixels on the ground.
const BODY: f32 = crate::geo::BODY * CELL;
/// How thick a blade is either side of its middle line.
const BLADE_THICK: f32 = 20.0;
/// How far from a blade's middle line a role's middle is touched.
const BLADE_TOUCH: f32 = BLADE_THICK + BODY;

const KNIVES: Throw = Throw {
    // The art's lie 6 degrees either side of the aim; turned so far, one flies right at it.
    ways: &[
        (-36.0, 0.0),
        (-24.0, 0.0),
        (-12.0, 0.0),
        (0.0, 0.0),
        (12.0, 0.0),
        (24.0, 0.0),
        (36.0, 0.0),
        (48.0, 0.0),
    ],
    tips: &[
        (0.0, 120.0),
        (5.0, 204.0),
        (10.0, 403.0),
        (15.0, 692.0),
        (20.0, 1046.0),
    ],
    length: 70.0,
};

/// How much farther the shurikens fly than the original's, in the same time.
pub const VORTEX_SPREAD: f32 = 9.0 / 7.0;

/// How long the vortex's hero takes to spin round once.
pub const VORTEX_SPIN_MS: f64 = 6.0 * BLADE_FRAME_MS;
/// How far from its middle the blades it holds touch a role's, in pixels on the ground: 140 to
/// their tips.
pub const VORTEX_ARM: f32 = 140.0 + BODY;

pub const SHURIKENS: Throw = Throw {
    // Each leaves as the hero, who spins as the ways go down, faces its way.
    ways: &[
        (0.0, 0.00),
        (-27.0, 0.45),
        (-41.0, 0.68),
        (-66.0, 1.10),
        (-95.0, 1.58),
        (-108.0, 1.80),
        (-139.0, 2.32),
        (-155.0, 2.58),
        (-183.0, 3.05),
        (-199.0, 3.32),
        (-229.0, 3.82),
        (-246.0, 4.10),
        (-266.0, 4.43),
        (-297.0, 4.95),
        (-312.0, 5.20),
        (-340.0, 5.67),
    ],
    tips: &[(0.0, 100.0 * VORTEX_SPREAD), (12.0, 700.0 * VORTEX_SPREAD)],
    length: 0.0,
};

/// How much shorter Radiant Palm's tiger leaps than the original's, whose nose goes 354 pixels:
/// to the middle of the last cell it reaches.
pub const TIGER_LEAP: f32 = 6.0 * CELL / 354.0;

const TIGER: Throw = Throw {
    ways: &[(0.0, 6.5)],
    // `wsmhcxq_att`'s nose, less the 20 pixels a blade is thick.
    tips: &[
        (0.0, 0.0),
        (1.5, 88.0 * TIGER_LEAP - 20.0),
        (3.5, 160.0 * TIGER_LEAP - 20.0),
        (5.5, 242.0 * TIGER_LEAP - 20.0),
        (7.5, 306.0 * TIGER_LEAP - 20.0),
        (9.5, 354.0 * TIGER_LEAP - 20.0),
    ],
    length: 60.0,
};

/// The frame of 511/932.c3 Bloody Scythe starts at: its blade then goes round once, from behind
/// its hero over the front.
pub const WHIRL_SKIP: f32 = 7.0;
/// How long the blade cuts.
const WHIRL_MS: f64 = 9.0 * BLADE_FRAME_MS;
/// Which way the blade is each frame from there, in degrees off the aim.
const WHIRL: [f32; 10] = [
    -137.0, -194.0, -247.0, -300.0, -351.0, -396.0, -430.0, -455.0, -477.0, -499.0,
];
/// How far from its hero the blade goes round, in cells.
pub const WHIRL_REACH: i32 = 5;

/// Where the tip of Bloody Scythe's blade is `age` ms on, off its hero.
pub fn whirl_tip(toward: f32, age: f64) -> Vec2 {
    let frame = (age / BLADE_FRAME_MS).clamp(0.0, 9.0) as f32;
    let i = (frame as usize).min(WHIRL.len() - 2);
    let way = WHIRL[i] + (WHIRL[i + 1] - WHIRL[i]) * (frame - i as f32);
    Vec2::from_angle(toward + way.to_radians()) * WHIRL_REACH as f32 * CELL
}

/// How far out Mortal Drag's hook is `age` ms on, if it goes `reach`: 511/933.c3 winds up from
/// frame 8 to 11, then throws.
pub fn hook_tip(reach: f32, age: f64) -> f32 {
    const WIND_UP: [f32; 4] = [0.5 * CELL, 1.8 * CELL, 2.8 * CELL, 3.7 * CELL];
    let frame = (age / BLADE_FRAME_MS).max(0.0) as f32;
    let i = frame as usize;
    if i + 1 < WIND_UP.len() {
        return WIND_UP[i] + (WIND_UP[i + 1] - WIND_UP[i]) * (frame - i as f32);
    }
    let thrown = 3.0;
    let out = (DRAG_OUT_MS / BLADE_FRAME_MS) as f32;
    let t = ((frame - thrown) / (out - thrown)).min(1.0);
    WIND_UP[3] + (reach - WIND_UP[3]) * t
}

/// Where what Mortal Drag swings from `from` to `to`, both off its hero, is at `t` of its way:
/// round its hero, over the side the scythe goes.
pub fn swing(from: Vec2, to: Vec2, t: f32) -> Vec2 {
    if from.length() < 1.0 || to.length() < 1.0 {
        return from.lerp(to, t);
    }
    let mut turn = from.angle_to(to);
    // Straight behind is as far either way.
    if turn < -2.6 {
        turn += std::f32::consts::TAU;
    }
    let t = t * t * (3.0 - 2.0 * t);
    let far = from.length() + (to.length() - from.length()) * t;
    Vec2::from_angle(turn * t).rotate(from.normalize()) * far
}

/// Dragon Whirl lands as its light, `zhtx_attack`, starts to turn, and turns with it. Until then
/// it lunges, its blades close.
pub const SPIN_LAND_MS: f64 = 10.0 * BLADE_FRAME_MS;
pub const SPIN_TURN_MS: f64 = 7.0 * BLADE_FRAME_MS;
const SPIN_TURNS: f64 = 4.0;
const LUNGE: f32 = TEMPEST_WIDTH * CELL;
pub const SPIN_MS: f64 = SPIN_LAND_MS + SPIN_TURNS * SPIN_TURN_MS;

/// How long Dragon Whirl's hero takes to be in full spin, and to come out of it, and when it begins.
const SPIN_UP_MS: f64 = 130.0;
const SPIN_FROM_MS: f64 = SPIN_LAND_MS - SPIN_UP_MS;

/// How far Dragon Whirl's hero has turned `age` ms on, in turns; none while it still lunges.
pub fn spun(age: f64) -> Option<f32> {
    let (since, left) = (age - SPIN_FROM_MS, SPIN_MS - age);
    let ramp = |ms: f64| ms * ms / (2.0 * SPIN_UP_MS);
    let ms = if since < SPIN_UP_MS {
        ramp(since)
    } else if left > SPIN_UP_MS {
        since - SPIN_UP_MS / 2.0
    } else {
        SPIN_TURNS * SPIN_TURN_MS - ramp(left)
    };
    (since >= 0.0).then_some((ms / SPIN_TURN_MS) as f32)
}

/// Where Fatal Cross's swords are `age` ms after they leave, off where they were thrown: `end`
/// is as far as they go.
pub fn cross_at(end: Vec2, home: Vec2, age: f64) -> Vec2 {
    let t = (age / cross_leg_ms(end.length())) as f32;
    if t < 1.0 {
        end * t.max(0.0)
    } else {
        end.lerp(home, (t - 1.0).min(1.0))
    }
}

fn cross_leg_ms(reach: f32) -> f64 {
    f64::from(reach) / CROSS_PIXELS_PER_MS
}

/// How far out the middle of Fatal Spin's wheel is, and how far from there its blades are seen to
/// cut, in pixels on the ground: each frame from `WHEEL_FROM`, till it stays (`ninjapassive`).
const WHEEL: [(f32, f32); 3] = [(126.0, 110.0), (204.0, 130.0), (290.0, 150.0)];
const WHEEL_FROM: usize = 4;
/// It fades from frame 21.
const WHEEL_MS: f64 = 22.0 * BLADE_FRAME_MS;

/// What a wheel thrown from `from` at one on `at` is aimed at: some way if both are on one point.
pub fn wheel_aim(from: Vec2, at: Vec2) -> Vec2 {
    if at == from { from + Vec2::X } else { at }
}

/// The blades of a skill of `sort` that goes `distance` cells and strikes `range` around.
pub fn blades(sort: u32, distance: i32, range: i32) -> Option<Blades> {
    match sort {
        WAVE => Some(Blades::Thrown(&KNIVES)),
        VORTEX => Some(Blades::Thrown(&SHURIKENS)),
        RADIANT_PALM => Some(Blades::Thrown(&TIGER)),
        REAP => Some(Blades::Whirl),
        MORTAL_DRAG => Some(Blades::Hook(distance as f32 * CELL - BLADE_THICK)),
        DRAGON_WHIRL => Some(Blades::Spin(range as f32 * CELL)),
        CROSS => Some(Blades::Cross {
            reach: cross_reach(distance) as f32 * CELL,
            width: range as f32 * CELL,
            home: Vec2::ZERO,
        }),
        SPIN => Some(Blades::Wheel),
        _ => None,
    }
}

/// The lanes Blistering Wave's knives cut: each one's way off the aim in radians, how far its tip
/// goes and how far to either side it cuts, in cells.
pub fn knife_lanes() -> impl Iterator<Item = (f32, f32, f32)> {
    let far = KNIVES.tip(KNIVES.life()) / CELL;
    (KNIVES.ways.iter()).map(move |way| (way.0.to_radians(), far, BLADE_THICK / CELL))
}

impl Blades {
    /// How long until the last is gone.
    pub fn ms(&self) -> f64 {
        match self {
            Self::Thrown(throw) => throw.ms(),
            Self::Whirl => WHIRL_MS,
            Self::Hook(_) => DRAG_OUT_MS,
            Self::Spin(_) => SPIN_MS,
            Self::Cross { reach, .. } => 2.0 * cross_leg_ms(*reach),
            Self::Wheel => WHEEL_MS,
        }
    }

    /// When the part `age` is in began: each touches anew.
    pub fn part(&self, age: f64) -> f64 {
        match self {
            Self::Spin(_) if age >= SPIN_LAND_MS => {
                SPIN_LAND_MS + ((age - SPIN_LAND_MS) / SPIN_TURN_MS).floor() * SPIN_TURN_MS
            }
            Self::Cross { reach, .. } if age >= cross_leg_ms(*reach) => cross_leg_ms(*reach),
            _ => 0.0,
        }
    }

    /// Those that come back do to `off`, from where they were thrown.
    pub fn back_to(mut self, off: Vec2) -> Self {
        if let Self::Cross { home, .. } = &mut self {
            *home = off;
        }
        self
    }

    /// Whether they stay in their hero's hand, and so go where it goes.
    pub fn held(&self) -> bool {
        !matches!(self, Self::Thrown(_) | Self::Cross { .. } | Self::Wheel)
    }

    /// The most they hit.
    pub fn most(&self) -> usize {
        if matches!(self, Self::Hook(_)) {
            1
        } else {
            crate::geo::MOST
        }
    }

    /// Whether one touches a role `off` pixels away, from `after` to `until` ms into a throw
    /// `toward` so many radians. They leave the thrower's middle.
    pub fn touch(&self, toward: f32, off: Vec2, after: f64, until: f64) -> bool {
        match *self {
            Self::Thrown(throw) => throw.touch(toward, off, after, until),
            Self::Whirl => {
                let (after, until) = (after.max(0.0), until.min(WHIRL_MS));
                let max_r = WHIRL_REACH as f32 * CELL + BODY;
                if until < after || off.length_squared() > max_r * max_r {
                    return false;
                }
                // Fine enough that the tip moves less than a body between two.
                let steps = ((until - after) / 2.0).ceil().max(1.0);
                (0..=steps as u32).any(|k| {
                    let age = after + (until - after) * f64::from(k) / steps;
                    near(off, whirl_tip(toward, age), BODY)
                })
            }
            Self::Hook(reach) => {
                let tip = hook_tip(reach, until.min(DRAG_OUT_MS));
                let max_r = tip + BLADE_TOUCH;
                after <= DRAG_OUT_MS
                    && off.length_squared() <= max_r * max_r
                    && near(off, Vec2::from_angle(toward) * tip, BLADE_TOUCH)
            }
            Self::Spin(reach) => {
                let reach = if after < SPIN_LAND_MS { LUNGE } else { reach };
                let r = reach + BODY;
                after < SPIN_MS && off.length_squared() <= r * r
            }
            Self::Cross { reach, width, home } => {
                let end = Vec2::from_angle(toward) * reach;
                let turn = cross_leg_ms(reach).clamp(after, until.max(after));
                let [a, b, c] = [after, turn, until].map(|age| cross_at(end, home, age));
                until >= 0.0
                    && after < self.ms()
                    && (near(off - a, b - a, width) || near(off - b, c - b, width))
            }
            Self::Wheel => {
                let frame = (until.max(0.0) / BLADE_FRAME_MS) as usize;
                frame.checked_sub(WHEEL_FROM).is_some_and(|i| {
                    let (far, reach) = WHEEL[i.min(WHEEL.len() - 1)];
                    let middle = Vec2::from_angle(toward) * far;
                    after < WHEEL_MS && off.distance(middle) <= reach + BODY
                })
            }
        }
    }
}

/// Whether `off` is within `reach` of the way from nothing to `tip`.
fn near(off: Vec2, tip: Vec2, reach: f32) -> bool {
    let t = (off.dot(tip) / tip.length_squared().max(1e-6)).clamp(0.0, 1.0);
    off.distance_squared(tip * t) <= reach * reach
}

impl Throw {
    fn ms(&self) -> f64 {
        let last = self.ways.iter().map(|w| w.1).fold(0.0, f32::max);
        f64::from(last + self.life()) * BLADE_FRAME_MS
    }

    fn life(&self) -> f32 {
        self.tips[self.tips.len() - 1].0
    }

    fn tip(&self, frame: f32) -> f32 {
        for [(start, near), (end, far)] in self.tips.array_windows() {
            if frame <= *end {
                return near + (far - near) * (frame - start) / (end - start);
            }
        }
        self.tips[self.tips.len() - 1].1
    }

    fn touch(&self, toward: f32, off: Vec2, after: f64, until: f64) -> bool {
        let [after, until] = [after, until].map(|ms| (ms / BLADE_FRAME_MS) as f32);
        if until < 0.0 {
            return false;
        }
        let far = self.tip(until) + BLADE_TOUCH;
        if off.length_squared() > far * far {
            return false;
        }
        let touch_sq = BLADE_TOUCH * BLADE_TOUCH;
        self.ways.iter().any(|&(way, leaves)| {
            let (after, until) = (after - leaves, until - leaves);
            if until < 0.0 || after > self.life() {
                return false;
            }
            let back = if after <= 0.0 {
                0.0
            } else {
                (self.tip(after) - self.length).max(0.0)
            };
            let dir = Vec2::from_angle(toward + way.to_radians());
            let along = off.dot(dir).clamp(back, self.tip(until));
            off.distance_squared(dir * along) <= touch_sq
        })
    }
}

/// Which way hero `by`'s Shuriken Vortex turns its throw number `throw`, in radians: any way at
/// all, but the same for all who see it.
pub fn vortex_turn(by: u32, throw: u32) -> f32 {
    let mut z = (u64::from(by) << 32 | u64::from(throw)).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32 * std::f32::consts::TAU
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

/// The skill a hero learns to cast `id`: they share its level and cooldown.
pub fn base(id: u32) -> u32 {
    match id {
        SUPER_TWOFOLD => TWOFOLD,
        SUPER_WHIRL => WHIRL_ID,
        id => id,
    }
}

/// Gives those who know SuperCyclone its three skills, at its level, and takes them from others.
pub fn lend(skills: &mut Vec<(u32, usize)>) {
    skills.retain(|(id, _)| !CROSS_SABERS.contains(id));
    if let Some(&(_, level)) = skills.iter().find(|&&(id, _)| id == SUPER_CYCLONE) {
        skills.extend(CROSS_SABERS.map(|id| (id, level)));
    }
}

/// Whether skill `id` can be cast only while SuperCyclone lasts.
pub fn lent(id: u32) -> bool {
    CROSS_SABERS.contains(&id)
}

/// The ultimates' one wait, among the skills' own by magic type and the potions' 1 and 2.
const ULTIMATE: u32 = 3;

/// What skill `id` waits under: the ultimates, all on R, wait together, so that a hero with two
/// has to choose.
pub fn wait(id: u32) -> u32 {
    const R: Option<usize> = Some(3);
    match base(id) {
        id if data::get().skill_of(id).is_some_and(|s| s.key == R) => ULTIMATE,
        id => id,
    }
}

/// What skill `id` becomes during an ultimate.
pub fn form(id: u32, epic: Option<u32>) -> u32 {
    match base(id) {
        TWOFOLD if epic == Some(616) => SUPER_TWOFOLD,
        WHIRL_ID if epic == Some(614) => SUPER_WHIRL,
        id => id,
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
        return right == left && (right == Some(616) || weapon == 601616 && right == Some(601));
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

/// How far EagleEye reaches with the weapons in `hands`: full range with a pistol, else 2 paces.
pub fn eagle_reach(hands: impl IntoIterator<Item = u32>, pistol_reach: i32) -> i32 {
    if held(crate::gear::PISTOL, hands) {
        pistol_reach
    } else {
        EAGLE_THRUST_PACES
    }
}

/// Whether EagleEye thrusts with a rapier instead of shooting a pistol.
pub fn eagle_thrust(
    hands: impl IntoIterator<Item = u32>,
    origin: Vec2,
    target: Vec2,
    keg: bool,
    flying: bool,
) -> bool {
    let (mut rapier, mut pistol) = (false, false);
    for id in hands {
        rapier |= id / 1000 == crate::gear::RAPIER;
        pistol |= id / 1000 == crate::gear::PISTOL;
    }
    rapier
        && (!pistol || (!keg && !flying && crate::geo::within(target, origin, EAGLE_THRUST_PACES)))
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
    if a == 0.0 {
        return (target / (15.0 * v)).sqrt().min(20.0) * 1000.0;
    }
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

pub const BLADE_FLURRY: u32 = 11610;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faster_swings_keep_their_damage_rate_at_the_floor() {
        for (speed, haste, old, gap) in [
            (1.0, false, 800.0, 1000.0),
            (1.0, true, 520.0, 700.0),
            (0.5, false, 400.0, 600.0),
            (0.5, true, 260.0, 600.0),
        ] {
            let (ms, scale) = swing_timing(speed, haste);
            assert_eq!(ms, gap);
            assert!((scale * old - ms).abs() < 0.001);
        }
    }

    #[test]
    fn flight_ms_and_flurry_front_are_monotonic_and_accurate() {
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
        let mut prev_f = -1.0f32;
        for age in (0..=3000).step_by(25) {
            let f = flurry_front(age as f64);
            assert!(f >= prev_f && f <= FLURRY_RADIUS);
            prev_f = f;
        }
        for level in 0..=20 {
            let s3 = dance_share(level, 3);
            let s2 = dance_share(level, 2);
            let s1 = dance_share(level, 1);
            assert!(s3 <= s2 && s2 <= s1);
        }
    }

    #[test]
    fn blades_touch_only_what_they_pass_and_as_they_do() {
        let knives = blades(WAVE, 0, 0).unwrap();
        let at = |cells: f32, degrees: f32| {
            Vec2::from_angle(1.0 + degrees.to_radians()) * cells * 32.0 * 2f32.sqrt()
        };
        let ever = |off| knives.touch(1.0, off, 0.0, knives.ms());
        assert!(ever(at(1.0, 0.0)) && ever(at(23.0, 0.0)) && ever(at(20.0, 36.0)));
        assert!(!ever(at(25.0, 0.0)) && !ever(at(3.0, 180.0)) && !ever(at(20.0, 6.0)));
        assert!(!knives.touch(1.0, at(15.0, 0.0), 0.0, 300.0));
        assert!(knives.touch(1.0, at(15.0, 0.0), 300.0, 600.0));
        assert!(!knives.touch(1.0, at(5.0, 0.0), 500.0, 600.0));

        let shurikens = blades(VORTEX, 0, 0).unwrap();
        let throws = |cells: f32| {
            let touched =
                |k: &u32| shurikens.touch(vortex_turn(7, *k), at(cells, 0.0), 0.0, shurikens.ms());
            (0..200).filter(touched).count()
        };
        assert_eq!((throws(1.0), throws(21.0)), (200, 0));
        assert!((40..160).contains(&throws(12.0)));
    }

    #[test]
    fn a_scythe_cuts_as_its_blade_comes_and_what_it_dragged_behind() {
        let at =
            |cells: f32, degrees: f32| Vec2::from_angle(1.0 + degrees.to_radians()) * cells * CELL;
        let whirl = blades(REAP, 0, 0).unwrap();
        let ever = |off| whirl.touch(1.0, off, 0.0, whirl.ms());
        assert!(ever(at(5.4, 0.0)) && ever(at(5.4, 90.0)) && !ever(at(5.6, 0.0)));
        assert!(ever(at(5.4, -110.0)) && ever(at(5.4, 180.0)));
        assert!(!whirl.touch(1.0, at(5.0, 0.0), 0.0, 90.0));
        assert!(whirl.touch(1.0, at(5.0, 0.0), 90.0, 150.0));
        // What Mortal Drag left behind, whether its hero turned to it or not.
        assert!(ever(at(DRAG_PACES as f32, 180.0)) && ever(at(DRAG_PACES as f32, 0.0)));

        let hook = blades(MORTAL_DRAG, 7, 0).unwrap();
        assert!(!hook.touch(1.0, at(7.0, 0.0), 0.0, 200.0));
        assert!(hook.touch(1.0, at(7.0, 0.0), 200.0, hook.ms()));
        assert!(!hook.touch(1.0, at(8.0, 0.0), 0.0, hook.ms()));
    }

    #[test]
    fn a_cross_cuts_out_and_back_and_a_spin_at_each_turn() {
        let at = |cells: f32| Vec2::from_angle(1.0) * cells * CELL;
        let cross = blades(CROSS, 32, 2).unwrap().back_to(at(-4.0));
        let leg = cross.part(cross.ms());
        assert_eq!((cross.part(leg - 1.0), leg * 2.0), (0.0, cross.ms()));
        assert!(cross.touch(1.0, at(8.0), 0.0, leg) && cross.touch(1.0, at(8.0), leg, leg * 2.0));
        assert!(!cross.touch(1.0, at(8.0), 0.0, 100.0) && !cross.touch(1.0, at(19.0), 0.0, 2e3));
        // It comes back to its hero, wherever that went.
        assert!(!cross.touch(1.0, at(-4.0), 0.0, leg));
        assert!(cross.touch(1.0, at(-4.0), leg, cross.ms()));

        let spin = blades(DRAGON_WHIRL, 12, 3).unwrap();
        let parts: std::collections::BTreeSet<_> = (0..SPIN_MS as u32)
            .map(|ms| spin.part(f64::from(ms)) as u32)
            .collect();
        assert_eq!(parts.len(), 5);
        assert!(spin.touch(0.0, at(2.2), 0.0, 33.0) && !spin.touch(0.0, at(2.5), 0.0, 33.0));
        assert!(spin.touch(0.0, at(3.4), 330.0, 363.0) && !spin.touch(0.0, at(3.6), 330.0, 363.0));
        assert_eq!((spun(100.0), spun(SPIN_MS)), (None, Some(4.0)));
    }

    #[test]
    fn some_weapon_casts_each_keys_spell() {
        let mut kinds: Vec<u32> = data::get()
            .all_items()
            .map(|i| i.id / 1000)
            .filter(|kind| (400..1000).contains(kind))
            .collect();
        kinds.sort();
        kinds.dedup();
        for (id, s) in &data::get().skills {
            assert!(
                s.key.is_none()
                    || kinds
                        .iter()
                        .any(|a| kinds.iter().any(|b| held(s.weapon, [a * 1000, b * 1000]))),
                "nothing casts {id:?}"
            );
        }
    }
}
