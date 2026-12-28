//! Ape City's arrival: the ground left behind cracks into slabs that drop into the void its
//! canyons stand over, down to the one the hero is on, and the city's own rise out of it and
//! lock around them. Each slab is the finished world as painted (`gfx::FINISH`'s `fs_slab`) on
//! a lump of cliff; the void behind them is `chasm` there.

use std::collections::HashMap;
use std::f32::consts::TAU;

use glam::{IVec2, Quat, Vec2, Vec3};

use crate::air::{hash, smooth};

/// A slab's corner: clip x, y and w; the painted pixel, or on cliff how far around and down;
/// px from the rim, light, haze and alpha; how loose it is, 0 to 1, or more while it turns into
/// other ground; and which way it faces. What isn't a slab's top has its own rim: `CLIFF`,
/// `EMBER` or `DUST`, the last two squares from -1 to 1.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Corner {
    pub at: [f32; 3],
    pub painted: [f32; 2],
    pub lit: [f32; 4],
    pub loose: f32,
    pub normal: [f32; 3],
}

const CLIFF: f32 = -1.0;
const EMBER: f32 = -2.0;
const DUST: f32 = -3.0;

/// What's far down the void, then the slabs of the view left behind, those of the new one, and
/// what flies before them all; each starts at `starts`.
#[derive(Default)]
pub struct Slabs {
    pub corners: Vec<Corner>,
    pub starts: [u32; 3],
}

struct Rim {
    /// Rim points relative to `cut.land`.
    pts: Vec<Vec2>,
    /// Cumulative edge length around the rim (`pts.len() + 1`).
    around: Vec<f32>,
    /// Minimum distance from site to rim.
    inner: f32,
    /// Maximum distance from site to rim (for frustum culling).
    outer: f32,
}

/// Slabs' rims from where the hero landed, kept while the ground is cut the same.
#[derive(Default)]
pub struct Rims {
    unit: f32,
    rims: HashMap<IVec2, Rim>,
}

impl Rims {
    fn of(&mut self, cut: Cut, id: IVec2) -> &Rim {
        if self.unit != cut.unit {
            self.unit = cut.unit;
            self.rims.clear();
        }
        let home = Cut {
            land: Vec2::ZERO,
            ..cut
        };
        self.rims.entry(id).or_insert_with(|| {
            let pts = outline(home, id);
            let mid = site(home, id);
            let n = pts.len();
            let mut around = Vec::with_capacity(n + 1);
            let mut acc = 0.0;
            let mut inner = f32::MAX;
            let mut outer = 0.0f32;
            for i in 0..n {
                around.push(acc);
                let d = pts[i].distance(mid);
                inner = inner.min(d);
                outer = outer.max(d);
                acc += pts[i].distance(pts[(i + 1) % n]);
            }
            around.push(acc);
            Rim {
                pts,
                around,
                inner,
                outer,
            }
        })
    }
}

/// Ground cut up around where the hero landed: that point and a slab's width, in screen px.
#[derive(Clone, Copy)]
pub struct Cut {
    pub land: Vec2,
    pub unit: f32,
}

/// Times since the hero landed, in ms that `air::RUSH` shortens.
#[derive(Clone, Copy)]
pub struct Times {
    pub now: f64,
    /// When the new ground starts to come.
    pub opens: f64,
    /// When it has all come.
    pub whole: f64,
}

/// The way down on screen, z into it: the view looks down at a slant, as the client's does.
const DOWN: Vec3 = Vec3::new(0.0, 0.48, 0.88);
/// The way a slab's cliff hangs, turned to the lens enough to be seen, as the map's own are.
const HANG: Vec3 = Vec3::new(0.0, 0.80, 0.60);
const TO_SUN: Vec3 = Vec3::new(-0.52, -0.55, -0.65);
/// Views' heights a second, a second.
const GRAVITY: f32 = 7.0;

/// How a slab stands: views' heights below its place, and turned.
#[derive(Clone, Copy)]
struct Pose {
    fall: f32,
    turn: Quat,
    haze: f32,
    alpha: f32,
    loose: f32,
}

/// How long the hero's slab takes to burn from the old ground to the new.
const BURN: f32 = 300.0;

