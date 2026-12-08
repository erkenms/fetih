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
/// The top of a menu button's well, (26, 43, 69) on screen: a fill's colour is linear, the
/// screen sRGB.
pub const WELL: [f32; 4] = [0.0103, 0.0242, 0.0595, 1.0];
/// Behind a key's letter on a slot, (10, 18, 28) on screen.
pub const KEY_CAP: [f32; 4] = [0.003, 0.006, 0.0116, 0.9];
/// The windows' blue, darkened, under a box set into a window.
pub const INSET: [f32; 4] = [12.0 / 255.0, 26.0 / 255.0, 36.0 / 255.0, 0.55];
pub const TITLE_PX: f32 = 13.0;

const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// The middle of where a picture shows (alpha over 8), if it shows anywhere.
pub fn middle(picture: &Rgba) -> Option<Vec2> {
    let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
    for (i, texel) in picture.pixels.chunks(4).enumerate() {
        if texel[3] > 8 {
            let p = Vec2::new((i as u32 % picture.width) as f32, (i as u32 / picture.width) as f32);
            (lo, hi) = (lo.min(p), hi.max(p + 1.0));
        }
    }
    (lo.x <= hi.x).then(|| (lo + hi) / 2.0)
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

/// A menu button's frame (51 × 49) at `w` wide, its picture taken out of the well.
pub fn well(button: &Rgba, w: u32) -> Rgba {
    let h = 49u32;
    let px = |x: u32, y: u32| {
        let i = ((y * button.width + x) * 4) as usize;
        [button.pixels[i], button.pixels[i + 1], button.pixels[i + 2], button.pixels[i + 3]]
    };
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let t = y as f32 / (h - 1) as f32;
        let navy = [
            (26.0 - 8.0 * t).round() as u8,
            (43.0 - 11.0 * t).round() as u8,
            (69.0 - 15.0 * t).round() as u8,
            255,
        ];
        for x in 0..w {
            let mut c = if x < 5 {
                px(x, y)
            } else if x >= w - 5 {
                px(51 - (w - x), y)
            } else if !(5..h - 5).contains(&y) {
                px(7, y)
            } else {
                navy
            };
            if (5..w - 5).contains(&x) && (5..h - 5).contains(&y) {
                c = if x == 5 || y == 5 { [16, 29, 48, 255] } else { navy };
            }
            pixels.extend(c);
        }
    }
    Rgba { width: w, height: h, pixels }
}

/// A drag tab from a menu button's own frame, with a move icon.
pub struct Grip {
    img: Rgba,
}

impl Grip {
    /// Overlaps the first button's 1 px outer edge.
    pub const WIDTH: u32 = 27;
    pub const STEP: f32 = 26.0;

