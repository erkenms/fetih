//! A map's air (`data::Air`): haze and the ground's shadow over its back layers, so the ground
//! stands off them, and glades where sunbeams break through, pollen drifting in them at three
//! depths. All of it drawn from textures made here.

use data::Air;
use glam::Vec2;
use tq::tex::Rgba;

use crate::gfx::{Frame, Gfx, Soft, Vertex};

const HAZE: &str = "air haze";
const BEAM: &str = "air beam";
const MOTE: &str = "air mote";
const BOKEH: &str = "air bokeh";
const GLOW: &str = "air glow";
const DUSK: &str = "air dusk";

/// Sunlight's colour.
const SUN: [f32; 3] = [1.0, 0.86, 0.58];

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
const NEAR: Depth = Depth {
    follow: 1.7,
    scale: 1.7,
};

/// A glade's sunbeam, around the glade in its own units.
struct Beam {
    top: Vec2,
    dir: Vec2,
    length: f32,
    width: f32,
    power: f32,
}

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
        0.78 + 0.22 * (0.6 * (t * 0.21).sin() + 0.4 * (t * 0.077 + 1.3).sin()).clamp(-1.0, 1.0)
    }

    fn beams(&self) -> Vec<Beam> {
        let down = Vec2::from_array(self.air.sun).normalize_or(Vec2::Y);
        let across = down.perp();
        (0..8)
            .map(|i| {
                let h = |k| hash(i, k);
                let sway = 0.035 * (self.t * (0.11 + 0.06 * h(1)) + 6.28 * h(2)).sin();
                let dir = Vec2::from_angle(sway).rotate(down);
                let length = 1100.0 + 700.0 * h(3);
                let through = across * (h(4) - 0.5) * 900.0;
                let breath = (self.t * (0.25 + 0.35 * h(5)) + 6.28 * h(6)).sin() * 0.5 + 0.5;
                Beam {
                    top: through - dir * length * 0.62,
                    dir,
                    length,
                    width: 70.0 + 210.0 * h(7) * h(7),
                    power: (0.14 + 0.24 * h(8)) * (0.5 + 0.5 * breath) * self.sunshine(),
                }
            })
            .collect()
    }

    /// How much sunbeam lights the point `p` around a glade.
    fn sunlit(beams: &[Beam], p: Vec2) -> f32 {
        beams
            .iter()
            .map(|b| {
                let along = (p - b.top).dot(b.dir) / b.length;
                let off = (p - b.top).perp_dot(b.dir).abs() / (b.width * (0.35 + 0.3 * along));
                if !(0.05..1.0).contains(&along) {
                    return 0.0;
                }
                (-off * off).exp() * (1.0 - along) * b.power * 5.0
            })
            .sum::<f32>()
            .min(1.6)
    }
}

/// Over the back layers, under the ground: haze, the sun behind the canopy, the far beams and
/// pollen.
pub fn behind(gfx: &mut Gfx, f: &mut Frame, sky: &Sky) {
    make(gfx);
    let h = sky.air.haze;
    f.soft(HAZE, Soft::Over, &quad(rect(sky.min, sky.max - sky.min), h));
    let beams = sky.beams();
    for &glade in &sky.glades {
        let at = sky.place(glade, FAR);
        let down = Vec2::from_array(sky.air.sun).normalize_or(Vec2::Y);
        let source = at - down * 900.0 * FAR.scale;
        let glow = Vec2::new(1300.0, 950.0) * FAR.scale;
        let warm = sky.sunshine() * 0.38;
        add(f, GLOW, rect(source - glow / 2.0, glow), tint(SUN, warm));
        draw_beams(f, sky, &beams[..6], at, FAR.scale, 2.2);
        motes(f, sky, &beams, glade, FAR, 110, (5.0, 9.0), 1.1, MOTE);
    }
}