/// The camera: drawn back, in views' heights, while the ground is away, and shaken as it goes
/// and as it locks.
#[derive(Clone, Copy)]
struct Lens {
    size: Vec2,
    mid: Vec2,
    inv_mid: Vec2,
    inv_depth: f32,
    back: f32,
    pan: Vec2,
    shake: Vec2,
    roll: Vec2,
}

impl Lens {
    fn new(size: Vec2, times: Times) -> Self {
        let (now, opens) = (times.now as f32, times.opens as f32);
        let end = times.whole as f32;
        let out = smooth(180.0, 900.0, now) * (1.0 - smooth(opens + 250.0, end - 260.0, now));
        let hard = smooth(0.0, 60.0, now) * (1.0 - smooth(120.0, 330.0, now))
            + 0.8 * smooth(240.0, 480.0, now) * (1.0 - smooth(600.0, opens, now))
            + 0.55
                * smooth(opens + 330.0, opens + 600.0, now)
                * (1.0 - smooth(end - 700.0, end - 200.0, now));
        let sway = |a: f32, b: f32| (now * a).sin() * 0.6 + (now * b + 1.7).sin() * 0.4;
        let mid = size * 0.5;
        Self {
            size,
            mid,
            inv_mid: mid.recip(),
            inv_depth: 1.0 / (size.y * 1.1),
            back: 0.26 * out / 1.1,
            pan: Vec2::ZERO,
            shake: Vec2::new(sway(0.071, 0.113), sway(0.083, 0.127)) * 0.0045 * hard * size.y,
            roll: Vec2::from_angle(
                0.004 * hard * sway(0.047, 0.091) + 0.022 * out * (now * 0.0011).sin(),
            ),
        }
    }

    #[inline]
    fn clip(&self, p: Vec3) -> [f32; 3] {
        let w = (1.0 + p.z * self.inv_depth + self.back).max(0.08);
        let at = (self.roll.rotate(p.truncate() + self.pan - self.mid) + self.shake) * self.inv_mid;
        [at.x, -at.y, w]
    }

    #[inline]
    fn visible(&self, p: Vec3, radius: f32) -> bool {
        let [x, y, w] = self.clip(p);
        let pad = Vec2::splat(radius) * self.inv_mid;
        x.abs() <= w + pad.x && y.abs() <= w + pad.y
    }
}

