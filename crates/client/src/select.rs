//! The first screen: Star Land's sky between the Windows client's Flash login bars, the account
//! panel on the lower one. Signed in, the account's heroes stand on three of Star Land's
//! floating platforms (the original has no hero select: an account there has one hero).

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec2;
use tq::Vfs;
use winit::keyboard::KeyCode;

use crate::create::{GOLD, Pen, inside};
use crate::effect::EffectDb;
use crate::gfx::{Camera, Frame, Gfx};
use crate::login::{Low, Panel};
use crate::role::{Model, Pose, ROLE_SCALE, RoleDb};
use crate::sound::Sound;
use crate::text::Font;
use crate::world::World;

const MAP: &str = "star_land";
/// The platforms, left to right: the middle of each one's top in the map's ground puzzle, in
/// its pixels (red, pink with a blue heart, green).
const PLATFORMS: [Vec2; 3] = [
    Vec2::new(1424.0, 4864.0),
    Vec2::new(1168.0, 6584.0),
    Vec2::new(1408.0, 9976.0),
];
/// How much of the puzzle around a platform's top is its rock, measured: left, up, right and
/// down.
const ROCK: [f32; 4] = [450.0, 320.0, 450.0, 600.0];
const ROCK_SCALE: f32 = 0.22;
/// Where each hero stands on the stage.
const FEET: [Vec2; 3] = [
    Vec2::new(312.0, 470.0),
    Vec2::new(512.0, 455.0),
    Vec2::new(712.0, 470.0),
];
/// The platforms not chosen, darker; signed out, none is.
const DIM: f32 = 0.45;
const IDLE: f32 = 0.8;
/// The game shows `WORLD_HEIGHT` world pixels top to bottom, the stage at least 768 units: a
/// hero is never bigger here than in the game.
const HERO_SCALE: f32 = ROLE_SCALE * 768.0 / crate::WORLD_HEIGHT;
/// A standing hero's height at its own size, measured.
const HERO_HEIGHT: f32 = 170.0;
/// How far and how fast the platforms float up and down.
const FLOAT: f32 = 4.0;
const FLOAT_MS: f64 = 2600.0;
/// How long the platforms take to show after signing in.
const FADE_MS: f64 = 400.0;
/// The sky's scale, and where its moon shows on the stage: big enough that the moon's mirrored
/// copies stay off a 21:9 screen.
const SKY_SCALE: f32 = 0.55;
const MOON: Vec2 = Vec2::new(330.0, 210.0);
pub(crate) const MOON_IN_SKY: Vec2 = Vec2::new(1120.0, 630.0);
/// The heroes' standing action, a frame each 66 ms, as the equipment window shows them.
const STAND: u32 = 100;
const STAND_MS: f32 = 66.0;
/// How big the plus's whole texture shows; its picture fills only the top left of it.
const PLUS: f32 = 32.0;
/// The actions' frames, as the game plays them.
const GESTURE_FRAME_MS: f64 = 33.0;
/// What the hero going in does (cool, happy, bow), and the ones left behind (sad, angry).
const GOING: [u32; 3] = [230, 150, 200];
const STAYING: [u32; 2] = [170, 160];
/// Cool goes on in its own loop.
const COOL: (u32, u32) = (230, 231);
/// A hero picked up: how far the pointer goes before it lifts, how high and how fast.
const PICK: f32 = 6.0;
const HELD_LIFT: f32 = 18.0;
const HELD_MS: f64 = 120.0;
/// Held, the hero hangs from its collar on a damped spring pendulum: pointer motion drives the
/// sway angle, shakes spike agitation (`panic`), and the pose blends in over `DANGLE_BLEND_MS`.
const SWAY_MS: f32 = 65.0;
const DANGLE_BLEND_MS: f64 = 170.0;
const MAX_SWING_X: f32 = 0.46;
const MAX_SWING_Y: f32 = 0.30;
const TURN_MAX_DEG: f32 = 16.0;
const TURN_DEG_MS: f32 = 0.22;
/// The game's jump, `CRole`'s: the clip at a frame per 33 ms for each 300 world pixels
/// covered. It rises a third of the way there, too high under the upper bar: here a fifth.
const JUMP: u32 = 130;
const JUMP_FRAME_MS: f32 = 33.0;
const JUMP_STRIDE: f32 = 300.0;
const JUMP_RISE: f32 = 0.2;
/// After the chosen hero's gesture: a moment more, then the bars close.
const HOLD_MS: f64 = 250.0;
const CLOSE_MS: f64 = 350.0;
/// The bars, smaller than the movie's so the sky has room.
const BARS: f32 = 0.8;
/// Where the upper bar's solid part ends; its shadow falls below.
pub(crate) const BAR_FOOT: f32 = 90.0 * BARS;
/// One of the movie's frames, in ms.
const TICK: f64 = 1000.0 / 30.0;
/// The bars' frames 24 to 26 of the movie's sprite 25, after they start shut: how far the
/// upper one is below its place and the lower one above it, one frame apart.
const PART: [(f32, f32); 3] = [(232.9, -151.1), (112.4, -43.7), (0.0, 0.0)];
/// The movie's opening, a frame a tick before the bars part: its frames, as `pack` decodes
/// them, and where its last one has the upper bar's dragon.
const OPENING: usize = 24;
const OPENING_DRAGON: Vec2 = Vec2::new(258.0, 326.0);
/// The most the opening waits for the first screen to load.
const OPENING_WAIT_MS: f64 = 3000.0;
/// Where the dragon sits on the upper bar, at the movie's size.
const DRAGON: Vec2 = Vec2::new(265.0, 28.0);
const DRAGON_ART: &str = "data/role/dtop.png";
const BAR_UP: &str = "data/login/image398.png";
const BAR_DOWN: &str = "data/login/image399.png";
/// Into the game the shut bars part off the screen, the dark beyond them too: how long, and
/// how far past their places.
const REVEAL_MS: f64 = 900.0;
const GONE: (f32, f32) = (-200.0, 200.0);
/// Far enough past the stage's top and bottom that the dark covers any window.
const BEYOND: f32 = 2000.0;

/// What the player decided.
#[derive(Debug)]
pub enum Outcome {
    SignIn {
        email: String,
        password: String,
        remember: bool,
    },
    SignOut,
    Remember(bool),
    /// The next language, please.
    Language,
    Enter(String),
    Create,
    /// The heroes on two platforms traded places.
    Swap(usize, usize),
}

