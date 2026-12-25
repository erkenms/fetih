//! Where a spell reaches, drawn on the ground: over its key how far it goes, and held
//! (`Preferences::hold_aim`) what it does where it is aimed. Shapes are in cells, as `fight.rs`
//! measures them, so whoever's feet are inside one is hit.

use std::f32::consts::TAU;

use glam::{IVec2, Vec2};
use rules::geo::{self, BODY, edge, line_shoulder};
use tq::cursor::{CursorArt, Frame as CursorFrame};

use crate::gfx::{Frame, Gfx, Soft, Vertex};
use crate::skill::{self, *};
use crate::world::World;

/// Who a spell lands on, in cells from the hero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// The one aimed at, at most this many cells away.
    Target(i32),
    /// The first on a line this many cells long toward the aim, swung behind the hero.
    Hook(i32),
    /// All a scythe touches as it goes round the hero, up to this many cells away.
    Whirl(i32),
    /// All within this many cells of the hero.
    Around(i32),
    /// All within `radius` cells of a spot up to `reach` cells away.
    Ground { reach: i32, radius: i32 },
    /// The same, round where the hero lands.
    Leap { reach: i32, radius: i32 },
    /// All within `width` cells of a line `length` cells long toward the aim.
    Line { length: f32, width: f32 },
    /// All on the hero's way to the aim, at most this many cells away, and past where it lands.
    Dash(i32),
    /// All within `radius` cells of each of `count` spots in a row toward the aim.
    Waves { count: u32, radius: i32 },
    /// All within `reach` cells and `half` degrees of the way to the aim.
    Fan { reach: i32, half: f32 },
    /// All the knives thrown toward the aim touch, each on its own way this many cells long.
    Knives(i32),
}

impl Shape {
    /// How far from the hero it goes, whichever way it is aimed.
    fn far(self) -> f32 {
        match self {
            Shape::Target(r)
            | Shape::Hook(r)
            | Shape::Whirl(r)
            | Shape::Around(r)
            | Shape::Dash(r)
            | Shape::Knives(r) => edge(r),
            Shape::Ground { reach, .. } | Shape::Leap { reach, .. } | Shape::Fan { reach, .. } => {
                edge(reach)
            }
            Shape::Line { length, .. } => length + BODY,
            Shape::Waves { count, radius } => (radius * 2 * count as i32) as f32 + BODY,
        }
    }

    /// Whether it is for one role, picked under the mouse.
    pub fn picks(self) -> bool {
        matches!(self, Shape::Target(_))
    }
}

pub fn shape(s: &data::Skill, rank: &data::Rank) -> Option<Shape> {
    use Shape::*;
    if skill::passive(s) {
        return None;
    }
    let (reach, radius) = (rank.distance, rank.range);
    let shape = match s.sort {
        HEAL | STATUS if s.target & 2 != 0 => return None,
        HEAL | STATUS | DISPEL | ATTACK | DASH_HIT | STAR_ARROW | CRIPPLING_PALM
        | BLACKBEARDS_RAGE | SPOOK_SORT => Target(reach),
        MORTAL_DRAG => Hook(reach),
        REAP => Whirl(reach),
        DRAGON_WHIRL => Leap { reach, radius },
        _ if skill::placed(s) => Ground { reach, radius },
        AREA | VORTEX | WHIRLWIND_KICK | FLURRY | WARCRY_SORT => Around(radius),
        FAN if s.represent == FAN_ARROWS => Fan { reach, half: 120.0 },
        FAN => Fan {
            reach: radius,
            half: CONE,
        },
        WAVE => Knives(reach),
        LINE => Line {
            length: radius.max(4) as f32,
            width: LINE_WIDTH,
        },
        CROSS => Line {
            length: cross_reach(rank) as f32,
            width: radius as f32,
        },
        RADIANT_PALM => Line {
            length: reach as f32,
            width: LINE_WIDTH,
        },
        BLADE_TEMPEST => Dash(reach),
        DANCE => Waves {
            count: rank.times.max(1),
            radius,
        },
        SKILL_SHOT => Line {
            length: reach as f32,
            width: SHOT_WIDTH,
        },
        _ => return None,
    };
    (shape.far() > BODY).then_some(shape)
}

/// A spell's shape on the ground, `aim`ed when its key is held. Points are in cells.
pub struct View {
    pub shape: Shape,
    pub sort: u32,
    pub foes: Vec<Vec2>,
    /// Those of them nothing moves.
    pub rooted: Vec<Vec2>,
    pub hero: Vec2,
    pub cell: IVec2,
    pub aim: Option<Vec2>,
    /// The role it would take, for one that picks its target.
    pub target: Option<Vec2>,
    /// When it came up.
    pub since: f64,
}

