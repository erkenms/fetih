//! Monsters: the hero's own offline, or the server's, which says where they walk, live and die.

use std::collections::VecDeque;

use anyhow::{Context, Result};
use glam::{IVec2, Vec2};
use tq::Vfs;
pub use tq::monster::{Kind, kinds};

use crate::hero::{CELLS_PER_CLIP, TURN_DEG_MS};
use crate::role::{self, Look, Model, Pose, ROLE_SCALE, RoleDb, facing, turn};
use crate::world::{self, World};
use crate::zoomnum::ZoomNum;

const STAND: u32 = 100;
const WALK: u32 = 110;
const BORN: u32 = 315;
const HURT: u32 = 320;
const DIE: u32 = 330;
const ATTACK: u32 = 401;
/// `CRole::HitFlying` knockback action (482) and `WhirlwindKick` airborne/landing actions (923/924).
const HIT_FLY: u32 = 482;
const KNOCKUP_AIR: u32 = 923;
const KNOCKUP_LAND: u32 = 924;
const STAND_MS: f32 = 66.0;
const FRAME_MS: f32 = 33.0;
const WANDER: i32 = 5;
const CORPSE_MS: f64 = 3000.0;
const RESPAWN_MS: f64 = 8000.0;
/// xorshift32: monsters only need to look restless, and the same seed keeps shots the same.
pub struct Rng(pub u32);

impl Rng {
    pub fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % n.max(1)
    }

    pub fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.below(hi.saturating_sub(lo) + 1)
    }
}

enum Act {
    Stand { since: f64 },
    /// Walking along `route` since `since`.
    Move { since: f64 },
    Once { action: u32, start: f64, ms: f32 },
    /// Forced drag, knockback, or vertical knock-up (Mortal Drag, Gale Bomb, Whirlwind Kick).
    Displace {
        origin: Vec2,
        to: IVec2,
        start: f64,
        ms: f32,
        peak_lift: f32,
        action: u32,
        land_action: Option<u32>,
        knockup: bool,
        die_after: bool,
    },
    Dead { since: f64 },
}

/// A poison takes `share` percent of the life left every `every` ms, `left` more times, but
/// never the last point.
pub struct Poison {
    pub share: u32,
    pub every: f64,
    pub next: f64,
    pub left: u32,
}

pub struct Monster {
    /// The server's id for it; 0 for the hero's own.
    pub id: u32,
    pub kind: Kind,
    pub hp: u32,
    pub cell: IVec2,
    pub pos: Vec2,
    home: IVec2,
    facing: f32,
    aim: f32,
    act: Act,
    route: VecDeque<Vec2>,
    next_wander: f64,
    last_update: f64,
    pub lift: f32,
    ground: f32,
    model: Model,
    /// Its triangles as last drawn, in world pixels, for the mouse.
    hull: Vec<[Vec2; 3]>,
    /// Where its name and life bar stand over its lifted feet, for good.
    height: f32,
    pub numbers: Vec<ZoomNum>,
    pub poison: Option<Poison>,
    pub black_spot_until: f64,
    pub fatigue_until: f64,
    pub shackled_until: f64,
    /// Out of the hero's sight, by the server's say.
    away: bool,
}

impl Monster {
    pub fn new(vfs: &Vfs, db: &RoleDb, world: &World, kind: &Kind, cell: IVec2) -> Result<Self> {
        let look = Look { body: kind.look, armor: 0, head: 0, stance: 0, right: None, left: None };
        let mut model = Model::load(vfs, db, &look)?;
        model.clip(vfs, db, STAND).with_context(|| format!("{} has no stand", kind.name))?;
        let height = height(&mut model, vfs, db, ROLE_SCALE * kind.zoom as f32 / 100.0)
            .unwrap_or(kind.zoom as f32);
        Ok(Self {
            id: 0,
            kind: kind.clone(),
            hp: kind.life,
            cell,
            pos: world.cell_to_world(cell),
            home: cell,
            facing: 0.0,
            aim: 0.0,
            act: Act::Stand { since: 0.0 },
            route: VecDeque::new(),
            next_wander: 0.0,
            last_update: 0.0,
            lift: world.stacked(cell) as f32,
            ground: world.stacked(cell) as f32,
            model,
            hull: Vec::new(),
            height,
            numbers: Vec::new(),
            poison: None,
            black_spot_until: 0.0,
            fatigue_until: 0.0,
            shackled_until: 0.0,
            away: false,
        })
    }

