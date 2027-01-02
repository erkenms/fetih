use std::collections::VecDeque;
use std::f32::consts::{PI, SQRT_2};

use data::Item;
use glam::{IVec2, Vec2};

use crate::monster::Rng;
use crate::notice::{Ease, Notice, Seen, Spring};
use crate::role::{self, Model, Pose, ROLE_SCALE, RoleDb, UpperPose, facing, turn};
use crate::skill::Skill;
use crate::world::{self, Body, GAP, JUMP_RANGE, Pass, World, cells_between};
use rules::geo::cell;
use rules::stroke::Stroke;

/// How long before and after it passes a gate's front a jumper fades.
const GATE_MS: f32 = 180.0;
pub const STAND: u32 = 100;
/// `CRole::WalkSwitchFoot`: each step changes foot, left (110) then right (111).
const WALK: [u32; 2] = [110, 111];
const RUN: [u32; 2] = [120, 121];
pub const JUMP: u32 = 130;
/// `CRole::Charge`: a mounted dash, looped while the charge is held.
const CHARGE: u32 = 713;
pub const PICK: u32 = 280;
const SPIN: u32 = 912;
/// The ninja's low lunge, Shadow Step's: the frame it sets off in, and the ms each lasts.
pub const SHADOW_DASH: u32 = 913;
const DASH_FROM: f32 = 2.0;
const DASH_FRAME_MS: f32 = 18.0;
/// The part of the wide swing 403 that Dragon Whirl lunges in.
const LUNGE: (f32, f32) = (0.42, 0.68);
const HURT: u32 = 320;
/// `CRole::DieNormal`: falls (330), then lies (331).
const DIE: u32 = 330;
const LIE: u32 = 331;
/// `CHero::ProcessReborn`: the body lies 3 s before it's a ghost.
pub use rules::hero::{GHOST_MS, SIT};
pub const BATTLE_STAND: u32 = 300;
/// CRole::TakeOff and Landing set the offset goal to 100 and 0 respectively.
const FLY_HEIGHT: f32 = rules::geo::FLIGHT as f32;
const HOVER: u32 = 501;
const TAKE_OFF: u32 = 540;
const LAND: u32 = 530;
/// What a hero does first in the game.
pub const FIRST_MOVES: [u32; 7] = [STAND, WALK[0], WALK[1], RUN[0], RUN[1], JUMP, BATTLE_STAND];
const STAND_MS: f32 = 66.0;
const PICK_FRAME_MS: f32 = 33.0;
/// The frame of `PICK` with the hand on the ground, and how soon a snare gets there.
const STOOP: (f32, f32) = (7.0, 160.0);
const ATTACK_FRAME_MS: f32 = 33.0;
/// The frame a bow looses on.
const DRAW_FRAME: f32 = 24.0;
const BATTLE_MS: f64 = 10_000.0;
/// Ground cells one walk or run clip covers: Conquer's step left, right, up or down the
/// screen, which crossed a cell corner to corner.
pub const CELLS_PER_CLIP: f32 = SQRT_2;
/// The shortest walk (in cells) to a held or clicked point, and another player's hero's.
const NUDGE: f32 = 0.25;
const REMOTE_NUDGE: f32 = 0.02;
/// How fast the model turns to where it's heading, in degrees a millisecond: a half turn
/// takes 120 ms, quick enough to feel instant without popping.
pub const TURN_DEG_MS: f32 = 1.5;
/// Pressing into a monster this long (ms), it gives up the way it was going; pressing into
/// heroes or NPCs with no way round, it passes through them after `PHASE_MS`.
const STOP_MS: f64 = 200.0;
const PHASE_MS: f64 = 450.0;
/// Stopped short, it tries the same goal again after this long (ms).
const RETRY_MS: f64 = 300.0;
/// Someone come into the way ahead, it plans again at most this often (ms).
const LOOK_MS: f64 = 150.0;
/// Standing this deep in another role (cells) this long (ms), it steps off.
const STACKED: f32 = 0.6;
const STACKED_MS: f64 = 300.0;
/// Another player's hero walks at its own pace only while it is this many cells or fewer
/// behind where the server last saw it; further back, each cell more speeds it up by `CATCH_UP`
/// of its pace, up to `CATCH_UP_MAX` times: a hero quicker than ours (the tree, haste) keeps up
/// rather than falling further behind until it jumps there.
const BEHIND: f32 = 1.5;
const CATCH_UP: f32 = 0.5;
const CATCH_UP_MAX: f32 = 2.5;
/// Another player's hero that reaches its last cell keeps its stride this long (ms) for the next
/// step to come in, rather than stopping and setting off again on each cell.
const STRIDE_HOLD_MS: f64 = 120.0;
/// On the move, a change of pace (walk and run, gallop and charge, haste coming or going) eases
/// in with this time constant (ms) rather than at once; setting off from still is at once.
const PACE_EASE_MS: f32 = 80.0;

/// How quickly a body comes back to its feet when a lunge is cut short.
const LEAN_BACK_MS: f32 = 90.0;
/// How long the body takes to come up to its pace and to lose it, and how far behind where the
/// hero is that leaves it at most, in pixels.
const HEAVE_MS: f32 = 80.0;
const HEAVE: f32 = 16.0;
/// How long its last step takes.
const LAST_STEP_MS: f32 = 420.0;
/// A way this short from where it stands is a step, not a run, and the body comes along in it.
const STEP: f32 = 1.6;
const STEP_HEAVE_MS: f32 = 110.0;
const STEP_HEAVE: f32 = 48.0;
/// Setting off, the chest and arms come into the run after the legs, in this long.
const LATE_MS: f32 = 330.0;
/// On foot the body comes round to its way in about this long, after the head.
const ROUND_MS: f32 = 70.0;
/// Turned at once, for a blow or a jump, it shows so after about this long.
const VEER_MS: f32 = 30.0;
/// It stands only after so long without getting on, not at each touch.
const BARRED_MS: f32 = 120.0;
/// How near a corner of its way the head turns to what is behind it, in cells.
const CORNER: f32 = 1.0;

/// What the roles round it did to a step.
#[derive(Clone, Copy, PartialEq)]
enum Bump {
    Clear,
    Slid,
    Stuck,
}

#[derive(PartialEq)]
pub(crate) struct Movement {
    pub walk: f32,
    pub run: f32,
    pub run_bonus: f32,
    pub ride_walk: f32,
    pub ride_run: f32,
    pub steed: Option<f32>,
    pub charge: f32,
    pub frame_ms: f32,
    pub jump_ms: f32,
}

impl Default for Movement {
    fn default() -> Self {
        Self {
            walk: 3.0,
            run: 2.4,
            run_bonus: 1.0,
            ride_walk: 1.2 * CELLS_PER_CLIP,
            ride_run: 2.4,
            steed: None,
            charge: rules::gear::CHARGE_PACE,
            frame_ms: 30.0,
            jump_ms: 33.0,
        }
    }
}

enum Act {
    Stand {
        since: f64,
    },
    /// Accumulate frames so a change in cadence never retimes the part already played.
    Move {
        frame: f32,
        action: u32,
    },
    Jump {
        action: u32,
        landing: Option<u32>,
        origin: Vec2,
        /// In cells, as a dash's.
        to: Vec2,
        start: f64,
        ms: f32,
        frame_ms: f32,
        /// Bridge heights at take-off, landing and the top of the arc.
        heights: [f32; 3],
        /// Whom it is swung round.
        round: Option<Vec2>,
    },
    Pick {
        start: f64,
        ms: f32,
    },
    Gesture {
        action: u32,
        since: f64,
        frames: u32,
    },
    /// Holds the hero for `hold` ms; what's left of `ms` is for show, and any order ends it.
    Attack {
        action: u32,
        start: f64,
        ms: f32,
        hold: f32,
        pace: Pace,
        lunge: Lunge,
    },
    Dash {
        action: u32,
        origin: Vec2,
        to: Vec2,
        /// Where it leaps from and onto, over what stands between.
        leap: Option<(Vec2, Vec2)>,
        /// How far over the ground it sets off from.
        above: f32,
        start: f64,
        ms: f32,
        frame_ms: f32,
        /// Ongoing mount stride `(action, start_frame, step_ms)` kept unbroken across the dash.
        mount_stride: Option<(u32, f32, f32)>,
    },
    /// Fell at `since`, and lies there.
    Dead {
        since: f64,
    },
}

impl Default for Act {
    fn default() -> Self {
        Self::Stand { since: 0.0 }
    }
}

impl Act {
    /// A motion at its own pace for `ms`, holding the hero for `hold` of it.
    fn motion(action: u32, start: f64, ms: f32, hold: f32) -> Self {
        Self::Attack {
            action,
            start,
            ms,
            hold,
            pace: Pace::PLAIN,
            lunge: Lunge::default(),
        }
    }
}

/// How a blow gets to its foe where its clip alone would fall short or go too far.
#[derive(Clone, Copy, Default)]
struct Lunge {
    /// Where the body was drawn off its feet as it began, and where it is as the blow lands.
    from: Vec2,
    to: Vec2,
}

/// A scythe's chain drawn out by a blow.
#[derive(Clone, Copy)]
struct Chain {
    /// Where to, off its hero on the ground.
    at: Vec2,
    start: f64,
    /// When it touches, and on which clip and frame.
    touch: f32,
    on: (u32, f32),
}

/// A clip going over into the next.
#[derive(Clone, Copy)]
struct Fade {
    action: u32,
    frame: f32,
    start: f64,
    ms: f32,
    /// The frame the next was on as it began.
    onto: f32,
    /// Over how long the chest and arms go over, if later.
    late: f32,
    /// Where the hero showed as it began.
    at: Vec2,
    /// How low the hero was as it began.
    low: f32,
}

impl Fade {
    fn weight(&self, now: f64) -> f32 {
        role::fade_weight((now - self.start) as f32, self.ms)
    }
}

/// A jump the hero broke off, for its shadow to finish.
#[derive(Clone, Copy)]
pub struct Leap {
    start: f64,
    ms: f32,
    frame_ms: f32,
    /// At take-off and at the top.
    heights: [f32; 2],
    /// When it broke off.
    cut: f64,
}

impl Leap {
    /// How long the last of the jump takes to go over into the stand.
    const SETTLE_MS: f32 = 240.0;

    /// `pose`, how the hero was as it broke off, `age` ms later: through the rest of the jump,
    /// straight down.
    pub fn pose(&self, pose: &Pose, age: f64) -> Pose {
        let share = |at: f64| (((at - self.start) as f32) / self.ms).clamp(0.0, 1.0);
        let (from, t) = (share(self.cut), share(self.cut + age));
        let [start, top] = self.heights;
        let high = |t| world::arc([start, pose.ground, top], t);
        let off = (pose.lift - high(from)) * (1.0 - t) / (1.0 - from).max(1e-3);
        let since = (self.cut + age - self.start) as f32;
        let whole = Pose {
            lift: (high(t) + off).max(pose.ground),
            fade: None,
            mount_blend: None,
            began: None,
            onto: None,
            late: 0.0,
            ..*pose
        };
        if t < 1.0 {
            return Pose {
                action: JUMP,
                frame: since / self.frame_ms,
                ..whole
            };
        }
        let left = role::fade_weight(since - self.ms, Self::SETTLE_MS);
        let fade = (left > 0.0).then_some((JUMP, self.ms / self.frame_ms - 1.0, left));
        Pose {
            fade,
            mount_blend: fade,
            ..whole
        }
    }
}

/// A cast drawn over the hero's way.
#[derive(Clone, Copy)]
struct Overlay {
    action: u32,
    start: f64,
    ms: f32,
    pace: Pace,
    /// Which way it is aimed, as a facing.
    aim: f32,
}

/// The most a frame of a swing takes once it has struck: slower, it looks like slow motion.
const SLOWEST_MS: f32 = 45.0;

/// Three blows in a row, under way.
struct Combo {
    /// The clip of the one that shows, and when it lands.
    action: u32,
    hit: f64,
    /// When the rest land, the last first.
    lands: Vec<f64>,
    /// When they let the hero go, and when its next swing is due.
    free: f64,
    next: f64,
    /// How many cells away the foe is.
    far: f32,
}

/// How a clip is played: to frame `strike` in `ms`, then a frame each `after` ms.
#[derive(Clone, Copy)]
struct Pace {
    /// Earlier (ms, frame) pairs. A blow winds up, touches, reaches full extension,
    /// then advances one more frame before releasing the hero.
    first: [(f32, f32); 4],
    strike: f32,
    ms: f32,
    after: f32,
    /// When a blow touches.
    touch: f32,
}

impl Pace {
    const PLAIN: Self = Self {
        first: [(0.0, 0.0); 4],
        strike: 0.0,
        ms: 0.0,
        after: ATTACK_FRAME_MS,
        touch: 0.0,
    };

    fn fade_ms(self) -> f32 {
        (self.first[1].0 * 0.9).clamp(role::FADE_INTO_ACTION_MS, 200.0)
    }

    fn frame(self, age: f32) -> f32 {
        // Enter a swing halfway through the overlap and accelerate to its own pace.
        let fade = self.fade_ms();
        let age = if self.touch > 0.0 && self.first[1].0 > 0.0 && age < fade {
            0.5 * (fade + age * age / fade)
        } else {
            age
        };
        let mut knots = [(0.0, self.first[0].1); 5];
        let mut last = 0;
        let mut to = |ms: f32, frame: f32| {
            last += usize::from(ms > knots[last].0 + 0.5);
            knots[last] = (ms.max(knots[last].0), frame.max(knots[last].1));
        };
        for (ms, frame) in self.first {
            to(ms, frame);
        }
        to(self.ms, self.strike);
        let (age, end) = (age.max(0.0), knots[last]);
        if age >= end.0 {
            return end.1 + (age - end.0) / self.after;
        }
        let slope = |i: usize| (knots[i + 1].1 - knots[i].1) / (knots[i + 1].0 - knots[i].0);
        let pace = |i: usize| {
            if i == last {
                return (1.0 / self.after).min(3.0 * slope(i - 1));
            }
            let a = if i == 0 { slope(0) } else { slope(i - 1) };
            let b = slope(i);
            if a + b > 0.0 {
                2.0 * a * b / (a + b)
            } else {
                0.0
            }
        };
        let i = (0..last).rfind(|&i| age >= knots[i].0).unwrap_or(0);
        let (a, b) = (knots[i], knots[i + 1]);
        let (from, to) = (pace(i), pace(i + 1));
        let (ms, t) = (b.0 - a.0, (age - a.0) / (b.0 - a.0));
        let (u, eased) = (1.0 - t, smooth(t));
        a.1 + (b.1 - a.1) * eased + ms * t * u * (from * u - to * t)
    }

    /// How the scythe's two skills play their clips.
    fn scythe(action: u32, mounted: bool) -> Option<Self> {
        use rules::skill::{DRAG_OUT_MS, DRAG_PULL_MS, DRAG_SWING_MS, WHIRL_SKIP};
        match action {
            // In the saddle its blade is two frames ahead.
            WHIRL => Some(Self {
                strike: WHIRL_SKIP - if mounted { 2.0 } else { 0.0 },
                ..Self::PLAIN
            }),
            // It throws until frame 17 and holds the scythe out to 23.
            DRAG => Some(Self {
                first: [
                    (0.0, DRAG_SKIP),
                    (DRAG_OUT_MS as f32, 17.0),
                    (DRAG_PULL_MS as f32, 23.0),
                    (0.0, 0.0),
                ],
                strike: 27.0,
                ms: (DRAG_PULL_MS + DRAG_SWING_MS) as f32,
                ..Self::PLAIN
            }),
            _ => None,
        }
    }
}

/// Bloody Scythe's and Mortal Drag's clips.
const WHIRL: u32 = 932;
const DRAG: u32 = 933;
/// The frame Mortal Drag's clip starts at.
const DRAG_SKIP: f32 = 8.0;
/// How long its scythe takes back from as far out as it goes.
const REEL_MS: f32 = 240.0;

// CRole::Emotion transitions cool, sit and lie down to looping clips.
/// The "Cool" action, which `cool` goes with.
pub const COOL: u32 = 230;

fn gesture_loop(action: u32) -> Option<u32> {
    match action {
        COOL | 231 => Some(231),
        SIT => Some(SIT),
        270 | 271 => Some(271),
        _ => None,
    }
}

/// The motion of lying down, which goes through a squat and a seat; backwards, it gets up.
const LIE_DOWN: u32 = 270;
/// How far through it the hero sits as in `SIT`.
const SEAT: f32 = 0.42;
const SIT_DOWN_MS: f32 = 420.0;
const STAND_UP_MS: f32 = 360.0;
const LIE_DOWN_MS: f64 = 850.0;
/// How long it still shows as it was on the ground, already on its way.
const OFF_THE_GROUND_MS: f32 = 260.0;
const OFF_ITS_BACK_MS: f32 = 360.0;

fn gesture_ms(action: u32, frames: u32) -> f64 {
    match action {
        LIE_DOWN => LIE_DOWN_MS,
        _ => role::gesture_ms(frames),
    }
}

