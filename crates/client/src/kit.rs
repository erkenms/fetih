//! Pieces our own interface is drawn with: the client's frames and ornaments, and inside
//! them text and fills in the colours of its art.

use std::hash::{DefaultHasher, Hash, Hasher};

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
/// The top of a menu button's well, (26, 43, 69) on screen: a fill's colour is linear, the
/// screen sRGB.
pub const WELL: [f32; 4] = [0.0103, 0.0242, 0.0595, 1.0];
/// Behind a key's letter on a slot, (10, 18, 28) on screen.
pub const KEY_CAP: [f32; 4] = [0.003, 0.006, 0.0116, 0.9];
/// The windows' blue, darkened, under a box set into a window.
const INSET: [f32; 4] = [12.0 / 255.0, 26.0 / 255.0, 36.0 / 255.0, 0.55];
const TITLE_PX: f32 = 13.0;

pub const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// A plain rectangle.
pub fn fill(_gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2, color: [f32; 4]) {
    f.quad("white", at, size, [0.0, 0.0, 1.0, 1.0], color);
}

/// A rectangle's 1 px outline.
pub fn outline(gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2, color: [f32; 4]) {
    let (at, size) = f.snap_rect(at, size);
    let width = f.hairline();
    fill(gfx, f, at, Vec2::new(size.x, width), color);
    fill(
        gfx,
        f,
        at + Vec2::new(0.0, size.y - width),
        Vec2::new(size.x, width),
        color,
    );
    fill(gfx, f, at, Vec2::new(width, size.y), color);
    fill(
        gfx,
        f,
        at + Vec2::new(size.x - width, 0.0),
        Vec2::new(width, size.y),
        color,
    );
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
        [
            button.pixels[i],
            button.pixels[i + 1],
            button.pixels[i + 2],
            button.pixels[i + 3],
        ]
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
                c = if x == 5 || y == 5 {
                    [16, 29, 48, 255]
                } else {
                    navy
                };
            }
            pixels.extend(c);
        }
    }
    Rgba {
        width: w,
        height: h,
        pixels,
    }
}

/// A drag tab from a menu button's own frame, with a move icon.
pub struct Grip {
    img: Rgba,
}

impl Grip {
    /// Overlaps the first button's 1 px outer edge.
    const WIDTH: u32 = 27;
    pub const STEP: f32 = 26.0;

    pub fn new(button: &Rgba) -> Self {
        let Rgba {
            width: w,
            height: h,
            mut pixels,
        } = well(button, Self::WIDTH);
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
                    put(
                        &mut pixels,
                        ox + ix as u32 + 1,
                        oy + iy as u32 + 1,
                        [10, 16, 28, 255],
                    );
                }
            }
        }
        for (iy, row) in ICON.iter().enumerate() {
            for (ix, &ch) in row.iter().enumerate() {
                if ch == b'X' {
                    let top_left =
                        (iy == 0 || ICON[iy - 1][ix] != b'X') || (ix == 0 || row[ix - 1] != b'X');
                    let bot_right =
                        (iy == 14 || ICON[iy + 1][ix] != b'X') && (ix == 14 || row[ix + 1] != b'X');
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
        Self {
            img: Rgba {
                width: w,
                height: h,
                pixels,
            },
        }
    }

    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2) {
        if !gfx.has("menu grip") {
            gfx.upload("menu grip", &self.img);
        }
        f.quad(
            "menu grip",
            at,
            Vec2::new(self.img.width as f32, self.img.height as f32),
            [0.0, 0.0, 1.0, 1.0],
            [1.0; 4],
        );
    }
}

