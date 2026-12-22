use std::collections::VecDeque;
use std::f32::consts::{PI, SQRT_2};

use data::Item;
use glam::{IVec2, Vec2};
use tq::Vfs;

use crate::monster::Rng;
use crate::role::{self, Model, Pose, ROLE_SCALE, RoleDb, UpperPose, facing, turn};
use crate::skill::Skill;
use crate::world::{self, Body, GAP, JUMP_RANGE, World};

const STAND: u32 = 100;
/// `CRole::WalkSwitchFoot`: each step changes foot, left (110) then right (111).
const WALK: [u32; 2] = [110, 111];
const RUN: [u32; 2] = [120, 121];
pub const JUMP: u32 = 130;
/// `CRole::Charge`: a mounted dash, looped while the charge is held.
const CHARGE: u32 = 713;
const PICK: u32 = 280;
const HURT: u32 = 320;
/// `CRole::DieNormal`: falls (330), then lies (331).
const DIE: u32 = 330;
const LIE: u32 = 331;
/// `CHero::ProcessReborn`: the body lies 3 s before it's a ghost.
pub use rules::hero::{GHOST_MS, SIT};
const BATTLE_STAND: u32 = 300;
/// What a hero does first in the game.
pub const FIRST_MOVES: [u32; 7] = [STAND, WALK[0], WALK[1], RUN[0], RUN[1], JUMP, BATTLE_STAND];
const STAND_MS: f32 = 66.0;
const PICK_FRAME_MS: f32 = 33.0;
const ATTACK_FRAME_MS: f32 = 33.0;
const GESTURE_FRAME_MS: f32 = 33.0;
/// The frame a bow looses on.
const DRAW_FRAME: f32 = 24.0;
const BATTLE_MS: f64 = 10_000.0;
/// Ground cells one walk or run clip covers: Conquer's step left, right, up or down the
/// screen, which crossed a cell corner to corner.
pub const CELLS_PER_CLIP: f32 = SQRT_2;
/// The shortest walk (in cells) to a held or clicked point.
const NUDGE: f32 = 0.5;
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
            walk: 2.5,
            run: 2.0,
            run_bonus: 1.0,
            ride_walk: CELLS_PER_CLIP,
            ride_run: 2.0,
            steed: None,
            charge: rules::gear::CHARGE_PACE,
            frame_ms: 25.0,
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
        to: IVec2,
        start: f64,
        ms: f32,
        frame_ms: f32,
        /// Bridge heights at take-off, landing and the top of the arc.
        heights: [f32; 3],
    },
    Pick {
        start: f64,
        ms: f32,
    },
    Gesture {
        action: u32,
        since: f64,
        frames: f32,
    },
    /// Holds the hero for `hold` ms; what's left of `ms` is for show, and any order ends it.
    Attack {
        action: u32,
        start: f64,
        ms: f32,
        hold: f32,
        pace: Pace,
    },
    Dash {
        action: u32,
        origin: Vec2,
        to: IVec2,
        /// The cells it leaps from and onto, over what stands between.
        leap: Option<(IVec2, IVec2)>,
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

/// How a clip is played: to frame `strike` in `ms`, then a frame each `after` ms.
#[derive(Clone, Copy)]
struct Pace {
    strike: f32,
    ms: f32,
    after: f32,
}

impl Pace {
    const PLAIN: Self = Self {
        strike: 0.0,
        ms: 0.0,
        after: ATTACK_FRAME_MS,
    };

    fn frame(self, age: f32) -> f32 {
        if age < self.ms {
            self.strike * age / self.ms
        } else {
            self.strike + (age - self.ms) / self.after
        }
    }
}

/// The frame a melee swing's weapon gets to its target on, read off each clip as drawn: men
/// and women (`look` 1 and 2) swing the same weapon differently.
fn strike_frame(stance: u32, look: u32, action: u32) -> f32 {
    let (women, men) = match stance {
        0 => ([18, 7, 6], [12, 8, 9]),
        420 | 421 | 742 => ([11, 16, 15], [12, 10, 17]),
        450 | 460 => ([15, 17, 6], [9, 13, 5]),
        400..490 => ([8, 5, 8], [9, 13, 5]),
        490 => ([6, 9, 8], [10, 10, 14]),
        511 => ([9, 6, 21], [9, 6, 21]),
        510 | 540 => ([17, 18, 20], [25, 17, 18]),
        530..=580 => ([6, 13, 13], [7, 13, 25]),
        601 => ([10, 15, 12], [11, 15, 12]),
        610 | 673 => ([6, 6, 4], [6, 6, 4]),
        620..630 => ([13, 11, 16], [12, 20, 16]),
        672 => ([8, 13, 14], [16, 6, 16]),
        674 => ([8, 6, 8], [8, 6, 8]),
        675 => ([11, 8, 7], [11, 8, 7]),
        678 => ([8, 6, 7], [8, 6, 7]),
        679 => ([8, 8, 7], [8, 8, 7]),
        699 => ([9, 9, 11], [10, 9, 12]),
        740..760 => ([8, 5, 8], [13, 10, 8]),
        _ => ([9, 9, 8], [6, 7, 6]),
    };
    let clips: [u8; 3] = if look < 3 { women } else { men };
    f32::from(clips[(action.max(401) as usize - 401) % 3])
}

// CRole::Emotion transitions cool, sit and lie down to looping clips.
fn gesture_loop(action: u32) -> Option<u32> {
    match action {
        230 | 231 => Some(231),
        SIT => Some(SIT),
        270 | 271 => Some(271),
        _ => None,
    }
}

pub use rules::hero::{Profession, Stats};

/// How a far trip goes: at the hero's own pace, jumping cell to cell, or at a charge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Travel {
    Run,
    Leap,
    Charge,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MountAnim {
    /// Mid-air mount: horse gallops in underneath while rider drops from jump arc onto saddle.
    Air,
    /// Vault onto a parked steed: horse stays planted while rider leaps onto its back.
    Vault,
}

/// Smooth mount transition state (air drop or vault onto a parked steed).
#[derive(Clone, Copy)]
struct MountDrop {
    kind: MountAnim,
    /// Initial screen offset from the hero's ground position to the horse.
    lead: Vec2,
    /// Initial screen offset from the steed to the rider's starting position (for `Vault`).
    rider_lead: Vec2,
    start: f64,
    /// Duration of the transition before the saddle settle bounce.
    duration: f32,
    /// Remaining jump time when mounting started (`Air` only).
    jump_rem: f32,
    /// Rider's height above ground when mounting started (`Air` only).
    start_arc: f32,
    /// Where the jump lands (`Air` only).
    landing: Vec2,
    /// How far before the landing the horse's way is open ground, in pixels (`Air` only).
    open: f32,
    mount_action: u32,
}

const MOUNT_DROP_MIN_MS: f32 = 240.0;
const MOUNT_DROP_SETTLE_MS: f32 = 200.0;
const MOUNT_DROP_SPEED: f32 = 0.44;
const MOUNT_DROP_MIN_DIST: f32 = 110.0;
const MOUNT_DROP_MAX_DIST: f32 = 220.0;
/// How much of its way the horse takes to fade in where the way opens.
const MOUNT_DROP_FADE_DIST: f32 = 90.0;
const VAULT_MOUNT_MS: f32 = 380.0;
const DISMOUNT_HOP_MS: f32 = 340.0;

pub struct Hero {
    pub name: String,
    pub profession: Profession,
    /// `Look::body`.
    pub body: u32,
    /// Client `playerface` ID; 0 uses the default for `body`.
    pub face: u16,
    /// Hair style (`color * 100 + style`); 0 uses `rules::hero::HAIR`.
    pub hair: u32,
    pub spouse: Option<String>,
    pub level: u32,
    pub hp: u32,
    pub mp: u32,
    /// `CHero::m_nXp` (0..=100) and the 20 s `STATUS_XPFULL` ready window.
    pub xp: u32,
    pub xp_ready_until: f64,
    pub xp_ready_since: f64,
    pub effects: net::Effects,
    pub infamy: net::Infamy,
    pub pk_mode: net::PkMode,
    pub fly_until: f64,
    pub flurry_until: f64,
    pub vortex_until: f64,
    pub defensive_stance: Option<(u32, f64)>,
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
    mount_drop: Option<MountDrop>,
    /// Start time and lateral side sign (`+1` or `-1`) for the dismount hop-off.
    dismount_hop: Option<(f64, f32)>,
    pub vigor: u32,
    /// When the server last changed `vigor`, when the hero last stepped, struck or cast, and
    /// the vigor the bar shows, which eases to the vigor there is.
    pub vigor_at: f64,
    pub busy_at: f64,
    pub vigor_shown: f32,
    pub max_vigor: u32,
    pub mount_speed: f32,
    pub(crate) movement: Movement,
    pub r_weapon_scale: f32,
    pub exp: u64,
    pub skills: Vec<Skill>,
    pub subclasses: net::Subclasses,
    pub tree: net::Tree,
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
    combo: Option<(f64, u32, f64)>,
    last_attack: Option<(f64, u32)>,
    last_battle: Option<f64>,
    /// A walk order not yet routed: a point, and how many cells short of it will do.
    goal: Option<(Vec2, i32)>,
    /// A minimap order not yet routed: a point, and whether to get there by jumps.
    far: Option<(Vec2, bool)>,
    /// Cells of the way a jumping trip still has to cover.
    hops: VecDeque<IVec2>,
    route: VecDeque<Vec2>,
    /// Where the walk toward the route's next point began, and that point.
    leg: (Vec2, Vec2),
    /// Where another hero was still walking to as it swung: it slides there meanwhile.
    settle: Option<Vec2>,
    /// The cell the last A* search went to, so steering within it doesn't search again.
    searched: Option<(IVec2, i32)>,
    chasing: Option<(IVec2, i32)>,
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
    /// Passing through heroes and NPCs, with no way round them.
    phasing: bool,
    /// When it next looks whether someone has come into its way.
    next_look: f64,
    /// Since when it has stood deep in another role.
    stacked: Option<f64>,
    queued_jump: Option<IVec2>,
    /// Charges rather than gallops while mounted with vigor.
    charge: bool,
    queued_turn: Option<f32>,
    /// Cast animation drawn over movement without stopping the hero (e.g. BloodyScythe).
    cast_anim: Option<(u32, f64, f32)>,
    /// Most recent mounted stride `(action, frame, step_ms, at)` so a dash can carry it on
    /// even after `halt()` drops `Act::Move` earlier in the same frame.
    last_mount_stride: Option<(u32, f32, f32, f64)>,
    foot: usize,
    lift: f32,
    ground: f32,
    /// How strongly an aura shows, and the ground point it shows at.
    aura: (f32, Vec2),
    /// The aura on, and when it came on.
    aura_on: (Option<u32>, f64),
    last_update: f64,
    xp_tick: f64,
    pub xp_shown: f32,
    /// The clip and frame shown at the last update.
    shown: Option<(u32, f32)>,
    /// The clip it left `(action, frame)`, when, and over how long (ms) it fades out.
    fade: Option<(u32, f32, f64, f32)>,
}

impl Hero {
    pub fn new(world: &World, cell: IVec2, profession: Profession, level: u32) -> Self {
        let mut hero = Self::unplaced(profession, level);
        hero.blink(world, cell, 0.0);
        hero
    }

    pub fn unplaced(profession: Profession, level: u32) -> Self {
        let mut hero = Self {
            name: "Hero".into(),
            profession,
            body: 3,
            face: 0,
            hair: 0,
            spouse: None,
            level,
            hp: 0,
            mp: 0,
            xp: 0,
            xp_ready_until: 0.0,
            xp_ready_since: 0.0,
            effects: net::Effects::default(),
            infamy: net::Infamy::default(),
            pk_mode: net::PkMode::default(),
            fly_until: 0.0,
            flurry_until: 0.0,
            vortex_until: 0.0,
            defensive_stance: None,
            haste_until: 0.0,
            haste_scale: 1.0,
            pace: 1.0,
            mounted: false,
            remote: false,
            stepped_at: 0.0,
            speed: 0.0,
            wait_dismount: false,
            mount_drop: None,
            dismount_hop: None,
            vigor: 1000,
            vigor_at: 0.0,
            busy_at: 0.0,
            vigor_shown: 1000.0,
            max_vigor: 1000,
            mount_speed: 1.0,
            movement: Movement::default(),
            r_weapon_scale: 1.0,
            exp: 0,
            skills: Vec::new(),
            subclasses: Default::default(),
            tree: Default::default(),
            died: None,
            ghost: false,
            cell: IVec2::ZERO,
            pos: Vec2::ZERO,
            run: true,
            facing: 0.0,
            aim: 0.0,
            act: Act::Stand { since: 0.0 },
            combo: None,
            last_attack: None,
            last_battle: None,
            goal: None,
            far: None,
            hops: VecDeque::new(),
            route: VecDeque::new(),
            leg: (Vec2::NAN, Vec2::NAN),
            settle: None,
            searched: None,
            chasing: None,
            bodies: Vec::new(),
            seed: 0,
            planned: None,
            wedged: None,
            pause: None,
            phasing: false,
            next_look: 0.0,
            stacked: None,
            queued_jump: None,
            charge: false,
            queued_turn: None,
            cast_anim: None,
            last_mount_stride: None,
            foot: 0,
            lift: 0.0,
            ground: 0.0,
            aura: (0.0, Vec2::ZERO),
            aura_on: (None, f64::NEG_INFINITY),
            last_update: 0.0,
            xp_tick: 0.0,
            xp_shown: 0.0,
            shown: None,
            fade: None,
        };
        let s = hero.stats([]);
        hero.hp = s.max_hp;
        hero.mp = s.max_mp;
        hero
    }

    pub fn sync_xp(&mut self, xp: u32, ready_until: f64, now: f64) {
        // An early server tick already paid for the interval we're predicting.
        if xp > self.xp || xp == 0 && self.xp > 0 {
            self.xp_tick = now;
        }
        // Confirmation may adjust the deadline, but must not replay the ready flash.
        if ready_until > now && !self.xp_ready(now) {
            self.xp_ready_since = ready_until - crate::skill::XP_WINDOW_MS;
        }
        self.xp = xp;
        self.xp_ready_until = ready_until;
    }

    fn xp_progress(&self, now: f64) -> f32 {
        let fraction = ((now - self.xp_tick) / crate::skill::XP_TICK_MS).clamp(0.0, 1.0);
        (self.xp as f32 + fraction as f32) / crate::skill::XP_MAX as f32
    }

    pub fn xp_ready(&self, now: f64) -> bool {
        now < self.xp_ready_until
    }

    /// Adds XP toward 100 (`CHero::IncXp`); reaching 100 opens the 20 s `XPFULL` window.
    pub fn add_xp(&mut self, amount: u32, now: f64) {
        if self.xp_ready(now) || amount == 0 {
            return;
        }
        self.xp = (self.xp + amount).min(crate::skill::XP_MAX);
        if self.xp >= crate::skill::XP_MAX {
            self.xp_ready_since = now;
            self.xp_ready_until = now + crate::skill::XP_WINDOW_MS;
        }
    }

    pub fn consume_xp(&mut self, now: f64) {
        self.xp = 0;
        self.xp_ready_until = 0.0;
        self.xp_tick = now;
        self.xp_shown = 0.0;
    }

    pub fn flying(&self, now: f64) -> bool {
        now < self.fly_until
    }

    pub fn vortex(&self, now: f64) -> bool {
        now < self.vortex_until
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
        let left: f32 = std::iter::once(self.pos)
            .chain(self.route.iter().copied())
            .zip(self.route.iter().copied())
            .map(|(a, b)| world::cells_between(a, b))
            .sum();
        (1.0 + (left - BEHIND).max(0.0) * CATCH_UP).min(CATCH_UP_MAX)
    }

    /// Haste and the steed bonus do not stack.
    fn own_speed(&self, now: f64) -> f32 {
        if self.mounted && self.vigor > 0 && (self.running(now) || self.charging()) {
            self.haste(now)
                .max(self.movement.steed.unwrap_or(self.mount_speed).max(1.0))
                * self.pace
        } else if !self.mounted && self.running(now) {
            self.haste(now) * self.pace * self.movement.run_bonus
        } else {
            self.haste(now) * self.pace
        }
    }

    /// Mounted jumps spend vigor by the cell.
    fn affords_jump(&self, to: IVec2) -> bool {
        !self.mounted
            || self.vigor >= rules::gear::JUMP_VIGOR * (to - self.cell).abs().max_element() as u32
    }

    pub fn is_moving(&self) -> bool {
        matches!(
            self.act,
            Act::Move { .. } | Act::Jump { .. } | Act::Dash { .. }
        )
    }

    pub fn blink(&mut self, world: &World, cell: IVec2, now: f64) {
        let h = world.stacked(cell) as f32;
        self.cell = cell;
        self.pos = world.cell_to_world(cell);
        self.act = Act::Stand { since: now };
        self.halt();
        self.queued_turn = None;
        self.lift = h;
        self.ground = h;
        self.last_update = now;
        self.last_mount_stride = None;
        (self.shown, self.fade) = (None, None);
        self.clear_mount_state();
    }

    pub fn teleport(&mut self, world: &World, cell: IVec2, now: f64) {
        self.blink(world, cell, now);
        self.combo = None;
        self.last_attack = None;
        self.last_battle = None;
        self.r_weapon_scale = 1.0;
    }

    pub fn stats<'a>(&self, worn: impl IntoIterator<Item = &'a Item>) -> Stats {
        rules::hero::stats(
            self.profession,
            self.level,
            worn,
            &self.subclasses,
            &self.tree,
        )
    }

    fn next_exp(&self) -> u64 {
        rules::hero::level_exp(self.level)
    }

    pub fn exp_ratio(&self) -> f32 {
        (self.exp as f64 / self.next_exp() as f64).clamp(0.0, 1.0) as f32
    }

    pub fn clamp_vitals(&mut self, stats: &Stats) {
        self.hp = self.hp.min(stats.max_hp);
        self.mp = self.mp.min(stats.max_mp);
    }

    pub fn busy(&self) -> bool {
        let acting = match self.act {
            Act::Stand { .. } => false,
            Act::Gesture { action, .. } => gesture_loop(action).is_none(),
            _ => self.held(self.last_update),
        };
        acting || self.ordered()
    }

    /// Whether the hero is held in an action that stops a moving cast (jumping, dashing, attacking).
    pub fn busy_in_place(&self) -> bool {
        match self.act {
            Act::Stand { .. } | Act::Move { .. } => false,
            Act::Gesture { action, .. } => gesture_loop(action).is_none(),
            _ => self.held(self.last_update),
        }
    }

    /// Plays a cast animation over movement without stopping the hero.
    pub fn cast_overlay(
        &mut self,
        now: f64,
        action: u32,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> f32 {
        self.last_battle = Some(now);
        let frames = model.frames(vfs, db, action) as f32;
        let ms = frames * ATTACK_FRAME_MS;
        self.cast_anim = Some((action, now, ms));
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

    /// Whether it has somewhere to go.
    fn ordered(&self) -> bool {
        self.goal.is_some()
            || self.far.is_some()
            || !self.hops.is_empty()
            || !self.route.is_empty()
            || self.queued_jump.is_some()
    }

    /// Where a jump or dash ends, else where it stands.
    pub fn landing(&self) -> IVec2 {
        match self.act {
            Act::Jump { to, .. } | Act::Dash { to, .. } => to,
            _ => self.cell,
        }
    }

    pub fn airborne(&self) -> bool {
        matches!(self.act, Act::Jump { .. })
    }

    /// Starts the grounded horse arrival transition while the hero is mid-jump.
    pub fn begin_air_mount(&mut self, now: f64, world: &World) {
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
        let end = world.cell_to_world(to);
        let delta = end - origin;
        let dir = if delta.length_squared() > 1.0 {
            delta.normalize()
        } else {
            let rad = self.facing.to_radians();
            Vec2::new(rad.sin(), -rad.cos())
        };
        let dist = (duration * MOUNT_DROP_SPEED).clamp(MOUNT_DROP_MIN_DIST, MOUNT_DROP_MAX_DIST);
        // Back from the landing to the middle of the last cell it could have come through.
        let back = end - dir * (end.distance(self.pos) + dist);
        let reach = world.reach(end, back);
        let open = if reach >= 1.0 {
            f32::INFINITY
        } else {
            let half = 0.5 / world::cells_between(end, back);
            end.distance(back) * (reach - half).max(0.0)
        };
        self.mount_drop = Some(MountDrop {
            kind: MountAnim::Air,
            lead: -dir * dist,
            rider_lead: Vec2::ZERO,
            start: now,
            duration,
            jump_rem: rem,
            start_arc: (self.lift - self.ground).max(0.0),
            landing: end,
            open,
            mount_action: CHARGE,
        });
        self.dismount_hop = None;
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

    /// Starts a vault onto a stationary parked steed at the hero's new `self.pos`.
    pub fn begin_vault_mount(&mut self, now: f64, from_pos: Vec2, steed_facing: f32) {
        self.facing = steed_facing;
        self.aim = steed_facing;
        self.mount_drop = Some(MountDrop {
            kind: MountAnim::Vault,
            lead: Vec2::ZERO,
            rider_lead: from_pos - self.pos,
            start: now,
            duration: VAULT_MOUNT_MS,
            jump_rem: 0.0,
            start_arc: 0.0,
            landing: self.pos,
            open: f32::INFINITY,
            mount_action: STAND,
        });
        self.dismount_hop = None;
    }

    /// Starts a brief weighty side-saddle hop down off the steed after dismounting.
    pub fn begin_dismount_hop(&mut self, now: f64) {
        self.dismount_hop = Some((now, 1.0));
    }

    pub fn clear_mount_drop(&mut self) {
        self.mount_drop = None;
    }

    pub fn clear_mount_state(&mut self) {
        self.wait_dismount = false;
        self.mount_drop = None;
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
        let hops = self.hops.iter().map(|&c| world.cell_to_world(c));
        self.route.iter().copied().chain(hops).collect()
    }

    /// Steady height above the lifted feet for overhead name and speech bubble, measured across
    /// bodies 1..=4 so animations (quiver reach, mounted charge) never bounce the label.
    pub fn bubble_world_pos(&self) -> Vec2 {
        let mounted = self.mounted && !(self.airborne() && self.mount_drop.is_some());
        let height = match (mounted, &self.act) {
            (true, Act::Jump { .. }) => 214.0,
            (true, Act::Gesture { action: SIT, .. }) => 130.0,
            (true, _) => 180.0,
            (false, Act::Jump { .. }) => 150.0,
            (false, Act::Gesture { action: SIT, .. }) => 85.0,
            (
                false,
                Act::Gesture {
                    action: 270 | 271, ..
                },
            ) => 70.0,
            (false, _) => 128.0,
        };
        self.pos - Vec2::new(0.0, self.lift + height)
    }

    pub fn dir(&self) -> u8 {
        role::dir(self.facing)
    }

    pub fn facing(&self) -> f32 {
        self.facing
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
        self.hops = cells.into();
    }

    pub fn walk_to(&mut self, world: &World, target: IVec2) {
        self.travel_to(world.cell_to_world(target), Travel::Run);
    }

    /// Jumps toward `target`, as far as the ground allows.
    pub fn jump_to(&mut self, target: IVec2) {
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

    pub fn gesture(
        &mut self,
        action: u32,
        now: f64,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> bool {
        if (self.mounted && action != SIT)
            || self.vortex(now)
            || matches!(self.act, Act::Jump { .. } | Act::Dash { .. })
            || self.held(now) && matches!(self.act, Act::Attack { .. })
            || matches!(self.act, Act::Gesture { action: current, .. } if current == action)
        {
            return false;
        }
        let Some(clip) = model.clip(vfs, db, action) else {
            return false;
        };
        self.halt();
        self.queued_turn = None;
        self.act = Act::Gesture {
            action,
            since: now,
            frames: clip.frames as f32,
        };
        true
    }

    /// Falls dead where it stands.
    pub fn die(&mut self, now: f64) {
        self.halt();
        self.queued_turn = None;
        self.consume_xp(now);
        self.clear_mount_state();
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

    pub fn revive_ms(&self, now: f64) -> Option<u32> {
        let left = self.died? + f64::from(net::REVIVE_MS) - now;
        self.ghost.then_some(left.max(0.0).ceil() as u32)
    }

    pub fn dead(&self) -> bool {
        self.died.is_some()
    }

    pub fn defend(
        &mut self,
        now: f64,
        dodge_facing: Option<f32>,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) {
        // CMsgInteract::Process keeps ongoing movement and attacks on a zero-damage blow.
        if matches!(self.act, Act::Stand { .. }) && !self.dead() && !self.vortex(now) {
            let (action, direction) = dodge_facing.map_or((461, self.facing), |dir| (310, dir));
            self.play(now, action, direction, vfs, db, model);
        }
    }

    /// Flinches at a blow, if standing; it can strike back or walk off at once.
    pub fn flinch(&mut self, now: f64, vfs: &Vfs, db: &RoleDb, model: &mut Model) {
        if matches!(self.act, Act::Stand { .. }) && !self.ghost && !self.vortex(now) {
            let ms = model.frames(vfs, db, HURT) as f32 * ATTACK_FRAME_MS;
            if ms > 0.0 {
                self.act = Act::Attack {
                    action: HURT,
                    start: now,
                    ms,
                    hold: 0.0,
                    pace: Pace::PLAIN,
                };
            }
        }
    }

    pub fn stop_gesture(&mut self, now: f64) {
        if matches!(self.act, Act::Gesture { .. }) {
            self.act = Act::Stand { since: now };
        }
    }

    pub fn attack(
        &mut self,
        now: f64,
        target: Vec2,
        gap: f64,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
        rng: &mut Rng,
    ) -> (u32, f64) {
        let action = match self.last_attack {
            Some((last, action)) if now - last < BATTLE_MS => match model.stance() {
                500 | 511 | 674 | 676 | 677 => 401 + (action - 400) % 3,
                // CRole::AdjustAtk chains prayer-bead attacks in groups of three.
                610 | 673 if now - last <= 3000.0 && (action - 401) % 3 != 2 => action + 1,
                610 | 673 => 401 + 3 * rng.below(3),
                _ => 401 + (action - 400) % 4,
            },
            _ => 401,
        };
        self.last_attack = Some((now, action));
        let aim = if target == self.pos {
            self.aim
        } else {
            facing(target - self.pos)
        };
        (action, self.swing(now, action, aim, gap, vfs, db, model))
    }

    /// Swings as `action`, facing `aim` degrees, the next swing `gap` ms off: the clip strikes
    /// as the blow lands and ends by the next. Returns when it lands.
    #[allow(clippy::too_many_arguments)]
    pub fn swing(
        &mut self,
        now: f64,
        action: u32,
        aim: f32,
        gap: f64,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> f64 {
        let way = self.route.back().copied().or(self.goal.map(|(to, _)| to));
        self.halt();
        self.settle = way;
        (self.aim, self.facing) = (aim, aim);
        self.last_battle = Some(now);
        let (strike, hit) = match model.stance() {
            500 => (DRAW_FRAME, rules::skill::DRAW_MS),
            // Throwing knives, two or one.
            676 | 677 => (
                rules::skill::THROW_MS as f32 / ATTACK_FRAME_MS,
                rules::skill::THROW_MS,
            ),
            stance => (
                strike_frame(stance, model.look(), action),
                rules::skill::BLOW_MS,
            ),
        };
        let hit = rules::skill::hit_ms(hit, gap);
        let frames = model.frames(vfs, db, action) as f32;
        let strike = strike.min(frames - 1.0);
        let left = frames - strike;
        let after = ATTACK_FRAME_MS.min((gap - hit) as f32 / left);
        if !self.airborne() {
            self.act = Act::Attack {
                action,
                start: now,
                ms: hit as f32 + left * after,
                hold: hit as f32,
                pace: Pace {
                    strike,
                    ms: hit as f32,
                    after,
                },
            };
        }
        hit
    }

    /// A spell's motion toward `target`, its clip at its own pace but for a quicker draw of the
    /// bow; it holds the hero for `root` ms. Returns how long it takes.
    #[allow(clippy::too_many_arguments)]
    pub fn cast(
        &mut self,
        now: f64,
        target: Vec2,
        action: u32,
        root: f64,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> f32 {
        self.halt();
        if target != self.pos {
            self.aim = facing(target - self.pos);
            self.facing = self.aim;
        }
        self.last_battle = Some(now);
        let frames = model.frames(vfs, db, action) as f32;
        let pace = if model.stance() == 500 && frames > DRAW_FRAME {
            Pace {
                strike: DRAW_FRAME,
                ms: rules::skill::DRAW_MS as f32,
                after: ATTACK_FRAME_MS,
            }
        } else {
            Pace::PLAIN
        };
        let ms = pace.ms + (frames - pace.strike) * pace.after;
        if !self.airborne() {
            self.act = Act::Attack {
                action,
                start: now,
                ms: ms.max(root as f32),
                hold: root as f32,
                pace,
            };
        }
        ms
    }

    pub fn displaced(&self) -> bool {
        matches!(self.act, Act::Jump { action, .. } if action != JUMP)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn displace(
        &mut self,
        cell: IVec2,
        motion: net::Displacement,
        now: f64,
        world: &World,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) {
        use net::Displacement::*;
        self.halt();
        let (action, landing) = match motion {
            Knockup => (923, Some(924)),
            // A rider's 482 is its idle.
            _ if self.mounted => (HURT, None),
            Drag | Blast | Knockback => (482, None),
        };
        let action = if model.clip(vfs, db, action).is_some() {
            action
        } else {
            HURT
        };
        let landing = landing.filter(|&action| model.clip(vfs, db, action).is_some());
        let height = world.stacked(cell) as f32;
        let peak = if matches!(motion, Knockup) {
            height + motion.lift()
        } else {
            self.lift.max(height) + motion.lift()
        };
        self.act = Act::Jump {
            action,
            landing,
            origin: self.pos,
            to: cell,
            start: now,
            ms: motion.duration() as f32,
            frame_ms: ATTACK_FRAME_MS,
            heights: [self.lift, height, peak],
        };
    }

    /// Dashes smoothly to `to` while playing `action` (Blade Tempest, `CRole::SwordRush`),
    /// facing `aim` and leaping over what stands between the cells of `leap`.
    #[allow(clippy::too_many_arguments)]
    pub fn dash(
        &mut self,
        now: f64,
        aim: Vec2,
        (to, leap): (IVec2, Option<(IVec2, IVec2)>),
        action: u32,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> f32 {
        let mount_stride = if self.mounted {
            match self.last_mount_stride {
                Some((m_act, m_frame, m_step, at)) if now - at < 100.0 => {
                    Some((m_act, m_frame + (now - at).max(0.0) as f32 / m_step, m_step))
                }
                _ => Some((CHARGE, 0.0, self.movement.frame_ms)),
            }
        } else {
            None
        };
        self.halt();
        if aim != self.pos {
            self.aim = facing(aim - self.pos);
            self.facing = self.aim;
        }
        self.last_battle = Some(now);
        // CRole::ProcessAction ends action 0x3a0 (928) after frame 9 (~297 ms); TraceEffectAliveTime=250.
        let clip_ms = model.frames(vfs, db, action) as f32 * ATTACK_FRAME_MS;
        let ms = clip_ms.clamp(250.0, 9.0 * ATTACK_FRAME_MS);
        self.act = Act::Dash {
            action,
            origin: self.pos,
            to,
            leap,
            above: self.lift - self.ground,
            start: now,
            ms,
            frame_ms: ATTACK_FRAME_MS,
            mount_stride,
        };
        ms
    }

    /// Bends down to pick up an item on the hero's cell (action 280).
    pub fn start_pick(&mut self, now: f64, vfs: &Vfs, db: &RoleDb, model: &mut Model) {
        self.halt();
        let frames = model.frames(vfs, db, PICK) as f32;
        self.act = Act::Pick {
            start: now,
            ms: frames * PICK_FRAME_MS,
        };
    }

    /// An aura shows in full as it comes on, holds for `AURA_HOLD_MS` and fades out. Later it
    /// shows now and then while the hero stands still: it swells in and out over
    /// `AURA_SHOW_MS`, first `AURA_DELAY_MS` after the hero stops and again every
    /// `AURA_EVERY_MS`. Once the hero moves on it fades where the hero stood.
    fn show_aura(&mut self, now: f64, dt: f32) {
        const AURA_IN_MS: f64 = 150.0;
        const AURA_HOLD_MS: f64 = 1800.0;
        const AURA_OUT_MS: f64 = 1500.0;
        const AURA_DELAY_MS: f64 = 1500.0;
        const AURA_SHOW_MS: f64 = 4000.0;
        const AURA_EVERY_MS: f64 = 12_000.0;
        const AURA_PEAK: f32 = 0.85;
        const AURA_FADE_MS: f32 = 400.0;
        let ease = |u: f64| (0.5 - 0.5 * (std::f64::consts::PI * u.clamp(0.0, 1.0)).cos()) as f32;
        let settled = !matches!(
            self.act,
            Act::Move { .. } | Act::Jump { .. } | Act::Dash { .. }
        ) && !self.flying(now);
        let target = if settled {
            self.aura.1 = self.pos - Vec2::new(0.0, self.ground);
            let on = now - self.aura_on.1;
            let flash = if on < AURA_HOLD_MS {
                ease(on / AURA_IN_MS)
            } else {
                1.0 - ease((on - AURA_HOLD_MS) / AURA_OUT_MS)
            };
            let pulse = match self.act {
                Act::Stand { since }
                    if let still = since.max(self.aura_on.1 + AURA_HOLD_MS + AURA_OUT_MS)
                        && now - still >= AURA_DELAY_MS =>
                {
                    let t = (now - still - AURA_DELAY_MS) % AURA_EVERY_MS;
                    if t < AURA_SHOW_MS {
                        AURA_PEAK * (PI * (t / AURA_SHOW_MS) as f32).sin().powi(2)
                    } else {
                        0.0
                    }
                }
                _ => 0.0,
            };
            flash.max(pulse)
        } else {
            0.0
        };
        self.aura.0 = if target >= self.aura.0 {
            target
        } else {
            target.max(self.aura.0 - dt / AURA_FADE_MS)
        };
    }

    /// Takes the aura now on: one that just came on shows in full.
    pub fn set_aura(&mut self, aura: Option<u32>, now: f64) {
        if aura != self.aura_on.0 {
            self.aura_on = (
                aura,
                if aura.is_some() {
                    now
                } else {
                    f64::NEG_INFINITY
                },
            );
        }
    }

    /// How strongly an aura shows, and where on the ground.
    pub fn aura(&self) -> (f32, Vec2) {
        self.aura
    }

    /// Advances to `now`; returns the action of a clip that just began, for its sound.
    pub fn update(
        &mut self,
        now: f64,
        world: &World,
        chase: Option<(IVec2, i32)>,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> Option<u32> {
        let started = self.advance(now, world, chase, vfs, db, model);
        self.note_clip(now, vfs, db, model);
        started
    }

    /// Starts fading out the clip it shows if this update changed it.
    fn note_clip(&mut self, now: f64, vfs: &Vfs, db: &RoleDb, model: &mut Model) {
        let pose = self.pose(now, model, vfs, db);
        let shown = (pose.action, pose.frame);
        let action = matches!(
            self.act,
            Act::Attack { .. } | Act::Jump { .. } | Act::Dash { .. }
        );
        if let Some(was) = self.shown
            && let Some((from, frame)) = role::fade_from(was, shown, action)
        {
            let ms = if action {
                role::FADE_INTO_ACTION_MS
            } else {
                role::FADE_MS
            };
            self.fade = Some((from, frame, now, ms));
        }
        self.shown = Some(shown);
    }

    fn advance(
        &mut self,
        now: f64,
        world: &World,
        chase: Option<(IVec2, i32)>,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> Option<u32> {
        let elapsed = (now - std::mem::replace(&mut self.last_update, now)).max(0.0) as f32;
        let dt = elapsed.min(50.0);
        if self.defensive_stance.is_some_and(|(_, until)| now >= until) {
            self.defensive_stance = None;
        }
        if matches!(
            self.act,
            Act::Move { .. } | Act::Jump { .. } | Act::Dash { .. } | Act::Attack { .. }
        ) {
            self.busy_at = now;
        }
        self.show_aura(now, dt);
        let vigor = self.vigor_now(now);
        self.vigor_shown += (vigor - self.vigor_shown) * (dt / 150.0).min(1.0);
        let paused = self.dead() || world.id.key() == "market";
        if self.xp_ready_until > 0.0 && now >= self.xp_ready_until {
            self.consume_xp(now);
        } else if paused {
            self.xp_tick = now;
        } else if !self.xp_ready(now) {
            let xp_ticks = ((now - self.xp_tick) / crate::skill::XP_TICK_MS) as u32;
            if xp_ticks > 0 {
                self.xp_tick += f64::from(xp_ticks) * crate::skill::XP_TICK_MS;
                self.add_xp(xp_ticks, now);
            }
        }
        // A server tick can arrive on either side of our predicted tick.
        let target = self.xp_progress(now);
        let point = 1.0 / crate::skill::XP_MAX as f32;
        let step = elapsed / crate::skill::XP_TICK_MS as f32 * point;
        self.xp_shown = if paused || (target - self.xp_shown).abs() > 2.0 * point {
            target
        } else {
            let predicted = self.xp_shown + step;
            predicted + (target - predicted) * (elapsed / 600.0).min(1.0)
        };
        if let Some(drop) = self.mount_drop
            && now - drop.start >= f64::from(drop.duration + MOUNT_DROP_SETTLE_MS)
        {
            self.mount_drop = None;
        }
        if let Some((hop, _)) = self.dismount_hop
            && now - hop >= f64::from(DISMOUNT_HOP_MS)
        {
            self.dismount_hop = None;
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
                let step = dt * self.cells_per_ms(now, vfs, db, model);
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
            if let Act::Dash {
                start,
                mount_stride: Some((m_act, m_frame, m_step)),
                ..
            } = self.act
            {
                resume_move = Some((m_act, m_frame + (now - start).max(0.0) as f32 / m_step));
            }
            let from = self.cell;
            self.cell = to;
            self.pos = world.cell_to_world(to);
            let landing = match self.act {
                Act::Jump { landing, .. } => landing,
                _ => None,
            };
            self.act = Act::Stand { since: now };
            if self.wait_dismount {
                self.follow(now, world);
                return None;
            }
            if let Some(action) = landing {
                let ms = model.frames(vfs, db, action) as f32 * ATTACK_FRAME_MS;
                self.act = Act::Attack {
                    action,
                    start: now,
                    ms,
                    hold: ms,
                    pace: Pace::PLAIN,
                };
                self.follow(now, world);
                return None;
            }
            if world.portal(from, to).is_some() {
                self.halt();
                self.follow(now, world);
                return None;
            }
        } else if matches!(self.act, Act::Pick { .. } | Act::Attack { .. }) {
            self.act = Act::Stand { since: now };
        }

        if let Some(f) = self.queued_turn.take() {
            self.aim = f;
            self.facing = f;
        }
        if let Some((to, leap)) = self.far.take() {
            self.searched = None;
            if leap && !self.dead() {
                self.route.clear();
                self.hops = world.hops(self.pos, to).into();
            } else {
                self.route = world.travel(self.pos, to, &self.among()).into();
            }
        }
        let can_jump = !self.dead()
            && !self.vortex(now)
            && self.defensive_stance.is_none_or(|(_, until)| now >= until);
        if !can_jump {
            self.hops.clear();
        }
        // A steed short of vigor for the next hop goes the rest of the way on foot.
        if let Some(&end) = self.hops.back()
            && self.queued_jump.is_none()
            && !self.affords_jump(self.hops[0])
        {
            self.hops.clear();
            self.route = world
                .travel(self.pos, world.cell_to_world(end), &self.among())
                .into();
        }
        if self.queued_jump.is_none() && !self.hops.is_empty() {
            // The farthest cell of the way one jump reaches.
            let mut pick = 0;
            for (i, &c) in self.hops.iter().enumerate() {
                if (c - self.cell).as_vec2().length().round() > JUMP_RANGE {
                    break;
                }
                if world.can_jump(self.cell, c) && self.affords_jump(c) {
                    pick = i;
                }
            }
            self.queued_jump = self.hops.drain(..=pick).next_back();
        }
        if let Some(cell) = self
            .queued_jump
            .take()
            .filter(|_| can_jump)
            .and_then(|t| world.jump_target(self.cell, t))
            .map(|c| self.clear_landing(world, c, now))
            .filter(|&c| self.affords_jump(c))
        {
            let (from, to) = (self.pos, world.cell_to_world(cell));
            let h = |c| world.stacked(c) as f32;
            let d = from.distance(to);
            let base = self.movement.jump_ms;
            let frame_ms = rules::geo::jump_frame_ms(base, d) / self.haste(now);
            let peak = (h(world.highest(self.cell, cell)) + d / 3.0).trunc() + 20.0;
            self.aim = facing(to - from);
            self.facing = self.aim;
            self.act = Act::Jump {
                action: JUMP,
                landing: None,
                origin: from,
                to: cell,
                start: now,
                ms: model.frames(vfs, db, JUMP) as f32 * frame_ms,
                frame_ms,
                heights: [h(self.cell), h(cell), peak],
            };
            self.follow(now, world);
            return Some(JUMP);
        }

        match chase {
            Some((cell, range)) if self.chasing != chase => {
                self.goal = Some((world.cell_to_world(cell), range));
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
                self.act = Act::Stand { since: now };
            }
            if let Act::Gesture {
                action,
                since,
                frames,
            } = self.act
                && now - since >= (frames * GESTURE_FRAME_MS) as f64
            {
                match gesture_loop(action) {
                    Some(next) if next == action => {}
                    Some(next) if self.gesture(next, now, vfs, db, model) => started = Some(next),
                    _ => self.stop_gesture(now),
                }
            }
            self.step_off(world, now);
        } else {
            let pace = self.cells_per_ms(now, vfs, db, model);
            self.speed = if matches!(self.act, Act::Move { .. }) && self.speed > 0.0 {
                self.speed + (pace - self.speed) * (1.0 - (-dt / PACE_EASE_MS).exp())
            } else {
                pace
            };
            let cells = dt * self.speed;
            let from = self.pos;
            self.stepped_at = now;
            let dir = world::advance(&mut self.pos, &mut self.leg, &mut self.route, cells);
            let bump = self.collide(world, from, now);
            if bump == Bump::Stuck {
                if matches!(self.act, Act::Move { .. }) {
                    self.act = Act::Stand { since: now };
                }
            } else {
                let heading = if bump == Bump::Slid {
                    Some(self.pos - from).filter(|d| *d != Vec2::ZERO)
                } else {
                    dir
                };
                if let Some(d) = heading {
                    self.aim = facing(d);
                }
                let feet = self.step_actions(now, vfs, db, model);
                let step_ms = self.step_frame_ms(now);
                let next = match &mut self.act {
                    Act::Move { frame, action } if feet.contains(action) => {
                        let frames = model.frames(vfs, db, *action) as f32;
                        // Its legs keep time with how fast it goes as the pace eases.
                        *frame += dt / step_ms * (self.speed / pace).clamp(0.5, 2.0);
                        (*frame >= frames).then_some((None, *frame % frames))
                    }
                    _ => match resume_move.filter(|(a, _)| feet.contains(a)) {
                        Some((action, frame)) => {
                            let frames = model.frames(vfs, db, action).max(1) as f32;
                            Some((Some(action), frame % frames))
                        }
                        None => Some((None, 0.0)),
                    },
                };
                if let Some((keep, frame)) = next {
                    let action = if let Some(a) = keep {
                        a
                    } else {
                        if feet[0] != CHARGE {
                            self.foot ^= 1;
                        }
                        if model.clip(vfs, db, feet[self.foot]).is_some() {
                            feet[self.foot]
                        } else {
                            feet[0]
                        }
                    };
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
            // Bridges and stairs rise at most 25 a cell; ease up them rather than pop.
            let h = world.stacked(self.cell) as f32;
            self.ground = h;
            let target_lift = h + if self.flying(now) { 80.0 } else { 0.0 };
            self.lift += (target_lift - self.lift).clamp(-cells * 50.0, cells * 50.0);
        }
        self.facing = turn(self.facing, self.aim, dt * TURN_DEG_MS);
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
        if self
            .pause
            .is_some_and(|(at, until)| at == cell && now < until)
        {
            self.route.clear();
            self.searched = None;
            // Still on its way: it tries again once the pause is over.
            self.goal = Some((to, range));
            return;
        }
        let bodies = self.among();
        if range == 0 && self.at_feet(world, to) {
            // Walking, it ends the step it's on if that was toward here, else stops: aiming at
            // a point this close would swing it round each time the cursor moves a pixel.
            if !self
                .route
                .back()
                .is_some_and(|&end| world::cells_between(end, to) < NUDGE)
            {
                self.route.clear();
            }
            self.searched = None;
        } else if range == 0 && world.clear_among(self.pos, to, &bodies) {
            self.route = VecDeque::from([to]);
            self.searched = None;
        } else if self.searched == Some((cell, range)) {
            // Same cell as the last search: only the exact end point moves, or, once there or
            // at a wall, the cursor steers.
            match self.route.back_mut() {
                Some(last) if range == 0 && world.world_to_cell(*last) == cell => *last = to,
                Some(_) => {}
                None if range == 0 => self.route.extend(world.toward(self.pos, to, &bodies)),
                None => {}
            }
        } else {
            self.route = world.route_among(self.pos, to, range, &bodies).into();
            self.searched = Some((cell, range));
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
        let bodies = self.among();
        if world.clear_among(self.pos, next, &bodies) {
            return;
        }
        self.next_look = now + LOOK_MS;
        self.searched = None;
        if self.planned.is_some() {
            self.goal = self.goal.or(self.planned);
        } else if let Some(&end) = self.route.back() {
            self.route = world.travel(self.pos, end, &bodies).into();
        }
    }

    /// Whether it walks round others: alive, on the ground, and told who stands near.
    fn solid(&self, now: f64) -> bool {
        !self.dead() && !self.flying(now) && !self.bodies.is_empty()
    }

    /// The roles it walks round now: while it passes through heroes and NPCs, monsters only.
    fn among(&self) -> Vec<Body> {
        self.bodies
            .iter()
            .filter(|b| !(self.phasing && b.soft))
            .copied()
            .collect()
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
        if self.phasing
            && !self
                .bodies
                .iter()
                .any(|b| b.soft && b.at.distance(at) < GAP + 0.1)
        {
            self.phasing = false;
        }
        if got == want {
            self.wedged = None;
            return Bump::Clear;
        }
        self.pos = got;
        // On from here, not back onto the line it was walking.
        if let Some(&next) = self.route.front() {
            self.leg = (got, next);
        }
        let (asked, gone) = (
            world::cells_between(from, want),
            world::cells_between(from, got),
        );
        if gone >= 0.25 * asked {
            self.wedged = None;
            return Bump::Slid;
        }
        let soft = self
            .bodies
            .iter()
            .filter(|b| b.at.distance(at) < GAP + 0.05)
            .all(|b| b.soft);
        let (since, soft) = match self.wedged {
            Some((since, all)) => (since, all && soft),
            None => {
                self.searched = None;
                if self.planned.is_some() {
                    self.goal = self.goal.or(self.planned);
                } else if let Some(&end) = self.route.back() {
                    self.route = world.travel(got, end, &self.among()).into();
                }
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
        let deep = self.solid(now)
            && matches!(self.act, Act::Stand { .. })
            && !self.ordered()
            && self.bodies.iter().any(|b| b.at.distance(at) < STACKED);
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

    /// Where a jump to `cell` lands clear of the roles round it: there, or the cell beside it
    /// nearest, that the jump reaches.
    fn clear_landing(&self, world: &World, cell: IVec2, now: f64) -> IVec2 {
        let free = |c: IVec2| {
            self.bodies
                .iter()
                .all(|b| b.at.distance(c.as_vec2()) >= GAP)
        };
        if !self.solid(now) || free(cell) {
            return cell;
        }
        (-1..=1)
            .flat_map(|y| (-1..=1).map(move |x| cell + IVec2::new(x, y)))
            .filter(|&c| c != self.cell && free(c) && world.can_jump(self.cell, c))
            .min_by_key(|&c| {
                (
                    (c - cell).length_squared(),
                    (c - self.cell).length_squared(),
                )
            })
            .unwrap_or(cell)
    }

    /// A point too close to walk to: under half a cell off, or, standing, on its own cell. A
    /// cursor held at its feet leaves it still until it's a real step away, and once walking
    /// a cursor kept a little ahead doesn't stop it.
    fn at_feet(&self, world: &World, to: Vec2) -> bool {
        world::cells_between(self.pos, to) < NUDGE
            || self.route.is_empty() && world.world_to_cell(to) == world.world_to_cell(self.pos)
    }

    pub fn running(&self, now: f64) -> bool {
        !self.dead()
            && self.run
            && (!self.mounted || self.vigor > 0)
            && self.defensive_stance.is_none_or(|(_, until)| now >= until)
    }

    /// Vigor there is: the server's, plus the part of the second of rest it's regaining, as
    /// the server counts seconds from when the rest began.
    fn vigor_now(&self, now: f64) -> f32 {
        let rest = if self.mounted {
            self.vigor_at.max(self.busy_at + rules::gear::REST_MS)
        } else {
            self.vigor_at
        };
        let eased = !self.mounted || matches!(self.act, Act::Gesture { action: SIT, .. });
        let since = ((now - rest) / 1000.0).clamp(0.0, 1.0) as f32;
        (self.vigor as f32 + rules::gear::vigor_regen(eased) as f32 * since)
            .min(self.max_vigor as f32)
    }

    /// Takes off what a step sent to the server spends, before the server says so.
    pub fn spend_vigor(&mut self, step: net::Step, cells: u32) {
        let per_cell = match step {
            net::Step::Charge => rules::gear::CHARGE_VIGOR,
            net::Step::Jump => rules::gear::JUMP_VIGOR,
            net::Step::Run => rules::gear::RUN_VIGOR,
            net::Step::Walk => 0,
        };
        if self.mounted {
            self.vigor = self.vigor.saturating_sub(per_cell * cells);
        }
    }

    /// Mounted with over a tenth of its vigor left, and charging.
    pub fn charging(&self) -> bool {
        !self.dead()
            && self.charge
            && self.mounted
            && rules::gear::can_charge(self.vigor, self.max_vigor)
            && self.defensive_stance.is_none()
    }

    pub(crate) fn step_actions(
        &self,
        now: f64,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> [u32; 2] {
        let charging = self.charging();
        let run = charging || self.running(now);
        if charging && model.clip(vfs, db, CHARGE).is_some() {
            [CHARGE; 2]
        } else if !run {
            WALK
        } else {
            RUN
        }
    }

    pub(crate) fn cells_per_ms(&self, now: f64, vfs: &Vfs, db: &RoleDb, model: &mut Model) -> f32 {
        if self.dead() {
            return 1.0 / rules::hero::GHOST_CELL_MS as f32;
        }
        let charging = self.charging();
        let run = charging || self.running(now);
        let m = &self.movement;
        let stride = match (self.mounted, run) {
            (false, false) => m.walk,
            (false, true) => m.run,
            (true, false) => m.ride_walk,
            (true, true) => m.ride_run,
        };
        // Even a ride or charge uses the base run clip as its distance clock.
        let base = if run { RUN[0] } else { WALK[0] };
        let pace = if charging { m.charge } else { 1.0 };
        stride * pace * self.speed_mult(now) / (model.frames(vfs, db, base) as f32 * m.frame_ms)
    }

    pub(crate) fn step_frame_ms(&self, now: f64) -> f32 {
        // Charge has its own full gallop cycle, authored for twice the ground speed.
        let speed = if self.charging() {
            self.speed_mult(now) * self.movement.charge / rules::gear::CHARGE_PACE
        } else {
            self.speed_mult(now)
        };
        let cadence = if (self.mounted || self.running(now)) && speed > 1.0 {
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
                ..
            } => {
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                self.pos = origin.lerp(world.cell_to_world(to), t);
                self.lift = if action == 923 {
                    let caster_h = end_h + (peak - end_h) * rules::skill::knockup_arc(t);
                    let base_h = end_h + if self.flying(now) { 80.0 } else { 0.0 };
                    caster_h.max(base_h)
                } else if t <= 0.5 {
                    start_h + (peak - start_h) * (PI * t).sin()
                } else {
                    end_h + (peak - end_h) * (PI * (1.0 - t)).sin()
                }
                .trunc();
                self.ground = self.lift.min(h(self.visual_cell(world)));
            }
            Act::Dash {
                origin,
                to,
                leap,
                above,
                start,
                ..
            } => {
                // MagicEffect.ini TraceEffectAliveTime=250 ms; CRole::ProcessAction snaps after frame 9.
                let t = (((now - start) as f32) / 250.0).clamp(0.0, 1.0);
                let end = world.cell_to_world(to);
                self.pos = origin.lerp(end, t);
                self.cell = world.world_to_cell(self.pos);
                self.lift = h(self.cell);
                self.ground = self.lift;
                if let Some((from, onto)) = leap {
                    let way = end - origin;
                    let at = |c| {
                        ((world.cell_to_world(c) - origin).dot(way) / way.length_squared())
                            .clamp(0.0, 1.0)
                    };
                    let (a, b) = (at(from), at(onto));
                    let u = ((t - a) / (b - a).max(1e-3)).clamp(0.0, 1.0);
                    if u > 0.0 && u < 1.0 {
                        let over = (onto - from).abs().max_element() - 1;
                        let peak = (18 + 12 * over).min(66) as f32;
                        self.lift = h(from) + (h(onto) - h(from)) * u + peak * (PI * u).sin();
                        self.ground = self.lift.min(h(self.cell));
                    }
                }
                self.lift += above * (1.0 - t);
            }
            Act::Move { .. }
            | Act::Stand { .. }
            | Act::Pick { .. }
            | Act::Attack { .. }
            | Act::Gesture { .. }
            | Act::Dead { .. } => {
                self.ground = h(self.cell);
                self.lift = self.ground + if self.flying(now) { 80.0 } else { 0.0 };
            }
        }
    }

    pub fn triple_hit(&mut self, extra_ms: f64) {
        if let Act::Attack {
            action: action @ 401..=409,
            start,
            ..
        } = self.act
        {
            self.combo = Some((start, action, extra_ms / 2.0));
        }
    }

    pub fn pose(&self, now: f64, model: &mut Model, vfs: &Vfs, db: &RoleDb) -> Pose {
        let flying = self.flying(now);
        let vortex = self.vortex(now);
        let mut upper = None;
        let mut mount_pose = None;
        let mut mount_blend = None;
        let mut mount_offset = None;
        if self.mounted
            && let Some(drop) = self.mount_drop
        {
            let elapsed = (now - drop.start).max(0.0) as f32;
            if elapsed < drop.duration {
                let s = (elapsed / drop.duration).clamp(0.0, 1.0);
                let inv = 1.0 - s;
                let ease = 1.0 - inv * inv * inv;
                let smooth = |x: f32| {
                    let c = x.clamp(0.0, 1.0);
                    c * c * (3.0 - 2.0 * c)
                };
                match drop.kind {
                    MountAnim::Air => {
                        let arc_h = if self.airborne() && elapsed <= drop.jump_rem {
                            (self.lift - self.ground).max(0.0)
                        } else {
                            drop.start_arc.max(24.0) * (1.0 - s * s)
                        };
                        let frames = model.frames(vfs, db, drop.mount_action).max(1) as f32;
                        mount_pose =
                            Some((drop.mount_action, (elapsed / ATTACK_FRAME_MS) % frames));
                        let air_rider = self.airborne() && elapsed <= drop.jump_rem;
                        let rider_pitch = if air_rider {
                            0.0
                        } else {
                            -6.0 * (PI * s).sin()
                        };
                        let (feet, alpha) = self.arrival(&drop, now);
                        mount_offset = Some(role::MountOffset {
                            feet,
                            rider_feet: Vec2::ZERO,
                            alpha,
                            horse_lift: 0.0,
                            horse_pitch: -3.5 * s * s,
                            rider_lift: arc_h,
                            rider_pitch,
                            rider_roll: 0.0,
                            rider_blend: None,
                            unmounted_rider: air_rider,
                            drop_t: s,
                        });
                    }
                    MountAnim::Vault => {
                        let frames = model.frames(vfs, db, drop.mount_action).max(1) as f32;
                        mount_pose =
                            Some((drop.mount_action, (elapsed / ATTACK_FRAME_MS) % frames));
                        // Horse stays planted and springs cleanly from sitting (250) to standing (100).
                        let sit_w = 1.0 - smooth(s / 0.62);
                        if sit_w > 0.01 {
                            let sit_frames = model.frames(vfs, db, SIT).max(1) as f32;
                            mount_blend = Some((SIT, (sit_frames - 1.0).max(0.0), sit_w));
                        }
                        let horse_pitch = if s < 0.58 {
                            6.5 * (PI * (s / 0.58)).sin()
                        } else {
                            -7.5 * (PI * ((s - 0.58) / 0.42)).sin()
                        };
                        let horse_lift = if s > 0.55 {
                            -6.0 * (PI * ((s - 0.55) / 0.45)).sin()
                        } else {
                            0.0
                        };
                        // Athletic high leap clearing the horse's back & plumes cleanly, with skeletal cross-fade.
                        let dist = drop.rider_lead.length();
                        let peak = (88.0 + dist * 0.16).clamp(88.0, 122.0);
                        let arc = peak * (4.0 * s * (1.0 - s));
                        let unmounted = s < 0.52;
                        let rider_blend = if !unmounted && s < 0.88 {
                            let w = 1.0 - smooth((s - 0.52) / 0.36);
                            let jf = model.frames(vfs, db, JUMP).max(1) as f32;
                            Some((JUMP, (jf * 0.55).min(jf - 1.0), w))
                        } else {
                            None
                        };
                        let rider_lift = if unmounted {
                            arc
                        } else {
                            let u = ((s - 0.52) / 0.48).clamp(0.0, 1.0);
                            (arc * (1.0 - u * 0.35)).max(18.0 * (1.0 - u) * (1.0 - u))
                        };
                        let rider_pitch = if s < 0.5 {
                            20.0 * (PI * (s / 0.5)).sin()
                        } else {
                            -9.0 * (PI * ((s - 0.5) / 0.5)).sin()
                        };
                        let rider_roll = if drop.rider_lead.x >= 0.0 {
                            14.0
                        } else {
                            -14.0
                        } * (PI * s).sin();
                        mount_offset = Some(role::MountOffset {
                            feet: Vec2::ZERO,
                            rider_feet: drop.rider_lead * (1.0 - ease),
                            alpha: 1.0,
                            horse_lift,
                            horse_pitch,
                            rider_lift,
                            rider_pitch,
                            rider_roll,
                            rider_blend,
                            unmounted_rider: unmounted,
                            drop_t: s,
                        });
                    }
                }
            } else {
                let after = elapsed - drop.duration;
                if after < MOUNT_DROP_SETTLE_MS {
                    let b = (after / MOUNT_DROP_SETTLE_MS).clamp(0.0, 1.0);
                    // Smooth downward saddle compression that rebounds back to zero without floating up.
                    let env = (1.0 - b * 0.55) * (1.0 - b * 0.15);
                    let osc = (PI * b).sin();
                    let settle = -8.0 * osc * env;
                    mount_offset = Some(role::MountOffset {
                        feet: Vec2::ZERO,
                        rider_feet: Vec2::ZERO,
                        alpha: 1.0,
                        horse_lift: settle * 0.45,
                        horse_pitch: -3.5 * osc * env,
                        rider_lift: settle,
                        rider_pitch: -4.0 * osc * env,
                        rider_roll: 0.0,
                        rider_blend: None,
                        unmounted_rider: false,
                        drop_t: 1.0,
                    });
                }
            }
        }
        let (action, frame) = if vortex && !self.dead() && model.clip(vfs, db, 912).is_some() {
            // CRole::SetActionData forces action 912 for every living state while status 46 is set.
            let frames = model.frames(vfs, db, 912).max(1) as f32;
            (
                912,
                (((now / f64::from(ATTACK_FRAME_MS)) % f64::from(frames)) as f32).max(0.0),
            )
        } else if let Some((cast_action, start, ms)) = self.cast_anim
            && matches!(self.act, Act::Move { .. })
            && now - start < f64::from(ms)
        {
            let elapsed = (now - start).max(0.0) as f32;
            let cast_frame = elapsed / ATTACK_FRAME_MS;
            if !self.mounted
                && let Act::Move { frame, action } = self.act
            {
                // Keep the legs running while cross-fading the torso, arms, and scythe.
                let smooth = |t: f32| {
                    let x = t.clamp(0.0, 1.0);
                    x * x * (3.0 - 2.0 * x)
                };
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
                });
                (action, frame)
            } else {
                (cast_action, cast_frame)
            }
        } else {
            match self.act {
                Act::Stand { since } => {
                    let battle = self.last_battle.is_some_and(|last| now - last < BATTLE_MS);
                    let (action, frame_ms) = if flying && model.clip(vfs, db, 501).is_some() {
                        (501, STAND_MS)
                    } else if battle
                        // A rider's is its idle, which keeps its own pace.
                        && !self.mounted
                        && model.clip(vfs, db, BATTLE_STAND).is_some()
                    {
                        (BATTLE_STAND, ATTACK_FRAME_MS)
                    } else {
                        (STAND, STAND_MS)
                    };
                    let frames = model.frames(vfs, db, action) as f32;
                    (
                        action,
                        (((now - since) as f32 / frame_ms) % frames).max(0.0),
                    )
                }
                Act::Move { frame, action } => {
                    if flying && model.clip(vfs, db, 510).is_some() {
                        (510, frame % model.frames(vfs, db, 510) as f32)
                    } else {
                        (action, frame)
                    }
                }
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
                    let frame = ((now - since) as f32 / GESTURE_FRAME_MS).max(0.0);
                    (
                        action,
                        if gesture_loop(action) == Some(action) {
                            frame % frames
                        } else {
                            frame
                        },
                    )
                }
                Act::Dash {
                    action,
                    start,
                    frame_ms,
                    mount_stride,
                    ..
                } => {
                    if self.mounted
                        && let Some((m_act, m_start, m_step)) = mount_stride
                        && let Some(mc) = model.clip(vfs, db, m_act)
                    {
                        let frames = mc.frames.max(1) as f32;
                        mount_pose = Some((
                            m_act,
                            ((m_start + (now - start).max(0.0) as f32 / m_step) % frames).max(0.0),
                        ));
                    }
                    (action, (now - start) as f32 / frame_ms)
                }
                Act::Attack {
                    action,
                    start,
                    pace,
                    ..
                } => {
                    // Only a bow has a shot of its own in the air; the rest would stand still.
                    let action = if flying && matches!(action, 401..=404) && model.stance() == 500 {
                        520
                    } else {
                        action
                    };
                    (action, pace.frame((now - start) as f32))
                }
                Act::Dead { since } => {
                    let fell = model.frames(vfs, db, DIE) as f32;
                    let frame = (now - since) as f32 / ATTACK_FRAME_MS;
                    if frame < fell {
                        (DIE, frame)
                    } else if model.clip(vfs, db, LIE).is_some() {
                        (
                            LIE,
                            (frame - fell) % model.frames(vfs, db, LIE).max(1) as f32,
                        )
                    } else {
                        (DIE, (fell - 1.0).max(0.0))
                    }
                }
            }
        };
        // The two follow-up motions straddle the server hits. They must not extend the attack lock.
        let (action, frame) = if let Some((start, first, gap)) = self.combo
            && (matches!(self.act, Act::Stand { .. })
                || matches!(self.act, Act::Attack { start: t, .. } if t == start))
            && let phase = (now - start - rules::skill::BLOW_MS) / gap - 0.5
            && (0.0..2.0).contains(&phase)
        {
            let count = if matches!(model.stance(), 610 | 673) {
                3
            } else {
                4
            };
            let group = first - (first - 401) % count;
            let next = group + (first - group + 1 + phase as u32) % count;
            let clip = if model.frames(vfs, db, next) > 1 {
                next
            } else {
                first
            };
            (
                clip,
                phase.fract() as f32 * model.frames(vfs, db, clip).saturating_sub(1) as f32,
            )
        } else {
            (action, frame)
        };
        model.clip(vfs, db, action);
        if let Some((m_act, _)) = mount_pose {
            model.clip(vfs, db, m_act);
        }
        if let Some((b_act, _, _)) = mount_blend {
            model.clip(vfs, db, b_act);
        }
        if mount_offset.is_some_and(|m| m.unmounted_rider || m.rider_blend.is_some()) {
            model.ensure_air_jump_clip(vfs, db);
        }
        let fade = self
            .fade
            .filter(|&(_, _, at, _)| now >= at && !vortex && upper.is_none())
            .filter(|_| mount_offset.is_none())
            .map(|(from, frame, at, ms)| (from, frame, role::fade_weight((now - at) as f32, ms)))
            .filter(|&(_, _, w)| w > 0.0);
        // A steed that strides with its rider fades with it.
        if self.mounted && mount_pose.is_none() && mount_blend.is_none() {
            mount_blend = fade;
        }
        if let Some((from, _, _)) = fade {
            model.clip(vfs, db, from);
        }
        let (hop_lift, body_tilt, hop_side) = if !self.mounted
            && let Some((hop, side_sign)) = self.dismount_hop
        {
            let s = ((now - hop).max(0.0) as f32 / DISMOUNT_HOP_MS).clamp(0.0, 1.0);
            let inv = 1.0 - s;
            let rad = self.facing.to_radians();
            let side = Vec2::new(rad.cos(), rad.sin()) * side_sign;
            let lift = if s < 0.62 {
                let u = s / 0.62;
                34.0 * (1.0 - u * u)
            } else {
                let u = (s - 0.62) / 0.38;
                -5.0 * (PI * u).sin() * (1.0 - u * 0.5)
            };
            let pitch = if s < 0.62 {
                -8.0 * (1.0 - s / 0.62)
            } else {
                let u = (s - 0.62) / 0.38;
                14.0 * (PI * u).sin()
            };
            let roll = side_sign * 14.0 * (PI * s).sin() * inv;
            let shift = side * 18.0 * (PI * s).sin() * (1.0 - s * 0.3);
            (lift, Some((pitch, roll)), shift)
        } else {
            (0.0, None, Vec2::ZERO)
        };
        Pose {
            action,
            frame,
            facing_deg: self.facing,
            feet: self.pos + hop_side,
            lift: self.lift + hop_lift,
            ground: self.ground,
            scale: ROLE_SCALE,
            r_weapon_scale: self.r_weapon_scale,
            upper,
            mount: mount_pose,
            mount_blend,
            body_tilt,
            mount_offset,
            fade,
        }
    }

    /// The cell it would come down on if it broke off its jump here: the one under it, or the
    /// first ahead it can stand on.
    pub fn below(&self, world: &World) -> Option<IVec2> {
        let Act::Jump {
            action: JUMP, to, ..
        } = self.act
        else {
            return None;
        };
        let end = world.cell_to_world(to);
        let steps = world::cells_between(self.pos, end).ceil().max(1.0);
        (0..=steps as i32)
            .map(|k| world.world_to_cell(self.pos.lerp(end, k as f32 / steps)))
            .find(|&c| world.walkable(c))
    }

    /// Breaks off its jump over `cell`, still as high as it is, for a motion to carry on from.
    pub fn cut_jump(&mut self, cell: IVec2, now: f64) {
        self.halt();
        self.mount_drop = None;
        self.cell = cell;
        self.act = Act::Stand { since: now };
    }

    /// Where a jump under way lands.
    pub fn jump_dest(&self) -> Option<IVec2> {
        match self.act {
            Act::Jump { to, .. } => Some(to),
            _ => None,
        }
    }

    /// Where a dash under way lands.
    pub fn dash_dest(&self) -> Option<IVec2> {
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
    pub fn play(
        &mut self,
        now: f64,
        action: u32,
        facing: f32,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) {
        self.halt();
        self.aim = facing;
        self.facing = facing;
        self.last_battle = Some(now);
        let ms = model.frames(vfs, db, action) as f32 * ATTACK_FRAME_MS;
        if ms > 0.0 && !self.airborne() {
            self.act = Act::Attack {
                action,
                start: now,
                ms,
                hold: 0.0,
                pace: Pace::PLAIN,
            };
        }
    }

    /// Lands from a Fatal Strike in battle stand (`CRole::CtrlAction`).
    pub fn fatal_attack(&mut self, now: f64, facing: f32) {
        self.halt();
        self.aim = facing;
        self.facing = facing;
        self.last_battle = Some(now);
    }

    pub fn visual_cell(&self, world: &World) -> IVec2 {
        world.world_to_cell(self.pos)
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
            let to = IVec2::new(34, 30);
            hero.act = Act::Jump {
                action: JUMP,
                landing: None,
                origin: hero.pos,
                to,
                start: 0.0,
                ms: 600.0,
                frame_ms: 30.0,
                heights: [0.0, 0.0, 100.0],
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
                    let drop = hero.mount_drop.unwrap();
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
            (0.3, 0.0),
            (0.45, 0.45),
            (0.0, -0.4),
            (-0.3, 0.2),
            (-0.45, -0.45),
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
    fn a_cursor_just_onto_the_next_cell_is_a_step() {
        let world = flat_world(16);
        let mut hero = Hero::new(&world, IVec2::splat(8), Profession(10), 1);
        let cursor = off(&hero, Vec2::new(0.7, 0.0));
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
            let cursor = off(&hero, Vec2::new(0.6, 0.0));
            steer(&mut hero, &world, cursor);
            assert!(!hero.route.is_empty());
        }
        assert!(world::cells_between(start, hero.pos) > 2.9);

        // Moved in nearer, it ends the step it's on and stays.
        for _ in 0..8 {
            let cursor = off(&hero, Vec2::new(0.4, 0.0));
            steer(&mut hero, &world, cursor);
        }
        let stand = hero.pos;
        for _ in 0..10 {
            let cursor = off(&hero, Vec2::new(0.4, 0.0));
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
        let cursor = off(&hero, Vec2::new(-0.2, 0.1));
        let at = hero.pos;
        steer(&mut hero, &world, cursor);
        assert_eq!(hero.pos, at);
        assert!(hero.route.is_empty());
    }
}
