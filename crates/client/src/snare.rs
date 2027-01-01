use crate::{Frame, Gfx, gfx, skill};
use glam::{Quat, Vec2, Vec3};
use std::f32::consts::{PI, TAU};

const ART: &str = "art/snare.png";
const TURN: f32 = -0.38;
const TIGER: Vec2 = Vec2::new(0.25, 0.25);
const IRON: Vec2 = Vec2::new(0.75, 0.25);
const STEEL: Vec2 = Vec2::new(0.25, 0.75);
const BRASS: Vec2 = Vec2::new(0.75, 0.75);
/// How long a sprung trap takes to shut, and its foe to come to a stop in it.
const SHUTS_MS: f32 = 75.;
pub const CATCH_MS: f64 = 500.0;
pub const BROKEN_MS: f64 = 1300.0;
/// How long an enemy's takes to fade from sight.
pub const HIDING_MS: f64 = 350.0;

/// The frame of the stoop at which it leaves the hand, and when that is.
pub const LEAVES: f32 = 8.;
const LEAVES_MS: f32 = 190.;

/// Where it last was in the hand that sets it.
#[derive(Clone, Copy)]
pub struct Hand {
    /// Under it on the ground, and how high a bridge raises that.
    pub ground: Vec2,
    pub stacked: f32,
    pub high: f32,
    pub since: f64,
}

/// A trap on its way: where over the ground, and its pose.
#[derive(Clone, Copy)]
pub struct Shown {
    pub ground: Vec2,
    pub stacked: f32,
    pub high: f32,
    /// How far it is turned on the ground, and tilted off it.
    pub turn: f32,
    pub tilt: f32,
    pub pose: Pose,
    /// From 0, hidden, to 1.
    pub seen: f32,
}

/// A trap whose work or time is over: shut on a foe, or broken down.
pub struct Spent {
    /// Where it lay, and where the feet are that it closes on, in cells.
    pub at: Vec2,
    pub to: Vec2,
    pub shut: Option<f64>,
    /// When its springs give way, if it is shut.
    pub gives: f64,
    pub foe: Option<net::Target>,
    /// Nothing alive is in it to pull at it.
    pub still: bool,
    pub broke: Option<f64>,
}

impl Spent {
    /// Where it lies, in cells: the foot that it bites carries it along.
    pub fn lies(&self, now: f64) -> Vec2 {
        let t = (self.shut).map_or(0., |shut| ((now - shut) as f32 / 170.).clamp(0., 1.));
        self.at.lerp(self.to, 1. - (1. - t).powi(3))
    }

    pub fn shown(&self, ground: Vec2, stacked: f32, now: f64) -> Shown {
        let grip = if self.foe.is_some() { GRIP } else { 1. };
        let age = self.shut.map_or(f32::MAX, |shut| (now - shut) as f32);
        let mut jolt = Jolt::after(age - SHUTS_MS, 1.);
        let pose = match self.broke {
            Some(broke) => Pose::Broken(now - broke, self.shut.map_or(0., |_| grip)),
            None => {
                let t = (age / SHUTS_MS).min(1.);
                let bounce = (age - SHUTS_MS).max(0.);
                let mut fold = t * t * grip;
                fold -= 0.22 * (-bounce / 65.).exp() * (bounce * 0.036).sin().abs();
                if !self.still {
                    for (k, tug) in TUGS_MS.into_iter().enumerate() {
                        let pull = Jolt::after(age - tug, [0.45, -0.6, 0.5][k]);
                        fold -= pull.high * 0.012;
                        jolt = jolt + pull;
                    }
                }
                Pose::Sprung(fold, t)
            }
        };
        Shown {
            ground,
            stacked,
            high: jolt.high,
            turn: jolt.turn,
            tilt: jolt.tilt,
            pose,
            seen: 1.,
        }
    }
}