#[inline]
fn faces_clip(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> bool {
    let a = Vec2::new(a[0], -a[1]) / a[2];
    let b = Vec2::new(b[0], -b[1]) / b[2];
    let c = Vec2::new(c[0], -c[1]) / c[2];
    (b - a).perp_dot(c - a) > 0.0
}

/// `hero` is where the hero is on the new ground; `hold`, whether there's a view left behind to
/// break up.
pub fn slabs(
    size: Vec2,
    old: Cut,
    new: Cut,
    hero: Vec2,
    times: Times,
    hold: bool,
    rims: &mut Rims,
) -> Slabs {
    let lens = Lens::new(size, times);
    let mut out = Slabs {
        corners: Vec::with_capacity(24_000),
        starts: [0; 3],
    };
    let now = times.now as f32;
    drifting(&lens, new.unit, times, &mut out.corners);
    out.starts[0] = out.corners.len() as u32;
    let since = (times.now - times.opens) as f32;
    if hold {
        let burnt = since >= BURN;
        let pose = |id: IVec2, r: f32| breaking(id, r, now).filter(|_| id != IVec2::ZERO || !burnt);
        // Under a hero who has moved, the old ground slides to where the new comes up.
        let lens = Lens {
            pan: (new.land - old.land) * smooth(-250.0, 0.0, since),
            ..lens
        };
        // No slab has dropped before 270ms, so cliffs underneath are completely hidden.
        ground(&lens, old, rims, now > 265.0, pose, &mut out.corners);
        pebbles(&lens, old, now, &mut out.corners);
    }
    out.starts[1] = out.corners.len() as u32;
    if since >= 0.0 || !hold {
        let gone = smooth(0.0, 1.2, hero.distance(new.land) / new.unit);
        let pose = |id: IVec2, r: f32| {
            let off = site(new, id).distance(hero) / new.unit;
            let off = 1.0 - gone * (1.0 - smooth(0.8, 2.6, off));
            rising(id, r, off, since, hold)
        };
        ground(&lens, new, rims, true, pose, &mut out.corners);
        dust(&lens, new, since, &mut out.corners);
    }
    out.starts[2] = out.corners.len() as u32;
    embers(&lens, new.land, times, &mut out.corners);
    out
}

/// When the new ground's slab locks, after it opens: the nearest first.
fn locks(id: IVec2, r: f32) -> f32 {
    330.0 + 700.0 * r + 170.0 * chance(id, 25)
}

/// Lumps of rock far down the void and around it, going up past.
fn drifting(lens: &Lens, unit: f32, times: Times, out: &mut Vec<Corner>) {
    let (now, end) = (times.now as f32, times.whole as f32);
    let shown = smooth(300.0, 700.0, now) * (1.0 - smooth(end - 700.0, end - 200.0, now));
    if shown <= 0.0 {
        return;
    }
    let mut lumps: [(f32, u32); 46] = std::array::from_fn(|idx| {
        let i = idx as u32;
        let h = |k| hash(i + 5200, k);
        let come = (h(1) + now / 1000.0 * (0.16 + 0.10 * h(2))).fract();
        (4.6 * (1.0 - come), i)
    });
    lumps.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (deep, i) in lumps {
        let h = |k| hash(i + 5200, k);
        let way = Vec2::from_angle(TAU * h(3)) * Vec2::new(1.25, 0.95);
        let off = way * (0.55 + 1.5 * h(4)) * lens.size.y;
        let at = (lens.size * Vec2::new(0.5, 0.56) + off).extend(deep * lens.size.y);
        let size = unit * (0.10 + 0.42 * h(5).powi(2));
        if !lens.visible(at, size * 1.4) {
            continue;
        }
        let axis = Vec3::new(h(6) - 0.5, h(7) - 0.5, h(8) - 0.5).normalize_or(Vec3::X);
        let pose = Pose {
            fall: 0.0,
            turn: Quat::from_axis_angle(axis, TAU * h(9) + now / 1000.0 * (0.4 + 0.9 * h(10))),
            haze: smooth(0.2, 4.0, deep),
            alpha: shown * (1.0 - smooth(3.8, 4.5, deep)) * smooth(0.0, 0.35, deep),
            loose: 1.0,
        };
        lump(lens, i + 5200, at, size, &pose, out);
    }
}

/// Sparks that come up out of the cracks and the void on its light.
fn embers(lens: &Lens, land: Vec2, times: Times, out: &mut Vec<Corner>) {
    let (now, end) = (times.now as f32 / 1000.0, times.whole as f32 / 1000.0);
    for i in 0..170 {
        let h = |k| hash(i + 6100, k);
        let life = 0.7 + 0.9 * h(1);
        let born = 0.12 + (end - 0.9) * h(2);
        let age = (now - born) / life;
        if !(0.0..1.0).contains(&age) {
            continue;
        }
        let near = h(3).powi(3);
        let way = Vec2::from_angle(TAU * h(4));
        let home = land + way * Vec2::new(1.25, 0.9) * (0.10 + 0.75 * h(5).sqrt()) * lens.size.y;
        let sway = |k| (now * (2.0 + 3.0 * h(k)) + TAU * h(k + 1)).sin() * 0.022;
        let up = age * life * (0.16 + 0.34 * h(6) + 0.3 * near);
        let at = home + (way * 0.12 * age + Vec2::new(sway(7), sway(9) - up)) * lens.size.y;
        let z = (0.35 - (0.5 + 0.7 * near) * age) * lens.size.y;
        let size = lens.size.y * (0.0014 + 0.0026 * h(11) + 0.0045 * near);
        let at3 = at.extend(z);
        if !lens.visible(at3, size * 3.8) {
            continue;
        }
        let glow = smooth(0.0, 0.15, age) * (1.0 - smooth(0.45, 1.0, age));
        let twinkle = 0.65 + 0.35 * (now * (9.0 + 14.0 * h(12)) + TAU * h(13)).sin();
        square(
            lens,
            at3,
            Vec2::splat(size * 3.8),
            0.76,
            [EMBER, h(14), 0.0, glow * twinkle],
            out,
        );
    }
}

/// Dust squeezed out where slabs lock.
fn dust(lens: &Lens, cut: Cut, since: f32, out: &mut Vec<Corner>) {
    let inv_half_diag = 1.0 / (lens.size.length() * 0.5);
    for y in -4..=4 {
        for x in -5..=5 {
            let id = IVec2::new(x, y);
            if id == IVec2::ZERO {
                continue;
            }
            let mid = site(cut, id);
            let lands = locks(id, mid.distance(cut.land) * inv_half_diag);
            for n in 0..2u32 {
                let h = |k| chance(id, 200 + n * 10 + k);
                let age = (since - lands + 60.0 - 90.0 * h(1)) / (480.0 + 260.0 * h(2));
                if !(0.0..1.0).contains(&age) {
                    continue;
                }
                let way = Vec2::from_angle(TAU * (n as f32 + h(3)) / 2.0);
                let open = 1.0 - (1.0 - age).powi(3);
                let at = mid + way * Vec2::new(0.62, 0.44) * cut.unit * (0.85 + 0.35 * open)
                    - Vec2::Y * 0.12 * open * cut.unit;
                let size = Vec2::new(1.12, 0.80) * cut.unit * (0.16 + 0.42 * open);
                let at3 = at.extend(0.0);
                if !lens.visible(at3, size.x) {
                    continue;
                }
                let alpha = 0.48 * smooth(0.0, 0.12, age) * (1.0 - smooth(0.2, 1.0, age));
                square(lens, at3, size, 1.0, [DUST, h(4), 0.0, alpha], out);
            }
        }
    }
}

/// Something round: a square facing the lens, `half` big, painted in `-span..span`.
fn square(lens: &Lens, at: Vec3, half: Vec2, span: f32, lit: [f32; 4], out: &mut Vec<Corner>) {
    let c0 = Corner {
        at: lens.clip(at + Vec3::new(-half.x, -half.y, 0.0)),
        painted: [-span, -span],
        lit,
        loose: 1.0,
        normal: [0.0, 0.0, -1.0],
    };
    let c1 = Corner {
        at: lens.clip(at + Vec3::new(half.x, -half.y, 0.0)),
        painted: [span, -span],
        ..c0
    };
    let c2 = Corner {
        at: lens.clip(at + Vec3::new(half.x, half.y, 0.0)),
        painted: [span, span],
        ..c0
    };
    let c3 = Corner {
        at: lens.clip(at + Vec3::new(-half.x, half.y, 0.0)),
        painted: [-span, span],
        ..c0
    };
    out.extend([c0, c1, c2, c0, c2, c3]);
}

fn chance(id: IVec2, k: u32) -> f32 {
    hash((id.x + 512) as u32 * 1031 + (id.y + 512) as u32, k)
}

fn tumble(id: IVec2, angle: f32) -> Quat {
    let axis = Vec3::new(chance(id, 21) - 0.5, chance(id, 22) - 0.5, 0.0).normalize_or(Vec3::X);
    Quat::from_axis_angle(axis, angle)
}

/// Cracks run out from the hero, then the slabs go, the farthest first.
fn breaking(id: IVec2, r: f32, now: f32) -> Option<Pose> {
    let loose = smooth(0.0, 170.0, now - 20.0 - 230.0 * r);
    let drop = 270.0 + 400.0 * (1.0 - r).max(0.0) + 170.0 * chance(id, 20);
    let t = ((now - drop) / 1000.0).max(0.0);
    if id == IVec2::ZERO {
        return Some(Pose {
            fall: 0.0,
            turn: Quat::IDENTITY,
            haze: 0.0,
            alpha: 1.0,
            loose,
        });
    }
    let fall = 0.5 * GRAVITY * t * t;
    let shake = loose * 0.006 * (now * 0.09 + TAU * chance(id, 23)).sin();
    (fall < 3.2).then(|| Pose {
        fall,
        turn: tumble(id, shake + (0.9 + 1.4 * chance(id, 24)) * t.powf(1.5)),
        haze: smooth(0.2, 2.6, fall),
        alpha: 1.0 - smooth(2.6, 3.2, fall),
        loose,
    })
}

/// The hero's slab turns into the new ground's; the others come up around it, the nearest first, and
/// under them wherever they go meanwhile: `off` is 0 there, 1 well away or while they stand.
fn rising(id: IVec2, r: f32, off: f32, since: f32, hold: bool) -> Option<Pose> {
    const RISE: f32 = 640.0;
    let shown = if hold {
        (since / BURN).clamp(0.0, 1.0)
    } else {
        1.0
    };
    if id == IVec2::ZERO {
        return Some(Pose {
            fall: 0.0,
            turn: Quat::IDENTITY,
            haze: 0.0,
            alpha: shown,
            loose: match shown {
                ..1.0 => 2.0,
                _ => 1.0 - smooth(420.0, 760.0, since),
            },
        });
    }
    let lands = locks(id, r);
    let left = (lands - since) / RISE * off;
    if left >= 1.0 {
        return None;
    }
    let far = left.max(0.0);
    let bounce = (-left * RISE / 170.0).clamp(0.0, 1.0);
    let fall = 3.0 * far.powf(2.1) - 0.012 * (bounce * std::f32::consts::PI).sin();
    Some(Pose {
        fall,
        turn: tumble(id, 1.1 * (chance(id, 26) + 0.4) * far.powf(1.5)),
        haze: smooth(0.1, 2.4, fall),
        alpha: 1.0 - smooth(0.86, 1.0, far),
        loose: 1.0 - smooth(0.0, 420.0, since - lands),
    })
}

/// Where each slab's middle is: a jittered grid, flat as the view's slant makes it, with room
/// for the hero's whole figure on the first.
fn site(cut: Cut, id: IVec2) -> Vec2 {
    let unit = Vec2::new(1.2, 0.86) * cut.unit;
    let hero = cut.land - Vec2::Y * 0.28 * cut.unit;
    if id == IVec2::ZERO {
        return hero;
    }
    let jitter = Vec2::new(chance(id, 1), chance(id, 2)) - 0.5;
    let off = id.as_vec2() + jitter * 0.72;
    hero + off * (1.18 / off.length()).max(1.0) * unit
}

struct ActiveSlab {
    id: IVec2,
    mid: Vec2,
    deep: f32,
    pose: Pose,
}

fn ground(
    lens: &Lens,
    cut: Cut,
    rims: &mut Rims,
    show_cliffs: bool,
    pose: impl Fn(IVec2, f32) -> Option<Pose>,
    out: &mut Vec<Corner>,
) {
    let unit = Vec2::new(1.2, 0.86) * cut.unit;
    let min = ((Vec2::ZERO - cut.land) / unit).floor().as_ivec2() - 2;
    let max = ((lens.size - cut.land) / unit).ceil().as_ivec2() + 2;
    let inv_half_diag = 1.0 / (lens.size.length() * 0.5);
    let mut active: Vec<ActiveSlab> = Vec::with_capacity(96);
    let mut order: Vec<(f32, u16, bool)> = Vec::with_capacity(192);
    for y in min.y..=max.y {
        for x in min.x..=max.x {
            let id = IVec2::new(x, y);
            let mid = site(cut, id);
            let r = mid.distance(cut.land) * inv_half_diag;
            let Some(pose) = pose(id, r) else { continue };
            let deep = match id {
                IVec2::ZERO => 1.25,
                _ => 0.62 + 0.5 * chance(id, 27),
            } * cut.unit;
            let rim = rims.of(cut, id);
            let center = mid.extend(0.0) + DOWN * (pose.fall * lens.size.y);
            if !lens.visible(center, rim.outer + deep) {
                continue;
            }
            let idx = active.len() as u16;
            active.push(ActiveSlab {
                id,
                mid,
                deep,
                pose,
            });
            let z = pose.fall * lens.size.y;
            if show_cliffs && pose.loose > 0.0 {
                order.push((z + 0.3 * deep, idx, true));
            }
            order.push((z, idx, false));
        }
    }
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut ring_buf: Vec<(Vec3, [f32; 3])> = Vec::new();
    for &(_, idx, is_cliff) in &order {
        let s = &active[idx as usize];
        let rim = rims.of(cut, s.id);
        let shift = DOWN * (s.pose.fall * lens.size.y) + s.mid.extend(0.0);
        if is_cliff {
            sides(lens, rim, cut.land, s, shift, &mut ring_buf, out);
        } else {
            let normal = s.pose.turn * Vec3::NEG_Z;
            let light =
                (1.0 + 1.5 * (normal.dot(TO_SUN) - Vec3::NEG_Z.dot(TO_SUN))).clamp(0.3, 1.7);
            let mid_clip = lens.clip(shift);
            let mid_corner = Corner {
                at: mid_clip,
                painted: s.mid.to_array(),
                lit: [rim.inner, light, s.pose.haze, s.pose.alpha],
                loose: s.pose.loose,
                normal: normal.to_array(),
            };
            ring_buf.clear();
            for &rel in &rim.pts {
                let p = rel + cut.land;
                let w = s.pose.turn * (p - s.mid).extend(0.0) + shift;
                ring_buf.push((Vec3::new(p.x, p.y, 0.0), lens.clip(w)));
            }
            let n = ring_buf.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let (pa, ca) = ring_buf[i];
                let (pb, cb) = ring_buf[j];
                if faces_clip(mid_clip, ca, cb) {
                    out.extend([
                        mid_corner,
                        Corner {
                            at: ca,
                            painted: [pa.x, pa.y],
                            lit: [0.0, light, s.pose.haze, s.pose.alpha],
                            ..mid_corner
                        },
                        Corner {
                            at: cb,
                            painted: [pb.x, pb.y],
                            lit: [0.0, light, s.pose.haze, s.pose.alpha],
                            ..mid_corner
                        },
                    ]);
                }
            }
        }
    }
}

