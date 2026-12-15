//! Monsters, as the server says where they walk, swing, live and die.

use std::collections::VecDeque;

use anyhow::{Context, Result};
pub use data::Monster as Kind;
use glam::{IVec2, Vec2};
use tq::Vfs;

use crate::hero::{CELLS_PER_CLIP, TURN_DEG_MS};
use crate::role::{Look, Model, Pose, ROLE_SCALE, RoleDb, facing, turn};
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
const CORPSE_MS: f64 = 3000.0;
/// A hero's body bottom and top over its feet, as `height` measures them.
const HERO_BODY: (f32, f32) = (-7.5, 122.0);
/// How high `poisonstate`'s particles center over a hero's feet.
const WORN_AT: f32 = 90.0;
/// When Whirlwind Kick's four blows land across the 792 ms airborne window (rise + peak spin).
const BLOW_START: f32 = 0.12;
const BLOW_SPAN: f32 = 0.50;
/// Subtle downward jiggle on each kick blow, as a share of peak lift.
const DIP: f32 = 0.06;
/// Minimum natural hover height (px above feet) to treat a monster as floating in air.
const HOVER_MIN: f32 = 5.0;
/// Whirlwind Kick's blows on each target, the same on every client.
const KICK_HITS: u32 = 4;
/// xorshift32: blows only need to vary, and the same seed keeps shots the same.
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
    Stand {
        since: f64,
    },
    /// Walking along `route` since `since`.
    Move {
        since: f64,
    },
    Once {
        action: u32,
        start: f64,
        ms: f32,
    },
    /// Forced drag, knockback, or vertical knock-up (Mortal Drag, Gale Bomb, Whirlwind Kick).
    Displace {
        origin: Vec2,
        to: IVec2,
        start: f64,
        ms: f32,
        peak_lift: f32,
        action: u32,
        land_action: Option<u32>,
        motion: net::Displacement,
        /// Blows that bounce it at the top of a knock-up.
        hits: u32,
        /// When it bounces no more: the end of the bounce it died in.
        still: f64,
    },
    Dead {
        since: f64,
    },
}

pub use rules::status::Poison;

pub struct Monster {
    /// The server's id for it.
    pub id: u32,
    pub kind: Kind,
    pub hp: u32,
    pub cell: IVec2,
    pub pos: Vec2,
    facing: f32,
    aim: f32,
    act: Act,
    route: VecDeque<Vec2>,
    /// Where the walk toward the route's next point began, and that point.
    leg: (Vec2, Vec2),
    last_update: f64,
    pub lift: f32,
    ground: f32,
    model: Model,
    /// Its triangles as last drawn, in world pixels, for the mouse.
    hull: crate::role::Hull,
    /// Where its name and life bar stand over its lifted feet, for good.
    height: f32,
    /// Where the bottom of its body stands over its lifted feet: a bird's off the ground.
    bottom: f32,
    pub numbers: Vec<ZoomNum>,
    pub poison: Option<Poison>,
    pub black_spot_until: f64,
    /// Out of the hero's sight, by the server's say.
    away: bool,
}

impl Monster {
    pub fn new(vfs: &Vfs, db: &RoleDb, world: &World, kind: &Kind, cell: IVec2) -> Result<Self> {
        let look = Look {
            body: kind.look,
            armor: 0,
            head: 0,
            stance: 0,
            right: None,
            left: None,
            mount: None,
        };
        let mut model = if kind.npc {
            Model::npc(vfs, db, kind.look)?
        } else {
            Model::load(vfs, db, &look)?
        };
        model
            .clip(vfs, db, STAND)
            .with_context(|| format!("{} has no stand", kind.name))?;
        let (height, bottom) = cached_height(kind.npc, kind.look, kind.size, &mut model, vfs, db)
            .unwrap_or((kind.size as f32, 0.0));
        Ok(Self {
            id: 0,
            kind: kind.clone(),
            hp: kind.life,
            cell,
            pos: world.cell_to_world(cell),
            facing: 0.0,
            aim: 0.0,
            act: Act::Stand { since: 0.0 },
            route: VecDeque::new(),
            leg: (Vec2::NAN, Vec2::NAN),
            last_update: 0.0,
            lift: world.stacked(cell) as f32,
            ground: world.stacked(cell) as f32,
            model,
            hull: crate::role::Hull::default(),
            height,
            bottom,
            numbers: Vec::new(),
            poison: None,
            black_spot_until: 0.0,
            away: false,
        })
    }

    pub fn alive(&self) -> bool {
        self.hp > 0 && !self.away
    }