const LINE_TEX: &str = "reach line";
const GLOW_TEX: &str = "reach glow";
const FLOW_TEX: &str = "reach flow";
const KNIFE_TEX: &str = "reach knife";
const KNIFE_SHADE_TEX: &str = "reach knife shade";
/// How long a knife's head is, and how far its textures go past its tip and to either side of its
/// middle, in cells.
const HEAD: f32 = 3.0;
const PAST: f32 = 0.4;
const ASIDE: f32 = 0.8;

/// The colours of a figure's light, linear: its line, the glow the line sheds, and its fill.
#[derive(Clone, Copy)]
struct Tone {
    line: [f32; 3],
    glow: [f32; 3],
}

/// What the hero's spell covers.
const ICE: Tone = Tone {
    line: [0.20, 0.90, 0.84],
    glow: [0.0, 0.42, 0.46],
};
/// Where it moves someone.
const GOLD: Tone = Tone {
    line: [1.0, 0.86, 0.48],
    glow: [0.85, 0.42, 0.05],
};
/// Whom it takes.
const RED: Tone = Tone {
    line: [1.0, 0.52, 0.36],
    glow: [0.90, 0.07, 0.02],
};
/// Under what is bright, so it shows on pale ground too.
const SHADOW: [f32; 3] = [0.0, 0.015, 0.025];
/// How much of a line's texture lies outside and inside a figure's edge, in cells.
const STROKE: (f32, f32) = (0.16, 0.24);
/// A figure's corners and curves are cut this fine, in cells.
const TILE: f32 = 0.5;
/// Between the waves of light down a line, in cells, and how fast they go, in cells a second.
const FLOW: (f32, f64) = (2.4, 4.0);
/// Seconds the light on a circle takes to go round.
const TURN: f64 = 6.0;
/// The farthest a line's glow goes in from it, in cells.
const BAND: f32 = 1.6;
/// Seconds between the gleams down a blade's way.
const GLEAM: f64 = 1.4;
/// Milliseconds a figure takes to open.
const OPEN: f64 = 140.0;

/// Uploads a white texture `w` by `h`, as solid as `ink` says at each point.
fn paint(gfx: &mut Gfx, key: &str, (w, h): (u32, u32), ink: impl Fn(Vec2) -> f32) {
    if gfx.has(key) {
        return;
    }
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let at = (Vec2::new(x as f32, y as f32) + 0.5) / Vec2::new(w as f32, h as f32);
            let alpha = (ink(at).clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels.extend([255, 255, 255, alpha]);
        }
    }
    gfx.upload(
        key,
        &tq::tex::Rgba {
            width: w,
            height: h,
            pixels,
        },
    );
}

fn ensure_textures(gfx: &mut Gfx) {
    // Down its texture a line is sharp, its middle just inside the edge.
    paint(gfx, LINE_TEX, (4, 128), |at| {
        let d = at.y * (STROKE.0 + STROKE.1) - STROKE.0 - 0.03;
        let halo = 0.30 * (-(d / 0.07).powi(2)).exp();
        crate::smoothstep(0.045, 0.018, d.abs()).max(halo)
    });
    paint(gfx, GLOW_TEX, (4, 128), |at| (1.0 - at.y).powf(2.4));
    // A wave: a soft arrowhead, sharp in front, its light trailing off behind and to its sides.
    paint(gfx, FLOW_TEX, (128, 128), |at| {
        let y = (at.y * 2.0 - 1.0).abs();
        let behind = 0.97 - 0.46 * y - at.x;
        let front = crate::smoothstep(-0.02, 0.02, behind);
        let trail = (1.0 - behind.max(0.0) / 0.5).max(0.0);
        front * (0.45 * trail * trail + 0.55 * trail.powi(12)) * (1.0 - y.powi(3))
    });
    let Some((_, far, width)) = knife_lanes().next() else {
        return;
    };
    // A sliver widening from the hero to its head: how far along it a point is, and how far
    // inside its edge.
    let sliver = |at: Vec2| {
        let along = at.x * (far + PAST);
        let neck = far - HEAD;
        let half = if along < neck {
            0.05 + (width * 0.85 - 0.05) * along / neck
        } else {
            width * 0.85 * (far - along) / HEAD
        };
        (along, half - (at.y * 2.0 - 1.0).abs() * ASIDE)
    };
    let dawn = |along: f32| crate::smoothstep(0.8, 5.0, along) * (0.5 + 0.5 * along / far);
    paint(gfx, KNIFE_TEX, (2048, 128), |at| {
        let (along, d) = sliver(at);
        let edge = crate::smoothstep(0.042, 0.014, (d - 0.03).abs());
        let halo = 0.28 * (-(d / 0.13).powi(2)).exp();
        let head = crate::smoothstep(far - HEAD * 1.3, far - HEAD * 0.3, along);
        let inside = crate::smoothstep(0.0, 0.05, d) * (0.08 + 0.8 * head);
        edge.max(halo).max(inside) * dawn(along)
    });
    paint(gfx, KNIFE_SHADE_TEX, (1024, 64), |at| {
        let (along, d) = sliver(at);
        0.6 * (-(d.min(0.0) / 0.2).powi(2)).exp() * dawn(along)
    });
}