/// A hero picked up off its platform: where the pointer holds it, since when, and its
/// damped spring-pendulum state.
struct Held {
    slot: usize,
    grab: Vec2,
    since: f64,
    /// Smoothed pointer velocity (units/ms), pendulum angles (rad) and angular velocities,
    /// agitation level (0..=1), when last stepped, last pointer position, and facing turn (deg).
    vel: Vec2,
    swing_x: f32,
    swing_vx: f32,
    swing_y: f32,
    swing_vy: f32,
    panic: f32,
    stepped: f64,
    last: Vec2,
    facing: f32,
}

impl Held {
    fn dangle(&self, now: f64) -> crate::role::Dangle {
        let elapsed = (now - self.since).max(0.0);
        let raw = (elapsed / DANGLE_BLEND_MS).clamp(0.0, 1.0) as f32;
        // Ease-out cubic with zero pop on pickup.
        let blend = 1.0 - (1.0 - raw).powi(3);
        crate::role::Dangle {
            time: (elapsed / 1000.0) as f32,
            blend,
            swing_x: self.swing_x,
            swing_y: self.swing_y,
            panic: self.panic,
        }
    }
}

/// A hero jumping onto its platform: from where, since when, for how long and how high.
struct Hop {
    from: Vec2,
    since: f64,
    ms: f64,
    peak: f32,
}

impl Hop {
    /// The game's jump from `from` to `to` on the stage.
    fn new(from: Vec2, to: Vec2, since: f64, frames: u32) -> Self {
        let world = from.distance(to) * crate::WORLD_HEIGHT / 768.0;
        let frame_ms = (JUMP_FRAME_MS * world / JUMP_STRIDE + 1.0)
            .floor()
            .max(JUMP_FRAME_MS);
        Self {
            from,
            since,
            ms: (frames.max(1) as f32 * frame_ms) as f64,
            peak: from.distance(to) * JUMP_RISE + 12.0,
        }
    }
}

/// A hero chosen: since when, each slot's gesture, and when the bars start to close.
struct Going {
    since: f64,
    gestures: Vec<u32>,
    closes: f64,
}

pub struct Select {
    vfs: Arc<Vfs>,
    pub panel: Panel,
    /// Each platform's hero, from the left.
    heroes: Vec<Option<net::Brief>>,
    models: Vec<Option<Model>>,
    hops: Vec<Option<Hop>>,
    /// A hero pressed, and where; held once the pointer moves on.
    pressed: Option<(usize, Vec2)>,
    held: Option<Held>,
    /// A held hero let go by Escape: the button's release does nothing.
    cancelled: bool,
    slots: usize,
    chosen: usize,
    db: RoleDb,
    effects: EffectDb,
    world: World,
    /// When the bars start to part; the opening plays just before, if still to.
    opened: f64,
    opening: bool,
    /// Its frames have begun: whatever loads after, it plays on to its end.
    playing: bool,
    born: f64,
    /// Since when the shut bars part into the game.
    revealed: Option<f64>,
    signed_at: f64,
    mouse: Vec2,
    going: Option<Going>,
    font: Font,
    sizes: HashMap<String, Vec2>,
    /// Where each plus picture's pixels are in its texture.
    plus_crops: HashMap<&'static str, [f32; 4]>,
}

impl Select {
    pub fn new(vfs: Arc<Vfs>, email: &str, note: &str, now: f64) -> anyhow::Result<Self> {
        let map = data::MapId::by_key(MAP).expect("Star Land is in data/maps.toml");
        Ok(Self {
            world: World::load(&vfs, map)?,
            effects: EffectDb::load(&vfs)?,
            db: RoleDb::load(&vfs)?,
            font: Font::text(&vfs)?,
            vfs,
            panel: Panel::new(email, note),
            heroes: Vec::new(),
            models: Vec::new(),
            hops: Vec::new(),
            pressed: None,
            held: None,
            cancelled: false,
            slots: 0,
            chosen: 0,
            opened: now + OPENING as f64 * TICK,
            opening: true,
            playing: false,
            born: now,
            revealed: None,
            signed_at: now,
            mouse: Vec2::splat(-1.0),
            going: None,
            sizes: HashMap::new(),
            plus_crops: HashMap::new(),
        })
    }

    /// Signed in as `email`: its heroes come onto the platforms.
    pub fn sign_in(
        &mut self,
        email: &str,
        remember: bool,
        heroes: Vec<Option<net::Brief>>,
        slots: u32,
        now: f64,
    ) {
        self.slots = (slots as usize).min(FEET.len());
        let mut heroes = heroes;
        heroes.resize(self.slots, None);
        self.models = heroes
            .iter()
            .map(|h| crate::online::model(&self.vfs, &self.db, h.as_ref()?.look))
            .collect();
        self.hops = heroes.iter().map(|_| None).collect();
        self.heroes = heroes;
        self.pressed = None;
        self.held = None;
        self.chosen = 0;
        self.signed_at = now;
        self.panel.sign_in(email, remember);
    }

    pub fn sign_out(&mut self, note: &str) {
        self.reopen();
        self.heroes.clear();
        self.models.clear();
        self.hops.clear();
        self.pressed = None;
        self.held = None;
        self.slots = 0;
        self.panel.sign_out(note);
    }

    /// The server would not let the chosen hero in: the bars open again if they closed,
    /// saying why.
    pub fn refused(&mut self, why: &str, now: f64) {
        if self.going.as_ref().is_some_and(|g| now >= g.closes) {
            self.opened = now;
            self.opening = false;
        }
        self.reopen();
        self.panel.refused(why);
    }

    fn reopen(&mut self) {
        self.going = None;
        self.revealed = None;
    }

    /// The bars close now, the hero made on the creation screens going in.
    pub fn close(&mut self, now: f64) {
        self.going = Some(Going {
            since: now,
            gestures: Vec::new(),
            closes: now,
        });
    }

    /// Whether the bars are shut on a hero going in.
    pub fn shut(&self, now: f64) -> bool {
        self.going
            .as_ref()
            .is_some_and(|g| now >= g.closes + CLOSE_MS)
    }

    /// The shut bars part into the game, which shows between them.
    pub fn reveal(&mut self, now: f64) {
        self.revealed.get_or_insert(now);
    }

    /// Where on the stage the hero going in stood when the bars shut, if it came from a
    /// platform.
    pub fn platform(&self) -> Option<Vec2> {
        let going = self.going.as_ref().filter(|g| !g.gestures.is_empty())?;
        let i = self.chosen;
        self.hero(i)?;
        Some(Self::feet(i, going.closes + CLOSE_MS))
    }

