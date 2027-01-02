//! The first screen: Star Land's sky between the Windows client's Flash login bars, the account
//! panel on the lower one. Signed in, the account's heroes stand on three of Star Land's
//! floating platforms (the original has no hero select: an account there has one hero).

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec2;
use rules::stroke::SCYTHE;
use tq::Vfs;
use winit::keyboard::KeyCode;

use crate::air::smooth;
use crate::create::{GOLD, Pen, STAGE, inside};
use crate::effect::EffectDb;
use crate::gfx::{Camera, Frame, Gfx};
use crate::kit::{self, Pill, WHOLE, part_of};
use crate::login::{Low, Panel};
use crate::notice::Spring;
use crate::role::{
    GESTURE_FRAME_MS, INTO_GESTURE_MS, Model, OUT_OF_GESTURE_MS, Poise, Pose, ROLE_SCALE, RoleDb,
    gesture_ms,
};
use crate::sound::Sound;
use crate::text::Font;
use crate::ui::Question;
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
/// How bright the platforms left behind are as a hero goes in, and any the mouse is not on.
const DIM: f32 = 0.45;
const IDLE: f32 = 0.8;
/// The game shows `WORLD_HEIGHT` world pixels top to bottom, the stage at least 768 units: a
/// hero is never bigger here than in the game.
pub(crate) const HERO_SCALE: f32 = ROLE_SCALE * 768.0 / crate::WORLD_HEIGHT;
/// A standing hero's height at its own size, measured.
const HERO_HEIGHT: f32 = 170.0;
/// A ghost's, by the taller of the two.
const GHOST_HEIGHT: f32 = 200.0;
/// The menu of one row on a hero, out of pathfinding's submenu (`ui/path.rs`), made smaller:
/// the top of its lid, its row, and its foot, which goes up over the row. Each picture is `MENU_ART` wide,
/// in a texture of `MENU_SHEET`.
const MENU_SCALE: f32 = 0.7;
const MENU_LID: f32 = 11.0;
const MENU_ROW: f32 = 32.0;
const MENU_FOOT: f32 = 15.0;
const MENU_FOOT_UP: f32 = 5.0;
const MENU_ART: f32 = 189.0;
const MENU_SHEET: Vec2 = Vec2::new(256.0, 32.0);
/// The room at each side of its word, the least it leaves for one, and the word's size.
const MENU_SIDE: f32 = 34.0;
const MENU_LEAST: f32 = 32.0;
const MENU_PX: f32 = 12.0;
/// How long a hero looks after the mouse as it leaves.
const ASIDE_MS: f64 = 650.0;
/// How far and how fast the platforms float up and down.
const FLOAT: f32 = 4.0;
const FLOAT_MS: f64 = 2600.0;
/// How long the platforms take to show after signing in.
const FADE_MS: f64 = 400.0;
/// The heroes' standing action, a frame each 66 ms, as the equipment window shows them.
const STAND: u32 = 100;
const STAND_MS: f32 = 66.0;
/// How big the plus's whole texture shows; its picture fills only the top left of it.
const PLUS: f32 = 32.0;
/// How long after the chosen hero the others take in that it goes.
const LATER_MS: f64 = 160.0;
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
/// How long the bars take to close: over the chosen hero easing out of its gesture.
const CLOSE_MS: f64 = 350.0;
/// The bars, smaller than the movie's so the sky has room.
const BARS: f32 = 0.8;
/// Where the upper bar's solid part ends; its shadow falls below.
pub(crate) const BAR_FOOT: f32 = 90.0 * BARS;
/// How long the bars take from one of these to the next, in ms: half the movie's speed.
const PART_MS: f64 = 1000.0 / 15.0;
/// The bars' frames 24 to 26 of the movie's sprite 25, after they start shut: how far the
/// upper one is below its place and the lower one above it, one frame apart.
const PART: [(f32, f32); 3] = [(232.9, -151.1), (112.4, -43.7), (0.0, 0.0)];
/// The movie's opening before the bars part: its frames, as `pack` decodes them, how many of
/// the first have in-betweens after them, how many of those, and how long a frame shows, in ms
/// (the movie's 33 are a blur on a whole screen).
const OPENING: usize = 24;
const OPENING_FAST: usize = 14;
const OPENING_BETWEEN: usize = 3;
const OPENING_TICK: f64 = 48.0;
/// The frames' time in which its last glow leaves the bars, and how long it all takes.
const OPENING_COOLS: usize = 5;
const OPENING_MS: f64 = (OPENING - 1 + OPENING_COOLS) as f64 * OPENING_TICK;
/// Where its last frame has the upper bar's dragon.
const OPENING_DRAGON: Vec2 = Vec2::new(258.0, 326.0);
/// The frames over which it draws back from filling the screen, and the bars light up.
const OPENING_BACK: [f32; 2] = [4.0, 17.0];
const OPENING_BARS: [f32; 2] = [15.0, 20.0];
/// The largest it's drawn, so a very wide screen doesn't cut the dragons off, and how much of
/// an edge inside the screen fades out.
const OPENING_MOST: f32 = 1.4;
const OPENING_FADE: f32 = 140.0;
/// The most the opening waits for the first screen to load.
const OPENING_WAIT_MS: f64 = 3000.0;
/// Where the dragon sits on the upper bar, at the movie's size.
const DRAGON: Vec2 = Vec2::new(265.0, 28.0);
const DRAGON_ART: &str = "art/hero_dragon.png";
const DRAGON_SIZE: Vec2 = Vec2::new(494.0, 140.0);
/// Pieces of the bars, side by side along the screen.
const BAR_UP: &str = "art/hero_bar_up.png";
const BAR_DOWN: &str = "art/hero_bar_down.png";
const BAR_PIECE: f32 = 240.0;
/// Into the game the shut bars part off the screen, the dark beyond them too: how long, and
/// how far past their places.
const REVEAL_MS: f64 = 750.0;
const GONE: (f32, f32) = (-200.0, 200.0);
/// Far enough past the stage's top and bottom that the dark covers any window.
const BEYOND: f32 = 2000.0;

