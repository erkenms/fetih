//! Pieces our own interface is drawn with: the client's frames and ornaments, and inside
//! them text and fills in the colours of its art.

use glam::{Vec2, Vec3};
use tq::Vfs;
use tq::tex::Rgba;

use crate::gfx::{Frame, Gfx};
use crate::text::{Font, PX};

/// The brass of the window edges and icon frames (the warm texels of `DialogQuery_Mission1BG`
/// and `MainDialogBG`, 75th and 50th percentile): labels and titles, and rules.
pub const BRASS: [f32; 4] = rgb(198, 176, 98);
pub const BRASS_DARK: [f32; 4] = rgb(156, 139, 93);
/// Values, on the blue as the brass is.
pub const CREAM: [f32; 4] = rgb(236, 226, 196);
/// The windows' blue, darkened, under a box set into a window.
pub const INSET: [f32; 4] = [12.0 / 255.0, 26.0 / 255.0, 36.0 / 255.0, 0.55];
pub const TITLE_PX: f32 = 13.0;

const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// A plain rectangle.
pub fn fill(gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2, color: [f32; 4]) {
    if !gfx.has("white") {
        gfx.upload("white", &Rgba { width: 1, height: 1, pixels: vec![255; 4] });
    }
    f.quad("white", at, size, [0.0, 0.0, 1.0, 1.0], color);
}

/// A rectangle's 1 px outline.
pub fn outline(gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2, color: [f32; 4]) {
    fill(gfx, f, at, Vec2::new(size.x, 1.0), color);
    fill(gfx, f, at + Vec2::new(0.0, size.y - 1.0), Vec2::new(size.x, 1.0), color);
    fill(gfx, f, at, Vec2::new(1.0, size.y), color);
    fill(gfx, f, at + Vec2::new(size.x - 1.0, 0.0), Vec2::new(1.0, size.y), color);
}

/// A box set into a window: darker, in a brass line.
pub fn inset(gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2) {
    fill(gfx, f, at, size, INSET);
    outline(gfx, f, at, size, BRASS_DARK);
}

/// A handle to move something by: a box set in, with brass ridges across it.
pub fn grip(gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2) {
    inset(gfx, f, at, size);
    let ridges = 4;
    let top = at.y + ((size.y - (ridges * 4 - 2) as f32) / 2.0).floor();
    for i in 0..ridges {
        fill(gfx, f, Vec2::new(at.x + 3.0, top + i as f32 * 4.0), Vec2::new(size.x - 6.0, 2.0), BRASS_DARK);
    }
}

/// `label` left at `at` in brass, `value` in cream ending at `right`.
#[allow(clippy::too_many_arguments)]
pub fn line(gfx: &mut Gfx, f: &mut Frame, font: &Font, at: Vec2, right: f32, label: &str, value: &str, dpi: f32) {
    font.draw(gfx, f, label, at, PX, BRASS, dpi);
    let x = (right - font.width(value, PX)).max(at.x + font.width(label, PX) + 4.0);
    font.draw(gfx, f, value, Vec2::new(x, at.y), PX, CREAM, dpi);
}

/// A window's title plate with its picture's words taken out: the rows of the plate between
/// `x` (texels of the picture) in the colour of their clean ends, `ends` texels each side.
pub struct Plate {
    strip: Rgba,
    /// Where the strip goes in the picture, and its size.
    at: Vec2,
    size: Vec2,
}

impl Plate {
    pub fn new(picture: &Rgba, x: (u32, u32), y: (u32, u32), ends: u32) -> Self {
        let mut pixels = Vec::new();
        for row in y.0..y.1 {
            let texels: Vec<[u8; 4]> = (x.0..x.0 + ends)
                .chain(x.1 - ends..x.1)
                .map(|col| {
                    let i = ((row * picture.width + col) * 4) as usize;
                    [picture.pixels[i], picture.pixels[i + 1], picture.pixels[i + 2], picture.pixels[i + 3]]
                })
                .collect();
            pixels.extend(median(texels));
        }
        let strip = Rgba { width: 1, height: y.1 - y.0, pixels };
        Self { strip, at: Vec2::new((x.0 + ends) as f32, y.0 as f32), size: Vec2::new((x.1 - x.0 - 2 * ends) as f32, (y.1 - y.0) as f32) }
    }

