//! Monsters, as the server says where they walk, swing, live and die.

use std::collections::VecDeque;

use anyhow::{Context, Result};
pub use data::Monster as Kind;
use glam::{IVec2, Vec2};
use tq::Vfs;

use crate::hero::{CELLS_PER_CLIP, TURN_DEG_MS};
use crate::role::{Look, Model, Pose, ROLE_SCALE, RoleDb, ease, facing, turn};
use crate::world::{self, World};
use crate::zoomnum::{self, ZoomNum};

const STAND: u32 = 100;
const WALK: u32 = 110;
/// Its two strides at a run, a foot each.
const RUN: u32 = 120;
/// Cells such a stride takes it, as a hero's.
const RUN_CELLS: f32 = 2.0;
const JUMP: u32 = 130;
const READY: u32 = 300;
const REST: u32 = 101;
/// A guard turns no faster than this as it stands, and as it goes or fights.
const GUARD_TURN: f32 = 0.2;
const GUARD_TURN_FAST: f32 = 0.7;
/// How far its head turns.
const NECK: f32 = 70.0;
/// A guard stays ready this long after it ran, struck or was hit.
const READY_MS: f64 = 3000.0;
const BORN: u32 = 315;
const HURT: u32 = 320;
const DIE: u32 = 330;
const ATTACK: u32 = 401;
/// `ActOfAttacker` of the messengers' spells in `MagicEffect.ini`.
const CAST: u32 = 903;
/// `CRole::HitFlying` knockback action (482) and `WhirlwindKick` airborne/landing actions (923/924).
const HIT_FLY: u32 = 482;
const KNOCKUP_AIR: u32 = 923;
const KNOCKUP_LAND: u32 = 924;
const STAND_MS: f32 = 66.0;
const FRAME_MS: f32 = 33.0;
const CORPSE_MS: f64 = 3000.0;
/// A hero's body bottom and top over its feet, as `height` measures them.
pub const HERO_BODY: (f32, f32) = (-7.5, 122.0);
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
/// Walk orders this close (ms) are one walk: it paces each step to end as the next comes in,
/// down to `SLOWEST_STRIDE` of its walk's own pace, rather than stopping on every cell.
const STEADY_MS: f64 = 1200.0;
const SLOWEST_STRIDE: f32 = 0.5;
/// The quickest a swing's frames go by, in ms each: one drawn longer starts further in.
const QUICKEST_FRAME_MS: f32 = 15.0;
/// How far a blow rocks it, in pixels, and for how long.
const KNOCK: f32 = 9.0;
const KNOCK_MS: f64 = 180.0;
/// How long the server may take to say what a blow already felt did, and how long after it did
/// the blade may still be seen to touch.
const FORETOLD_MS: f64 = 600.0;
const TOLD_MS: f64 = 150.0;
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
    /// Walking its route, `frame` into the walk's clip.
    Move {
        frame: f32,
    },
    /// Running its route at `pace` cells a ms, `gone` cells so far.
    Run {
        pace: f32,
        gone: f32,
    },
    Leap {
        from: (Vec2, f32),
        to: IVec2,
        start: f64,
        ms: f32,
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
        /// Whom it is swung round.
        round: Option<Vec2>,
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
    /// The life its bar still shows as lost, draining to what is left.
    pub life_shown: f32,
    /// How far its name and bar are pushed up, off those of others, in units of `tag::Scale`.
    pub risen: f32,
    /// Where that goes, once it has been laid.
    pub rise: Option<f32>,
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
    pub dared_until: f64,
    pub bubble: Option<(String, f64)>,
    ready_until: f64,
    /// When the server last walked it, and when its next step should then come in.
    walked_at: f64,
    due: Option<f64>,
    /// Where its head points, if not ahead.
    gaze: Option<f32>,
    /// What it swings at once its leap lands, and when that blow does.
    swing: Option<(Vec2, f64)>,
    /// How its swing's clip meets its blow: the frame it starts at, the one it touches on, and
    /// when it does.
    blow: (f32, f32, f32),
    /// Which way the last blow knocked it, and when.
    knock: (Vec2, f64),
    /// When the hero's blade was seen to touch it, until the server says what that did, and when
    /// the server last did.
    foretold: Option<f64>,
    told_at: f64,
    /// Cells a ms it still runs on as it swings.
    lunge: f32,
    /// Out of the hero's sight, by the server's say.
    away: bool,
    /// The clip and frame shown at the last update.
    shown: Option<(u32, f32)>,
    /// The clip it left `(action, frame)`, when, and over how long (ms) it fades out.
    fade: Option<(u32, f32, f64, f32)>,
}