fn tint(color: [f32; 3], alpha: f32) -> [f32; 4] {
    [color[0], color[1], color[2], alpha]
}

/// What a figure is drawn with: how strong its line is, its glow and how much of the way to its
/// middle that goes, and its fill at its middle and its edge.
#[derive(Clone, Copy)]
struct Ink {
    tone: Tone,
    line: f32,
    glow: (f32, f32),
    fill: (f32, f32),
}

/// How far the hero may aim.
const REACH: Ink = Ink {
    tone: ICE,
    line: 0.5,
    glow: (0.16, 0.1),
    fill: (0.0, 0.0),
};
/// What it covers.
const COVER: Ink = Ink {
    tone: ICE,
    line: 1.0,
    glow: (0.45, 0.4),
    fill: (0.04, 0.12),
};
/// A role's feet.
const FEET: Ink = Ink {
    tone: RED,
    line: 1.0,
    glow: (0.8, 0.7),
    fill: (0.16, 0.24),
};

/// Where someone comes to stand.
const LAND: Ink = Ink { tone: GOLD, ..FEET };
/// The feet of the one the hero attacks.
const MARK: Ink = Ink {
    tone: RED,
    line: 1.0,
    glow: (0.6, 0.45),
    fill: (0.0, 0.0),
};

fn circle(middle: Vec2, radius: f32) -> Vec<Vec2> {
    let n = (TAU * radius / TILE).round().max(32.0) as usize;
    (0..n)
        .map(|k| middle + Vec2::from_angle(TAU * k as f32 / n as f32) * radius)
        .collect()
}

/// The points from `a` to `b` a tile apart, `b` left out.
fn straight(a: Vec2, b: Vec2) -> impl Iterator<Item = Vec2> {
    let n = (a.distance(b) / TILE).round().max(1.0);
    (0..n as usize).map(move |k| a.lerp(b, k as f32 / n))
}

/// The points round `middle` from `start` on, `turn` radians on in all, both ends in.
fn arc(middle: Vec2, start: Vec2, turn: f32) -> impl Iterator<Item = Vec2> {
    let n = (start.length() * turn.abs() / TILE).round().max(8.0);
    (0..=n as usize).map(move |k| middle + Vec2::from_angle(turn * k as f32 / n).rotate(start))
}

/// `rules::geo::in_line`'s line: it ends in a point.
fn line(from: Vec2, dir: Vec2, length: f32, width: f32) -> Vec<Vec2> {
    let side = dir.perp() * width;
    let back = from - dir * BODY;
    let shoulder = from + dir * line_shoulder(length, width);
    let tip = from + dir * (length + BODY);
    straight(back - side, shoulder - side)
        .chain(straight(shoulder - side, tip))
        .chain(straight(tip, shoulder + side))
        .chain(straight(shoulder + side, back + side))
        .chain(straight(back + side, back - side))
        .collect()
}

/// `rules::geo::in_fan`'s fan.
fn fan(from: Vec2, dir: Vec2, reach: f32, half: f32) -> Vec<Vec2> {
    let half = half.to_radians();
    let start = Vec2::from_angle(-half).rotate(dir) * reach;
    let end = Vec2::from_angle(half).rotate(dir) * reach;
    straight(from, from + start)
        .chain(arc(from, start, 2.0 * half))
        .chain(straight(from + end, from).skip(1))
        .collect()
}

/// The edge of what Bloody Scythe aimed along `dir` touches, as its blade goes.
fn whirl(from: Vec2, dir: Vec2) -> Vec<Vec2> {
    let ms = blades(REAP, 0).map_or(0.0, |blades| blades.ms());
    let n = 72;
    (0..=n)
        .map(|k| {
            let tip = whirl_tip(dir.to_angle(), ms * f64::from(k) / f64::from(n)) / CELL;
            from + tip + tip.normalize() * BODY
        })
        .collect()
}

