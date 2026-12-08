//! Pieces our own interface is drawn with, made from the client's art so they look like it.

use glam::Vec2;
use tq::Vfs;
use tq::tex::Rgba;

use crate::gfx::{Frame, Gfx};
use crate::text::Font;

/// The chat channel buttons (46 × 22) share one frame and ground under different words.
const PILLS: [&str; 7] = ["TalkBtnB", "TalkBtnD", "TalkBtnF", "TalkBtnG", "TalkBtnH", "TalkBtnM", "TalkBtnS"];
const PILL: (u32, u32) = (46, 22);
/// The ends kept whole; the words come up to them.
const CAP: u32 = 6;
/// The words' beige, and the near black they turn pressed.
const LABEL: [f32; 4] = [226.0 / 255.0, 206.0 / 255.0, 160.0 / 255.0, 1.0];
const LABEL_DOWN: [f32; 4] = [6.0 / 255.0, 40.0 / 255.0, 44.0 / 255.0, 1.0];
const LABEL_PX: f32 = 12.0;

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
        (font.width(label, LABEL_PX) + 2.0 * CAP as f32).ceil()
    }

    /// Draws the button at `at`, at least `min` wide, and gives its size.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, font: &Font, at: Vec2, min: f32, label: &str, down: bool, dpi: f32) -> Vec2 {
        let key = if down { "pill down" } else { "pill up" };
        if !gfx.has(key) {
            gfx.upload(key, if down { &self.down } else { &self.up });
        }
        let text = font.width(label, LABEL_PX);
        let size = Vec2::new(Self::width(font, label).max(min), PILL.1 as f32);
        let (cap, w) = (CAP as f32, (2 * CAP + 1) as f32);
        let mid = (cap + 0.5) / w;
        f.quad(key, at, Vec2::new(cap, size.y), [0.0, 0.0, cap / w, 1.0], [1.0; 4]);
        f.quad(key, at + Vec2::new(cap, 0.0), Vec2::new(size.x - 2.0 * cap, size.y), [mid, 0.0, mid, 1.0], [1.0; 4]);
        f.quad(key, at + Vec2::new(size.x - cap, 0.0), Vec2::new(cap, size.y), [(cap + 1.0) / w, 0.0, 1.0, 1.0], [1.0; 4]);
        let pos = at + Vec2::new(((size.x - text) / 2.0).round(), ((size.y - LABEL_PX) / 2.0).round() - 1.0);
        font.draw(gfx, f, label, pos, LABEL_PX, if down { LABEL_DOWN } else { LABEL }, dpi);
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
    let median = |mut v: Vec<[u8; 4]>| {
        let mut out = [0; 4];
        for (c, o) in out.iter_mut().enumerate() {
            v.sort_by_key(|p| p[c]);
            *o = v[v.len() / 2][c];
        }
        out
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
