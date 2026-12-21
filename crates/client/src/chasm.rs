//! Ape City's arrival: the ground left behind cracks into slabs that drop into the void its
//! canyons stand over, down to the one the hero is on, and the city's own rise out of it and
//! lock around them. Each slab is the finished world as painted (`gfx::FINISH`'s `fs_slab`) on
//! a lump of cliff; the void behind them is `chasm` there.

use glam::{IVec2, Quat, Vec2, Vec3};

use crate::air::{hash, smooth};

/// A slab's corner: clip x, y and w; the painted pixel, or on cliff how far around and down;
/// px from the rim (under 0 on cliff), light, haze and alpha; how loose it is, 0 to 1.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Corner {
    pub at: [f32; 3],
    pub painted: [f32; 2],
    pub lit: [f32; 4],
    pub loose: f32,
}

/// The slabs of the view left behind, then those of the new one.
#[derive(Default)]
pub struct Slabs {
    pub corners: Vec<Corner>,
    pub left: u32,
}

/// Ground cut up around where the hero landed: that point and a slab's width, in screen px.
#[derive(Clone, Copy)]
pub struct Cut {
    pub land: Vec2,
    pub unit: f32,
}

/// Times (ms) since the hero landed.
#[derive(Clone, Copy)]
pub struct Times {
    pub now: f64,
    /// When the new ground starts to come.
    pub opens: f64,
}

/// The way down on screen, z into it: the view looks down at a slant, as the client's does.
const DOWN: Vec3 = Vec3::new(0.0, 0.48, 0.88);
/// The way a slab's cliff hangs, turned to the lens enough to be seen, as the map's own are.
const HANG: Vec3 = Vec3::new(0.0, 0.80, 0.60);
const TO_SUN: Vec3 = Vec3::new(-0.52, -0.55, -0.65);
/// Views' heights a second, a second.
const GRAVITY: f32 = 7.0;

/// How a slab stands: views' heights below its place, and turned.
struct Pose {
    fall: f32,
    turn: Quat,
    haze: f32,
    alpha: f32,
    loose: f32,
}

struct Lens {
    size: Vec2,
}

impl Lens {
    fn clip(&self, p: Vec3) -> [f32; 3] {
        let w = (1.0 + p.z / (1.1 * self.size.y)).max(0.08);
        let mid = self.size / 2.0;
        let at = (p.truncate() - mid) / mid;
        [at.x, -at.y, w]
    }

    fn faces(&self, [a, b, c]: [Vec3; 3]) -> bool {
        let [a, b, c] = [a, b, c].map(|p| {
            let [x, y, w] = self.clip(p);
            Vec2::new(x, -y) / w
        });
        (b - a).perp_dot(c - a) > 0.0
    }
}