/// What the player decided, on the account panel or the platforms.
#[derive(Debug)]
pub enum Outcome {
    SignIn {
        email: String,
        password: String,
        remember: bool,
    },
    SignOut,
    /// Signed in, whether the login is kept.
    Remember(bool),
    /// How loud the music is now, in percent.
    Music(u8),
    Language(data::Lang),
    /// The website's page that makes accounts.
    Register,
    /// Its page for a lost password.
    Forgot,
    /// Its page that signs the game in.
    Browser,
    Enter(String, bool),
    Create,
    /// The heroes on two platforms traded places.
    Swap(usize, usize),
    /// This hero is to be deleted, or stays after all.
    Leave(String, bool),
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
    /// How high it hangs.
    fn lift(&self, now: f64) -> f32 {
        let t = ((now - self.since) / HELD_MS).clamp(0.0, 1.0) as f32;
        HELD_LIFT * t * (2.0 - t)
    }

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

/// How a hero answers the mouse as a person would a look: the eyes meet it first, then the
/// breath, the shoulders and the hands follow, each a moment later, and settle.
#[derive(Clone, Copy, Default)]
struct Gaze {
    look: Spring,
    aside: Spring,
    tilt: Spring,
    breath: Spring,
    square: Spring,
    grip: Spring,
    nod: Spring,
    /// The mouse is on it.
    met: bool,
    /// Since when it is, or is not.
    since: f64,
    /// Which way it looks after the mouse, 0 for one that had not looked up.
    after: f32,
}

impl Gaze {
    /// `dt` ms on, the mouse on the hero or `aside` of it.
    fn step(&mut self, met: bool, aside: f32, now: f64, dt: f32) {
        if self.met != met {
            // A mouse passing by turns no heads.
            let looks = !met && self.look.at > 0.5;
            self.after = if looks && aside != 0.0 {
                aside.signum()
            } else {
                0.0
            };
            (self.met, self.since) = (met, now);
        }
        let dt = dt.min(100.0);
        let t = now - self.since;
        let from = |ms: f64, to: f32| if t >= ms { to } else { 0.0 };
        if met {
            self.look.step(from(50.0, 1.0), 380.0, 0.8, dt);
            self.aside.step(0.0, 380.0, 1.0, dt);
            // In, then half out again.
            let breath = if t < 760.0 { from(180.0, 1.0) } else { 0.25 };
            self.breath.step(breath, 620.0, 1.0, dt);
            self.square.step(from(260.0, 1.0), 640.0, 0.8, dt);
            let grip = if t < 820.0 { from(400.0, 1.0) } else { 0.6 };
            self.grip.step(grip, 460.0, 0.8, dt);
            self.tilt.step(from(620.0, 1.0), 800.0, 1.0, dt);
        } else {
            let after = t < ASIDE_MS && self.after != 0.0;
            let (look, aside) = if after { (0.7, self.after) } else { (0.0, 0.0) };
            self.look.step(look, 620.0, 1.0, dt);
            self.aside.step(aside, 560.0, 1.0, dt);
            self.tilt.step(0.0, 500.0, 1.0, dt);
            self.breath.step(0.0, 700.0, 1.0, dt);
            self.grip.step(0.0, 700.0, 1.0, dt);
            self.square.step(0.0, 1000.0, 1.0, dt);
        }
    }