/// `label` left at `at` in brass, `value` in cream ending at `right`.
#[allow(clippy::too_many_arguments)]
pub fn line(
    gfx: &mut Gfx,
    f: &mut Frame,
    font: &Font,
    at: Vec2,
    right: f32,
    label: &str,
    value: &str,
    dpi: f32,
) {
    let width = font.width(label, PX) + font.width(value, PX);
    let px = PX * ((right - at.x - 4.0) / width).clamp(0.0, 1.0);
    let at = at + Vec2::Y * ((PX - px) * 0.5);
    font.draw(gfx, f, label, at, px, BRASS, dpi);
    let x = right - font.width(value, px);
    font.draw(gfx, f, value, Vec2::new(x, at.y), px, CREAM, dpi);
}

/// A window's title plate with its picture's words taken out: the rows of the plate between
/// `x` (texels of the picture) in the colour of their clean ends, `ends` texels each side.
pub struct Plate {
    key: String,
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
                    [
                        picture.pixels[i],
                        picture.pixels[i + 1],
                        picture.pixels[i + 2],
                        picture.pixels[i + 3],
                    ]
                })
                .collect();
            pixels.extend(median(texels));
        }
        let strip = Rgba {
            width: 1,
            height: y.1 - y.0,
            pixels,
        };
        let at = Vec2::new((x.0 + ends) as f32, y.0 as f32);
        let mut hash = DefaultHasher::new();
        strip.pixels.hash(&mut hash);
        let key = format!("plate {:x}", hash.finish());
        Self {
            key,
            strip,
            at,
            size: Vec2::new((x.1 - x.0 - 2 * ends) as f32, (y.1 - y.0) as f32),
        }
    }

    /// Covers the words of the picture drawn at `window` and writes `title` there.
    pub fn draw(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        font: &Font,
        window: Vec2,
        title: &str,
        dpi: f32,
    ) {
        self.draw_scaled(gfx, f, font, window, 1.0, title, dpi);
    }

    /// As `draw`, for the picture drawn `scale` times its size.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_scaled(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        font: &Font,
        window: Vec2,
        scale: f32,
        title: &str,
        dpi: f32,
    ) {
        if !gfx.has(&self.key) {
            gfx.upload(&self.key, &self.strip);
        }
        let (at, size) = (window + self.at * scale, self.size * scale);
        f.quad(&self.key, at, size, [0.5, 0.0, 0.5, 1.0], [1.0; 4]);
        let px = font.fit(title, size.x, TITLE_PX);
        let w = font.width(title, px);
        let pos = at
            + Vec2::new(
                ((size.x - w) / 2.0).round(),
                ((size.y - px) / 2.0).round() - 1.0,
            );
        font.draw(gfx, f, title, pos, px, BRASS, dpi);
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
const PILLS: [&str; 7] = [
    "TalkBtnB", "TalkBtnD", "TalkBtnF", "TalkBtnG", "TalkBtnH", "TalkBtnM", "TalkBtnS",
];
pub const PILL: (u32, u32) = (46, 22);
/// The ends kept whole; the words come up to them.
const CAP: u32 = 6;
/// The same for the plum buttons, whose words come closer to the ends.
const PLUM_CAP: u32 = 4;
/// The near black of a pressed button's words.
const LABEL_DOWN: [f32; 4] = rgb(6, 40, 44);

/// A button a label sizes: the ends of the channel buttons, and between them each row in the
/// colour their words leave of it, up and pressed, each `2 * CAP + 1` wide.
pub struct Pill {
    /// Its textures, up and pressed.
    keys: [&'static str; 2],
    cap: u32,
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
        let downs: Vec<Rgba> = PILLS
            .iter()
            .filter_map(|n| read(format!("{n}Click")))
            .collect();
        if ups.is_empty() || downs.is_empty() {
            return None;
        }
        let up = blank(&ups, PILL.0, CAP, |p| {
            p[0] > 110 && p[0] as i32 > p[2] as i32 + 20
        });
        let down = blank(&downs, PILL.0, CAP, |p| {
            (p[0] as u32 + p[1] as u32 + p[2] as u32) < 210
        });
        Some(Self {
            keys: ["pill up", "pill down"],
            cap: CAP,
            up,
            down,
        })
    }

    /// The buttons of the flower and gift windows, all 87 wide.
    pub fn plum(vfs: &Vfs) -> Option<Self> {
        const SIZE: (u32, u32) = (87, 22);
        let read = |click: &str| {
            ["Lily", "WhiteRose"]
                .map(|n| {
                    format!(
                        "Pos{n}Btn{}",
                        if click.is_empty() { "Normal" } else { click }
                    )
                })
                .into_iter()
                .chain([format!("PosTodayGive{click}")])
                .map(|n| {
                    let path = format!("data/interface/Style01/PosyTaxis/{n}.dds");
                    let t = tq::tex::decode(&vfs.read(&path)?).ok()?;
                    (t.width >= SIZE.0 && t.height >= SIZE.1).then_some(t)
                })
                .collect::<Option<Vec<Rgba>>>()
        };
        let cream = |p: &[u8]| p[0] > 120 && p[1] > 90;
        let dark = |p: &[u8]| p[0] < 100;
        Some(Self {
            keys: ["plum up", "plum down"],
            cap: PLUM_CAP,
            up: blank(&read("")?, SIZE.0, PLUM_CAP, cream),
            down: blank(&read("Click")?, SIZE.0, PLUM_CAP, dark),
        })
    }

    /// How wide a button for `label` needs to be.
    pub fn width(font: &Font, label: &str) -> f32 {
        (font.width(label, TITLE_PX) + 2.0 * CAP as f32).ceil()
    }

    /// Draws the button at `at`, at least `min` wide, and gives its size.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        font: &Font,
        at: Vec2,
        min: f32,
        label: &str,
        down: bool,
        dpi: f32,
    ) -> Vec2 {
        self.draw_colored(
            gfx,
            f,
            font,
            at,
            min.max(Self::width(font, label)),
            label,
            down,
            if down { LABEL_DOWN } else { BRASS },
            dpi,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_colored(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        font: &Font,
        at: Vec2,
        width: f32,
        label: &str,
        down: bool,
        color: [f32; 4],
        dpi: f32,
    ) -> Vec2 {
        let key = self.keys[usize::from(down)];
        if !gfx.has(key) {
            gfx.upload(key, if down { &self.down } else { &self.up });
        }
        let px = font.fit(label, width - 2.0 * CAP as f32, TITLE_PX);
        let text = font.width(label, px);
        let size = Vec2::new(width, PILL.1 as f32);
        let (cap, w) = (self.cap as f32, (2 * self.cap + 1) as f32);
        let mid = (cap + 0.5) / w;
        f.quad(
            key,
            at,
            Vec2::new(cap, size.y),
            [0.0, 0.0, cap / w, 1.0],
            [1.0; 4],
        );
        f.quad(
            key,
            at + Vec2::new(cap, 0.0),
            Vec2::new(size.x - 2.0 * cap, size.y),
            [mid, 0.0, mid, 1.0],
            [1.0; 4],
        );
        f.quad(
            key,
            at + Vec2::new(size.x - cap, 0.0),
            Vec2::new(cap, size.y),
            [(cap + 1.0) / w, 0.0, 1.0, 1.0],
            [1.0; 4],
        );
        let pos = at
            + Vec2::new(
                ((size.x - text) / 2.0).round(),
                ((size.y - px) / 2.0).round() - 1.0,
            );
        font.draw(gfx, f, label, pos, px, color, dpi);
        size
    }
}

/// The pills' ends, texel by texel the median of them all; each middle row the median of what
/// `word` doesn't take, or the texel beside a word.
fn blank(pills: &[Rgba], w: u32, cap: u32, word: impl Fn(&[u8]) -> bool) -> Rgba {
    let h = PILL.1;
    let px = |p: &Rgba, x: u32, y: u32| {
        let i = ((y * p.width + x) * 4) as usize;
        [
            p.pixels[i],
            p.pixels[i + 1],
            p.pixels[i + 2],
            p.pixels[i + 3],
        ]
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
    let out_w = 2 * cap + 1;
    let mut pixels = Vec::with_capacity((out_w * h * 4) as usize);
    for y in 0..h {
        let row: Vec<[u8; 4]> = pills
            .iter()
            .flat_map(|p| {
                (cap..w - cap)
                    .filter(|&x| !covered(p, x, y))
                    .map(move |x| px(p, x, y))
            })
            .collect();
        let middle = if row.is_empty() {
            median(pills.iter().map(|p| px(p, cap, y)).collect())
        } else {
            median(row)
        };
        for x in 0..out_w {
            let texel = match x {
                x if x < cap => median(pills.iter().map(|p| px(p, x, y)).collect()),
                x if x == cap => middle,
                x => median(pills.iter().map(|p| px(p, w - out_w + x, y)).collect()),
            };
            pixels.extend(texel);
        }
    }
    Rgba {
        width: out_w,
        height: h,
        pixels,
    }
}

/// Our own ring (`art/orb_frame.png`), its side on the interface: at the 1.5 scale the window
/// opens at, 256 px, a quarter of the picture.
pub const ORB_SIDE: f32 = 256.0 / 1.5;
/// Where the screen's side and bottom cut the picture, as shares of its side: through the
/// dragons' tails and the foot's flourishes, so the ring sits tight in its corner.
pub const ORB_CUT: Vec2 = Vec2::new(200.0 / 2000.0, 1870.0 / 2000.0);
/// What shows of the ring: from the cuts to the brass's far side (x 1866) and top (y 53).
pub const ORB_SHOWN: Vec2 = Vec2::new(
    (1866.0 / 2000.0 - ORB_CUT.x) * ORB_SIDE,
    (ORB_CUT.y - 53.0 / 2000.0) * ORB_SIDE,
);
/// The ring's hole, as shares of its side.
const HOLE_CENTRE: Vec2 = Vec2::new(995.5 / 2000.0, 1122.5 / 2000.0);
const HOLE_R: f32 = 695.5 / 2000.0;
/// The globe a little wider than the hole, so the brass covers its edge.
const GLOBE_R: f32 = HOLE_R * 1.037;
const SHADOW_PAD: f32 = 0.125;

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
        Self {
            level: 1.0,
            trail: 1.0,
            trail_hold: 0.0,
            slosh: 0.0,
            slosh_vel: 0.0,
            last_target: 1.0,
            ready: false,
        }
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

/// Life and mana globes, shaded on the GPU (`fs_orb`), each in our own ring, lit and casting
/// its shadow.
pub struct Orbs {
    ring: Option<Rgba>,
    shadow: Option<Rgba>,
    life: OrbFluid,
    mana: OrbFluid,
    last_ms: Option<f64>,
}

impl Orbs {
    /// From the ring's picture.
    pub fn new(ring: &Rgba) -> Self {
        let down = if ring.width > 512 && ring.height > 512 {
            Some(half_rgba(ring))
        } else {
            None
        };
        let src = down.as_ref().unwrap_or(ring);
        Self {
            ring: Some(light_brass(src)),
            shadow: Some(brass_shadow(src)),
            life: OrbFluid::new(),
            mana: OrbFluid::new(),
            last_ms: None,
        }
    }

    /// Moves both liquids on to `now` (ms).
    pub fn update(&mut self, hp_ratio: f32, mp_ratio: f32, now: f64) {
        let dt = self
            .last_ms
            .map_or(0.0, |prev| ((now - prev) / 1000.0) as f32);
        self.last_ms = Some(now);
        self.life.update(hp_ratio, dt);
        self.mana.update(mp_ratio, dt);
    }

    /// The orb whose ring's picture has its corner at `at`, `ORB_SIDE` across.
    pub fn draw(&mut self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, mana: bool, now: f64) {
        if !gfx.has("orb ring") {
            if let Some(ring) = self.ring.take() {
                gfx.upload("orb ring", &ring);
            }
            if let Some(shadow) = self.shadow.take() {
                gfx.upload("orb shadow", &shadow);
            }
        }
        let r = GLOBE_R * ORB_SIDE;
        let fluid = if mana { &self.mana } else { &self.life };
        let t = ((now / 1000.0) % 3600.0) as f32;
        let signed_t = if mana { -(t + 1.0) } else { t };
        f.orb(
            at + HOLE_CENTRE * ORB_SIDE - Vec2::splat(r),
            Vec2::splat(2.0 * r),
            [fluid.level, fluid.trail, fluid.slosh, signed_t],
        );
        let size = Vec2::splat(ORB_SIDE);
        f.quad(
            "orb shadow",
            at - size * SHADOW_PAD,
            size * (1.0 + 2.0 * SHADOW_PAD),
            [0.0, 0.0, 1.0, 1.0],
            [1.0; 4],
        );
        f.quad("orb ring", at, size, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    }
}

fn half_rgba(src: &Rgba) -> Rgba {
    let (sw, sh) = (src.width as usize, src.height as usize);
    let (w, h) = ((sw / 2).max(1), (sh / 2).max(1));
    let px = src.pixels.as_chunks::<4>().0;
    let mut pixels = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = px[(y * 2 + dy).min(sh - 1) * sw + (x * 2 + dx).min(sw - 1)];
                for c in 0..4 {
                    sum[c] += p[c] as u32;
                }
            }
            let at = (y * w + x) * 4;
            for c in 0..4 {
                pixels[at + c] = ((sum[c] + 2) / 4) as u8;
            }
        }
    }
    Rgba {
        width: w as u32,
        height: h as u32,
        pixels,
    }
}

/// `n` texels of a 1024-texel picture, in `w`-texel one's.
fn texels(n: f32, w: usize) -> usize {
    ((n * w as f32 / 1024.0).round() as usize).max(1)
}

/// The ring's relief, raised from its coverage and brightness, lit from the upper left with
/// a glint, its crevices darkened; and a dark rim around it to stand off any ground.
fn light_brass(src: &Rgba) -> Rgba {
    let (w, h) = (src.width as usize, src.height as usize);
    let px = src.pixels.as_chunks::<4>().0;
    let alpha: Vec<f32> = px.iter().map(|p| p[3] as f32 / 255.0).collect();
    let bright: Vec<f32> = px
        .iter()
        .zip(&alpha)
        .map(|(p, a)| (0.3 * p[0] as f32 + 0.59 * p[1] as f32 + 0.11 * p[2] as f32) / 255.0 * a)
        .collect();
    let body = blur(&alpha, w, texels(3.0, w));
    let fine = blur(&bright, w, texels(1.0, w));
    let height: Vec<f32> = body
        .iter()
        .zip(&fine)
        .map(|(b, f)| 0.6 * b + 0.4 * f)
        .collect();
    let around = blur(&height, w, texels(8.0, w));
    let edge = blur(&alpha, w, texels(3.5, w));
    let light = Vec3::new(-0.5, -0.7, 0.55).normalize();
    let half = (light + Vec3::Z).normalize();
    let slope = 4.0 * w as f32 / 1024.0;
    let at = |x: usize, y: usize| height[y.min(h - 1) * w + x.min(w - 1)];
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let dx = at(x + 1, y) - at(x.saturating_sub(1), y);
            let dy = at(x, y + 1) - at(x, y.saturating_sub(1));
            let n = Vec3::new(-dx * slope, -dy * slope, 1.0).normalize();
            let glint = n.dot(half).max(0.0).powf(28.0) * 0.9;
            let hollow = (1.0 - (around[i] - height[i]).max(0.0) * 3.0).clamp(0.4, 1.0);
            let shade = (0.3 + 1.2 * n.dot(light).max(0.0)) * hollow;
            let a = alpha[i];
            let rim = (edge[i] * 2.5).min(1.0) * 0.9 * (1.0 - a);
            let total = a + rim;
            let lit = [0, 1, 2].map(|c| {
                let metal = px[i][c] as f32 * shade + glint * [255.0, 235.0, 190.0][c];
                let c = (metal * a + [26.0, 18.0, 10.0][c] * rim) / total.max(1e-4);
                c.round().clamp(0.0, 255.0) as u8
            });
            out.extend(lit);
            out.push((total * 255.0).round() as u8);
        }
    }
    Rgba {
        width: src.width,
        height: src.height,
        pixels: out,
    }
}