/// On its way down to the ground, or up from it, from 0 standing to 1 lying.
#[derive(Clone, Copy)]
struct Lowering {
    from: f32,
    to: f32,
    start: f64,
    ms: f32,
}

impl Lowering {
    fn new(from: f32, to: f32, start: f64) -> Self {
        Self {
            from,
            to,
            start,
            ms: 300.0 + 350.0 * (to - from).abs(),
        }
    }

    fn at(&self, now: f64) -> Option<f32> {
        let t = (now - self.start) as f32 / self.ms;
        (t < 1.0).then(|| self.from + (self.to - self.from) * smooth(t))
    }
}

pub use rules::hero::{Profession, Stats};

/// How far round `to` is from `from`, in degrees, the short way.
fn off_by(from: f32, to: f32) -> f32 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How a far trip goes: at the hero's own pace, jumping cell to cell, or at a charge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Travel {
    Run,
    Leap,
    Charge,
}

#[derive(Clone, Copy)]
struct MountDrop {
    /// Initial screen offset from the hero's ground position to the horse.
    lead: Vec2,
    start: f64,
    /// Duration of the transition before the saddle settle bounce.
    duration: f32,
    /// Remaining jump time when mounting started.
    jump_rem: f32,
    /// Rider's height above ground when mounting started.
    start_arc: f32,
    /// Where the jump lands.
    landing: Vec2,
    /// How far before the landing the horse's way is open ground, in pixels.
    open: f32,
}

const MOUNT_DROP_MIN_MS: f32 = 240.0;
const MOUNT_DROP_SETTLE_MS: f32 = 200.0;
const MOUNT_DROP_SPEED: f32 = 0.44;
const MOUNT_DROP_MIN_DIST: f32 = 110.0;
const MOUNT_DROP_MAX_DIST: f32 = 220.0;
/// How much of its way the horse takes to fade in where the way opens.
const MOUNT_DROP_FADE_DIST: f32 = 90.0;
const MOUNT_MS: f64 = 580.0;
const RUN_IN: f32 = 315.0;
const STEED_TURN_MS: f32 = 80.0;
const SADDLE_HEIGHT: f32 = 52.0;

struct Vault {
    phase: f32,
    seat: f32,
    height: f32,
    distance: f32,
    jump: f32,
    roll: f32,
}

/// The horse of a vault, on its own way: it runs up to the hero wherever it goes, and away
/// from it straight ahead.
#[derive(Clone, Copy)]
struct Steed {
    at: Vec2,
    facing: f32,
    /// The hero's place, the time and the vault's phase when it last moved.
    hero: Vec2,
    now: f64,
    phase: f32,
}

impl Steed {
    fn follow(&mut self, hero: &Hero, v: &Vault, now: f64) {
        let turn = |from: f32, to: f32| (to - from + 180.0).rem_euclid(360.0) - 180.0;
        if hero.mounted {
            let left = run_in(v.phase) / run_in(self.phase).max(0.001);
            let gap = self.at - hero.pos;
            self.at = hero.pos + gap * left.min(1.0);
            if gap.length() > 30.0 {
                let ease = ((now - self.now) as f32 / STEED_TURN_MS).clamp(0.0, 1.0);
                self.facing += turn(self.facing, facing(-gap)) * ease;
            }
            // Under the rider it comes round to the way they face.
            let was = seat(self.phase);
            let ease = ((v.seat - was) / (1.0 - was).max(0.001)).clamp(0.0, 1.0);
            let ease = if v.seat >= 1.0 { 1.0 } else { ease };
            self.facing += turn(self.facing, hero.facing) * ease;
        } else {
            let gone = (hero.pos - self.hero) * Vec2::new(1.0, 2.0);
            let run = gone.length() + run_in(v.phase) - run_in(self.phase);
            self.at += ahead(self.facing) * run.max(0.0);
        }
        (self.hero, self.now, self.phase) = (hero.pos, now, v.phase);
    }
}

/// How far the horse is from the hero at a phase of the vault.
fn run_in(phase: f32) -> f32 {
    let u = (1.0 - phase / 0.72).max(0.0);
    RUN_IN * u * u * (2.0 - u)
}

fn seat(phase: f32) -> f32 {
    smooth((phase - 0.46) / 0.31)
}

/// The way `facing` degrees point on the ground.
fn ahead(facing: f32) -> Vec2 {
    let rad = facing.to_radians();
    // Inverse of role::facing, in the map’s 2:1 projection.
    Vec2::new(rad.sin(), 0.5 * rad.cos())
}

enum MountAnim {
    Drop(MountDrop),
    Vault {
        start: f64,
        steed: Steed,
        correction: Option<Vault>,
        departing: Option<Box<Model>>,
    },
}

/// How long the vigor bar over the hero stays once the steed is rested, and then takes to fade.
const VIGOR_STAYS_MS: f64 = 2500.0;
const VIGOR_FADES_MS: f64 = 250.0;

#[derive(Default)]
pub struct Hero {
    pub name: String,
    pub profession: Profession,
    /// `Look::body`.
    pub body: u32,
    /// Client `playerface` ID; 0 uses the default for `body`.
    pub face: u16,
    /// Hair style (`color * 100 + style`); 0 uses `rules::hero::HAIR`.
    pub hair: u32,
    /// Of `rules::hero::COUNTRIES`.
    pub flag: Option<String>,
    pub spouse: Option<String>,
    pub level: u32,
    pub hp: u32,
    pub mp: u32,
    pub effects: net::Effects,
    pub infamy: net::Infamy,
    pub pk_mode: net::PkMode,
    pub fly_until: f64,
    /// Whether it flew at its last update.
    pub aloft: bool,
    fly_height: f32,
    fly_from_jump: bool,
    pub flurry_until: f64,
    pub vortex_until: f64,
    /// When it began Dragon Whirl.
    pub whirl: Option<f64>,
    /// When it began the one turn it makes as it takes up a dagger.
    pub twirl: Option<(f64, [Option<u32>; 2])>,
    /// Which way the vortex has it face, in degrees.
    pub spin: Option<f32>,
    pub haste_until: f64,
    pub haste_scale: f32,
    /// What the tree and a slow make of its walking and running speed.
    pub pace: f32,
    pub mounted: bool,
    /// Another player's, which goes where the server says it went.
    pub remote: bool,
    /// When it last went on along its way, and how fast (cells a ms).
    stepped_at: f64,
    speed: f32,
    /// Player asked to dismount while airborne; hold until touchdown.
    pub wait_dismount: bool,
    mount_anim: Option<MountAnim>,
    pub vigor: u32,
    /// Whether its steed is too winded to charge (`gear::winded`), when `vigor` last changed,
    /// the vigor the bar shows, which eases to the vigor there is, and when the hero last meant
    /// to charge.
    pub winded: bool,
    pub vigor_at: f64,
    pub vigor_shown: f32,
    vigor_told_at: f64,
    pub max_vigor: u32,
    pub mount_speed: f32,
    pub(crate) movement: Movement,
    /// Where a skill has the tip of its scythe, off its feet on the ground, and how surely.
    pub tip: Option<(Vec2, f32)>,
    /// The same as Mortal Drag's throw was cut short, and when: it goes back the way it came.
    reeled: Option<(Vec2, f32, f64)>,
    pub exp: u64,
    pub skills: Vec<Skill>,
    pub subclasses: net::Subclasses,
    pub tree: net::Tree,
    pub tower: net::Tower,
    /// When it died; none while it lives.
    pub died: Option<f64>,
    /// Dead and walking as a ghost.
    pub ghost: bool,
    pub cell: IVec2,
    pub pos: Vec2,
    pub run: bool,
    facing: f32,
    /// Where the model is turning to.
    aim: f32,
    act: Act,
    /// How far off its feet a lunge has its body drawn, in world pixels.
    lean: Vec2,
    chain: Option<Chain>,
    /// How far off the foe of its last swing was, in cells, and when its next was due after it.
    swung: (f32, f64),
    combo: Option<Combo>,
    last_attack: Option<(f64, u32)>,
    last_battle: Option<f64>,
    /// A walk order not yet routed: a point, and how many cells short of it will do.
    goal: Option<(Vec2, i32)>,
    /// A minimap order not yet routed: a point, and whether to get there by jumps.
    far: Option<(Vec2, bool)>,
    /// Cells of the way a jumping trip still has to cover.
    hops: VecDeque<Vec2>,
    route: VecDeque<Vec2>,
    /// Where the walk toward the route's next point began, and that point.
    leg: (Vec2, Vec2),
    /// Where another hero was still walking to as it swung: it slides there meanwhile.
    settle: Option<Vec2>,
    /// The cell the last A* search went to, so steering within it doesn't search again.
    searched: Option<(IVec2, i32)>,
    chasing: Option<(Vec2, i32)>,
    /// The roles it walks round, set before each update: none for another player's hero, which
    /// goes where the server says.
    pub bodies: Vec<Body>,
    /// Sets it apart from one it stands on, so the two step off different ways.
    pub seed: u32,
    /// The goal and range it last planned for, to plan again when someone steps in the way.
    planned: Option<(Vec2, i32)>,
    /// Since when it has pressed into roles in its way, and whether all were heroes or NPCs.
    wedged: Option<(f64, bool)>,
    /// The goal it stopped short of, and when it tries again.
    pause: Option<(IVec2, f64)>,
    lowering: Option<Lowering>,
    /// How low it last showed, where it did, and which way it faced.
    was_low: f32,
    stood: (Vec2, f32),
    /// How far its body still is off the way it faces, in degrees.
    veer: f32,
    /// How far it has turned since its fade began.
    turned: f32,
    /// How far it bends forward to keep its balance.
    bend: Spring,
    notice: Option<Notice>,
    noticed: f64,
    /// How far its body is behind where it is, as it sets off and stops.
    lag: Vec2,
    /// On a way of one step, where it stood, and since when.
    step: Option<(Vec2, f64)>,
    /// Since when it has stood, through such a step.
    steady: f64,
    /// Which way it goes next, as a facing.
    next_aim: f32,
    /// How steep its way is, in pixels up a cell.
    climb: f32,
    /// How long it has pressed into others without getting on, in ms.
    barred: f32,
    /// Passing through heroes and NPCs, with no way round them.
    phasing: bool,
    /// When it next looks whether someone has come into its way.
    next_look: f64,
    /// Since when it has stood deep in another role.
    stacked: Option<f64>,
    queued_jump: Option<Vec2>,
    /// The walls this jump goes over.
    passes: Vec<Pass>,
    /// Charges rather than gallops while mounted with vigor.
    charge: bool,
    queued_turn: Option<f32>,
    /// Cast animation drawn over movement without stopping the hero (e.g. BloodyScythe).
    cast_anim: Option<Overlay>,
    /// Its pistol's rounds, for others only guessed from what they do.
    pub cylinder: rules::gear::Cylinder,
    /// How much of its loading it shows.
    loads: f32,
    /// Most recent mounted stride `(action, frame, step_ms, at)` so a dash can carry it on
    /// even after `halt()` drops `Act::Move` earlier in the same frame.
    last_mount_stride: Option<(u32, f32, f32, f64)>,
    foot: usize,
    lift: f32,
    ground: f32,
    last_update: f64,
    /// The clip and frame shown at the last update.
    shown: Option<(u32, f32)>,
    /// The last jump it broke off.
    leap: Option<Leap>,
    /// The clip it left `(action, frame)`, when, and over how long (ms) it fades out.
    fade: Option<Fade>,
}

impl Hero {
    pub fn new(world: &World, cell: IVec2, profession: Profession, level: u32) -> Self {
        let mut hero = Self::unplaced(profession, level);
        hero.blink(world, cell.as_vec2(), 0.0);
        hero
    }

    pub fn unplaced(profession: Profession, level: u32) -> Self {
        let mut hero = Self {
            name: "Hero".into(),
            profession,
            body: 3,
            level,
            haste_scale: 1.0,
            pace: 1.0,
            vigor: rules::gear::BASE_VIGOR,
            vigor_shown: rules::gear::BASE_VIGOR as f32,
            vigor_told_at: f64::NEG_INFINITY,
            max_vigor: rules::gear::BASE_VIGOR,
            mount_speed: 1.0,
            tip: None,
            reeled: None,
            run: true,
            leg: (Vec2::NAN, Vec2::NAN),
            ..Self::default()
        };
        let s = hero.stats([]);
        hero.hp = s.max_hp;
        hero.mp = s.max_mp;
        hero
    }

    pub fn flying(&self, now: f64) -> bool {
        now < self.fly_until
    }

    pub fn already_flying(&mut self) {
        self.fly_until = f64::INFINITY;
        self.aloft = true;
        self.fly_height = FLY_HEIGHT;
        self.lift = self.ground + FLY_HEIGHT;
    }

    pub fn vortex(&self, now: f64) -> bool {
        now < self.vortex_until
    }

    /// How long it has spun in Dragon Whirl, while it does.
    fn whirling(&self, now: f64) -> Option<f64> {
        let age = now - self.whirl?;
        (0.0..rules::skill::SPIN_MS).contains(&age).then_some(age)
    }

    /// How far it is through the turn with which it takes up a dagger.
    fn twirled(&self, now: f64) -> Option<f32> {
        let age = now - self.twirl?.0;
        ((0.0..rules::skill::TWIRL_MS).contains(&age)).then(|| rules::skill::twirled(age))
    }

    /// Whether it spins or is about to, and so can only walk.
    pub fn spinning(&self, now: f64) -> bool {
        self.vortex(now) || self.whirling(now).is_some()
    }

    /// Jump speed multiplier (`CRole::GetFrameInterval`: 2.0x for Cyclone/BladeFlurry, 1.5x
    /// for Oblivion); a steed jumps no faster than its rider.
    fn haste(&self, now: f64) -> f32 {
        if now < self.flurry_until {
            2.0
        } else if now < self.haste_until {
            self.haste_scale.max(1.0)
        } else {
            1.0
        }
    }

    pub fn speed_mult(&self, now: f64) -> f32 {
        if self.dead() {
            return 1.0;
        }
        self.own_speed(now) * self.catch_up()
    }

    /// How much faster another player's hero goes to keep up with where it was last seen.
    fn catch_up(&self) -> f32 {
        if !self.remote {
            return 1.0;
        }
        let left = world::path_cells(self.pos, self.route.iter().copied());
        (1.0 + (left - BEHIND).max(0.0) * CATCH_UP).min(CATCH_UP_MAX)
    }

    /// Haste and the steed bonus do not stack.
    fn own_speed(&self, now: f64) -> f32 {
        if self.mounted && (self.running() || self.charging()) {
            self.haste(now)
                .max(self.movement.steed.unwrap_or(self.mount_speed).max(1.0))
                * self.pace
        } else if !self.mounted && self.running() {
            self.haste(now) * self.pace * self.movement.run_bonus
        } else {
            self.haste(now) * self.pace
        }
    }

    pub fn is_moving(&self) -> bool {
        matches!(
            self.act,
            Act::Move { .. } | Act::Jump { .. } | Act::Dash { .. }
        )
    }

    /// Where it stands, in cells; in the air or in a dash, where it set off.
    pub fn footing(&self, world: &World) -> Vec2 {
        match self.act {
            Act::Jump { origin, .. } | Act::Dash { origin, .. } => world.cell_at(origin),
            _ => world.cell_at(self.pos),
        }
    }

    /// Whether it stays where it is, not on its way anywhere.
    pub fn rests(&self) -> bool {
        !self.is_moving() && self.settle.is_none()
    }

    /// Puts it on `at`, in cells.
    pub fn blink(&mut self, world: &World, at: Vec2, now: f64) {
        self.cell = cell(at);
        self.pos = world.point_at(at);
        let h = world.stacked(self.cell) as f32;
        self.act = Act::Stand { since: now };
        self.cast_anim = None;
        (self.lean, self.lag, self.chain, self.veer) = (Vec2::ZERO, Vec2::ZERO, None, 0.0);
        self.halt();
        self.queued_turn = None;
        self.lift = h + self.fly_height;
        self.ground = h;
        self.last_update = now;
        (self.shown, self.fade, self.lowering, self.step) = (None, None, None, None);
        self.clear_mount_state();
    }