/// The ground's soft shadow on the back layers, taps of each ground tile around where the sun
/// casts it. Drawn before the tiles, so only its edges show.
pub fn shade(f: &mut Frame, air: &Air, tiles: &[(&str, Vec2, Vec2, [f32; 4])]) {
    if air.shade <= 0.0 {
        return;
    }
    let cast = Vec2::from_array(air.sun).normalize_or(Vec2::Y) * 40.0;
    // A sunflower spiral of slightly blurred copies blends into one soft edge. More blur would
    // step where tiles meet, as each tile's mips end at its edge.
    const TAPS: usize = 12;
    let a = 1.0 - (1.0 - air.shade).powf(1.0 / TAPS as f32);
    let mut verts = Vec::with_capacity(TAPS * 4);
    for &(path, at, size, uv) in tiles {
        verts.clear();
        for i in 0..TAPS {
            let tap =
                Vec2::from_angle(i as f32 * 2.4) * 150.0 * ((i as f32 + 0.5) / TAPS as f32).sqrt();
            let corners = rect(at + cast + tap, size);
            verts.extend((0..4).map(|k| {
                let (x, y) = [(0, 1), (2, 1), (2, 3), (0, 3)][k];
                Vertex {
                    pos: [corners[k].x, corners[k].y, 0.0],
                    uv: [uv[x], uv[y]],
                    color: [1.5, 0.0, 0.0, a],
                }
            }));
        }
        f.soft(path, Soft::Shadow, &verts);
    }
}

/// On the ground, under who stands on it: where the beams land.
pub fn on_ground(f: &mut Frame, sky: &Sky) {
    let down = Vec2::from_array(sky.air.sun).normalize_or(Vec2::Y);
    for &glade in &sky.glades {
        let at = glade + down * 30.0;
        let pool = Vec2::new(620.0, 260.0);
        let flicker = 0.9 + 0.1 * (sky.t * 1.7).sin() * (sky.t * 0.63).sin();
        let a = 0.5 * sky.sunshine() * flicker;
        add(f, GLOW, rect(at - pool / 2.0, pool), tint(SUN, a));
        let core = pool * 0.45;
        add(
            f,
            GLOW,
            rect(at - core / 2.0, core),
            tint([1.0, 0.95, 0.8], a),
        );
    }
}

/// Over everything in the world: beams in the air before it, pollen around and before the
/// heroes, and the edges of the view darkened near a glade.
pub fn before(gfx: &mut Gfx, f: &mut Frame, sky: &Sky) {
    make(gfx);
    let beams = sky.beams();
    let mut near = 0.0f32;
    for &glade in &sky.glades {
        draw_beams(f, sky, &beams[..3], glade, GROUND.scale, 1.5);
        motes(f, sky, &beams, glade, GROUND, 140, (6.0, 13.0), 1.4, MOTE);
        motes(f, sky, &beams, glade, NEAR, 12, (36.0, 96.0), 0.2, BOKEH);
        near = near.max(1.0 - smooth(900.0, 2400.0, glade.distance(sky.mid())));
    }
    if near > 0.0 {
        let corners = rect(sky.min, sky.max - sky.min);
        f.soft(
            DUSK,
            Soft::Over,
            &quad(corners, [0.0, 0.0, 0.0, 0.5 * near]),
        );
    }
}

fn draw_beams(f: &mut Frame, sky: &Sky, beams: &[Beam], at: Vec2, scale: f32, power: f32) {
    let mut verts = Vec::new();
    for b in beams {
        let top = at + b.top * scale;
        let bottom = top + b.dir * b.length * scale;
        let side = b.dir.perp() * b.width * scale / 2.0;
        let corners = [
            top - side * 0.7,
            top + side * 0.7,
            bottom + side * 1.3,
            bottom - side * 1.3,
        ];
        let lo = corners.into_iter().reduce(Vec2::min).unwrap();
        let hi = corners.into_iter().reduce(Vec2::max).unwrap();
        if lo.cmpgt(sky.max).any() || hi.cmplt(sky.min).any() {
            continue;
        }
        verts.extend(quad(corners, tint(SUN, b.power * power)));
    }
    batch(f, BEAM, &verts);
}

