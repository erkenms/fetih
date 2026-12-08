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

/// A drag tab built from a menu button's own brass-and-navy frame, sized cleanly with a
/// sculpted antique-gold four-way move icon so it joins the row seamlessly.
pub struct Grip {
    img: Rgba,
}

impl Grip {
    /// Width of the grip texture (overlaps the first button's 1 px outer edge by 1 px).
    pub const WIDTH: u32 = 27;
    pub const STEP: f32 = 26.0;

    pub fn new(button: &Rgba) -> Self {
        let (w, h) = (Self::WIDTH, 49u32);
        let px = |x: u32, y: u32| {
            let i = ((y * button.width + x) * 4) as usize;
            [button.pixels[i], button.pixels[i + 1], button.pixels[i + 2], button.pixels[i + 3]]
        };
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            // Subtle vertical navy gradient matching the button's recessed interior.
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
        // Sculpted 15×15 antique-gold four-way move icon centred in the 17 px inner well
        // (x = 5..=21) with a 1 px drop shadow.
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

/// The orb in the bar picture's corner (`MainDialogBG`, its left edge cut by the screen): only
/// the outer ornate brass scrollwork ring is kept, hollowed along a smooth ellipse
/// (`rx = 42.8, ry = 43.2` around `(46.8, 67.2)`) so the orb fills the whole ring without the
/// original inner XP band. Right of x 86 the foreground brass curls and their dark outline are
/// separated from the straight bar rails and F1 slot behind them.
const ORB_FRAME: (u32, u32) = (108, 112);
pub const ORB_SIZE: Vec2 = Vec2::new(ORB_FRAME.0 as f32, ORB_FRAME.1 as f32);
const ORB_CENTRE: Vec2 = Vec2::new(46.8, 67.2);
const ORB_INNER_R: Vec2 = Vec2::new(42.8, 43.2);
/// Drawn slightly wider than `ORB_INNER_R` so the globe tucks cleanly behind the brass ring.
const ORB_GLOBE: f32 = 44.4;
const ORB_SPLIT: u32 = 86;

/// Smooth fluid state for one orb: damped level easing, delayed damage/drain trail, and a
/// damped harmonic slosh oscillator kicked whenever the target ratio changes.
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
            // Subtle, weighty slosh kick proportional to damage/heal impulse.
            let dir = if delta < 0.0 { 1.0 } else { -1.0 };
            self.slosh_vel = (self.slosh_vel + dir * delta.abs().sqrt() * 1.35).clamp(-1.8, 1.8);
            if target < self.trail {
                self.trail_hold = 0.20;
            }
            self.last_target = target;
        }
        // Smooth ease toward target (faster when filling, deliberate liquid drain when losing).
        let rate = if target < self.level { 6.5 } else { 9.0 };
        self.level += (target - self.level) * (1.0 - (-rate * dt).exp());
        if (target - self.level).abs() < 0.0005 {
            self.level = target;
        }
        // Delayed damage/drain trail holds briefly, then catches up to the liquid level.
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
        // Damped harmonic slosh oscillator (restrained, weighty damping).
        let acc = -28.0 * self.slosh - 4.5 * self.slosh_vel;
        self.slosh_vel += acc * dt;
        self.slosh = (self.slosh + self.slosh_vel * dt).clamp(-0.24, 0.24);
    }
}

/// Live GPU-shaded glass globes of life and mana set behind the bar's brass orb ring:
/// animated boiling volumetric fluid, spherical refraction, rising bubbles, 3D sloshing
/// meniscus, smooth damage drain + delayed trail, and the original brass ring on top.
pub struct Orbs {
    frame: Rgba,
    shadow: Rgba,
    life: OrbFluid,
    mana: OrbFluid,
    last_ms: Option<f64>,
}