    /// Covers the words of the picture drawn at `window` and writes `title` there.
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, font: &Font, window: Vec2, title: &str, dpi: f32) {
        let key = format!("plate {} {}", self.at.x, self.at.y);
        if !gfx.has(&key) {
            gfx.upload(&key, &self.strip);
        }
        let at = window + self.at;
        f.quad(&key, at, self.size, [0.5, 0.0, 0.5, 1.0], [1.0; 4]);
        let w = font.width(title, TITLE_PX);
        let pos = at + Vec2::new(((self.size.x - w) / 2.0).round(), ((self.size.y - TITLE_PX) / 2.0).round() - 1.0);
        font.draw(gfx, f, title, pos, TITLE_PX, BRASS, dpi);
    }
}

fn median(mut v: Vec<[u8; 4]>) -> [u8; 4] {
    let mut out = [0; 4];
    for (c, o) in out.iter_mut().enumerate() {
        v.sort_by_key(|p| p[c]);
        *o = v[v.len() / 2][c];
    }
    out
}

/// The chat channel buttons (46 × 22) share one frame and ground under different words.
const PILLS: [&str; 7] = ["TalkBtnB", "TalkBtnD", "TalkBtnF", "TalkBtnG", "TalkBtnH", "TalkBtnM", "TalkBtnS"];
const PILL: (u32, u32) = (46, 22);
/// The ends kept whole; the words come up to them.
const CAP: u32 = 6;
/// The near black of a pressed button's words.
const LABEL_DOWN: [f32; 4] = rgb(6, 40, 44);

/// A button a label sizes: the ends of the channel buttons, and between them each row in the
/// colour their words leave of it, up and pressed, each `2 * CAP + 1` wide.
pub struct Pill {
    up: Rgba,
    down: Rgba,
}

impl Pill {
    pub fn new(vfs: &Vfs) -> Option<Self> {
        let read = |name: String| {
            let t = tq::tex::decode(&vfs.read(&format!("data/main/{name}.dds"))?).ok()?;
            (t.width >= PILL.0 && t.height >= PILL.1).then_some(t)
        };
        let ups: Vec<Rgba> = PILLS.iter().filter_map(|n| read(n.to_string())).collect();
        let downs: Vec<Rgba> = PILLS.iter().filter_map(|n| read(format!("{n}Click"))).collect();
        if ups.is_empty() || downs.is_empty() {
            return None;
        }
        let up = blank(&ups, |p| p[0] > 110 && p[0] as i32 > p[2] as i32 + 20);
        let down = blank(&downs, |p| (p[0] as u32 + p[1] as u32 + p[2] as u32) < 210);
        Some(Self { up, down })
    }

    /// How wide a button for `label` needs to be.
    pub fn width(font: &Font, label: &str) -> f32 {
        (font.width(label, TITLE_PX) + 2.0 * CAP as f32).ceil()
    }

    /// Draws the button at `at`, at least `min` wide, and gives its size.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, font: &Font, at: Vec2, min: f32, label: &str, down: bool, dpi: f32) -> Vec2 {
        let key = if down { "pill down" } else { "pill up" };
        if !gfx.has(key) {
            gfx.upload(key, if down { &self.down } else { &self.up });
        }
        let text = font.width(label, TITLE_PX);
        let size = Vec2::new(Self::width(font, label).max(min), PILL.1 as f32);
        let (cap, w) = (CAP as f32, (2 * CAP + 1) as f32);
        let mid = (cap + 0.5) / w;
        f.quad(key, at, Vec2::new(cap, size.y), [0.0, 0.0, cap / w, 1.0], [1.0; 4]);
        f.quad(key, at + Vec2::new(cap, 0.0), Vec2::new(size.x - 2.0 * cap, size.y), [mid, 0.0, mid, 1.0], [1.0; 4]);
        f.quad(key, at + Vec2::new(size.x - cap, 0.0), Vec2::new(cap, size.y), [(cap + 1.0) / w, 0.0, 1.0, 1.0], [1.0; 4]);
        let pos = at + Vec2::new(((size.x - text) / 2.0).round(), ((size.y - TITLE_PX) / 2.0).round() - 1.0);
        font.draw(gfx, f, label, pos, TITLE_PX, if down { LABEL_DOWN } else { BRASS }, dpi);
        size
    }
}