    fn poise(&self) -> Option<Poise> {
        let poise = Poise {
            look: self.look.at,
            aside: self.aside.at,
            tilt: self.tilt.at,
            breath: self.breath.at,
            square: self.square.at,
            grip: self.grip.at,
            nod: self.nod.at,
            ..Poise::default()
        };
        (poise != Poise::default()).then_some(poise)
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
    /// A held hero let go by Escape, or a menu shut: the button's release does nothing.
    cancelled: bool,
    slots: usize,
    /// The platform last acted on; nothing shows it until its hero goes in.
    chosen: usize,
    /// The chosen hero's menu, and where it hangs from.
    menu: Option<Vec2>,
    /// Where each looks, and when that was last stepped.
    gazes: [Gaze; FEET.len()],
    gazed: f64,
    question: Option<Question>,
    /// The question is whether to delete the hero.
    deleting: bool,
    pill: Pill,
    answer: Option<bool>,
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
        let (world, effects, db, font) = crate::task::scope(|s| {
            let world = s.spawn(|| World::load(&vfs, map));
            let effects = s.spawn(|| EffectDb::load(&vfs));
            let font = s.spawn(|| Font::text(&vfs));
            let db = RoleDb::load(&vfs);
            (world.join(), effects.join(), db, font.join())
        });
        Ok(Self {
            world: world.unwrap()?,
            effects: effects.unwrap()?,
            db: db?,
            font: font.unwrap()?,
            pill: Pill::new(&vfs)?,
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
            menu: None,
            gazes: Default::default(),
            gazed: now,
            question: None,
            deleting: false,
            answer: None,
            opened: now + OPENING_MS,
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

    #[cfg(target_arch = "wasm32")]
    pub fn shown(&self) -> usize {
        self.heroes.iter().flatten().count()
    }

    /// The heroes' maps, and the files they are drawn from.
    #[cfg(target_arch = "wasm32")]
    pub fn ahead(&self) -> (Vec<data::MapId>, Vec<String>) {
        let heroes = self.heroes.iter().flatten();
        let (maps, looks): (Vec<_>, Vec<_>) = heroes.map(|h| (h.map, h.look)).unzip();
        (maps, self.db.files(&looks, &[]))
    }

    /// Signed in as `email`: its heroes come onto the platforms.
    pub fn sign_in(
        &mut self,
        email: &str,
        remember: bool,
        mut heroes: Vec<Option<net::Brief>>,
        slots: u32,
        now: f64,
    ) {
        self.slots = (slots as usize).min(FEET.len());
        heroes.resize(self.slots, None);
        self.models = heroes
            .iter()
            .map(|h| crate::online::model(&self.db, h.as_ref()?.look))
            .collect();
        self.hops = heroes.iter().map(|_| None).collect();
        self.heroes = heroes;
        self.pressed = None;
        self.held = None;
        self.menu = None;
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
        if why == "hero_online" {
            self.ask_replace(self.chosen);
        } else {
            self.panel.refused(why);
        }
    }

    fn reopen(&mut self) {
        self.menu = None;
        self.question = None;
        self.answer = None;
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
        let going = self.going.as_ref();
        going.is_some_and(|g| now >= g.closes + CLOSE_MS)
    }

    /// The shut bars part into the game, which shows between them.
    pub fn reveal(&mut self, now: f64) {
        self.revealed.get_or_insert(now);
        self.heroes.clear();
        self.models.clear();
        self.hops.clear();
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
            inside(p, [feet.x - 85.0, feet.y - 150.0, 170.0, 240.0])
        })
    }

    /// Where a controller can go, the place to begin at first; the platforms alone with a hero
    /// `held` over them.
    pub fn places(&self, held: bool) -> Vec<(String, [f32; 4])> {
        let rect = |(at, size): (Vec2, Vec2)| [at.x, at.y, size.x, size.y];
        if let Some(question) = &self.question {
            let [yes, no] = question.places().map(rect);
            return vec![("No".into(), no), ("Yes".into(), yes)];
        }
        if let Some(at) = self.menu {
            return vec![("Menu".into(), rect(self.menu_row(at)))];
        }
        let slot = |i: usize| {
            let feet = FEET[i];
            (
                format!("Hero {i}"),
                [feet.x - 60.0, feet.y - 130.0, 120.0, 130.0],
            )
        };
        // The one last played first, then those with a hero.
        let mut slots: Vec<usize> = (0..self.slots).collect();
        slots.sort_by_key(|&i| (self.hero(i).is_none(), i != self.chosen));
        let mut places: Vec<_> = slots.into_iter().map(slot).collect();
        if !held {
            places.extend(self.panel.pad_places(Self::low()));
        }
        places
    }

    /// Whether a hero is held off its platform.
    pub fn holds(&self) -> bool {
        self.held.is_some()
    }

    /// Whether the opening plays, or the bars are shut on a hero going in.
    pub fn opens(&self, now: f64) -> bool {
        self.opening(now) || self.going.is_some()
    }

    pub fn fonts(&self) -> (&Font, &Pill) {
        (&self.font, &self.pill)
    }

    /// The slot the mouse picks out, or whose menu or question is open.
    fn hovered(&self) -> Option<usize> {
        if self.menu.is_some() || self.question.is_some() {
            return Some(self.chosen);
        }
        self.slot_at(self.mouse)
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
        let Some(held) = &mut self.held else { return };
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

        let toward =
            (-held.swing_x / MAX_SWING_X * TURN_MAX_DEG).clamp(-TURN_MAX_DEG, TURN_MAX_DEG);
        held.facing = crate::role::turn(held.facing, toward, TURN_DEG_MS * dt_ms);
    }

    pub fn mouse_down(&mut self, now: f64) {
        if let Some(question) = &self.question {
            if !self.opening(now) {
                self.answer = question.answer_at(self.mouse);
            }
            return;
        }
        if self.menu.is_some() {
            if !self.over_menu() {
                self.menu = None;
                self.cancelled = true;
            }
            return;
        }
        self.panel.mouse_down();
        self.pressed = self
            .slot_at(self.mouse)
            .filter(|&i| self.hero(i).is_some() && !self.opening(now))
            .map(|i| (i, self.mouse));
    }

    pub fn mouse_up(&mut self, now: f64) -> Option<Outcome> {
        if let Some(question) = &self.question {
            let yes = self.answer.take()?;
            if question.answer_at(self.mouse) == Some(yes) {
                return self.answer(yes, now);
            }
            return None;
        }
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
            return Some(outcome);
        }
        if self.menu.is_some() {
            if !self.over_menu() {
                return None;
            }
            self.menu = None;
            self.panel.clicked = true;
            if self.hero(self.chosen)?.leaves.is_some() {
                return Some(self.leave(false));
            }
            self.ask_delete();
            return None;
        }
        self.chosen = self.slot_at(self.mouse)?;
        self.go(now)
    }

    /// The right button on a hero opens its menu, anywhere else shuts it.
    pub fn right_down(&mut self, now: f64) {
        if self.question.is_some() || self.held.is_some() || self.opening(now) {
            return;
        }
        self.pressed = None;
        self.menu = None;
        if let Some(i) = self.slot_at(self.mouse)
            && self.hero(i).is_some_and(|h| !h.online)
        {
            self.chosen = i;
            self.menu = Some(self.mouse);
        }
    }

    fn menu_word(&self) -> &'static str {
        let leaves = self.hero(self.chosen).is_some_and(|h| h.leaves.is_some());
        data::text(if leaves {
            "select_keep"
        } else {
            "select_delete"
        })
    }

    /// The menu's row, hanging from `at`: where it is and how big.
    fn menu_row(&self, at: Vec2) -> (Vec2, Vec2) {
        let word = self.font.width(self.menu_word(), MENU_PX).max(MENU_LEAST);
        let width = (word + 2.0 * MENU_SIDE * MENU_SCALE).ceil();
        (
            at + Vec2::Y * MENU_LID * MENU_SCALE,
            Vec2::new(width, MENU_ROW * MENU_SCALE),
        )
    }

    fn over_menu(&self) -> bool {
        self.menu.is_some_and(|at| {
            let (at, size) = self.menu_row(at);
            kit::inside(self.mouse, at, size)
        })
    }