/// Pollen at `depth`: each mote wanders on the wind through a box around the glade, wrapping,
/// faint at the box's edges, twinkling, and bright where a beam catches it.
#[allow(clippy::too_many_arguments)]
fn motes(
    f: &mut Frame,
    sky: &Sky,
    beams: &[Beam],
    glade: Vec2,
    depth: Depth,
    count: u32,
    size: (f32, f32),
    alpha: f32,
    texture: &str,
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
        let lit = Sky::sunlit(beams, local);
        let twinkle = 0.45 + 0.55 * ((t * (1.1 + 2.2 * h(9)) + 6.28 * h(10)).sin() * 0.5 + 0.5);
        let a = alpha * edge * twinkle * (0.3 + 1.5 * lit) * sky.sunshine();
        if a < 0.004 {
            continue;
        }
        let side = (size.0 + (size.1 - size.0) * h(11)) * (0.85 + 0.3 * lit.min(1.0));
        let p = at + local * depth.scale;
        // Out of focus, only sunlit motes keep their glow.
        let a = if texture == BOKEH {
            a * lit.min(1.0)
        } else {
            a
        };
        let color = tint([1.0, 0.82 + 0.12 * h(12), 0.5 + 0.3 * h(13)], a);
        for (c, uv) in [
            (Vec2::new(-0.5, -0.5), [0.0, 0.0]),
            (Vec2::new(0.5, -0.5), [1.0, 0.0]),
            (Vec2::new(0.5, 0.5), [1.0, 1.0]),
            (Vec2::new(-0.5, 0.5), [0.0, 1.0]),
        ] {
            let q = p + c * side;
            verts.push(Vertex {
                pos: [q.x, q.y, 0.0],
                uv,
                color,
            });
        }
    }
    batch(f, texture, &verts);
}

/// Additive quads, four corners each.
fn batch(f: &mut Frame, texture: &str, verts: &[Vertex]) {
    f.soft(texture, Soft::Light, verts);
}

fn add(f: &mut Frame, texture: &str, corners: [Vec2; 4], color: [f32; 4]) {
    batch(f, texture, &quad(corners, color));
}

/// A quad's corners showing the whole texture.
fn quad(corners: [Vec2; 4], color: [f32; 4]) -> [Vertex; 4] {
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    std::array::from_fn(|i| Vertex {
        pos: [corners[i].x, corners[i].y, 0.0],
        uv: uvs[i],
        color,
    })
}

fn rect(at: Vec2, size: Vec2) -> [Vec2; 4] {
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
    // Soft across with fine streaks, fading in at the top and slowly out down its length.
    gfx.upload(
        BEAM,
        &paint(128, 512, |u, v| {
            let x = (u - 0.5) * 2.0;
            let across = 0.55 * (1.0 - x * x).max(0.0).powi(2) + 0.45 * (-(x * 3.2).powi(2)).exp();
            let streaks = (0..4)
                .map(|k| ((u * (1.5 + 1.3 * k as f32) + hash(k, 1)) * 6.28).sin())
                .sum::<f32>()
                / 4.0;
            let along = smooth(0.0, 0.14, v) * (1.0 - v).powf(1.4);
            [1.0, 1.0, 1.0, across * along * (0.72 + 0.28 * streaks)]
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
    // Out of focus, as a lens draws it: an even disc with a brighter rim.
    gfx.upload(
        BOKEH,
        &paint(96, 96, |u, v| {
            let r = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
            let disc = 1.0 - smooth(0.82, 0.98, r);
            [1.0, 1.0, 1.0, disc * (0.55 + 0.45 * smooth(0.55, 0.88, r))]
        }),
    );
    gfx.upload(
        GLOW,
        &paint(128, 128, |u, v| {
            let r = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
            [
                1.0,
                1.0,
                1.0,
                (-(r * 2.0).powi(2)).exp() * (1.0 - smooth(0.85, 1.0, r)),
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