struct Pen<'a> {
    world: &'a World,
    now: f64,
    /// How far the figures have opened, 0 to 1.
    open: f32,
    fills: Vec<Vertex>,
    glows: Vec<Vertex>,
    flows: Vec<Vertex>,
    shades: Vec<Vertex>,
    lines: Vec<Vertex>,
    knives: Vec<Vertex>,
}

impl<'a> Pen<'a> {
    /// One for figures that began to open at `since`.
    fn new(gfx: &mut Gfx, world: &'a World, since: f64, now: f64) -> Self {
        ensure_textures(gfx);
        let t = ((now - since) / OPEN).clamp(0.0, 1.0) as f32;
        Self {
            world,
            now,
            open: 1.0 - (1.0 - t).powi(3),
            fills: Vec::new(),
            glows: Vec::new(),
            flows: Vec::new(),
            shades: Vec::new(),
            lines: Vec::new(),
            knives: Vec::new(),
        }
    }

    fn put(self, f: &mut Frame) {
        f.soft("white", Soft::Over, &self.fills);
        f.soft(GLOW_TEX, Soft::Over, &self.glows);
        f.soft(FLOW_TEX, Soft::Light, &self.flows);
        f.soft(LINE_TEX, Soft::Over, &self.shades);
        f.soft(LINE_TEX, Soft::Over, &self.lines);
        let dark = self.knives.iter().map(|v| Vertex {
            color: tint(SHADOW, v.color[3]),
            ..*v
        });
        f.soft(KNIFE_SHADE_TEX, Soft::Over, &dark.collect::<Vec<_>>());
        f.soft(KNIFE_TEX, Soft::Over, &self.knives);
    }

    /// How high the ground of `c` is drawn.
    fn lift(&self, c: Vec2) -> f32 {
        self.world.stacked(c.round().as_ivec2()) as f32
    }

    fn vertex(&self, c: Vec2, lift: f32, uv: [f32; 2], color: [f32; 3], alpha: f32) -> Vertex {
        let at = self.world.point_at(c) - Vec2::Y * lift;
        Vertex {
            pos: [at.x, at.y, 0.0],
            uv,
            color: tint(color, alpha * self.open),
        }
    }

    /// A closed figure all of which can be seen from its `middle`, on the ground of `foot`,
    /// `shade` making it stronger or weaker by place.
    fn figure(
        &mut self,
        (middle, foot): (Vec2, Vec2),
        ring: &[Vec2],
        ink: Ink,
        shade: impl Fn(Vec2) -> f32,
    ) {
        let lift = self.lift(foot);
        let n = ring.len();
        let area: f32 = (0..n).map(|i| ring[i].perp_dot(ring[(i + 1) % n])).sum();
        let normal = |i: usize| {
            let along = ring[(i + 1) % n] - ring[i];
            along.perp().normalize_or_zero() * area.signum()
        };
        let miter = |i: usize| {
            let (a, b) = (normal((i + n - 1) % n), normal(i));
            let m = (a + b).normalize_or(b);
            m / m.dot(b).max(0.5)
        };
        let shades: Vec<f32> = ring.iter().map(|&c| shade(c)).collect();
        let miters: Vec<Vec2> = (0..n).map(miter).collect();
        let core = [0.5, 0.5];
        let Tone { line, glow } = ink.tone;
        for i in 0..n {
            let j = (i + 1) % n;
            let strip = |pen: &Self, (out, inn): (f32, f32), color, alpha: f32| {
                let at = |k: usize, off: f32, u, v| {
                    let c = ring[k] + miters[k] * off;
                    pen.vertex(c, lift, [u, v], color, alpha * shades[k])
                };
                [
                    at(i, -out, 0.0, 0.0),
                    at(j, -out, 1.0, 0.0),
                    at(j, inn, 1.0, 1.0),
                    at(i, inn, 0.0, 1.0),
                ]
            };
            if ink.fill.1 > 0.0 {
                let heart = self.vertex(middle, lift, core, glow, ink.fill.0 * shade(middle));
                let rim = |k: usize| self.vertex(ring[k], lift, core, glow, ink.fill.1 * shades[k]);
                let fill = [heart, rim(i), rim(j), heart];
                self.fills.extend(fill);
            }
            // Toward the middle, not square to the edge: strips would cross in the corners.
            let light = [(i, 0.0), (j, 0.0), (j, 1.0), (i, 1.0)].map(|(k, v)| {
                let deep = (BAND / ring[k].distance(middle).max(0.01)).min(ink.glow.1);
                let c = ring[k].lerp(middle, v * deep);
                self.vertex(c, lift, [0.5, v], glow, ink.glow.0 * shades[k])
            });
            self.glows.extend(light);
            // A dark line under the bright one, so it shows on pale ground too.
            let wide = (STROKE.0 * 1.7, STROKE.1 * 1.7);
            let shadow = strip(self, wide, SHADOW, 0.55 * ink.line);
            self.shades.extend(shadow);
            let bright = strip(self, STROKE, line, ink.line);
            self.lines.extend(bright);
        }
    }

