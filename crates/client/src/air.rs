//! A map's air (`data::Air`): over its back layers, haze, light streaming from the art's bright
//! gaps and the ground's shadow, so the ground stands off them; pollen drifting in glades, far
//! behind the ground and around who stands on it.

use data::Air;
use glam::Vec2;
use tq::tex::Rgba;

use crate::gfx::{Frame, Gfx, Soft, Vertex};

const HAZE: &str = "air haze";
const MOTE: &str = "air mote";
const DUSK: &str = "air dusk";

/// What light streaming from the art takes on: its own colour, a little warmer.
const LIGHT: [f32; 3] = [1.0, 0.96, 0.86];

/// A ground tile or back tile as drawn: texture, top-left, size, uv.
pub type Tile<'a> = (&'a str, Vec2, Vec2, [f32; 4]);

/// A depth: how far it follows the view, and how large it draws the glade.
#[derive(Clone, Copy)]
struct Depth {
    follow: f32,
    scale: f32,
}

const FAR: Depth = Depth {
    follow: 0.55,
    scale: 1.4,
};
const GROUND: Depth = Depth {
    follow: 1.0,
    scale: 1.0,
};

/// What a frame needs to place the air: the view and the time.
pub struct Sky<'a> {
    pub air: &'a Air,
    pub glades: Vec<Vec2>,
    pub min: Vec2,
    pub max: Vec2,
    /// Seconds.
    pub t: f32,
}

impl Sky<'_> {
    fn mid(&self) -> Vec2 {
        (self.min + self.max) / 2.0
    }

    /// Where a glade at `at` sits at `depth`.
    fn place(&self, at: Vec2, depth: Depth) -> Vec2 {
        self.mid() + (at - self.mid()) * depth.follow
    }

    /// Passing clouds: how much sun gets through now.
    fn sunshine(&self) -> f32 {
        let t = self.t;
        0.75 + 0.25 * (0.6 * (t * 0.21).sin() + 0.4 * (t * 0.077 + 1.3).sin()).clamp(-1.0, 1.0)
    }

    fn down(&self) -> Vec2 {
        Vec2::from_array(self.air.sun).normalize_or(Vec2::Y)
    }
}

/// Over the back layers, under the ground: haze, then light streaming from the back tiles'
/// bright parts away from `sun`, a point far up the light, then far pollen.
pub fn behind(gfx: &mut Gfx, f: &mut Frame, sky: &Sky, backs: &[Tile], sun: Vec2) {
    make(gfx);
    f.soft(
        HAZE,
        Soft::Over,
        &quad(rect(sky.min, sky.max - sky.min), sky.air.haze),
    );
    // The point sways a little, so the light shifts as leaves move in the wind.
    let sun = sun + sky.down().perp() * 260.0 * (sky.t * 0.05).sin() * (sky.t * 0.031 + 1.0).sin();
    // Each copy a little longer than the last, about 22 px apart at the view's middle, so
    // they blend into one streak.
    const COPIES: u32 = 16;
    let step = 22.0 / sun.distance(sky.mid()).max(1.0);
    let mut verts = Vec::with_capacity((COPIES as usize + 4) * 4);
    for &(path, at, size, uv) in backs {
        verts.clear();
        // A few copies up the light too, so streaks start softly at what lights them.
        for k in -3..=COPIES as i32 {
            let stretch = 1.0 + step * k as f32;
            let fade =
                1.0 - k.unsigned_abs() as f32 / (COPIES + 1) as f32 - 0.15 * (k < 0) as u8 as f32;
            let color = tint(LIGHT, 5.0 * fade * fade * sky.sunshine() / COPIES as f32);
            let corners = rect(sun + (at - sun) * stretch, size * stretch);
            verts.extend(tile_quad(corners, uv, color));
        }
        f.soft(path, Soft::Rays, &verts);
    }
    for &glade in &sky.glades {
        motes(f, sky, glade, FAR, 90, (4.0, 8.0), 0.8);
    }
}

/// The ground's soft shadow on the back layers, a sunflower spiral of blurred copies of each
/// ground tile around where the sun casts it. Drawn before the tiles, so only its edges show.
/// Each tile's mips end at its edge, so a copy steps where tiles meet; spread over the copies,
/// those steps fade out.
pub fn shade(f: &mut Frame, air: &Air, tiles: &[Tile]) {
    if air.shade <= 0.0 {
        return;
    }
    let cast = Vec2::from_array(air.sun).normalize_or(Vec2::Y) * 40.0;
    const TAPS: usize = 12;
    let a = 1.0 - (1.0 - air.shade).powf(1.0 / TAPS as f32);
    let mut verts = Vec::with_capacity(TAPS * 4);
    for &(path, at, size, uv) in tiles {
        verts.clear();
        for i in 0..TAPS {
            let tap =
                Vec2::from_angle(i as f32 * 2.4) * 150.0 * ((i as f32 + 0.5) / TAPS as f32).sqrt();
            verts.extend(tile_quad(
                rect(at + cast + tap, size),
                uv,
                [3.0, 0.0, 0.0, a],
            ));
        }
        f.soft(path, Soft::Shadow, &verts);
    }
}

