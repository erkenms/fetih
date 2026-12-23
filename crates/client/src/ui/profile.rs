//! Offscreen equipment page with one transparent overlay per occupied slot.
use super::*;
use crate::{Camera, EffectDb, Model, gfx, sheet_figure};
use base64::{Engine, engine::general_purpose::STANDARD};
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
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let encoder =
        PngEncoder::new_with_quality(&mut buf, CompressionType::Default, FilterType::Adaptive);
    img.write_with_encoder(encoder)?;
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
    /// The page without its figure.
    pub image: Vec<u8>,
    pub figure: Figure,
    pub tips: Vec<Tip>,
}

/// The figure that moves on the page, for the browser to draw.
pub struct Figure {
    /// Where on the page it moves.
    pub rect: [f32; 4],
    /// That part of the page with the figure standing on it.
    pub image: Vec<u8>,
    /// Its triangles in each frame, as `web/figure.js` reads them.
    pub json: String,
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

/// Where on the page a figure moves, with the longest weapons and their glow: from where, and
/// how big.
const MOVES: [Vec2; 2] = [Vec2::ZERO, Vec2::new(300., 420.)];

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
        let (from, area) = (origin + MOVES[0], MOVES[1]);
        let mut page = |figure: bool| {
            capture(gfx, |gfx, f| {
                ui.hot.clear();
                ui.load_meshes(gfx, (vfs, db));
                ui.draw_sheet(&mut Pen::new(gfx, f, DPI), &hero, &stats);
                if !figure {
                    return (origin, size);
                }
                if let Some((feet, _)) = ui.figure() {
                    sheet_figure(&mut model, vfs, db, effects, gfx, f, feet, 0.);
                }
                (from, area)
            })
        };
        let (still, image) = (png(page(true)?)?, png(page(false)?)?);
        let (feet, _) = ui.figure().context("figure")?;
        // Triangles cut smaller are nine times the numbers to send.
        let look = *gfx.look();
        gfx.set_look(gfx::Graphics {
            smoothing: 0,
            ..look
        });
        let json = moves(
            vfs,
            model.frames(vfs, db, crate::SHEET_ACTION).max(1),
            |i| {
                let mut f = Frame::default();
                let now = f64::from(i) * f64::from(crate::SHEET_FRAME_MS);
                sheet_figure(&mut model, vfs, db, effects, gfx, &mut f, feet, now);
                f
            },
            from,
            gfx::ground_depth(feet, 0.),
        )?;
        gfx.set_look(look);
        let figure = Figure {
            rect: [MOVES[0].x, MOVES[0].y, area.x, area.y],
            image: still,
            json,
        };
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
            figure,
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
        // A processor that draws takes long: only once all is there.
        if gfx.loading() == 0 {
            let mut img = gfx.screenshot((w, h), &[(&camera, &frame)])?;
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
            start.elapsed() < Duration::from_secs(30),
            "sheet textures timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The figure's `frames` as JSON. What frames share is said once: a mesh has the corners' places
/// on the texture and its triangles, a frame where they are and their colours, each list being
/// all of x, then of y, and so on, a number as its step from the one before.
fn moves(
    vfs: &Vfs,
    frames: u32,
    mut draw: impl FnMut(u32) -> Frame,
    from: Vec2,
    depth: f32,
) -> Result<String> {
    fn place(all: &mut Vec<String>, new: String) -> usize {
        all.iter().position(|old| *old == new).unwrap_or_else(|| {
            all.push(new);
            all.len() - 1
        })
    }
    fn list(numbers: impl Iterator<Item = i32>) -> String {
        let mut last = 0;
        let steps = numbers.map(|n| (n - std::mem::replace(&mut last, n)).to_string());
        format!("[{}]", steps.collect::<Vec<_>>().join(","))
    }
    let (mut textures, mut meshes, mut shown) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..frames {
        let frame = draw(i);
        let mut solids = Vec::new();
        for s in frame.solids(from, depth) {
            let v = &s.vertices;
            let all = |of: fn(&gfx::Vertex) -> &[f32], scale: f32| {
                let n = v.first().map_or(0, |v| of(v).len());
                list((0..n).flat_map(|k| v.iter().map(move |v| (of(v)[k] * scale).round() as i32)))
            };
            let mesh = format!(
                r#"{{"uv":{},"tris":{}}}"#,
                all(|v| &v.uv, 4096.),
                list(s.tris.iter().map(|&i| i as i32))
            );
            solids.push(format!(
                r#"{{"kind":"{}","clamp":{},"texture":{},"mesh":{},"at":{},"color":{}}}"#,
                s.kind,
                s.clamp,
                place(&mut textures, s.texture.to_owned()),
                place(&mut meshes, mesh),
                all(|v| &v.pos, 32.),
                all(|v| &v.color, 256.),
            ));
        }
        shown.push(format!("[{}]", solids.join(",")));
    }
    let textures = textures.iter().map(|path| texture(vfs, path));
    Ok(format!(
        r#"{{"ms":{},"textures":[{}],"meshes":[{}],"frames":[{}]}}"#,
        crate::SHEET_FRAME_MS,
        textures.collect::<Result<Vec<_>>>()?.join(","),
        meshes.join(","),
        shown.join(",")
    ))
}

/// A texture as a string a browser opens as a picture.
fn texture(vfs: &Vfs, path: &str) -> Result<String> {
    let copy = vfs.hd(path).filter(|copy| copy.border == 0);
    let (w, h, pixels) = match copy.and_then(|copy| copy.unpacked(0)) {
        Some(whole) => whole,
        None => {
            let img = vfs.picture(path).with_context(|| path.to_owned())?;
            (img.width, img.height, img.pixels)
        }
    };
    let solid = pixels.as_chunks::<4>().0.iter().all(|p| p[3] > 250);
    let img = image::RgbaImage::from_raw(w, h, pixels).context("texture size")?;
    let mut buf = Vec::new();
    let kind = if solid {
        let img = image::DynamicImage::from(img).into_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90).encode_image(&img)?;
        "jpeg"
    } else {
        buf = png(img)?;
        "png"
    };
    Ok(format!(
        r#""data:image/{kind};base64,{}""#,
        STANDARD.encode(buf)
    ))
}