    /// The light on a circle at `c`: `lobes` brighter stretches going round.
    fn sweep(now: f64, middle: Vec2, lobes: f32, low: f32) -> impl Fn(Vec2) -> f32 {
        let turn = (now / 1000.0 / TURN).fract() as f32 * TAU;
        move |c| {
            let off = c - middle;
            if off == Vec2::ZERO {
                return 1.0;
            }
            let wave = 0.5 + 0.5 * (lobes * (off.to_angle() - turn)).cos();
            low + (1.0 - low) * wave * wave
        }
    }

    /// The ring how far the hero may aim.
    fn reach(&mut self, hero: Vec2, far: f32) {
        self.figure((hero, hero), &circle(hero, far), REACH, |_| 1.0);
    }

    /// An area it covers, opening from its middle.
    fn blast(&mut self, middle: Vec2, radius: f32) {
        let ring = circle(middle, radius * (0.82 + 0.18 * self.open));
        self.figure(
            (middle, middle),
            &ring,
            COVER,
            Self::sweep(self.now, middle, 2.0, 0.62),
        );
    }

    /// A ring about someone's feet.
    fn feet(&mut self, at: Vec2, ink: Ink) {
        self.ring(at, 1.0, ink);
    }

    fn ring(&mut self, at: Vec2, size: f32, ink: Ink) {
        let ring = circle(at, 0.9 * size * (1.4 - 0.4 * self.open));
        self.figure((at, at), &ring, ink, Self::sweep(self.now, at, 3.0, 0.5));
    }

    /// A line it covers, out of nothing at the hero to its bright point.
    fn lane(&mut self, hero: Vec2, dir: Vec2, length: f32, width: f32) {
        let ink = Ink {
            glow: (0.45, 0.8),
            fill: (0.0, 0.22),
            ..COVER
        };
        let middle = hero + dir * (length + BODY - width).max(0.0);
        self.figure((middle, hero), &line(hero, dir, length, width), ink, |c| {
            crate::smoothstep(-0.2, 0.85 * length, (c - hero).dot(dir))
        });
        // Waves of light run down it.
        let (gap, speed) = FLOW;
        let first = (self.now / 1000.0 * speed).rem_euclid(f64::from(gap)) as f32;
        let far = length + BODY;
        let (long, side) = (gap.min(length), dir.perp() * width * 0.94);
        let lift = self.lift(hero);
        for k in 0..(far / gap).ceil() as usize {
            let front = first + k as f32 * gap;
            let ends = crate::smoothstep(0.6, 0.6 * length, front)
                * crate::smoothstep(far, far - 0.6, front);
            let (a, b) = (hero + dir * (front - long).max(0.0), hero + dir * front);
            let u = ((long - front) / long).max(0.0);
            let quad = [
                (a - side, [u, 0.0]),
                (b - side, [1.0, 0.0]),
                (b + side, [1.0, 1.0]),
            ]
            .into_iter()
            .chain([(a + side, [u, 1.0])])
            .map(|(c, uv)| self.vertex(c, lift, uv, ICE.line, 0.5 * ends))
            .collect::<Vec<_>>();
            self.flows.extend(quad);
        }
    }

