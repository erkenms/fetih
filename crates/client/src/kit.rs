//! Pieces our own interface is drawn with: the client's frames and ornaments, and inside
//! them text and fills in the colours of its art.

use anyhow::Context;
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

/// A fill's colour from the one on the screen.
pub fn on_screen(rgb: [f32; 3]) -> [f32; 4] {
    let [r, g, b] = rgb.map(|c| (c / 255.0).powf(2.2));
    [r, g, b, 1.0]
}

pub const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// The whole of a picture.
pub const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];
pub const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// The part `cut` of a picture's place in its texture, both from 0 to 1.
pub fn part_of([u0, v0, u1, v1]: [f32; 4], cut: [f32; 4]) -> [f32; 4] {
    let (u, v) = (|t| u0 + (u1 - u0) * t, |t| v0 + (v1 - v0) * t);
    [u(cut[0]), v(cut[1]), u(cut[2]), v(cut[3])]
}

/// What the interface is drawn with: the pictures and the frame, `dpi` pixels to a unit.
pub struct Pen<'a> {
    pub gfx: &'a mut Gfx,
    pub f: &'a mut Frame,
    pub dpi: f32,
}

/// Whether `p` is on what is at `at`, `size` big.
pub(crate) fn inside(p: Vec2, at: Vec2, size: Vec2) -> bool {
    p.cmpge(at).all() && p.cmplt(at + size).all()
}

impl<'a> Pen<'a> {
    pub fn new(gfx: &'a mut Gfx, f: &'a mut Frame, dpi: f32) -> Self {
        Self { gfx, f, dpi }
    }

    /// `v` on a whole pixel, unless all slides.
    pub fn snap(&self, v: f32) -> f32 {
        if self.f.sliding {
            return v;
        }
        (v * self.dpi).round() / self.dpi
    }

    pub fn text(&mut self, font: &Font, s: &str, at: Vec2, px: f32, color: [f32; 4]) {
        font.draw(self.gfx, self.f, s, at, px, color, self.dpi);
    }

    /// A plain rectangle.
    pub fn fill(&mut self, at: Vec2, size: Vec2, color: [f32; 4]) {
        fill(self.f, at, size, color);
    }

    /// A rectangle's 1 px outline.
    pub fn outline(&mut self, at: Vec2, size: Vec2, color: [f32; 4]) {
        let (at, size) = self.f.snap_rect(at, size);
        let width = self.f.hairline();
        let (across, down) = (Vec2::new(size.x, width), Vec2::new(width, size.y));
        self.fill(at, across, color);
        self.fill(at + Vec2::Y * (size.y - width), across, color);
        self.fill(at, down, color);
        self.fill(at + Vec2::X * (size.x - width), down, color);
    }