/// The lump of cliff under a slab, craggy and drawn in to a point.
fn sides(
    lens: &Lens,
    rim: &Rim,
    land: Vec2,
    s: &ActiveSlab,
    shift: Vec3,
    buf: &mut Vec<(Vec3, [f32; 3])>,
    out: &mut Vec<Corner>,
) {
    const LEVELS: [(f32, f32); 3] = [(0.0, 1.0), (0.44, 0.82), (1.0, 0.12)];
    let n = rim.pts.len();
    let lv = LEVELS.len();
    buf.clear();
    buf.reserve(n * lv);
    // Compute each cliff vertex once instead of four times per quad.
    for (level, &(down, wide)) in LEVELS.iter().enumerate() {
        for (i, &rel) in rim.pts.iter().enumerate() {
            let off = rel + land - s.mid;
            let crag = if level == 0 {
                0.0
            } else {
                chance(s.id, 100 + (i * 8 + level) as u32) - 0.5
            };
            let local = (off * (wide * (1.0 + 0.24 * crag))).extend(0.0)
                + HANG * (s.deep * down * (1.0 + 0.18 * crag));
            let w = s.pose.turn * local + shift;
            buf.push((w, lens.clip(w)));
        }
    }
    for level in 0..lv - 1 {
        let d0 = LEVELS[level].0 * s.deep;
        let d1 = LEVELS[level + 1].0 * s.deep;
        let row0 = level * n;
        let row1 = (level + 1) * n;
        for i in 0..n {
            let j = (i + 1) % n;
            let a0 = rim.around[i];
            let a1 = rim.around[i + 1];
            let v0 = buf[row0 + i];
            let v1 = buf[row1 + i];
            let v2 = buf[row1 + j];
            let v3 = buf[row0 + j];
            face_clipped(
                [v0, v1, v2],
                [[a0, d0], [a0, d1], [a1, d1]],
                &s.pose,
                out,
            );
            face_clipped(
                [v0, v2, v3],
                [[a0, d0], [a1, d1], [a1, d0]],
                &s.pose,
                out,
            );
        }
    }
}