    /// The empty platform chosen to make a hero on.
    pub fn empty_chosen(&self) -> usize {
        self.chosen
    }

    fn hero(&self, i: usize) -> Option<&net::Brief> {
        self.heroes.get(i)?.as_ref()
    }

    /// Whether the bars have gone off the screen.
    pub fn revealed(&self, now: f64) -> bool {
        self.revealed.is_some_and(|at| now >= at + REVEAL_MS)
    }

    /// Whether the opening still plays.
    fn opening(&self, now: f64) -> bool {
        self.opening && now < self.opened
    }

    pub fn take_clicked(&mut self) -> bool {
        std::mem::take(&mut self.panel.clicked)
    }

    fn low() -> Low {
        Low { scale: BARS }
    }

    /// The slot whose platform or hero is at `p`.
    fn slot_at(&self, p: Vec2) -> Option<usize> {
        if self.panel.over() || self.going.is_some() {
            return None;
        }
        (0..self.slots).find(|&i| {
            let feet = FEET[i];
            inside(p, [feet.x - 85.0, feet.y - 150.0, 170.0, 220.0])
        })
    }

    pub fn mouse_move(&mut self, p: Vec2, now: f64) {
        self.mouse = p;
        self.panel.mouse_move(Self::low().back(p));
        if let Some((slot, at)) = self.pressed
            && p.distance(at) >= PICK
        {
            self.pressed = None;
            let feet = self.drawn_feet(slot, now);
            self.hops[slot] = None;
            self.chosen = slot;
            self.held = Some(Held {
                slot,
                grab: feet - at,
                since: now,
                vel: Vec2::ZERO,
                swing_x: 0.0,
                swing_vx: 0.0,
                swing_y: 0.0,
                swing_vy: 0.0,
                // Startled kick burst right when lifted off the platform.
                panic: 0.85,
                stepped: now,
                last: p,
                facing: 0.0,
            });
        }
        self.sway(now);
    }

    /// Steps the held hero's damped spring pendulum and agitation from pointer motion.
    fn sway(&mut self, now: f64) {
        let mouse = self.mouse;
        let Some(held) = &mut self.held else {
            return;
        };
        let dt_ms = ((now - held.stepped).max(0.0) as f32).min(500.0);
        if dt_ms <= 0.0 {
            return;
        }
        let inst_vel = (mouse - held.last) / dt_ms;
        let keep = (-dt_ms / SWAY_MS).exp();
        held.vel = held.vel * keep + inst_vel * (1.0 - keep);
        let speed = inst_vel.length();
        // Fast dragging or shaking excites the struggle; holding still settles to idle squirm.
        held.panic = (held.panic * (-dt_ms / 750.0).exp() + speed * 0.12).clamp(0.0, 1.0);
        held.last = mouse;
        held.stepped = now;

        // Sub-step spring integration so low frame rates stay smooth and stable.
        let target_x = (-held.vel.x * 0.58).clamp(-MAX_SWING_X, MAX_SWING_X);
        let target_y = (held.vel.y * 0.30).clamp(-MAX_SWING_Y, MAX_SWING_Y);
        let mut left = dt_ms / 1000.0;
        while left > 0.0 {
            let h = left.min(1.0 / 120.0);
            let ax = (target_x - held.swing_x) * 48.0 - held.swing_vx * 5.6;
            held.swing_vx += ax * h;
            held.swing_x = (held.swing_x + held.swing_vx * h).clamp(-MAX_SWING_X, MAX_SWING_X);
            let ay = (target_y - held.swing_y) * 42.0 - held.swing_vy * 6.4;
            held.swing_vy += ay * h;
            held.swing_y = (held.swing_y + held.swing_vy * h).clamp(-MAX_SWING_Y, MAX_SWING_Y);
            left -= h;
        }

        let toward = (-held.swing_x / MAX_SWING_X * TURN_MAX_DEG).clamp(-TURN_MAX_DEG, TURN_MAX_DEG);
        held.facing = crate::role::turn(held.facing, toward, TURN_DEG_MS * dt_ms);
    }

    pub fn mouse_down(&mut self, now: f64) {
        self.panel.mouse_down();
        self.pressed = self
            .slot_at(self.mouse)
            .filter(|&i| self.hero(i).is_some() && !self.opening(now))
            .map(|i| (i, self.mouse));
    }

    pub fn mouse_up(&mut self, now: f64) -> Option<Outcome> {
        self.pressed = None;
        if let Some(held) = self.held.take() {
            return self.drop(held, now);
        }
        if std::mem::take(&mut self.cancelled) {
            return None;
        }
        if self.going.is_some() || self.opening(now) {
            return None;
        }
        if let Some(outcome) = self.panel.mouse_up() {
            return Some(from_panel(outcome));
        }
        self.chosen = self.slot_at(self.mouse)?;
        self.go(now)
    }

    /// Lets go of a held hero: it jumps down onto the platform under the pointer, the one
    /// there over onto the platform it left; off the platforms it jumps back.
    fn drop(&mut self, held: Held, now: f64) -> Option<Outcome> {
        let from = held.slot;
        let to = self.slot_at(self.mouse).unwrap_or(from);
        let at = self.held_feet(&held, now);
        self.chosen = to;
        if to == from {
            self.hop(from, at, now);
            return None;
        }
        self.heroes.swap(from, to);
        self.models.swap(from, to);
        self.hop(to, at, now);
        if self.hero(from).is_some() {
            self.hop(from, Self::feet(to, now), now);
        }
        Some(Outcome::Swap(from, to))
    }

    /// Platform `i`'s hero jumps onto it from `from`.
    fn hop(&mut self, i: usize, from: Vec2, now: f64) {
        let frames = match self.models.get_mut(i) {
            Some(Some(model)) => model.frames(&self.vfs, &self.db, JUMP),
            _ => 0,
        };
        self.hops[i] = Some(Hop::new(from, Self::feet(i, now), now, frames));
    }

    fn held_feet(&self, held: &Held, now: f64) -> Vec2 {
        let t = ((now - held.since) / HELD_MS).clamp(0.0, 1.0) as f32;
        self.mouse + held.grab - Vec2::new(0.0, HELD_LIFT * t * (2.0 - t))
    }