    /// What a box standing off the ground casts round it, more down and right: the light comes
    /// from the upper left, as on the orbs.
    pub fn shadow(&mut self, at: Vec2, size: Vec2) {
        const KEY: &str = "box shadow";
        /// Texels to a unit.
        const FINE: f32 = 2.0;
        const REACH: f32 = 13.0;
        const SIDE: u32 = (4.0 * REACH * FINE) as u32;
        if !self.gfx.has(KEY) {
            let pixels = (0..SIDE * SIDE).flat_map(|i| {
                let at = Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) + 0.5;
                let off = (at / FINE - 2.0 * REACH).abs() - REACH;
                let far = (off.max(Vec2::ZERO).length() / REACH).min(1.0);
                [0, 0, 0, (245.0 * (1.0 - far).powf(1.5)).round() as u8]
            });
            let pixels = pixels.collect();
            let (width, height) = (SIDE, SIDE);
            let shadow = Rgba {
                width,
                height,
                pixels,
            };
            self.gfx.upload(KEY, &shadow);
        }
        let at = at + Vec2::new(1.5, 2.5) - REACH;
        let size = size + 2.0 * REACH;
        let cap = (2.0 * REACH).min(size.min_element() / 2.0);
        let share = Vec2::splat(cap / (4.0 * REACH));
        self.nine(KEY, at, size, cap, share, WHITE);
    }

    /// The same for the part `uv` of a picture of any shape.
    pub fn cast(&mut self, path: &str, at: Vec2, size: Vec2, uv: [f32; 4]) {
        for (ring, reach, dark) in [(0.0, 1.2, 0.3), (0.5, 3.0, 0.17), (0.0, 5.2, 0.1)] {
            for i in 0..8 {
                let turn = (i as f32 + ring) * std::f32::consts::FRAC_PI_4;
                let off = Vec2::new(1.0, 1.8) + Vec2::from_angle(turn) * reach;
                self.f
                    .glyph(path, at + off, size, uv, [0.0, 0.0, 0.0, dark]);
            }
        }
    }

    /// A menu button's painted frame and its well at any size, `FRAME` wide.
    pub fn button_frame(&mut self, at: Vec2, size: Vec2, tint: [f32; 4]) {
        const CORNER: f32 = 7.0;
        if self.gfx.texture_size(EMPTY_BUTTON).is_some() {
            self.nine(EMPTY_BUTTON, at, size, CORNER, CORNER / BUTTON, tint);
        }
    }

    /// A picture stretched but for its corners, `cap` wide and `share` of the picture.
    fn nine(&mut self, path: &str, at: Vec2, size: Vec2, cap: f32, share: Vec2, tint: [f32; 4]) {
        let (from, to) = (self.f.snap_point(at), self.f.snap_point(at + size));
        let xs = [from.x, from.x + cap, to.x - cap, to.x];
        let ys = [from.y, from.y + cap, to.y - cap, to.y];
        let us = [0.0, share.x, 1.0 - share.x, 1.0];
        let vs = [0.0, share.y, 1.0 - share.y, 1.0];
        for (i, j) in (0..9).map(|n| (n % 3, n / 3)) {
            let at = Vec2::new(xs[i], ys[j]);
            let size = Vec2::new(xs[i + 1], ys[j + 1]) - at;
            let uv = [us[i], vs[j], us[i + 1], vs[j + 1]];
            self.f.quad(path, at, size, uv, tint);
        }
    }

    /// A box set into a window: darker, in a brass line.
    pub fn inset(&mut self, at: Vec2, size: Vec2) {
        self.fill(at, size, INSET);
        self.outline(at, size, BRASS_DARK);
    }

    /// Words over their black shadow, `drop` down and right.
    pub fn shaded(&mut self, font: &Font, s: &str, at: Vec2, drop: f32, px: f32, color: [f32; 4]) {
        self.text(font, s, at + drop, px, BLACK);
        self.text(font, s, at, px, color);
    }

    /// Words with a black edge `px` wide all round: `round` its corners too.
    pub fn edged(&mut self, font: &Font, s: &str, at: Vec2, px: f32, color: [f32; 4], round: bool) {
        for step in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            self.text(font, s, at + step, px, BLACK);
        }
        for step in [
            Vec2::ONE,
            -Vec2::ONE,
            Vec2::new(1.0, -1.0),
            Vec2::new(-1.0, 1.0),
        ] {
            if round {
                self.text(font, s, at + step, px, BLACK);
            }
        }
        self.text(font, s, at, px, color);
    }

    /// Text in a round, soft edge of the colour `edge`.
    pub fn ringed(
        &mut self,
        font: &Font,
        s: &str,
        at: Vec2,
        px: f32,
        color: [f32; 4],
        edge: [f32; 4],
    ) {
        for i in 0..8 {
            let off = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4) * 1.2;
            self.text(font, s, at + off, px, edge);
        }
        self.text(font, s, at, px, color);
    }

    /// A picture over a box, once it's loaded: false until then.
    pub fn picture(&mut self, path: &str, at: Vec2, size: Vec2) -> bool {
        self.tinted(path, at, size, WHITE)
    }

    pub fn tinted(&mut self, path: &str, at: Vec2, size: Vec2, tint: [f32; 4]) -> bool {
        let ready = self.gfx.texture_size(path).is_some();
        if ready {
            self.f.quad(path, at, size, WHOLE, tint);
        }
        ready
    }

    /// A picture stretched between its ends, each `cap` wide and `share` of the picture.
    pub fn stretched(&mut self, path: &str, at: Vec2, size: Vec2, cap: f32, share: f32) -> bool {
        let ready = self.gfx.texture_size(path).is_some();
        if ready {
            let (xs, us) = (
                [0.0, cap, size.x - cap, size.x],
                [0.0, share, 1.0 - share, 1.0],
            );
            for i in 0..3 {
                let part = Vec2::new(xs[i + 1] - xs[i], size.y);
                let uv = [us[i], 0.0, us[i + 1], 1.0];
                self.f.quad(path, at + Vec2::X * xs[i], part, uv, WHITE);
            }
        }
        ready
    }
}