/// A flat bit of cliff from pre-clipped vertices, if it faces the lens.
#[inline]
fn face_clipped(
    v: [(Vec3, [f32; 3]); 3],
    from: [[f32; 2]; 3],
    pose: &Pose,
    out: &mut Vec<Corner>,
) {
    if !faces_clip(v[0].1, v[1].1, v[2].1) {
        return;
    }
    let mut normal = (v[1].0 - v[0].0)
        .cross(v[2].0 - v[0].0)
        .normalize_or(Vec3::NEG_Z);
    if normal.z > 0.0 {
        normal = -normal;
    }
    let light = normal.dot(TO_SUN).max(0.0);
    let n = normal.to_array();
    out.extend([0, 1, 2].map(|k| Corner {
        at: v[k].1,
        painted: from[k],
        lit: [CLIFF, light, pose.haze, pose.alpha],
        loose: pose.loose,
        normal: n,
    }));
}

/// A slab's rim: what's nearer its site than its neighbours', each edge as jagged from either
/// side.
fn outline(cut: Cut, id: IVec2) -> Vec<Vec2> {
    let mid = site(cut, id);
    let far = 3.0 * cut.unit;
    let mut rim: Vec<(Vec2, IVec2)> = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
        .map(|(x, y)| (mid + Vec2::new(x, y) * far, id))
        .into();
    for y in -2..=2 {
        for x in -2..=2 {
            let other = id + IVec2::new(x, y);
            if other == id {
                continue;
            }
            let to = site(cut, other);
            let side = |p: Vec2| (p - (mid + to) / 2.0).dot(to - mid);
            let mut kept = Vec::with_capacity(rim.len() + 1);
            for (i, &(a, edge)) in rim.iter().enumerate() {
                let b = rim[(i + 1) % rim.len()].0;
                let (da, db) = (side(a), side(b));
                let cross = || a + (b - a) * (da / (da - db));
                if da <= 0.0 {
                    kept.push((a, edge));
                    if db > 0.0 {
                        kept.push((cross(), other));
                    }
                } else if db <= 0.0 {
                    kept.push((cross(), edge));
                }
            }
            rim = kept;
        }
    }
    const PARTS: u32 = 5;
    let mut jagged = Vec::with_capacity(rim.len() * PARTS as usize);
    for (i, &(a, other)) in rim.iter().enumerate() {
        let b = rim[(i + 1) % rim.len()].0;
        let first = (id.x, id.y) < (other.x, other.y);
        let (low, high) = if first { (id, other) } else { (other, id) };
        let (from, to) = if first { (a, b) } else { (b, a) };
        let key = low * 7 + high * 13;
        jagged.push(a);
        for n in 1..PARTS {
            let k = if first { n } else { PARTS - n };
            let off = (chance(key, 40 + k) - 0.5) * 0.17 * from.distance(to).min(cut.unit);
            let t = (k as f32 + 0.5 * (chance(key, 50 + k) - 0.5)) / PARTS as f32;
            jagged.push(from + (to - from) * t + (to - from).normalize_or_zero().perp() * off);
        }
    }
    jagged
}