    /// Where platform `i`'s hero stands on the stage, held or jumping included, with its lift
    /// and, jumping, its frame and facing.
    fn place(&self, i: usize, now: f64) -> (Vec2, f32, Option<(f32, f32)>) {
        if let Some(held) = self.held.as_ref().filter(|h| h.slot == i) {
            let feet = self.held_feet(held, now);
            let t = ((now - held.since) / HELD_MS).clamp(0.0, 1.0) as f32;
            let lift = HELD_LIFT * t * (2.0 - t);
            return (feet + Vec2::new(0.0, lift), lift, None);
        }
        let home = Self::feet(i, now);
        let Some(hop) = self.hops.get(i).and_then(Option::as_ref) else {
            return (home, 0.0, None);
        };
        let t = ((now - hop.since) / hop.ms) as f32;
        if t >= 1.0 {
            return (home, 0.0, None);
        }
        let ground = hop.from.lerp(home, t);
        let facing = crate::role::facing(home - hop.from);
        (
            ground,
            hop.peak * (std::f32::consts::PI * t).sin(),
            Some((t, facing)),
        )
    }

    /// Where platform `i`'s hero's feet show.
    fn drawn_feet(&self, i: usize, now: f64) -> Vec2 {
        let (ground, lift, _) = self.place(i, now);
        ground - Vec2::new(0.0, lift)
    }

    /// Where platform `i`'s top is at `now`.
    fn feet(i: usize, now: f64) -> Vec2 {
        FEET[i] + Vec2::new(0.0, Self::float(i, now))
    }

    /// Sends the chosen hero in at once, its gesture and the bars closing over the game
    /// loading, or makes one on an empty platform.
    fn go(&mut self, now: f64) -> Option<Outcome> {
        self.panel.clicked = true;
        self.panel.clear_note();
        let Some(hero) = self.hero(self.chosen) else {
            return Some(Outcome::Create);
        };
        let name = hero.name.clone();
        // Any spread will do: the time of the click picks.
        let mut seed = (now * 1000.0) as u64;
        let mut pick = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let gestures = (0..self.heroes.len())
            .map(|i| {
                if i == self.chosen {
                    GOING[pick(GOING.len())]
                } else {
                    STAYING[pick(STAYING.len())]
                }
            })
            .collect::<Vec<u32>>();
        let frames = match self.models.get_mut(self.chosen) {
            Some(Some(model)) => model.frames(&self.vfs, &self.db, gestures[self.chosen]),
            _ => 0,
        };
        self.going = Some(Going {
            since: now,
            closes: now + frames as f64 * GESTURE_FRAME_MS + HOLD_MS,
            gestures,
        });
        Some(Outcome::Enter(name))
    }