/// What the ring casts, down and right of it, on the ground and on the globe; and the globe
/// sunk into it, darker at its rim.
fn brass_shadow(src: &Rgba) -> Rgba {
    let (w, h) = (src.width as usize, src.height as usize);
    // Leave space beyond the art for the soft shadow of the whole frame.
    let pad = (w as f32 * SHADOW_PAD).round() as usize;
    let stride = w + 2 * pad;
    let rows = h + 2 * pad;
    let mut alpha = vec![0.0; stride * rows];
    for (i, p) in src.pixels.as_chunks::<4>().0.iter().enumerate() {
        alpha[(i / w + pad) * stride + i % w + pad] = p[3] as f32 / 255.0;
    }
    let soft = blur(&alpha, stride, texels(12.0, w));
    let wide = blur(&alpha, stride, texels(46.0, w));
    let (ox, oy) = (texels(10.0, w), texels(18.0, w));
    let mut out = Vec::with_capacity(stride * rows * 4);
    for y in 0..rows {
        for x in 0..stride {
            let off = (Vec2::new(x as f32, y as f32) + 0.5 - pad as f32) / w as f32 - HOLE_CENTRE;
            let depth = (HOLE_R - off.length()) / HOLE_R;
            let cast = if x >= ox && y >= oy {
                soft[(y - oy) * stride + x - ox] * 0.85
            } else {
                0.0
            };
            let ambient = wide[y.saturating_sub(oy) * stride + x]
                * 0.88
                * (1.0 - depth * 8.0).clamp(0.0, 1.0);
            // Deeper under the upper left lip, which the light comes over.
            let facing = 0.5 - 0.5 * off.normalize_or_zero().dot(Vec2::new(0.58, 0.81));
            let sunk = if depth > 0.0 {
                (0.45 + 0.4 * facing) * (-depth / (0.05 + 0.1 * facing)).exp()
            } else {
                0.0
            };
            let shade = 1.0 - (1.0 - cast.max(sunk)) * (1.0 - ambient);
            out.extend([0, 0, 0, (shade * 255.0).round() as u8]);
        }
    }
    Rgba {
        width: stride as u32,
        height: rows as u32,
        pixels: out,
    }
}

/// A `w`-wide plane blurred `r` texels each way, three box passes each way (near a Gaussian),
/// nothing beyond its edges.
fn blur(src: &[f32], w: usize, r: usize) -> Vec<f32> {
    let h = src.len() / w;
    let (mut a, mut b) = (src.to_vec(), vec![0.0; src.len()]);
    for _ in 0..3 {
        box_pass(&a, &mut b, (w, 1), (h, w), r);
        box_pass(&b, &mut a, (h, w), (w, 1), r);
    }
    a
}

/// Each line's running mean: `(len, step)` along it, `(lines, stride)` across.
fn box_pass(
    src: &[f32],
    dst: &mut [f32],
    (len, step): (usize, usize),
    (lines, stride): (usize, usize),
    r: usize,
) {
    let n = (2 * r + 1) as f32;
    for l in 0..lines {
        let at = |i: usize| l * stride + i * step;
        let mut sum: f32 = (0..=r.min(len - 1)).map(|i| src[at(i)]).sum();
        for i in 0..len {
            dst[at(i)] = sum / n;
            if i + r + 1 < len {
                sum += src[at(i + r + 1)];
            }
            if i >= r {
                sum -= src[at(i - r)];
            }
        }
    }
}