    /// The way a blade goes round `hero` along `path`: a crescent, thin where it starts and ends,
    /// a gleam running down it.
    fn slash(&mut self, hero: Vec2, path: &[Vec2]) {
        let lift = self.lift(hero);
        let last = path.len() - 1;
        let gleam = (self.now / 1000.0 / GLEAM).fract() as f32 * 1.6 - 0.3;
        let rim: Vec<_> = (0..=last)
            .map(|k| {
                let t = k as f32 / last as f32;
                let along = path[(k + 1).min(last)] - path[k.saturating_sub(1)];
                let inward = along.perp().normalize_or_zero();
                let inward = inward * (hero - path[k]).dot(inward).signum();
                let body = crate::smoothstep(0.0, 0.3, t) * crate::smoothstep(1.0, 0.55, t);
                let ends = crate::smoothstep(0.0, 0.12, t) * crate::smoothstep(1.0, 0.75, t);
                let lit = 0.72 + 0.28 * (-((t - gleam) / 0.12).powi(2)).exp();
                (path[k], inward, body, ends * lit)
            })
            .collect();
        for pair in rim.windows(2) {
            let strip = |pen: &Self, out: f32, inn: f32, thin: f32, color, alpha: f32| {
                let at = |k: usize, v: f32| {
                    let (c, inward, body, light) = pair[k];
                    let off = if v == 0.0 { -out } else { inn };
                    let off = off * (1.0 - thin + thin * body);
                    pen.vertex(c + inward * off, lift, [0.5, v], color, alpha * light)
                };
                [at(0, 0.0), at(1, 0.0), at(1, 1.0), at(0, 1.0)]
            };
            let band = strip(self, 0.0, 3.0, 1.0, ICE.glow, 0.6);
            self.glows.extend(band);
            let (out, inn) = STROKE;
            let shadow = strip(self, out * 1.7, inn * 1.7, 0.6, SHADOW, 0.55);
            self.shades.extend(shadow);
            let bright = strip(self, out, inn, 0.6, ICE.line, 1.0);
            self.lines.extend(bright);
        }
    }

    /// The way a knife thrown along `dir` flies.
    fn knife(&mut self, hero: Vec2, dir: Vec2, length: f32) {
        let lift = self.lift(hero);
        let end = hero + dir * (length + PAST) * (0.7 + 0.3 * self.open);
        let side = dir.perp() * ASIDE;
        let quad = [
            (hero - side, [0.0, 0.0]),
            (end - side, [1.0, 0.0]),
            (end + side, [1.0, 1.0]),
            (hero + side, [0.0, 1.0]),
        ]
        .map(|(c, uv)| self.vertex(c, lift, uv, ICE.line, 1.0));
        self.knives.extend(quad);
    }

    /// The way someone goes from `a` to `b`: a thread of light, brighter toward its end.
    fn way(&mut self, a: Vec2, b: Vec2, tone: Tone) {
        let Some(dir) = (b - a).try_normalize() else {
            return;
        };
        // It ends where the feet's ring begins.
        let b = b - dir * 0.9;
        if (b - a).dot(dir) <= 0.0 {
            return;
        }
        let side = dir.perp() * (STROKE.0 + STROKE.1) / 2.0;
        let lift = self.lift(a);
        let strip = |pen: &Self, wide: f32, color, alpha: f32| {
            [
                pen.vertex(a - side * wide, lift, [0.0, 0.0], color, 0.0),
                pen.vertex(b - side * wide, lift, [1.0, 0.0], color, alpha),
                pen.vertex(b + side * wide, lift, [1.0, 1.0], color, alpha),
                pen.vertex(a + side * wide, lift, [0.0, 1.0], color, 0.0),
            ]
        };
        let shadow = strip(self, 1.7, SHADOW, 0.5);
        self.shades.extend(shadow);
        let bright = strip(self, 1.0, tone.line, 0.95);
        self.lines.extend(bright);
    }
}

/// Marks the feet, at `at` in cells, of one `size` times as big as a hero, attacked since `since`.
pub fn mark(
    gfx: &mut Gfx,
    f: &mut Frame,
    world: &World,
    (at, size): (Vec2, f32),
    since: f64,
    now: f64,
) {
    let mut pen = Pen::new(gfx, world, since, now);
    pen.ring(at, size, MARK);
    pen.put(f);
}

