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
/// Supersampling density before resolving the globes down to the UI's 1× dithered pixel grid.
const ORB_DENSITY: f32 = 2.0;

/// Glass globes of life and mana set behind the bar's brass orb ring: deep volumetric liquid
/// with internal caustic refraction, an elliptical meniscus when partially full, smoked hollow
/// glass above it, curved specular glass over both, and the original brass ring on top.
pub struct Orbs {
    frame: Rgba,
    life: Rgba,
    mana: Rgba,
    empty: Rgba,
    glass: Rgba,
    meniscus: Rgba,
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
        Self {
            frame,
            life: dither_1x(&globe(|p, n| liquid(LiquidPalette::LIFE, p, n, 1.3)), 18.0, 0.22, false),
            mana: dither_1x(&globe(|p, n| liquid(LiquidPalette::MANA, p, n, 4.7)), 18.0, 0.22, false),
            empty: dither_1x(&globe(|p, n| empty_cavity(p, n)), 16.0, 0.15, false),
            glass: dither_1x(&globe(|p, n| glass_shell(p, n)), 16.0, 0.20, false),
            meniscus: meniscus_tex(),
        }
    }

    /// Draws the orb whose picture would start at `at`, full by `ratio`, its ring mirrored for
    /// the right corner.
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, ratio: f32, mana: bool, mirrored: bool) {
        for (key, img) in [
            ("orb frame", &self.frame),
            ("orb life", &self.life),
            ("orb mana", &self.mana),
            ("orb empty", &self.empty),
            ("orb glass", &self.glass),
            ("orb meniscus", &self.meniscus),
        ] {
            if !gfx.has(key) {
                gfx.upload(key, img);
            }
        }
        let centre = if mirrored { Vec2::new(ORB_FRAME.0 as f32 - ORB_CENTRE.x, ORB_CENTRE.y) } else { ORB_CENTRE };
        let r = ORB_GLOBE;
        let top = at + centre - Vec2::splat(r);
        let size = Vec2::splat(2.0 * r);
        let ratio = ratio.clamp(0.0, 1.0);
        let level = (size.y * (1.0 - ratio)).round();
        let white = [1.0; 4];
        if level > 0.0 {
            f.quad("orb empty", top, Vec2::new(size.x, level), [0.0, 0.0, 1.0, level / size.y], white);
        }
        if level < size.y {
            let liquid = if mana { "orb mana" } else { "orb life" };
            f.quad(liquid, top + Vec2::new(0.0, level), Vec2::new(size.x, size.y - level), [0.0, level / size.y, 1.0, 1.0], white);
            // Elliptical 3D liquid meniscus where the surface meets the glass.
            let y = level - r;
            if level > 2.0 && y.abs() < r - 2.0 {
                let half = (r * r - y * y).sqrt();
                let persp = (1.0 - (y / r).powi(2)).sqrt();
                let mh = (4.0 + 5.5 * persp).round();
                let tint = if mana { [0.35, 0.68, 1.0, 0.92] } else { [1.0, 0.28, 0.16, 0.92] };
                f.quad(
                    "orb meniscus",
                    top + Vec2::new(r - half, level - mh * 0.45),
                    Vec2::new(2.0 * half, mh),
                    [0.0, 0.0, 1.0, 1.0],
                    tint,
                );
            }
        }
        f.quad("orb glass", top, size, [0.0, 0.0, 1.0, 1.0], white);
        let uv = if mirrored { [1.0, 0.0, 0.0, 1.0] } else { [0.0, 0.0, 1.0, 1.0] };
        f.quad("orb frame", at, Vec2::new(ORB_FRAME.0 as f32, ORB_FRAME.1 as f32), uv, white);
    }
}

const LIGHT: Vec3 = Vec3::new(-0.48, -0.58, 0.66);

struct LiquidPalette {
    /// Deep absorbed colour in the shadowed thickness near the bezel.
    deep: [f32; 3],
    /// Rich saturated body colour of the liquid.
    body: [f32; 3],
    /// Luminous subsurface / internal caustic glow where light refracts through.
    glow: [f32; 3],
}