    /// A key: signed out it types; signed in the arrows choose and Return goes on.
    pub fn key(&mut self, key: KeyCode, text: Option<&str>, now: f64) -> Option<Outcome> {
        if let Some(held) = self.held.take() {
            if key == KeyCode::Escape {
                let at = self.held_feet(&held, now);
                self.hop(held.slot, at, now);
                self.cancelled = true;
            } else {
                self.held = Some(held);
            }
            return None;
        }
        if self.going.is_some() {
            return None;
        }
        if !self.panel.signed_in {
            return self.panel.key(key, text).map(from_panel);
        }
        if self.opening(now) {
            return None;
        }
        let n = self.slots.max(1);
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter => return self.go(now),
            KeyCode::ArrowLeft => self.chosen = (self.chosen + n - 1) % n,
            KeyCode::ArrowRight => self.chosen = (self.chosen + 1) % n,
            _ => {}
        }
        None
    }

    /// How far platform `i` floats above its place at `now`.
    fn float(i: usize, now: f64) -> f32 {
        let phase = now / FLOAT_MS * std::f64::consts::TAU + i as f64 * 2.1;
        FLOAT * phase.sin() as f32
    }

    /// How far the bars are from their places: parting at first, closing once a hero goes in,
    /// and off the screen into the game.
    fn bars(&self, now: f64) -> (f32, f32) {
        if let Some(at) = self.revealed {
            let t = ((now - at) / REVEAL_MS).clamp(0.0, 1.0) as f32;
            // Slow to give, then fast, then easing off the screen.
            let t = if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (2.0 - 2.0 * t).powi(3) / 2.0
            };
            let (up, down) = SHUT;
            return (up + (GONE.0 - up) * t, down + (GONE.1 - down) * t);
        }
        let Some(going) = &self.going else {
            return self.parting(now);
        };
        let t = ((now - going.closes) / CLOSE_MS).clamp(0.0, 1.0) as f32;
        let shut = t * t;
        (shut * SHUT.0, shut * SHUT.1)
    }

    /// Shut first, then the movie's three frames.
    fn parting(&self, now: f64) -> (f32, f32) {
        let t = ((now - self.opened) / TICK).max(0.0) as f32;
        let at = |i: usize| {
            if i == 0 {
                SHUT
            } else {
                PART[(i - 1).min(PART.len() - 1)]
            }
        };
        let i = t.floor() as usize;
        let (a, b, f) = (at(i), at(i + 1), t.fract());
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
    }

    /// The opening's frame at `now`, once all of them are loaded; till then the opening waits.
    fn opening_frame(&mut self, pen: &mut Pen, now: f64) -> Option<String> {
        if !self.opening(now) {
            self.opening = false;
            return None;
        }
        let frames = (0..OPENING).map(|i| format!("data/login/flash/opening/{i:02}.png"));
        // The bars come on as it ends, the sky and heroes as they part.
        let bars = [BAR_UP, BAR_DOWN, DRAGON_ART, crate::login::PANEL_ART].map(String::from);
        let asked = frames
            .clone()
            .chain(bars)
            .filter(|f| pen.size(f).is_none())
            .count()
            == 0;
        let ready = asked && pen.gfx.loading() == 0 || now - self.born >= OPENING_WAIT_MS;
        match opening_index(&mut self.opened, &mut self.playing, ready, now) {
            Some(i) => frames.into_iter().nth(i),
            None => Some(String::new()),
        }
    }

    /// A frame of the opening, its dragon on the shut bars' and its edges drawn out sideways
    /// on wide screens.
    fn draw_opening(pen: &mut Pen, frame: &str, [left, right]: [f32; 2]) {
        let Some((size, [u0, v0, u1, v1])) = pen.gfx.ground_tile(frame) else {
            pen.stretch("", [left, -BEYOND, right - left, 768.0 + 2.0 * BEYOND], 1.0);
            return;
        };
        let size = size * BARS;
        let at = dragon(SHUT.0) - OPENING_DRAGON * BARS;
        let (du, dv) = ((u1 - u0) * 0.5 / size.x, (v1 - v0) * 0.5 / size.y);
        let cols = [
            (left, at.x, u0 + du, u0 + du),
            (at.x, at.x + size.x, u0, u1),
            (at.x + size.x, right, u1 - du, u1 - du),
        ];
        let rows = [
            (-BEYOND, at.y, v0 + dv, v0 + dv),
            (at.y, at.y + size.y, v0, v1),
            (at.y + size.y, 768.0 + BEYOND, v1 - dv, v1 - dv),
        ];
        for (x0, x1, ua, ub) in cols {
            for (y0, y1, va, vb) in rows {
                if x1 > x0 && y1 > y0 {
                    let (p, s) = (Vec2::new(x0, y0), Vec2::new(x1 - x0, y1 - y0));
                    pen.f.quad(frame, p, s, [ua, va, ub, vb], [1.0; 4]);
                }
            }
        }
    }

    /// Draws the screen: `span` is the stage's left and right edge on screen, `dpi` its
    /// pixels to a unit.
    pub fn draw(&mut self, gfx: &mut Gfx, f: &mut Frame, span: [f32; 2], dpi: f32, now: f64) {
        f.clear();
        let mut sizes = std::mem::take(&mut self.sizes);
        let mut pen = Pen {
            gfx,
            f,
            sizes: &mut sizes,
            clip: f32::INFINITY,
            dpi,
        };
        let [left, right] = span;
        let width = right - left;
        let (up, down) = self.bars(now);
        if self.revealed.is_none() {
            pen.stretch("", [left, -BEYOND, width, 768.0 + 2.0 * BEYOND], 1.0);
            // Under the opening too, so they're loaded when the bars part.
            self.draw_sky(&mut pen, span);
            self.draw_heroes(&mut pen, now);
            if let Some(frame) = self.opening_frame(&mut pen, now) {
                Self::draw_opening(&mut pen, &frame, span);
                self.sizes = sizes;
                return;
            }
        }
        draw_bars(&mut pen, span, up, down);
        self.panel
            .draw(&mut pen, &self.font, Self::low(), down, now, self.opened);
        draw_dragon(&mut pen, up);
        self.sizes = sizes;
    }

    fn draw_heroes(&mut self, pen: &mut Pen, now: f64) {
        self.sway(now);
        let shown = (((now - self.signed_at.max(self.opened)) / FADE_MS).clamp(0.0, 1.0)) as f32;
        let over = self.slot_at(self.mouse);
        let held = self.held.as_ref().map(|h| h.slot);
        // Held, the platform it would land on is lit, its own if none.
        let lit = |i: usize| match held {
            Some(home) => over.unwrap_or(home) == i,
            None => i == self.chosen || over == Some(i),
        };
        let signed_in = self.panel.signed_in;
        for i in 0..FEET.len() {
            let shade = match (signed_in && i < self.slots, lit(i)) {
                (false, _) => IDLE,
                (true, true) => 1.0,
                (true, false) => DIM,
            };
            self.draw_rock(pen, i, Self::feet(i, now), shade, 1.0);
            let empty = signed_in && i < self.slots && self.hero(i).is_none();
            if empty && held.is_none() && self.going.is_none() {
                let picture = if over == Some(i) {
                    "data/interface/Style01/Task/PlusBtnClick.dds"
                } else {
                    "data/interface/Style01/Task/PlusBtnNormal.dds"
                };
                let vfs = &self.vfs;
                let crop = *self.plus_crops.entry(picture).or_insert_with(|| {
                    vfs.read(picture)
                        .and_then(|d| tq::tex::decode(&d).ok())
                        .map_or([0.0, 0.0, 1.0, 1.0], |img| crate::ui::opaque_bounds(&img))
                });
                if let Some((_, [u0, v0, u1, v1])) = pen.gfx.ground_tile(picture) {
                    let (at, size) = plus_rect(Self::feet(i, now), crop);
                    let uv = [
                        u0 + (u1 - u0) * crop[0],
                        v0 + (v1 - v0) * crop[1],
                        u0 + (u1 - u0) * crop[2],
                        v0 + (v1 - v0) * crop[3],
                    ];
                    pen.f.quad(picture, at, size, uv, [1.0, 1.0, 1.0, shown]);
                }
            }
        }
        if !signed_in {
            return;
        }
        // The held hero over the others.
        let order = (0..self.slots)
            .filter(|&i| Some(i) != held)
            .chain(held)
            .collect::<Vec<_>>();
        for i in order {
            if self.hero(i).is_none() {
                continue;
            }
            let (ground, lift, jump) = self.place(i, now);
            let gesture = self
                .going
                .as_ref()
                .and_then(|g| Some((g.gestures.get(i).copied()?, now - g.since)));
            if let Some(Some(model)) = self.models.get_mut(i) {
                let held = self.held.as_ref().filter(|h| h.slot == i);
                let (action, frame, facing_deg) = match (held, jump) {
                    (Some(held), _) => {
                        model.ensure_hold_clip(&self.vfs, &self.db);
                        model.dangle = Some(held.dangle(now));
                        (STAND, 0.0, held.facing)
                    }
                    (None, Some((t, facing))) => {
                        model.dangle = None;
                        let frames = model.frames(&self.vfs, &self.db, JUMP) as f32;
                        (JUMP, t * frames, facing)
                    }
                    (None, None) => {
                        model.dangle = None;
                        let (action, frame) =
                            Self::action(model, &self.vfs, &self.db, gesture, now);
                        (action, frame, 0.0)
                    }
                };
                let pose = Pose {
                    action,
                    frame,
                    facing_deg,
                    feet: ground,
                    lift,
                    ground: 0.0,
                    scale: HERO_SCALE,
                    r_weapon_scale: 1.0,
                    upper: None,
                    mount: None,
                    mount_blend: None,
                    body_tilt: None,
                    mount_offset: None,
                    fade: None,
                };
                let layer = crate::draw_model_alpha(model, &pose, pen.gfx, pen.f, shown, false);
                crate::draw_role_effects(
                    model,
                    &pose,
                    &mut self.effects,
                    &self.vfs,
                    pen.gfx,
                    pen.f,
                    layer,
                    now,
                );
            }
            let Some(hero) = self.hero(i) else {
                continue;
            };
            let feet = ground - Vec2::new(0.0, lift);
            let head = feet.y - HERO_HEIGHT * HERO_SCALE;
            let x = feet.x;
            let level = data::text("select_level").replace("%s", &hero.level.to_string());
            let class = data::get()
                .profession(hero.profession)
                .map_or(String::new(), |p| p.name.clone());
            let line = format!("{level} · {class}");
            let shadow = [0.0, 0.0, 0.0, shown];
            let lit = held == Some(i) || lit(i);
            let ink = if lit { 1.0 } else { 0.7 };
            let gold = if lit { GOLD } else { [0.6, 0.5, 0.3, 1.0] };
            let gold = [gold[0], gold[1], gold[2], shown];
            pen.center(&self.font, &hero.name, x + 1.0, head - 31.0, 15.0, shadow);
            let white = [ink, ink, ink, shown];
            pen.center(&self.font, &hero.name, x, head - 32.0, 15.0, white);
            pen.center(&self.font, &line, x + 1.0, head - 13.0, 12.0, shadow);
            pen.center(&self.font, &line, x, head - 14.0, 12.0, gold);
        }
    }

    /// What a hero does at `now`: stands, or plays its gesture once (cool goes on in its
    /// loop) and stands again.
    fn action(
        model: &mut Model,
        vfs: &Vfs,
        db: &RoleDb,
        gesture: Option<(u32, f64)>,
        now: f64,
    ) -> (u32, f32) {
        if let Some((action, since)) = gesture {
            let frames = model.frames(vfs, db, action);
            let frame = (since / GESTURE_FRAME_MS) as f32;
            if frames > 0 && frame < frames as f32 {
                return (action, frame);
            }
            if action == COOL.0 {
                let held = model.frames(vfs, db, COOL.1).max(1) as f32;
                let frame = frame - frames as f32;
                return (COOL.1, frame % held);
            }
        }
        let frames = model.frames(vfs, db, STAND).max(1) as f32;
        (STAND, (now as f32 / STAND_MS) % frames)
    }

    /// Star Land's back puzzle, its moon at `MOON`, mirrored over again sideways on wide
    /// screens so its edges meet.
    fn draw_sky(&self, pen: &mut Pen, [left, right]: [f32; 2]) {
        let Some(sky) = self.world.backs.first() else {
            return;
        };
        let tile = self.world.tile_px;
        let origin = MOON - MOON_IN_SKY * SKY_SCALE;
        let size = tile * SKY_SCALE;
        let first = ((left - origin.x) / size).floor() as i32;
        let last = ((right - origin.x) / size).ceil() as i32;
        for ty in 0..sky.tiles_h {
            for tx in first..last {
                let at = origin + Vec2::new(tx as f32, ty as f32) * size;
                if at.y > 768.0 || at.y + size < 0.0 {
                    continue;
                }
                let mirrored = tx.div_euclid(sky.tiles_w) % 2 != 0;
                let mut column = tx.rem_euclid(sky.tiles_w);
                if mirrored {
                    column = sky.tiles_w - 1 - column;
                }
                let Some(path) = &sky.tiles[(ty * sky.tiles_w + column) as usize] else {
                    continue;
                };
                let across = if mirrored { [1.0, 0.0] } else { [0.0, 1.0] };
                // A hair more, so the tiles meet without a seam.
                let r = [at.x, at.y, size + 0.5, size + 0.5];
                pen.quad(path, r, 1.0, across);
            }
        }
    }

    /// Platform `i`'s rock out of the ground puzzle, its top's middle on `feet`.
    fn draw_rock(&self, pen: &mut Pen, i: usize, feet: Vec2, shade: f32, alpha: f32) {
        let w = &self.world;
        let tile = w.tile_px;
        let top = PLATFORMS[i];
        let [l, u, r, d] = ROCK;
        let (min, max) = (top - Vec2::new(l, u), top + Vec2::new(r, d));
        let t0 = (min / tile).floor().as_ivec2().max(glam::IVec2::ZERO);
        let t1 = (max / tile)
            .ceil()
            .as_ivec2()
            .min(glam::IVec2::new(w.tiles_w, w.tiles_h));
        for ty in t0.y..t1.y {
            for tx in t0.x..t1.x {
                let Some(path) = &w.tiles[(ty * w.tiles_w + tx) as usize] else {
                    continue;
                };
                let Some((_, [u0, v0, u1, v1])) = pen.gfx.ground_tile(path) else {
                    continue;
                };
                let corner = Vec2::new(tx as f32, ty as f32) * tile;
                let (a, b) = (corner.max(min), (corner + tile).min(max));
                let (fa, fb) = ((a - corner) / tile, (b - corner) / tile);
                let uv = [
                    u0 + (u1 - u0) * fa.x,
                    v0 + (v1 - v0) * fa.y,
                    u0 + (u1 - u0) * fb.x,
                    v0 + (v1 - v0) * fb.y,
                ];
                let at = feet + (a - top) * ROCK_SCALE;
                let size = (b - a) * ROCK_SCALE;
                pen.f.quad(path, at, size, uv, [shade, shade, shade, alpha]);
            }
        }
    }
}

