use crate::{Frame, Gfx, gfx, role, skill};
use glam::{Vec2, Vec3};
use std::f32::consts::TAU;

const ART: &str = "art/powder_keg.png";

fn arc(age: f32, start: f32, duration: f32) -> f32 {
    let t = ((age - start) / duration).clamp(0., 1.);
    4. * t * (1. - t)
}

pub fn lift(age: f32) -> f32 {
    10.0 * (1.0 - age / 350.).max(0.)
        + 14. * arc(age, 0., 350.)
        + 4.1 * arc(age, 350., 162.)
        + 1.35 * arc(age, 512., 94.)
}

pub fn draw(gfx: &mut Gfx, f: &mut Frame, at: Vec2, ground: Vec2, age: f32) {
    if gfx.texture_size(ART).is_none() {
        return;
    }
    let arc = |start, duration| arc(age, start, duration);
    let air = (1.0 - age / 350.0).max(0.0);
    let first = arc(350.0, 162.0);
    let second = arc(512.0, 94.0);
    let lift = lift(age);
    let lid = 2.2 * arc(366.0, 116.0) + 0.75 * arc(522.0, 75.0);
    let roll = 0.23 * air - 0.19 * arc(54.0, 296.0) + 0.1 * first - 0.044 * second;
    let lean = Vec2::from_angle(roll);
    let spin = (1.0 - age / 325.0).max(0.0);
    let turn = 2.02 * spin * spin * (2.0 - spin) - 0.08 * first + 0.025 * second;
    let (sin, cos) = (TAU / 12.0).sin_cos();
    let project = |p: Vec3| {
        [
            at.x + p.x,
            at.y + p.y * sin - p.z * cos,
            -p.y * cos - p.z * sin,
        ]
    };
    let mesh = &mut f.role;
    // The wrap fills the upper half, the lid and ember the lower quarters.
    const N: u32 = 32;
    let mut ring = |r: f32, z: f32, v: f32, start: bool| {
        for i in 0..=N {
            let u = i as f32 / N as f32;
            let a = TAU * (u - 0.5) + turn;
            let dir = Vec2::new(a.sin(), a.cos());
            let (uv, light) = if v < 0.0 {
                (
                    Vec2::new(0.25, 0.75) + Vec2::from_angle(turn).rotate(dir) * (r / 21.0 * 0.233),
                    1.25,
                )
            } else {
                (
                    Vec2::new((4.0 + 504.0 * u) / 512.0, (4.0 + 248.0 * v) / 512.0),
                    (0.76 + 0.5 * dir.y - 0.68 * dir.x).max(0.32),
                )
            };
            let k = mesh.vertices.len() as u32;
            mesh.vertices.push(gfx::Vertex {
                pos: (dir * r).extend(z).into(),
                uv: uv.into(),
                color: [light, light, light, 1.0],
            });
            if !start && i > 0 {
                let j = k - N - 1;
                mesh.indices.extend([j - 1, j, k, k, k - 1, j - 1]);
            }
        }
    };
    for (r, v) in [
        (20., 1.),
        (22., 0.94),
        (23., 0.83),
        (22., 0.81),
        (23., 0.5),
        (22., 0.24),
        (23., 0.22),
        (22., 0.08),
        (20.5, 0.065),
        (20.5, 0.),
    ] {
        ring(r, 42.0 * (1.0 - v), v, v == 1.0);
    }
    ring(0., 42., 0., false);
    ring(21., 41.0 + lid, 0.015, true);
    ring(21., 42.6 + lid, 0., false);
    ring(21., 42.6 + lid, -1., true);
    ring(0., 42.6 + lid, -1., false);

    let lifetime = data::get().skill_of(skill::POWDER_KEG).unwrap().ranks[0].times as f32 * 1000.0;
    let left = (1.0 - age / lifetime).clamp(0.0, 1.0);
    let wick = |t: f32| {
        let (s, c) = (t * 1.95).sin_cos();
        let xy = Vec2::from_angle(-turn).rotate(Vec2::new(-10.0 - 13.0 * (1.0 - c), -3.0));
        xy.extend(43.0 + lid + 13.0 * s)
    };
    // A round braid stays visible even end-on as the lid turns.
    let across = Vec2::from_angle(-turn).perp().extend(0.0);
    for i in 0..=12 {
        let t = left * i as f32 / 12.0;
        let p = wick(t);
        let normal = (wick(t + 0.01) - p).normalize().cross(across);
        let r = if i == 0 { 2.7 } else { 1.48 };
        for j in 0..=8 {
            let (s, c) = (TAU * j as f32 / 8.0).sin_cos();
            let k = mesh.vertices.len() as u32;
            let light = 0.32 + 0.21 * c;
            mesh.vertices.push(gfx::Vertex {
                pos: (p + (across * s + normal * c) * r).into(),
                uv: [0.25, 0.75],
                color: [light, light, light, 1.0],
            });
            if i > 0 && j > 0 {
                mesh.indices.extend([k - 10, k - 9, k, k, k - 1, k - 10]);
            }
        }
    }
    mesh.close(ART, 0, true, false);
    let count = mesh.vertices.len();
    let first = mesh.indices.len();
    let mut lo = Vec2::INFINITY;
    let mut hi = Vec2::NEG_INFINITY;
    let pose = |p: Vec3| {
        let side = lean.rotate(Vec2::new(p.x, p.z - 21.0));
        Vec3::new(side.x, p.y, side.y + 21.0 + lift + 20.0 * lean.y.abs())
    };
    for i in 0..count {
        let mut v = mesh.vertices[i];
        let p = pose(Vec3::from(v.pos));
        mesh.vertices[i].pos = project(p);
        let shadow = p.truncate() + role::SHADOW_LIGHT.truncate() * (p.z / role::SHADOW_LIGHT.z);
        v.pos = project(shadow.extend(0.0));
        v.color = [p.z / 220.0, 0., 0., 1.];
        let xy = Vec2::new(v.pos[0], v.pos[1]);
        lo = lo.min(xy);
        hi = hi.max(xy);
        mesh.vertices.push(v);
    }
    mesh.indices.extend_from_within(..first);
    for i in &mut mesh.indices[first..] {
        *i += count as u32;
    }
    mesh.close(ART, first, true, true);
    if gfx.look().soft_shadows > 0.0 {
        mesh.shadow_bounds = Some((lo, hi));
    }

    // A solid coal with a fixed colour, even over bright terrain.
    let [x, y, z] = project(pose(wick(left)));
    let start = mesh.indices.len();
    let k = mesh.vertices.len() as u32;
    for j in 0..=9 {
        let dir = Vec2::from_angle(TAU * j as f32 / 8.0);
        let edge = j != 0;
        let p = Vec2::new(x, y) + dir * if edge { 2.35 } else { 0.0 };
        mesh.vertices.push(gfx::Vertex {
            pos: [p.x, p.y, z - 2.5],
            uv: [0.75, 0.75],
            color: if edge {
                [0.66, 0.055, 0.006, 1.]
            } else {
                [1., 0.55, 0.11, 1.]
            },
        });
        if j >= 2 {
            mesh.indices.extend([k, k + j - 1, k + j]);
        }
    }
    mesh.close(ART, start, true, false);
    f.take_role(gfx::ground_depth(ground, 0.));
}

