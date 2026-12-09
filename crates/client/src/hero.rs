use std::collections::VecDeque;
use std::f32::consts::{PI, SQRT_2};

use glam::{IVec2, Vec2};
use tq::Vfs;
use tq::item::Item;

use crate::monster::Rng;
use crate::role::{self, Model, Pose, ROLE_SCALE, RoleDb, facing, turn};
use crate::skill::Skill;
use crate::world::{self, JUMP_RANGE, STILL, World};

const STAND: u32 = 100;
const WALK: u32 = 110;
const RUN: [u32; 2] = [120, 121];
const JUMP: u32 = 130;
const PICK: u32 = 280;
const HURT: u32 = 320;
/// `CRole::DieNormal`: falls (330), then lies (331).
const DIE: u32 = 330;
const LIE: u32 = 331;
/// `CHero::ProcessReborn`: the body lies 3 s before it's a ghost.
pub const GHOST_MS: f64 = 3000.0;
const BATTLE_STAND: u32 = 300;
const STAND_MS: f32 = 66.0;
const STEP_FRAME_MS: f32 = 25.0;
const PICK_FRAME_MS: f32 = 33.0;
const ATTACK_FRAME_MS: f32 = 33.0;
const GESTURE_FRAME_MS: f32 = 33.0;
pub const SIT: u32 = 250;
pub const MAX_STAMINA: u32 = 100;
// The standard sword's long swing is 36 frames.
const UNARMED_ATTACK_MS: f32 = 36.0 * ATTACK_FRAME_MS;
const BATTLE_MS: f64 = 10_000.0;
pub use net::MELEE_RANGE;
/// Ground cells one walk or run clip covers: Conquer's step left, right, up or down the
/// screen, which crossed a cell corner to corner.
pub const CELLS_PER_CLIP: f32 = SQRT_2;
/// How fast the model turns to where it's heading, in degrees a millisecond: a half turn
/// takes 120 ms, quick enough to feel instant without popping.
pub const TURN_DEG_MS: f32 = 1.5;