/// The pills' ends, texel by texel the median of them all; each middle row the median of what
/// `word` doesn't take, or the texel beside a word.
fn blank(pills: &[Rgba], word: impl Fn(&[u8]) -> bool) -> Rgba {
    let (w, h) = PILL;
    let px = |p: &Rgba, x: u32, y: u32| {
        let i = ((y * p.width + x) * 4) as usize;
        [p.pixels[i], p.pixels[i + 1], p.pixels[i + 2], p.pixels[i + 3]]
    };
    let inside = |x: u32, y: u32| (4..w - 4).contains(&x) && (4..h - 4).contains(&y);
    let covered = |p: &Rgba, x: u32, y: u32| {
        inside(x, y)
            && (-1..=1).any(|dy: i32| {
                (-1..=1).any(|dx: i32| {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    inside(nx as u32, ny as u32) && word(&px(p, nx as u32, ny as u32))
                })
            })
    };
    let out_w = 2 * CAP + 1;
    let mut pixels = Vec::with_capacity((out_w * h * 4) as usize);
    for y in 0..h {
        let row: Vec<[u8; 4]> = pills
            .iter()
            .flat_map(|p| (CAP..w - CAP).filter(|&x| !covered(p, x, y)).map(move |x| px(p, x, y)))
            .collect();
        let middle = if row.is_empty() { median(pills.iter().map(|p| px(p, CAP, y)).collect()) } else { median(row) };
        for x in 0..out_w {
            let texel = match x {
                x if x < CAP => median(pills.iter().map(|p| px(p, x, y)).collect()),
                x if x == CAP => middle,
                x => median(pills.iter().map(|p| px(p, w - out_w + x, y)).collect()),
            };
            pixels.extend(texel);
        }
    }
    Rgba { width: out_w, height: h, pixels }
}

/// The orb in the bar picture's corner (`MainDialogBG`, its left edge cut by the screen): the
/// brass ring and its scrollwork, the top layer, over the bar's strips and slots. From (47, 67)
/// out: the glass, a thin gold rim to 38.5 px, a dark band, and the brass, 42 to 46 px out
/// (the ring isn't round), found along each degree's ray as the first texel of warm, lit brass
/// past the rim and evened over 25°, which steps over the gem's dark seat. The globe goes under
/// the brass. Left of x 85 all is ring and scrollwork. Right of it the scrollwork is the warm
/// texels and their dark outlines, within 51 px of the centre and left of the slots (x 97), and
/// a curl over the first slot's corner below row 95, to x 107.
const ORB_FRAME: (u32, u32) = (107, 112);
pub const ORB_SIZE: Vec2 = Vec2::new(ORB_FRAME.0 as f32, ORB_FRAME.1 as f32);
const ORB_CENTRE: Vec2 = Vec2::new(47.0, 67.0);
const ORB_RIM: f32 = 39.5;
const ORB_BRASS_MAX: f32 = 46.0;
const ORB_EVEN: i32 = 12;
const ORB_GLOBE: f32 = 47.0;
const ORB_SPLIT: u32 = 85;
const ORB_SCROLLS: f32 = 51.0;
const ORB_SLOTS: u32 = 97;
const ORB_CURL_FROM: u32 = 95;
/// Texels a pixel of the drawn globe, for sharp edges on a dense screen.
const ORB_DENSITY: f32 = 2.0;