/// When a foe pulls at the trap that holds it.
const TUGS_MS: [f32; 3] = [560., 980., 1430.];
/// How far the jaws close on a leg, of all the way.
const GRIP: f32 = 0.92;
/// How far a shut jaw stands up, in radians.
const UPRIGHT: f32 = 1.45;
/// The jaws end half a foot short of where they catch: a cell is 45.25 pixels on the ground, and the
/// model's rim 33.
const SIZE: f32 = (skill::SNARE_REACH - 0.12) * 45.25 / 33.;

/// How a knock throws a trap about: it hops twice, twists and rocks, each less and less.
#[derive(Default)]
struct Jolt {
    high: f32,
    turn: f32,
    tilt: f32,
}

impl Jolt {
    /// `age` ms after a knock of `force`; one the other way is negative.
    fn after(age: f32, force: f32) -> Self {
        if !(0. ..1000.).contains(&age) {
            return Self::default();
        }
        let hop = |from: f32, lasts: f32, top: f32| {
            let t = ((age - from) / lasts).clamp(0., 1.);
            top * 4. * t * (1. - t)
        };
        Self {
            high: force.abs() * (hop(0., 190., 8.) + hop(190., 100., 2.2)),
            turn: force * 0.24 * (-age / 130.).exp() * (age * 0.022).sin(),
            tilt: force * 0.2 * (-age / 140.).exp() * (age * 0.03).sin(),
        }
    }
}

impl std::ops::Add for Jolt {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            high: self.high + other.high,
            turn: self.turn + other.turn,
            tilt: self.tilt + other.tilt,
        }
    }
}

fn flight_ms(way: Vec2) -> f32 {
    100. + 0.3 * (way * Vec2::new(1., 2.)).length().min(400.)
}

/// How long after it is set it comes down `way` from the hand, which may stoop with it first.
pub fn lands_ms(way: Vec2, stoops: bool) -> f64 {
    f64::from(if stoops { LEAVES_MS } else { 0. } + flight_ms(way))
}

