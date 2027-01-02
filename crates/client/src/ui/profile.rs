//! A hero's equipment page and the figures of the guide, for the website: `crates/sheet` draws
//! them in the visitor's browser.
use super::*;
use crate::role::{NPC_STANDBY, Pose, ROLE_SCALE};
use crate::{Camera, EffectDb, Model, draw_model_hull, draw_role_effects, monster, sheet_figure};
use std::collections::HashMap;
use std::sync::Arc;

pub(super) fn face(body: u32, face: u16) -> String {
    format!(
        "data/playerface/{}.dds",
        rules::hero::Look::resolved_face(body, face)
    )
}

/// A slot's item: its name and its place on the page.
pub struct Tip {
    pub name: &'static str,
    pub rect: [f32; 4],
    at: Vec2,
}

/// A picture for [`Gfx::render`], and its size in pixels.
pub struct Picture {
    pub frame: Frame,
    pub camera: Camera,
    pub size: (u32, u32),
}

pub struct Page {
    vfs: Arc<Vfs>,
    db: RoleDb,
    effects: EffectDb,
    pub gfx: Gfx,
    ui: Ui,
    hero: Hero,
    stats: Stats,
    model: Model,
    origin: Vec2,
    size: Vec2,
    carries: bool,
}

/// Pixels to one of the page's, sharp on 2x screens.
pub const DPI: f32 = 2.0;

impl Page {
    /// Of the hero `ch`.
    pub fn new(vfs: Arc<Vfs>, gfx: Gfx, ch: &net::Character) -> Result<Self> {
        let mut ui = Ui::new(&vfs)?;
        ui.on_page = true;
        ui.sheet = Some(super::Page::Equipment);
        // A page has nothing to close, and no other pages.
        for key in [
            "131-1027", "451-1180", "131-1504", "131-1506", "131-1030", "131-1028", "131-3009",
        ] {
            ui.controls.remove(key);
        }
        ui.screen = Vec2::new(1024., 768.);
        ui.scale = DPI;
        ui.mouse = Vec2::splat(-100.);
        let mut hero = Hero::unplaced(Profession(ch.profession), ch.level);
        hero.subclasses = ch.subclasses.clone();
        hero.tree = ch.tree.clone();
        hero.tower = ch.tower;
        ui.know_hero(hero.level, false, &hero.subclasses);
        // The slots show what it wears, of either set.
        ui.inv = Inventory {
            worn: Inventory::from_stacks(&[], &ch.worn, &ch.alt, ch.alt_on).outfit(),
            looks: ch.outfit,
            ..Default::default()
        };
        let db = RoleDb::load(&vfs)?;
        let origin = ui.at("0-131").context("equipment page")?;
        let end = ui.at("0-451").context("attributes")? + ui.size("0-451");
        Ok(Self {
            stats: hero.stats(ui.worn_items()),
            model: Model::load(&vfs, &db, &rules::hero::look(&ui.inv, ch.body, ch.hair))?,
            size: ui.size("0-131").max(end - origin),
            origin,
            hero,
            effects: EffectDb::load(&vfs)?,
            db,
            gfx,
            ui,
            vfs,
            carries: false,
        })
    }

    /// Shows what it carries too: the bag's window beside the others.
    pub fn carry(&mut self, bag: &[Option<net::Stack>], silver: u32) {
        const APART: f32 = 6.0;
        self.ui.inv.restore_bag(bag);
        self.ui.silver = silver;
        let size = self.ui.size("0-153");
        if let Some(window) = self.ui.controls.get_mut("0-153") {
            window.base = 0;
            window.pos = self.origin + Vec2::new(self.size.x + APART, 0.0);
            self.size = Vec2::new(self.size.x + APART + size.x, self.size.y.max(size.y));
            self.carries = true;
        }
    }

    fn picture(&mut self, draw: impl FnOnce(&mut Self, &mut Frame) -> (Vec2, Vec2)) -> Picture {
        self.gfx.receive();
        let mut frame = Frame::default();
        frame.snap = DPI;
        let (origin, size) = draw(self, &mut frame);
        let size = (size * DPI).as_uvec2();
        Picture {
            frame,
            camera: Camera { origin, scale: DPI },
            size: (size.x, size.y),
        }
    }

    /// The page at `now` (ms).
    pub fn draw(&mut self, now: f64) -> Picture {
        self.picture(|page, f| {
            let (ui, gfx, vfs, db) = (&mut page.ui, &mut page.gfx, &page.vfs, &page.db);
            ui.hot.clear();
            ui.load_meshes(gfx, (vfs, db));
            let pen = &mut Pen::new(gfx, f, DPI);
            ui.draw_sheet(pen, &page.hero, &page.stats);
            if page.carries {
                ui.bag_window(pen, &page.hero);
            }
            if let Some((feet, _)) = ui.figure() {
                let effects = &mut page.effects;
                sheet_figure(&mut page.model, vfs, db, effects, gfx, f, feet, now);
            }
            (page.origin, page.size)
        })
    }