impl LiquidPalette {
    const LIFE: Self = Self {
        deep: [0.06, 0.002, 0.004],
        body: [0.56, 0.015, 0.014],
        glow: [1.0, 0.18, 0.05],
    };
    const MANA: Self = Self {
        deep: [0.004, 0.012, 0.10],
        body: [0.015, 0.11, 0.62],
        glow: [0.12, 0.52, 1.0],
    };
}

fn hash2(ix: i32, iy: i32) -> f32 {
    let mut n = (ix.wrapping_mul(374761393)).wrapping_add(iy.wrapping_mul(668265263)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    ((n ^ (n >> 16)) & 0x00ff_ffff) as f32 / 16_777_216.0
}

fn vnoise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash2(ix, iy);
    let b = hash2(ix + 1, iy);
    let c = hash2(ix, iy + 1);
    let d = hash2(ix + 1, iy + 1);
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

fn fbm(mut x: f32, mut y: f32) -> f32 {
    let (mut sum, mut amp) = (0.0, 0.5);
    for _ in 0..4 {
        sum += amp * vnoise(x, y);
        // Rotate each octave so eddies look organic, never grid-aligned.
        let (nx, ny) = (x * 1.62 - y * 1.24 + 13.7, x * 1.24 + y * 1.62 + 7.3);
        x = nx;
        y = ny;
        amp *= 0.5;
    }
    sum
}

/// Deep translucent liquid with domain-warped organic eddies, saturated internal caustic
/// refraction in the lower belly, and deep recessed brass-bezel shadow around the rim.
fn liquid(pal: LiquidPalette, p: Vec2, n: Vec3, seed: f32) -> [f32; 4] {
    let d = p.length().min(1.0);
    // Domain-warped fluid turbulence (high-contrast swirling blood/arcane clouds).
    let wx = fbm(p.x * 2.8 + seed, p.y * 2.8 - seed);
    let wy = fbm(p.x * 2.8 - seed * 1.7 + 4.1, p.y * 2.8 + seed * 1.3 + 2.9);
    let swirl = fbm(p.x * 3.4 + (wx - 0.5) * 2.2 + seed, p.y * 3.4 + (wy - 0.5) * 2.2);
    let wisps = ((swirl - 0.30) / 0.42).clamp(0.0, 1.0).powf(1.25);

    let l = LIGHT.normalize();
    let ndl = n.dot(l).max(0.0);
    // Strong volumetric absorption: dark & thick near the rim, jewel-bright in the core.
    let thickness = n.z.powf(0.9);
    // Internal caustic: light entering upper-left focuses as a rich, saturated glow in lower-right.
    let caustic_dir = (p.x * 0.38 + p.y * 0.92).clamp(0.0, 1.0);
    let caustic_ring = (-(d - 0.62).powi(2) / 0.075).exp();
    let caustic = caustic_dir.powf(1.8) * caustic_ring * (0.55 + 0.85 * wisps);

    // Deep recessed brass socket shadow so the orb physically seats behind the antique metalwork.
    let rim_t = ((d - 0.68) / 0.32).clamp(0.0, 1.0);
    let overhang = (0.78 + 0.22 * (-p.x * 0.45 - p.y * 0.88)).clamp(0.55, 1.0);
    let bezel_ao = 1.0 - rim_t * rim_t * 0.90 * overhang;

    let body_mix = (0.14 + 0.52 * thickness + 0.36 * ndl.powf(1.4)) * (0.55 + 0.72 * wisps);
    let glow_mix = (caustic * 0.95 + ndl.powf(3.2) * 0.25 * wisps).clamp(0.0, 1.0);

    let mut c = [0.0f32; 3];
    for i in 0..3 {
        let base = pal.deep[i] + (pal.body[i] - pal.deep[i]) * body_mix.clamp(0.0, 1.0);
        c[i] = (base + (pal.glow[i] - base) * glow_mix) * bezel_ao;
    }
    // Whisper of warm antique-brass reflection right inside the curved glass-metal seam.
    let brass_bounce = ((d - 0.88) / 0.12).clamp(0.0, 1.0).powi(2) * (0.3 + 0.7 * (p.x * 0.4 + p.y * 0.6).max(0.0));
    c[0] += 0.055 * brass_bounce;
    c[1] += 0.040 * brass_bounce;
    c[2] += 0.015 * brass_bounce;
    [c[0], c[1], c[2], 1.0]
}

/// Smoked concave crystal cavity visible above the liquid level.
fn empty_cavity(p: Vec2, n: Vec3) -> [f32; 4] {
    let d = p.length().min(1.0);
    let l = LIGHT.normalize();
    let rim_t = ((d - 0.62) / 0.38).clamp(0.0, 1.0);
    let ao = 1.0 - rim_t * rim_t * 0.82;
    let inner = Vec3::new(-n.x, -n.y, n.z).dot(l).max(0.0);
    let base = (0.010 + 0.018 * n.z + 0.024 * inner) * ao;
    let brass = ((d - 0.86) / 0.14).clamp(0.0, 1.0).powi(2) * 0.035;
    [base * 0.78 + brass, base * 0.90 + brass * 0.8, base * 1.18 + brass * 0.35, 1.0]
}

/// Crisp curved crystal glass shell over both liquid and empty cavity: tight upper-left curved
/// reflection arc, sharp pinpoint glint, delicate warm-tinted rim, and deep bezel contact shadow.
fn glass_shell(p: Vec2, n: Vec3) -> [f32; 4] {
    let d = p.length().min(1.0);
    // Tight curved specular arc following the sphere's upper-left dome.
    let ang = p.y.atan2(p.x);
    let arc_ang = (ang + 2.34).rem_euclid(std::f32::consts::TAU);
    let arc_ang = if arc_ang > std::f32::consts::PI { arc_ang - std::f32::consts::TAU } else { arc_ang };
    let arc = (-(d - 0.66).powi(2) / 0.0055 - (arc_ang / 0.36).powi(2)).exp();
    // Crisp secondary pinpoint highlight on the glass surface.
    let glint = (-((p.x + 0.44).powi(2) / 0.0022 + (p.y + 0.47).powi(2) / 0.0022)).exp();
    // Very subtle broad dome sheen.
    let sheen = n.dot(LIGHT.normalize()).max(0.0).powi(14) * 0.08;
    // Delicate thin glass edge catchlight (subtle, never milky).
    let rim_band = (-(d - 0.89).powi(2) / 0.0025).exp();
    let rim_catch = rim_band * (p.x * 0.42 + p.y * 0.90).max(0.0).powf(2.0) * 0.16;

    let light = (arc * 0.48 + glint * 0.75 + sheen + rim_catch).min(1.0);
    // Deep recessed glass vignette melting seamlessly into the dark inner lip of the brass ring.
    let edge = 1.0 - n.z;
    let bezel_shadow = ((d - 0.74) / 0.26).clamp(0.0, 1.0).powf(1.7) * 0.82;
    let shade = (edge.powf(2.4) * 0.42 + bezel_shadow).min(0.92);

    let a = (light + shade * (1.0 - light)).min(1.0);
    let c = if a > 0.0 { light / a } else { 0.0 };
    [c, (c * 0.98).min(1.0), (c * 0.95).min(1.0), a]
}

/// Soft elliptical meniscus sprite tinted per liquid when the orb is partially full.
fn meniscus_tex() -> Rgba {
    let (w, h) = (96u32, 16u32);
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ny = (y as f32 + 0.5) / h as f32 * 2.0 - 1.0; // -1 top .. +1 bottom
        for x in 0..w {
            let nx = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
            let ell = (nx * nx + ny * ny).sqrt();
            let inside = ((1.0 - ell) * 5.0).clamp(0.0, 1.0);
            // Bright curved front lip where the liquid meets the glass, softer glowing surface above.
            let front_lip = (-(ny - 0.42).powi(2) / 0.14).exp() * (1.0 - nx * nx * 0.55).max(0.0);
            let top_surface = (1.0 - ell).clamp(0.0, 1.0).powf(0.6) * 0.55;
            let val = (top_surface + front_lip * 0.85).clamp(0.0, 1.0);
            let alpha = (inside * (0.45 + 0.55 * front_lip)).clamp(0.0, 1.0);
            let byte = (val.powf(1.0 / 2.2) * 255.0).round() as u8;
            pixels.extend([byte, byte, byte, (alpha * 255.0).round() as u8]);
        }
    }
    Rgba { width: w, height: h, pixels }
}

