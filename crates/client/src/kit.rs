//! Pieces our own interface is drawn with: the client's frames and ornaments, and inside
//! them text and fills in the colours of its art.

use glam::Vec2;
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