    fn item(&self, at: Vec2) -> Option<(&'static Item, Stack)> {
        let stack = self.ui.inv.get(self.ui.spot_at(at)?)?;
        Some((data::get().item(stack.id)?, stack))
    }

    /// The items on the page as last drawn.
    pub fn tips(&self) -> Vec<Tip> {
        let slots = self.ui.hot.iter().filter(|h| h.0.starts_with("gear "));
        let bag = (self.ui.hot.iter()).filter_map(|(key, at, _, _)| {
            let cell: usize = index(key, "bag ")?;
            let stack = self.ui.inv.bag[cell]?;
            let area = footprint(stack.id);
            Some(Tip {
                name: &data::get().item(stack.id)?.name,
                rect: [at.x - self.origin.x, at.y - self.origin.y, area.x, area.y],
                at: *at + Vec2::splat(GRID / 2.0),
            })
        });
        slots
            .filter_map(|(_, at, area, _)| {
                let middle = *at + *area / 2.;
                let pos = *at - self.origin;
                Some(Tip {
                    name: &self.item(middle)?.0.name,
                    rect: [pos.x, pos.y, area.x, area.y],
                    at: middle,
                })
            })
            .chain(bag)
            .collect()
    }

    /// What the game tells of an item.
    pub fn tip(&mut self, tip: &Tip) -> Picture {
        self.picture(|page, f| {
            let Some((item, stack)) = page.item(tip.at) else {
                return (Vec2::ZERO, Vec2::ZERO);
            };
            let pen = &mut Pen::new(&mut page.gfx, f, DPI);
            page.ui.item_tip(pen, Some(&page.hero), item, stack, None)
        })
    }

    /// Loads a texture that `gfx` asked for.
    pub fn load(&self, path: String) {
        self.gfx.load(&self.vfs, path);
    }
}

/// A hero's skill tree, to look at.
pub struct Tree {
    vfs: Arc<Vfs>,
    pub gfx: Gfx,
    ui: Ui,
    hero: Hero,
}

impl Tree {
    /// Of the hero `ch`, `size` large.
    pub fn new(vfs: Arc<Vfs>, gfx: Gfx, ch: &net::Character, size: Vec2) -> Result<Self> {
        let mut ui = Ui::new(&vfs)?;
        ui.on_page = true;
        ui.screen = size;
        ui.scale = DPI;
        ui.mouse = Vec2::splat(-100.);
        let mut hero = Hero::unplaced(Profession(ch.profession), ch.level);
        hero.body = ch.body;
        hero.tree = ch.tree.clone();
        let skills = ch.tree.skills();
        hero.skills = skills.map(|(id, level)| Skill { id, level }).collect();
        ui.know_hero(hero.level, false, &ch.subclasses);
        ui.profession = ch.profession;
        ui.level = ch.level;
        ui.toggle_tree();
        Ok(Self { vfs, gfx, ui, hero })
    }

    fn picture(&mut self, draw: impl FnOnce(&mut Ui, &mut Pen, &Hero) -> (Vec2, Vec2)) -> Picture {
        self.gfx.receive();
        let mut frame = Frame::default();
        frame.snap = DPI;
        let pen = &mut Pen::new(&mut self.gfx, &mut frame, DPI);
        let (origin, size) = draw(&mut self.ui, pen, &self.hero);
        let size = (size * DPI).as_uvec2();
        Picture {
            frame,
            camera: Camera { origin, scale: DPI },
            size: (size.x, size.y),
        }
    }

    /// The mouse is at `at` now, and has dragged the tree by `by` and zoomed it.
    pub fn point(&mut self, at: Vec2, by: Vec2, zoom: f32) {
        self.ui.mouse = at;
        self.ui.pan_tree(by);
        self.ui.zoom_tree(zoom);
    }

    /// The tree at `now` (ms).
    pub fn draw(&mut self, now: f64) -> Picture {
        self.ui.clock = now;
        self.picture(|ui, pen, hero| {
            ui.hot.clear();
            ui.layers.clear();
            ui.layer(pen, "tree", |ui, pen| ui.tree_window(pen, hero));
            (Vec2::ZERO, ui.screen)
        })
    }

    /// The node under the mouse as last drawn.
    pub fn node(&self) -> Option<usize> {
        self.ui.tree_node()
    }

    /// What the game tells of that node.
    pub fn tip(&mut self) -> Picture {
        self.picture(|ui, pen, hero| match ui.tree_tip(hero) {
            Some(lines) => ui.text_tip(pen, &lines),
            None => (Vec2::ZERO, Vec2::ZERO),
        })
    }

    /// Loads a texture that `gfx` asked for.
    pub fn load(&self, path: String) {
        self.gfx.load(&self.vfs, path);
    }
}

/// The game's windows of items, for the guide.
pub struct Wares {
    vfs: Arc<Vfs>,
    pub gfx: Gfx,
    ui: Ui,
}

impl Wares {
    pub fn new(vfs: Arc<Vfs>, gfx: Gfx) -> Result<Self> {
        let mut ui = Ui::new(&vfs)?;
        ui.screen = Vec2::new(1024., 768.);
        ui.scale = DPI;
        ui.mouse = Vec2::ZERO;
        Ok(Self { vfs, gfx, ui })
    }