/// Where the plus over an empty platform whose top is at `feet` shows, and how big: the part
/// of its texture `crop` holds, centred where the whole texture's middle once was.
fn plus_rect(feet: Vec2, crop: [f32; 4]) -> (Vec2, Vec2) {
    let size = Vec2::new(crop[2] - crop[0], crop[3] - crop[1]) * PLUS;
    let middle = feet - Vec2::new(0.0, 40.0 + PLUS / 2.0);
    (middle - size / 2.0, size)
}

/// How far the bars are from their places when shut, their solid edges meeting in the middle
/// (past each gold border is a soft shadow: 25 px under the upper bar, 32 above the lower).
const SHUT: (f32, f32) = (384.0 / BARS - 91.0, -(384.0 / BARS - 108.0));

/// The opening's frame at `now`, `None` while it waits, dark, for the first screen to load:
/// till then it starts over each frame, `opened` a whole opening on. `pen.gfx.loading()`
/// counts every texture, the sky's and heroes' under the opening too, so once its frames have
/// begun `playing` holds and it plays on to its end, else a texture asked for halfway would
/// start it again.
fn opening_index(opened: &mut f64, playing: &mut bool, ready: bool, now: f64) -> Option<usize> {
    *playing |= ready;
    let start = *opened - OPENING as f64 * TICK;
    if !*playing && now >= start {
        *opened = now + OPENING as f64 * TICK;
        return None;
    }
    Some((((now - start) / TICK).max(0.0) as usize).min(OPENING - 1))
}

/// Where the upper bar's dragon is, the bar `up` from its place.
fn dragon(up: f32) -> Vec2 {
    Vec2::new(512.0 + (DRAGON.x - 512.0) * BARS, (DRAGON.y + up) * BARS)
}