impl View {
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, world: &World, now: f64) {
        let mut pen = Pen::new(gfx, world, self.since, now);
        self.sketch(&mut pen);
        pen.put(f);
    }

    fn sketch(&self, pen: &mut Pen) {
        let (hero, far) = (self.hero, self.shape.far());
        let Some(aim) = self.aim else {
            pen.reach(hero, far);
            return;
        };
        let dir = (aim - hero).normalize_or_zero();
        if dir == Vec2::ZERO && directional(self.sort) {
            pen.reach(hero, far);
            return;
        }
        let foes = || self.foes.iter().map(|&at| (at, at, at));
        let around = |centre, radius| {
            let limit = if self.sort == GALE_BOMB { 3 } else { geo::MOST };
            geo::around(foes(), centre, radius, limit, None)
        };
        let line = |length, width| {
            geo::in_line(foes(), hero, dir, length, width)
                .into_iter()
                .map(|(at, _)| at)
                .collect::<Vec<_>>()
        };
        // Those thrown blades touch.
        let blown = |distance| {
            let blades = blades(self.sort, distance)?;
            let toward = geo::ground(dir).to_angle();
            let touched =
                |at: &Vec2| blades.touch(toward, geo::ground(*at - hero), 0.0, blades.ms());
            let mut foes: Vec<_> = self.foes.iter().copied().filter(touched).collect();
            foes.sort_by(|a, b| a.distance(hero).total_cmp(&b.distance(hero)));
            foes.truncate(blades.most());
            Some(foes)
        };
        let landing = |reach| {
            let (cell, _) = pen.world.dash(self.cell, hero, aim, reach);
            // Follow the pointer continuously until terrain cuts the dash short.
            let steps = dash_paces(hero, aim, reach);
            let shown = if cell == self.cell + (dir * steps as f32).round().as_ivec2() {
                hero + dir * hero.distance(aim).min(reach as f32)
            } else {
                cell.as_vec2()
            };
            (cell.as_vec2(), shown)
        };
        let mut hits = Vec::new();
        match self.shape {
            Shape::Target(_) => {
                pen.reach(hero, far);
                if let Some(target) = self.target {
                    pen.feet(target, FEET);
                }
            }
            Shape::Hook(reach) => {
                pen.lane(hero, dir, reach as f32, LINE_WIDTH);
                hits = blown(reach).unwrap_or_default();
                if !hits.iter().any(|at| self.rooted.contains(at)) {
                    let world = pen.world;
                    let end =
                        geo::walkable_line(self.cell, -dir, DRAG_PACES, |c| world.walkable(c));
                    pen.way(hero, end.as_vec2(), GOLD);
                    pen.feet(end.as_vec2(), LAND);
                }
            }
            Shape::Whirl(_) => {
                hits = blown(0).unwrap_or_default();
                pen.slash(hero, &whirl(hero, dir));
            }
            Shape::Around(radius) => pen.blast(hero, edge(radius)),
            Shape::Ground { reach, radius } => {
                pen.reach(hero, far);
                let centre = place(hero, aim, reach);
                pen.blast(centre, edge(radius));
                hits = around(centre, radius);
            }
            Shape::Leap { reach, radius } => {
                let (actual, end) = landing(reach);
                hits = around(actual, radius);
                pen.reach(hero, far);
                pen.blast(end, edge(radius));
                pen.way(hero, end, GOLD);
                pen.feet(end, LAND);
            }
            Shape::Line { length, width } => {
                pen.lane(hero, dir, length, width);
                hits = blown(0).unwrap_or_else(|| line(length, width));
            }
            Shape::Dash(reach) => {
                let (actual, end) = landing(reach);
                hits = line(actual.distance(hero) + TEMPEST_REACH, TEMPEST_WIDTH);
                let length = end.distance(hero) + TEMPEST_REACH;
                pen.reach(hero, far);
                pen.lane(hero, dir, length, TEMPEST_WIDTH);
                pen.way(hero, end, GOLD);
                pen.feet(end, LAND);
            }
            Shape::Waves { count, radius } => {
                for wave in 0..count {
                    let middle = dance_wave(hero, aim, wave, radius);
                    pen.blast(middle, edge(radius));
                    for at in around(middle, radius) {
                        if !hits.contains(&at) {
                            hits.push(at);
                        }
                    }
                }
            }
            Shape::Fan { reach, half } => {
                hits = blown(0).unwrap_or_else(|| geo::in_fan(foes(), hero, aim, reach, half));
                pen.figure(
                    (hero, hero),
                    &fan(hero, dir, edge(reach), half),
                    COVER,
                    |c| crate::smoothstep(0.02, 0.8, c.distance(hero) / far),
                );
            }
            Shape::Knives(_) => {
                hits = blown(0).unwrap_or_default();
                for (way, length, _) in knife_lanes() {
                    pen.knife(hero, Vec2::from_angle(way).rotate(dir), length);
                }
            }
        }
        for at in hits {
            pen.feet(at, FEET);
        }
    }
}