/// Glass globes of life and mana in the bar's orb ring: a liquid lit from the upper left that
/// sinks as it empties, dark glass over it, and the ring on top.
pub struct Orbs {
    frame: Rgba,
    life: Rgba,
    mana: Rgba,
    empty: Rgba,
    glass: Rgba,
}

impl Orbs {
    /// From the bar's picture.
    pub fn new(bar: &Rgba) -> Self {
        let (w, h) = ORB_FRAME;
        let px = |x: u32, y: u32| {
            let i = ((y * bar.width + x) * 4) as usize;
            [bar.pixels[i], bar.pixels[i + 1], bar.pixels[i + 2], bar.pixels[i + 3]]
        };
        let warm = |x: u32, y: u32| {
            let p = px(x, y);
            p[0] > 50 && p[0] as i32 > p[2] as i32 + 15
        };
        let brass = |x: f32, y: f32| {
            let (x, y) = (x.floor(), y.floor());
            if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
                return false;
            }
            let p = px(x as u32, y as u32);
            p[0] as i32 > p[2] as i32 + 8 && p[0] as u32 + p[1] as u32 + p[2] as u32 > 180
        };
        let rays: Vec<f32> = (0..360)
            .map(|deg| {
                let dir = Vec2::from_angle((deg as f32).to_radians());
                let mut d = ORB_RIM;
                while d < ORB_BRASS_MAX {
                    let p = ORB_CENTRE + dir * d;
                    if brass(p.x, p.y) && brass(p.x + dir.x * 0.5, p.y + dir.y * 0.5) {
                        return d;
                    }
                    d += 0.25;
                }
                ORB_BRASS_MAX
            })
            .collect();
        let edge: Vec<f32> = (0..360)
            .map(|deg: i32| {
                let mut near: Vec<f32> = (-ORB_EVEN..=ORB_EVEN).map(|k| rays[(deg + k).rem_euclid(360) as usize]).collect();
                near.sort_by(f32::total_cmp);
                near[near.len() / 2]
            })
            .collect();
        let mut frame = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let off = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - ORB_CENTRE;
                let d = off.length();
                let deg = (off.y.atan2(off.x).to_degrees().round() as i32).rem_euclid(360) as usize;
                let p = px(x, y);
                let outline = (p[0] as u32 + p[1] as u32 + p[2] as u32) < 135
                    && (x.saturating_sub(1)..=x + 1).any(|nx| (y.saturating_sub(1)..=y + 1).any(|ny| ny < h && warm(nx, ny)));
                let scrollwork = (warm(x, y) || outline)
                    && ((d <= ORB_SCROLLS && x < ORB_SLOTS) || y >= ORB_CURL_FROM);
                let keep = d >= edge[deg] && (x < ORB_SPLIT || scrollwork);
                frame.extend(if keep { p } else { [0; 4] });
            }
        }
        let frame = Rgba { width: w, height: h, pixels: frame };
        Self {
            frame,
            life: globe(|n| liquid([0.6, 0.025, 0.02], n)),
            mana: globe(|n| liquid([0.04, 0.1, 0.7], n)),
            empty: globe(|n| {
                let lit = 0.55 + 0.45 * n.dot(LIGHT).max(0.0);
                [0.02 * lit, 0.018 * lit, 0.024 * lit, 1.0]
            }),
            glass: globe(|n| {
                // A crisp window of light up and to the left, a broad sheen, a crescent thrown back
                // at the lower right, and the edge falling into shadow.
                let spot = (-((n.x + 0.33).powi(2) / 0.018 + (n.y + 0.5).powi(2) / 0.006)).exp();
                let sheen = n.dot(LIGHT.normalize()).max(0.0).powi(16) * 0.15;
                let edge = 1.0 - n.z;
                let back = (edge.powi(3) * (n.x * 0.4 + n.y * 0.9).max(0.0)).min(1.0) * 0.5;
                let light = (spot * 0.9 + sheen + back).min(1.0);
                let shade = edge.powf(2.5) * 0.6;
                let a = (light + shade * (1.0 - light)).min(1.0);
                let c = if a > 0.0 { light / a } else { 0.0 };
                [c, c, c, a]
            }),
        }
    }

    /// Draws the orb whose picture would start at `at`, full by `ratio`, its ring mirrored for
    /// the right corner.
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, ratio: f32, mana: bool, mirrored: bool) {
        for (key, img) in [("orb frame", &self.frame), ("orb life", &self.life), ("orb mana", &self.mana), ("orb empty", &self.empty), ("orb glass", &self.glass)] {
            if !gfx.has(key) {
                gfx.upload(key, img);
            }
        }
        let centre = if mirrored { Vec2::new(ORB_FRAME.0 as f32 - ORB_CENTRE.x, ORB_CENTRE.y) } else { ORB_CENTRE };
        let r = ORB_GLOBE;
        let top = at + centre - Vec2::splat(r);
        let size = Vec2::splat(2.0 * r);
        let level = (size.y * (1.0 - ratio.clamp(0.0, 1.0))).round();
        let white = [1.0; 4];
        if level > 0.0 {
            f.quad("orb empty", top, Vec2::new(size.x, level), [0.0, 0.0, 1.0, level / size.y], white);
        }
        if level < size.y {
            let liquid = if mana { "orb mana" } else { "orb life" };
            f.quad(liquid, top + Vec2::new(0.0, level), Vec2::new(size.x, size.y - level), [0.0, level / size.y, 1.0, 1.0], white);
            // The surface: a lighter line across the globe where the liquid stands.
            let y = level - r;
            if level > 1.0 && y.abs() < r - 1.0 {
                let half = (r * r - y * y).sqrt() - 1.0;
                let glint = if mana { [0.45, 0.6, 1.0, 0.55] } else { [1.0, 0.45, 0.35, 0.55] };
                fill(gfx, f, top + Vec2::new(r - half, level), Vec2::new(2.0 * half, 1.0), glint);
            }
        }
        f.quad("orb glass", top, size, [0.0, 0.0, 1.0, 1.0], white);
        let uv = if mirrored { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] };
        f.quad("orb frame", at, Vec2::new(ORB_FRAME.0 as f32, ORB_FRAME.1 as f32), uv, white);
    }
}

