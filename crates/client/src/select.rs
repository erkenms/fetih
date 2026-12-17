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
use crate::gfx::{Frame, Gfx};
use crate::login::{Low, Panel};
use crate::role::{Model, Pose, ROLE_SCALE, RoleDb};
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
const PLUS: f32 = 32.0;
/// The actions' frames, as the game plays them.
const GESTURE_FRAME_MS: f64 = 33.0;
/// What the hero going in does (cool, happy, bow), and the ones left behind (sad, angry).
const GOING: [u32; 3] = [230, 150, 200];
const STAYING: [u32; 2] = [170, 160];
/// Cool goes on in its own loop.
const COOL: (u32, u32) = (230, 231);
/// After the chosen hero's gesture: a moment more, then the bars close.
const HOLD_MS: f64 = 250.0;
const CLOSE_MS: f64 = 350.0;
/// The bars, smaller than the movie's so the sky has room.
const BARS: f32 = 0.8;
/// Where the upper bar's solid part ends; its shadow falls below.
pub(crate) const BAR_FOOT: f32 = 90.0 * BARS;
/// One of the movie's frames, in ms.
const TICK: f64 = 1000.0 / 30.0;
/// The bars' frames 24 to 26 of the movie's sprite 25: how far the upper one starts below its
/// place and the lower one above it, one frame apart.
const PART: [(f32, f32); 3] = [(232.9, -151.1), (112.4, -43.7), (0.0, 0.0)];