    pub fn alive(&self) -> bool {
        self.hp > 0 && !self.away
    }

    pub fn shown(&self, now: f64) -> bool {
        !self.away && !matches!(self.act, Act::Dead { since } if now - since > CORPSE_MS)
    }

    /// The server's monster walks to `cell`.
    pub fn walk_to(&mut self, world: &World, cell: IVec2) {
        if self.alive() {
            self.route = world.route(self.pos, world.cell_to_world(cell), 0).into();
        }
    }

    /// Comes into sight standing on `cell` with `hp` left.
    pub fn appear(&mut self, world: &World, cell: IVec2, hp: u32, now: f64) {
        self.away = false;
        self.hp = hp;
        self.place(world, cell);
        self.act = Act::Stand { since: now };
    }

    /// Is born again on `cell`.
    pub fn born(&mut self, world: &World, cell: IVec2, now: f64, vfs: &Vfs, db: &RoleDb) {
        self.away = false;
        self.hp = self.kind.life;
        self.place(world, cell);
        let ms = self.model.frames(vfs, db, BORN) as f32 * FRAME_MS;
        self.act = Act::Once { action: BORN, start: now, ms };
    }

    /// Swings at what stands at `at`; returns when the blow lands.
    pub fn strike(&mut self, now: f64, at: Vec2, vfs: &Vfs, db: &RoleDb) -> f64 {
        if !self.alive() {
            return now;
        }
        if at != self.pos {
            self.aim = facing(at - self.pos);
            self.facing = self.aim;
        }
        let ms = self.model.frames(vfs, db, ATTACK) as f32 * FRAME_MS;
        if ms > 0.0 {
            self.act = Act::Once { action: ATTACK, start: now, ms };
        }
        // As the hero's own swing: the blow lands a third of the way in.
        now + (ms as f64 * 0.35).clamp(200.0, 360.0)
    }

    /// Goes out of sight.
    pub fn hide(&mut self) {
        self.away = true;
        self.hull.clear();
        self.route.clear();
        self.numbers.clear();
        self.poison = None;
    }

    fn place(&mut self, world: &World, cell: IVec2) {
        self.cell = cell;
        self.pos = world.cell_to_world(cell);
        self.ground = world.stacked(cell) as f32;
        self.lift = self.ground;
        self.route.clear();
        self.hull.clear();
    }

    /// Whether a world point falls on the drawn figure (`CRole::IsMouseFocus` asks the model).
    pub fn covers(&self, p: Vec2) -> bool {
        role::covers(&self.hull, p)
    }

