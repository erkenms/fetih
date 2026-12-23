//! Offscreen equipment page with one transparent overlay per occupied slot.
use super::*;
use crate::{Camera, EffectDb, Model, gfx, sheet_figure};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) fn face(body: u32, face: u16) -> String {
    format!(
        "data/playerface/{}.dds",
        rules::hero::Look::resolved_face(body, face)
    )
}

/// The picture of face `id`, if there is one.
pub fn portrait(id: u16) -> Result<Option<Vec<u8>>> {
    let vfs = Vfs::pack(&tq::pack_dir())?;
    let path = face(0, id);
    if !vfs.exists(&path) {
        return Ok(None);
    }
    let img = vfs.picture(&path).context(path)?;
    let img = image::RgbaImage::from_raw(img.width, img.height, img.pixels);
    png(img.context("portrait size")?).map(Some)
}

fn png(img: image::RgbaImage) -> Result<Vec<u8>> {
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png)?;
    Ok(buf.into_inner())
}

#[derive(PartialEq, Eq)]
pub struct Character {
    pub profession: u8,
    pub body: u32,
    pub hair: u32,
    pub level: u32,
    pub subclasses: net::Subclasses,
    pub worn: Vec<Option<net::Stack>>,
    pub alt: Vec<Option<net::Stack>>,
    pub alt_on: bool,
}

pub struct Sheet {
    pub size: [u32; 2],
    pub image: Vec<u8>,
    pub tips: Vec<Tip>,
}

pub struct Tip {
    pub name: &'static str,
    pub rect: [f32; 4],
    pub size: [u32; 2],
    pub image: Vec<u8>,
}

pub struct Renderer {
    vfs: Arc<Vfs>,
    db: RoleDb,
    effects: EffectDb,
    gfx: Gfx,
    ui: Ui,
}

// Pages show images at half their pixel size, sharp on 2x screens.
const DPI: f32 = 2.0;

/// Where on the page a figure moves, with the longest weapons: from where, and how big.
const MOVES: [Vec2; 2] = [Vec2::new(0., 70.), Vec2::new(240., 310.)];

impl Renderer {
    pub fn new() -> Result<Self> {
        let vfs = Arc::new(Vfs::pack(&tq::pack_dir())?);
        let adapter =
            pollster::block_on(wgpu::Instance::default().request_adapter(&Default::default()))
                .context("no GPU")?;
        let (device, queue) = gfx::device(&adapter)?;
        let mut ui = Ui::new(&vfs)?;
        ui.sheet = Some(Page::Equipment);
        // Nothing closes on a page.
        ui.controls
            .retain(|key, _| !matches!(key.as_str(), "131-1027" | "451-1180"));
        ui.screen = Vec2::new(1024., 768.);
        ui.scale = DPI;
        ui.mouse = Vec2::splat(-100.);
        Ok(Self {
            ui,
            db: RoleDb::load(&vfs)?,
            effects: EffectDb::load(&vfs)?,
            gfx: Gfx::new(device, queue, vfs.clone()),
            vfs,
        })
    }

