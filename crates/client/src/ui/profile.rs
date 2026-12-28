//! A hero's equipment page, for the website: `crates/sheet` draws it in the visitor's browser.
use super::*;
use crate::{Camera, EffectDb, Model, sheet_figure};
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
}

/// Pixels to one of the page's, sharp on 2x screens.
pub const DPI: f32 = 2.0;

impl Page {
    /// Of the hero `ch`.
    pub fn new(vfs: Arc<Vfs>, gfx: Gfx, ch: &net::Character) -> Result<Self> {
        let mut ui = Ui::new(&vfs)?;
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
        })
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
            ui.draw_sheet(&mut Pen::new(gfx, f, DPI), &page.hero, &page.stats);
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
            .collect()
    }

    /// What the game tells of an item.
    pub fn tip(&mut self, tip: &Tip) -> Picture {
        self.picture(|page, f| {
            let Some((item, stack)) = page.item(tip.at) else {
                return (Vec2::ZERO, Vec2::ZERO);
            };
            let pen = &mut Pen::new(&mut page.gfx, f, DPI);
            page.ui.item_tip(pen, &page.hero, item, stack, None)
        })
    }

    /// Loads a texture that `gfx` asked for.
    pub fn load(&self, path: String) {
        self.gfx.load(&self.vfs, path);
    }
}