    pub fn just_died(&self, now: f64) -> bool {
        matches!(self.act, Act::Dead { since } if now - since < 250.0)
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
        self.away = hp == 0;
        self.hp = hp;
        self.numbers.clear();
        self.poison = None;
        self.black_spot_until = 0.0;
        self.place(world, cell);
        self.act = Act::Stand { since: now };
    }

    /// Is born again on `cell`.
    pub fn born(&mut self, world: &World, cell: IVec2, now: f64, vfs: &Vfs, db: &RoleDb) {
        self.away = false;
        self.hp = self.kind.life;
        self.numbers.clear();
        self.poison = None;
        self.black_spot_until = 0.0;
        self.place(world, cell);
        let ms = self.model.frames(vfs, db, BORN) as f32 * FRAME_MS;
        self.act = Act::Once {
            action: BORN,
            start: now,
            ms,
        };
    }

    /// Swings at what stands at `at`.
    pub fn strike(&mut self, now: f64, at: Vec2, vfs: &Vfs, db: &RoleDb) {
        if !self.alive() {
            return;
        }
        if at != self.pos {
            self.aim = facing(at - self.pos);
            self.facing = self.aim;
        }
        let ms = self.model.frames(vfs, db, ATTACK) as f32 * FRAME_MS;
        if ms > 0.0 {
            self.act = Act::Once {
                action: ATTACK,
                start: now,
                ms,
            };
        }
    }

    /// Goes out of sight.
    pub fn hide(&mut self) {
        self.away = true;
        self.hull.clear();
        self.route.clear();
        self.numbers.clear();
        self.poison = None;
        self.black_spot_until = 0.0;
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
        self.hull.covers(p)
    }