enum Act {
    Stand {
        since: f64,
    },
    /// Walking or running along `route`; `since` is when this clip (and foot) began.
    Move {
        since: f64,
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
    Attack {
        action: u32,
        start: f64,
        ms: f32,
        frame_ms: f32,
    },
    Dash {
        action: u32,
        origin: Vec2,
        to: IVec2,
        start: f64,
        ms: f32,
        frame_ms: f32,
    },
    /// Fell at `since`, and lies there.
    Dead {
        since: f64,
    },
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

#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub max_hp: u32,
    pub max_mp: u32,
    pub min_attack: u32,
    pub max_attack: u32,
    pub defense: u32,
    pub magic_attack: u32,
    pub magic_defense: u32,
    pub dodge: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Profession(pub u8);

impl Profession {
    pub fn meets(self, required: u8) -> bool {
        let same_class = if (190..=199).contains(&required) {
            // The item table uses 19x for requirements shared by all Taoist branches.
            (100..=199).contains(&self.0)
        } else {
            self.0 / 10 == required / 10
        };
        required == 0 || (same_class && self.0 % 10 >= required % 10)
    }

    pub fn offhand_open(self) -> bool {
        // CPlayer::IsItemPositionWeaponLOpen.
        matches!(self.0, 12..=15 | 21..=25 | 40..=45 | 50..=55 | 62..=65 | 72..=75)
    }

    pub fn dual_wields(self) -> bool {
        self.offhand_open() && matches!(self.0 / 10, 1 | 4..=7)
    }
}

pub struct Hero {
    pub name: String,
    pub profession: Profession,
    pub level: u32,
    pub hp: u32,
    pub mp: u32,
    pub stamina: u32,
    /// `CHero::m_nXp` (0..=100) and the 20 s `STATUS_XPFULL` ready window.
    pub xp: u32,
    pub xp_ready_until: f64,
    pub fly_until: f64,
    pub flurry_until: f64,
    pub vortex_until: f64,
    pub defensive_stance: Option<(u32, f64)>,
    pub haste_until: f64,
    pub haste_scale: f32,
    pub r_weapon_scale: f32,
    pub exp: u64,
    pub skills: Vec<Skill>,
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
    last_attack: Option<(f64, u32)>,
    last_battle: Option<f64>,
    /// A walk order not yet routed: a point, and how many cells short of it will do.
    goal: Option<(Vec2, i32)>,
    /// A minimap order not yet routed: a point, and whether to get there by jumps.
    far: Option<(Vec2, bool)>,
    /// Cells of the way a jumping trip still has to cover.
    hops: VecDeque<IVec2>,
    route: VecDeque<Vec2>,
    /// The cell the last A* search went to, so steering within it doesn't search again.
    searched: Option<(IVec2, i32)>,
    chasing: Option<(IVec2, i32)>,
    queued_jump: Option<IVec2>,
    queued_turn: Option<f32>,
    foot: usize,
    lift: f32,
    ground: f32,
    last_update: f64,
    stamina_tick: f64,
    xp_tick: f64,
}

impl Hero {
    pub fn new(world: &World, cell: IVec2, profession: Profession, level: u32) -> Self {
        let h = world.stacked(cell) as f32;
        let mut hero = Self {
            name: "Hero".into(),
            profession,
            level,
            hp: 0,
            mp: 0,
            stamina: MAX_STAMINA,
            xp: 0,
            xp_ready_until: 0.0,
            fly_until: 0.0,
            flurry_until: 0.0,
            vortex_until: 0.0,
            defensive_stance: None,
            haste_until: 0.0,
            haste_scale: 1.0,
            r_weapon_scale: 1.0,
            exp: 0,
            skills: Vec::new(),
            died: None,
            ghost: false,
            cell,
            pos: world.cell_to_world(cell),
            run: true,
            facing: 0.0,
            aim: 0.0,
            act: Act::Stand { since: 0.0 },
            last_attack: None,
            last_battle: None,
            goal: None,
            far: None,
            hops: VecDeque::new(),
            route: VecDeque::new(),
            searched: None,
            chasing: None,
            queued_jump: None,
            queued_turn: None,
            foot: 0,
            lift: h,
            ground: h,
            last_update: 0.0,
            stamina_tick: 0.0,
            xp_tick: 0.0,
        };
        let s = hero.stats([]);
        hero.hp = s.max_hp;
        hero.mp = s.max_mp;
        hero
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
            self.xp_ready_until = now + crate::skill::XP_WINDOW_MS;
        }
    }

    pub fn consume_xp(&mut self, now: f64) {
        self.xp = 0;
        self.xp_ready_until = 0.0;
        self.xp_tick = now;
    }

    pub fn flying(&self, now: f64) -> bool {
        now < self.fly_until
    }

    pub fn vortex(&self, now: f64) -> bool {
        now < self.vortex_until
    }

    /// Movement and jump speed multiplier (`CRole::GetFrameInterval`: 2.0x for Cyclone/BladeFlurry,
    /// 1.5x for Oblivion).
    pub fn speed_mult(&self, now: f64) -> f32 {
        if now < self.flurry_until {
            2.0
        } else if now < self.haste_until {
            self.haste_scale.max(1.0)
        } else {
            1.0
        }
    }

    pub fn is_moving(&self) -> bool {
        matches!(self.act, Act::Move { .. } | Act::Jump { .. } | Act::Dash { .. })
    }

    /// Fatal Strike blink: moves immediately beside the target while keeping battle stance/cadence.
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
    }

    pub fn teleport(&mut self, world: &World, cell: IVec2, now: f64) {
        let h = world.stacked(cell) as f32;
        self.cell = cell;
        self.pos = world.cell_to_world(cell);
        self.act = Act::Stand { since: now };
        self.last_attack = None;
        self.last_battle = None;
        self.r_weapon_scale = 1.0;
        self.halt();
        self.queued_turn = None;
        self.lift = h;
        self.ground = h;
        self.last_update = now;
    }