#[derive(Clone, Copy)]
pub enum Break {
    Chip,
    Shatter,
    Blast,
}

pub fn splinters(gfx: &mut Gfx, f: &mut Frame, at: Vec2, ms: f32, kind: Break) {
    let burst = !matches!(kind, Break::Chip);
    if gfx.texture_size(ART).is_none() {
        return;
    }
    let t = ms * 0.001;
    let (count, speed_scale) = match kind {
        Break::Chip => (4, 1.0),
        Break::Shatter => (14, 0.68),
        Break::Blast => (22, 1.0),
    };
    for i in 0..count {
        let n = i as f32;
        let dir = Vec2::from_angle(n * 2.4 + at.x);
        let speed = 0.65 + 0.35 * (n * 7.23).cos();
        let launch = if burst {
            (190.0 + 240.0 * speed) * speed_scale
        } else {
            95.0 * speed
        };
        let g = 1350.;
        let impact = (launch + (launch * launch + 2. * g * 22.).sqrt()) / g;
        let after = (t - impact).max(0.);
        let h = if t < impact {
            22. + launch * t - 0.5 * g * t * t
        } else {
            after * (launch * 0.26 - 0.5 * g * after).max(0.)
        };
        let distance = (t.min(impact) + 0.25 * after.min(0.22))
            * (if burst { 305. * speed_scale } else { 100. })
            * (1.3 - 0.65 * speed);
        let ground = at + dir * Vec2::new(1., 0.5) * (distance + 14.);
        let spin = t.min(impact + 0.12) * (12. + 9. * (n * 1.7).sin());
        let along = Vec2::from_angle(n + spin) * if burst { 5. + n % 6. } else { 3. };
        let side = along.normalize().perp() * (1. + 1.8 * (spin * 0.6).sin().abs());
        let center = ground - Vec2::Y * h;
        let light = 0.9 + 1.6 * (spin + n).cos().abs();
        let fade = (1.0 - after * 3.2).clamp(0., 1.);
        if fade == 0. {
            continue;
        }
        let u = 0.06 + (n * 0.136).fract() * 0.75;
        let verts = [(-1., -1.), (0.86, -1.), (1., 0.34), (-0.72, 1.)].map(|(x, y)| {
            let pos = center + x * along + y * side;
            gfx::Vertex {
                pos: [pos.x, pos.y, 0.],
                uv: [u + y * 0.024, 0.26 + x * 0.074],
                color: [light, light, light, fade],
            }
        });
        f.effect(
            ART,
            gfx::Blend::Over,
            true,
            Some(gfx::ground_depth(ground, h)),
            &verts,
            &[0, 1, 2, 0, 2, 3],
        );
    }
}