/// Over everything in the world: pollen around who stands in a glade, and the edges of the view
/// darkened near one.
pub fn before(f: &mut Frame, sky: &Sky) {
    let mut near = 0.0f32;
    for &glade in &sky.glades {
        motes(f, sky, glade, GROUND, 120, (5.0, 11.0), 1.0);
        near = near.max(1.0 - smooth(900.0, 2400.0, glade.distance(sky.mid())));
    }
    if near > 0.0 {
        let corners = rect(sky.min, sky.max - sky.min);
        f.soft(
            DUSK,
            Soft::Over,
            &quad(corners, [0.0, 0.0, 0.0, 0.35 * near]),
        );
    }
}

/// Pollen at `depth`: each mote wanders on the wind through a box around the glade, wrapping,
/// faint at the box's edges and twinkling as it turns in the light.
fn motes(
    f: &mut Frame,
    sky: &Sky,
    glade: Vec2,
    depth: Depth,
    count: u32,
    size: (f32, f32),
    alpha: f32,
) {
    let t = sky.t;
    let room = Vec2::new(2200.0, 1500.0);
    let at = sky.place(glade, depth);
    let seed = (depth.follow * 100.0) as u32;
    let mut verts = Vec::new();
    for i in 0..count {
        let h = |k| hash(i + seed * 1000, k);
        let wind = Vec2::new(14.0 + 10.0 * h(1), -8.0 - 10.0 * h(2));
        let wander = Vec2::new(
            (t * (0.3 + 0.5 * h(3)) + 6.28 * h(4)).sin() * 46.0,
            (t * (0.22 + 0.4 * h(5)) + 6.28 * h(6)).sin() * 30.0,
        );
        let base = Vec2::new(h(7), h(8)) * room;
        let local = (base + wind * t + wander).rem_euclid(room) - room / 2.0;
        let edge = 1.0 - smooth(0.5, 1.0, (local / (room / 2.0)).length());
        let twinkle = (t * (1.1 + 2.2 * h(9)) + 6.28 * h(10)).sin() * 0.5 + 0.5;
        let a = alpha * edge * (0.25 + 0.75 * twinkle * twinkle) * sky.sunshine();
        if a < 0.004 {
            continue;
        }
        let side = size.0 + (size.1 - size.0) * h(11);
        let p = at + local * depth.scale - Vec2::splat(side / 2.0);
        let color = tint([1.0, 0.85 + 0.1 * h(12), 0.55 + 0.25 * h(13)], a);
        verts.extend(quad(rect(p, Vec2::splat(side)), color));
    }
    f.soft(MOTE, Soft::Light, &verts);
}

/// A tile's quad at `corners`, showing `uv` (u0, v0, u1, v1).
pub fn tile_quad(corners: [Vec2; 4], uv: [f32; 4], color: [f32; 4]) -> [Vertex; 4] {
    let uvs = [
        [uv[0], uv[1]],
        [uv[2], uv[1]],
        [uv[2], uv[3]],
        [uv[0], uv[3]],
    ];
    std::array::from_fn(|i| Vertex {
        pos: [corners[i].x, corners[i].y, 0.0],
        uv: uvs[i],
        color,
    })
}

/// A quad's corners showing the whole texture.
pub fn quad(corners: [Vec2; 4], color: [f32; 4]) -> [Vertex; 4] {
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    std::array::from_fn(|i| Vertex {
        pos: [corners[i].x, corners[i].y, 0.0],
        uv: uvs[i],
        color,
    })
}

pub fn rect(at: Vec2, size: Vec2) -> [Vec2; 4] {
    [at, at + Vec2::X * size.x, at + size, at + Vec2::Y * size.y]
}

fn tint(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A steady random number in `0..1` for `(i, k)`.
fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}

fn make(gfx: &mut Gfx) {
    if gfx.has(HAZE) {
        return;
    }
    // Thicker low down, where the view looks deepest into the wood.
    gfx.upload(
        HAZE,
        &paint(4, 256, |_, v| {
            [1.0, 1.0, 1.0, (0.45 + 0.9 * v.powf(1.6)).min(1.0)]
        }),
    );
    gfx.upload(
        MOTE,
        &paint(32, 32, |u, v| {
            let r = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
            [
                1.0,
                1.0,
                1.0,
                (-(r * 2.6).powi(2)).exp() + 0.25 * (-(r * 1.2).powi(2)).exp(),
            ]
        }),
    );
    gfx.upload(
        DUSK,
        &paint(128, 128, |u, v| {
            let r = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
            [0.0, 0.0, 0.0, smooth(0.55, 1.45, r)]
        }),
    );
}

fn paint(w: u32, h: u32, at: impl Fn(f32, f32) -> [f32; 4]) -> Rgba {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            pixels.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    Rgba {
        width: w,
        height: h,
        pixels,
    }
}