    pub fn set_hull(&mut self, hull: Vec<[Vec2; 3]>) {
        self.hull = hull;
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn look(&self) -> u32 {
        self.kind.look
    }

    /// What its poison takes now, if it's due.
    pub fn poisoned(&mut self, now: f64) -> Option<u32> {
        let p = self.poison.as_mut().filter(|p| now >= p.next)?;
        p.next += p.every;
        p.left = p.left.saturating_sub(1);
        let share = p.share;
        if p.left == 0 || !self.alive() {
            self.poison = None;
        }
        if self.hp <= 1 {
            return None;
        }
        let taken = (self.hp as u64 * share as u64 / 100).clamp(1, self.hp as u64 - 1) as u32;
        self.hp -= taken;
        Some(taken)
    }

    pub(crate) fn stop_walking(&mut self, world: &World) {
        self.route.clear();
        self.ground = world.stacked(self.cell) as f32;
        self.lift = self.ground;
    }

    /// Smoothly drags, knocks back, or kicks the monster into the air to `to`.
    /// When `knockup` is true (Whirlwind Kick), plays `923` (lying flat in air) + `924` (fall & get up)
    /// when the look has them, or falls back to `DIE` (`330`, flipped onto its back) while airborne.
    #[allow(clippy::too_many_arguments)]
    pub fn displace(
        &mut self,
        now: f64,
        to: IVec2,
        ms: f32,
        peak_lift: f32,
        knockup: bool,
        face_from: Option<Vec2>,
        vfs: &Vfs,
        db: &RoleDb,
    ) {
        if let Some(from) = face_from.filter(|&from| self.pos != from) {
            self.aim = facing(from - self.pos);
            self.facing = self.aim;
        }
        self.route.clear();
        self.next_wander = now + ms as f64 + 2500.0;
        let die_after = !self.alive();
        let (action, land_action) = if knockup {
            if self.model.clip(vfs, db, KNOCKUP_AIR).is_some() {
                let land = self.model.clip(vfs, db, KNOCKUP_LAND).map(|_| KNOCKUP_LAND);
                (KNOCKUP_AIR, land)
            } else {
                // Non-humanoid monsters lack 923/924; DIE (330) flips them onto their backs in mid-air.
                let act = if self.model.clip(vfs, db, DIE).is_some() { DIE } else { HURT };
                (act, None)
            }
        } else if self.model.clip(vfs, db, HIT_FLY).is_some() {
            (HIT_FLY, None)
        } else {
            self.model.clip(vfs, db, HURT);
            (HURT, None)
        };
        self.act = Act::Displace {
            origin: self.pos,
            to,
            start: now,
            ms: ms.max(1.0),
            peak_lift,
            action,
            land_action,
            knockup,
            die_after,
        };
    }

    /// Takes a blow, turning toward its source when given; true when it kills.
    pub fn hurt(&mut self, now: f64, damage: u32, from: Option<Vec2>, world: &World, vfs: &Vfs, db: &RoleDb) -> bool {
        if !self.alive() {
            return false;
        }
        self.hp = self.hp.saturating_sub(damage);
        if let Some(from) = from.filter(|&from| self.pos != from) {
            self.aim = facing(from - self.pos);
            self.facing = self.aim;
        }
        self.route.clear();
        self.next_wander = now + 4000.0;
        self.ground = world.stacked(self.cell) as f32;
        self.lift = self.ground;
        if self.alive() {
            let ms = self.model.frames(vfs, db, HURT) as f32 * FRAME_MS;
            self.act = Act::Once { action: HURT, start: now, ms };
            false
        } else {
            self.model.clip(vfs, db, DIE);
            self.act = Act::Dead { since: now };
            self.poison = None;
            self.black_spot_until = 0.0;
            self.fatigue_until = 0.0;
            true
        }
    }

    pub fn update(&mut self, now: f64, world: &World, vfs: &Vfs, db: &RoleDb, rng: &mut Rng) {
        let dt = ((now - std::mem::replace(&mut self.last_update, now)) as f32).clamp(0.0, 50.0);
        self.numbers.retain(|n| !n.done(now));
        match self.act {
            // The server's are born again when it says.
            Act::Dead { .. } if self.id != 0 => return,
            Act::Dead { since } => {
                if now - since > RESPAWN_MS && now >= self.shackled_until {
                    self.hp = self.kind.life;
                    self.cell = self.home;
                    self.pos = world.cell_to_world(self.home);
                    self.ground = world.stacked(self.home) as f32;
                    self.lift = self.ground;
                    self.shackled_until = 0.0;
                    let ms = self.model.frames(vfs, db, BORN) as f32 * FRAME_MS;
                    self.act = Act::Once { action: BORN, start: now, ms };
                }
                return;
            }
            Act::Displace { origin, to, start, ms, peak_lift, land_action, knockup, die_after, .. } => {
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                let dest = world.cell_to_world(to);
                self.pos = origin.lerp(dest, t);
                self.cell = world.world_to_cell(self.pos);
                self.ground = world.stacked(self.cell) as f32;
                let arc = if knockup {
                    // Launch quickly into the air, hang supine, then drop back down onto its back.
                    if t < 0.25 {
                        (std::f32::consts::FRAC_PI_2 * (t / 0.25)).sin()
                    } else if t < 0.55 {
                        1.0
                    } else {
                        let fall = (t - 0.55) / 0.45;
                        (1.0 - fall * fall).max(0.0)
                    }
                } else {
                    (std::f32::consts::PI * t).sin()
                };
                self.lift = self.ground + peak_lift * arc;
                if t >= 1.0 {
                    self.cell = to;
                    self.pos = dest;
                    self.ground = world.stacked(to) as f32;
                    self.lift = self.ground;
                    if die_after || !self.alive() {
                        self.model.clip(vfs, db, DIE);
                        self.act = Act::Dead { since: now };
                    } else if let Some(land) = land_action {
                        let land_ms = self.model.frames(vfs, db, land) as f32 * FRAME_MS;
                        self.act = Act::Once { action: land, start: now, ms: land_ms };
                    } else {
                        self.act = Act::Stand { since: now };
                    }
                }
                return;
            }
            Act::Once { start, ms, .. } if now - start < ms as f64 => return,
            _ => {}
        }
        if !self.route.is_empty() {
            if !matches!(self.act, Act::Move { .. }) {
                self.act = Act::Move { since: now };
            }
            let clip_ms = self.model.frames(vfs, db, WALK) as f32 * FRAME_MS;
            let cells = dt * CELLS_PER_CLIP / clip_ms;
            if let Some(dir) = world::advance(&mut self.pos, &mut self.route, cells) {
                self.aim = facing(dir);
            }
            self.cell = world.world_to_cell(self.pos);
            let h = world.stacked(self.cell) as f32;
            self.lift += (h - self.lift).clamp(-cells * 50.0, cells * 50.0);
            self.ground = self.lift;
            self.facing = turn(self.facing, self.aim, dt * TURN_DEG_MS);
            return;
        }
        if !matches!(self.act, Act::Stand { .. }) {
            self.act = Act::Stand { since: now };
        }
        self.facing = turn(self.facing, self.aim, dt * TURN_DEG_MS);
        if self.id == 0 && now >= self.next_wander {
            self.next_wander = now + rng.range(2500, 7000) as f64;
            let r = WANDER * 2 + 1;
            let goal = self.home
                + IVec2::new(rng.below(r as u32) as i32 - WANDER, rng.below(r as u32) as i32 - WANDER);
            if world.walkable(goal) {
                self.route = world.route(self.pos, world.cell_to_world(goal), 0).into();
            }
        }
    }

    pub fn pose(&mut self, now: f64, vfs: &Vfs, db: &RoleDb) -> Pose {
        let (action, frame) = match self.act {
            Act::Stand { since } => {
                let frames = self.model.frames(vfs, db, STAND) as f32;
                (STAND, ((now - since) as f32 / STAND_MS) % frames)
            }
            Act::Move { since } => {
                // A walk loops its clip for as long as the route lasts.
                let frames = self.model.frames(vfs, db, WALK) as f32;
                (WALK, ((now - since) as f32 / FRAME_MS) % frames)
            }
            Act::Once { action, start, .. } => (action, (now - start) as f32 / FRAME_MS),
            Act::Displace { start, ms, action, knockup, .. } => {
                let frames = self.model.frames(vfs, db, action) as f32;
                let frame = if knockup && action == KNOCKUP_AIR {
                    ((now - start) as f32 / FRAME_MS) % frames.max(1.0)
                } else if knockup && action == DIE {
                    // Hold the flipped-onto-back peak pose while airborne, then settle on landing.
                    let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                    (frames - 1.0).max(0.0) * (t * 2.2).min(1.0)
                } else {
                    (now - start) as f32 / FRAME_MS
                };
                (action, frame)
            }
            Act::Dead { since } => (DIE, (now - since) as f32 / FRAME_MS),
        };
        self.model.clip(vfs, db, action);
        Pose {
            action,
            frame: frame.max(0.0),
            facing_deg: self.facing,
            feet: self.pos,
            lift: self.lift,
            ground: self.ground,
            scale: ROLE_SCALE * self.kind.zoom as f32 / 100.0,
            r_weapon_scale: 1.0,
        }
    }

    pub fn model(&mut self) -> &mut Model {
        &mut self.model
    }
}

/// How high a name sits over a figure: the middle of its tops through the stand and walk loops,
/// so a bird's wings that rise standing and fall walking neither bury it nor leave it floating.
fn height(model: &mut Model, vfs: &Vfs, db: &RoleDb, scale: f32) -> Option<f32> {
    let (mut verts, mut indices, mut batches) = (Vec::new(), Vec::new(), Vec::new());
    let mut tops = Vec::new();
    for action in [STAND, WALK] {
        for frame in 0..model.frames(vfs, db, action) {
            let pose = Pose {
                action,
                frame: frame as f32,
                facing_deg: 0.0,
                feet: Vec2::ZERO,
                lift: 0.0,
                ground: 0.0,
                scale,
                r_weapon_scale: 1.0,
            };
            verts.clear();
            indices.clear();
            batches.clear();
            model.build(&pose, &crate::gfx::Graphics::default(), &mut verts, &mut indices, &mut batches);
            let top = batches
                .iter()
                .filter(|b: &&crate::gfx::Batch| !b.shadow)
                .flat_map(|b| &indices[b.first as usize..(b.first + b.count) as usize])
                .map(|&i| verts[i as usize].pos[1])
                .reduce(f32::min);
            tops.extend(top.map(|t: f32| -t));
        }
    }
    tops.sort_by(f32::total_cmp);
    tops.get(tops.len() / 2).copied()
}