const LIGHT: Vec3 = Vec3::new(-0.5, -0.6, 0.62);

/// A liquid of `color` lit at the globe's normal `n`: dark at the edge, light thrown up
/// through it from below, slow swirls through it.
fn liquid(color: [f32; 3], n: Vec3) -> [f32; 4] {
    let lit = 0.2 + 0.85 * n.dot(LIGHT.normalize()).max(0.0).powf(1.5);
    let depth = 1.0 - 0.8 * (1.0 - n.z).powf(1.2);
    let below = (n.y - 0.35).max(0.0) * (1.0 - n.z) * 1.6;
    let swirl = 0.72
        + 0.16 * (n.x * 9.0 + n.y * 4.0 + (n.y * 6.0).sin()).sin()
        + 0.1 * (n.y * 11.0 - n.x * 5.0 + (n.x * 7.0).cos()).sin();
    let k = lit * depth * swirl + below;
    [color[0] * k, color[1] * k, color[2] * k, 1.0]
}

/// A disc as big as the globe, each texel `paint` at the globe's normal
/// there, its edge smoothed over one texel.
fn globe(paint: impl Fn(Vec3) -> [f32; 4]) -> Rgba {
    let r = ORB_GLOBE * ORB_DENSITY;
    let side = (2.0 * r).ceil() as u32;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let p = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - Vec2::splat(r)) / r;
            let d = p.length();
            let cover = ((1.0 - d) * r).clamp(0.0, 1.0);
            let n = Vec3::new(p.x, p.y, (1.0 - d.min(1.0).powi(2)).sqrt());
            let c = paint(n);
            let byte = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
            pixels.extend([byte(c[0]), byte(c[1]), byte(c[2]), (c[3] * cover * 255.0).round() as u8]);
        }
    }
    Rgba { width: side, height: side, pixels }
}