    fn draw_menu(&self, pen: &mut kit::Pen, at: Vec2) {
        let (row, size) = self.menu_row(at);
        let target = if self.over_menu() {
            "path_target2"
        } else {
            "path_target1"
        };
        let foot = row.y + (MENU_ROW - MENU_FOOT_UP) * MENU_SCALE;
        // Each picture's two ends, as much of them as the menu is wide, meeting in its middle.
        let half = size.x / 2.0;
        let share = half / MENU_SCALE;
        for (name, y, height) in [
            ("path_menutitle", at.y, MENU_LID),
            (target, row.y, MENU_ROW),
            ("path_bottom", foot, MENU_FOOT),
        ] {
            let path = format!("data/interface/Style01/path/{name}.dds");
            if pen.gfx.texture_size(&path).is_none() {
                continue;
            }
            for (x, from) in [(0.0, 0.0), (half, MENU_ART - share)] {
                let (u0, u1) = (from / MENU_SHEET.x, (from + share) / MENU_SHEET.x);
                let at = pen.f.snap_point(Vec2::new(at.x + x, y));
                let to = pen
                    .f
                    .snap_point(Vec2::new(row.x + x + half, y + height * MENU_SCALE));
                let uv = [u0, 0.0, u1, height / MENU_SHEET.y];
                pen.f.quad(&path, at, to - at, uv, [1.0; 4]);
            }
        }
        let word = self.menu_word();
        let middle = row + size / 2.0 - self.font.ink_center(word, MENU_PX, pen.dpi);
        let to = pen.f.snap_point(middle);
        pen.text(&self.font, word, to, MENU_PX, [1.0; 4]);
    }

    fn ask_delete(&mut self) {
        let ask = data::text("select_delete_ask")
            .replacen("%s", &self.hero(self.chosen).unwrap().name, 1)
            .replacen("%s", &net::LEAVE_DAYS.to_string(), 1);
        self.ask(&ask);
        self.deleting = true;
    }

    fn ask(&mut self, ask: &str) {
        let middle = Vec2::new(FEET[self.chosen].x, 236.);
        self.question = Some(Question::scaled(&self.font, ask, middle, 16., 0.72));
        self.deleting = false;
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
        let frames = self.frames(i, JUMP);
        self.hops[i] = Some(Hop::new(from, Self::feet(i, now), now, frames));
    }

    /// How many frames platform `i`'s hero takes for `action`.
    fn frames(&mut self, i: usize, action: u32) -> u32 {
        let model = self.models.get_mut(i).and_then(Option::as_mut);
        model.map_or(0, |m| {
            m.put_away(&self.vfs, &self.db, action);
            m.frames(&self.vfs, &self.db, action)
        })
    }

    fn held_feet(&self, held: &Held, now: f64) -> Vec2 {
        self.mouse + held.grab - Vec2::Y * held.lift(now)
    }