/// The upper bar and the lower bar, and the dark beyond each: `up` and `down` move them from
/// their places, in the movie's units.
pub(crate) fn draw_bars(pen: &mut Pen, [left, right]: [f32; 2], up: f32, down: f32) {
    let width = right - left;
    let top = 116.0 * BARS;
    let up = up * BARS;
    let bottom = 140.0 * BARS;
    let lift = down * BARS;
    pen.stretch("", [left, -BEYOND, width, BEYOND + up], 1.0);
    pen.stretch("", [left, 768.0 + lift, width, BEYOND - lift], 1.0);
    pen.stretch(BAR_UP, [left, up, width, top], 1.0);
    pen.stretch(BAR_DOWN, [left, 768.0 - bottom + lift, width, bottom], 1.0);
}

/// The upper bar's dragon, over all else as the bars shut.
pub(crate) fn draw_dragon(pen: &mut Pen, up: f32) {
    if let Some(size) = pen.size(DRAGON_ART) {
        let size = size * BARS;
        let at = dragon(up);
        pen.stretch(DRAGON_ART, [at.x, at.y, size.x, size.y], 1.0);
    }
}

/// The first screen over the game while it loads: the bars shut on the hero going in, and
/// part off the screen once the game has settled.
pub struct Curtain {
    select: Box<Select>,
    frame: Frame,
    /// The screen's time when the game's starts.
    shift: f64,
    /// The title's music, until the bars part.
    pub title: Option<Sound>,
    shut_since: Option<f64>,
    settled_since: Option<f64>,
}

/// How long nothing must load, the bars shut, before they part; and the most they wait.
const SETTLE_MS: f64 = 150.0;
const WAIT_MS: f64 = 4000.0;

impl Curtain {
    pub fn new(select: Box<Select>, shift: f64) -> Self {
        Self {
            select,
            frame: Frame::default(),
            shift,
            title: None,
            shut_since: None,
            settled_since: None,
        }
    }

    /// Whether the game shows between the bars.
    pub fn open(&self) -> bool {
        self.select.revealed.is_some()
    }

    /// Steps it to the game's `now`, `loading` textures still to come; false once the bars
    /// are off the screen.
    pub fn update(&mut self, now: f64, loading: usize) -> bool {
        let t = now + self.shift;
        let settled = match loading {
            0 => *self.settled_since.get_or_insert(t),
            _ => {
                self.settled_since = None;
                f64::INFINITY
            }
        };
        if self.select.shut(t) && !self.open() {
            let shut = *self.shut_since.get_or_insert(t);
            if t - settled >= SETTLE_MS || t - shut >= WAIT_MS {
                self.select.reveal(t);
                self.title = None;
            }
        }
        !self.select.revealed(t)
    }

    /// Draws it over a viewport of `size` pixels, the camera to draw it with.
    pub fn draw(&mut self, gfx: &mut Gfx, size: (u32, u32), now: f64) -> Camera {
        let (camera, span) = crate::create::Creation::view(size);
        let t = now + self.shift;
        self.select
            .draw(gfx, &mut self.frame, span, camera.scale, t);
        camera
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }
}