    pub fn render(&mut self, ch: &Character) -> Result<Sheet> {
        let Self {
            ui,
            gfx,
            db,
            effects,
            vfs,
        } = self;
        let mut hero = Hero::unplaced(Profession(ch.profession), ch.level);
        hero.subclasses = ch.subclasses.clone();
        ui.know_hero(hero.level, false, &hero.subclasses);
        ui.inv = Inventory::from_stacks(&[], &ch.worn, &ch.alt, ch.alt_on);
        let stats = hero.stats(ui.worn_items());
        let mut model = Model::load(vfs, db, &rules::hero::look(&ui.inv, ch.body, ch.hair))?;
        let origin = ui.at("0-131").context("equipment page")?;
        let end = ui.at("0-451").context("attributes")? + ui.size("0-451");
        let size = ui.size("0-131").max(end - origin);
        let frames = model.frames(vfs, db, crate::SHEET_ACTION).max(1);
        let (from, area) = (origin + MOVES[0], MOVES[1]);
        let at = (MOVES[0] * DPI).as_uvec2();
        let image = animation(frames, at, |now| {
            ui.clock = now;
            capture(gfx, |gfx, f| {
                ui.hot.clear();
                ui.load_meshes(gfx, (vfs, db));
                ui.draw_sheet(&mut Pen::new(gfx, f, DPI), &hero, &stats);
                if let Some((feet, _)) = ui.figure() {
                    sheet_figure(&mut model, vfs, db, effects, gfx, f, feet, now);
                }
                if now == 0. {
                    (origin, size)
                } else {
                    (from, area)
                }
            })
        })?;
        let mut tips = Vec::new();
        for (key, at, area, _) in &ui.hot {
            if !key.starts_with("gear ") {
                continue;
            }
            let Some((item, stack)) = ui
                .spot_at(*at + *area / 2.)
                .and_then(|s| ui.inv.get(s))
                .and_then(|s| Some((data::get().item(s.id)?, s)))
            else {
                continue;
            };
            let tip = capture(gfx, |gfx, f| {
                ui.item_tip(&mut Pen::new(gfx, f, DPI), &hero, item, stack, None)
            })?;
            let pos = *at - origin;
            tips.push(Tip {
                name: &item.name,
                rect: [pos.x, pos.y, area.x, area.y],
                size: [
                    (tip.width() as f32 / DPI) as u32,
                    (tip.height() as f32 / DPI) as u32,
                ],
                image: png(tip)?,
            });
        }
        Ok(Sheet {
            size: size.as_uvec2().to_array(),
            image,
            tips,
        })
    }
}

fn capture(
    gfx: &mut Gfx,
    mut draw: impl FnMut(&mut Gfx, &mut Frame) -> (Vec2, Vec2),
) -> Result<image::RgbaImage> {
    let mut frame = Frame::default();
    let start = Instant::now();
    loop {
        gfx.receive();
        frame.clear();
        frame.snap = DPI;
        let (origin, size) = draw(gfx, &mut frame);
        let camera = Camera { origin, scale: DPI };
        let [w, h] = (size * DPI).as_uvec2().to_array();
        let mut img = gfx.screenshot((w, h), &[(&camera, &frame)])?;
        if gfx.loading() == 0 {
            // The GPU blends in linear light. PNG expects straight alpha.
            for p in img.pixels_mut() {
                let a = p[3];
                if a != 0 && a != 255 {
                    for c in &mut p.0[..3] {
                        let s = *c as f32 / 255.;
                        let l = if s <= 0.04045 {
                            s / 12.92
                        } else {
                            ((s + 0.055) / 1.055).powf(2.4)
                        };
                        let l = l * 255. / a as f32;
                        *c = (255.
                            * if l <= 0.0031308 {
                                12.92 * l
                            } else {
                                1.055 * l.powf(1. / 2.4) - 0.055
                            })
                        .round() as u8;
                    }
                }
            }
            return Ok(img);
        }
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(5),
            "sheet textures timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

// APNG replaces only the changing rectangle, keeping text and borders in the first frame. The
// other frames are drawn only from `at` on.
fn animation(
    frames: u32,
    at: glam::UVec2,
    mut draw: impl FnMut(f64) -> Result<image::RgbaImage>,
) -> Result<Vec<u8>> {
    let mut prev = draw(0.)?;
    let (w, h) = prev.dimensions();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    encoder.set_animated(frames, 0)?;
    encoder.set_frame_delay(crate::SHEET_FRAME_MS, 1000)?;
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&prev)?;
    for i in 1..frames {
        let next = draw(f64::from(i) * f64::from(crate::SHEET_FRAME_MS))?;
        let (w, h) = next.dimensions();
        if i == 1 {
            prev = image::imageops::crop_imm(&prev, at.x, at.y, w, h).to_image();
        }
        let (mut x, mut y, mut right, mut bottom) = (w - 1, h - 1, 0, 0);
        for (a, b, p) in next.enumerate_pixels() {
            if p != prev.get_pixel(a, b) {
                x = x.min(a);
                y = y.min(b);
                right = right.max(a);
                bottom = b;
            }
        }
        let width = right.saturating_sub(x) + 1;
        let height = bottom.saturating_sub(y) + 1;
        writer.reset_frame_position()?;
        writer.set_frame_dimension(width, height)?;
        writer.set_frame_position(at.x + x, at.y + y)?;
        writer
            .write_image_data(&image::imageops::crop_imm(&next, x, y, width, height).to_image())?;
        prev = next;
    }
    writer.finish()?;
    Ok(out)
}