    /// Where platform `i`'s hero stands on the stage, held or jumping included, with its lift
    /// and, jumping, its frame and facing.
    fn place(&self, i: usize, now: f64) -> (Vec2, f32, Option<(f32, f32)>) {
        if let Some(held) = self.held.as_ref().filter(|h| h.slot == i) {
            return (self.mouse + held.grab, held.lift(now), None);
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
        let lift = hop.peak * (std::f32::consts::PI * t).sin();
        (ground, lift, Some((t, facing)))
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

    pub fn ask_replace(&mut self, i: usize) {
        self.chosen = i;
        let hero = self.heroes[i].as_mut().unwrap();
        hero.online = true;
        let ask = data::text("select_replace").replace("%s", &hero.name);
        self.ask(&ask);
    }

    fn answer(&mut self, yes: bool, now: f64) -> Option<Outcome> {
        self.answer = None;
        self.question = None;
        if !yes {
            return None;
        }
        if self.deleting {
            return Some(self.leave(true));
        }
        Some(self.enter(now, true))
    }

    fn leave(&self, leaves: bool) -> Outcome {
        Outcome::Leave(self.hero(self.chosen).unwrap().name.clone(), leaves)
    }

    /// The heroes as the server has them now.
    pub fn renew(&mut self, mut heroes: Vec<Option<net::Brief>>) {
        heroes.resize(self.slots, None);
        let is = |h: Option<&net::Brief>| h.map(|h| (h.name.clone(), h.online, h.leaves));
        let chosen = heroes.get(self.chosen).and_then(Option::as_ref);
        // What the menu or the question is about is no more so.
        if is(self.hero(self.chosen)) != is(chosen) {
            (self.menu, self.question, self.answer) = (None, None, None);
        }
        let gone = (self.heroes.iter().flatten())
            .any(|old| heroes.iter().flatten().all(|h| h.name != old.name));
        for (i, hero) in heroes.iter().enumerate() {
            let (old, look) = (self.hero(i), hero.as_ref().map(|h| h.look));
            let moved = old.map(|h| &h.name) != hero.as_ref().map(|h| &h.name);
            if moved || old.map(|h| h.look) != look {
                self.models[i] = look.and_then(|look| crate::online::model(&self.db, look));
            }
            if moved {
                self.hops[i] = None;
            }
        }
        self.heroes = heroes;
        if gone {
            self.panel.refused("select_deleted");
        }
    }

    fn go(&mut self, now: f64) -> Option<Outcome> {
        self.panel.clear_note();
        let Some(hero) = self.hero(self.chosen) else {
            self.panel.clicked = true;
            return Some(Outcome::Create);
        };
        if hero.leaves.is_some() {
            self.menu = Some(self.mouse);
            return None;
        }
        if hero.online {
            self.ask_replace(self.chosen);
            return None;
        }
        Some(self.enter(now, false))
    }

    fn enter(&mut self, now: f64, replace: bool) -> Outcome {
        let name = self.hero(self.chosen).unwrap().name.clone();
        // Any spread will do: the time of the click picks.
        let mut seed = (now * 1000.0) as u64;
        let mut pick = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut gesture = |i| {
            // Gestures put the scythe away: it answers with its head alone.
            if self.hero(i).is_some_and(|h| h.look.stance == SCYTHE) {
                return STAND;
            }
            let some = if i == self.chosen {
                &GOING[..]
            } else {
                &STAYING
            };
            some[pick(some.len())]
        };
        let gestures: Vec<u32> = (0..self.heroes.len()).map(&mut gesture).collect();
        let frames = self.frames(self.chosen, gestures[self.chosen]);
        let ends = now + gesture_ms(frames);
        self.going = Some(Going {
            since: now,
            closes: ends - OUT_OF_GESTURE_MS as f64 * 0.5,
            gestures,
        });
        Outcome::Enter(name, replace)
    }

    /// A key: signed out it types; signed in it answers, or shuts the menu.
    pub fn key(&mut self, key: KeyCode, text: Option<&str>, now: f64) -> Option<Outcome> {
        if self.held.is_some() {
            if let Some(held) = self.held.take_if(|_| key == KeyCode::Escape) {
                let at = self.held_feet(&held, now);
                self.hop(held.slot, at, now);
                self.cancelled = true;
            }
            return None;
        }
        if self.going.is_some() {
            return None;
        }
        if !self.panel.signed_in {
            return self.panel.key(key, text);
        }
        if self.opening(now) {
            return None;
        }
        if self.question.is_some() {
            return match key {
                KeyCode::Enter | KeyCode::NumpadEnter => self.answer(true, now),
                KeyCode::Escape => self.answer(false, now),
                _ => None,
            };
        }
        if key == KeyCode::Escape {
            self.menu = None;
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
            // Smooth cosine ease-in-out: parts cleanly right away without a slow dead zone.
            let t = 0.5 * (1.0 - (std::f32::consts::PI * t).cos());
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
        let t = ((now - self.opened) / PART_MS).max(0.0) as f32;
        let at = |i: usize| match i {
            0 => SHUT,
            _ => PART[(i - 1).min(PART.len() - 1)],
        };
        let i = t.floor() as usize;
        let (a, b, f) = (at(i), at(i + 1), t.fract());
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
    }

    /// How far the opening is at `now`, in frames, once all of them are loaded; till then it
    /// waits, before its first.
    fn opening_at(&mut self, pen: &mut Pen, now: f64) -> Option<f32> {
        if !self.opening(now) {
            self.opening = false;
            return None;
        }
        // The bars come on as it ends, the sky and heroes as they part.
        let bars = [BAR_UP, BAR_DOWN, DRAGON_ART, crate::login::PANEL_ART].map(String::from);
        let mut asked = true;
        for picture in opening_pictures().chain(bars) {
            asked &= pen.size(&picture).is_some();
        }
        let ready = asked && pen.gfx.loading() == 0 || now - self.born >= OPENING_WAIT_MS;
        Some(opening_time(&mut self.opened, &mut self.playing, ready, now).unwrap_or(-1.0))
    }

    /// The opening `at` frames in. It fills the screen while the dragons fly in, then draws back
    /// till its dragon is on the shut bars', which light up past its sides.
    fn draw_opening(pen: &mut Pen, at: f32, [left, right]: [f32; 2]) {
        let width = right - left;
        let dark = [left, -BEYOND, width, 768.0 + 2.0 * BEYOND];
        let last = (OPENING - 1) as f32;
        let fast = (OPENING_BETWEEN * OPENING_FAST) as f32;
        let along = at.min(last) + (at * OPENING_BETWEEN as f32).min(fast);
        let picture = |n: usize| opening_pictures().nth(n);
        let shown = picture(along as usize).filter(|_| at >= 0.0);
        let Some((size, _)) = shown.as_ref().and_then(|p| pen.gfx.ground_tile(p)) else {
            pen.stretch("", dark, 1.0);
            return;
        };
        let part = |[from, to]: [f32; 2]| {
            let t = ((at - from) / (to - from)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let lit = part(OPENING_BARS);
        if lit > 0.0 {
            draw_bars(pen, [left, right], SHUT.0, SHUT.1);
        }
        pen.stretch("", dark, 1.0 - lit);
        let glow = 1.0 - part([last, last + OPENING_COOLS as f32]);
        if glow < 1.0 {
            draw_dragon(pen, SHUT.0);
        }
        let back = part(OPENING_BACK);
        let full = size * (width / size.x).clamp(1.0, OPENING_MOST);
        let area = full.lerp(size * BARS, back);
        let rest = dragon(SHUT.0) - OPENING_DRAGON * BARS;
        let corner = ((STAGE - full) / 2.0).lerp(rest, back);
        // An edge inside the screen fades out. A narrow screen shows more above and below.
        let over = if width > STAGE.x { 0.0 } else { BEYOND };
        const STEPS: u32 = 8;
        const LAST: u32 = 2 * STEPS + 1;
        // Where a line of the grid is, and how much of the picture is left there.
        let line = |n: u32, at: f32, long: f32, from: f32, to: f32| {
            let end = at + long;
            let (n, edge, inward, inside) = if n <= STEPS {
                (n, at, 1.0, at - from)
            } else {
                (LAST - n, end, -1.0, to - end)
            };
            let t = n as f32 / STEPS as f32;
            (edge + inward * t * inside.clamp(0.0, OPENING_FADE), t)
        };
        // The next picture comes on over this one.
        for (picture, alpha) in [
            (shown, glow),
            (picture(along as usize + 1), glow * along.fract()),
        ] {
            let Some((picture, (_, [u0, v0, u1, v1]))) =
                picture.and_then(|p| pen.gfx.ground_tile(&p).map(|tile| (p, tile)))
            else {
                continue;
            };
            pen.f.soft_grid(&picture, LAST, LAST, |x, y| {
                let (x, across) = line(x, corner.x, area.x, left, right);
                let (y, down) = line(y, corner.y, area.y, -over, STAGE.y + over);
                let p = Vec2::new(x, y);
                let t = (p - corner) / area;
                let left = across * down;
                crate::gfx::Vertex {
                    pos: p.extend(0.0).into(),
                    uv: [u0 + (u1 - u0) * t.x, v0 + (v1 - v0) * t.y],
                    // Fire goes out through red; yellow only dimmed is green.
                    color: [1.0, left, left, left * left * alpha],
                }
            });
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
            if !self.shut(now) {
                // Under the opening too, so they're loaded when the bars part.
                Self::draw_sky(&mut pen, span);
                self.draw_heroes(&mut pen, now);
                if let Some(at) = self.opening_at(&mut pen, now) {
                    Self::draw_opening(&mut pen, at, span);
                    self.sizes = sizes;
                    return;
                }
            }
        }
        draw_bars(&mut pen, span, up, down);
        // Fade the panel out as the bars close so it never peeks behind the dragon or rides
        // back across the game when the bars part.
        let panel_alpha = if self.revealed.is_some() {
            0.0
        } else if let Some(going) = &self.going {
            1.0 - ((now - going.closes) / (CLOSE_MS * 0.5)).clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        self.panel.draw(
            &mut pen,
            &self.font,
            Self::low(),
            span,
            down,
            now,
            self.opened,
            panel_alpha,
        );
        draw_dragon(&mut pen, up);
        if let Some(at) = self.menu {
            self.draw_menu(&mut kit::Pen::new(pen.gfx, pen.f, dpi), at);
        }
        if let Some(question) = &self.question {
            question.show(
                &mut kit::Pen::new(pen.gfx, pen.f, dpi),
                &self.font,
                &self.pill,
                self.mouse,
                self.answer,
            );
        }
        // Big, so asked for before the creation screens open (not while entering the game).
        if self.going.is_none() && self.revealed.is_none() {
            pen.size(crate::create::LANDSCAPE);
        }
        self.sizes = sizes;
    }

    fn draw_heroes(&mut self, pen: &mut Pen, now: f64) {
        self.sway(now);
        let shown = (((now - self.signed_at.max(self.opened)) / FADE_MS).clamp(0.0, 1.0)) as f32;
        let over = self.hovered();
        let held = self.held.as_ref().map(|h| h.slot);
        let going_in = self.going.as_ref().map(|_| self.chosen);
        // Held, the platform it would land on is lit, its own if none.
        let lit = |i: usize| going_in.or(over).or(held) == Some(i);
        let dt = (now - self.gazed).max(0.0) as f32;
        self.gazed = now;
        for i in 0..FEET.len() {
            // Going in, one with a gesture leaves its look for it; the scythe's nods, or
            // hangs its head.
            let gesture = self
                .going
                .as_ref()
                .map(|g| (g.gestures.get(i), now - g.since));
            let met = match gesture {
                Some((Some(&STAND), _)) => going_in == Some(i),
                Some(_) => false,
                None => held.is_none() && over == Some(i),
            };
            let nod = match gesture {
                Some((Some(&STAND), 200.0..520.0)) if met => 2.2,
                Some((Some(&STAND), t)) if t > LATER_MS => 1.4,
                _ => 0.0,
            };
            let gaze = &mut self.gazes[i];
            let aside = if self.going.is_some() {
                0.0
            } else {
                self.mouse.x - FEET[i].x
            };
            gaze.step(met, aside, now, dt);
            gaze.nod.step(nod, 420.0, 1.0, dt.min(100.0));
        }
        // The others fall into the dark as one goes in.
        let dark = self.going.as_ref().map_or(0.0, |g| {
            smooth(0.0, INTO_GESTURE_MS, (now - g.since) as f32)
        });
        let signed_in = self.panel.signed_in;
        for i in 0..FEET.len() {
            let shade = match going_in {
                _ if signed_in && lit(i) => 1.0,
                Some(_) => IDLE + (DIM - IDLE) * dark,
                None => IDLE,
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
                    let img = vfs.picture(picture);
                    img.map_or(WHOLE, |img| crate::ui::opaque_bounds(&img))
                });
                if let Some((_, uv)) = pen.gfx.ground_tile(picture) {
                    let (at, size) = plus_rect(Self::feet(i, now), crop);
                    let tint = [1.0, 1.0, 1.0, shown];
                    pen.f.quad(picture, at, size, part_of(uv, crop), tint);
                }
            }
        }
        if !signed_in {
            return;
        }
        // The held hero over the others.
        let others = (0..self.slots).filter(|&i| Some(i) != held);
        for i in others.chain(held) {
            if self.hero(i).is_none() {
                continue;
            }
            let (ground, lift, jump) = self.place(i, now);
            let going = self.going.as_ref();
            let leaves = self.hero(i).is_some_and(|h| h.leaves.is_some());
            let gesture = going.and_then(|g| {
                let later = LATER_MS * (i as f64 - self.chosen as f64).abs();
                Some((*g.gestures.get(i)?, now - g.since - later))
            });
            if let Some(Some(model)) = self.models.get_mut(i) {
                let (vfs, db) = (&self.vfs, &self.db);
                let held = self.held.as_ref().filter(|h| h.slot == i);
                model.dangle = held.map(|h| h.dangle(now));
                let (action, frame, facing_deg, fade) = if let Some(held) = held {
                    model.ensure_hold_clip(vfs, db);
                    (STAND, 0.0, held.facing, None)
                } else if let Some((t, facing)) = jump {
                    (JUMP, t * model.frames(vfs, db, JUMP) as f32, facing, None)
                } else {
                    let (action, frame, fade) = Self::action(model, vfs, db, gesture, now);
                    (action, frame, 0.0, fade)
                };
                let pose = Pose {
                    action,
                    frame,
                    facing_deg,
                    feet: ground,
                    lift,
                    ground: 0.0,
                    scale: HERO_SCALE,
                    fade,
                    poise: self.gazes[i].poise(),
                    ..Pose::default()
                };
                let alpha = if leaves { shown * 0.45 } else { shown };
                let first = pen.f.cut();
                let layer = crate::draw_model_alpha(model, &pose, pen.gfx, pen.f, alpha, false);
                if over == Some(i) && self.held.is_none() {
                    pen.f.outline(first, false);
                }
                let (effects, gfx, f) = (&mut self.effects, &mut *pen.gfx, &mut *pen.f);
                crate::draw_role_effects(model, &pose, effects, vfs, gfx, f, layer, now);
            }
            let Some(hero) = self.hero(i) else { continue };
            let feet = ground - Vec2::new(0.0, lift);
            let height = if hero.look.is_ghost() {
                GHOST_HEIGHT
            } else {
                HERO_HEIGHT
            };
            let head = feet.y - height * HERO_SCALE;
            let x = feet.x;
            let level = data::text("select_level").replace("%s", &hero.level.to_string());
            let class = data::get().profession(hero.profession);
            let class = class.map_or("", |p| &p.name);
            let line = match hero.leaves {
                Some(days) => data::text("select_leaves").replace("%s", &days.to_string()),
                None => format!("{level} · {class}"),
            };
            if hero.online {
                let left = x - self.font.width(&hero.name, 15.) * 0.5;
                pen.stretch(
                    "art/gem_online.png",
                    [left - 11., head - 28., 8., 8.],
                    shown,
                );
            }
            let left_behind = going_in.is_some_and(|chosen| chosen != i);
            let ink = if left_behind { 1.0 - 0.3 * dark } else { 1.0 };
            let gold = if left_behind {
                std::array::from_fn(|i| GOLD[i] + ([0.6, 0.5, 0.3, 1.0][i] - GOLD[i]) * dark)
            } else {
                GOLD
            };
            let gold = [gold[0], gold[1], gold[2], shown];
            for (s, y, px, color) in [
                (&hero.name, head - 32.0, 15.0, [ink, ink, ink, shown]),
                (&line, head - 14.0, 12.0, gold),
            ] {
                let shadow = [0.0, 0.0, 0.0, shown];
                pen.center(&self.font, s, x + 1.0, y + 1.0, px, shadow);
                pen.center(&self.font, s, x, y, px, color);
            }
        }
    }

    /// The clip and frame a hero is at, and the one that still shows through it: a gesture and
    /// for how long, or its standing.
    fn action(
        model: &mut Model,
        vfs: &Vfs,
        db: &RoleDb,
        gesture: Option<(u32, f64)>,
        now: f64,
    ) -> (u32, f32, Option<(u32, f32, f32)>) {
        model.put_away(vfs, db, gesture.map_or(STAND, |(action, _)| action));
        let frames = model.frames(vfs, db, STAND).max(1);
        let ms = crate::role::stand_frame_ms(frames, STAND_MS);
        let stand = (now as f32 / ms) % frames as f32;
        let Some((action, since)) = gesture.filter(|&(a, t)| a != STAND && t > 0.0) else {
            return (STAND, stand, None);
        };
        let frames = model.frames(vfs, db, action);
        let ms = gesture_ms(frames);
        let last = frames.saturating_sub(1) as f32;
        let rest = 1.0 - smooth(0.0, INTO_GESTURE_MS, since as f32);
        if action == COOL.0 && since >= ms {
            // Its loop, out of the pose it ended in.
            model.put_away(vfs, db, COOL.1);
            let held = model.frames(vfs, db, COOL.1).max(1) as f32;
            let frame = ((since - ms) / GESTURE_FRAME_MS) as f32 % held;
            let w = 1.0 - smooth(0.0, INTO_GESTURE_MS, (since - ms) as f32);
            return (COOL.1, frame, Some((COOL.0, last, w)));
        }
        let back = match action {
            _ if action == COOL.0 => 0.0,
            _ => smooth(ms as f32 - OUT_OF_GESTURE_MS, ms as f32, since as f32),
        };
        if frames < 2 || back >= 1.0 {
            return (STAND, stand, None);
        }
        let frame = (since / ms) as f32 * last;
        (action, frame, Some((STAND, stand, rest.max(back))))
    }

    /// The painted sky, as large as it must be to fill the screen.
    fn draw_sky(pen: &mut Pen, [left, right]: [f32; 2]) {
        const SKY: &str = "art/login_sky.png";
        let Some(size) = pen.gfx.texture_size(SKY) else {
            return;
        };
        let room = Vec2::new(right - left, 768.0);
        let size = size * (room / size).max_element();
        // Where it is too high, more goes under the lower bar: the moon is near its top.
        let at = Vec2::new((left + right - size.x) / 2.0, (768.0 - size.y) * 0.25);
        pen.quad(SKY, [at.x, at.y, size.x, size.y], 1.0, [0.0, 1.0]);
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
                let Some((_, uv)) = pen.gfx.ground_tile(path) else {
                    continue;
                };
                let corner = Vec2::new(tx as f32, ty as f32) * tile;
                let (a, b) = (corner.max(min), (corner + tile).min(max));
                let (fa, fb) = ((a - corner) / tile, (b - corner) / tile);
                let uv = part_of(uv, [fa.x, fa.y, fb.x, fb.y]);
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

/// The opening's pictures in order: its frames, the fast ones with their in-betweens.
fn opening_pictures() -> impl Iterator<Item = String> {
    (0..OPENING).flat_map(|i| {
        let between = if i < OPENING_FAST { OPENING_BETWEEN } else { 0 };
        let frame = format!("data/login/flash/opening/{i:02}.png");
        let between =
            (1..=between).map(move |n| format!("data/login/flash/opening/{i:02}_{n}.png"));
        std::iter::once(frame).chain(between)
    })
}

/// How many frames into the opening `now` is, `None` while it waits, dark, for the first screen
/// to load: till then it starts over each frame, `opened` a whole opening on.
/// `pen.gfx.loading()` counts every texture, the sky's and heroes' under the opening too, so once
/// its frames have begun `playing` holds and it plays on to its end, else a texture asked for
/// halfway would start it again.
fn opening_time(opened: &mut f64, playing: &mut bool, ready: bool, now: f64) -> Option<f32> {
    *playing |= ready;
    let start = *opened - OPENING_MS;
    if !*playing && now >= start {
        *opened = now + OPENING_MS;
        return None;
    }
    Some(((now - start) / OPENING_TICK).max(0.0) as f32)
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
    let piece = BAR_PIECE * BARS;
    for i in (left / piece).floor() as i32..(right / piece).ceil() as i32 {
        let x = i as f32 * piece;
        pen.stretch(BAR_UP, [x, up, piece, top], 1.0);
        pen.stretch(BAR_DOWN, [x, 768.0 - bottom + lift, piece, bottom], 1.0);
    }
}

/// The upper bar's dragon, over all else as the bars shut.
pub(crate) fn draw_dragon(pen: &mut Pen, up: f32) {
    let (at, size) = (dragon(up), DRAGON_SIZE * BARS);
    pen.stretch(DRAGON_ART, [at.x, at.y, size.x, size.y], 1.0);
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
    /// 0: not warmed, 1: textures requested, 2: settled, 3: 1-frame hidden GPU/audio pre-warm,
    /// 4: parting.
    warm: u8,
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
            warm: 0,
        }
    }

    /// Whether the game shows between the bars.
    pub fn open(&self) -> bool {
        self.select.revealed.is_some()
    }

    /// Whether the hidden game scene was never built.
    pub fn cold(&self) -> bool {
        self.warm == 0
    }

    /// Whether the hidden game scene and audio should run their one-frame pre-warm behind the
    /// shut bars so the first frame of parting never stutters.
    pub fn warming(&self) -> bool {
        self.warm == 3
    }

    /// Whether the hidden game scene should build this frame to request textures before parting.
    pub fn needs_warm(&mut self, loading: usize) -> bool {
        if self.open() || self.warming() {
            return true;
        }
        if self.warm == 0 {
            self.warm = 1;
            return true;
        }
        if self.warm == 1 && loading == 0 {
            self.warm = 2;
            return true;
        }
        false
    }

    /// Steps it to the game's `now`, `loading` textures still to come; false once the bars
    /// are off the screen.
    pub fn update(&mut self, now: f64, loading: usize) -> bool {
        let t = now + self.shift;
        if self.warm == 3 {
            self.warm = 4;
            self.select.reveal(t);
            self.title = None;
            return !self.select.revealed(t);
        }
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
                self.warm = 3;
            }
        }
        !self.select.revealed(t)
    }

    /// Draws it over a viewport of `size` pixels, the camera to draw it with.
    pub fn draw(&mut self, gfx: &mut Gfx, size: (u32, u32), now: f64) -> Camera {
        let (camera, span) = crate::create::Creation::view(size);
        let t = now + self.shift;
        (self.select).draw(gfx, &mut self.frame, span, camera.scale, t);
        camera
    }

    pub fn frame(&self) -> &Frame {
        &self.frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(heroes: &[&str]) -> Option<Select> {
        let pack = tq::pack_dir();
        if !pack.join("files/fonts").exists() {
            return None;
        }
        let vfs = Vfs::pack(&pack).unwrap();
        let heroes = heroes
            .iter()
            .map(|name| {
                Some(net::Brief {
                    leaves: None,
                    online: false,
                    name: name.to_string(),
                    profession: 10,
                    level: 1,
                    look: rules::hero::look(&Default::default(), 3, 0),
                    map: data::MapId::by_key("twin_city").unwrap(),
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
        assert!(closes > since && !ui.shut(closes) && ui.shut(closes + CLOSE_MS));
        match outcome {
            Some(Outcome::Enter(name, false)) => Some(name),
            _ => None,
        }
    }

    #[test]
    fn a_right_click_opens_the_menu_that_deletes() {
        let Some(mut ui) = screen(&["Bir", "Iki"]) else {
            return;
        };
        assert!(ui.key(KeyCode::Enter, None, 1000.).is_none() && ui.going.is_none());
        let at = FEET[1] - Vec2::new(0., 50.);
        let row = at + Vec2::new(20., MENU_LID * MENU_SCALE + 10.);
        let click = |ui: &mut Select, p: Vec2| {
            ui.mouse_move(p, 1000.);
            ui.mouse_down(1000.);
            ui.mouse_up(1000.)
        };
        ui.mouse_move(at, 1000.);
        ui.right_down(1000.);
        assert!(ui.menu.is_some());
        assert!(click(&mut ui, FEET[0]).is_none(), "a click beside it");
        assert!(ui.menu.is_none() && ui.going.is_none(), "only shuts it");
        ui.mouse_move(at, 1000.);
        ui.right_down(1000.);
        assert!(click(&mut ui, row).is_none());
        assert!(ui.question.is_some() && ui.deleting);
        assert!(matches!(ui.key(KeyCode::Enter, None, 1000.),
            Some(Outcome::Leave(name, true)) if name == "Iki"));
        ui.heroes[1].as_mut().unwrap().leaves = Some(7);
        assert!(click(&mut ui, at).is_none() && ui.menu.is_some());
        assert!(matches!(click(&mut ui, row),
            Some(Outcome::Leave(name, false)) if name == "Iki"));
    }

    #[test]
    fn the_opening_plays_once_whatever_loads_after_it_begins() {
        let (mut opened, mut playing) = (OPENING_MS, false);
        // Waiting, dark, for its frames: it starts over each time.
        assert_eq!(opening_time(&mut opened, &mut playing, false, 0.0), None);
        assert_eq!(opening_time(&mut opened, &mut playing, false, 100.0), None);
        // Loaded: it plays from where the last wait left it.
        assert_eq!(
            opening_time(&mut opened, &mut playing, true, 100.0),
            Some(0.0)
        );
        // A hero's or the sky's texture asked for halfway: it plays on, not from the start.
        let half = 100.0 + 12.0 * OPENING_TICK;
        assert_eq!(
            opening_time(&mut opened, &mut playing, false, half),
            Some(12.0)
        );
        assert_eq!(opened, 100.0 + OPENING_MS, "the bars part when it ends");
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
        ui.refused("", 1100.);
        assert!(ui.opened < 1000., "the bars had not closed");
        click(&mut ui, 1, 1200.);
        ui.refused("", 9000.);
        assert!(
            ui.opened == 9000. && !ui.shut(9000.),
            "the shut bars part again"
        );
        click(&mut ui, 1, 10000.);
        let feet = ui.platform().expect("it stood on a platform");
        assert!(feet.x == FEET[1].x && (feet.y - FEET[1].y).abs() <= FLOAT);
        ui.close(12000.);
        assert!(ui.platform().is_none(), "a hero made stood on none");
        ui.sign_out("");
        assert!(click(&mut ui, 0, 16000.).is_none());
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