/// A plain rectangle.
pub fn fill(f: &mut Frame, at: Vec2, size: Vec2, color: [f32; 4]) {
    f.quad("white", at, size, WHOLE, color);
}

/// A menu button's size, and the one with nothing in it.
pub const BUTTON: Vec2 = Vec2::new(51.0, 49.0);
pub const FRAME: f32 = 4.0;
pub const EMPTY_BUTTON: &str = "art/menu_empty.png";

/// A drag tab, a menu button's frame made narrow, with a move icon.
pub struct Grip {
    icon: Rgba,
}

impl Grip {
    /// Overlaps the first button's 1 px outer edge.
    const WIDTH: f32 = 27.0;
    pub const STEP: f32 = 26.0;

    pub fn new() -> Self {
        // With a 1 px shadow.
        let (w, h) = (17u32, 17u32);
        let mut pixels = vec![0; (w * h * 4) as usize];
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
        let put = |buf: &mut [u8], x: u32, y: u32, c: [u8; 4]| {
            let i = ((y * w + x) * 4) as usize;
            buf[i..i + 4].copy_from_slice(&c);
        };
        for (iy, row) in ICON.iter().enumerate() {
            for (ix, &ch) in row.iter().enumerate() {
                if ch == b'X' {
                    put(&mut pixels, ix as u32 + 1, iy as u32 + 1, [10, 16, 28, 255]);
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
                    put(&mut pixels, ix as u32, iy as u32, col);
                }
            }
        }
        Self {
            icon: Rgba {
                width: w,
                height: h,
                pixels,
            },
        }
    }

    pub fn draw(&self, pen: &mut Pen, at: Vec2) {
        if pen.gfx.texture_size(EMPTY_BUTTON).is_some() {
            let half = Vec2::new(Self::WIDTH / 2.0, BUTTON.y);
            let u = half.x / BUTTON.x;
            pen.f
                .quad(EMPTY_BUTTON, at, half, [0.0, 0.0, u, 1.0], WHITE);
            let right = at + Vec2::X * half.x;
            pen.f
                .quad(EMPTY_BUTTON, right, half, [1.0 - u, 0.0, 1.0, 1.0], WHITE);
        }
        if !pen.gfx.has("menu grip") {
            pen.gfx.upload("menu grip", &self.icon);
        }
        pen.f.quad(
            "menu grip",
            at + Vec2::new(6.0, 17.0),
            Vec2::splat(17.0),
            WHOLE,
            WHITE,
        );
    }
}

/// `label` left at `at` in brass, `value` in cream ending at `right`.
pub fn line(pen: &mut Pen, font: &Font, at: Vec2, right: f32, label: &str, value: &str) {
    let width = font.width(label, PX) + font.width(value, PX);
    let px = PX * ((right - at.x - 4.0) / width).clamp(0.0, 1.0);
    let at = at + Vec2::Y * ((PX - px) * 0.5);
    pen.text(font, label, at, px, BRASS);
    let x = right - font.width(value, px);
    pen.text(font, value, Vec2::new(x, at.y), px, CREAM);
}

pub const PILL_H: f32 = 22.0;
/// The corners of a button kept whole; its words come up to them.
const CAP: f32 = 7.0;

/// How a button looks: the client's normal, emboss, click and unclick pictures.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Up,
    /// Chosen, or under the mouse.
    On,
    Held,
    Off,
}

impl Look {
    pub fn held(held: bool) -> Self {
        if held { Self::Held } else { Self::Up }
    }
}

/// The client's button with a word on it, in any size.
pub struct Pill {
    font: Font,
    /// The button the mouse is on.
    pub under: Option<(Vec2, Vec2)>,
}

impl Pill {
    pub fn new(vfs: &Vfs) -> anyhow::Result<Self> {
        Ok(Self {
            font: Font::title(vfs)?,
            under: None,
        })
    }

    /// How wide a button for `label` needs to be.
    pub fn width(&self, label: &str) -> f32 {
        (self.font.width(label, TITLE_PX) + 2.0 * CAP).ceil()
    }

    /// Draws the button at `at`, at least `min` wide, and gives its size.
    pub fn show(&self, pen: &mut Pen, at: Vec2, min: f32, label: &str, look: Look) -> Vec2 {
        let size = Vec2::new(min.max(self.width(label)), PILL_H);
        self.draw_in(pen, (at, size), label, look);
        size
    }