    /// Back at its shadow, where its scythe goes on: round with Bloody Scythe or back with Mortal
    /// Drag, whose throw it takes back.
    pub fn step_back(&mut self, world: &World, at: Vec2, now: f64) {
        let over = self.cast_anim.filter(|c| {
            c.action == WHIRL
                && matches!(self.act, Act::Move { .. })
                && now - c.start < f64::from(c.ms)
        });
        let swing = if let Some(over) = over {
            self.face(over.aim);
            Some(Act::Attack {
                action: WHIRL,
                start: over.start,
                ms: over.ms,
                hold: 0.0,
                pace: over.pace,
                lunge: Lunge::default(),
            })
        } else {
            matches!(self.striking(), Some(WHIRL | DRAG))
                .then(|| std::mem::replace(&mut self.act, Act::Stand { since: now }))
        };
        self.blink(world, at, now);
        let swing = swing.map(|swing| match swing {
            Act::Attack {
                action: DRAG,
                start,
                pace,
                ..
            } if now - start < rules::skill::DRAG_PULL_MS => {
                self.reeled = self.tip.map(|(at, w)| (at, w, now));
                let strike = pace.frame((now - start) as f32);
                let far = ((strike - DRAG_SKIP) / 9.0).clamp(0.1, 1.0);
                let ms = REEL_MS * far;
                Act::Attack {
                    action: DRAG,
                    start: now,
                    ms,
                    hold: 0.0,
                    pace: Pace {
                        strike,
                        after: -ms / (strike - DRAG_SKIP).max(0.1),
                        ..Pace::PLAIN
                    },
                    lunge: Lunge::default(),
                }
            }
            swing => swing,
        });
        if let Some(swing) = swing {
            self.act = swing;
        }
    }

    pub fn teleport(&mut self, world: &World, at: Vec2, now: f64) {
        self.blink(world, at, now);
        self.combo = None;
        self.last_attack = None;
        self.last_battle = None;
        self.tip = None;
    }