    pub fn new(button: &Rgba) -> Self {
        let Rgba { width: w, height: h, mut pixels } = well(button, Self::WIDTH);
        // Centred in the 17 px well (x 5..=21), with a 1 px shadow.
        const ICON: [&[u8; 15]; 15] = [
            b".......X.......",
            b"......XXX......",
            b".....XXXXX.....",
            b".......X.......",
            b".......X.......",
            b"..X....X....X..",
            b".XX....X....XX.",
            b"XXXXXXXXXXXXXXX",
            b".XX....X....XX.",
            b"..X....X....X..",
            b".......X.......",
            b".......X.......",
            b".....XXXXX.....",
            b"......XXX......",
            b".......X.......",
        ];
        let (ox, oy) = (6u32, (h - 15) / 2);
        let put = |buf: &mut [u8], x: u32, y: u32, c: [u8; 4]| {
            let i = ((y * w + x) * 4) as usize;
            buf[i..i + 4].copy_from_slice(&c);
        };
        for (iy, row) in ICON.iter().enumerate() {
            for (ix, &ch) in row.iter().enumerate() {
                if ch == b'X' {
                    put(&mut pixels, ox + ix as u32 + 1, oy + iy as u32 + 1, [10, 16, 28, 255]);
                }
            }
        }
        for (iy, row) in ICON.iter().enumerate() {
            for (ix, &ch) in row.iter().enumerate() {
                if ch == b'X' {
                    let top_left = (iy == 0 || ICON[iy - 1][ix] != b'X') || (ix == 0 || row[ix - 1] != b'X');
                    let bot_right = (iy == 14 || ICON[iy + 1][ix] != b'X') && (ix == 14 || row[ix + 1] != b'X');
                    let col = if top_left {
                        [224, 212, 168, 255]
                    } else if bot_right {
                        [138, 122, 82, 255]
                    } else {
                        [188, 170, 118, 255]
                    };
                    put(&mut pixels, ox + ix as u32, oy + iy as u32, col);
                }
            }
        }
        Self { img: Rgba { width: w, height: h, pixels } }
    }

    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2) {
        if !gfx.has("menu grip") {
            gfx.upload("menu grip", &self.img);
        }
        f.quad("menu grip", at, Vec2::new(self.img.width as f32, self.img.height as f32), [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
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

/// The ring in `MainDialogBG`'s corner (its left edge cut by the screen), hollowed along this
/// ellipse to drop the XP band. Right of x 86 the curls are kept apart from the bar behind.
const ORB_FRAME: (u32, u32) = (108, 112);
pub const ORB_SIZE: Vec2 = Vec2::new(ORB_FRAME.0 as f32, ORB_FRAME.1 as f32);
const ORB_CENTRE: Vec2 = Vec2::new(46.8, 67.2);
const ORB_INNER_R: Vec2 = Vec2::new(42.8, 43.2);
/// Wider than `ORB_INNER_R`, so the brass covers the globe's edge.
const ORB_GLOBE: f32 = 44.4;

/// One orb's liquid: its level, a trail that follows it down after a hit, and a slosh.
struct OrbFluid {
    level: f32,
    trail: f32,
    trail_hold: f32,
    slosh: f32,
    slosh_vel: f32,
    last_target: f32,
    ready: bool,
}

impl OrbFluid {
    const fn new() -> Self {
        Self { level: 1.0, trail: 1.0, trail_hold: 0.0, slosh: 0.0, slosh_vel: 0.0, last_target: 1.0, ready: false }
    }

    fn update(&mut self, target: f32, dt: f32) {
        let target = target.clamp(0.0, 1.0);
        if !self.ready {
            self.level = target;
            self.trail = target;
            self.last_target = target;
            self.ready = true;
            return;
        }
        let dt = dt.clamp(0.0, 0.1);
        let delta = target - self.last_target;
        if delta.abs() > 1e-4 {
            let dir = if delta < 0.0 { 1.0 } else { -1.0 };
            self.slosh_vel = (self.slosh_vel + dir * delta.abs().sqrt() * 1.35).clamp(-1.8, 1.8);
            if target < self.trail {
                self.trail_hold = 0.20;
            }
            self.last_target = target;
        }
        // Drains slower than it fills.
        let rate = if target < self.level { 6.5 } else { 9.0 };
        self.level += (target - self.level) * (1.0 - (-rate * dt).exp());
        if (target - self.level).abs() < 0.0005 {
            self.level = target;
        }
        if self.trail < self.level {
            self.trail = self.level;
            self.trail_hold = 0.0;
        } else if self.trail_hold > 0.0 {
            self.trail_hold = (self.trail_hold - dt).max(0.0);
        } else {
            self.trail += (self.level - self.trail) * (1.0 - (-2.4 * dt).exp());
            if (self.trail - self.level).abs() < 0.001 {
                self.trail = self.level;
            }
        }
        let acc = -28.0 * self.slosh - 4.5 * self.slosh_vel;
        self.slosh_vel += acc * dt;
        self.slosh = (self.slosh + self.slosh_vel * dt).clamp(-0.24, 0.24);
    }
}

/// Life and mana globes, shaded on the GPU (`fs_orb`), under the bar's ring. The right ring
/// is the left one mirrored, but for its gem, so both catch the light from the upper left.
pub struct Orbs {
    frame_left: Rgba,
    frame_right: Rgba,
    shadow: Rgba,
    life: OrbFluid,
    mana: OrbFluid,
    last_ms: Option<f64>,
}

impl Orbs {
    /// From the bar's picture.
    pub fn new(bar: &Rgba) -> Self {
        let frame_left = cut_orb_frame(bar);
        let frame_right = mirror_orb_frame(&frame_left);
        let shadow = drop_shadow(&frame_left, 10);
        Self { frame_left, frame_right, shadow, life: OrbFluid::new(), mana: OrbFluid::new(), last_ms: None }
    }

    /// Moves both liquids on to `now` (ms).
    pub fn update(&mut self, hp_ratio: f32, mp_ratio: f32, now: f64) {
        let dt = self.last_ms.map_or(0.0, |prev| ((now - prev) / 1000.0) as f32);
        self.last_ms = Some(now);
        self.life.update(hp_ratio, dt);
        self.mana.update(mp_ratio, dt);
    }

    /// The orb at `at`, scaled by `scale`; `mirrored` for the right corner.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, scale: f32, mana: bool, mirrored: bool, now: f64) {
        if !gfx.has("white") {
            gfx.upload("white", &Rgba { width: 1, height: 1, pixels: vec![255; 4] });
        }
        if !gfx.has("orb frame left") {
            gfx.upload("orb frame left", &self.frame_left);
            gfx.upload("orb frame right", &self.frame_right);
            gfx.upload("orb shadow", &self.shadow);
        }
        let centre = if mirrored { Vec2::new(ORB_FRAME.0 as f32 - ORB_CENTRE.x, ORB_CENTRE.y) } else { ORB_CENTRE };
        let r = ORB_GLOBE * scale;
        let top = at + centre * scale - Vec2::splat(r);
        let size = Vec2::splat(2.0 * r);
        let fluid = if mana { &self.mana } else { &self.life };
        let t = ((now / 1000.0) % 3600.0) as f32;
        let signed_t = if mana { -(t + 1.0) } else { t };
        f.orb(top, size, [fluid.level, fluid.trail, fluid.slosh, signed_t]);
        let sh_uv = if mirrored { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] };
        let pad = 10.0 * scale;
        let sh_off = Vec2::new(if mirrored { -1.0 } else { 1.0 }, 2.0) * scale;
        f.quad(
            "orb shadow",
            at - Vec2::splat(pad) + sh_off,
            Vec2::new(self.shadow.width as f32, self.shadow.height as f32) * scale,
            sh_uv,
            [1.0; 4],
        );
        let frame_key = if mirrored { "orb frame right" } else { "orb frame left" };
        f.quad(frame_key, at, ORB_SIZE * scale, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    }
}

/// The rightmost texel of the ring's scrollwork in `MainDialogBG`, rows 32..112, traced by
/// hand to leave out the chat strip and F1 slot.
const ORB_RIGHT_X: [u32; 80] = [
    // y = 32..39
    89, 89, 90, 91, 91, 91, 91, 91,
    // y = 40..49
    91, 91, 91, 91, 92, 92, 94, 94, 95, 95,
    // y = 50..59
    95, 95, 96, 96, 96, 97, 99, 99, 99, 98,
    // y = 60..69
    98, 98, 98, 98, 98, 98, 98, 98, 98, 98,
    // y = 70..79
    99, 99, 99, 99, 98, 97, 95, 95, 95, 94,
    // y = 80..89
    94, 94, 94, 93, 93, 93, 93, 93, 91, 91,
    // y = 90..99
    91, 91, 91, 91, 93, 94, 95, 95, 95, 98,
    // y = 100..111
    103, 103, 103, 103, 103, 104, 105, 106, 106, 105, 105, 105,
];

fn cut_orb_frame(bar: &Rgba) -> Rgba {
    let (w, h) = ORB_FRAME;
    let mut frame = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let right_max = if y >= 32 { ORB_RIGHT_X[(y - 32) as usize] } else { w - 1 };
        let bar_seam = (32..=36).contains(&y) || (59..=63).contains(&y) || (79..=95).contains(&y);
        for x in 0..w {
            if x > right_max {
                frame.extend([0; 4]);
                continue;
            }
            let i = ((y * bar.width + x) * 4) as usize;
            let mut p = [bar.pixels[i], bar.pixels[i + 1], bar.pixels[i + 2], bar.pixels[i + 3]];
            let o = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - ORB_CENTRE;
            let d = (o / ORB_INNER_R).length();
            let inner_a = ((d - 0.985) / 0.032).clamp(0.0, 1.0);
            let mut darken = 1.0 - 0.55 * (-((d - 1.01) / 0.028).powi(2)).exp();
            if bar_seam && x == right_max {
                darken *= 0.45;
            }
            for c in &mut p[..3] {
                *c = (*c as f32 * darken).round() as u8;
            }
            p[3] = (p[3] as f32 * inner_a).round() as u8;
            frame.extend(p);
        }
        if y >= 32 {
            let row_start = (y * w * 4) as usize;
            paint_orb_edge(&mut frame[row_start..], bar, y, right_max);
        }
    }
    Rgba { width: w, height: h, pixels: frame }
}

fn paint_orb_edge(row: &mut [u8], bar: &Rgba, y: u32, end: u32) {
    // Dark outer brushstroke on the untouched left shoulder, rows 15..=31 of MainDialogBG.
    const SHOULDER_X: [u32; 17] = [25, 24, 23, 22, 20, 19, 18, 12, 11, 10, 9, 9, 8, 8, 7, 6, 5];
    let sample = ((y - 32) * 16 + 39) / 79;
    let donor = ((bar.width * (15 + sample) + SHOULDER_X[sample as usize]) * 4) as usize;
    let inside = ((bar.width * y + end - 2) * 4) as usize;
    let [r, g, b] = [0, 1, 2].map(|c| bar.pixels[inside + c] as f32);
    let shade = 0.74 + 0.26 * ((0.24 * r + 0.65 * g + 0.11 * b) / 120.0).min(1.0);

    // Subpixel silhouette where the lower scroll narrows above the foot, rows 74..=98.
    const NECK_EDGE: [f32; 25] = [
        99.2, 98.0, 97.1, 96.6, 96.1, 95.8, 95.55, 95.3, 95.05, 94.8,
        94.55, 94.25, 93.95, 93.6, 93.25, 92.95, 92.7, 92.5, 92.45, 92.7,
        93.55, 94.7, 95.65, 96.15, 96.6,
    ];
    let (edge, feather) = match y {
        74..=98 => (NECK_EDGE[(y - 74) as usize], 1.6),
        _ => (end as f32 + 1.0 + 68.0 / 255.0, 1.0),
    };
    let edge_alpha = row[end as usize * 4 + 3];
    for x in end - 2..=(end + 2).min(ORB_FRAME.0 - 1) {
        let coverage = (0.5 + (edge - (x as f32 + 0.5)) / feather).clamp(0.0, 1.0);
        if x > end && coverage == 0.0 {
            continue;
        }
        let at = x as usize * 4;
        let mix = match x as i32 - end as i32 {
            -2 => 0.0,
            -1 => 0.11,
            0 => 0.78,
            _ => 1.0,
        };
        for c in 0..3 {
            let ink = bar.pixels[donor + c] as f32 * shade;
            row[at + c] = (row[at + c] as f32 * (1.0 - mix) + ink * mix).round() as u8;
        }
        let alpha = if x > end { edge_alpha } else { row[at + 3] };
        row[at + 3] = (alpha as f32 * coverage).round() as u8;
    }
}

/// `left` mirrored, but for the gem and crown (x 37..57, y 0..25), copied unflipped.
fn mirror_orb_frame(left: &Rgba) -> Rgba {
    let (w, h) = (left.width, left.height);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let src = ((y * w + (w - 1 - x)) * 4) as usize;
            let dst = ((y * w + x) * 4) as usize;
            pixels[dst..dst + 4].copy_from_slice(&left.pixels[src..src + 4]);
        }
    }
    for y in 0..25u32 {
        for dx in 0..20u32 {
            let src = ((y * w + (37 + dx)) * 4) as usize;
            let dst = ((y * w + (51 + dx)) * 4) as usize;
            pixels[dst..dst + 4].copy_from_slice(&left.pixels[src..src + 4]);
        }
    }
    Rgba { width: w, height: h, pixels }
}