    /// What the game tells anyone of item `id`.
    pub fn draw(&mut self, id: u32) -> Result<Picture> {
        let item = data::get().item(id).context("no such item")?;
        self.gfx.receive();
        let mut frame = Frame::default();
        frame.snap = DPI;
        let pen = &mut Pen::new(&mut self.gfx, &mut frame, DPI);
        let (origin, size) = self.ui.item_tip(pen, None, item, [id, 1, 0].into(), None);
        let size = (size * DPI).as_uvec2();
        Ok(Picture {
            frame,
            camera: Camera { origin, scale: DPI },
            size: (size.x, size.y),
        })
    }

    /// Loads a texture that `gfx` asked for.
    pub fn load(&self, path: String) {
        self.gfx.load(&self.vfs, path);
    }
}

struct Figure {
    model: Model,
    pose: Pose,
    frames: u32,
    /// How long a frame lasts, in ms.
    lasts: f32,
    /// What the camera looks at, and how close.
    middle: Vec2,
    zoom: f32,
}

/// The monsters and NPCs of the guide, each standing in a box of its own.
pub struct Figures {
    vfs: Arc<Vfs>,
    db: RoleDb,
    effects: EffectDb,
    pub gfx: Gfx,
    seen: HashMap<String, Figure>,
}

impl Figures {
    /// A box's sides, in the page's pixels.
    pub const BOX: f32 = 120.0;
    /// How much larger than in the game a small one is drawn.
    const NEAREST: f32 = 1.4;

    pub fn new(vfs: Arc<Vfs>, gfx: Gfx) -> Result<Self> {
        Ok(Self {
            db: RoleDb::load(&vfs)?,
            effects: EffectDb::load(&vfs)?,
            seen: HashMap::new(),
            vfs,
            gfx,
        })
    }

    /// `name` is `monster/KEY` or `npc/KEY`, by the keys of `data/`.
    fn figure(&mut self, name: &str) -> Result<Figure> {
        let (vfs, db) = (&self.vfs, &self.db);
        let (kind, key) = name.split_once('/').context("no kind")?;
        let (mut model, look, scale, facing) = if kind == "npc" {
            let mut npcs = data::get().npcs.iter();
            let npc = npcs.find(|n| n.key == key).context("no such NPC")?;
            let (scale, _) = db.npc_dress(npc.look);
            let model = Model::npc(vfs, db, npc.look)?;
            (model, npc.look, scale, f32::from(npc.dir) * 45.0)
        } else {
            let kind = data::get().monsters.get(key).context("no such monster")?;
            let model = monster::model(vfs, db, kind)?;
            (model, kind.look, kind.size as f32 / 100.0, 30.0)
        };
        let frames = model.frames(vfs, db, NPC_STANDBY).max(1);
        let mut pose = Pose {
            scale: ROLE_SCALE * scale,
            ..Pose::still(Vec2::ZERO, 0.0, facing, (NPC_STANDBY, 0.0))
        };
        let (mut min, mut max) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for frame in (0..frames).step_by(frames.div_ceil(6) as usize) {
            pose.frame = frame as f32;
            let drawn = &mut Frame::default();
            let hull = draw_model_hull(&mut model, &pose, &mut self.gfx, drawn).1;
            if let Some((least, most)) = hull.bounds() {
                (min, max) = (min.min(least), max.max(most));
            }
        }
        anyhow::ensure!(min.cmple(max).all(), "{name} has no body");
        let side = (max - min).max_element() + 8.0;
        Ok(Figure {
            model,
            pose,
            frames,
            lasts: monster::stand_ms(look, frames),
            middle: (min + max) / 2.0,
            zoom: (Self::BOX / side).min(Self::NEAREST),
        })
    }

    /// The figure `name` at `now` (ms).
    pub fn draw(&mut self, name: &str, now: f64) -> Result<Picture> {
        self.gfx.receive();
        if !self.seen.contains_key(name) {
            let figure = self.figure(name)?;
            self.seen.insert(name.to_owned(), figure);
        }
        let figure = self.seen.get_mut(name).context("figure")?;
        let scale = DPI * figure.zoom;
        let mut frame = Frame::default();
        frame.snap = DPI;
        figure.pose.frame = (now / f64::from(figure.lasts) % f64::from(figure.frames)) as f32;
        let (model, pose, gfx) = (&mut figure.model, &figure.pose, &mut self.gfx);
        let (depth, _) = draw_model_hull(model, pose, gfx, &mut frame);
        let (effects, vfs) = (&mut self.effects, &self.vfs);
        draw_role_effects(model, pose, effects, vfs, gfx, &mut frame, depth, now);
        let side = (Self::BOX * DPI) as u32;
        Ok(Picture {
            frame,
            camera: Camera {
                origin: figure.middle - Self::BOX / figure.zoom / 2.0,
                scale,
            },
            size: (side, side),
        })
    }

    /// Loads a texture that `gfx` asked for.
    pub fn load(&self, path: String) {
        self.gfx.load(&self.vfs, path);
    }
}