    pub fn stats<'a>(&self, worn: impl IntoIterator<Item = &'a Item>) -> Stats {
        rules::hero::stats(
            self.profession,
            self.level,
            worn,
            &self.subclasses,
            &self.tree,
            &self.tower,
        )
    }

    pub fn at_max_level(&self) -> bool {
        self.level >= rules::hero::MAX_LEVEL
    }

    fn next_exp(&self) -> u64 {
        rules::hero::level_exp(self.level)
    }

    /// Experience progress in tenths of a percent (`0..=999`), never reaching 100.0% before
    /// leveling up.
    pub fn exp_tenths(&self) -> u32 {
        let next = u128::from(self.next_exp());
        ((u128::from(self.exp) * 1000) / next).min(999) as u32
    }

    pub fn exp_ratio(&self) -> f32 {
        if self.at_max_level() {
            1.0
        } else {
            (self.exp as f64 / self.next_exp() as f64).clamp(0.0, 1.0) as f32
        }
    }

    pub fn clamp_vitals(&mut self, stats: &Stats) {
        self.hp = self.hp.min(stats.max_hp);
        self.mp = self.mp.min(stats.max_mp);
    }

    pub fn busy(&self) -> bool {
        matches!(self.act, Act::Move { .. }) || self.busy_in_place() || self.ordered()
    }

    /// Whether the hero is held in an action that stops a moving cast (jumping, dashing, attacking).
    pub fn busy_in_place(&self) -> bool {
        match self.act {
            Act::Move { .. } => false,
            Act::Gesture { action, .. } => gesture_loop(action).is_none(),
            _ => self.held(self.last_update),
        }
    }

    /// Plays a cast animation over movement without stopping the hero.
    pub fn cast_overlay(
        &mut self,
        now: f64,
        aim: f32,
        action: u32,
        db: &RoleDb,
        model: &mut Model,
    ) -> f32 {
        self.last_battle = Some(now);
        let frames = model.frames(&db.vfs, db, action) as f32;
        let pace = Pace::scythe(action, self.mounted).unwrap_or(Pace::PLAIN);
        let ms = pace.ms + (frames - pace.strike) * pace.after;
        self.cast_anim = Some(Overlay {
            action,
            start: now,
            ms,
            pace,
            aim,
        });
        ms
    }

    /// Whether what it does won't let it go yet.
    fn held(&self, now: f64) -> bool {
        match self.act {
            Act::Attack { start, hold, .. } => now - start < f64::from(hold),
            Act::Stand { .. } | Act::Gesture { .. } | Act::Pick { .. } => false,
            _ => true,
        }
    }

    /// The motion of the blow or cast it is in.
    pub fn striking(&self) -> Option<u32> {
        match self.act {
            Act::Attack { action, .. } => Some(action),
            _ => None,
        }
    }

    /// Whether it has somewhere to go.
    fn ordered(&self) -> bool {
        self.goal.is_some()
            || self.far.is_some()
            || !self.hops.is_empty()
            || !self.route.is_empty()
            || self.queued_jump.is_some()
    }

    pub fn airborne(&self) -> bool {
        matches!(self.act, Act::Jump { .. })
    }

    pub fn show_mounted(&mut self, on: bool, now: f64, world: &World) {
        if self.mounted == on {
            return;
        }
        let previous = self.vault(now);
        let steed = match self.mount_anim {
            Some(MountAnim::Vault { steed, .. }) => Some(steed),
            _ => None,
        };
        self.clear_mount_state();
        self.mounted = on;
        if on && self.airborne() {
            self.begin_air_mount(now, world);
        } else {
            let phase = previous
                .as_ref()
                .map_or(if on { 0.0 } else { 1.0 }, |v| v.phase);
            let elapsed = if on { phase } else { 1.0 - phase };
            let behind = if on {
                self.ahead() * RUN_IN
            } else {
                Vec2::ZERO
            };
            let steed = steed.unwrap_or(Steed {
                at: self.pos - behind,
                facing: self.facing,
                hero: self.pos,
                now,
                phase,
            });
            self.mount_anim = Some(MountAnim::Vault {
                steed,
                start: now - MOUNT_MS * f64::from(elapsed),
                correction: previous,
                departing: None,
            });
            if let Some((action, frame)) = self.shown.filter(|_| on && elapsed == 0.0) {
                self.fade = Some(Fade {
                    action,
                    frame,
                    start: now,
                    ms: role::FADE_MS,
                    onto: frame,
                    late: 0.0,
                    at: self.stood.0,
                    low: self.was_low,
                });
            }
        }
    }

    // Phase runs from boots on the ground (0) to seated (1), in either direction.
    fn vault(&self, now: f64) -> Option<Vault> {
        let Some(MountAnim::Vault {
            start, correction, ..
        }) = &self.mount_anim
        else {
            return None;
        };
        let t = ((now - *start) / MOUNT_MS).clamp(0.0, 1.0) as f32;
        let s = if self.mounted { t } else { 1.0 - t };
        let seat = seat(s);
        let takeoff = if self.mounted { 0.13 } else { 0.19 };
        let arc = ((s - takeoff) / (0.78 - takeoff)).clamp(0.0, 1.0);
        let clearance = if self.mounted { 124.0 } else { 75.0 };
        let height = SADDLE_HEIGHT * arc + clearance * 4.0 * arc * (1.0 - arc);
        let travel = |phase: f32| {
            let d = run_in(phase);
            if self.mounted { -d } else { d }
        };
        let mut v = Vault {
            phase: s,
            seat,
            height,
            distance: travel(s),
            jump: t,
            roll: if self.mounted {
                0.0
            } else {
                -12.0 * (PI * arc).sin()
            },
        };
        if let Some(from) = correction {
            let at = from.phase;
            let remaining = if self.mounted { 1.0 - at } else { at };
            let weight = 1.0 - smooth((s - at).abs() / remaining.clamp(0.01, 0.30));
            v.distance += (from.distance - travel(at)) * weight;
            v.height += (from.height - v.height) * weight;
            v.jump += (from.jump - v.jump) * weight;
            v.roll += (from.roll - v.roll) * weight;
        }
        Some(v)
    }

    /// Starts the grounded horse arrival transition while the hero is mid-jump.
    fn begin_air_mount(&mut self, now: f64, world: &World) {
        let Act::Jump {
            origin,
            to,
            start,
            ms,
            ..
        } = self.act
        else {
            return;
        };
        let rem = ((start + f64::from(ms)) - now).max(0.0) as f32;
        let duration = rem.max(MOUNT_DROP_MIN_MS);
        let end = world.point_at(to);
        let delta = end - origin;
        let dir = if delta.length_squared() > 1.0 {
            delta.normalize()
        } else {
            self.ahead().normalize()
        };
        let dist = (duration * MOUNT_DROP_SPEED).clamp(MOUNT_DROP_MIN_DIST, MOUNT_DROP_MAX_DIST);
        // Back from the landing to the middle of the last cell it could have come through.
        let back = end - dir * (end.distance(self.pos) + dist);
        let reach = world.reach(false, end, back);
        let open = if reach >= 1.0 {
            f32::INFINITY
        } else {
            let half = 0.5 / world::cells_between(end, back);
            end.distance(back) * (reach - half).max(0.0)
        };
        self.mount_anim = Some(MountAnim::Drop(MountDrop {
            lead: -dir * dist,
            start: now,
            duration,
            jump_rem: rem,
            start_arc: (self.lift - self.ground).max(0.0),
            landing: end,
            open,
        }));
    }

    /// Where the horse arriving under a jump is from the rider's feet, and how much of it shows:
    /// it comes into sight only where its way to the landing is open ground.
    fn arrival(&self, drop: &MountDrop, now: f64) -> (Vec2, f32) {
        let elapsed = (now - drop.start).max(0.0) as f32;
        let inv = 1.0 - (elapsed / drop.duration).clamp(0.0, 1.0);
        let behind = drop.lead * inv * inv * inv;
        if drop.open.is_infinite() {
            return (behind, 1.0);
        }
        let ahead = if self.airborne() && elapsed <= drop.jump_rem {
            drop.landing - self.pos
        } else {
            Vec2::ZERO
        };
        let left = ahead.length() + behind.length();
        let shown = (drop.open.max(MOUNT_DROP_FADE_DIST) - left) / MOUNT_DROP_FADE_DIST;
        let way = drop.lead.normalize_or_zero();
        (ahead + way * left.min(drop.open), shown.clamp(0.0, 1.0))
    }

    fn needs_departing(&self, model: &Model) -> bool {
        matches!(self.mount_anim, Some(MountAnim::Vault { .. }))
            && !self.mounted
            && model.has_mount()
    }

    // Gameplay switches to the on-foot model immediately. Only drawing keeps the saddle.
    pub fn replace_model(&mut self, model: &mut Model, mut next: Model) {
        next.take_over(model);
        if !self.mounted
            && model.has_mount()
            && !next.has_mount()
            && let Some(MountAnim::Vault { departing, .. }) = &mut self.mount_anim
        {
            *departing = Some(Box::new(std::mem::take(model)));
        }
        *model = next;
    }

    /// Updates `model` to `look`, reusing rider meshes when only the mount changes.
    pub fn update_model(
        &mut self,
        model: &mut Model,
        look: &role::Look,
        db: &RoleDb,
    ) -> anyhow::Result<()> {
        if model.look_key() == *look {
            return Ok(());
        }
        if model.same_rider(look) {
            if look.mount.is_none() && self.needs_departing(model) {
                let next = model.without_mount();
                self.replace_model(model, next);
            } else {
                model.set_mount(&db.vfs, db, look.mount);
            }
            return Ok(());
        }
        let next = Model::load(&db.vfs, db, look)?;
        self.replace_model(model, next);
        Ok(())
    }

    /// The model that `draw_pose` posed: the steed's rider while it vaults, or `model`.
    pub fn drawn_model<'a>(&'a mut self, now: f64, model: &'a mut Model) -> &'a mut Model {
        let vaults = self.vault(now).is_some();
        match &mut self.mount_anim {
            Some(MountAnim::Vault {
                departing: Some(dep),
                ..
            }) if vaults => dep.as_mut(),
            _ => model,
        }
    }

    pub fn draw_pose<'a>(
        &'a mut self,
        now: f64,
        model: &'a mut Model,
        db: &RoleDb,
        world: &World,
    ) -> (&'a mut Model, Pose) {
        // An order may have come since the update.
        let mut pose = self.pose(now, model, db);
        if (self.shown).is_some_and(|(was, _)| was != pose.action) {
            self.note_clip(now, db, model);
            pose = self.pose(now, model, db);
        }
        pose.now = now;
        match self.mount_anim {
            Some(MountAnim::Drop(drop)) if self.mounted => {
                let elapsed = (now - drop.start).max(0.0) as f32;
                let offset = if elapsed < drop.duration {
                    let s = (elapsed / drop.duration).clamp(0.0, 1.0);
                    let frames = model.frames(&db.vfs, db, CHARGE).max(1) as f32;
                    pose.mount = Some((CHARGE, (elapsed / ATTACK_FRAME_MS) % frames));
                    let air_rider = self.airborne() && elapsed <= drop.jump_rem;
                    let (rider_lift, rider_pitch) = if air_rider {
                        model.ensure_air_jump_clip(&db.vfs, db);
                        ((self.lift - self.ground).max(0.0), 0.0)
                    } else {
                        (
                            drop.start_arc.max(24.0) * (1.0 - s * s),
                            -6.0 * (PI * s).sin(),
                        )
                    };
                    let (feet, alpha) = self.arrival(&drop, now);
                    Some(role::MountOffset {
                        feet,
                        alpha,
                        horse_pitch: -3.5 * s * s,
                        rider_lift,
                        rider_pitch,
                        unmounted_rider: air_rider,
                        drop_t: s,
                        ..Default::default()
                    })
                } else {
                    let after = elapsed - drop.duration;
                    (after < MOUNT_DROP_SETTLE_MS).then(|| {
                        let b = (after / MOUNT_DROP_SETTLE_MS).clamp(0.0, 1.0);
                        // Smooth downward saddle compression that rebounds back to zero without floating up.
                        let env = (1.0 - b * 0.55) * (1.0 - b * 0.15);
                        let osc = (PI * b).sin();
                        let settle = -8.0 * osc * env;
                        role::MountOffset {
                            horse_lift: settle * 0.45,
                            horse_pitch: -3.5 * osc * env,
                            rider_lift: settle,
                            rider_pitch: -4.0 * osc * env,
                            drop_t: 1.0,
                            ..Default::default()
                        }
                    })
                };
                if offset.is_some() {
                    (pose.fade, pose.onto, pose.mount_blend) = (None, None, None);
                    pose.mount_offset = offset;
                }
                (model, pose)
            }
            Some(MountAnim::Vault { .. }) => {
                let Some(v) = self.vault(now) else {
                    return (model, pose);
                };
                let Some(MountAnim::Vault { mut steed, .. }) = self.mount_anim else {
                    return (model, pose);
                };
                steed.follow(self, &v, now);
                if let Some(MountAnim::Vault { steed: kept, .. }) = &mut self.mount_anim {
                    *kept = steed;
                }
                let Vault {
                    phase: s,
                    seat,
                    height,
                    distance,
                    jump,
                    roll,
                } = v;
                let path = steed.at - self.pos;
                let reach = world.reach(false, self.pos, self.pos + path);
                let shown = smooth(s / 0.22) * (1.0 - smooth((1.0 - reach) * path.length() / 60.0));
                let push = if self.mounted {
                    smooth(s / 0.10) * (1.0 - smooth((s - 0.10) / 0.07))
                } else {
                    smooth(s / 0.12) * (1.0 - smooth((s - 0.12) / 0.08))
                };
                let bend = if self.mounted { 9.0 } else { 16.0 } * push;
                let settle = (PI * smooth((s - 0.76) / 0.24)).sin();
                let stride = 1.0 - smooth((s - 0.48) / 0.28);
                let model = match &mut self.mount_anim {
                    Some(MountAnim::Vault {
                        departing: Some(dep),
                        ..
                    }) => dep.as_mut(),
                    _ => model,
                };
                let frames = model.frames(&db.vfs, db, CHARGE) as f32;
                let phase = (distance / 180.0).rem_euclid(1.0);
                pose.mount_blend = Some((CHARGE, phase * frames, stride));
                // It gathers itself for the leap from however it was.
                let gathers = 1.0 - smooth(s / 0.12);
                pose.fade = (pose.fade.filter(|_| self.mounted && gathers > 0.0))
                    .map(|(from, frame, w)| (from, frame, w.min(gathers)));
                let mut offset = role::MountOffset {
                    feet: path * reach,
                    alpha: shown,
                    horse_turn: steed.facing - pose.facing_deg,
                    horse_lift: -2.0 * settle,
                    rider_lift: height - SADDLE_HEIGHT * seat - bend - 4.0 * settle,
                    rider_pitch: 9.0 * push + 5.0 * settle,
                    rider_roll: roll,
                    bend,
                    seat,
                    ..Default::default()
                };
                model.vault(
                    db,
                    pose.action,
                    &mut offset,
                    smooth((s - 0.12) / 0.14),
                    jump,
                );
                pose.mount_offset = Some(offset);
                (model, pose)
            }
            _ => (model, pose),
        }
    }

    #[cfg(test)]
    pub fn mounting(&self) -> bool {
        match self.mount_anim {
            Some(MountAnim::Drop(_)) => true,
            Some(MountAnim::Vault { .. }) => self.mounted,
            None => false,
        }
    }

    pub fn clear_mount_state(&mut self) {
        self.wait_dismount = false;
        self.mount_anim = None;
        self.last_mount_stride = None;
    }

    pub fn has_walk_order(&self) -> bool {
        self.chasing.is_none() && (self.goal.is_some() || !self.route.is_empty())
    }

    pub fn clear_walk_order(&mut self) {
        if self.chasing.is_none() {
            self.goal = None;
            self.route.clear();
            self.planned = None;
            self.searched = None;
            self.charge = false;
        }
    }

    /// The points still to walk or jump through, the last one the goal.
    pub fn trail(&self, world: &World) -> Vec<Vec2> {
        let hops = self.hops.iter().map(|&c| world.point_at(c));
        self.route.iter().copied().chain(hops).collect()
    }

    /// Steady height above the lifted feet for overhead name and speech bubble, measured across
    /// bodies 1..=4 so animations (quiver reach, mounted charge) never bounce the label.
    pub fn bubble_world_pos(&self) -> Vec2 {
        let dropping = matches!(self.mount_anim, Some(MountAnim::Drop(_)));
        let mounted = self.mounted && !(self.airborne() && dropping);
        let height = match (mounted, self.posture()) {
            _ if let Some(v) = self.vault(self.last_update) => 128.0 + v.height,
            (true, _) if self.airborne() => 214.0,
            (true, SIT) => 130.0,
            (true, _) => 180.0,
            (false, _) if self.airborne() => 150.0,
            (false, _) => match self.shown_low(self.last_update) {
                low if low < SEAT => 128.0 - 43.0 * low / SEAT,
                low => 85.0 - 15.0 * (low - SEAT) / (1.0 - SEAT),
            },
        };
        self.stands_at() - Vec2::new(0.0, self.lift + height)
    }

    /// Where its body is, which comes a little after `pos`.
    pub fn stands_at(&self) -> Vec2 {
        self.pos + self.lag
    }

    pub fn dir(&self) -> u8 {
        role::dir(self.facing)
    }

    pub fn facing(&self) -> f32 {
        self.facing
    }

    /// The way it would face to look at a point: as it does, at its own feet.
    pub fn facing_to(&self, target: Vec2) -> f32 {
        if target == self.pos {
            self.facing
        } else {
            facing(target - self.pos)
        }
    }

    /// Faces `deg` at once, without turning there; its body comes round a moment later.
    fn face(&mut self, deg: f32) {
        self.veer = off_by(deg, self.facing + self.veer);
        (self.aim, self.facing) = (deg, deg);
    }

    /// The way it faces on the ground.
    fn ahead(&self) -> Vec2 {
        ahead(self.facing)
    }

    pub fn lift(&self) -> f32 {
        self.lift
    }

    /// Walks to a world point, any direction; called every frame while the button is held.
    pub fn walk_to_point(&mut self, target: Vec2) {
        self.goal = Some((target, 0));
        self.far = None;
        self.hops.clear();
        self.queued_jump = None;
        self.charge = false;
    }

    /// Walks to a world point at a charge, if mounted; called every frame while held.
    pub fn charge_to_point(&mut self, target: Vec2) {
        self.walk_to_point(target);
        self.charge = true;
    }

    /// Goes to a world point the whole way round, however far.
    pub fn travel_to(&mut self, target: Vec2, travel: Travel) {
        self.halt();
        self.far = Some((target, travel == Travel::Leap));
        self.charge = travel == Travel::Charge;
    }

    /// Jumps the way `cells` go, as far a jump as each allows.
    pub fn hop_along(&mut self, cells: Vec<IVec2>) {
        self.halt();
        self.hops = cells.iter().map(|c| c.as_vec2()).collect();
    }

    /// Runs through `points`.
    pub fn run_along(&mut self, points: Vec<Vec2>) {
        self.halt();
        self.route = points.into();
    }

    pub fn walk_to(&mut self, world: &World, target: IVec2) {
        self.travel_to(world.cell_to_world(target), Travel::Run);
    }

    /// Jumps toward `target`, in cells, as far as the ground allows.
    pub fn jump_to(&mut self, target: Vec2) {
        self.halt();
        self.queued_jump = Some(target);
    }

    /// Turns to face a world point without moving.
    pub fn turn_to(&mut self, target: Vec2) {
        self.halt();
        if target != self.pos {
            self.queued_turn = Some(facing(target - self.pos));
        }
    }

    /// Where it's walking, and how, unless it's after a role.
    pub fn onward(&self) -> Option<(Vec2, Travel)> {
        let to = self
            .goal
            .map(|(to, _)| to)
            .or(self.route.back().copied())
            .or(self.far.filter(|&(_, leap)| !leap).map(|(to, _)| to))
            .filter(|_| self.chasing.is_none())?;
        let travel = if self.charge {
            Travel::Charge
        } else {
            Travel::Run
        };
        Some((to, travel))
    }

    /// Stops where it stands.
    pub fn halt(&mut self) {
        self.settle = None;
        self.goal = None;
        self.far = None;
        self.hops.clear();
        self.route.clear();
        self.searched = None;
        self.chasing = None;
        self.queued_jump = None;
        self.charge = false;
        (self.planned, self.wedged, self.pause) = (None, None, None);
    }

    pub fn gesture(&mut self, action: u32, now: f64, db: &RoleDb, model: &mut Model) -> bool {
        if (self.mounted && action != SIT)
            || self.flying(now)
            || self.fly_height > 0.0
            || self.spinning(now)
            || matches!(self.act, Act::Jump { .. } | Act::Dash { .. })
            || self.held(now) && matches!(self.act, Act::Attack { .. })
            || matches!(self.act, Act::Gesture { action: current, .. } if current == action)
        {
            return false;
        }
        if model.clip(&db.vfs, db, action).is_none() {
            return false;
        }
        let low = self.low(now);
        let sat = matches!(self.act, Act::Gesture { action: SIT, .. });
        self.halt();
        self.queued_turn = None;
        self.lowering = match action {
            _ if self.mounted => None,
            SIT => (low > SEAT).then(|| Lowering::new(low, SEAT, now)),
            LIE_DOWN | 271 => None,
            _ => (low > 0.0 && !sat).then(|| Lowering::new(low, 0.0, now)),
        };
        model.drawn = self.in_battle(now);
        if !model.drawn && !self.mounted {
            model.put_away(&db.vfs, db, action);
        }
        let frames = model.frames(&db.vfs, db, action);
        let since = match self.lowering {
            Some(up) if action != SIT => now + f64::from(up.ms),
            // Seated, it is on its way already.
            _ if action == LIE_DOWN => now - f64::from(low) * gesture_ms(action, frames),
            _ if sat && !self.mounted => now + 0.7 * f64::from(STAND_UP_MS),
            _ => now,
        };
        self.act = Act::Gesture {
            action,
            since,
            frames,
        };
        true
    }

    /// Falls dead where it stands.
    pub fn die(&mut self, now: f64) {
        self.halt();
        self.queued_turn = None;
        self.clear_mount_state();
        self.fly_until = 0.0;
        (self.died, self.ghost) = (Some(now), false);
        self.act = Act::Dead { since: now };
    }

    /// Rises from the body as a ghost, which walks.
    pub fn haunt(&mut self, now: f64) {
        if self.died.is_some() {
            self.ghost = true;
            self.act = Act::Stand { since: now };
        }
    }

    pub fn revive(&mut self, now: f64) {
        (self.died, self.ghost) = (None, false);
        self.halt();
        self.act = Act::Stand { since: now };
    }

    pub fn revive_ms(&self, map: net::MapId, now: f64) -> Option<u32> {
        let left = self.died? + f64::from(net::revive_ms(map)) - now;
        self.ghost.then_some(left.max(0.0).ceil() as u32)
    }

    pub fn dead(&self) -> bool {
        self.died.is_some()
    }

    pub fn defend(&mut self, now: f64, dodge_facing: Option<f32>, db: &RoleDb, model: &mut Model) {
        // CMsgInteract::Process keeps ongoing movement and attacks on a zero-damage blow.
        if matches!(self.act, Act::Stand { .. }) && !self.dead() && !self.spinning(now) {
            let (action, direction) = dodge_facing.map_or((461, self.facing), |dir| (310, dir));
            self.play(now, action, direction, db, model);
        }
    }

    /// Flinches at a blow, if standing; it can strike back or walk off at once.
    pub fn flinch(&mut self, now: f64, db: &RoleDb, model: &mut Model) {
        if matches!(self.act, Act::Stand { .. }) && !self.ghost && !self.spinning(now) {
            let ms = model.frames(&db.vfs, db, HURT) as f32 * ATTACK_FRAME_MS;
            if ms > 0.0 {
                self.act = Act::motion(HURT, now, ms, 0.0);
            }
        }
    }

    fn in_battle(&self, now: f64) -> bool {
        self.last_battle.is_some_and(|last| now - last < BATTLE_MS)
    }

    /// How far down it is, from 0 standing to 1 lying.
    fn low(&self, now: f64) -> f32 {
        if self.mounted || !matches!(self.act, Act::Stand { .. } | Act::Gesture { .. }) {
            return 0.0;
        }
        if let Some(low) = self.lowering.and_then(|l| l.at(now)) {
            return low;
        }
        match self.act {
            Act::Gesture { action: SIT, .. } => SEAT,
            Act::Gesture {
                action: LIE_DOWN,
                since,
                ..
            } => ((now - since) / LIE_DOWN_MS).clamp(0.0, 1.0) as f32,
            Act::Gesture { action: 271, .. } => 1.0,
            _ => 0.0,
        }
    }

    /// Looks at who is near, and moves a little by itself, if it has nothing to do.
    pub fn notice(&mut self, now: f64, me: u32, folk: &[Seen], db: &RoleDb, model: &mut Model) {
        let grounded = !self.mounted && self.fly_height == 0.0 && !self.dead();
        let settled = self.lowering.is_none_or(|l| l.at(now).is_none());
        let ease = match self.act {
            _ if !grounded || !settled || self.spinning(now) => Ease::Busy,
            Act::Move { .. }
                if (self.cast_anim).is_none_or(|c| now - c.start >= f64::from(c.ms)) =>
            {
                Ease::Goes {
                    runs: self.running() && self.step.is_none(),
                    turn: off_by(self.facing, self.next_aim).to_radians(),
                    climb: self.climb,
                }
            }
            _ if self.in_battle(now) => Ease::Busy,
            Act::Stand { .. } | Act::Gesture { action: SIT, .. } => Ease::Rests,
            _ => Ease::Busy,
        };
        let notice = self.notice.get_or_insert_with(|| Notice::new(me));
        let poise = notice.step(now, ease, me, (self.pos, self.facing), folk);
        // It bends forward as it sits down or gets up, or it would fall over.
        let bend = self.fade.map_or(0.0, |f| {
            let sits = self.shown.is_some_and(|(action, _)| action == SIT);
            let most = match f.action {
                LIE_DOWN if matches!(self.act, Act::Move { .. }) => 0.8,
                SIT if !sits => 0.45,
                action if sits && !matches!(action, SIT | LIE_DOWN | 271) => 0.45,
                _ => 0.0,
            };
            let w = f.weight(now);
            4.0 * most * w * (1.0 - w)
        });
        self.bend.step(
            bend,
            90.0,
            1.0,
            (now - self.noticed).clamp(0.0, 100.0) as f32,
        );
        self.noticed = now;
        let poise = if self.bend.at != 0.0 {
            let mut poise = poise.unwrap_or_default();
            poise.lean += self.bend.at;
            Some(poise)
        } else {
            poise
        };
        model.poise = poise.filter(|_| !self.mounted);
        if model.poise.is_some() {
            // Finds where the weapons it stands with hang.
            model.put_away(&db.vfs, db, STAND);
        }
    }

    /// The same as it shows, one motion going over into the other.
    fn shown_low(&self, now: f64) -> f32 {
        let w = self.fade.map_or(0.0, |f| f.weight(now));
        self.low(now) * (1.0 - w) + self.fade.map_or(0.0, |f| f.low) * w
    }

    pub fn stop_gesture(&mut self, now: f64) {
        if matches!(self.act, Act::Gesture { .. }) {
            let low = self.low(now);
            let sat = matches!(self.act, Act::Gesture { action: SIT, .. });
            self.lowering = (low > 0.0 && !sat).then(|| Lowering::new(low, 0.0, now));
            self.act = Act::Stand { since: now };
        }
    }

    pub fn attack(
        &mut self,
        now: f64,
        target: Vec2,
        gap: f64,
        db: &RoleDb,
        model: &mut Model,
        rng: &mut Rng,
        pistol: bool,
        beats: Option<[f64; 2]>,
    ) -> (u32, f64, f64) {
        let beads = matches!(model.stance(), 610 | 673);
        let action = match self.last_attack {
            _ if pistol => rules::gear::PISTOL_CLIP,
            // The clips of three blows go into each other.
            _ if beats.is_some() && beads => 401 + 3 * rng.below(3),
            _ if beats.is_some() => rules::gear::thrust(model.stance()),
            Some((last, action)) if now - last < BATTLE_MS => match model.stance() {
                500 | 511 | 676 | 677 => 401 + (action - 400) % 3,
                rules::gear::PISTOL_STANCE => {
                    rules::gear::PISTOL_BLOWS + (action - rules::gear::PISTOL_CLIP) % 3
                }
                // CRole::AdjustAtk chains prayer-bead attacks in groups of three.
                _ if beads && now - last <= 3000.0 && (action - 401) % 3 != 2 => action + 1,
                _ if beads => 401 + 3 * rng.below(3),
                _ => 401 + (action - 400) % 4,
            },
            _ => rules::gear::thrust(model.stance()),
        };
        self.last_attack = Some((now, action));
        let aim = if target == self.pos {
            self.aim
        } else {
            facing(target - self.pos)
        };
        let far = cells_between(self.pos, target);
        let (hit, mut free) = self.swing(now, action, (aim, far), gap, db, model);
        if let Some((_, last)) = beats.and_then(|beats| self.triple(now, beats)) {
            free = last;
        }
        (action, hit, free)
    }

    /// How a blow gets to a foe `far` cells away, `aim` degrees round, and a scythe's chain.
    fn lunge(&self, stroke: Stroke, (aim, far): (f32, f32), stance: u32) -> (Lunge, Option<Vec2>) {
        let way = Vec2::from_angle(-(aim + 270.0).to_radians()) * rules::skill::CELL;
        let short = stroke.meet(far, rules::skill::SWING_MS).lunge;
        // A scythe's hero goes half the way, and its chain the rest.
        let chain = stance == rules::stroke::SCYTHE;
        let ahead = if chain { short / 2.0 } else { short };
        let lunge = Lunge {
            from: self.lean,
            to: way * ahead * Vec2::new(1.0, 0.5),
        };
        (lunge, chain.then_some(way * (far - ahead)))
    }

    /// Keeps a blow under way on its foe, now at `target`.
    pub fn follow_foe(&mut self, now: f64, target: Vec2, model: &Model) {
        let Act::Attack {
            action,
            start,
            pace,
            lunge: Lunge { from, .. },
            ..
        } = self.act
        else {
            return;
        };
        if now - start >= f64::from(pace.touch) || target == self.pos {
            return;
        }
        let stance = model.stance();
        let at = (facing(target - self.pos), cells_between(self.pos, target));
        let (to, tip) = self.lunge(model.stroke(action), at, stance);
        if let Some((chain, tip)) = self.chain.as_mut().zip(tip) {
            chain.at = tip;
        }
        self.face(at.0);
        if let Act::Attack { lunge, .. } = &mut self.act {
            *lunge = Lunge { from, ..to };
        }
    }

    /// Swings as `action` at a foe `aim` degrees round and `far` cells away, the next swing `gap`
    /// ms off: it touches it as the blow lands, and the clip ends by the next. Returns when it
    /// lands and when it lets the hero go.
    pub fn swing(
        &mut self,
        now: f64,
        action: u32,
        (aim, far): (f32, f32),
        gap: f64,
        db: &RoleDb,
        model: &mut Model,
    ) -> (f64, f64) {
        let way = self.route.back().copied().or(self.goal.map(|(to, _)| to));
        self.halt();
        self.settle = way;
        self.face(aim);
        self.last_battle = Some(now);
        self.swung = (far, gap);
        let shot = |strike, ms| {
            let ms = rules::skill::hit_ms(ms, gap) as f32;
            let pace = Pace {
                strike,
                ms,
                touch: ms,
                ..Pace::PLAIN
            };
            (pace, (f64::from(ms), f64::from(ms)), Default::default())
        };
        let (pace, times, (lunge, tip)) = match model.stance() {
            500 => shot(DRAW_FRAME, rules::skill::DRAW_MS),
            // Throwing knives, two or one.
            676 | 677 => shot(
                rules::skill::THROW_MS as f32 / ATTACK_FRAME_MS,
                rules::skill::THROW_MS,
            ),
            stance if let Some(fires) = rules::gear::fires(stance, action) => {
                shot(fires, rules::gear::PISTOL_MS)
            }
            stance => {
                let stroke = model.stroke(action);
                let met = stroke.meet(far, gap);
                let windup = met.windup as f32;
                let from = (stroke.start - windup / 22.0).max(0.0);
                let pace = Pace {
                    first: [
                        (0.0, from),
                        (windup, stroke.start),
                        (met.ms as f32, met.frame),
                        (met.full as f32, stroke.strike),
                    ],
                    strike: stroke.strike + 1.0,
                    ms: met.free as f32,
                    after: ATTACK_FRAME_MS,
                    touch: met.ms as f32,
                };
                (
                    pace,
                    (met.ms, met.free),
                    self.lunge(stroke, (aim, far), stance),
                )
            }
        };
        let frames = model.frames(&db.vfs, db, action) as f32;
        let strike = pace.strike.min(frames - 1.0);
        let left = frames - strike;
        let after = ((gap as f32 - pace.ms) / left).clamp(24.0, SLOWEST_MS);
        let pace = Pace {
            strike,
            after,
            ..pace
        };
        if !self.airborne() {
            self.act = Act::Attack {
                action,
                start: now,
                ms: pace.ms + left * after,
                hold: pace.ms,
                pace,
                lunge,
            };
            self.chain = tip.map(|at| Chain {
                at,
                start: now,
                touch: pace.touch,
                on: (action, pace.frame(pace.touch)),
            });
            self.note_clip(now, db, model);
        }
        times
    }

    /// A spell's motion toward `target`, its clip at its own pace but for a quicker draw of the
    /// bow; it holds the hero for `root` ms. Returns how long it takes.
    pub fn cast(
        &mut self,
        now: f64,
        target: Vec2,
        action: u32,
        root: f64,
        db: &RoleDb,
        model: &mut Model,
    ) -> f32 {
        self.halt();
        if target != self.pos {
            self.face(facing(target - self.pos));
        }
        // MagicEffect lists the hover pose. The change in height drives takeoff.
        if action == HOVER {
            if !self.airborne() {
                self.act = Act::motion(action, now, root as f32, root as f32);
            }
            return root as f32;
        }
        self.last_battle = Some(now);
        // Nobody stoops to the ground from a horse or the air.
        if action == PICK && (self.mounted || self.flying(now)) {
            if !self.airborne() {
                let action = if self.mounted { STAND } else { HOVER };
                self.act = Act::motion(action, now, root as f32, root as f32);
            }
            return root as f32;
        }
        let frames = model.frames(&db.vfs, db, action) as f32;
        let pace = if action == PICK {
            // Down at once to set a snare.
            Pace {
                strike: STOOP.0,
                ms: STOOP.1,
                ..Pace::PLAIN
            }
        } else if model.stance() == 500 && frames > DRAW_FRAME {
            Pace {
                strike: DRAW_FRAME,
                ms: rules::skill::DRAW_MS as f32,
                ..Pace::PLAIN
            }
        } else if let Some(fires) = rules::gear::fires(model.stance(), action) {
            // The bullet leaves at once.
            Pace {
                strike: fires,
                ms: 40.0,
                ..Pace::PLAIN
            }
        } else {
            Pace::scythe(action, self.mounted).unwrap_or(Pace::PLAIN)
        };
        let ms = pace.ms + (frames - pace.strike) * pace.after;
        if !self.airborne() {
            self.act = Act::Attack {
                action,
                start: now,
                ms: ms.max(root as f32),
                hold: root as f32,
                pace,
                lunge: Lunge::default(),
            };
            self.note_clip(now, db, model);
        }
        ms
    }

    pub fn displaced(&self) -> bool {
        matches!(self.act, Act::Jump { action, .. } if action != JUMP)
    }

    pub fn displace(
        &mut self,
        at: Vec2,
        motion: net::Displacement,
        by: Option<Vec2>,
        now: f64,
        world: &World,
        db: &RoleDb,
        model: &mut Model,
    ) {
        use net::Displacement::*;
        if self.dead() && matches!(motion, Landing) {
            let act = std::mem::replace(&mut self.act, Act::Stand { since: now });
            self.blink(world, at, now);
            self.act = act;
            return;
        }
        self.halt();
        let (action, landing) = match motion {
            Knockup => (923, Some(924)),
            Landing => (JUMP, None),
            // A rider's 482 is its idle.
            _ if self.mounted => (HURT, None),
            Hurl | Fall => (482, Some(924)),
            Drag | Blast | Knockback => (482, None),
        };
        let action = if model.clip(&db.vfs, db, action).is_some() {
            action
        } else {
            HURT
        };
        let landing = landing.filter(|&action| model.clip(&db.vfs, db, action).is_some());
        let height = world.stacked(cell(at)) as f32;
        let mut from = self.lift;
        if matches!(motion, Landing) {
            // A jump adds what is left of the flight by itself.
            from -= self.fly_height;
            let to = world.point_at(at);
            if to != self.pos {
                self.face(facing(to - self.pos));
            }
        }
        let peak = if matches!(motion, Knockup) {
            height + motion.lift()
        } else {
            from.max(height) + motion.lift()
        };
        self.act = Act::Jump {
            action,
            landing,
            origin: self.pos,
            to: at,
            start: now,
            ms: motion.duration() as f32,
            frame_ms: ATTACK_FRAME_MS,
            heights: [from, height, peak],
            round: by.filter(|_| matches!(motion, Drag)),
        };
    }

    /// Dashes smoothly to `to` while playing `action` (Blade Tempest, `CRole::SwordRush`),
    /// facing `aim` and leaping over what stands between the ends of `leap`.
    pub fn dash(
        &mut self,
        now: f64,
        aim: Vec2,
        (to, leap): (Vec2, Option<(Vec2, Vec2)>),
        action: u32,
        db: &RoleDb,
        model: &mut Model,
    ) -> f32 {
        let mount_stride = self.mounted.then(|| match self.last_mount_stride {
            Some((action, frame, step, at)) if now - at < 100.0 => {
                (action, frame + (now - at).max(0.0) as f32 / step, step)
            }
            _ => (CHARGE, 0.0, self.movement.frame_ms),
        });
        self.halt();
        if aim != self.pos {
            self.face(facing(aim - self.pos));
        }
        self.last_battle = Some(now);
        // CRole::ProcessAction ends action 0x3a0 (928) after frame 9 (~297 ms); TraceEffectAliveTime=250.
        let clip_ms = model.frames(&db.vfs, db, action) as f32 * ATTACK_FRAME_MS;
        let ms = clip_ms.clamp(250.0, 9.0 * ATTACK_FRAME_MS);
        self.act = Act::Dash {
            action,
            origin: self.pos,
            to,
            leap,
            above: self.lift - self.ground - self.fly_height,
            start: now,
            ms,
            frame_ms: if action == SHADOW_DASH {
                DASH_FRAME_MS
            } else {
                ATTACK_FRAME_MS
            },
            mount_stride,
        };
        ms
    }

    /// Whether it is in the rush of a Shadow Step.
    pub fn shadow_dashes(&self, now: f64) -> bool {
        matches!(self.act, Act::Dash { action: SHADOW_DASH, start, .. }
            if now - start < rules::skill::LEAP_MS)
    }

    /// Its dash is over where it was to end.
    pub fn end_dash(&mut self, world: &World) {
        if let Act::Dash { to, .. } = self.act {
            (self.cell, self.pos) = (cell(to), world.point_at(to));
        }
    }

    /// Bends down to pick up an item on the hero's cell (action 280).
    pub fn start_pick(&mut self, now: f64, db: &RoleDb, model: &mut Model) {
        self.halt();
        let frames = model.frames(&db.vfs, db, PICK) as f32;
        self.act = Act::Pick {
            start: now,
            ms: frames * PICK_FRAME_MS,
        };
    }

    /// Advances to `now`; returns the action of a clip that just began, for its sound.
    pub fn update(
        &mut self,
        now: f64,
        world: &World,
        chase: Option<(Vec2, i32)>,
        db: &RoleDb,
        model: &mut Model,
    ) -> Option<u32> {
        let started = self.advance(now, world, chase, db, model);
        self.note_clip(now, db, model);
        started
    }

    /// Starts fading out the clip it shows if this update changed it.
    fn note_clip(&mut self, now: f64, db: &RoleDb, model: &mut Model) {
        let pose = self.pose(now, model, db);
        let shown = (pose.action, pose.frame);
        let action = match self.act {
            // One that goes back has not begun anew.
            Act::Attack { pace, .. } => pace.after > 0.0,
            Act::Jump { .. } | Act::Dash { .. } => true,
            _ => false,
        };
        let stands = !self.mounted && self.fly_height == 0.0 && self.lowering.is_none();
        let stands = stands && matches!(shown.0, STAND | BATTLE_STAND);
        // It steps along where it stands: the clip goes on, the feet do not slide.
        let steps = self.step.is_some_and(|(_, since)| since == now);
        let steps = steps && stands && self.shown.is_some_and(|was| was.0 == shown.0);
        self.turned += off_by(self.stood.1, self.facing + self.veer);
        if let Some(was) = self.shown
            && let Some((from, frame)) =
                role::fade_from(was, shown, action).or(steps.then_some(was))
        {
            // It ends the step it is on while it comes to stand.
            let stops = !self.mounted
                && matches!(self.act, Act::Stand { .. })
                && WALK.iter().chain(&RUN).any(|&step| step == from);
            let sits = !self.mounted && shown.0 == SIT && !matches!(from, LIE_DOWN | 271);
            let lay = !self.mounted && matches!(from, LIE_DOWN | 271);
            let sat = !self.mounted && from == SIT;
            let sets_off = matches!(self.act, Act::Move { .. });
            // Broken off halfway, it has less far to go.
            let part = |ms: f32, to: f32| {
                let far = (self.was_low - to).abs() / SEAT;
                ms * (0.4 + 0.6 * far).min(1.0)
            };
            let sets_off_late = sets_off
                && !self.mounted
                && self.fly_height == 0.0
                && matches!(from, STAND | BATTLE_STAND)
                && shown.0 != from;
            let ms = match self.act {
                _ if steps => LAST_STEP_MS,
                _ if sits => part(SIT_DOWN_MS, SEAT),
                _ if sets_off && lay => OFF_ITS_BACK_MS,
                _ if sets_off && sat => OFF_THE_GROUND_MS,
                Act::Stand { .. } | Act::Gesture { .. } if sat && shown.0 != LIE_DOWN => {
                    part(STAND_UP_MS, 0.0)
                }
                // A swing takes over while it winds up.
                Act::Attack { pace, .. } if pace.touch > 0.0 => pace.fade_ms(),
                _ if action && shown.0 != SPIN => role::FADE_INTO_ACTION_MS,
                _ if (401..=409).contains(&from) && model.stance() == rules::stroke::SCYTHE => {
                    210.0
                }
                Act::Stand { .. } if shown.0 == LIE_DOWN => 220.0,
                Act::Gesture {
                    action: LIE_DOWN, ..
                } => 200.0,
                Act::Gesture { .. } => role::INTO_GESTURE_MS,
                // Setting off waits for nothing, and a blade is put up as after any fight.
                Act::Stand { .. }
                    if role::is_gesture(from) && !(model.drawn && shown.0 == STAND) =>
                {
                    role::OUT_OF_GESTURE_MS
                }
                Act::Move { .. } if role::is_gesture(from) => 220.0,
                _ if stops => LAST_STEP_MS,
                _ => role::FADE_MS,
            };
            // Off it goes, getting up as it does.
            let lies = sets_off && from == 271 && model.clip(&db.vfs, db, LIE_DOWN).is_some();
            let (action, frame) = if lies {
                let last = model.frames(&db.vfs, db, LIE_DOWN).saturating_sub(1);
                (LIE_DOWN, last as f32)
            } else {
                (from, frame)
            };
            self.turned = off_by(self.stood.1, self.facing + self.veer);
            self.fade = Some(Fade {
                action,
                frame,
                start: now,
                ms,
                onto: shown.1,
                late: if sets_off_late { LATE_MS } else { 0.0 },
                at: self.stood.0,
                low: self.was_low,
            });
        }
        self.stood = (self.stands_at(), self.facing + self.veer);
        self.shown = Some(shown);
        self.was_low = self.shown_low(now);
    }

    fn advance(
        &mut self,
        now: f64,
        world: &World,
        chase: Option<(Vec2, i32)>,
        db: &RoleDb,
        model: &mut Model,
    ) -> Option<u32> {
        let elapsed = (now - std::mem::replace(&mut self.last_update, now)).max(0.0) as f32;
        let dt = elapsed.min(50.0);
        const LOADS_MS: f32 = 200.0;
        self.loads = match self.act {
            _ if self.cylinder.loading(now).is_none() => 0.0,
            Act::Stand { .. } | Act::Move { .. } | Act::Gesture { action: SIT, .. }
                if !self.cylinder.paused(now) =>
            {
                (self.loads + elapsed / LOADS_MS).min(1.0)
            }
            // Gone before it turns over in the air.
            Act::Jump { .. } | Act::Stand { .. } | Act::Move { .. } | Act::Gesture { .. } => {
                (self.loads - elapsed / (0.5 * LOADS_MS)).max(0.0)
            }
            _ => 0.0,
        };
        if !matches!(self.act, Act::Stand { .. } | Act::Gesture { .. }) {
            self.lowering = None;
        }
        self.lean = match self.act {
            Act::Attack {
                start,
                ms,
                pace,
                lunge,
                hold,
                ..
            } if pace.touch > 0.0 => {
                let age = (now - start) as f32;
                let sets_off = pace.first[1].0 * 0.5;
                if age < hold {
                    let t = smooth((age - sets_off) / (pace.touch - sets_off).max(1.0));
                    lunge.from.lerp(lunge.to, t)
                } else {
                    lunge.to * (1.0 - smooth((age - hold) / (ms - hold).max(1.0)))
                }
            }
            _ => self.lean * (-dt / LEAN_BACK_MS).exp(),
        };
        self.veer *= (-dt / VEER_MS).exp();
        let heave = if self.lag.length() > HEAVE {
            STEP_HEAVE_MS
        } else {
            HEAVE_MS
        };
        self.lag *= (-dt / heave).exp();
        if !matches!(self.act, Act::Stand { .. } | Act::Move { .. }) {
            self.step = None;
        }
        // What it can go over has changed.
        let aloft = self.flying(now);
        if std::mem::replace(&mut self.aloft, aloft) != aloft {
            self.replan(world);
        }
        let (action, goal) = if aloft {
            if !self.fly_from_jump
                && self.fly_height == 0.0
                && let Act::Jump {
                    action: JUMP,
                    heights: [from, to, peak],
                    round: None,
                    ..
                } = &mut self.act
            {
                // Keep the jump's horizontal travel, but hand its elevation to Fly.
                self.fly_from_jump = true;
                self.fly_height = (self.lift - self.ground).max(0.0);
                *peak = (*from + *to) * 0.5;
                self.clear_mount_state();
            }
            (TAKE_OFF, FLY_HEIGHT)
        } else {
            self.fly_from_jump = false;
            (LAND, 0.0)
        };
        if self.fly_height != goal {
            // Other weapons substitute a ground idle for landing.
            let delta = if model.stance() == 500 && !self.mounted && !self.dead() {
                let frames = model.frames(&db.vfs, db, action) as f32;
                let step = FLY_HEIGHT * elapsed / (frames * ATTACK_FRAME_MS);
                (goal - self.fly_height).clamp(-step, step)
            } else {
                goal - self.fly_height
            };
            self.fly_height += delta;
            self.lift += delta;
        }
        if self.mounted && (self.charge || self.vigor_shown < self.max_vigor as f32 - 0.5) {
            self.vigor_told_at = now;
        }
        if self.vigor < self.max_vigor || self.vigor_shown != self.max_vigor as f32 {
            let vigor = self.vigor_now(now);
            self.vigor_shown += (vigor - self.vigor_shown) * (dt / 150.0).min(1.0);
        }
        let expired = match &self.mount_anim {
            Some(MountAnim::Drop(drop)) => {
                now - drop.start >= f64::from(drop.duration + MOUNT_DROP_SETTLE_MS)
            }
            Some(MountAnim::Vault { start, .. }) => {
                now - *start >= MOUNT_MS
                    || !matches!(self.act, Act::Stand { .. } | Act::Move { .. })
                    || self
                        .cast_anim
                        .is_some_and(|cast| now < cast.start + f64::from(cast.ms))
            }
            None => false,
        };
        if expired {
            self.mount_anim = None;
        }
        if let Act::Dead { .. } = self.act {
            self.follow(now, world);
            return None;
        }
        let done = match self.act {
            Act::Jump { start, ms, .. }
            | Act::Pick { start, ms }
            | Act::Attack { start, ms, .. }
            | Act::Dash { start, ms, .. } => {
                now - start >= ms as f64
                    || !self.held(now)
                        && (chase.is_some() || self.ordered() || self.queued_turn.is_some())
            }
            Act::Stand { .. } | Act::Move { .. } | Act::Gesture { .. } | Act::Dead { .. } => true,
        };
        if !done {
            if let Some(to) = self.settle {
                let step = dt * self.cells_per_ms(now, db, model);
                let left = world::cells_between(self.pos, to);
                if left > step {
                    self.pos = self.pos.lerp(to, step / left);
                } else {
                    (self.pos, self.settle) = (to, None);
                }
                self.cell = world.world_to_cell(self.pos);
            }
            self.follow(now, world);
            return None;
        }
        self.settle = None;
        let mut resume_move = None;
        if let Act::Jump { to, .. } | Act::Dash { to, .. } = self.act {
            let from = self.cell;
            self.cell = cell(to);
            self.pos = world.point_at(to);
            let mut landing = None;
            match self.act {
                Act::Dash {
                    start,
                    mount_stride,
                    ..
                } => {
                    let gone = (now - start).max(0.0) as f32;
                    resume_move =
                        mount_stride.map(|(action, frame, step)| (action, frame + gone / step));
                }
                Act::Jump { landing: on, .. } => landing = on,
                _ => {}
            }
            self.act = Act::Stand { since: now };
            if self.wait_dismount {
                self.follow(now, world);
                return None;
            }
            if let Some(action) = landing {
                let ms = model.frames(&db.vfs, db, action) as f32 * ATTACK_FRAME_MS;
                self.act = Act::motion(action, now, ms, ms);
                self.follow(now, world);
                return None;
            }
            if world.portal(from, self.cell).is_some() {
                self.halt();
                self.follow(now, world);
                return None;
            }
        } else if matches!(self.act, Act::Pick { .. } | Act::Attack { .. }) {
            self.act = Act::Stand { since: now };
        }

        if let Some(f) = self.queued_turn.take() {
            self.aim = f;
        }
        let can_jump = !self.dead() && !self.spinning(now) && !self.flying(now);
        if let Some((to, leap)) = self.far.take() {
            self.searched = None;
            if leap && can_jump {
                self.route.clear();
                let hops = world.hops(self.aloft, self.pos, to);
                self.hops = hops.iter().map(|c| c.as_vec2()).collect();
                let goal = world.cell_at(to);
                if let Some(last) = self.hops.back_mut().filter(|last| **last == goal.round()) {
                    *last = goal;
                }
            } else {
                self.route = world.travel(self.aloft, self.pos, to, &self.among()).into();
            }
        }
        if !can_jump {
            self.hops.clear();
        }
        let here = world.cell_at(self.pos);
        if self.queued_jump.is_none() && !self.hops.is_empty() {
            // The farthest point of the way one jump reaches.
            let end = self
                .hops
                .iter()
                .position(|c| c.distance(here).round() > JUMP_RANGE)
                .unwrap_or(self.hops.len());
            let pick = (0..end)
                .rev()
                .find(|&i| world.can_jump(self.aloft, here, self.hops[i]))
                .unwrap_or(0);
            self.queued_jump = self.hops.drain(..=pick).next_back();
        }
        if let Some(to) = self
            .queued_jump
            .take()
            .filter(|_| can_jump)
            .and_then(|t| match self.remote {
                true => Some(t),
                false => world.jump_target(self.aloft, here, t),
            })
            .map(|to| self.clear_landing(world, to, now))
        {
            let (from, land, end) = (self.pos, world.point_at(to), cell(to));
            let h = |c| world.stacked(c) as f32;
            let d = from.distance(land);
            let base = self.movement.jump_ms;
            let frame_ms = rules::geo::jump_frame_ms(base, d) / self.haste(now);
            let peak = if aloft {
                (h(self.cell) + h(end)) * 0.5
            } else {
                (h(world.highest(self.cell, end)) + d / 3.0).trunc() + 20.0
            };
            let (peak, passes) = world.passes(
                &db.vfs,
                (from, to),
                [h(self.cell), h(end), peak],
                self.mounted,
                !aloft,
            );
            self.passes = passes;
            self.face(facing(land - from));
            let ms = model.frames(&db.vfs, db, JUMP) as f32 * frame_ms;
            self.act = Act::Jump {
                action: JUMP,
                landing: None,
                origin: from,
                to,
                start: now,
                ms,
                frame_ms,
                heights: [h(self.cell), h(end), peak],
                round: None,
            };
            self.cylinder.pause(now, now + f64::from(ms));
            self.follow(now, world);
            return Some(JUMP);
        }

        match chase {
            Some((at, range)) if self.chasing != chase => {
                self.goal = Some((world.point_at(at), range));
                self.chasing = chase;
            }
            None => self.chasing = None,
            _ => {}
        }
        self.look_ahead(world, now);
        if let Some((to, range)) = self.goal.take() {
            self.plan(world, to, range, now);
        }

        let mut started = None;
        if self.route.is_empty() {
            self.charge = false;
            self.phasing = false;
            let holds = self.remote && now - self.stepped_at < STRIDE_HOLD_MS;
            if matches!(self.act, Act::Move { .. }) && !holds {
                let since = self.step.take().map_or(now, |_| self.steady);
                self.act = Act::Stand { since };
            }
            if let Act::Gesture {
                action,
                since,
                frames,
            } = self.act
                && now - since >= gesture_ms(action, frames)
            {
                match gesture_loop(action) {
                    Some(next) if next == action => {}
                    Some(next) if self.gesture(next, now, db, model) => started = Some(next),
                    _ => self.stop_gesture(now),
                }
            }
            self.step_off(world, now);
        } else {
            let pace = self.cells_per_ms(now, db, model);
            self.speed = if matches!(self.act, Act::Move { .. }) && self.speed > 0.0 {
                self.speed + (pace - self.speed) * (1.0 - (-dt / PACE_EASE_MS).exp())
            } else {
                pace
            };
            let cells = dt * self.speed;
            let from = self.pos;
            let way = world::path_cells(from, self.route.iter().copied());
            let on_foot = !self.mounted && !self.remote && !aloft && self.fly_height == 0.0;
            self.step = match (self.step, &self.act) {
                _ if !on_foot => None,
                (Some((at, since)), _) if cells_between(at, from) + way < STEP => Some((at, since)),
                (None, Act::Stand { since }) if way < STEP && self.was_low == 0.0 => {
                    self.steady = *since;
                    Some((from, now))
                }
                _ => None,
            };
            self.stepped_at = now;
            let dir = world::advance(&mut self.pos, &mut self.leg, &mut self.route, cells);
            let bump = self.collide(world, from, now);
            self.barred = if bump == Bump::Stuck {
                (self.barred + dt).min(BARRED_MS)
            } else {
                (self.barred - 3.0 * dt).max(0.0)
            };
            let stands = matches!(self.act, Act::Stand { .. });
            if bump == Bump::Stuck && (stands || self.barred >= BARRED_MS) {
                if !stands {
                    self.act = Act::Stand { since: now };
                }
            } else if !(stands && self.barred > 0.0) {
                let heading = if bump == Bump::Slid {
                    Some(self.pos - from).filter(|d| *d != Vec2::ZERO)
                } else {
                    dir
                };
                if let Some(d) = heading {
                    self.aim = facing(d);
                }
                self.next_aim = match (self.route.front(), self.route.get(1)) {
                    (Some(&corner), Some(&next))
                        if next != corner && cells_between(self.pos, corner) < CORNER =>
                    {
                        facing(next - corner)
                    }
                    _ => self.aim,
                };
                if !self.mounted && self.fly_height == 0.0 {
                    let most = if self.step.is_some() {
                        STEP_HEAVE
                    } else {
                        HEAVE
                    };
                    let most = most.max(self.lag.length());
                    self.lag = (self.lag - (self.pos - from)).clamp_length_max(most);
                }
                let feet = self.step_actions(db, model);
                let step_ms = self.step_frame_ms(now);
                let whole = self.step_frames(feet[0], db, model);
                let next = match &mut self.act {
                    Act::Move { frame, action } if feet.contains(action) => {
                        let frames = model.frames(&db.vfs, db, *action) as f32;
                        // Its legs keep time with how fast it goes as the pace eases.
                        *frame +=
                            dt / step_ms * (self.speed / pace).clamp(0.5, 2.0) * frames / whole;
                        (*frame >= frames).then_some((None, *frame % frames))
                    }
                    _ => match resume_move.filter(|(a, _)| feet.contains(a)) {
                        Some((action, frame)) => {
                            let frames = model.frames(&db.vfs, db, action).max(1) as f32;
                            Some((Some(action), frame % frames))
                        }
                        None => Some((None, 0.0)),
                    },
                };
                if let Some((keep, frame)) = next {
                    if keep.is_none() && feet[0] != CHARGE {
                        self.foot ^= 1;
                    }
                    let action = keep.unwrap_or_else(|| {
                        let foot = feet[self.foot];
                        if model.clip(&db.vfs, db, foot).is_some() {
                            foot
                        } else {
                            feet[0]
                        }
                    });
                    self.act = Act::Move { frame, action };
                    started = keep.is_none().then_some(action);
                }
                if self.mounted
                    && let Act::Move { frame, action } = self.act
                {
                    self.last_mount_stride = Some((action, frame, step_ms, now));
                }
            }
            self.cell = world.world_to_cell(self.pos);
            self.climb = world.climb(self.pos, self.facing);
            // Bridges and stairs rise at most 25 a cell; ease up them rather than pop.
            let h = world.stacked(self.cell) as f32;
            self.ground = h;
            let target_lift = h + self.fly_height;
            self.lift += (target_lift - self.lift).clamp(-cells * 50.0, cells * 50.0);
        }
        let mut deg = dt * TURN_DEG_MS;
        if matches!(self.act, Act::Move { .. }) && !self.mounted {
            let left = off_by(self.facing, self.aim).abs();
            deg = deg.min((left * (1.0 - (-dt / ROUND_MS).exp())).max(0.1 * dt));
        }
        self.facing = turn(self.facing, self.aim, deg);
        if !matches!(self.act, Act::Move { .. }) {
            self.follow(now, world);
        }
        started
    }

    /// Routes to `to`, searching only when a straight walk won't do and the goal cell changed;
    /// round the roles in the way, and not at once to a goal it was just stopped short of.
    fn plan(&mut self, world: &World, to: Vec2, range: i32, now: f64) {
        let cell = world.world_to_cell(to);
        self.planned = Some((to, range));
        if (self.pause).is_some_and(|(at, until)| at == cell && now < until) {
            self.route.clear();
            self.searched = None;
            // Still on its way: it tries again once the pause is over.
            self.goal = Some((to, range));
            return;
        }
        let bodies = self.among();
        if range == 0 && self.at_feet(to) {
            // Walking, it ends the step it's on if that was toward here, else stops: aiming at
            // a point this close would swing it round each time the cursor moves a pixel.
            let end = self.route.back();
            if end.is_none_or(|&end| world::cells_between(end, to) >= self.nudge()) {
                self.route.clear();
            }
            self.searched = None;
        } else if range == 0 && world.clear_among(self.aloft, self.pos, to, &bodies) {
            self.route = VecDeque::from([to]);
            self.searched = None;
        } else if self.searched == Some((cell, range)) {
            // Same cell as the last search: only the exact end point moves, or, once there or
            // at a wall, the cursor steers.
            if range == 0 && self.route.is_empty() {
                let step = world.toward(self.aloft, self.pos, to, &bodies);
                drop(bodies);
                self.route.extend(step);
            } else {
                drop(bodies);
                if let Some(last) = self.route.back_mut()
                    && range == 0
                    && world.world_to_cell(*last) == cell
                {
                    *last = to;
                }
            }
        } else {
            let route = world.route_among(self.aloft, self.pos, to, range, &bodies);
            drop(bodies);
            self.route = route.into();
            self.searched = Some((cell, range));
        }
        // Its cell has the goal in reach from its middle.
        if range > 0 && self.route.is_empty() {
            let middle = world.cell_to_world(self.cell);
            if rules::geo::near(cell, self.cell, range) && middle != self.pos {
                self.route.push_back(middle);
            }
        }
    }

    /// Plans again when someone has come into the stretch it's walking, before it gets there.
    fn look_ahead(&mut self, world: &World, now: f64) {
        let Some(&next) = self.route.front() else {
            return;
        };
        if !self.solid(now) || now < self.next_look {
            return;
        }
        if world.clear_among(self.aloft, self.pos, next, &self.among()) {
            return;
        }
        self.next_look = now + LOOK_MS;
        self.replan(world);
    }

    /// Finds another way to where it is going, from where it is: back to its route past those near.
    fn replan(&mut self, world: &World) {
        self.searched = None;
        if self.planned.is_some() {
            self.goal = self.goal.or(self.planned);
        } else if let Some(&end) = self.route.back() {
            let past = |&p: &Vec2| world::cells_between(self.pos, p) > world::NEAR as f32 * 1.5;
            let back = self.route.iter().position(past);
            let (to, rest) = match back {
                Some(i) => (self.route[i], self.route.split_off(i + 1)),
                None => (end, VecDeque::new()),
            };
            self.route = world.travel(self.aloft, self.pos, to, &self.among()).into();
            self.route.extend(rest);
        }
    }

    /// Whether it walks round others: alive, on the ground, and told who stands near.
    fn solid(&self, now: f64) -> bool {
        !self.dead() && !self.flying(now) && !self.bodies.is_empty()
    }

    /// The roles it walks round now: while it passes through heroes and NPCs, monsters only,
    /// and none while it flies.
    fn among(&self) -> std::borrow::Cow<'_, [Body]> {
        if self.aloft {
            std::borrow::Cow::Borrowed(&[])
        } else if !self.phasing {
            std::borrow::Cow::Borrowed(&self.bodies)
        } else {
            self.bodies.iter().copied().filter(|b| !b.soft).collect()
        }
    }

    /// Keeps the step it just took from `from` out of the roles round it: it slides round one
    /// it brushes, plans again round one in its way, and gives up, or passes through heroes and
    /// NPCs, when that doesn't help.
    fn collide(&mut self, world: &World, from: Vec2, now: f64) -> Bump {
        if !self.solid(now) {
            (self.wedged, self.phasing) = (None, false);
            return Bump::Clear;
        }
        let want = self.pos;
        let got = world.shove(from, want, &self.bodies, self.phasing);
        let at = world.cell_at(got);
        let through_sq = (GAP + 0.1) * (GAP + 0.1);
        self.phasing &= self
            .bodies
            .iter()
            .any(|b| b.soft && b.at.distance_squared(at) < through_sq);
        if got == want {
            self.wedged = None;
            return Bump::Clear;
        }
        self.pos = got;
        // On from here, not back onto the line it was walking.
        if let Some(&next) = self.route.front() {
            self.leg = (got, next);
        }
        let gone = world::cells_between(from, got);
        if gone >= 0.25 * world::cells_between(from, want) {
            self.wedged = None;
            return Bump::Slid;
        }
        let near_sq = (GAP + 0.05) * (GAP + 0.05);
        let soft = self
            .bodies
            .iter()
            .filter(|b| b.at.distance_squared(at) < near_sq)
            .all(|b| b.soft);
        let (since, soft) = match self.wedged {
            Some((since, all)) => (since, all && soft),
            None => {
                self.replan(world);
                (now, soft)
            }
        };
        self.wedged = Some((since, soft));
        if soft && now - since >= PHASE_MS {
            (self.phasing, self.wedged) = (true, None);
        } else if !soft && now - since >= STOP_MS {
            if let Some((to, _)) = self.planned {
                self.pause = Some((world.world_to_cell(to), now + RETRY_MS));
            }
            self.route.clear();
            self.wedged = None;
        }
        if gone > 1e-4 { Bump::Slid } else { Bump::Stuck }
    }

    /// Steps off a role it has stood deep in a while: one it came into the world on, landed on,
    /// or that walked into it.
    fn step_off(&mut self, world: &World, now: f64) {
        let at = world.cell_at(self.pos);
        let stacked_sq = STACKED * STACKED;
        let deep = self.solid(now)
            && matches!(self.act, Act::Stand { .. })
            && !self.ordered()
            && self
                .bodies
                .iter()
                .any(|b| b.at.distance_squared(at) < stacked_sq);
        if !deep {
            self.stacked = None;
            return;
        }
        let since = *self.stacked.get_or_insert(now);
        if now - since >= STACKED_MS
            && let Some(spot) = world.open_spot(self.pos, &self.bodies, self.seed)
        {
            self.route = VecDeque::from([spot]);
            self.stacked = None;
        }
    }

    /// Where a jump to `to` lands clear of the roles round it: there, or the point nearest it
    /// that the jump reaches.
    fn clear_landing(&self, world: &World, to: Vec2, now: f64) -> Vec2 {
        let gap_sq = GAP * GAP;
        let free = |p: Vec2| {
            let mut bodies = self.bodies.iter();
            bodies.all(|b| b.at.distance_squared(p) >= gap_sq)
        };
        if !self.solid(now) || free(to) {
            return to;
        }
        let here = world.cell_at(self.pos);
        world::round(to, 0.15, 2.0 * GAP)
            .find(|&p| free(p) && world.can_jump(self.aloft, here, p))
            .unwrap_or(to)
    }

    fn nudge(&self) -> f32 {
        if self.remote { REMOTE_NUDGE } else { NUDGE }
    }

    /// A point too close to walk to: a cursor held at its feet leaves it still.
    fn at_feet(&self, to: Vec2) -> bool {
        world::cells_between(self.pos, to) < self.nudge()
    }

    pub fn running(&self) -> bool {
        !self.dead() && self.run
    }

    /// Vigor there is: the server's, plus the part of the second it's regaining, as the server
    /// counts seconds from the last charge.
    fn vigor_now(&self, now: f64) -> f32 {
        let eased = !self.mounted || matches!(self.act, Act::Gesture { action: SIT, .. });
        let since = ((now - self.vigor_at) / 1000.0).clamp(0.0, 1.0) as f32;
        (self.vigor as f32 + rules::gear::vigor_regen(self.max_vigor, eased) as f32 * since)
            .min(self.max_vigor as f32)
    }

    /// Takes off what `cells` charged spend, before the server says so.
    pub fn spend_vigor(&mut self, cells: u32) {
        self.vigor = self.vigor.saturating_sub(rules::gear::CHARGE_VIGOR * cells);
        self.winded = rules::gear::winded(self.winded, self.vigor, self.max_vigor);
        self.vigor_at = self.last_update;
    }

    /// How much the vigor bar over the hero shows: while it means to charge or the steed isn't
    /// rested, and a while after, so that it doesn't come and go between two charges.
    pub fn vigor_bar(&self, now: f64) -> f32 {
        if !self.mounted {
            return 0.0;
        }
        let past = now - self.vigor_told_at - VIGOR_STAYS_MS;
        1.0 - (past / VIGOR_FADES_MS).clamp(0.0, 1.0) as f32
    }

    /// Mounted on a steed not too winded, and charging.
    pub fn charging(&self) -> bool {
        !self.dead() && self.charge && self.mounted && !self.winded
    }

    pub(crate) fn step_actions(&self, db: &RoleDb, model: &mut Model) -> [u32; 2] {
        let charging = self.charging();
        if charging && model.clip(&db.vfs, db, CHARGE).is_some() {
            [CHARGE; 2]
        } else if charging || self.running() {
            RUN
        } else {
            WALK
        }
    }

    pub(crate) fn cells_per_ms(&self, now: f64, db: &RoleDb, model: &mut Model) -> f32 {
        if self.dead() {
            return 1.0 / rules::hero::GHOST_CELL_MS as f32;
        }
        let charging = self.charging();
        let run = charging || self.running();
        let m = &self.movement;
        let stride = match (self.mounted, run) {
            (false, false) => m.walk,
            (false, true) => m.run,
            (true, false) => m.ride_walk,
            (true, true) => m.ride_run,
        };
        // Even a charge keeps time with the run.
        let frames = self.step_frames(if run { RUN[0] } else { WALK[0] }, db, model);
        let pace = if charging { m.charge } else { 1.0 };
        stride * pace * self.speed_mult(now) / (frames * m.frame_ms)
    }

    /// How many frames long a step counts as. The original's clips of a run have 8 to 10 by the
    /// weapon and the body, and those of a walk 15 to 31, but no hero is to be faster for it.
    pub(crate) fn step_frames(&self, action: u32, db: &RoleDb, model: &mut Model) -> f32 {
        match action {
            CHARGE => model.frames(&db.vfs, db, action) as f32,
            _ if RUN.contains(&action) => 10.0,
            _ if self.mounted => 15.0,
            _ => 20.0,
        }
    }

    pub(crate) fn step_frame_ms(&self, now: f64) -> f32 {
        // Charge has its own full gallop cycle, authored for twice the ground speed.
        let mut speed = self.speed_mult(now);
        if self.charging() {
            speed = speed * self.movement.charge / rules::gear::CHARGE_PACE;
        }
        let cadence = if (self.mounted || self.running()) && speed > 1.0 {
            // Give cadence 40% of the extra speed. Limit stride growth to 25% under haste.
            (1.0 + (speed - 1.0) * 0.4).max(speed / 1.25)
        } else {
            speed
        };
        self.movement.frame_ms / cadence
    }

    fn follow(&mut self, now: f64, world: &World) {
        let h = |c| world.stacked(c) as f32;
        match self.act {
            Act::Jump {
                action,
                origin,
                to,
                start,
                ms,
                heights: [start_h, end_h, peak],
                round,
                ..
            } => {
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                self.pos = role::swung(origin, world.point_at(to), round, t);
                self.lift = if action == 923 {
                    let caster_h = end_h + (peak - end_h) * rules::skill::knockup_arc(t);
                    let base_h = end_h + self.fly_height;
                    caster_h.max(base_h)
                } else {
                    world::arc([start_h, end_h, peak], t)
                }
                .trunc();
                if action == JUMP {
                    self.lift += self.fly_height;
                }
                self.ground = self.lift.min(h(self.visual_cell(world)));
            }
            Act::Dash {
                action,
                origin,
                to,
                leap,
                above,
                start,
                ..
            } => {
                // CRole::ProcessAction snaps after frame 9.
                let t = ((now - start) / rules::skill::LEAP_MS).clamp(0.0, 1.0) as f32;
                // Off like an arrow, and braking.
                let t = if action == SHADOW_DASH {
                    1.0 - (1.0 - t) * (1.0 - t)
                } else {
                    t
                };
                let end = world.point_at(to);
                self.pos = origin.lerp(end, t);
                let under = h(self.visual_cell(world));
                self.lift = under;
                self.ground = self.lift;
                if let Some((from, onto)) = leap {
                    let way = end - origin;
                    let at = |c| {
                        ((world.point_at(c) - origin).dot(way) / way.length_squared())
                            .clamp(0.0, 1.0)
                    };
                    let (a, b) = (at(from), at(onto));
                    let u = ((t - a) / (b - a).max(1e-3)).clamp(0.0, 1.0);
                    if u > 0.0 && u < 1.0 {
                        let peak = (18.0 + 12.0 * (onto - from).length()).min(66.0);
                        let (low, high) = (h(cell(from)), h(cell(onto)));
                        self.lift = low + (high - low) * u + peak * (PI * u).sin();
                        self.ground = self.lift.min(under);
                    }
                }
                self.lift += above * (1.0 - t) + self.fly_height;
            }
            _ => {
                self.ground = h(self.cell);
                self.lift = self.ground + self.fly_height;
            }
        }
    }

    /// Two more blows follow the one under way, `beats` ms after it lands, and the hero stays for
    /// them. Returns when the first lands and when they let it go, from now.
    pub fn triple(&mut self, now: f64, beats: [f64; 2]) -> Option<(f64, f64)> {
        let Act::Attack {
            action: action @ 401..=409,
            start,
            ms,
            hold,
            pace,
            ..
        } = &mut self.act
        else {
            return None;
        };
        let (far, gap) = self.swung;
        let hit = *start + f64::from(pace.touch);
        let free = hit + beats[1] + rules::stroke::THROUGH_MS;
        *hold = (free - *start) as f32;
        *ms = ms.max(*hold);
        self.combo = Some(Combo {
            action: *action,
            hit,
            lands: beats.iter().rev().map(|beat| hit + beat).collect(),
            free,
            next: *start + gap,
            far,
        });
        Some((hit - now, free - now))
    }

    /// Something stops it: no more blows follow.
    pub fn break_off(&mut self, now: f64) {
        if self.combo.take().is_some()
            && let Act::Attack { start, hold, .. } = &mut self.act
        {
            *hold = (now - *start) as f32;
        }
    }

    /// Goes from one of three blows into the next. Returns how the last one left it.
    pub fn strike_again(&mut self, now: f64, db: &RoleDb, model: &mut Model) -> Option<Pose> {
        let combo = self.combo.as_ref()?;
        let Act::Attack { action, .. } = self.act else {
            self.combo = None;
            return None;
        };
        let Some(&land) = combo.lands.last().filter(|_| action == combo.action) else {
            self.combo = None;
            return None;
        };
        if now < combo.hit + ((land - combo.hit) * 0.3).min(rules::stroke::THROUGH_MS) {
            return None;
        }
        let left = self.pose(now, model, db);
        let combo = self.combo.as_mut()?;
        combo.lands.pop();
        combo.hit = land;
        let stance = model.stance();
        let first = match stance {
            610 | 673 => action - (action - 401) % 3,
            _ => rules::gear::thrust(stance),
        };
        let action = first + (action - 400) % 3;
        combo.action = action;
        let (last, free, next, far) = (combo.lands.is_empty(), combo.free, combo.next, combo.far);
        if let Some((_, was)) = &mut self.last_attack {
            *was = action;
        }
        let stroke = model.stroke(action);
        let met = stroke.meet(far, rules::skill::SWING_MS);
        let touch = (land - now).max(1.0) as f32;
        let windup = touch * 0.4;
        let ms = if last {
            (free - now) as f32
        } else {
            touch + 40.0
        };
        let frames = model.frames(&db.vfs, db, action) as f32;
        let strike = (stroke.strike + 1.0).min(frames - 1.0);
        let after = (((next - now) as f32 - ms) / (frames - strike)).clamp(24.0, SLOWEST_MS);
        let (lunge, _) = self.lunge(stroke, (self.facing, far), stance);
        self.act = Act::Attack {
            action,
            start: now,
            ms: ms + (frames - strike) * after,
            hold: (free - now) as f32,
            pace: Pace {
                first: [
                    (0.0, (stroke.start - windup / 22.0).max(0.0)),
                    (windup, stroke.start),
                    (touch, met.frame),
                    (touch + 30.0, stroke.strike),
                ],
                strike,
                ms,
                after,
                touch,
            },
            lunge,
        };
        self.note_clip(now, db, model);
        Some(left)
    }

    pub fn pose(&self, now: f64, model: &mut Model, db: &RoleDb) -> Pose {
        let flying = self.flying(now);
        let whirl = self.whirling(now);
        let spins = self.spinning(now);
        let mut upper = None;
        let mut mount_pose = None;
        let mut facing_deg = self.facing + self.veer;
        let (action, frame) = if !self.fly_from_jump
            && self.fly_height > 0.0
            && self.fly_height < FLY_HEIGHT
            && matches!(
                self.act,
                Act::Stand { .. }
                    | Act::Move { .. }
                    | Act::Attack { action: HOVER, .. }
                    | Act::Jump { action: JUMP, .. }
            ) {
            let t = self.fly_height / FLY_HEIGHT;
            // The bow's takeoff starts upright. Push off with the rising half of a jump.
            let (action, phase) = if flying && t < 0.5 {
                (JUMP, t)
            } else if flying {
                (TAKE_OFF, t)
            } else {
                (LAND, 1.0 - t)
            };
            (action, phase * model.frames(&db.vfs, db, action) as f32)
        } else if let Some(age) =
            whirl.filter(|&age| rules::skill::spun(age).is_none() && !self.dead())
        {
            // The deepest of a lunge.
            let t = LUNGE.0 + (LUNGE.1 - LUNGE.0) * (age / rules::skill::LEAP_MS) as f32;
            (403, t * model.frames(&db.vfs, db, 403) as f32)
        } else if spins && !self.dead() && model.clip(&db.vfs, db, SPIN).is_some() {
            // CRole::SetActionData forces action 912 for every living state while status 46 is set.
            let frames = model.frames(&db.vfs, db, SPIN).max(1) as f32;
            let turned = match (whirl, self.spin) {
                (Some(age), _) => rules::skill::spun(age).unwrap_or_default().fract(),
                (_, Some(deg)) => ((deg - self.facing) / 360.0).rem_euclid(1.0),
                _ => (now / rules::skill::VORTEX_SPIN_MS).fract() as f32,
            };
            if !self.mounted {
                facing_deg += turned * 360.0;
            }
            (SPIN, turned * frames)
        } else if let Some(turned) = self.twirled(now).filter(|_| !self.dead() && !self.mounted)
            && model.clip(&db.vfs, db, SPIN).is_some()
        {
            facing_deg += turned * 360.0;
            (SPIN, turned * model.frames(&db.vfs, db, SPIN).max(1) as f32)
        } else if let Some(Overlay {
            action: cast_action,
            start,
            ms,
            pace,
            aim,
        }) = self.cast_anim
            && matches!(self.act, Act::Move { .. })
            && now - start < f64::from(ms)
        {
            let elapsed = (now - start).max(0.0) as f32;
            let cast_frame = pace.frame(elapsed);
            if !self.mounted
                && let Act::Move { frame, action } = self.act
            {
                // Keep the legs running while cross-fading the torso, arms, and scythe.
                let fade_in = (ms * 0.14).clamp(40.0, 90.0);
                let fade_out = (ms * 0.30).clamp(120.0, 260.0);
                let weight = if elapsed < fade_in {
                    smooth(elapsed / fade_in)
                } else if elapsed > ms - fade_out {
                    smooth((ms - elapsed) / fade_out)
                } else {
                    1.0
                };
                upper = Some(UpperPose {
                    action: cast_action,
                    frame: cast_frame,
                    weight,
                    turn: aim - self.facing,
                });
                (action, frame)
            } else {
                (cast_action, cast_frame)
            }
        } else {
            let lowering = self.lowering.and_then(|l| l.at(now));
            let act = match self.act {
                Act::Move { .. } if self.step.is_some() => &Act::Stand { since: self.steady },
                _ => &self.act,
            };
            match *act {
                Act::Stand { .. } | Act::Gesture { .. }
                    if lowering.is_some()
                        && !self.mounted
                        && self.fly_height == 0.0
                        && model.clip(&db.vfs, db, LIE_DOWN).is_some() =>
                {
                    if !model.drawn {
                        model.put_away(&db.vfs, db, LIE_DOWN);
                    }
                    let last = model.frames(&db.vfs, db, LIE_DOWN).saturating_sub(1);
                    (LIE_DOWN, lowering.unwrap_or_default() * last as f32)
                }
                Act::Stand { since } => {
                    let battle = self.in_battle(now);
                    let hover = if battle { 502 } else { HOVER };
                    let (action, frame_ms) = if flying && model.clip(&db.vfs, db, hover).is_some() {
                        (hover, ATTACK_FRAME_MS)
                    } else if battle
                        // A rider's is its idle, which keeps its own pace.
                        && !self.mounted
                        && model.clip(&db.vfs, db, BATTLE_STAND).is_some()
                    {
                        (BATTLE_STAND, ATTACK_FRAME_MS)
                    } else {
                        let frames = model.frames(&db.vfs, db, STAND);
                        (STAND, role::stand_frame_ms(frames, STAND_MS))
                    };
                    let frames = model.frames(&db.vfs, db, action) as f32;
                    let frame = ((now - since) as f32 / frame_ms) % frames;
                    (action, frame.max(0.0))
                }
                Act::Move { .. } | Act::Jump { action: JUMP, .. }
                    if flying && model.clip(&db.vfs, db, 510).is_some() =>
                {
                    let frames = model.frames(&db.vfs, db, 510) as f32;
                    (510, (now as f32 / ATTACK_FRAME_MS) % frames)
                }
                Act::Move { frame, action } => (action, frame),
                Act::Jump {
                    action,
                    start,
                    frame_ms,
                    ..
                } => (action, (now - start) as f32 / frame_ms),
                Act::Pick { start, .. } => (PICK, (now - start) as f32 / PICK_FRAME_MS),
                Act::Gesture {
                    action,
                    since,
                    frames,
                } => {
                    // A change of gear makes the model anew.
                    if !model.drawn && !self.mounted {
                        model.put_away(&db.vfs, db, action);
                    }
                    let (age, count) = ((now - since).max(0.0), f64::from(frames));
                    let frame = if gesture_loop(action) == Some(action) {
                        (age / role::GESTURE_FRAME_MS) % count
                    } else {
                        (age / gesture_ms(action, frames)).min(1.0) * (count - 1.0)
                    };
                    (action, frame as f32)
                }
                Act::Dash {
                    action,
                    start,
                    frame_ms,
                    mount_stride,
                    ..
                } => {
                    if self.mounted
                        && let Some((stride, from, step)) = mount_stride
                        && let Some(clip) = model.clip(&db.vfs, db, stride)
                    {
                        let frame = from + (now - start).max(0.0) as f32 / step;
                        mount_pose = Some((stride, (frame % clip.frames.max(1) as f32).max(0.0)));
                    }
                    let from = if action == SHADOW_DASH {
                        DASH_FROM
                    } else {
                        0.0
                    };
                    (action, from + (now - start) as f32 / frame_ms)
                }
                Act::Attack {
                    action,
                    start,
                    pace,
                    ..
                } => {
                    // Only a bow has a shot of its own in the air; the rest would stand still.
                    let shot = flying && matches!(action, 401..=404) && model.stance() == 500;
                    (
                        if shot { 520 } else { action },
                        pace.frame((now - start) as f32),
                    )
                }
                Act::Dead { since } => {
                    let fell = model.frames(&db.vfs, db, DIE) as f32;
                    let frame = (now - since) as f32 / ATTACK_FRAME_MS;
                    if frame < fell {
                        (DIE, frame)
                    } else if model.clip(&db.vfs, db, LIE).is_some() {
                        let frames = model.frames(&db.vfs, db, LIE).max(1) as f32;
                        (LIE, (frame - fell) % frames)
                    } else {
                        (DIE, (fell - 1.0).max(0.0))
                    }
                }
            }
        };
        if let Some((_, through)) = self.cylinder.loading(now)
            && upper.is_none()
            && self.loads > 0.0
            && !(flying || spins)
            && model.stance() == rules::gear::PISTOL_STANCE
        {
            const FADE_MS: f64 = 200.0;
            let left = (1.0 - through) * rules::gear::Cylinder::LOAD_MS;
            let frames = model.frames(&db.vfs, db, role::LOADS) as f32;
            upper = Some(UpperPose {
                action: role::LOADS,
                frame: through as f32 * (frames - 1.0),
                weight: smooth(self.loads.min((left / FADE_MS) as f32)),
                turn: 0.0,
            });
        }
        let chain = self.chain.and_then(|chain| {
            let age = (now - chain.start) as f32;
            let phase = (age - chain.touch) / (chain.touch * 0.75);
            (phase.abs() < 1.0).then(|| role::Tip {
                at: chain.at,
                w: 1.0 - smooth(phase.abs()),
                high: Some(role::CHEST_HIGH),
                touch: Some(chain.on),
            })
        });
        for action in [Some(action), mount_pose.map(|(a, _)| a)]
            .into_iter()
            .flatten()
        {
            model.clip(&db.vfs, db, action);
        }
        let late = |f: &Fade| role::fade_weight((now - f.start) as f32, f.late);
        let fade = self
            .fade
            .filter(|f| now >= f.start && (!spins || whirl.is_some()) && upper.is_none())
            .filter(|f| f.weight(now).max(late(f)) > 0.0)
            .map(|f| (f.action, f.frame, f.weight(now)));
        // A steed that strides with its rider fades with it.
        let mount_blend = fade.filter(|_| self.mounted && mount_pose.is_none());
        if let Some((from, _, _)) = fade {
            model.clip(&db.vfs, db, from);
        }
        Pose {
            action,
            frame,
            facing_deg,
            feet: self.pos + self.lean + self.lag,
            lift: self.lift,
            ground: self.ground,
            scale: ROLE_SCALE,
            tip: self
                .tip
                .and_then(|(at, w)| {
                    let high = match upper.as_ref().map_or(action, |u| u.action) {
                        WHIRL => Some(role::WHIRL_HIGH),
                        DRAG => None,
                        _ => return None,
                    };
                    Some(role::Tip {
                        at,
                        w,
                        high,
                        touch: None,
                    })
                })
                .or_else(|| self.reeling(now))
                .or(chain),
            upper,
            mount: mount_pose,
            mount_blend,
            mount_offset: None,
            slid: [
                self.fade.map_or(Vec2::ZERO, |f| self.stands_at() - f.at),
                -self.lag,
            ],
            now: 0.0,
            began: self.fade.map(|f| f.start),
            late: self.fade.map_or(0.0, |f| late(&f)),
            turned: [self.turned, off_by(self.facing + self.veer, self.aim)],
            onto: fade.and(self.fade).map(|f| f.onto),
            poise: model.poise,
            drawn: model.drawn,
            fade,
            water: 0.0,
        }
    }

    /// Where the tip of its scythe is as it takes Mortal Drag's throw back.
    fn reeling(&self, now: f64) -> Option<role::Tip> {
        use rules::skill::{BLADE_FRAME_MS, hook_tip};
        let (at, w, since) = self.reeled?;
        let Act::Attack {
            action: DRAG,
            start,
            ms,
            pace,
            ..
        } = self.act
        else {
            return None;
        };
        if start != since {
            return None;
        }
        let out = |age: f32| {
            let frame = f64::from(pace.frame(age) - DRAG_SKIP);
            hook_tip(at.length(), frame * BLADE_FRAME_MS)
        };
        let age = (now - start) as f32;
        Some(role::Tip {
            at: at * (out(age) / out(0.0)),
            w: w * (1.0 - smooth(age / ms * 2.0 - 1.0)),
            high: None,
            touch: None,
        })
    }

    /// Where it would come down, in cells, if it broke off its jump here: under it, or the first
    /// place ahead it can stand on.
    pub fn below(&self, world: &World) -> Option<Vec2> {
        let Act::Jump {
            action: JUMP, to, ..
        } = self.act
        else {
            return None;
        };
        let here = world.cell_at(self.pos);
        let steps = (here.distance(to) * 4.0).ceil().max(1.0);
        (0..=steps as i32)
            .map(|k| here.lerp(to, k as f32 / steps))
            .find(|&at| world.walkable(cell(at)))
    }

    /// Breaks off its jump over `at`, still as high as it is, for a motion to carry on from.
    pub fn cut_jump(&mut self, at: Vec2, now: f64) {
        if let Act::Jump {
            action: JUMP,
            start,
            ms,
            frame_ms,
            heights: [from, _, top],
            ..
        } = self.act
        {
            self.leap = Some(Leap {
                start,
                ms,
                frame_ms,
                heights: [from, top],
                cut: now,
            });
        }
        self.halt();
        if matches!(self.mount_anim, Some(MountAnim::Drop(_))) {
            self.mount_anim = None;
        }
        self.cell = cell(at);
        self.act = Act::Stand { since: now };
    }

    /// The jump it broke off just now.
    pub fn leap(&self, now: f64) -> Option<Leap> {
        self.leap.filter(|l| l.cut == now)
    }

    /// Where a jump under way lands.
    pub fn jump_dest(&self) -> Option<Vec2> {
        match self.act {
            Act::Jump { to, .. } => Some(to),
            _ => None,
        }
    }

    /// Makes a dash under way land on `to`. Whether there is one.
    pub fn lands_on(&mut self, to: Vec2) -> bool {
        let Act::Dash { to: end, leap, .. } = &mut self.act else {
            return false;
        };
        (*end, *leap) = (to, leap.map(|(from, _)| (from, to)));
        true
    }

    /// Where a dash under way lands.
    pub fn dash_dest(&self) -> Option<Vec2> {
        match self.act {
            Act::Dash { to, .. } => Some(to),
            _ => None,
        }
    }

    /// The gesture held, or 0.
    pub fn posture(&self) -> u32 {
        match self.act {
            Act::Gesture { action, .. } => action,
            _ => 0,
        }
    }

    /// Plays a motion that holds it from nothing, facing `facing` degrees.
    pub fn play(&mut self, now: f64, action: u32, facing: f32, db: &RoleDb, model: &mut Model) {
        self.halt();
        self.face(facing);
        self.last_battle = Some(now);
        let ms = model.frames(&db.vfs, db, action) as f32 * ATTACK_FRAME_MS;
        if ms > 0.0 && !self.airborne() {
            self.act = Act::motion(action, now, ms, 0.0);
        }
    }

    /// Lands from a Fatal Strike in battle stand (`CRole::CtrlAction`).
    pub fn fatal_attack(&mut self, now: f64, facing: f32) {
        self.halt();
        self.face(facing);
        self.last_battle = Some(now);
    }

    /// The sprites a jump goes over, each with whether the hero is still or already behind it.
    pub fn sides(&self, now: f64) -> impl Iterator<Item = (usize, bool)> {
        self.passing(now)
            .map(|(p, since)| (p.sprite, p.behind == (since < 0.0)))
    }

    /// How much of the hero shows as a jump passes a gate's front.
    pub fn shown(&self, now: f64) -> f32 {
        self.passing(now)
            .find(|(p, _)| p.through)
            .map_or(1.0, |(_, since)| (since.abs() / GATE_MS).min(1.0))
    }

    /// The walls of the jump it is in, and the ms since it passed each.
    fn passing(&self, now: f64) -> impl Iterator<Item = (&Pass, f32)> {
        let jump = match self.act {
            Act::Jump {
                action: JUMP,
                start,
                ms,
                ..
            } => Some(((now - start) as f32, ms)),
            _ => None,
        };
        let passes = self.passes.iter();
        passes.filter_map(move |p| jump.map(|(age, ms)| (p, age - p.at * ms)))
    }

    pub fn visual_cell(&self, world: &World) -> IVec2 {
        world.world_to_cell(self.pos)
    }
}

