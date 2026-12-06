use std::collections::VecDeque;
use std::f32::consts::PI;

use glam::{IVec2, Vec2};
use tq::Vfs;
use tq::item::Item;

use crate::role::{Model, Pose, ROLE_SCALE, RoleDb, facing};
use crate::world::World;

const STAND: u32 = 100;
const WALK: u32 = 110;
const RUN: [u32; 2] = [120, 121];
const JUMP: u32 = 130;
const PICK: u32 = 280;
const STAND_MS: f32 = 66.0;
const STEP_FRAME_MS: f32 = 25.0;
const PICK_FRAME_MS: f32 = 33.0;
const ATTACK_FRAME_MS: f32 = 33.0;
pub const MELEE_RANGE: i32 = 1;

enum Act {
    Stand {
        since: f64,
    },
    Step {
        from: IVec2,
        to: IVec2,
        start: f64,
        ms: f32,
        action: u32,
    },
    Jump {
        from: IVec2,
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
    Attack {
        action: u32,
        start: f64,
        ms: f32,
    },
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

pub struct Hero {
    pub name: String,
    pub class: String,
    pub level: u32,
    pub hp: u32,
    pub mp: u32,
    pub exp: u64,
    pub cell: IVec2,
    pub pos: Vec2,
    pub run: bool,
    facing: f32,
    act: Act,
    goal: Option<IVec2>,
    path: VecDeque<IVec2>,
    queued_jump: Option<IVec2>,
    queued_turn: Option<f32>,
    foot: usize,
    lift: f32,
    ground: f32,
}

impl Hero {
    pub fn new(world: &World, cell: IVec2) -> Self {
        let h = world.stacked(cell) as f32;
        let mut hero = Self {
            name: "Hero".into(),
            class: "Trojan".into(),
            level: 1,
            hp: 0,
            mp: 0,
            exp: 0,
            cell,
            pos: world.cell_to_world(cell),
            run: true,
            facing: 0.0,
            act: Act::Stand { since: 0.0 },
            goal: None,
            path: VecDeque::new(),
            queued_jump: None,
            queued_turn: None,
            foot: 0,
            lift: h,
            ground: h,
        };
        let s = hero.stats([]);
        hero.hp = s.max_hp;
        hero.mp = s.max_mp;
        hero
    }

    pub fn teleport(&mut self, world: &World, cell: IVec2, now: f64) {
        let h = world.stacked(cell) as f32;
        self.cell = cell;
        self.pos = world.cell_to_world(cell);
        self.act = Act::Stand { since: now };
        self.goal = None;
        self.path.clear();
        self.queued_jump = None;
        self.queued_turn = None;
        self.lift = h;
        self.ground = h;
    }

    pub fn stats<'a>(&self, worn: impl IntoIterator<Item = &'a Item>) -> Stats {
        let lvl = self.level.saturating_sub(1);
        let mut s = Stats {
            max_hp: 120 + lvl * 30,
            max_mp: 40 + lvl * 5,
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
        let l = self.level.max(1) as u64;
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
        if leveled {
            let s = self.stats(worn);
            self.hp = s.max_hp;
            self.mp = s.max_mp;
        }
    }

    pub fn busy(&self) -> bool {
        !matches!(self.act, Act::Stand { .. })
            || self.goal.is_some()
            || !self.path.is_empty()
            || self.queued_jump.is_some()
    }

    pub fn path(&self) -> &VecDeque<IVec2> {
        &self.path
    }

    /// `CRole::Show` hangs `CSayHello` its `ZoomPercent` (100 for players) above the lifted feet.
    pub fn bubble_world_pos(&self) -> Vec2 {
        self.pos - Vec2::new(0.0, self.lift + 100.0)
    }

    /// True when the hero faces the right half of the screen (`CSayHello::ShowWords` picks `DialogL`).
    pub fn facing_right(&self) -> bool {
        let dir = ((self.facing / 45.0).round() as i32).rem_euclid(8);
        (dir + 7) % 8 <= 3
    }

    pub fn walk_to(&mut self, target: IVec2) {
        if self.goal != Some(target) || self.path.is_empty() {
            self.goal = Some(target);
        }
        self.queued_jump = None;
    }

    /// Jumps toward `target`, as far as the ground allows.
    pub fn jump_to(&mut self, target: IVec2) {
        self.goal = None;
        self.path.clear();
        self.queued_jump = Some(target);
    }

    /// Turns to face a screen point without moving.
    pub fn turn_to(&mut self, world: &World, target: IVec2) {
        self.goal = None;
        self.path.clear();
        self.queued_jump = None;
        let d = world.cell_to_world(target) - world.cell_to_world(self.cell);
        if d != Vec2::ZERO {
            self.queued_turn = Some(facing(d, true));
        }
    }

    /// Stops at the end of the step it's on.
    pub fn halt(&mut self) {
        self.goal = None;
        self.path.clear();
        self.queued_jump = None;
    }

    /// Swings `action` (401 and on) toward `target`; returns how long the swing takes.
    pub fn attack(&mut self, now: f64, target: Vec2, action: u32, vfs: &Vfs, db: &RoleDb, model: &mut Model) -> f32 {
        self.halt();
        if target != self.pos {
            self.facing = facing(target - self.pos, true);
        }
        let ms = model.frames(vfs, db, action) as f32 * ATTACK_FRAME_MS;
        self.act = Act::Attack { action, start: now, ms };
        ms
    }

    /// Bends down to pick up an item on the hero's cell (action 280).
    pub fn start_pick(&mut self, now: f64, vfs: &Vfs, db: &RoleDb, model: &mut Model) {
        self.goal = None;
        self.path.clear();
        self.queued_jump = None;
        let frames = model.frames(vfs, db, PICK) as f32;
        self.act = Act::Pick {
            start: now,
            ms: frames * PICK_FRAME_MS,
        };
    }

    pub fn update(
        &mut self,
        now: f64,
        world: &World,
        melee_target: Option<IVec2>,
        vfs: &Vfs,
        db: &RoleDb,
        model: &mut Model,
    ) -> Option<u32> {
        let done = match &self.act {
            Act::Step { start, ms, .. }
            | Act::Jump { start, ms, .. }
            | Act::Pick { start, ms }
            | Act::Attack { start, ms, .. } => now - start >= *ms as f64,
            Act::Stand { .. } => true,
        };
        if !done {
            self.follow(now, world);
            return None;
        }
        if let Act::Step { from, to, .. } | Act::Jump { from, to, .. } = self.act {
            self.cell = to;
            self.pos = world.cell_to_world(to);
            if world.portal(from, to).is_some() {
                self.goal = None;
                self.path.clear();
                self.queued_jump = None;
                self.act = Act::Stand { since: now };
                self.follow(now, world);
                return None;
            }
        }
        if let Some(target) = melee_target {
            self.goal = None;
            self.queued_jump = None;
            self.path = world.path_within(self.cell, target, MELEE_RANGE).into();
        } else if let Some(goal) = self.goal.take() {
            self.path = world.path(self.cell, goal).into();
        }
        if let Some(f) = self.queued_turn.take() {
            self.facing = f;
        }
        let from = self.pos;
        let mut started = None;
        if let Some(target) = self.queued_jump.take()
            && let Some(cell) = world.jump_target(self.cell, target)
        {
            let to = world.cell_to_world(cell);
            let d = from.distance(to);
            let frame_ms = (33.0 * d / 300.0 + 1.0).floor().max(33.0);
            let frames = model.frames(vfs, db, JUMP) as f32;
            let top = world.highest(self.cell, cell);
            let h = |c| world.stacked(c) as f32;
            self.facing = facing(to - from, false);
            self.act = Act::Jump {
                from: self.cell,
                to: cell,
                start: now,
                ms: frames * frame_ms,
                frame_ms,
                heights: [h(self.cell), h(cell), (h(top) + d / 3.0).trunc() + 20.0],
            };
            started = Some(JUMP);
        } else if let Some(next) = self.path.pop_front() {
            if !world.can_step(self.cell, next) {
                self.path.clear();
                self.act = Act::Stand { since: now };
                return None;
            }
            self.foot ^= 1;
            let action = match self.run {
                true if model.clip(vfs, db, RUN[self.foot]).is_some() => RUN[self.foot],
                true => RUN[0],
                false => WALK,
            };
            let ms = model.frames(vfs, db, action) as f32 * STEP_FRAME_MS;
            self.facing = facing(world.cell_to_world(next) - from, true);
            self.act = Act::Step {
                from: self.cell,
                to: next,
                start: now,
                ms,
                action,
            };
            started = Some(action);
        } else if !matches!(self.act, Act::Stand { .. }) {
            model.clip(vfs, db, STAND);
            self.act = Act::Stand { since: now };
        }
        self.follow(now, world);
        started
    }

    fn follow(&mut self, now: f64, world: &World) {
        let h = |c| world.stacked(c) as f32;
        match self.act {
            Act::Step {
                from,
                to,
                start,
                ms,
                ..
            } => {
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                self.pos = world.cell_to_world(from).lerp(world.cell_to_world(to), t);
                self.lift = h(from) + (h(to) - h(from)) * t;
                self.ground = self.lift;
            }
            Act::Jump {
                from,
                to,
                start,
                ms,
                heights: [start_h, end_h, peak],
                ..
            } => {
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                self.pos = world.cell_to_world(from).lerp(world.cell_to_world(to), t);
                self.lift = if t <= 0.5 {
                    start_h + (peak - start_h) * (PI * t).sin()
                } else {
                    end_h + (peak - end_h) * (PI * (1.0 - t)).sin()
                }
                .trunc();
                self.ground = self.lift.min(h(self.visual_cell(world)));
            }
            Act::Stand { .. } | Act::Pick { .. } | Act::Attack { .. } => {
                self.lift = h(self.cell);
                self.ground = self.lift;
            }
        }
    }

    pub fn pose(&self, now: f64, model: &mut Model, vfs: &Vfs, db: &RoleDb) -> Pose {
        let (action, frame) = match self.act {
            Act::Stand { since } => {
                let frames = model.frames(vfs, db, STAND) as f32;
                (STAND, (((now - since) as f32 / STAND_MS) % frames).max(0.0))
            }
            Act::Step { start, action, .. } => (action, (now - start) as f32 / STEP_FRAME_MS),
            Act::Jump {
                start, frame_ms, ..
            } => (JUMP, (now - start) as f32 / frame_ms),
            Act::Pick { start, .. } => (PICK, (now - start) as f32 / PICK_FRAME_MS),
            Act::Attack { action, start, .. } => (action, (now - start) as f32 / ATTACK_FRAME_MS),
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
        }
    }

    pub fn visual_cell(&self, world: &World) -> IVec2 {
        world.world_to_cell(self.pos)
    }
}