/// Bits of rock thrown up as the slabs go, and down after them.
fn pebbles(lens: &Lens, cut: Cut, now: f32, out: &mut Vec<Corner>) {
    let mut far = Vec::with_capacity(64);
    let half_diag = lens.size.length() * 0.5;
    for i in 0..110 {
        let h = |k| hash(i + 4000, k);
        let way = Vec2::from_angle(TAU * h(1));
        let r = 0.18 + 0.85 * h(2);
        let t = (now - 250.0 - 400.0 * (1.0 - r) - 200.0 * h(3)) / 1000.0;
        if t <= 0.0 {
            continue;
        }
        let up = 0.3 + 1.3 * h(4).powi(2);
        let fall = 0.5 * GRAVITY * t * t - up * t;
        if fall > 2.6 {
            continue;
        }
        let home = cut.land + way * (r * half_diag);
        let at = home.extend(0.0)
            + DOWN * (fall * lens.size.y)
            + (way * (0.25 * h(5) * t * lens.size.y)).extend(0.0);
        let size = cut.unit * (0.025 + 0.085 * h(6).powi(3));
        if !lens.visible(at, size * 1.4) {
            continue;
        }
        let axis = Vec3::new(h(7) - 0.5, h(8) - 0.5, h(9) - 0.5).normalize_or(Vec3::X);
        let turn = Quat::from_axis_angle(axis, TAU * h(10) + t * (3.0 + 8.0 * h(11)));
        far.push((fall, i, at, size, turn));
    }
    far.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (fall, i, at, size, turn) in far {
        let pose = Pose {
            fall,
            turn,
            haze: smooth(0.0, 2.2, fall),
            alpha: 1.0 - smooth(1.8, 2.6, fall),
            loose: 1.0,
        };
        lump(lens, i + 4000, at, size, &pose, out);
    }
}