    pub fn stats<'a>(&self, worn: impl IntoIterator<Item = &'a Item>) -> Stats {
        let lvl = self.level.saturating_sub(1);
        let mana_scale = match self.profession.0 {
            132..=135 | 142..=145 => u32::from(self.profession.0 % 10 + 1),
            _ => 1,
        };
        let mut s = Stats {
            max_hp: 120 + lvl * 30,
            max_mp: (40 + lvl * 5) * mana_scale,
            min_attack: 5 + lvl * 2,
            max_attack: 10 + lvl * 3,
            defense: 5 + lvl,
            magic_attack: 0,
            magic_defense: 0,
            dodge: 0,
        };
        for item in worn {
            s.max_hp += item.hp;
            s.max_mp += item.mp;
            s.min_attack += item.min_attack;
            s.max_attack += item.max_attack;
            s.defense += item.defense;
            s.magic_attack += item.magic_attack;
            s.magic_defense += item.magic_defense;
            s.dodge += item.dodge;
        }
        s
    }

    pub fn next_exp(&self) -> u64 {
        Self::level_exp(self.level)
    }

    pub(crate) fn level_exp(level: u32) -> u64 {
        let l = level.max(1) as u64;
        100 * l * l
    }

    pub fn exp_ratio(&self) -> f32 {
        (self.exp as f64 / self.next_exp() as f64).clamp(0.0, 1.0) as f32
    }

    pub fn clamp_vitals(&mut self, stats: &Stats) {
        self.hp = self.hp.min(stats.max_hp);
        self.mp = self.mp.min(stats.max_mp);
    }

    pub fn gain_exp<'a>(&mut self, amount: u64, worn: impl IntoIterator<Item = &'a Item>) {
        self.exp = self.exp.saturating_add(amount);
        let mut leveled = false;
        while self.exp >= self.next_exp() {
            self.exp -= self.next_exp();
            self.level += 1;
            leveled = true;
        }
        if leveled && !self.dead() {
            let s = self.stats(worn);
            self.hp = s.max_hp;
            self.mp = s.max_mp;
        }
    }

    pub fn busy(&self) -> bool {
        let acting = match self.act {
            Act::Stand { .. } => false,
            Act::Gesture { action, .. } => gesture_loop(action).is_none(),
            _ => true,
        };
        acting
            || self.goal.is_some()
            || self.far.is_some()
            || !self.hops.is_empty()
            || !self.route.is_empty()
            || self.queued_jump.is_some()
    }

    pub fn airborne(&self) -> bool {
        matches!(self.act, Act::Jump { .. })
    }

    /// The points still to walk or jump through, the last one the goal.
    pub fn trail(&self, world: &World) -> Vec<Vec2> {
        let hops = self.hops.iter().map(|&c| world.cell_to_world(c));
        self.route.iter().copied().chain(hops).collect()
    }

    /// `CRole::Show` hangs `CSayHello` its `ZoomPercent` (100 for players) above the lifted feet.
    pub fn bubble_world_pos(&self) -> Vec2 {
        self.pos - Vec2::new(0.0, self.lift + 100.0)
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
    }

    /// Goes to a world point the whole way round, however far: running, or with `leap`
    /// jumping from cell to cell of the way.
    pub fn travel_to(&mut self, target: Vec2, leap: bool) {
        self.halt();
        self.far = Some((target, leap));
    }

    pub fn walk_to(&mut self, world: &World, target: IVec2) {
        self.travel_to(world.cell_to_world(target), false);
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

    /// Stops where it stands.
    pub fn halt(&mut self) {
        self.goal = None;
        self.far = None;
        self.hops.clear();
        self.route.clear();
        self.searched = None;
        self.chasing = None;
        self.queued_jump = None;
    }

    pub fn gesture(&mut self, action: u32, now: f64, vfs: &Vfs, db: &RoleDb, model: &mut Model) -> bool {
        if matches!(self.act, Act::Jump { .. } | Act::Pick { .. } | Act::Attack { .. } | Act::Dash { .. })
            || matches!(self.act, Act::Gesture { action: current, .. } if current == action)
        {
            return false;
        }
        let Some(clip) = model.clip(vfs, db, action) else { return false };
        self.halt();
        self.queued_turn = None;
        self.act = Act::Gesture { action, since: now, frames: clip.frames as f32 };
        true
    }

    /// Falls dead where it stands.
    pub fn die(&mut self, now: f64) {
        self.halt();
        self.queued_turn = None;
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

    pub fn dead(&self) -> bool {
        self.died.is_some()
    }

    /// Flinches at a blow, if standing.
    pub fn flinch(&mut self, now: f64, vfs: &Vfs, db: &RoleDb, model: &mut Model) {
        if matches!(self.act, Act::Stand { .. }) && !self.ghost && !self.vortex(now) {
            let ms = model.frames(vfs, db, HURT) as f32 * ATTACK_FRAME_MS;
            if ms > 0.0 {
                self.act = Act::Attack { action: HURT, start: now, ms, frame_ms: ATTACK_FRAME_MS };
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
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
        rng: &mut Rng,
    ) -> (u32, f32) {
        self.halt();
        if target != self.pos {
            self.aim = facing(target - self.pos);
            self.facing = self.aim;
        }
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
        let frames = model.frames(vfs, db, action) as f32;
        let mut ms = frames * ATTACK_FRAME_MS;
        if model.stance() == 0 {
            ms = ms.max(UNARMED_ATTACK_MS);
        }
        let frame_ms = ms / frames;
        self.last_attack = Some((now, action));
        self.last_battle = Some(now);
        self.act = Act::Attack {
            action,
            start: now,
            ms,
            frame_ms,
        };
        (action, ms)
    }

    /// A spell's motion toward `target`, its clip at the swing's pace; returns how long it takes.
    #[allow(clippy::too_many_arguments)]
    pub fn cast(&mut self, now: f64, target: Vec2, action: u32, intone: f64, vfs: &Vfs, db: &RoleDb, model: &mut Model) -> f32 {
        self.halt();
        if target != self.pos {
            self.aim = facing(target - self.pos);
            self.facing = self.aim;
        }
        self.last_battle = Some(now);
        let ms = model.frames(vfs, db, action) as f32 * ATTACK_FRAME_MS;
        if !self.airborne() {
            self.act = Act::Attack { action, start: now, ms: ms.max(intone as f32), frame_ms: ATTACK_FRAME_MS };
        }
        ms
    }

    pub fn displaced(&self) -> bool {
        matches!(self.act, Act::Jump { action, .. } if action != JUMP)
    }

    pub fn displace(&mut self, cell: IVec2, motion: net::Displacement, now: f64, world: &World, vfs: &Vfs, db: &RoleDb, model: &mut Model) {
        use net::Displacement::*;
        self.halt();
        let (action, landing) = match motion {
            Knockup => (923, Some(924)),
            Drag | Blast | Knockback => (482, None),
        };
        let action = if model.clip(vfs, db, action).is_some() { action } else { HURT };
        let landing = landing.filter(|&action| model.clip(vfs, db, action).is_some());
        let height = world.stacked(cell) as f32;
        self.act = Act::Jump {
            action, landing, origin: self.pos, to: cell, start: now,
            ms: motion.duration() as f32,
            frame_ms: ATTACK_FRAME_MS,
            heights: [self.lift, height, self.lift.max(height) + motion.lift()],
        };
    }

    /// Dashes smoothly to `to` while playing `action` (Blade Tempest, `CRole::SwordRush`).
    #[allow(clippy::too_many_arguments)]
    pub fn dash(&mut self, now: f64, to: IVec2, world: &World, action: u32, vfs: &Vfs, db: &RoleDb, model: &mut Model) -> f32 {
        self.halt();
        let target = world.cell_to_world(to);
        if target != self.pos {
            self.aim = facing(target - self.pos);
            self.facing = self.aim;
        }
        self.last_battle = Some(now);
        // CRole::ProcessAction ends action 0x3a0 (928) after frame 9 (~297 ms); TraceEffectAliveTime=250.
        let clip_ms = model.frames(vfs, db, action) as f32 * ATTACK_FRAME_MS;
        let ms = clip_ms.min(9.0 * ATTACK_FRAME_MS).max(250.0);
        self.act = Act::Dash {
            action,
            origin: self.pos,
            to,
            start: now,
            ms,
            frame_ms: ATTACK_FRAME_MS,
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
        let dt = ((now - std::mem::replace(&mut self.last_update, now)) as f32).clamp(0.0, 50.0);
        let ticks = ((now - self.stamina_tick) / 1000.0) as u32;
        if ticks > 0 {
            let gain = match self.act {
                Act::Gesture { action: SIT, .. } => 15,
                Act::Gesture { action: 271, .. } => 7,
                _ => 3,
            };
            self.stamina = (self.stamina + ticks.saturating_mul(gain)).min(MAX_STAMINA);
            self.stamina_tick += f64::from(ticks) * 1000.0;
        }
        if self.xp_ready_until > 0.0 && now >= self.xp_ready_until {
            self.consume_xp(now);
        } else if !self.xp_ready(now) {
            let xp_ticks = ((now - self.xp_tick) / crate::skill::XP_TICK_MS) as u32;
            if xp_ticks > 0 {
                self.xp_tick += f64::from(xp_ticks) * crate::skill::XP_TICK_MS;
                self.add_xp(xp_ticks, now);
            }
        }
        if let Act::Dead { .. } = self.act {
            self.follow(now, world);
            return None;
        }
        let done = match self.act {
            Act::Jump { start, ms, .. }
            | Act::Pick { start, ms }
            | Act::Attack { start, ms, .. }
            | Act::Dash { start, ms, .. } => now - start >= ms as f64,
            Act::Stand { .. } | Act::Move { .. } | Act::Gesture { .. } | Act::Dead { .. } => true,
        };
        if !done {
            self.follow(now, world);
            return None;
        }
        if let Act::Jump { to, .. } | Act::Dash { to, .. } = self.act {
            let from = self.cell;
            self.cell = to;
            self.pos = world.cell_to_world(to);
            let landing = match self.act { Act::Jump { landing, .. } => landing, _ => None };
            self.act = Act::Stand { since: now };
            if let Some(action) = landing {
                let ms = model.frames(vfs, db, action) as f32 * ATTACK_FRAME_MS;
                self.act = Act::Attack { action, start: now, ms, frame_ms: ATTACK_FRAME_MS };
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
            if leap {
                self.route.clear();
                self.hops = world.hops(self.pos, to).into();
            } else {
                self.route = world.travel(self.pos, to).into();
            }
        }
        let can_jump = !self.vortex(now) && self.defensive_stance.is_none_or(|(_, until)| now >= until);
        if !can_jump {
            self.hops.clear();
        }
        if self.queued_jump.is_none() && !self.hops.is_empty() {
            // The farthest cell of the way one jump reaches.
            let mut pick = 0;
            for (i, &c) in self.hops.iter().enumerate() {
                if (c - self.cell).as_vec2().length().round() > JUMP_RANGE {
                    break;
                }
                if world.jump_target(self.cell, c) == Some(c) {
                    pick = i;
                }
            }
            self.queued_jump = self.hops.drain(..=pick).next_back();
        }
        if let Some(target) = self.queued_jump.take()
            && can_jump
            && let Some(cell) = world.jump_target(self.cell, target)
        {
            let (from, to) = (self.pos, world.cell_to_world(cell));
            let d = from.distance(to);
            let frame_ms = (33.0 * d / 300.0 + 1.0).floor().max(33.0) / self.speed_mult(now);
            let frames = model.frames(vfs, db, JUMP) as f32;
            let top = world.highest(self.cell, cell);
            let h = |c| world.stacked(c) as f32;
            self.aim = facing(to - from);
            self.facing = self.aim;
            self.act = Act::Jump {
                action: JUMP,
                landing: None,
                origin: from,
                to: cell,
                start: now,
                ms: frames * frame_ms,
                frame_ms,
                heights: [h(self.cell), h(cell), (h(top) + d / 3.0).trunc() + 20.0],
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
        if let Some((to, range)) = self.goal.take() {
            self.plan(world, to, range);
        }

        let mut started = None;
        if self.route.is_empty() {
            if matches!(self.act, Act::Move { .. }) {
                self.act = Act::Stand { since: now };
            }
            if let Act::Gesture { action, since, frames } = self.act
                && now - since >= (frames * GESTURE_FRAME_MS) as f64
            {
                match gesture_loop(action) {
                    Some(next) if next == action => {}
                    Some(next) if self.gesture(next, now, vfs, db, model) => started = Some(next),
                    _ => self.stop_gesture(now),
                }
            }
        } else {
            let run = self.running(now);
            let base = if run { RUN[0] } else { WALK };
            let speed = self.speed_mult(now);
            let clip_ms = |model: &mut Model, action| model.frames(vfs, db, action) as f32 * (STEP_FRAME_MS / speed);
            if let Act::Move { since, action } = self.act {
                let ms = clip_ms(model, action) as f64;
                if now - since >= ms {
                    // Keep the stride's phase unless a long frame left it behind.
                    let since = if now - since < 2.0 * ms { since + ms } else { now };
                    let action = self.step_action(run, vfs, db, model);
                    self.act = Act::Move { since, action };
                    started = Some(action);
                }
            } else {
                let action = self.step_action(run, vfs, db, model);
                self.act = Act::Move { since: now, action };
                started = Some(action);
            }
            let cells = dt * CELLS_PER_CLIP / clip_ms(model, base);
            if let Some(dir) = world::advance(&mut self.pos, &mut self.route, cells) {
                self.aim = facing(dir);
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

    /// Routes to `to`, searching only when a straight walk won't do and the goal cell changed.
    fn plan(&mut self, world: &World, to: Vec2, range: i32) {
        let cell = world.world_to_cell(to);
        if range == 0 && world::cells_between(self.pos, to) < STILL {
            self.route.clear();
            self.searched = None;
        } else if range == 0 && world.clear_walk(self.pos, to) {
            self.route = VecDeque::from([to]);
            self.searched = None;
        } else if self.searched == Some((cell, range)) {
            // Same cell as the last search: only the exact end point moves, or, once there or
            // at a wall, the cursor steers.
            match self.route.back_mut() {
                Some(last) if range == 0 && world.world_to_cell(*last) == cell => *last = to,
                Some(_) => {}
                None if range == 0 => self.route.extend(world.toward(self.pos, to)),
                None => {}
            }
        } else {
            self.route = world.route(self.pos, to, range).into();
            self.searched = Some((cell, range));
        }
    }

    pub fn running(&self, now: f64) -> bool {
        self.run && self.defensive_stance.is_none_or(|(_, until)| now >= until)
    }

    fn step_action(&mut self, run: bool, vfs: &Vfs, db: &RoleDb, model: &mut Model) -> u32 {
        self.foot ^= 1;
        match run {
            true if model.clip(vfs, db, RUN[self.foot]).is_some() => RUN[self.foot],
            true => RUN[0],
            false => WALK,
        }
    }

    fn follow(&mut self, now: f64, world: &World) {
        let h = |c| world.stacked(c) as f32;
        match self.act {
            Act::Jump {
                origin,
                to,
                start,
                ms,
                heights: [start_h, end_h, peak],
                ..
            } => {
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                self.pos = origin.lerp(world.cell_to_world(to), t);
                self.lift = if t <= 0.5 {
                    start_h + (peak - start_h) * (PI * t).sin()
                } else {
                    end_h + (peak - end_h) * (PI * (1.0 - t)).sin()
                }
                .trunc();
                self.ground = self.lift.min(h(self.visual_cell(world)));
            }
            Act::Dash { origin, to, start, .. } => {
                // MagicEffect.ini TraceEffectAliveTime=250 ms; CRole::ProcessAction snaps after frame 9.
                let t = (((now - start) as f32) / 250.0).clamp(0.0, 1.0);
                self.pos = origin.lerp(world.cell_to_world(to), t);
                self.cell = world.world_to_cell(self.pos);
                self.lift = h(self.cell);
                self.ground = self.lift;
            }
            Act::Move { .. } | Act::Stand { .. } | Act::Pick { .. } | Act::Attack { .. } | Act::Gesture { .. } | Act::Dead { .. } => {
                self.ground = h(self.cell);
                self.lift = self.ground + if self.flying(now) { 80.0 } else { 0.0 };
            }
        }
    }

    pub fn pose(&self, now: f64, model: &mut Model, vfs: &Vfs, db: &RoleDb) -> Pose {
        let flying = self.flying(now);
        let vortex = self.vortex(now);
        let (action, frame) = match self.act {
            Act::Stand { since } => {
                let battle = self.last_battle.is_some_and(|last| now - last < BATTLE_MS);
                let (action, frame_ms) = if vortex && model.clip(vfs, db, 912).is_some() {
                    (912, ATTACK_FRAME_MS)
                } else if flying && model.clip(vfs, db, 501).is_some() {
                    (501, STAND_MS)
                } else if battle && model.clip(vfs, db, BATTLE_STAND).is_some() {
                    (BATTLE_STAND, ATTACK_FRAME_MS)
                } else {
                    (STAND, STAND_MS)
                };
                let frames = model.frames(vfs, db, action) as f32;
                (action, (((now - since) as f32 / frame_ms) % frames).max(0.0))
            }
            Act::Move { since, action } => {
                let (action, frame_ms) = if vortex && model.clip(vfs, db, 912).is_some() {
                    (912, ATTACK_FRAME_MS)
                } else if flying && model.clip(vfs, db, 510).is_some() {
                    (510, STEP_FRAME_MS / self.speed_mult(now))
                } else {
                    (action, STEP_FRAME_MS / self.speed_mult(now))
                };
                let frames = model.frames(vfs, db, action) as f32;
                (action, (((now - since) as f32 / frame_ms) % frames).max(0.0))
            }
            Act::Jump {
                action, start, frame_ms, ..
            } => (action, (now - start) as f32 / frame_ms),
            Act::Pick { start, .. } => (PICK, (now - start) as f32 / PICK_FRAME_MS),
            Act::Gesture { action, since, frames } => {
                let frame = ((now - since) as f32 / GESTURE_FRAME_MS).max(0.0);
                (action, if gesture_loop(action) == Some(action) { frame % frames } else { frame })
            }
            Act::Attack { action, start, frame_ms, .. } | Act::Dash { action, start, frame_ms, .. } => {
                let action = if flying && matches!(action, 401..=404) && model.clip(vfs, db, 520).is_some() {
                    520
                } else {
                    action
                };
                (action, (now - start) as f32 / frame_ms)
            }
            Act::Dead { since } => {
                let fell = model.frames(vfs, db, DIE) as f32;
                let frame = (now - since) as f32 / ATTACK_FRAME_MS;
                if frame < fell {
                    (DIE, frame)
                } else if model.clip(vfs, db, LIE).is_some() {
                    (LIE, (frame - fell) % model.frames(vfs, db, LIE).max(1) as f32)
                } else {
                    (DIE, (fell - 1.0).max(0.0))
                }
            }
        };
        model.clip(vfs, db, action);
        Pose {
            action,
            frame,
            facing_deg: self.facing,
            feet: self.pos,
            lift: self.lift,
            ground: self.ground,
            scale: ROLE_SCALE,
            r_weapon_scale: self.r_weapon_scale,
        }
    }

    /// Where a jump under way lands.
    pub fn jump_dest(&self) -> Option<IVec2> {
        match self.act {
            Act::Jump { to, .. } => Some(to),
            _ => None,
        }
    }

    /// The attack or spell motion under way, and when it began.
    pub fn swing(&self) -> Option<(u32, f64)> {
        match self.act {
            Act::Attack { action, start, .. } | Act::Dash { action, start, .. } => Some((action, start)),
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

    /// Plays another hero's attack or spell motion, facing `facing` degrees.
    pub fn play(&mut self, now: f64, action: u32, facing: f32, vfs: &Vfs, db: &RoleDb, model: &mut Model) {
        self.halt();
        self.aim = facing;
        self.facing = facing;
        self.last_battle = Some(now);
        let ms = model.frames(vfs, db, action) as f32 * ATTACK_FRAME_MS;
        if ms > 0.0 && !self.airborne() {
            self.act = Act::Attack { action, start: now, ms, frame_ms: ATTACK_FRAME_MS };
        }
    }

    pub fn visual_cell(&self, world: &World) -> IVec2 {
        world.world_to_cell(self.pos)
    }
}