impl Shown {
    /// One set at `to`, raised by `stacked`, at `since`, out of `hand`.
    pub fn new(to: Vec2, stacked: f32, since: f64, hand: Option<Hand>, now: f64) -> Self {
        let lands = |hand: Hand| hand.since + f64::from(flight_ms(to - hand.ground));
        if let Some(hand) = hand
            && now < lands(hand)
        {
            let way = to - hand.ground;
            let t = (now - hand.since) as f32 / flight_ms(way);
            let arc = (12. + way.length() * 0.12) * 4. * t * (1. - t);
            return Self {
                ground: hand.ground + way * t,
                stacked: hand.stacked + (stacked - hand.stacked) * t,
                high: hand.high * (1. - t) + arc,
                turn: (t - 1.) * 2.4,
                tilt: (1. - t) * 1.1,
                pose: Pose::Thrown(t),
                seen: 1.,
            };
        }
        let down = hand.map_or(since, lands);
        let ready = (since + skill::SNARE_OPENS_MS).max(down + 90.);
        let knock = Jolt::after((now - down) as f32, if hand.is_some() { 0.5 } else { 0. });
        Self {
            ground: to,
            stacked,
            high: knock.high,
            turn: knock.turn,
            tilt: knock.tilt,
            pose: Pose::Set(((now - down) / (ready - down)).min(1.) as f32),
            seen: 1.,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Pose {
    /// How far it is on its way out of the hand.
    Thrown(f32),
    /// How far it has opened.
    Set(f32),
    /// How far its jaws and its plate have gone.
    Sprung(f32, f32),
    /// How long ago its time was over, and how far it was shut.
    Broken(f64, f32),
}

fn face<const N: usize>(mesh: &mut gfx::RoleMesh, metal: Vec2, shade: f32, points: [Vec3; N]) {
    let normal = (points[1] - points[0])
        .cross(points[2] - points[0])
        .normalize();
    let mut normal = Vec2::from_angle(TURN)
        .rotate(normal.truncate())
        .extend(normal.z);
    if normal.dot(Vec3::new(0., 0.866, 0.5)) < 0. {
        normal = -normal;
    }
    let light = shade * (0.25 + normal.dot(Vec3::new(-0.62, 0.34, 0.8)).max(0.));
    let tint = if metal == STEEL {
        [0.91, 1., 1.12]
    } else {
        [1.; 3]
    };
    let start = mesh.vertices.len() as u32;
    for p in points {
        let uv = if metal == TIGER {
            TIGER + p.truncate() * (0.248 / 15.5)
        } else {
            metal + Vec2::new(p.x + p.z * 0.42, p.y - p.z * 0.55) * 0.0047
        };
        mesh.vertices.push(gfx::Vertex {
            pos: p.into(),
            uv: uv.into(),
            color: [tint[0] * light, tint[1] * light, tint[2] * light, 1.],
        });
    }
    for i in 2..N as u32 {
        mesh.indices.extend([start, start + i - 1, start + i]);
    }
}

/// The quarters a jaw breaks into.
const QUARTERS: usize = 4;

fn jaw(mesh: &mut gfx::RoleMesh, side: f32, angle: f32, quarter: usize) {
    let hinge = Vec2::from_angle(angle);
    let point = |dir: Vec2, radius: f32, height: f32| {
        let yz = hinge.rotate(Vec2::new(dir.y * radius, height));
        Vec3::new(dir.x * radius, side * yz.x, 4.5 + yz.y)
    };
    let edge = |i: usize| Vec2::from_angle(0.105 + (PI - 0.21) * i as f32 / 24.);
    for i in quarter * 6..quarter * 6 + 6 {
        let a = edge(i);
        let b = edge(i + 1);
        let mut band = |metal, light, r, z, next_r, next_z| {
            face(
                mesh,
                metal,
                light,
                [
                    point(a, r, z),
                    point(b, r, z),
                    point(b, next_r, next_z),
                    point(a, next_r, next_z),
                ],
            );
        };
        band(IRON, 0.65, 27., -3., 33., -3.);
        band(IRON, 1.4, 33., -3., 33., 2.);
        band(STEEL, 0.77, 33., 2., 31.5, 3.5);
        band(IRON, 1.3, 31.5, 3.5, 27., 3.5);
        band(IRON, 0.74, 27., 3.5, 27., -3.);
    }
    for i in quarter * 2..quarter * 2 + 2 {
        let a = edge(i * 3);
        let b = edge(i * 3 + 3);
        let mid = (a + b).normalize();
        let h = 3.5 + 12. * mid.y;
        let root = [
            point(a, 29., 3.),
            point(mid, 32., 3.),
            point(b, 29., 3.),
            point(mid, 26.5, 3.),
        ];
        let ridge = |dir: Vec2| (mid * 0.55 + dir * 0.45).normalize();
        let neck = [
            point(ridge(a), 29., h * 0.6),
            point(mid, 30.5, h * 0.6),
            point(ridge(b), 29., h * 0.6),
            point(mid, 27., h * 0.6),
        ];
        let tip = point(mid, 26., h) + Vec3::X * side * 1.45;
        for j in 0..4 {
            let k = (j + 1) % 4;
            let light = [1.4, 0.68, 1.05, 1.7][j];
            face(mesh, STEEL, light, [root[j], root[k], neck[k], neck[j]]);
            face(mesh, STEEL, light * 1.46, [neck[j], neck[k], tip]);
        }
    }
}

fn chain(mesh: &mut gfx::RoleMesh) {
    let mut at = Vec2::new(-35., 0.);
    for (i, angle) in [2.6, 2.06, 1.57, 1.05, 0.55].into_iter().enumerate() {
        let along = Vec2::from_angle(angle);
        let (sin, cos) = if i % 2 == 0 {
            (0., 1.)
        } else {
            1.24_f32.sin_cos()
        };
        let across = (along.perp() * cos).extend(sin);
        let up = along.extend(0.).cross(across);
        let center = (at + along * 3.).extend(1.2 + 2.7 * sin);
        let ring = |j: usize, r: f32, z: f32| {
            let dir = Vec2::from_angle(TAU * j as f32 / 10.);
            center + along.extend(0.) * (dir.x * (r + 1.7)) + across * (dir.y * r) + up * z
        };
        for j in 0..10 {
            let a = ring(j, 3.7, 0.);
            let b = ring(j + 1, 3.7, 0.);
            let c = ring(j, 2.3, 1.2);
            let d = ring(j + 1, 2.3, 1.2);
            face(mesh, IRON, 1.5, [a, b, d, c]);
            face(
                mesh,
                STEEL,
                0.64,
                [c, d, ring(j + 1, 1.4, 0.), ring(j, 1.4, 0.)],
            );
            face(
                mesh,
                IRON,
                0.72,
                [a, b, ring(j + 1, 1.4, -1.), ring(j, 1.4, -1.)],
            );
        }
        at += along * 6.5;
    }
}

pub fn draw(gfx: &mut Gfx, f: &mut Frame, shown: &Shown) {
    if gfx.texture_size(ART).is_none() {
        return;
    }
    let (fold, left, press) = match shown.pose {
        Pose::Thrown(t) => (1., 1. - t, 0.),
        Pose::Set(t) => {
            let open = (t / 0.8).min(1.);
            let recoil = ((t - 0.8) / 0.2).clamp(0., 1.);
            (1. - open * open + 0.16 * recoil * (1. - recoil), 0., 0.)
        }
        Pose::Sprung(fold, press) => (fold, 0., press),
        Pose::Broken(age, shut) => {
            // The jaws strain and shake before the springs give way, then lie flat.
            let age = age as f32;
            let t = (age / GIVES_MS).min(1.);
            let flat = 1. - ((age - GIVES_MS) / 250.).clamp(0., 1.);
            let (fold, press) = if shut > 0. { (shut, 1.) } else { (t * 0.2, 0.) };
            let shake = t * 0.05 * (age * 0.11).sin();
            ((fold + shake) * flat, 0., press)
        }
    };
    let age = match shown.pose {
        Pose::Broken(age, _) => age as f32 - GIVES_MS,
        _ => 0.,
    };
    let mesh = &mut f.role;
    chain(mesh);
    bed(mesh);
    let first = mesh.vertices.len();
    plate(mesh, press);
    fall(mesh, first, age, 8);
    for (s, side) in [-1., 1.].into_iter().enumerate() {
        for quarter in 0..QUARTERS {
            let first = mesh.vertices.len();
            jaw(mesh, side, fold * UPRIGHT, quarter);
            fall(mesh, first, age, s * QUARTERS + quarter);
        }
    }
    let fade = 1. - ((age - 650.) / (BROKEN_MS as f32 - GIVES_MS - 650.)).clamp(0., 1.);
    for v in &mut mesh.vertices {
        v.color[3] = fade * shown.seen;
    }

    let turn = Vec2::from_angle(TURN + shown.turn);
    let tilt = Quat::from_rotation_y(shown.tilt);
    let size = SIZE * (1. - 0.35 * left);
    let lift = shown.high / std::f32::consts::FRAC_PI_6.cos();
    let at = shown.ground - Vec2::Y * shown.stacked;
    crate::ground_prop(mesh, ART, at, gfx.look().soft_shadows > 0., |p| {
        let p = tilt * p;
        (turn.rotate(p.truncate()).extend(p.z) * size) + Vec3::Z * lift
    });
    f.take_role(gfx::ground_depth(shown.ground, 0.));
}

/// When the springs of a worn-out trap give way.
pub const GIVES_MS: f32 = 170.;

/// Throws the piece of vertices from `first` on off the trap, `age` ms after it broke, the `n`th.
fn fall(mesh: &mut gfx::RoleMesh, first: usize, age: f32, n: usize) {
    if age <= 0. {
        return;
    }
    const G: f32 = 1100.;
    let n = n as f32;
    let some = |k: f32| (n * k).sin().abs();
    let piece = &mut mesh.vertices[first..];
    let middle = piece.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / piece.len() as f32;
    let (t, up) = (age / 1000., 130. + 110. * some(2.3));
    let air = 2. * up / G;
    // It hops once more where it comes down.
    let again = (t - air).clamp(0., air * 0.4);
    let high = if t < air {
        up * t - 0.5 * G * t * t
    } else {
        again * (up * 0.4 - 0.5 * G * again)
    };
    let out = middle.truncate().normalize_or(Vec2::from_angle(n * 2.1));
    let gone = (t.min(air) + 0.4 * again) * (55. + 50. * some(4.1));
    // Once over, and down flat.
    let over = Quat::from_axis_angle(
        Vec2::from_angle(n * 1.9).extend(0.),
        TAU * (t / air).min(1.),
    );
    let round = Quat::from_rotation_z((some(5.7) - 0.5) * 3. * ((t.min(air) + again) / air));
    let low = Vec3::Z * (middle.z - 3.5) * (t / air).min(1.);
    let to = middle + (out * gone).extend(high) - low;
    for v in piece {
        v.pos = (to + round * over * (Vec3::from(v.pos) - middle)).into();
    }
}

fn bed(mesh: &mut gfx::RoleMesh) {
    let end = |x| {
        [
            (-5., 0.),
            (5., 0.),
            (5., 3.),
            (4., 4.),
            (-4., 4.),
            (-5., 3.),
        ]
        .map(|(y, z)| Vec3::new(x, y, z))
    };
    let (a, b) = (end(-33.), end(33.));
    for i in 0..6 {
        let j = (i + 1) % 6;
        face(
            mesh,
            if i == 2 || i == 4 { STEEL } else { IRON },
            0.75,
            [a[i], b[i], b[j], a[j]],
        );
    }
    for side in [-1., 1.] {
        let axle = |i: usize, x: f32, r: f32| {
            let p = Vec2::from_angle(TAU * i as f32 / 12.) * r;
            Vec3::new(side * x, p.x, p.y + 5.)
        };
        for i in 0..12 {
            let mut band = |metal, shade, x, r, nx, nr| {
                face(
                    mesh,
                    metal,
                    shade,
                    [
                        axle(i, x, r),
                        axle(i + 1, x, r),
                        axle(i + 1, nx, nr),
                        axle(i, nx, nr),
                    ],
                );
            };
            band(IRON, 1., 25., 5., 34., 5.);
            band(BRASS, 1.4, 33., 5.5, 36., 5.5);
            band(BRASS, 1., 36., 5.5, 37., 3.4);
            face(
                mesh,
                IRON,
                1.2,
                [axle(i, 37., 3.4), axle(i + 1, 37., 3.4), axle(i, 37., 0.)],
            );
            face(
                mesh,
                IRON,
                0.7,
                [axle(i, 25., 5.), axle(i + 1, 25., 5.), axle(i, 25., 0.)],
            );
        }
    }
}

fn plate(mesh: &mut gfx::RoleMesh, press: f32) {
    let top = 9. - press * 4.;
    for i in 0..32 {
        let a = Vec2::from_angle(TAU * i as f32 / 32.) * 15.5;
        let b = Vec2::from_angle(TAU * (i + 1) as f32 / 32.) * 15.5;
        face(
            mesh,
            BRASS,
            0.75,
            [a.extend(3.), b.extend(3.), b.extend(top), a.extend(top)],
        );
        face(
            mesh,
            TIGER,
            1.85,
            [a.extend(top), b.extend(top), Vec3::Z * top],
        );
    }
}