fn drop_shadow(src: &Rgba, pad: u32) -> Rgba {
    let (w, h) = (src.width + 2 * pad, src.height + 2 * pad);
    let mut base = vec![0.0f32; (w * h) as usize];
    for y in 0..src.height {
        for x in 0..src.width {
            base[((y + pad) * w + (x + pad)) as usize] = src.pixels[((y * src.width + x) * 4 + 3) as usize] as f32 / 255.0;
        }
    }
    let blur = |input: &[f32], sigma: f32| {
        let r = pad as i32;
        let kernel: Vec<f32> = (-r..=r).map(|k| (-((k as f32).powi(2)) / (2.0 * sigma * sigma)).exp()).collect();
        let ksum: f32 = kernel.iter().sum();
        let mut tmp = vec![0.0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let mut s = 0.0;
                for (ki, &kw) in kernel.iter().enumerate() {
                    let nx = (x as i32 + ki as i32 - r).clamp(0, w as i32 - 1) as u32;
                    s += input[(y * w + nx) as usize] * kw;
                }
                tmp[(y * w + x) as usize] = s / ksum;
            }
        }
        let mut out = vec![0.0f32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let mut s = 0.0;
                for (ki, &kw) in kernel.iter().enumerate() {
                    let ny = (y as i32 + ki as i32 - r).clamp(0, h as i32 - 1) as u32;
                    s += tmp[(ny * w + x) as usize] * kw;
                }
                out[(y * w + x) as usize] = s / ksum;
            }
        }
        out
    };
    let tight = blur(&base, 1.4);
    let broad = blur(&base, 3.8);
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for i in 0..(w * h) as usize {
        let a_tight = (tight[i] * 1.15).clamp(0.0, 1.0) * 0.72;
        let a_broad = (broad[i] * 1.05).clamp(0.0, 1.0) * 0.68;
        let alpha = (a_tight + a_broad * (1.0 - a_tight)).clamp(0.0, 0.92);
        pixels.extend([4, 3, 2, (alpha * 255.0).round() as u8]);
    }
    Rgba { width: w, height: h, pixels }
}