fn from_panel(outcome: crate::login::Outcome) -> Outcome {
    match outcome {
        crate::login::Outcome::SignIn {
            email,
            password,
            remember,
        } => Outcome::SignIn {
            email,
            password,
            remember,
        },
        crate::login::Outcome::SignOut => Outcome::SignOut,
        crate::login::Outcome::Remember(on) => Outcome::Remember(on),
        crate::login::Outcome::Language => Outcome::Language,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(heroes: &[&str]) -> Option<Select> {
        let pack = std::path::Path::new(crate::PACK_DIR);
        if !tq::client_dir().join("c3.wdf").exists() || !pack.join("files/fonts").exists() {
            return None;
        }
        let vfs = Vfs::open(&tq::client_dir()).unwrap().with_pack(pack);
        let heroes = heroes
            .iter()
            .map(|name| {
                Some(net::Brief {
                    name: name.to_string(),
                    profession: 10,
                    level: 1,
                    look: rules::hero::look(&Default::default(), 3, 0),
                })
            })
            .collect();
        let mut ui = Select::new(Arc::new(vfs), "", "", 0.).unwrap();
        ui.sign_in("a@b.co", true, heroes, 3, 0.);
        Some(ui)
    }

    /// Whom the screen sends in: at once, the bars shutting once the gesture is done.
    fn enters(ui: &Select, outcome: Option<Outcome>, since: f64) -> Option<String> {
        let closes = ui.going.as_ref().unwrap().closes;
        assert!(closes >= since + HOLD_MS && !ui.shut(closes) && ui.shut(closes + CLOSE_MS));
        match outcome {
            Some(Outcome::Enter(name)) => Some(name),
            _ => None,
        }
    }

    #[test]
    fn arrows_wrap_and_return_plays_or_makes() {
        let Some(mut ui) = screen(&["Bir", "Iki"]) else {
            return;
        };
        let key = |ui: &mut Select, k, now| ui.key(k, None, now);
        assert!(
            key(&mut ui, KeyCode::Enter, 0.).is_none(),
            "not while the opening plays"
        );
        let went = key(&mut ui, KeyCode::Enter, 1000.);
        assert_eq!(enters(&ui, went, 1000.).as_deref(), Some("Bir"));
        assert!(
            key(&mut ui, KeyCode::ArrowLeft, 1000.).is_none(),
            "no keys while going in"
        );
        ui.refused("", 1100.);
        assert!(ui.opened < 1000., "the bars had not closed");
        key(&mut ui, KeyCode::ArrowLeft, 2000.);
        assert_eq!(ui.chosen, 2);
        assert!(matches!(
            key(&mut ui, KeyCode::Enter, 2000.),
            Some(Outcome::Create)
        ));
        key(&mut ui, KeyCode::ArrowRight, 2000.);
        key(&mut ui, KeyCode::ArrowRight, 2000.);
        let went = key(&mut ui, KeyCode::Enter, 3000.);
        assert_eq!(enters(&ui, went, 3000.).as_deref(), Some("Iki"));
        ui.refused("", 9000.);
        assert!(
            ui.opened == 9000. && !ui.shut(9000.),
            "the shut bars part again"
        );
    }

    #[test]
    fn the_opening_plays_once_whatever_loads_after_it_begins() {
        let (mut opened, mut playing) = (OPENING as f64 * TICK, false);
        // Waiting, dark, for its frames: it starts over each time.
        assert_eq!(opening_index(&mut opened, &mut playing, false, 0.0), None);
        assert_eq!(opening_index(&mut opened, &mut playing, false, 100.0), None);
        // Loaded: it plays from where the last wait left it.
        let start = 100.0;
        assert_eq!(
            opening_index(&mut opened, &mut playing, true, 110.0),
            Some(0)
        );
        let half = start + (OPENING / 2) as f64 * TICK + 1.0;
        assert_eq!(
            opening_index(&mut opened, &mut playing, true, half),
            Some(OPENING / 2)
        );
        // A hero's or the sky's texture asked for halfway: it plays on, not from the start.
        let later = half + TICK;
        assert_eq!(
            opening_index(&mut opened, &mut playing, false, later),
            Some(OPENING / 2 + 1)
        );
        assert_eq!(
            opened,
            start + OPENING as f64 * TICK,
            "the bars part when it ends"
        );
    }

    #[test]
    fn the_plus_is_centred_over_its_platform() {
        // A picture 20 by 22 in the top left of a 32 by 32 texture, as the plus is.
        let mut pixels = vec![0; 32 * 32 * 4];
        for y in 0..22 {
            for x in 0..20 {
                pixels[(y * 32 + x) * 4 + 3] = 255;
            }
        }
        let img = tq::tex::Rgba {
            width: 32,
            height: 32,
            pixels,
        };
        let crop = crate::ui::opaque_bounds(&img);
        let (at, size) = plus_rect(FEET[1], crop);
        assert_eq!(size, Vec2::new(20.0, 22.0));
        assert_eq!(at.x + size.x / 2.0, FEET[1].x);
        assert_eq!(at.y + size.y / 2.0, FEET[1].y - 40.0 - PLUS / 2.0);
    }

    #[test]
    fn one_click_plays_and_a_plus_makes() {
        let Some(mut ui) = screen(&["Bir", "Iki"]) else {
            return;
        };
        let click = |ui: &mut Select, i: usize, now| {
            ui.mouse_move(FEET[i] - Vec2::new(0., 50.), now);
            ui.mouse_down(now);
            ui.mouse_up(now)
        };
        assert!(
            click(&mut ui, 2, 0.).is_none(),
            "not while the opening plays"
        );
        assert!(matches!(click(&mut ui, 2, 1000.), Some(Outcome::Create)));
        let went = click(&mut ui, 1, 1000.);
        let going = ui.going.as_ref().unwrap();
        assert!(GOING.contains(&going.gestures[1]) && STAYING.contains(&going.gestures[0]));
        assert!(click(&mut ui, 0, 1100.).is_none(), "the first choice holds");
        assert_eq!(enters(&ui, went, 1000.).as_deref(), Some("Iki"));
        let feet = ui.platform().expect("it stood on a platform");
        assert!(feet.x == FEET[1].x && (feet.y - FEET[1].y).abs() <= FLOAT);
        ui.close(2000.);
        assert!(ui.platform().is_none(), "a hero made stood on none");
        ui.sign_out("");
        assert!(click(&mut ui, 0, 6000.).is_none());
    }

    #[test]
    fn a_hero_dragged_onto_a_platform_trades_places() {
        let Some(mut ui) = screen(&["Bir", "Iki"]) else {
            return;
        };
        let names = |ui: &Select| {
            ui.heroes
                .iter()
                .map(|h| h.as_ref().map(|h| h.name.clone()))
                .collect::<Vec<_>>()
        };
        let drag = |ui: &mut Select, from: usize, to: Vec2, now| {
            ui.mouse_move(FEET[from] - Vec2::new(0., 50.), now);
            ui.mouse_down(now);
            ui.mouse_move(to, now + 50.);
            ui.mouse_up(now + 100.)
        };
        assert!(matches!(
            drag(&mut ui, 0, FEET[2] - Vec2::new(10., 40.), 1000.),
            Some(Outcome::Swap(0, 2))
        ));
        let some = |n: &str| Some(n.to_string());
        assert_eq!(names(&ui), [None, some("Iki"), some("Bir")]);
        assert_eq!(ui.chosen, 2);
        assert!(ui.hops[2].is_some() && ui.hops[0].is_none());
        assert!(matches!(
            drag(&mut ui, 1, FEET[2], 2000.),
            Some(Outcome::Swap(1, 2))
        ));
        assert_eq!(names(&ui), [None, some("Bir"), some("Iki")]);
        assert!(ui.hops[1].is_some(), "the one there jumps over");
        let hop = ui.hops[1].as_ref().unwrap();
        let (feet, lift, jump) = ui.place(1, hop.since + hop.ms / 2.);
        assert!(lift > 0. && jump.is_some() && feet.x > FEET[1].x && feet.x < FEET[2].x);
        assert!(
            drag(&mut ui, 1, Vec2::new(512., 60.), 3000.).is_none(),
            "off the platforms it goes back"
        );
        ui.mouse_move(FEET[1] - Vec2::new(0., 50.), 4000.);
        ui.mouse_down(4000.);
        ui.mouse_move(FEET[1], 4010.);
        let facing = |ui: &Select| ui.held.as_ref().unwrap().facing;
        for i in 1..=10 {
            ui.mouse_move(
                FEET[1] - Vec2::new(20. * i as f32, 0.),
                4010. + 10. * i as f64,
            );
        }
        assert!(facing(&ui) < -1.0, "swung left, it turns left");
        for i in 1..=20 {
            ui.sway(4110. + 50. * i as f64);
        }
        assert!(facing(&ui).abs() < 1.0, "still, it faces the front again");
        ui.mouse_move(FEET[0], 5050.);
        ui.key(KeyCode::Escape, None, 4060.);
        assert!(ui.mouse_up(4100.).is_none(), "Escape lets go where it was");
        assert_eq!(names(&ui), [None, some("Bir"), some("Iki")]);
        let went = drag(&mut ui, 1, FEET[1] - Vec2::new(2., 50.), 5000.);
        assert_eq!(
            enters(&ui, went, 5100.).as_deref(),
            Some("Bir"),
            "a click plays"
        );
    }

    #[test]
    fn the_bars_part_off_the_screen_into_the_game() {
        let Some(mut ui) = screen(&["Bir"]) else {
            return;
        };
        ui.close(1000.);
        assert_eq!(ui.bars(1000. + CLOSE_MS), SHUT);
        ui.reveal(2000.);
        ui.reveal(2500.);
        assert_eq!(ui.bars(2000.), SHUT);
        assert!(!ui.revealed(2000. + REVEAL_MS - 1.));
        assert_eq!(ui.bars(2000. + REVEAL_MS), GONE);
        assert!(ui.revealed(2000. + REVEAL_MS));
    }
}