/// `hero` is where the hero is on the new ground; `hold`, whether there's a view left behind to
/// break up.
pub fn slabs(size: Vec2, old: Cut, new: Cut, hero: Vec2, times: Times, hold: bool) -> Slabs {
    let lens = Lens { size };
    let mut out = Slabs::default();
    if hold {
        let pose = |id: IVec2, r: f32| breaking(id, r, times.now as f32);
        ground(&lens, old, pose, &mut out.corners);
        pebbles(&lens, old, times.now as f32, &mut out.corners);
    }
    out.left = out.corners.len() as u32;
    let since = (times.now - times.opens) as f32;
    if since >= 0.0 || !hold {
        let pose = |id: IVec2, r: f32| {
            let off = site(new, id).distance(hero) / new.unit;
            let gone = smooth(0.0, 1.2, hero.distance(new.land) / new.unit);
            rising(
                id,
                r,
                1.0 - gone * (1.0 - smooth(0.8, 2.6, off)),
                since,
                hold,
            )
        };
        ground(&lens, new, pose, &mut out.corners);
    }
    out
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
    // It trembles before it goes.
    let shake = loose * 0.006 * (now * 0.09 + 6.28 * chance(id, 23)).sin();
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
    let shown = if hold { smooth(0.0, 220.0, since) } else { 1.0 };
    if id == IVec2::ZERO {
        return Some(Pose {
            fall: 0.0,
            turn: Quat::IDENTITY,
            haze: 0.0,
            alpha: shown,
            loose: 1.0 - smooth(420.0, 700.0, since),
        });
    }
    let lands = 330.0 + 620.0 * r + 150.0 * chance(id, 25);
    let left = (lands - since) / RISE * off;
    if left >= 1.0 {
        return None;
    }
    let far = left.max(0.0);
    // It comes up a little past its place and settles.
    let bounce = (-left * RISE / 170.0).clamp(0.0, 1.0);
    let fall = 3.0 * far.powf(2.1) - 0.012 * (bounce * std::f32::consts::PI).sin();
    Some(Pose {
        fall,
        turn: tumble(id, 1.1 * (chance(id, 26) + 0.4) * far.powf(1.5)),
        haze: smooth(0.1, 2.4, fall),
        alpha: shown * (1.0 - smooth(0.86, 1.0, far)),
        loose: 1.0 - smooth(0.0, 300.0, since - lands),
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

fn ground(lens: &Lens, cut: Cut, pose: impl Fn(IVec2, f32) -> Option<Pose>, out: &mut Vec<Corner>) {
    let unit = Vec2::new(1.2, 0.86) * cut.unit;
    let min = ((Vec2::ZERO - cut.land) / unit).floor().as_ivec2() - 2;
    let max = ((lens.size - cut.land) / unit).ceil().as_ivec2() + 2;
    // Cliffs and tops apart, as the ground's tops cover the cliffs under their neighbours.
    let mut parts: Vec<(f32, Vec<Corner>)> = Vec::new();
    for y in min.y..=max.y {
        for x in min.x..=max.x {
            let id = IVec2::new(x, y);
            let mid = site(cut, id);
            let r = mid.distance(cut.land) / (lens.size.length() * 0.5);
            let Some(pose) = pose(id, r) else { continue };
            let rim = outline(cut, id);
            // The hero's goes the deepest.
            let deep = match id {
                IVec2::ZERO => 1.25,
                _ => 0.62 + 0.5 * chance(id, 27),
            } * cut.unit;
            let place = |p: Vec2, down: f32| {
                let p = pose.turn * ((p - mid).extend(0.0) + HANG * down) + mid.extend(0.0);
                lens_down(p, pose.fall, lens)
            };
            if pose.loose > 0.0 {
                let mut cliff = Vec::new();
                sides(lens, &rim, mid, deep, &pose, place, id, &mut cliff);
                parts.push((pose.fall * lens.size.y + 0.3 * deep, cliff));
            }
            let normal = pose.turn * Vec3::NEG_Z;
            let light =
                (1.0 + 1.5 * (normal.dot(TO_SUN) - Vec3::NEG_Z.dot(TO_SUN))).clamp(0.3, 1.7);
            let inner = rim.iter().map(|p| p.distance(mid)).fold(f32::MAX, f32::min);
            let corner = |p: Vec2, inside: f32| Corner {
                at: lens.clip(place(p, 0.0)),
                painted: p.to_array(),
                lit: [inside, light, pose.haze, pose.alpha],
                loose: pose.loose,
            };
            let mut top = Vec::new();
            for (i, &a) in rim.iter().enumerate() {
                let b = rim[(i + 1) % rim.len()];
                if lens.faces([place(mid, 0.0), place(a, 0.0), place(b, 0.0)]) {
                    top.extend([corner(mid, inner), corner(a, 0.0), corner(b, 0.0)]);
                }
            }
            parts.push((pose.fall * lens.size.y, top));
        }
    }
    parts.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.extend(parts.into_iter().flat_map(|(_, part)| part));
}

fn lens_down(p: Vec3, fall: f32, lens: &Lens) -> Vec3 {
    p + DOWN * fall * lens.size.y
}

/// The lump of cliff under a slab, craggy and drawn in to a point.
#[allow(clippy::too_many_arguments)]
fn sides(
    lens: &Lens,
    rim: &[Vec2],
    mid: Vec2,
    deep: f32,
    pose: &Pose,
    place: impl Fn(Vec2, f32) -> Vec3,
    id: IVec2,
    out: &mut Vec<Corner>,
) {
    const LEVELS: [(f32, f32); 5] = [
        (0.0, 1.0),
        (0.2, 0.97),
        (0.5, 0.82),
        (0.8, 0.52),
        (1.0, 0.12),
    ];
    let n = rim.len();
    let at = |i: usize, level: usize| {
        let (down, wide) = LEVELS[level];
        let crag = if level == 0 {
            0.0
        } else {
            chance(id, 100 + (i % n * 8 + level) as u32) - 0.5
        };
        let p = mid + (rim[i % n] - mid) * wide * (1.0 + 0.24 * crag);
        place(p, deep * down * (1.0 + 0.18 * crag))
    };
    let mut around = 0.0;
    for i in 0..n {
        let next = around + rim[i].distance(rim[(i + 1) % n]);
        for level in 0..LEVELS.len() - 1 {
            let quad = [
                at(i, level),
                at(i, level + 1),
                at(i + 1, level + 1),
                at(i + 1, level),
            ];
            let down = [level, level + 1, level + 1, level].map(|l| LEVELS[l].0 * deep);
            let along = [around, around, next, next];
            for tri in [[0, 1, 2], [0, 2, 3]] {
                face(
                    lens,
                    tri.map(|k| quad[k]),
                    tri.map(|k| [along[k], down[k]]),
                    pose,
                    out,
                );
            }
        }
        around = next;
    }
}

/// A flat bit of cliff, if it faces the lens.
fn face(lens: &Lens, p: [Vec3; 3], from: [[f32; 2]; 3], pose: &Pose, out: &mut Vec<Corner>) {
    if !lens.faces(p) {
        return;
    }
    let mut normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::NEG_Z);
    if normal.z > 0.0 {
        normal = -normal;
    }
    let light = normal.dot(TO_SUN).max(0.0);
    out.extend([0, 1, 2].map(|k| Corner {
        at: lens.clip(p[k]),
        painted: from[k],
        lit: [-1.0, light, pose.haze, pose.alpha],
        loose: pose.loose,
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
            let off = (chance(key, 40 + k) - 0.5) * 0.24 * from.distance(to).min(cut.unit);
            let t = (k as f32 + 0.5 * (chance(key, 50 + k) - 0.5)) / PARTS as f32;
            jagged.push(from + (to - from) * t + (to - from).normalize_or_zero().perp() * off);
        }
    }
    jagged
}

/// Bits of rock thrown up as the slabs go, and down after them.
fn pebbles(lens: &Lens, cut: Cut, now: f32, out: &mut Vec<Corner>) {
    let mut far = Vec::new();
    for i in 0..90 {
        let h = |k| hash(i + 4000, k);
        let way = Vec2::from_angle(6.28 * h(1));
        let r = 0.18 + 0.85 * h(2);
        let home = cut.land + way * r * lens.size.length() * 0.5;
        let t = (now - 250.0 - 400.0 * (1.0 - r) - 200.0 * h(3)) / 1000.0;
        if t <= 0.0 {
            continue;
        }
        let up = 0.3 + 1.3 * h(4).powi(2);
        let fall = 0.5 * GRAVITY * t * t - up * t;
        if fall > 2.6 {
            continue;
        }
        let at = home.extend(0.0)
            + DOWN * fall * lens.size.y
            + (way * 0.25 * h(5) * t * lens.size.y).extend(0.0);
        let size = cut.unit * (0.025 + 0.085 * h(6).powi(3));
        let axis = Vec3::new(h(7) - 0.5, h(8) - 0.5, h(9) - 0.5).normalize_or(Vec3::X);
        let turn = Quat::from_axis_angle(axis, 6.28 * h(10) + t * (3.0 + 8.0 * h(11)));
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
        const SIDES: u32 = 6;
        let ring = |n: u32| {
            let n = n % SIDES;
            let long = 0.7 + 0.6 * hash(i + 4000, 60 + n);
            let p = Vec2::from_angle(n as f32 / SIDES as f32 * std::f32::consts::TAU) * long;
            at + turn * (p.extend(0.5 * hash(i + 4000, 70 + n) - 0.25) * size)
        };
        let tip = |z: f32| at + turn * (Vec3::Z * z * size);
        for n in 0..SIDES {
            let from = [
                [n as f32, 0.0],
                [n as f32 + 1.0, 0.0],
                [n as f32 + 0.5, 1.0],
            ]
            .map(|p| p.map(|v| v * size));
            face(lens, [ring(n), ring(n + 1), tip(0.7)], from, &pose, out);
            face(lens, [ring(n + 1), ring(n), tip(-0.6)], from, &pose, out);
        }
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
