use std::collections::VecDeque;

use glam::{IVec2, Vec2};
use tq::Vfs;

use crate::role::{Model, Pose, ROLE_SCALE, RoleDb, facing};
use crate::world::World;

const STAND: u32 = 100;
const WALK: [u32; 2] = [110, 111];
const RUN: [u32; 2] = [120, 121];
const JUMP: u32 = 130;
const STAND_MS: f32 = 66.0;
const STEP_FRAME_MS: f32 = 25.0;
pub const JUMP_RANGE: f32 = 16.0;

enum Act {
    Stand {
        since: f64,
    },
    Step {
        from: Vec2,
        to: Vec2,
        cell: IVec2,
        start: f64,
        ms: f32,
        action: u32,
    },
    Jump {
        from: Vec2,
        to: Vec2,
        cell: IVec2,
        start: f64,
        ms: f32,
        frame_ms: f32,
        peak: f32,
    },
}

pub struct Hero {
    pub cell: IVec2,
    pub pos: Vec2,
    pub run: bool,
    facing: f32,
    act: Act,
    path: VecDeque<IVec2>,
    queued_jump: Option<IVec2>,
    foot: usize,
    lift: f32,
}

impl Hero {
    pub fn new(world: &World, cell: IVec2) -> Self {
        Self {
            cell,
            pos: world.cell_to_world(cell),
            run: true,
            facing: 0.0,
            act: Act::Stand { since: 0.0 },
            path: VecDeque::new(),
            queued_jump: None,
            foot: 0,
            lift: 0.0,
        }
    }

    pub fn busy(&self) -> bool {
        !matches!(self.act, Act::Stand { .. })
            || !self.path.is_empty()
            || self.queued_jump.is_some()
    }

    pub fn walk_to(&mut self, world: &World, target: IVec2) {
        let from = match self.act {
            Act::Step { cell, .. } | Act::Jump { cell, .. } => cell,
            Act::Stand { .. } => self.cell,
        };
        self.path = world.path(from, target).into();
        self.queued_jump = None;
    }

    pub fn jump_to(&mut self, world: &World, target: IVec2) {
        let d = (target - self.cell).as_vec2().length();
        if d < 0.5 || d.round() > JUMP_RANGE || !world.walkable(target) {
            return;
        }
        self.path.clear();
        self.queued_jump = Some(target);
    }

    pub fn update(&mut self, now: f64, world: &World, vfs: &Vfs, db: &RoleDb, model: &mut Model) {
        let done = match &self.act {
            Act::Step { start, ms, .. } | Act::Jump { start, ms, .. } => now - start >= *ms as f64,
            Act::Stand { .. } => true,
        };
        if !done {
            self.follow(now);
            return;
        }
        if let Act::Step { cell, to, .. } | Act::Jump { cell, to, .. } = self.act {
            self.cell = cell;
            self.pos = to;
        }
        self.lift = 0.0;
        let from = self.pos;
        if let Some(target) = self.queued_jump.take() {
            let to = world.cell_to_world(target);
            let d = from.distance(to);
            let frame_ms = (33.0 * d / 300.0 + 1.0).floor().max(33.0);
            let frames = model.frames(vfs, db, JUMP) as f32;
            self.facing = facing(to - from, false);
            self.act = Act::Jump {
                from,
                to,
                cell: target,
                start: now,
                ms: frames * frame_ms,
                frame_ms,
                peak: (d / 3.0).trunc() + 20.0,
            };
        } else if let Some(next) = self.path.pop_front() {
            if !world.can_step(self.cell, next) {
                self.path.clear();
                self.act = Act::Stand { since: now };
                return;
            }
            let to = world.cell_to_world(next);
            self.foot ^= 1;
            let action = if self.run {
                RUN[self.foot]
            } else {
                WALK[self.foot]
            };
            let action = if model.clip(vfs, db, action).is_some() {
                action
            } else if self.run {
                RUN[0]
            } else {
                WALK[0]
            };
            let ms = model.frames(vfs, db, action) as f32 * STEP_FRAME_MS;
            self.facing = facing(to - from, true);
            self.act = Act::Step {
                from,
                to,
                cell: next,
                start: now,
                ms,
                action,
            };
        } else if !matches!(self.act, Act::Stand { .. }) {
            model.clip(vfs, db, STAND);
            self.act = Act::Stand { since: now };
        }
        self.follow(now);
    }

    fn follow(&mut self, now: f64) {
        match self.act {
            Act::Step {
                from,
                to,
                start,
                ms,
                ..
            } => {
                self.pos = from.lerp(to, ((now - start) as f32 / ms).clamp(0.0, 1.0));
            }
            Act::Jump {
                from,
                to,
                start,
                ms,
                peak,
                ..
            } => {
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                self.pos = from.lerp(to, t);
                self.lift = peak * (std::f32::consts::PI * t).sin();
            }
            Act::Stand { .. } => {}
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
        };
        model.clip(vfs, db, action);
        Pose {
            action,
            frame,
            facing_deg: self.facing,
            feet: self.pos,
            lift: self.lift,
            scale: ROLE_SCALE,
        }
    }

    pub fn visual_cell(&self, world: &World) -> IVec2 {
        world.world_to_cell(self.pos)
    }
}