/// A disc as big as the globe, each texel `paint` at the normalised disc position `p` and
/// sphere normal `n`, its edge smoothed over one texel.
fn globe(paint: impl Fn(Vec2, Vec3) -> [f32; 4]) -> Rgba {
    let r = ORB_GLOBE * ORB_DENSITY;
    let side = (2.0 * r).ceil() as u32;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let p = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - Vec2::splat(r)) / r;
            let d = p.length();
            let cover = ((1.0 - d) * r).clamp(0.0, 1.0);
            let n = Vec3::new(p.x, p.y, (1.0 - d.min(1.0).powi(2)).sqrt());
            let c = paint(p, n);
            let byte = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
            pixels.extend([byte(c[0]), byte(c[1]), byte(c[2]), (c[3] * cover * 255.0).round() as u8]);
        }
    }
    Rgba { width: side, height: side, pixels }
}

/// Resolves a 2× procedural texture down to the UI's native 1× pixel grid with subtle
/// unsharp-mask contrast and 4×4 Bayer ordered dithering so it matches Conquer's lo-fi,
/// Diablo-era hand-painted brass and glass instead of looking smooth and plastic.
fn dither_1x(src: &Rgba, levels: f32, sharpen: f32, crisp_alpha: bool) -> Rgba {
    const BAYER4: [f32; 16] = [
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0,
    ];
    let (w, h) = (src.width / 2, src.height / 2);
    let mut down = vec![[0.0f32; 4]; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let (mut r, mut g, mut b, mut a) = (0.0, 0.0, 0.0, 0.0);
            for dy in 0..2 {
                for dx in 0..2 {
                    let i = (((y * 2 + dy) * src.width + (x * 2 + dx)) * 4) as usize;
                    let sa = src.pixels[i + 3] as f32 / 255.0;
                    r += (src.pixels[i] as f32 / 255.0) * sa;
                    g += (src.pixels[i + 1] as f32 / 255.0) * sa;
                    b += (src.pixels[i + 2] as f32 / 255.0) * sa;
                    a += sa;
                }
            }
            let a_avg = a * 0.25;
            let inv = if a > 1e-4 { 1.0 / a } else { 0.0 };
            down[(y * w + x) as usize] = [r * inv, g * inv, b * inv, a_avg];
        }
    }
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for x in 0..w {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let c = down[(y * w + x) as usize];
            let mut a = c[3];
            if crisp_alpha {
                a = ((a - 0.20) / 0.62).clamp(0.0, 1.0);
            }
            if a <= 0.004 {
                pixels.extend([0; 4]);
                continue;
            }
            let n0 = down[(ym * w + x) as usize];
            let n1 = down[(yp * w + x) as usize];
            let n2 = down[(y * w + xm) as usize];
            let n3 = down[(y * w + xp) as usize];
            let bayer = (BAYER4[((y & 3) * 4 + (x & 3)) as usize] + 0.5) / 16.0 - 0.5;
            let mut out = [0u8; 4];
            for ch in 0..3 {
                let blur = (n0[ch] + n1[ch] + n2[ch] + n3[ch]) * 0.25;
                let sharp = (c[ch] + (c[ch] - blur) * sharpen).clamp(0.0, 1.0);
                let q = ((sharp + bayer / levels) * levels).round() / levels;
                out[ch] = (q.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            out[3] = (a * 255.0).round() as u8;
            pixels.extend(out);
        }
    }
    Rgba { width: w, height: h, pixels }
}