    pub fn set_hull(&mut self, hull: impl Into<crate::role::Hull>) {
        self.hull = hull.into();
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    /// Natural hover height above the monster's feet (0 for ground monsters, >0 for flyers).
    pub fn hover(&self) -> f32 {
        self.bottom.max(0.0)
    }

    /// Where an effect worn on a hero's body (`poisonstate`) draws from, so it sits as high on this
    /// body as on a hero's: a pheasant's low, a bird's up where it flies.
    pub fn body_anchor(&self) -> Vec2 {
        let share = (WORN_AT - HERO_BODY.0) / (HERO_BODY.1 - HERO_BODY.0);
        let at = self.bottom + share * (self.height - self.bottom);
        self.pos - Vec2::new(0.0, self.lift + at - WORN_AT)
    }

    pub fn look(&self) -> u32 {
        self.kind.look
    }

    /// What its poison takes now, if it's due.
    pub fn poisoned(&mut self, now: f64) -> Option<u32> {
        Poison::tick(&mut self.poison, if self.away { 0 } else { self.hp }, now)
    }

    /// Smoothly drags, knocks back, or kicks the monster into the air to `to`.
    /// When `motion` is `Knockup` (Whirlwind Kick), plays `923` (lying flat in air) + `924` (fall & get up)
    /// when the look has them, or falls back to `DIE` (`330`, flipped onto its back) while airborne.
    /// `CMagicEffectMultiHit` lands a knock-up's blow as `KICK_HITS`, each replaying `923` while it lives.
    pub fn displace(
        &mut self,
        now: f64,
        to: IVec2,
        motion: net::Displacement,
        face_from: Option<Vec2>,
        vfs: &Vfs,
        db: &RoleDb,
    ) {
        let knockup = matches!(motion, net::Displacement::Knockup);
        // Ignore the server's echo of a displacement the hero's own cast already played.
        if matches!(self.act, Act::Displace { motion: active, to: at, start, .. }
            if active == motion && at == to && now - start < 250.0)
        {
            return;
        }
        if let Some(from) = face_from.filter(|&from| self.pos != from) {
            self.aim = facing(from - self.pos);
            self.facing = self.aim;
        }
        self.route.clear();
        let (action, land_action) = if knockup {
            if self.model.clip(vfs, db, KNOCKUP_AIR).is_some() {
                let land = self.model.clip(vfs, db, KNOCKUP_LAND).map(|_| KNOCKUP_LAND);
                (KNOCKUP_AIR, land)
            } else if self.hover() > HOVER_MIN && self.model.clip(vfs, db, HURT).is_some() {
                // Hovering monsters' DIE clip drops them to the ground; HURT keeps their hover height.
                (HURT, None)
            } else {
                // Non-humanoid ground monsters lack 923/924; DIE (330) flips them onto their backs in mid-air.
                let act = if self.model.clip(vfs, db, DIE).is_some() {
                    DIE
                } else {
                    HURT
                };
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
            ms: (motion.duration() as f32).max(1.0),
            peak_lift: motion.lift(),
            action,
            land_action,
            motion,
            hits: if knockup { KICK_HITS } else { 0 },
            still: f64::INFINITY,
        };
    }

    /// When the blows of a Whirlwind Kick that began at `start` land: at each bounce.
    pub fn kick_times(start: f64) -> Vec<f64> {
        let ms = net::Displacement::Knockup.duration() as f32;
        (0..KICK_HITS)
            .map(|k| start + f64::from(ms * (BLOW_START + BLOW_SPAN * k as f32 / KICK_HITS as f32)))
            .collect()
    }

    pub fn kicked(&self) -> bool {
        matches!(self.act, Act::Displace { hits: 1.., .. })
    }

    /// When a blow landing now shows: at each bounce still to come, else now.
    pub fn blow_times(&self, now: f64) -> Vec<f64> {
        let Act::Displace {
            start, hits: 1.., ..
        } = self.act
        else {
            return vec![now];
        };
        let times: Vec<f64> = Self::kick_times(start)
            .into_iter()
            .filter(|&at| at >= now)
            .collect();
        if times.is_empty() { vec![now] } else { times }
    }

    /// When the latest bounce came, and when it ends, if it is bouncing.
    fn bounce(&self, now: f64) -> Option<(f64, f64)> {
        let Act::Displace {
            start,
            ms,
            hits,
            still,
            ..
        } = self.act
        else {
            return None;
        };
        let t = ((now - start) as f32 / ms - BLOW_START) / BLOW_SPAN;
        let at = |k: f32| start + f64::from(ms * (BLOW_START + BLOW_SPAN * k / hits as f32));
        let k = (t * hits as f32).floor();
        (hits > 0 && (0.0..1.0).contains(&t) && at(k) < still).then(|| (at(k), at(k + 1.0)))
    }

    pub fn confirm_hurt(
        &mut self,
        now: f64,
        hp: u32,
        from: Option<Vec2>,
        world: &World,
        vfs: &Vfs,
        db: &RoleDb,
    ) {
        if matches!(self.act, Act::Displace { .. }) {
            // Killed in the air: it finishes this bounce, then only falls.
            let end = self.bounce(now).map_or(now, |(_, end)| end);
            if let Act::Displace { still, .. } = &mut self.act
                && hp == 0
                && *still == f64::INFINITY
            {
                *still = end;
            }
            if hp == 0 {
                self.poison = None;
                self.black_spot_until = 0.0;
            }
            self.hp = hp;
            return;
        }
        self.hurt(now, self.hp.saturating_sub(hp), from, world, vfs, db);
        self.hp = hp;
    }

    /// Takes a blow, turning toward its source when given.
    pub fn hurt(
        &mut self,
        now: f64,
        damage: u32,
        from: Option<Vec2>,
        world: &World,
        vfs: &Vfs,
        db: &RoleDb,
    ) {
        if !self.alive() {
            return;
        }
        self.hp = self.hp.saturating_sub(damage);
        if let Some(from) = from.filter(|&from| self.pos != from) {
            self.aim = facing(from - self.pos);
            self.facing = self.aim;
        }
        self.route.clear();
        self.ground = world.stacked(self.cell) as f32;
        self.lift = self.ground;
        if self.alive() {
            let ms = self.model.frames(vfs, db, HURT) as f32 * FRAME_MS;
            self.act = Act::Once {
                action: HURT,
                start: now,
                ms,
            };
        } else {
            self.model.clip(vfs, db, DIE);
            self.act = Act::Dead { since: now };
            self.poison = None;
            self.black_spot_until = 0.0;
        }
    }

    pub fn update(&mut self, now: f64, world: &World, vfs: &Vfs, db: &RoleDb) {
        let dt = ((now - std::mem::replace(&mut self.last_update, now)) as f32).clamp(0.0, 50.0);
        self.numbers.retain(|n| !n.done(now));
        match self.act {
            // Born again when the server says.
            Act::Dead { .. } => return,
            Act::Displace {
                origin,
                to,
                start,
                ms,
                peak_lift,
                action,
                land_action,
                motion,
                hits,
                still,
            } => {
                let knockup = matches!(motion, net::Displacement::Knockup);
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                let dest = world.cell_to_world(to);
                self.pos = origin.lerp(dest, t);
                self.cell = world.world_to_cell(self.pos);
                self.ground = world.stacked(self.cell) as f32;
                let lift = if knockup {
                    // Follow Monk action 921's exact vertical trajectory; hovering monsters stay at
                    // their natural hover height until the caster reaches them, then rise together.
                    let caster_h = peak_lift * rules::skill::knockup_arc(t);
                    let hover = self.hover();
                    let extra = (caster_h - hover).max(0.0);
                    if extra > 0.0
                        && hits > 0
                        && now < still
                        && t >= BLOW_START
                        && t < BLOW_START + BLOW_SPAN
                    {
                        let bounce = ((t - BLOW_START) / BLOW_SPAN * hits as f32).fract();
                        (extra - peak_lift * DIP * (std::f32::consts::PI * bounce).sin()).max(0.0)
                    } else {
                        extra
                    }
                } else {
                    peak_lift * (std::f32::consts::PI * t).sin()
                };
                self.lift = self.ground + lift;
                if t >= 1.0 {
                    self.cell = to;
                    self.pos = dest;
                    self.ground = world.stacked(to) as f32;
                    self.lift = self.ground;
                    if !self.alive() {
                        // Ground monsters already played DIE in air; hovering ones fall to ground now.
                        let since = if action == DIE {
                            now - self.model.frames(vfs, db, DIE) as f64 * f64::from(FRAME_MS)
                        } else {
                            now
                        };
                        self.act = Act::Dead { since };
                        self.poison = None;
                        self.black_spot_until = 0.0;
                    } else if let Some(land) = land_action {
                        let land_ms = self.model.frames(vfs, db, land) as f32 * FRAME_MS;
                        self.act = Act::Once {
                            action: land,
                            start: now,
                            ms: land_ms,
                        };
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
            if let Some(dir) = world::advance(&mut self.pos, &mut self.leg, &mut self.route, cells)
            {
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
            Act::Displace {
                start,
                ms,
                peak_lift,
                action,
                motion,
                ..
            } => {
                let knockup = matches!(motion, net::Displacement::Knockup);
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                let waiting_for_caster = knockup
                    && self.hover() > HOVER_MIN
                    && t < 0.5
                    && peak_lift * rules::skill::knockup_arc(t) <= self.hover();
                if waiting_for_caster {
                    let frames = self.model.frames(vfs, db, STAND) as f32;
                    (STAND, ((now - start) as f32 / STAND_MS) % frames.max(1.0))
                } else {
                    let frames = self.model.frames(vfs, db, action) as f32;
                    let frame = if knockup && (action == KNOCKUP_AIR || action == HURT) {
                        let since = self.bounce(now).map_or(start, |(at, _)| at);
                        ((now - since) as f32 / FRAME_MS) % frames.max(1.0)
                    } else if knockup && action == DIE {
                        // Hold the flipped-onto-back peak pose while airborne, then settle on landing.
                        (frames - 1.0).max(0.0) * (t * 2.2).min(1.0)
                    } else {
                        (now - start) as f32 / FRAME_MS
                    };
                    (action, frame)
                }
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
            scale: ROLE_SCALE * self.kind.size as f32 / 100.0,
            r_weapon_scale: 1.0,
        }
    }

    pub fn model(&mut self) -> &mut Model {
        &mut self.model
    }
}

fn cached_height(
    npc: bool,
    look: u32,
    size: u32,
    model: &mut Model,
    vfs: &Vfs,
    db: &RoleDb,
) -> Option<(f32, f32)> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<(bool, u32, u32), Option<(f32, f32)>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(&hit) = cache.lock().unwrap().get(&(npc, look, size)) {
        return hit;
    }
    let measured = height(model, vfs, db, ROLE_SCALE * size as f32 / 100.0);
    cache.lock().unwrap().insert((npc, look, size), measured);
    measured
}

/// How high a figure's top and bottom stand over its feet: medians through the stand and walk
/// loops, so a bird's wings that rise standing and fall walking neither bury its name nor leave it
/// floating.
fn height(model: &mut Model, vfs: &Vfs, db: &RoleDb, scale: f32) -> Option<(f32, f32)> {
    let (mut verts, mut indices, mut batches) = (Vec::new(), Vec::new(), Vec::new());
    let (mut tops, mut bottoms) = (Vec::new(), Vec::new());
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
            model.build(
                &pose,
                &crate::gfx::Graphics {
                    smoothing: 0,
                    light: 0.0,
                    rim: 0.0,
                    ..Default::default()
                },
                &mut verts,
                &mut indices,
                &mut batches,
            );
            let ys = batches
                .iter()
                .filter(|b: &&crate::gfx::Batch| !b.shadow)
                .flat_map(|b| &indices[b.first as usize..(b.first + b.count) as usize])
                .map(|&i| verts[i as usize].pos[1]);
            if let Some((top, bottom)) = ys.fold(None, |span: Option<(f32, f32)>, y| {
                Some(span.map_or((y, y), |(lo, hi)| (lo.min(y), hi.max(y))))
            }) {
                tops.push(-top);
                bottoms.push(-bottom);
            }
        }
    }
    tops.sort_by(f32::total_cmp);
    bottoms.sort_by(f32::total_cmp);
    Some((*tops.get(tops.len() / 2)?, *bottoms.get(bottoms.len() / 2)?))
}