/// What the player decided.
pub enum Outcome {
    SignIn {
        email: String,
        password: String,
        remember: bool,
    },
    SignOut,
    Remember(bool),
    Enter(String),
    Create,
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
    heroes: Vec<net::Brief>,
    models: Vec<Option<Model>>,
    slots: usize,
    chosen: usize,
    db: RoleDb,
    effects: EffectDb,
    world: World,
    opened: f64,
    signed_at: f64,
    mouse: Vec2,
    going: Option<Going>,
    font: Font,
    sizes: HashMap<String, Vec2>,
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
            slots: 0,
            chosen: 0,
            opened: now,
            signed_at: now,
            mouse: Vec2::splat(-1.0),
            going: None,
            sizes: HashMap::new(),
        })
    }

    /// Signed in as `email`: its heroes come onto the platforms.
    pub fn sign_in(
        &mut self,
        email: &str,
        remember: bool,
        heroes: Vec<net::Brief>,
        slots: u32,
        now: f64,
    ) {
        self.models = heroes
            .iter()
            .map(|h| crate::online::model(&self.vfs, &self.db, h.look))
            .collect();
        self.heroes = heroes;
        self.slots = (slots as usize).min(FEET.len());
        self.chosen = 0;
        self.signed_at = now;
        self.panel.sign_in(email, remember);
    }

    pub fn sign_out(&mut self, note: &str) {
        self.reopen();
        self.heroes.clear();
        self.models.clear();
        self.slots = 0;
        self.panel.sign_out(note);
    }

    /// The server would not let the chosen hero in: the bars open again, saying why.
    pub fn refused(&mut self, why: &str, now: f64) {
        self.reopen();
        self.opened = now;
        self.panel.refused(why);
    }

    fn reopen(&mut self) {
        self.going = None;
    }

    /// Goes in once the gestures and the bars are done.
    pub fn update(&mut self, now: f64) -> Option<Outcome> {
        let going = self.going.as_ref()?;
        if now < going.closes + CLOSE_MS {
            return None;
        }
        let hero = self.heroes.get(self.chosen)?;
        Some(Outcome::Enter(hero.name.clone()))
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

    pub fn mouse_move(&mut self, p: Vec2) {
        self.mouse = p;
        self.panel.mouse_move(Self::low().back(p));
    }

    pub fn mouse_down(&mut self) {
        self.panel.mouse_down();
    }

    pub fn mouse_up(&mut self, now: f64) -> Option<Outcome> {
        if self.going.is_some() {
            return None;
        }
        if let Some(outcome) = self.panel.mouse_up() {
            return Some(from_panel(outcome));
        }
        self.chosen = self.slot_at(self.mouse)?;
        self.go(now)
    }

    /// Sends the chosen hero in, or makes one on an empty platform.
    fn go(&mut self, now: f64) -> Option<Outcome> {
        self.panel.clicked = true;
        self.panel.clear_note();
        if self.chosen >= self.heroes.len() {
            return Some(Outcome::Create);
        }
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
        None
    }

    /// A key: signed out it types; signed in the arrows choose and Return goes on.
    pub fn key(&mut self, key: KeyCode, text: Option<&str>, now: f64) -> Option<Outcome> {
        if self.going.is_some() {
            return None;
        }
        if !self.panel.signed_in {
            return self.panel.key(key, text).map(from_panel);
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

    /// How far the bars are from their places: parting at first, closing once a hero goes in.
    fn bars(&self, now: f64) -> (f32, f32) {
        let Some(going) = &self.going else {
            return self.parting(now);
        };
        let t = ((now - going.closes) / CLOSE_MS).clamp(0.0, 1.0) as f32;
        let shut = t * t;
        (
            shut * (384.0 / BARS - 116.0),
            -shut * (384.0 / BARS - 140.0),
        )
    }

    fn parting(&self, now: f64) -> (f32, f32) {
        let t = ((now - self.opened) / TICK).max(0.0) as f32;
        let i = (t.floor() as usize).min(PART.len() - 1);
        let next = PART[(i + 1).min(PART.len() - 1)];
        let f = t.fract();
        let (a, b) = (PART[i], next);
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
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
        pen.stretch("", [left, 0.0, width, 768.0], 1.0);
        self.draw_sky(&mut pen, span);
        self.draw_heroes(&mut pen, now);
        let (up, down) = self.bars(now);
        draw_bars(&mut pen, span, up, down);
        self.panel
            .draw(&mut pen, &self.font, Self::low(), down, now, self.opened);
        self.sizes = sizes;
    }

    fn draw_heroes(&mut self, pen: &mut Pen, now: f64) {
        let shown = (((now - self.signed_at) / FADE_MS).clamp(0.0, 1.0)) as f32;
        let over = self.slot_at(self.mouse);
        let signed_in = self.panel.signed_in;
        for i in 0..FEET.len() {
            let feet = FEET[i] + Vec2::new(0.0, Self::float(i, now));
            let lit = i == self.chosen || over == Some(i);
            let shade = match (signed_in && i < self.slots, lit) {
                (false, _) => IDLE,
                (true, true) => 1.0,
                (true, false) => DIM,
            };
            self.draw_rock(pen, i, feet, shade, 1.0);
            if !signed_in || i >= self.slots {
                continue;
            }
            let gesture = self
                .going
                .as_ref()
                .and_then(|g| Some((g.gestures.get(i).copied()?, now - g.since)));
            if let Some(Some(model)) = self.models.get_mut(i) {
                let (action, frame) = Self::action(model, &self.vfs, &self.db, gesture, now);
                let pose = Pose {
                    action,
                    frame,
                    facing_deg: 0.0,
                    feet,
                    lift: 0.0,
                    ground: 0.0,
                    scale: HERO_SCALE,
                    r_weapon_scale: 1.0,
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
            } else if i >= self.heroes.len() && self.going.is_none() {
                let picture = if over == Some(i) {
                    "data/interface/Style01/Task/PlusBtnClick.dds"
                } else {
                    "data/interface/Style01/Task/PlusBtnNormal.dds"
                };
                let at = feet - Vec2::new(PLUS / 2.0, 40.0 + PLUS);
                pen.stretch(picture, [at.x, at.y, PLUS, PLUS], shown);
            }
        }
        for (i, hero) in self.heroes.iter().enumerate().take(self.slots) {
            let head = FEET[i].y + Self::float(i, now) - HERO_HEIGHT * HERO_SCALE;
            let x = FEET[i].x;
            let level = data::text("select_level").replace("%s", &hero.level.to_string());
            let class = data::get()
                .profession(hero.profession)
                .map_or(String::new(), |p| p.name.clone());
            let line = format!("{level} · {class}");
            let shadow = [0.0, 0.0, 0.0, shown];
            let lit = i == self.chosen || over == Some(i);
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

/// The upper bar and its dragon, the lower bar, and the dark they part from: `up` and `down`
/// move them from their places, in the movie's units.
pub(crate) fn draw_bars(pen: &mut Pen, [left, right]: [f32; 2], up: f32, down: f32) {
    let width = right - left;
    let top = 116.0 * BARS;
    let up = up * BARS;
    pen.stretch("", [left, 0.0, width, up], 1.0);
    pen.stretch("data/login/image398.png", [left, up, width, top], 1.0);
    if let Some(size) = pen.size("data/role/dtop.png") {
        let size = size * BARS;
        let at = Vec2::new(512.0 + (265.0 - 512.0) * BARS, 28.0 * BARS + up);
        pen.stretch("data/role/dtop.png", [at.x, at.y, size.x, size.y], 1.0);
    }
    let bottom = 140.0 * BARS;
    let lift = down * BARS;
    pen.stretch("", [left, 768.0 + lift, width, -lift], 1.0);
    pen.stretch(
        "data/login/image399.png",
        [left, 768.0 - bottom + lift, width, bottom],
        1.0,
    );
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
            .map(|name| net::Brief {
                name: name.to_string(),
                profession: 10,
                level: 1,
                look: rules::hero::look(&Default::default(), 3),
            })
            .collect();
        let mut ui = Select::new(Arc::new(vfs), "", "", 0.).unwrap();
        ui.sign_in("a@b.co", true, heroes, 3, 0.);
        Some(ui)
    }

    /// Whom the screen sends in once the gestures and bars are done.
    fn gone(ui: &mut Select, since: f64) -> Option<String> {
        let closes = ui.going.as_ref().unwrap().closes;
        assert!(closes >= since + HOLD_MS && ui.update(closes).is_none());
        match ui.update(closes + CLOSE_MS) {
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
        assert!(key(&mut ui, KeyCode::Enter, 0.).is_none());
        assert_eq!(gone(&mut ui, 0.).as_deref(), Some("Bir"));
        assert!(
            key(&mut ui, KeyCode::ArrowLeft, 0.).is_none(),
            "no keys while going in"
        );
        ui.refused("", 2000.);
        key(&mut ui, KeyCode::ArrowLeft, 2000.);
        assert_eq!(ui.chosen, 2);
        assert!(matches!(
            key(&mut ui, KeyCode::Enter, 2000.),
            Some(Outcome::Create)
        ));
        key(&mut ui, KeyCode::ArrowRight, 2000.);
        key(&mut ui, KeyCode::ArrowRight, 2000.);
        assert!(key(&mut ui, KeyCode::Enter, 3000.).is_none());
        assert_eq!(gone(&mut ui, 3000.).as_deref(), Some("Iki"));
    }

    #[test]
    fn one_click_plays_and_a_plus_makes() {
        let Some(mut ui) = screen(&["Bir", "Iki"]) else {
            return;
        };
        let click = |ui: &mut Select, i: usize, now| {
            ui.mouse_move(FEET[i] - Vec2::new(0., 50.));
            ui.mouse_down();
            ui.mouse_up(now)
        };
        assert!(matches!(click(&mut ui, 2, 0.), Some(Outcome::Create)));
        assert!(click(&mut ui, 1, 0.).is_none());
        let going = ui.going.as_ref().unwrap();
        assert!(GOING.contains(&going.gestures[1]) && STAYING.contains(&going.gestures[0]));
        assert!(click(&mut ui, 0, 100.).is_none(), "the first choice holds");
        assert_eq!(gone(&mut ui, 0.).as_deref(), Some("Iki"));
        ui.sign_out("");
        assert!(click(&mut ui, 0, 6000.).is_none());
        assert!(ui.update(9000.).is_none());
    }
}