/// The mouse while a spell picks its target: a sight, closed and red over one it takes.
pub fn sight(on: bool) -> CursorArt {
    const SIZE: u32 = 40;
    const FINE: u32 = 4;
    let (ring, tick, light) = if on {
        (11.0, 6.0..15.0, [255.0, 96.0, 48.0])
    } else {
        (13.0, 9.0..18.0, [240.0, 196.0, 92.0])
    };
    let middle = SIZE as f32 / 2.0;
    // How far a point is from the sight's strokes, in pixels.
    let off = |at: Vec2| {
        let (r, near) = (at.length(), at.abs().min_element());
        let along = at.abs().max_element();
        let tick = near.max(tick.start - along).max(along - tick.end);
        let gap = if near < 3.0 { f32::MAX } else { 0.0 };
        ((r - ring).abs() + gap).min(tick).min(r - 0.6)
    };
    let image = image::RgbaImage::from_fn(SIZE, SIZE, |x, y| {
        let (mut core, mut solid) = (0.0, 0.0);
        for k in 0..FINE * FINE {
            let sub = Vec2::new((k % FINE) as f32, (k / FINE) as f32) + 0.5;
            let at = Vec2::new(x as f32, y as f32) + sub / FINE as f32 - middle;
            let d = off(at);
            core += f32::from(d <= 0.9);
            solid += f32::from(d <= 2.0);
        }
        let share = if solid > 0.0 { core / solid } else { 0.0 };
        let ink = |c: f32| (18.0 + (c - 18.0) * share).round() as u8;
        let alpha = (solid / (FINE * FINE) as f32 * 255.0).round() as u8;
        image::Rgba([ink(light[0]), ink(light[1]), ink(light[2]), alpha])
    });
    CursorArt::still(CursorFrame {
        image,
        hotspot: [SIZE as u16 / 2; 2],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(key: &str) -> Option<Shape> {
        let s = data::get().skills.get(key).unwrap();
        shape(s, &s.ranks[0])
    }

    #[test]
    fn shapes_follow_how_the_server_finds_who_is_hit() {
        use Shape::*;
        assert_eq!(of("fire_meteor"), Some(Target(10)));
        assert_eq!(of("mortal_drag"), Some(Hook(7)));
        assert_eq!(of("bloody_scythe"), Some(Whirl(5)));
        assert_eq!(of("hercules"), Some(Around(3)));
        assert_eq!(
            of("fire_circle"),
            Some(Ground {
                reach: 7,
                radius: 6
            })
        );
        assert_eq!(
            of("dragon_whirl"),
            Some(Leap {
                reach: 12,
                radius: 3
            })
        );
        assert_eq!(of("blade_tempest"), Some(Dash(14)));
        assert_eq!(
            of("twilight_dance"),
            Some(Waves {
                count: 3,
                radius: 3
            })
        );
        let fast_blade = Line {
            length: 6.0,
            width: LINE_WIDTH,
        };
        assert_eq!(of("fast_blade"), Some(fast_blade));
        let scatter = Fan {
            reach: 15,
            half: 120.0,
        };
        assert_eq!(of("scatter"), Some(scatter));
        for none in ["iron_shirt", "serenity", "wide_strike"] {
            assert_eq!(of(none), None, "{none}");
        }
    }

    /// Whether `p` is inside a figure.
    fn inside(ring: &[Vec2], p: Vec2) -> bool {
        (0..ring.len()).fold(false, |odd, i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let crosses =
                (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y);
            odd != crosses
        })
    }

    #[test]
    fn whoever_stands_in_a_figure_is_hit_and_no_one_else() {
        use rules::geo::{MOST, around, in_fan, in_line};
        let hero = Vec2::new(0.2, -0.3);
        for turn in 0..7 {
            let dir = Vec2::from_angle(turn as f32 * 0.9);
            let rings = [
                line(hero, dir, 6.0, LINE_WIDTH),
                line(hero, dir, 7.0, TEMPEST_WIDTH),
                fan(hero, dir, edge(6), 60.0),
                fan(hero, dir, edge(6), 120.0),
                circle(hero, edge(6)),
            ];
            let mut far = 0;
            for k in 0..4000 {
                let p = Vec2::new((k % 80) as f32, (k / 80) as f32 * 1.6) / 4.0 - 10.0;
                let at = || [((), p, p)];
                let hits = [
                    !in_line(at(), hero, dir, 6.0, LINE_WIDTH).is_empty(),
                    !in_line(at(), hero, dir, 7.0, TEMPEST_WIDTH).is_empty(),
                    !in_fan(at(), hero, hero + dir, 6, 60.0).is_empty(),
                    !in_fan(at(), hero, hero + dir, 6, 120.0).is_empty(),
                    !around(at(), hero, 6, MOST, None).is_empty(),
                ];
                for (ring, hit) in rings.iter().zip(hits) {
                    // Within a hair of the edge its chords cut the curve.
                    let n = ring.len();
                    let near = (0..n).any(|i| {
                        let (a, b) = (ring[i], ring[(i + 1) % n]);
                        let t = (p - a).dot(b - a) / (b - a).length_squared().max(1e-6);
                        p.distance(a.lerp(b, t.clamp(0.0, 1.0))) < 0.03
                    });
                    if !near && p.distance(hero) > BODY {
                        assert_eq!(inside(ring, p), hit, "{p} toward {dir}");
                        far += 1;
                    }
                }
            }
            assert!(far > 10_000);
        }
    }
}