pub fn model(vfs: &Vfs, db: &RoleDb, kind: &Kind) -> Result<Model> {
    if kind.steed {
        Model::steed(vfs, db, kind.look)
    } else if kind.npc {
        Model::npc(vfs, db, kind.look)
    } else {
        Model::load(vfs, db, &Look::monster(kind.look))
    }
}

/// A stand is a breath, but a bat's (206, 246) and a robin's (132) beat their wings.
pub fn stand_ms(look: u32, frames: u32) -> f32 {
    if matches!(look % 100, 6 | 32 | 46) {
        STAND_MS
    } else {
        crate::role::stand_frame_ms(frames, STAND_MS)
    }
}

/// How long a whole bar of lost life takes to drain away.
const DRAIN_MS: f32 = 1200.0;
/// How quickly a name and bar go off those of others.
const RISE_MS: f32 = 70.0;

impl Monster {
    pub fn new(vfs: &Vfs, db: &RoleDb, world: &World, kind: &Kind, cell: IVec2) -> Result<Self> {
        let mut model = model(vfs, db, kind)?;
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
            life_shown: 0.0,
            risen: 0.0,
            rise: None,
            lift: world.stacked(cell) as f32,
            ground: world.stacked(cell) as f32,
            model,
            hull: crate::role::Hull::default(),
            height,
            bottom,
            numbers: Vec::new(),
            poison: None,
            dared_until: 0.0,
            bubble: None,
            ready_until: 0.0,
            walked_at: f64::NEG_INFINITY,
            due: None,
            gaze: None,
            swing: None,
            blow: (0.0, 0.0, 0.0),
            knock: (Vec2::ZERO, f64::NEG_INFINITY),
            foretold: None,
            told_at: f64::NEG_INFINITY,
            lunge: 0.0,
            away: false,
            shown: None,
            fade: None,
        })
    }

    pub fn alive(&self) -> bool {
        self.hp > 0 && !self.away
    }

    pub fn just_died(&self, now: f64) -> bool {
        matches!(self.act, Act::Dead { since } if now - since < 250.0)
    }

    pub fn shown(&self, now: f64) -> bool {
        // A twin lies until it rises, or the server takes both away.
        let gone = matches!(self.act, Act::Dead { since } if now - since > CORPSE_MS);
        !self.away && (!gone || self.kind.raised_by.is_some())
    }

    /// The server's monster walks to `cell`.
    pub fn walk_to(&mut self, world: &World, cell: IVec2, now: f64) {
        let gap = now - std::mem::replace(&mut self.walked_at, now);
        self.due = (gap < STEADY_MS).then_some(now + gap);
        if self.alive() {
            self.route = world.route(self.pos, world.cell_to_world(cell), 0).into();
            self.gaze = None;
            if matches!(self.act, Act::Run { .. }) {
                self.act = Act::Stand { since: 0.0 };
            }
        }
    }

    /// Runs or leaps to `cell`, there in `ms`.
    pub fn rush_to(&mut self, world: &World, cell: IVec2, ms: u32, leap: bool, now: f64) {
        if !self.alive() {
            return;
        }
        let to = world.cell_to_world(cell);
        let ms = ms.max(1) as f32;
        self.ready_until = now + READY_MS;
        self.swing = None;
        self.gaze = None;
        if leap {
            self.route.clear();
            if to != self.pos {
                self.aim = facing(to - self.pos);
            }
            self.act = Act::Leap {
                from: (self.pos, self.lift),
                to: cell,
                start: now,
                ms,
            };
            return;
        }
        self.route = world.route(self.pos, to, 0).into();
        let cells = world::path_cells(self.pos, self.route.iter().copied());
        let gone = match self.act {
            Act::Run { gone, .. } => gone,
            _ => 0.0,
        };
        // Behind, say from a swing, it catches up.
        self.act = Act::Run {
            pace: cells / ms,
            gone,
        };
    }

    /// Turns where it stands.
    pub fn turn_to(&mut self, facing: f32) {
        if self.route.is_empty() {
            self.aim = facing;
            self.gaze = None;
        }
    }

    /// Turns its head where it stands.
    pub fn look_to(&mut self, facing: f32) {
        self.gaze = Some(facing);
    }

    /// Stretches where it stands.
    pub fn rest(&mut self, now: f64, vfs: &Vfs, db: &RoleDb) {
        if matches!(self.act, Act::Stand { .. }) && self.route.is_empty() {
            let ms = self.model.frames(vfs, db, REST) as f32 * STAND_MS;
            self.act = Act::Once {
                action: REST,
                start: now,
                ms,
            };
        }
    }

    /// Comes into sight with `hp` left, facing `facing`, on `cell` or walking there from `from`.
    pub fn appear(
        &mut self,
        world: &World,
        from: IVec2,
        cell: IVec2,
        hp: u32,
        facing: f32,
        now: f64,
    ) {
        self.away = hp == 0;
        self.last_update = now;
        (self.facing, self.aim) = (facing, facing);
        self.hp = hp;
        self.numbers.clear();
        self.bubble = None;
        self.poison = None;
        self.place(world, from);
        self.act = Act::Stand { since: now };
        if from != cell {
            self.walk_to(world, cell, now);
        }
    }

    /// Is born again on `cell`.
    pub fn born(&mut self, world: &World, cell: IVec2, now: f64, vfs: &Vfs, db: &RoleDb) {
        self.away = false;
        self.last_update = now;
        self.hp = self.kind.life;
        self.numbers.clear();
        self.bubble = None;
        self.poison = None;
        self.place(world, cell);
        let ms = self.model.frames(vfs, db, BORN) as f32 * FRAME_MS;
        self.act = Act::Once {
            action: BORN,
            start: now,
            ms,
        };
    }

    /// Swings at what stands at `at`, its blow landing in `hit` ms.
    pub fn strike(&mut self, now: f64, at: Vec2, hit: f32, vfs: &Vfs, db: &RoleDb) {
        if !self.alive() {
            return;
        }
        if matches!(self.act, Act::Leap { .. }) {
            self.swing = Some((at, now + f64::from(hit)));
            return;
        }
        self.lunge = match self.act {
            Act::Run { pace, .. } => pace,
            _ => 0.0,
        };
        if at != self.pos {
            self.aim = facing(at - self.pos);
            if !self.kind.guard {
                self.facing = self.aim;
            }
        }
        self.gaze = None;
        self.ready_until = now + READY_MS;
        let action = if self.kind.messenger { CAST } else { ATTACK };
        let frames = self.model.frames(vfs, db, action) as f32;
        let mut ms = frames * FRAME_MS;
        if action == ATTACK {
            let looks = (self.kind.npc, self.kind.look);
            let touch = touch_frame(looks, &mut self.model, vfs, db);
            let from = (touch - hit / QUICKEST_FRAME_MS).max(0.0);
            self.blow = (from, touch, hit);
            ms = hit + (frames - touch) * FRAME_MS;
        }
        if frames > 0.0 {
            self.act = Act::Once {
                action,
                start: now,
                ms,
            };
        }
    }

    /// Whether it is about to land a blow.
    fn swinging(&self, now: f64) -> bool {
        matches!(self.act, Act::Once { action: ATTACK, start, .. }
            if now - start < f64::from(self.blow.2))
    }

    /// The hero's blade touches it: it feels it at once, before the server says what it did.
    /// False if the server was quicker.
    pub fn feel(&mut self, now: f64, from: Vec2, world: &World, vfs: &Vfs, db: &RoleDb) -> bool {
        if !self.alive() || now - self.told_at < TOLD_MS {
            return false;
        }
        if !matches!(self.act, Act::Displace { .. }) {
            self.hurt(now, 0, Some(from), world, vfs, db);
        }
        self.foretold = Some(now);
        true
    }

    /// How bright it flares from blows.
    pub fn flare(&self, now: f64) -> f32 {
        let felt = self.foretold.map_or(0.0, |at| zoomnum::blaze(now - at));
        zoomnum::flare(&self.numbers, now).max(felt)
    }

    /// Where its body is drawn: rocked back a little by a blow.
    pub fn drawn_at(&self, now: f64) -> Vec2 {
        let (way, at) = self.knock;
        let t = ((now - at) / KNOCK_MS) as f32;
        if !(0.0..1.0).contains(&t) {
            return self.pos;
        }
        self.pos + way * KNOCK * (t / 0.2).min(1.0) * (1.0 - t) * (1.0 - t)
    }

    /// Goes out of sight.
    pub fn hide(&mut self) {
        self.away = true;
        self.hull.clear();
        self.route.clear();
        self.numbers.clear();
        self.bubble = None;
        self.poison = None;
    }

    fn place(&mut self, world: &World, cell: IVec2) {
        self.cell = cell;
        self.pos = world.cell_to_world(cell);
        self.ground = world.stacked(cell) as f32;
        self.lift = self.ground;
        self.route.clear();
        self.swing = None;
        self.gaze = None;
        self.hull.clear();
        (self.shown, self.fade) = (None, None);
    }

    /// The mouse on its drawn figure's box, and whether on the figure (`CRole::IsMouseFocus`
    /// asks the model).
    pub fn reach(&self, p: Vec2) -> Option<bool> {
        self.hull.reach(p)
    }

    pub fn distance(&self, p: Vec2) -> f32 {
        self.hull.distance(p)
    }

    pub fn set_hull(&mut self, hull: impl Into<crate::role::Hull>) {
        self.hull = hull.into();
    }

    pub fn facing(&self) -> f32 {
        self.facing
    }

    pub fn dir(&self) -> u8 {
        crate::role::dir(self.facing)
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    /// Its body's bottom and top over its feet.
    pub fn body(&self) -> (f32, f32) {
        (self.bottom, self.height)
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
        if self.kind.immovable() {
            return;
        }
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
            let falls = matches!(motion, net::Displacement::Hurl | net::Displacement::Fall);
            let land = falls && self.model.clip(vfs, db, KNOCKUP_LAND).is_some();
            (HIT_FLY, land.then_some(KNOCKUP_LAND))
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
            round: face_from.filter(|_| matches!(motion, net::Displacement::Drag)),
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

    /// The server says a blow, the hero's own if `mine`, left it `hp`. Returns whether it already
    /// felt it.
    pub fn confirm_hurt(
        &mut self,
        now: f64,
        hp: u32,
        from: Option<Vec2>,
        mine: bool,
        world: &World,
        vfs: &Vfs,
        db: &RoleDb,
    ) -> bool {
        let felt = mine
            && self
                .foretold
                .take()
                .is_some_and(|at| now - at < FORETOLD_MS);
        if mine {
            self.told_at = now;
        }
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
                self.bubble = None;
                self.poison = None;
            }
            self.hp = hp;
            return felt;
        }
        if !felt || hp == 0 {
            self.hurt(now, self.hp.saturating_sub(hp), from, world, vfs, db);
        }
        self.hp = hp;
        felt
    }

    /// Takes a blow, rocked by its source when given: only the server turns it, so that its back
    /// is where it seems.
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
            if !self.kind.immovable() {
                self.knock = ((self.pos - from).normalize_or_zero(), now);
            }
        }
        self.ready_until = now + READY_MS;
        // Its own blow lands all the same.
        if self.alive() && self.swinging(now) {
            return;
        }
        // Blows don't stop a guard on its way.
        if self.kind.guard
            && self.alive()
            && (matches!(self.act, Act::Leap { .. }) || !self.route.is_empty())
        {
            return;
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
            self.bubble = None;
            self.poison = None;
        }
    }

    pub fn update(&mut self, now: f64, world: &World, vfs: &Vfs, db: &RoleDb) {
        if self.away {
            return;
        }
        self.advance_to(now, world, vfs, db);
        let shown = self.clip_at(now, vfs, db);
        let action = matches!(self.act, Act::Once { .. } | Act::Leap { .. });
        if let Some(was) = self.shown
            && let Some((from, frame)) = crate::role::fade_from(was, shown, action)
        {
            let ms = if action {
                crate::role::FADE_INTO_ACTION_MS
            } else {
                crate::role::FADE_MS
            };
            self.fade = Some((from, frame, now, ms));
        }
        self.shown = Some(shown);
    }

    fn advance_to(&mut self, now: f64, world: &World, vfs: &Vfs, db: &RoleDb) {
        let dt = ((now - std::mem::replace(&mut self.last_update, now)) as f32).clamp(0.0, 50.0);
        self.numbers.retain(|n| !n.done(now));
        let drained = self.life_shown - self.kind.life as f32 * dt / DRAIN_MS;
        self.life_shown = drained.max(self.hp as f32);
        let rise = self.rise.unwrap_or_default();
        let left = (self.risen - rise) * (-dt / RISE_MS).exp();
        self.risen = rise + if left.abs() < 0.25 { 0.0 } else { left };
        if self.kind.guard && self.alive() {
            let still = matches!(self.act, Act::Stand { .. }) && now >= self.ready_until;
            let pace = if still { GUARD_TURN } else { GUARD_TURN_FAST };
            self.facing = ease(self.facing, self.aim, pace, dt);
            let way = self.gaze.map_or(0.0, |at| {
                (at - self.facing + 180.0).rem_euclid(360.0) - 180.0
            });
            self.model.gaze = ease(self.model.gaze, way.clamp(-NECK, NECK), GUARD_TURN, dt);
        }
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
                round,
                hits,
                still,
            } => {
                let knockup = matches!(motion, net::Displacement::Knockup);
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                let dest = world.cell_to_world(to);
                self.pos = crate::role::swung(origin, dest, round, t);
                self.cell = world.world_to_cell(self.pos);
                self.ground = world.stacked(self.cell) as f32;
                let lift = if knockup {
                    // Follow Monk action 921's vertical arc up to its kicking plane; ground
                    // monsters falling back to DIE lie flat near y=0 instead of 923's body mid,
                    // so raise them by HERO_BODY's midpoint to align with the kicking legs.
                    let flat_mid = if action == DIE {
                        (HERO_BODY.0 + HERO_BODY.1) * 0.5
                    } else {
                        0.0
                    };
                    let target_h = (peak_lift + flat_mid) * rules::skill::knockup_arc(t);
                    let hover = self.hover();
                    let extra = (target_h - hover).max(0.0);
                    if extra > 0.0
                        && hits > 0
                        && now < still
                        && (BLOW_START..BLOW_START + BLOW_SPAN).contains(&t)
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
                        self.bubble = None;
                        self.poison = None;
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
            Act::Once { start, ms, action } if now - start < ms as f64 => {
                if action == ATTACK && self.lunge > 0.0 && !self.route.is_empty() {
                    self.advance(world, dt * self.lunge);
                }
                return;
            }
            Act::Leap {
                from: (from, lift),
                to,
                start,
                ms,
            } => {
                let t = ((now - start) as f32 / ms).clamp(0.0, 1.0);
                let dest = world.cell_to_world(to);
                let end = world.stacked(to) as f32;
                self.pos = from.lerp(dest, t);
                self.cell = world.world_to_cell(self.pos);
                self.ground = lift + (end - lift) * t;
                let peak = from.distance(dest) / 3.0 + 20.0;
                self.lift = self.ground + peak * 4.0 * t * (1.0 - t);
                if t < 1.0 {
                    return;
                }
                (self.cell, self.lift, self.ground) = (to, end, end);
                if let Some((at, due)) = self.swing.take() {
                    self.act = Act::Stand { since: now };
                    self.strike(now, at, (due - now).max(1.0) as f32, vfs, db);
                    return;
                }
            }
            _ => {}
        }
        if !self.route.is_empty() {
            let cells = if let Act::Run { pace, gone } = &mut self.act {
                *gone += dt * *pace;
                dt * *pace
            } else {
                let clip_ms = self.model.frames(vfs, db, WALK) as f32 * FRAME_MS;
                let full = CELLS_PER_CLIP / clip_ms;
                let left = world::path_cells(self.pos, self.route.iter().copied());
                let pace = match self.due {
                    Some(due) if due > now => {
                        (left / (due - now) as f32).clamp(full * SLOWEST_STRIDE, full)
                    }
                    _ => full,
                };
                let frame = match self.act {
                    Act::Move { frame } => frame,
                    _ => 0.0,
                };
                // Its legs keep time with how fast it goes.
                self.act = Act::Move {
                    frame: frame + dt / FRAME_MS * pace / full,
                };
                dt * pace
            };
            if let Some(dir) = self.advance(world, cells) {
                self.aim = facing(dir);
            }
            self.turn(dt);
            return;
        }
        if !matches!(self.act, Act::Stand { .. }) {
            self.act = Act::Stand { since: now };
        }
        self.turn(dt);
    }

    fn turn(&mut self, dt: f32) {
        // A guard has its own way to.
        if !self.kind.guard {
            self.facing = turn(self.facing, self.aim, dt * TURN_DEG_MS);
        }
    }

    /// Goes `cells` on along its route; which way, if it moved.
    fn advance(&mut self, world: &World, cells: f32) -> Option<Vec2> {
        let dir = world::advance(&mut self.pos, &mut self.leg, &mut self.route, cells);
        self.cell = world.world_to_cell(self.pos);
        let h = world.stacked(self.cell) as f32;
        self.lift += (h - self.lift).clamp(-cells * 50.0, cells * 50.0);
        self.ground = self.lift;
        dir
    }

    pub fn pose(&mut self, now: f64, vfs: &Vfs, db: &RoleDb) -> Pose {
        let (action, frame) = self.clip_at(now, vfs, db);
        let fade = self
            .fade
            .filter(|&(_, _, at, _)| now >= at)
            .map(|(from, frame, at, ms)| {
                (from, frame, crate::role::fade_weight((now - at) as f32, ms))
            })
            .filter(|&(_, _, w)| w > 0.0);
        if let Some((from, _, _)) = fade {
            self.model.clip(vfs, db, from);
        }
        Pose {
            action,
            frame: frame.max(0.0),
            facing_deg: self.facing,
            feet: self.pos,
            lift: self.lift,
            ground: self.ground,
            scale: ROLE_SCALE * self.kind.size as f32 / 100.0,
            fade,
            ..Pose::default()
        }
    }

    fn stand_ms(&self, frames: u32) -> f32 {
        stand_ms(self.kind.look, frames)
    }

    /// The clip it plays at `now`, and the frame.
    fn clip_at(&mut self, now: f64, vfs: &Vfs, db: &RoleDb) -> (u32, f32) {
        let (action, frame) = match self.act {
            Act::Stand { since } => {
                let ready = self.kind.guard && now < self.ready_until;
                let stand = if ready { READY } else { STAND };
                let frames = self.model.frames(vfs, db, stand);
                let ms = if ready {
                    STAND_MS
                } else {
                    self.stand_ms(frames)
                };
                (stand, ((now - since) as f32 / ms) % frames as f32)
            }
            Act::Run { gone, .. } => {
                let strides = gone / RUN_CELLS;
                let foot = RUN + (strides as u32 & 1);
                let frames = self.model.frames(vfs, db, foot) as f32;
                (foot, strides.fract() * frames)
            }
            Act::Leap { start, ms, .. } => {
                let frames = self.model.frames(vfs, db, JUMP) as f32;
                (JUMP, (now - start) as f32 / ms * frames)
            }
            Act::Once {
                action: REST,
                start,
                ..
            } => (REST, (now - start) as f32 / STAND_MS),
            Act::Move { frame } => {
                // A walk loops its clip for as long as the route lasts.
                let frames = self.model.frames(vfs, db, WALK) as f32;
                (WALK, frame % frames.max(1.0))
            }
            Act::Once {
                action: ATTACK,
                start,
                ..
            } => {
                let (from, touch, ms) = self.blow;
                let age = (now - start) as f32;
                let frame = if age < ms {
                    from + (touch - from) * age / ms
                } else {
                    touch + (age - ms) / FRAME_MS
                };
                (ATTACK, frame)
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
                    let frames = self.model.frames(vfs, db, STAND).max(1);
                    let frame = (now - start) as f32 / self.stand_ms(frames);
                    (STAND, frame % frames as f32)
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
        (action, frame.max(0.0))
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
    type Heights = HashMap<(bool, u32, u32), Option<(f32, f32)>>;
    static CACHE: OnceLock<Mutex<Heights>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(&hit) = cache.lock().unwrap().get(&(npc, look, size)) {
        return hit;
    }
    let measured = height(model, vfs, db, ROLE_SCALE * size as f32 / 100.0);
    cache.lock().unwrap().insert((npc, look, size), measured);
    measured
}

/// The frame of its swing a figure reaches farthest ahead on.
fn touch_frame(looks: (bool, u32), model: &mut Model, vfs: &Vfs, db: &RoleDb) -> f32 {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<(bool, u32), f32>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(&touch) = cache.lock().unwrap().get(&looks) {
        return touch;
    }
    let unlit = crate::gfx::Graphics {
        smoothing: 0,
        light: 0.0,
        rim: 0.0,
        ..Default::default()
    };
    let mut mesh = crate::gfx::RoleMesh::default();
    let (mut touch, mut farthest) = (0.0, f32::MIN);
    for frame in 0..model.frames(vfs, db, ATTACK) {
        let pose = Pose {
            action: ATTACK,
            frame: frame as f32,
            facing_deg: facing(Vec2::X),
            ..Pose::default()
        };
        mesh.clear();
        model.build(&pose, &unlit, &mut mesh);
        let ahead = mesh
            .lit()
            .flatten()
            .flatten()
            .map(|&i| mesh.vertices[i as usize].pos[0]);
        let far = ahead.fold(f32::MIN, f32::max);
        // Held out there, it touched as it got there.
        if far > farthest + 1.0 {
            (touch, farthest) = (frame as f32, far);
        }
    }
    cache.lock().unwrap().insert(looks, touch);
    touch
}

/// How high a figure's top and bottom stand over its feet: medians through the stand and walk
/// loops, so a bird's wings that rise standing and fall walking neither bury its name nor leave it
/// floating.
fn height(model: &mut Model, vfs: &Vfs, db: &RoleDb, scale: f32) -> Option<(f32, f32)> {
    let unlit = crate::gfx::Graphics {
        smoothing: 0,
        light: 0.0,
        rim: 0.0,
        ..Default::default()
    };
    let mut mesh = crate::gfx::RoleMesh::default();
    let (mut tops, mut bottoms) = (Vec::new(), Vec::new());
    for action in [STAND, WALK] {
        for frame in 0..model.frames(vfs, db, action) {
            let pose = Pose {
                action,
                frame: frame as f32,
                scale,
                ..Pose::default()
            };
            mesh.clear();
            model.build(&pose, &unlit, &mut mesh);
            let ys = || {
                let corners = mesh.lit().flatten().flatten();
                corners.map(|&i| mesh.vertices[i as usize].pos[1])
            };
            if let (Some(top), Some(bottom)) =
                (ys().min_by(f32::total_cmp), ys().max_by(f32::total_cmp))
            {
                tops.push(-top);
                bottoms.push(-bottom);
            }
        }
    }
    tops.sort_by(f32::total_cmp);
    bottoms.sort_by(f32::total_cmp);
    Some((*tops.get(tops.len() / 2)?, *bottoms.get(bottoms.len() / 2)?))
}