impl Pose {
    /// A role standing at `feet` in `(action, frame)` with nothing blended in.
    pub fn still(feet: Vec2, ground: f32, facing_deg: f32, (action, frame): (u32, f32)) -> Self {
        Self {
            action,
            frame,
            facing_deg,
            feet,
            ground,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::tests::flat_world;

    /// One frame of a held cursor: plans, then walks a tenth of a cell.
    fn steer(hero: &mut Hero, world: &World, cursor: Vec2) {
        hero.walk_to_point(cursor);
        let (to, range) = hero.goal.take().unwrap();
        hero.plan(world, to, range, 0.0);
        world::advance(&mut hero.pos, &mut hero.leg, &mut hero.route, 0.1);
        hero.cell = world.world_to_cell(hero.pos);
    }

    fn off(hero: &Hero, cells: Vec2) -> Vec2 {
        hero.pos + rules::geo::screen(cells)
    }

    /// A frame of 16 ms with the cursor held `off` cells from the hero, where the camera that
    /// follows it keeps it; it runs a cell each 100 ms, as fast as the server lets it.
    fn run_held(hero: &mut Hero, world: &World, off: Vec2, now: f64) {
        hero.walk_to_point(hero.pos.round() + rules::geo::screen(off));
        hero.look_ahead(world, now);
        if let Some((to, range)) = hero.goal.take() {
            hero.plan(world, to, range, now);
        }
        if !hero.route.is_empty() {
            let from = hero.pos;
            world::advance(&mut hero.pos, &mut hero.leg, &mut hero.route, 0.16);
            hero.collide(world, from, now);
        }
        hero.cell = world.world_to_cell(hero.pos);
    }

    #[test]
    fn a_horse_called_in_mid_air_shows_only_on_open_ground_before_the_landing() {
        let mut world = flat_world(60);
        let called = |world: &World| {
            let mut hero = Hero::new(world, IVec2::new(20, 30), Profession(10), 1);
            let to = Vec2::new(34.0, 30.0);
            hero.act = Act::Jump {
                action: JUMP,
                landing: None,
                origin: hero.pos,
                to,
                start: 0.0,
                ms: 600.0,
                frame_ms: 30.0,
                heights: [0.0, 0.0, 100.0],
                round: None,
            };
            hero.follow(200.0, world);
            hero.begin_air_mount(200.0, world);
            hero
        };
        let seen = |hero: &mut Hero, world: &World| -> Vec<(IVec2, f32)> {
            (200..600)
                .step_by(10)
                .map(|now| {
                    hero.follow(f64::from(now), world);
                    let Some(MountAnim::Drop(drop)) = hero.mount_anim else {
                        panic!("expected MountAnim::Drop");
                    };
                    let (off, alpha) = hero.arrival(&drop, f64::from(now));
                    (world.world_to_cell(hero.pos + off), alpha)
                })
                .collect()
        };
        let run = seen(&mut called(&world), &world);
        assert!(run.iter().all(|&(_, alpha)| alpha == 1.0));

        // A wall or a gap across the way, ending three cells, then one, before the landing.
        for last in [30, 33] {
            for x in 24..=last {
                for y in 0..60 {
                    world.set_blocked([x, y], true);
                }
            }
            let run = seen(&mut called(&world), &world);
            assert!(run.iter().any(|&(_, alpha)| alpha == 0.0));
            for (cell, alpha) in &run {
                assert!(
                    *alpha == 0.0 || cell.x > last && world.walkable(*cell),
                    "{cell} at {alpha}"
                );
            }
            assert!(run.windows(2).all(|w| w[0].1 <= w[1].1));
            assert!(run.last().unwrap().1 > 0.7, "it is there to land on");
        }
    }

    #[test]
    fn another_players_hero_far_behind_hurries_to_catch_up() {
        let world = flat_world(160);
        let mut hero = Hero::new(&world, IVec2::splat(80), Profession(10), 1);
        let route_to = |hero: &mut Hero, cells: i32| {
            let to = world.cell_to_world(IVec2::new(80 + cells, 80));
            hero.walk_to_point(to);
            let (to, range) = hero.goal.take().unwrap();
            hero.plan(&world, to, range, 0.0);
        };
        route_to(&mut hero, 4);
        assert_eq!(hero.catch_up(), 1.0, "our own goes at its own pace");
        hero.remote = true;
        assert!(hero.catch_up() > 1.0);
        route_to(&mut hero, 1);
        assert_eq!(hero.catch_up(), 1.0, "a step behind is its own pace");
        route_to(&mut hero, 19);
        assert_eq!(hero.catch_up(), CATCH_UP_MAX);
    }

    #[test]
    fn the_server_takes_every_step_of_a_cursor_wiggled_then_held_off_the_axes() {
        const SAVINGS_MS: f64 = 2000.0;
        // Right, a little up and right, up and left, and steeply down on the screen.
        for way in [
            Vec2::new(3.0, -3.0),
            Vec2::new(3.0, -2.6),
            Vec2::new(-3.0, -1.0),
            Vec2::new(0.5, 3.0),
        ] {
            let world = flat_world(160);
            let mut hero = Hero::new(&world, IVec2::splat(80), Profession(10), 1);
            let (mut sent, mut savings, mut walk) =
                (hero.cell, SAVINGS_MS, rules::geo::Walk::default());
            // Quickly to and fro across the way, then still: the camera follows, so the hero
            // keeps going.
            let across = Vec2::new(-way.y, way.x).normalize() * 1.5;
            let wiggle = (0..120).map(|i| if i / 4 % 2 == 0 { across } else { -across });
            for (i, off) in wiggle.chain(std::iter::repeat_n(way, 600)).enumerate() {
                run_held(&mut hero, &world, off, i as f64 * 16.0);
                savings = (savings + 16.0).min(SAVINGS_MS);
                if hero.cell != sent {
                    let (cost, next) = walk.step(sent, hero.cell, 100.0);
                    assert!(savings >= cost, "{way}: turned back at frame {i}");
                    (savings, walk, sent) = ((savings - cost).min(SAVINGS_MS), next, hero.cell);
                }
            }
            assert!(world::cells_between(world.cell_to_world(IVec2::splat(80)), hero.pos) > 50.0);
        }
    }

    #[test]
    fn a_cursor_wobbling_at_its_feet_leaves_it_still() {
        let world = flat_world(16);
        let mut hero = Hero::new(&world, IVec2::splat(8), Profession(10), 1);
        let stand = hero.pos;
        for cells in [
            (0.2, 0.0),
            (0.15, 0.15),
            (0.0, -0.2),
            (-0.1, 0.2),
            (-0.15, -0.15),
        ] {
            let cursor = off(&hero, Vec2::from(cells));
            for _ in 0..5 {
                steer(&mut hero, &world, cursor);
                assert_eq!(hero.pos, stand, "{cells:?}");
                assert!(hero.route.is_empty());
            }
        }
    }

    #[test]
    fn a_cursor_a_little_off_its_feet_is_a_step() {
        let world = flat_world(16);
        let mut hero = Hero::new(&world, IVec2::splat(8), Profession(10), 1);
        let cursor = off(&hero, Vec2::new(0.3, 0.0));
        for _ in 0..10 {
            steer(&mut hero, &world, cursor);
        }
        assert_eq!(hero.pos, cursor);
        assert!(hero.route.is_empty());
    }

    #[test]
    fn a_cursor_kept_close_ahead_walks_it_on_and_closer_stops_it() {
        let world = flat_world(32);
        let mut hero = Hero::new(&world, IVec2::splat(16), Profession(10), 1);
        let start = hero.pos;
        // The camera follows the hero, so a still mouse stays the same way off it.
        for _ in 0..30 {
            let cursor = off(&hero, Vec2::new(0.35, 0.0));
            steer(&mut hero, &world, cursor);
            assert!(!hero.route.is_empty());
        }
        assert!(world::cells_between(start, hero.pos) > 2.9);

        // Moved in nearer, it ends the step it's on and stays.
        for _ in 0..8 {
            let cursor = off(&hero, Vec2::new(0.2, 0.0));
            steer(&mut hero, &world, cursor);
        }
        let stand = hero.pos;
        for _ in 0..10 {
            let cursor = off(&hero, Vec2::new(0.2, 0.0));
            steer(&mut hero, &world, cursor);
            assert_eq!(hero.pos, stand);
        }
    }

    #[test]
    fn a_cursor_brought_onto_a_walking_hero_stops_it() {
        let world = flat_world(32);
        let mut hero = Hero::new(&world, IVec2::splat(16), Profession(10), 1);
        let far = off(&hero, Vec2::new(5.0, 0.0));
        for _ in 0..3 {
            steer(&mut hero, &world, far);
        }
        let cursor = off(&hero, Vec2::new(-0.1, 0.1));
        let at = hero.pos;
        steer(&mut hero, &world, cursor);
        assert_eq!(hero.pos, at);
        assert!(hero.route.is_empty());
    }
}
