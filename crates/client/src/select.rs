//! The hero select screen, which the original has not (an account there has one hero): the
//! account's heroes stand on three of Star Land's floating platforms, under its sky, framed as
//! the hero creation screens are.

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec2;
use tq::Vfs;
use winit::keyboard::KeyCode;

use crate::create::{GOLD, Pen, inside};
use crate::effect::EffectDb;
use crate::gfx::{Frame, Gfx};
use crate::role::{Model, Pose, RoleDb};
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
/// How much of the puzzle around a platform's top is its rock: left, up, right and down.
const ROCK: [f32; 4] = [420.0, 150.0, 420.0, 440.0];
/// Where each hero stands on the stage.
const FEET: [Vec2; 3] = [
    Vec2::new(212.0, 505.0),
    Vec2::new(512.0, 490.0),
    Vec2::new(812.0, 505.0),
];
const ROCK_SCALE: f32 = 0.38;
/// The platforms not chosen, darker.
const DIM: f32 = 0.45;
const HERO_SCALE: f32 = 1.4;
/// A standing hero's height at its own size, measured.
const HERO_HEIGHT: f32 = 170.0;
/// How far and how fast the platforms float up and down.
const FLOAT: f32 = 5.0;
const FLOAT_MS: f64 = 2600.0;
/// The sky's scale, and where its moon shows on the stage.
const SKY_SCALE: f32 = 0.45;
const MOON: Vec2 = Vec2::new(330.0, 200.0);
const MOON_IN_SKY: Vec2 = Vec2::new(1120.0, 630.0);
/// The heroes' standing action, a frame each 66 ms, as the equipment window shows them.
const STAND: u32 = 100;
const STAND_MS: f32 = 66.0;
const PLUS: f32 = 64.0;
const DOUBLE_CLICK_MS: f64 = 400.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Button {
    Back,
    Next,
}

const BUTTONS: [(Button, [f32; 4]); 2] = [
    (Button::Back, [50.0, 710.0, 130.0, 32.0]),
    (Button::Next, [850.0, 710.0, 130.0, 32.0]),
];

/// What the player decided.
pub enum Outcome {
    Enter(String),
    Create,
    Back,
}

pub struct Select {
    vfs: Arc<Vfs>,
    heroes: Vec<net::Brief>,
    models: Vec<Option<Model>>,
    slots: usize,
    chosen: usize,
    note: String,
    db: RoleDb,
    effects: EffectDb,
    world: World,
    mouse: Vec2,
    press: Option<Button>,
    /// The slot last clicked, and when, for a double click.
    clicked_slot: Option<(usize, f64)>,
    font: Font,
    sizes: HashMap<String, Vec2>,
    /// Set when a button was clicked, for its sound.
    pub clicked: bool,
}

impl Select {
    pub fn new(vfs: Arc<Vfs>, heroes: Vec<net::Brief>, slots: u32) -> anyhow::Result<Self> {
        let db = RoleDb::load(&vfs)?;
        let models = heroes
            .iter()
            .map(|h| crate::online::model(&vfs, &db, h.look))
            .collect();
        let map = data::MapId::by_key(MAP).expect("Star Land is in data/maps.toml");
        Ok(Self {
            world: World::load(&vfs, map)?,
            effects: EffectDb::load(&vfs)?,
            font: Font::text(&vfs)?,
            vfs,
            models,
            slots: (slots as usize).min(FEET.len()),
            chosen: 0,
            note: String::new(),
            heroes,
            db,
            mouse: Vec2::splat(-1.0),
            press: None,
            clicked_slot: None,
            sizes: HashMap::new(),
            clicked: false,
        })
    }

    /// The server would not let the hero in: why.
    pub fn refused(&mut self, why: &str) {
        self.note = why.into();
    }

    /// The slot whose platform or hero is at `p`.
    fn slot_at(&self, p: Vec2) -> Option<usize> {
        (0..self.slots).find(|&i| {
            let feet = FEET[i];
            inside(p, [feet.x - 120.0, feet.y - 250.0, 240.0, 330.0])
        })
    }

    fn button_at(&self, p: Vec2) -> Option<Button> {
        BUTTONS.iter().find(|(_, r)| inside(p, *r)).map(|(b, _)| *b)
    }

    pub fn mouse_move(&mut self, p: Vec2) {
        self.mouse = p;
    }

    pub fn mouse_down(&mut self) {
        self.press = self.button_at(self.mouse);
    }

    pub fn mouse_up(&mut self, now: f64) -> Option<Outcome> {
        if let Some(button) = self.press.take() {
            if self.button_at(self.mouse) != Some(button) {
                return None;
            }
            self.clicked = true;
            return match button {
                Button::Back => Some(Outcome::Back),
                Button::Next => self.go(),
            };
        }
        let slot = self.slot_at(self.mouse)?;
        let again = self
            .clicked_slot
            .is_some_and(|(s, at)| s == slot && now - at < DOUBLE_CLICK_MS);
        self.clicked_slot = Some((slot, now));
        if slot != self.chosen {
            self.chosen = slot;
            self.note.clear();
        }
        // An empty platform's plus makes a hero at once.
        (again || slot >= self.heroes.len()).then(|| self.go())?
    }

    /// Plays the chosen hero, or makes one on an empty platform.
    fn go(&mut self) -> Option<Outcome> {
        Some(match self.heroes.get(self.chosen) {
            Some(hero) => Outcome::Enter(hero.name.clone()),
            None => Outcome::Create,
        })
    }