    pub fn draw_in(&self, pen: &mut Pen, (at, size): (Vec2, Vec2), label: &str, look: Look) {
        let look = if look == Look::Up && self.under == Some((at, size)) {
            Look::On
        } else {
            look
        };
        // The words' colours are in linear light.
        let (art, color) = match look {
            Look::Up => ("art/button.png", [0.930, 0.730, 0.402, 1.0]),
            Look::On => ("art/button_over.png", [0.0, 0.009, 0.013, 1.0]),
            Look::Held => ("art/button_down.png", [0.202, 0.262, 0.332, 1.0]),
            Look::Off => ("art/button_off.png", [0.730, 0.730, 0.730, 1.0]),
        };
        if let Some(whole) = pen.gfx.texture_size(art) {
            let cap = CAP / PILL_H * whole.y / whole;
            pen.nine(art, at, size, CAP, cap, WHITE);
        }
        let px = (TITLE_PX * size.y / PILL_H).min(17.0);
        let px = self.font.fit(label, size.x - 2.0 * CAP, px);
        let middle = at + size / 2.0 - self.font.ink_center(label, px, pen.dpi);
        let to = pen.f.snap_point(middle);
        if look == Look::On {
            // Twice, or its thin strokes let the bright glass through.
            pen.text(&self.font, label, to, px, color);
        } else {
            let shade = [0.0, 0.0, 0.0, 0.75];
            pen.text(&self.font, label, to + 1.0, px, shade);
        }
        pen.text(&self.font, label, to, px, color);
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

/// AzureShield's water, which a shield over life is made of.
const SHIELD_WATER: &str = "c3/effect/other/sscs_htsd_app/13.dds";

/// The shield over life: a crescent as wide as it was big when cast, against full life, which
/// blows then narrow.
#[derive(Default)]
struct OrbShield {
    left: u32,
    /// How wide a point of it is.
    point: f32,
    width: f32,
    /// 1 while it holds, more just after a cast or a blow, and none once it's gone.
    glow: f32,
}

impl OrbShield {
    fn update(&mut self, left: u32, max_hp: u32, dt: f32) {
        if left > self.left {
            let share = left as f32 / max_hp.max(1) as f32;
            self.point = (0.26 + 0.6 * share.min(1.0)) / left as f32;
            self.glow = 2.0;
        } else if left < self.left {
            self.glow = self.glow.max(1.7);
        }
        self.left = left;
        let holds = if left > 0 { 1.0 } else { 0.0 };
        self.width += (left as f32 * self.point - self.width) * (1.0 - (-7.0 * dt).exp());
        self.glow += (holds - self.glow) * (1.0 - (-4.0 * dt).exp());
    }
}

/// Life and mana globes, shaded on the GPU (`fs_orb`), each in our own ring, lit and casting
/// its shadow.
pub struct Orbs {
    /// The ring and its shadow, painted while the rest of the game loads.
    art: Option<std::thread::JoinHandle<[Rgba; 2]>>,
    life: OrbFluid,
    mana: OrbFluid,
    shield: OrbShield,
    last_ms: Option<f64>,
}

impl Orbs {
    pub fn new(vfs: &tq::Vfs) -> anyhow::Result<Self> {
        Ok(Self {
            // A browser draws none, and has no threads.
            art: if cfg!(target_arch = "wasm32") {
                None
            } else {
                let ring = vfs.read("art/orb_frame.png");
                let ring = ring.context("no art/orb_frame.png in the pack (cargo run -p pack)")?;
                Some(std::thread::spawn(|| Self::paint(ring)))
            },
            life: OrbFluid::new(),
            mana: OrbFluid::new(),
            shield: OrbShield::default(),
            last_ms: None,
        })
    }

    /// The ring and its shadow, from the ring's picture, a PNG.
    fn paint(ring: Vec<u8>) -> [Rgba; 2] {
        let ring = image::load_from_memory(&ring).expect("the orbs' ring");
        let ring = ring.into_rgba8();
        let mut ring = Rgba {
            width: ring.width(),
            height: ring.height(),
            pixels: ring.into_raw(),
        };
        if ring.width > 512 && ring.height > 512 {
            ring = half_rgba(&ring);
        }
        [light_brass(&ring), brass_shadow(&ring)]
    }

    /// Moves both liquids and the shield on to `now` (ms).
    pub fn update(&mut self, (hp, max_hp): (u32, u32), shield: u32, mp_ratio: f32, now: f64) {
        let dt = self
            .last_ms
            .map_or(0.0, |prev| ((now - prev) / 1000.0) as f32);
        self.last_ms = Some(now);
        self.life.update(hp as f32 / max_hp.max(1) as f32, dt);
        self.shield.update(shield, max_hp, dt.clamp(0.0, 0.1));
        self.mana.update(mp_ratio, dt);
    }

    /// Reddens the edges of a screen of `size` while life is low, in time with a heart, and as a
    /// blow takes much of it.
    pub fn danger(&self, pen: &mut Pen, size: Vec2, now: f64) {
        const LOW: f32 = 0.3;
        const BEAT_MS: f64 = 1000.0;
        let life = &self.life;
        if life.level <= 0.0 {
            return;
        }
        let beat = (-4.0 * (now / BEAT_MS).fract() as f32).exp();
        let low = crate::smoothstep(LOW, 0.05, life.level) * (0.45 + 0.4 * beat);
        let blow = 0.8 * crate::smoothstep(0.06, 0.4, life.trail - life.level);
        let alpha = low.max(blow);
        if alpha <= 0.01 {
            return;
        }
        if !pen.gfx.has("danger") {
            const SIDE: u32 = 128;
            let pixels = (0..SIDE * SIDE).flat_map(|i| {
                let at = Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) + 0.5;
                let off = (at / (SIDE as f32 / 2.0) - 1.0).abs();
                let far = (off.x.powi(4) + off.y.powi(4)).powf(0.25);
                let edge = crate::smoothstep(0.8, 1.2, far);
                [255, 255, 255, (255.0 * edge).round() as u8]
            });
            let pixels = pixels.collect();
            pen.gfx.upload(
                "danger",
                &Rgba {
                    width: SIDE,
                    height: SIDE,
                    pixels,
                },
            );
        }
        pen.f
            .quad("danger", Vec2::ZERO, size, WHOLE, [0.22, 0.0, 0.0, alpha]);
    }

    /// The orb whose ring's picture has its corner at `at`, `ORB_SIDE` across.
    pub fn draw(&mut self, pen: &mut Pen, at: Vec2, mana: bool, now: f64) {
        if let Some(art) = self.art.take() {
            let [ring, shadow] = art.join().expect("the orbs' art");
            pen.gfx.upload("orb ring", &ring);
            pen.gfx.upload("orb shadow", &shadow);
        }
        let r = GLOBE_R * ORB_SIDE;
        let fluid = if mana { &self.mana } else { &self.life };
        let t = ((now / 1000.0) % 3600.0) as f32;
        let signed_t = if mana { -(t + 1.0) } else { t };
        pen.f.orb(
            at + HOLE_CENTRE * ORB_SIDE - Vec2::splat(r),
            Vec2::splat(2.0 * r),
            [fluid.level, fluid.trail, fluid.slosh, signed_t],
        );
        let size = Vec2::splat(ORB_SIDE);
        pen.f.quad(
            "orb shadow",
            at - size * SHADOW_PAD,
            size * (1.0 + 2.0 * SHADOW_PAD),
            WHOLE,
            WHITE,
        );
        let shield = &self.shield;
        if !mana && shield.glow > 0.01 && pen.gfx.texture_size(SHIELD_WATER).is_some() {
            pen.f.orb_shield(
                SHIELD_WATER,
                at + HOLE_CENTRE * ORB_SIDE - Vec2::splat(r),
                Vec2::splat(2.0 * r),
                [shield.width, t, shield.glow],
            );
        }
        pen.f.quad("orb ring", at, size, WHOLE, WHITE);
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
    let soft = blur(&alpha, stride, texels(14.0, w));
    let wide = blur(&alpha, stride, texels(46.0, w));
    let (ox, oy) = (texels(12.0, w), texels(24.0, w));
    let mut out = Vec::with_capacity(stride * rows * 4);
    for y in 0..rows {
        for x in 0..stride {
            let off = (Vec2::new(x as f32, y as f32) + 0.5 - pad as f32) / w as f32 - HOLE_CENTRE;
            let depth = (HOLE_R - off.length()) / HOLE_R;
            let cast = if x >= ox && y >= oy {
                soft[(y - oy) * stride + x - ox] * 0.92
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