/// A loose rock, precomputing its two rings once on the stack.
fn lump(lens: &Lens, seed: u32, at: Vec3, size: f32, pose: &Pose, out: &mut Vec<Corner>) {
    let sides: usize = if size < 25.0 { 4 } else { 5 };
    let mut top_ring = [(Vec3::ZERO, [0.0; 3]); 5];
    let mut bot_ring = [(Vec3::ZERO, [0.0; 3]); 5];
    for n in 0..sides {
        for (ring, up, wide, band) in [
            (&mut top_ring, -0.28f32, 0.9f32, 0u32),
            (&mut bot_ring, 0.32f32, 0.75f32, 1u32),
        ] {
            let k = n as u32 + sides as u32 * band;
            let angle = (n as f32 + 0.5 * hash(seed, 80 + k)) / sides as f32 * TAU;
            let p = Vec2::from_angle(angle) * wide * (0.75 + 0.5 * hash(seed, 60 + k));
            let w = at + pose.turn * (p.extend(up + 0.3 * hash(seed, 100 + k) - 0.15) * size);
            ring[n] = (w, lens.clip(w));
        }
    }
    let tip = |z: f32| {
        let w = at + pose.turn * (Vec3::new(0.15, -0.1, z) * size);
        (w, lens.clip(w))
    };
    let t_top = tip(-0.62);
    let t_bot = tip(0.8);
    for n in 0..sides {
        let next = (n + 1) % sides;
        let (a, b) = (top_ring[n], top_ring[next]);
        let (c, d) = (bot_ring[n], bot_ring[next]);
        let along = |x: f32, y: f32| [(n as f32 + x) * size, y * size];
        face_clipped(
            [t_top, a, b],
            [along(0.5, 0.0), along(0.0, 0.5), along(1.0, 0.5)],
            pose,
            out,
        );
        face_clipped(
            [a, c, d],
            [along(0.0, 0.5), along(0.0, 1.0), along(1.0, 1.0)],
            pose,
            out,
        );
        face_clipped(
            [a, d, b],
            [along(0.0, 0.5), along(1.0, 1.0), along(1.0, 0.5)],
            pose,
            out,
        );
        face_clipped(
            [t_bot, d, c],
            [along(0.5, 1.6), along(1.0, 1.0), along(0.0, 1.0)],
            pose,
            out,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slabs_leave_no_gap_between_them_and_hold_the_hero() {
        let cut = Cut {
            land: Vec2::new(640.0, 440.0),
            unit: 160.0,
        };
        let area = |rim: &[Vec2]| {
            (0..rim.len())
                .map(|i| rim[i].perp_dot(rim[(i + 1) % rim.len()]) / 2.0)
                .sum::<f32>()
        };
        let hero = outline(cut, IVec2::ZERO);
        assert!(area(&hero) > 0.0);
        assert!(hero.iter().all(|p| p.distance(cut.land) > 40.0));
        // Whatever a jagged edge gives one slab it takes from the next.
        for id in [IVec2::ZERO, IVec2::new(2, -1), IVec2::new(-3, 2)] {
            let rim = outline(cut, id);
            for near in [IVec2::X, IVec2::Y] {
                let other = outline(cut, id + near);
                let shared = rim
                    .iter()
                    .filter(|p| other.iter().any(|q| p.distance(*q) < 0.05))
                    .count();
                assert!(shared >= 6, "{id} and its neighbour share {shared}");
            }
        }
    }
}