    /// A key: the arrows choose, Return goes on.
    pub fn key(&mut self, key: KeyCode) -> Option<Outcome> {
        let n = self.slots.max(1);
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter => {
                self.clicked = true;
                return self.go();
            }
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
        for i in 0..self.slots {
            let lift = Vec2::new(0.0, Self::float(i, now));
            let feet = FEET[i] + lift;
            let shade = if i == self.chosen { 1.0 } else { DIM };
            self.draw_rock(&mut pen, i, feet, shade);
            let over = self.slot_at(self.mouse) == Some(i);
            if let Some(Some(model)) = self.models.get_mut(i) {
                {
                    let frames = model.frames(&self.vfs, &self.db, STAND).max(1) as f32;
                    let pose = Pose {
                        action: STAND,
                        frame: (now as f32 / STAND_MS) % frames,
                        facing_deg: 0.0,
                        feet,
                        lift: 0.0,
                        ground: 0.0,
                        scale: HERO_SCALE,
                        r_weapon_scale: 1.0,
                    };
                    let layer = crate::draw_model_alpha(model, &pose, pen.gfx, pen.f, 1.0, false);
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
            } else if i >= self.heroes.len() {
                {
                    let picture = if over {
                        "data/interface/Style01/Task/PlusBtnClick.dds"
                    } else {
                        "data/interface/Style01/Task/PlusBtnNormal.dds"
                    };
                    let at = feet - Vec2::new(PLUS / 2.0, 70.0 + PLUS);
                    pen.stretch(picture, [at.x, at.y, PLUS, PLUS], 1.0);
                }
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
            let shadow = [0.0, 0.0, 0.0, 1.0];
            pen.center(&self.font, &hero.name, x + 1.0, head - 37.0, 19.0, shadow);
            let ink = if i == self.chosen {
                [1.0; 4]
            } else {
                [0.7, 0.7, 0.7, 1.0]
            };
            pen.center(&self.font, &hero.name, x, head - 38.0, 19.0, ink);
            pen.center(&self.font, &line, x + 1.0, head - 15.0, 14.0, shadow);
            pen.center(&self.font, &line, x, head - 16.0, 14.0, GOLD);
        }
        pen.stretch("data/role/bgtop.jpg", [left, 0.0, width, 90.0], 1.0);
        pen.stretch("data/role/bgbottom.jpg", [left, 678.0, width, 90.0], 1.0);
        pen.image("data/role/dtop.png", Vec2::new(270.0, 40.0), 1.0);
        pen.image("data/role/dbottom.png", Vec2::new(360.0, 630.0), 1.0);
        for (button, r) in BUTTONS {
            let on = inside(self.mouse, r) || self.press == Some(button);
            let picture = match (button, on) {
                (Button::Back, false) => "back",
                (Button::Back, true) => "backc",
                (Button::Next, false) => "next",
                (Button::Next, true) => "nextc",
            };
            pen.image(
                &format!("data/role/{picture}.png"),
                Vec2::new(r[0], r[1]),
                1.0,
            );
        }
        if !self.note.is_empty() {
            pen.center(&self.font, &self.note, 512., 708., 16., GOLD);
        }
        self.sizes = sizes;
    }

    /// Star Land's back puzzle, its moon at `MOON`, over again sideways on wide screens.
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
                let column = tx.rem_euclid(sky.tiles_w);
                if let Some(path) = &sky.tiles[(ty * sky.tiles_w + column) as usize] {
                    // A hair more, so the tiles meet without a seam.
                    pen.stretch(path, [at.x, at.y, size + 0.5, size + 0.5], 1.0);
                }
            }
        }
    }

    /// Platform `i`'s rock out of the ground puzzle, its top's middle on `feet`.
    fn draw_rock(&self, pen: &mut Pen, i: usize, feet: Vec2, shade: f32) {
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
                pen.f.quad(path, at, size, uv, [shade, shade, shade, 1.0]);
            }
        }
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
        Some(Select::new(Arc::new(vfs), heroes, 3).unwrap())
    }

    #[test]
    fn arrows_wrap_and_return_plays_or_makes() {
        let Some(mut ui) = screen(&["Bir", "Iki"]) else {
            return;
        };
        assert!(matches!(ui.key(KeyCode::Enter), Some(Outcome::Enter(n)) if n == "Bir"));
        ui.key(KeyCode::ArrowLeft);
        assert_eq!(ui.chosen, 2);
        assert!(matches!(ui.key(KeyCode::Enter), Some(Outcome::Create)));
        ui.key(KeyCode::ArrowRight);
        ui.key(KeyCode::ArrowRight);
        assert!(matches!(ui.key(KeyCode::Enter), Some(Outcome::Enter(n)) if n == "Iki"));
    }

    #[test]
    fn a_click_chooses_a_double_click_plays_and_a_plus_makes() {
        let Some(mut ui) = screen(&["Bir", "Iki"]) else {
            return;
        };
        let click = |ui: &mut Select, i: usize, now| {
            ui.mouse_move(FEET[i] - Vec2::new(0., 100.));
            ui.mouse_down();
            ui.mouse_up(now)
        };
        assert!(click(&mut ui, 1, 0.).is_none());
        assert_eq!(ui.chosen, 1);
        assert!(click(&mut ui, 1, 1000.).is_none());
        assert!(matches!(click(&mut ui, 1, 1200.), Some(Outcome::Enter(n)) if n == "Iki"));
        assert!(matches!(click(&mut ui, 2, 5000.), Some(Outcome::Create)));
        ui.mouse_move(Vec2::new(60., 720.));
        ui.mouse_down();
        assert!(matches!(ui.mouse_up(6000.), Some(Outcome::Back)));
    }
}