impl Orbs {
    /// From the bar's picture.
    pub fn new(bar: &Rgba) -> Self {
        let (w, h) = ORB_FRAME;
        let px = |x: u32, y: u32| {
            let i = ((y * bar.width + x) * 4) as usize;
            [bar.pixels[i], bar.pixels[i + 1], bar.pixels[i + 2], bar.pixels[i + 3]]
        };
        let ell = |x: u32, y: u32| {
            let o = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - ORB_CENTRE;
            (o / ORB_INNER_R).length()
        };
        let idx = |x: u32, y: u32| (y * w + x) as usize;
        // Exclude only the straight horizontal bar rails & F1 slot border behind the scrollwork.
        let bar_cut = |x: u32, y: u32| {
            ((29..=38).contains(&y) && x >= 89)
                || ((39..=44).contains(&y) && x >= 94)
                || ((45..=77).contains(&y) && x >= 99)
                || ((78..=94).contains(&y) && x >= 94)
        };
        let mut warm_fg = vec![false; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let p = px(x, y);
                warm_fg[idx(x, y)] = !bar_cut(x, y) && p[3] > 10 && p[0] > 40 && p[0] as i32 > p[2] as i32 + 6;
            }
        }
        let mut outer_keep = vec![false; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let p = px(x, y);
                if p[3] <= 10 || bar_cut(x, y) {
                    continue;
                }
                if x < ORB_SPLIT {
                    outer_keep[idx(x, y)] = true;
                } else {
                    let lum = p[0] as u32 + p[1] as u32 + p[2] as u32;
                    let adj_warm = (-1i32..=1).any(|dy| {
                        (-1i32..=1).any(|dx| {
                            let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                            nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h && warm_fg[idx(nx as u32, ny as u32)]
                        })
                    });
                    let outline = lum < 145 && p[2] as i32 <= p[0] as i32 + 15 && adj_warm;
                    outer_keep[idx(x, y)] = warm_fg[idx(x, y)] || outline;
                }
            }
        }
        // Keep only pixels connected to the main ring so no detached bar fragments survive.
        let mut connected = vec![false; (w * h) as usize];
        let mut queue = std::collections::VecDeque::new();
        for y in 0..h {
            for x in 0..ORB_SPLIT {
                if outer_keep[idx(x, y)] && ell(x, y) >= 0.99 {
                    connected[idx(x, y)] = true;
                    queue.push_back((x, y));
                }
            }
        }
        while let Some((x, y)) = queue.pop_front() {
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h {
                        let i = idx(nx as u32, ny as u32);
                        if !connected[i] && outer_keep[i] && ell(nx as u32, ny as u32) >= 0.96 {
                            connected[i] = true;
                            queue.push_back((nx as u32, ny as u32));
                        }
                    }
                }
            }
        }
        // Close any 1-texel pinholes inside the scrollwork.
        let mut filled = connected.clone();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = idx(x, y);
                if !filled[i] && ell(x, y) >= 1.0 && !bar_cut(x, y) {
                    let n = (-1i32..=1)
                        .flat_map(|dy| (-1i32..=1).map(move |dx| (dx, dy)))
                        .filter(|&(dx, dy)| connected[idx((x as i32 + dx) as u32, (y as i32 + dy) as u32)])
                        .count();
                    if n >= 5 {
                        filled[i] = true;
                    }
                }
            }
        }
        let mut frame = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                if !filled[idx(x, y)] {
                    frame.extend([0; 4]);
                    continue;
                }
                let d = ell(x, y);
                let inner_a = ((d - 0.985) / 0.032).clamp(0.0, 1.0);
                // Subtle dark inner lip along the carved edge so the brass ring has thickness.
                let rim_darken = 1.0 - 0.58 * (-((d - 1.01) / 0.028).powi(2)).exp();
                let mut p = px(x, y);
                for c in &mut p[..3] {
                    *c = (*c as f32 * rim_darken).round() as u8;
                }
                p[3] = (p[3] as f32 * inner_a).round() as u8;
                frame.extend(p);
            }
        }
        let frame = Rgba { width: w, height: h, pixels: frame };
        let shadow = drop_shadow(&frame, 10);
        Self { frame, shadow, life: OrbFluid::new(), mana: OrbFluid::new(), last_ms: None }
    }

    /// Advances both orbs' fluid & slosh physics to `now` (ms).
    pub fn update(&mut self, hp_ratio: f32, mp_ratio: f32, now: f64) {
        let dt = self.last_ms.map_or(0.0, |prev| ((now - prev) / 1000.0) as f32);
        self.last_ms = Some(now);
        self.life.update(hp_ratio, dt);
        self.mana.update(mp_ratio, dt);
    }

    /// Draws the orb at `at` scaled by `scale`, its ring mirrored for the right corner.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, scale: f32, mana: bool, mirrored: bool, now: f64) {
        if !gfx.has("white") {
            gfx.upload("white", &Rgba { width: 1, height: 1, pixels: vec![255; 4] });
        }
        if !gfx.has("orb frame") {
            gfx.upload("orb frame", &self.frame);
            gfx.upload("orb shadow", &self.shadow);
        }
        let centre = if mirrored { Vec2::new(ORB_FRAME.0 as f32 - ORB_CENTRE.x, ORB_CENTRE.y) } else { ORB_CENTRE };
        let r = ORB_GLOBE * scale;
        let top = at + centre * scale - Vec2::splat(r);
        let size = Vec2::splat(2.0 * r);
        let fluid = if mana { &self.mana } else { &self.life };
        let t = ((now / 1000.0) % 3600.0) as f32;
        let sway = (t * 0.9 + if mana { 2.1 } else { 0.0 }).sin() * 0.004;
        let signed_t = if mana { -(t + 1.0) } else { t };
        f.orb(top, size, [fluid.level, fluid.trail, fluid.slosh + sway, signed_t]);
        let uv = if mirrored { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] };
        // Two-layer shadow cast by the brass ring: tight contact halo disguising cut edges +
        // broader drop shadow separating the frame from the map and deepening the orb socket.
        let pad = 10.0 * scale;
        let sh_off = Vec2::new(if mirrored { -1.0 } else { 1.0 }, 2.0) * scale;
        f.quad(
            "orb shadow",
            at - Vec2::splat(pad) + sh_off,
            Vec2::new(self.shadow.width as f32, self.shadow.height as f32) * scale,
            uv,
            [1.0; 4],
        );
        f.quad("orb frame", at, ORB_SIZE * scale, uv, [1.0; 4]);
    }
}

/// Two-layer dark shadow from `src`'s alpha channel (tight contact shadow + broad drop shadow),
/// padded by `pad` texels on each side to soften both outer cut edges against the map and the
/// inner rim over the glass orb.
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
